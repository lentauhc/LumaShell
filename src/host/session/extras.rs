use super::*;
use crate::addons::{CLIP, GRAVITY, physics::Body};
use windows::Win32::System::{DataExchange::*, Memory::*};

#[derive(Default)]
pub(super) struct Runtime {
    pub(super) release: Option<isize>,
    clipboard: Option<Clipboard>,
    listener: Option<Listener>,
}
pub(in crate::host) struct Clipboard {
    owner: HWND,
    last: u32,
    job: Option<std::thread::JoinHandle<Option<String>>>,
}
struct Listener(HWND);
impl Drop for Listener {
    fn drop(&mut self) {
        unsafe {
            let _ = DeregisterShellHookWindow(self.0);
        }
        SHELL_MESSAGE.set(0);
        ATTENTION.set(0);
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveClipboardFormatListener(self.owner);
        }
    }
}
impl Clipboard {
    pub(in crate::host) fn start(owner: HWND) -> Self {
        unsafe {
            let _ = AddClipboardFormatListener(owner);
            Self {
                owner,
                last: GetClipboardSequenceNumber(),
                job: None,
            }
        }
    }
    pub(in crate::host) fn poll(&mut self) -> Option<String> {
        let mut text = None;
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            text = self.job.take()?.join().ok().flatten();
        }
        let seq = unsafe { GetClipboardSequenceNumber() };
        if self.job.is_none() && seq != 0 && seq != self.last {
            self.last = seq;
            self.job = std::thread::Builder::new()
                .name("luma-clip".into())
                .spawn(move || read_clip(seq))
                .ok();
        }
        text
    }
}
// Respect the owner's privacy formats and bound delayed rendering off the UI thread.
fn read_clip(seq: u32) -> Option<String> {
    unsafe {
        for tries in 0..5 {
            if GetClipboardSequenceNumber() != seq {
                return None;
            }
            if OpenClipboard(None).is_ok() {
                break;
            }
            if tries == 4 {
                return None;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let value = (|| {
            if GetClipboardSequenceNumber() != seq || IsClipboardFormatAvailable(13).is_err() {
                return None;
            }
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("Clipboard Viewer Ignore"),
                w!("CanUploadToCloudClipboard"),
                w!("application/x-kde-passwordManagerHint"),
            ] {
                if IsClipboardFormatAvailable(RegisterClipboardFormatW(name)).is_ok() {
                    return None;
                }
            }
            let mem = HGLOBAL(GetClipboardData(13).ok()?.0);
            let len = GlobalSize(mem) / 2;
            if !(1..=8193).contains(&len) {
                return None;
            }
            let ptr = GlobalLock(mem).cast::<u16>();
            if ptr.is_null() {
                return None;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let raw =
                String::from_utf16(&slice[..slice.iter().position(|ch| *ch == 0).unwrap_or(len)])
                    .ok();
            let _ = GlobalUnlock(mem);
            raw
        })();
        let _ = CloseClipboard();
        value
    }
}

fn native_rect(h: HWND, pid: u32) -> Option<RECT> {
    let mut actual = 0;
    unsafe {
        if GetWindowThreadProcessId(h, Some(&mut actual)) == 0
            || pid != actual
            || !IsWindowVisible(h).as_bool()
            || IsZoomed(h).as_bool()
            || IsIconic(h).as_bool()
            || IsHungAppWindow(h).as_bool()
            || GetWindow(h, GW_OWNER).is_ok()
            || GetWindowLongPtrW(h, GWL_EXSTYLE)
                & (WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE).0 as isize
                != 0
        {
            return None;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4).is_ok()
            && cloaked != 0
        {
            return None;
        }
    }
    rect_of(h)
}
impl Session {
    fn body(&self, id: isize) -> Option<Body> {
        let s = &self.host.state;
        let (rc, pid) = if let Some(v) = self.views.iter().find(|v| v.hwnd.0 as isize == id) {
            let a = v.role.client()?;
            let win = s.win(a)?;
            if win.previous.is_some()
                || win.tile.is_some()
                || win.minimized
                || v.minimized
                || unsafe { IsZoomed(v.hwnd).as_bool() }
            {
                return None;
            }
            let d = self.screens[v.display];
            (d.device(win.b, d.scale(s)), std::process::id())
        } else {
            let t = s.tasks.iter().find(|t| t.hwnd == id && !t.minimized)?;
            (native_rect(HWND(id as _), t.pid)?, t.pid)
        };
        let display = display_for(
            &self.screens,
            POINT {
                x: (rc.left + rc.right) / 2,
                y: (rc.top + rc.bottom) / 2,
            },
        );
        if self.fullscreen.get(display) == Some(&true) {
            return None;
        }
        let d = self.screens[display];
        let scale = d.scale(s);
        let zone = s.work_area_for(width(d.rect) as f32 / scale, height(d.rect) as f32 / scale);
        let rect = |b: RECT| r(b.left as _, b.top as _, width(b) as _, height(b) as _);
        Some(Body {
            id,
            pid,
            rect: rect(rc),
            area: rect(d.device(zone, scale)),
            scale,
        })
    }
    fn gravity(&mut self) {
        let release = self.extras.release.take();
        let Some(pack) = self.host.state.addons.packs[GRAVITY] else {
            return;
        };
        let down = unsafe {
            GetAsyncKeyState(
                if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                    VK_RBUTTON
                } else {
                    VK_LBUTTON
                }
                .0 as i32,
            ) < 0
        };
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        let held = if !TESTING.get()
            && (down || self.host.state.addons.gravity.tracking())
            && self.host.state.tasks.iter().any(|t| t.hwnd == fg)
        {
            self.body(fg)
        } else {
            None
        };
        let g = &mut self.host.state.addons.gravity;
        let native = g.observe(down, held);
        let all = std::mem::take(&mut self.host.state.addons.drop_all);
        if all || release.is_some() || native.is_some() {
            let clients = self
                .views
                .iter()
                .filter(|v| v.role.client().is_some())
                .filter_map(|v| self.body(v.hwnd.0 as isize))
                .collect::<Vec<_>>();
            let tasks = self
                .host
                .state
                .tasks
                .iter()
                .filter_map(|t| self.body(t.hwnd))
                .collect::<Vec<_>>();
            let g = &mut self.host.state.addons.gravity;
            for &b in &clients {
                if all || Some(b.id) == release {
                    g.start(b)
                }
            }
            if let Some(b) = native {
                g.start(b)
            }
            g.set_walls(clients.into_iter().chain(tasks).collect());
        }
        let s = &mut self.host.state;
        let mut g = std::mem::take(&mut s.addons.gravity);
        g.tick(pack, |b| {
            let h = HWND(b.id as _);
            if b.pid == std::process::id() {
                let Some(v) = self.views.iter().find(|v| v.hwnd == h && !v.minimized) else {
                    return false;
                };
                let d = self.screens[v.display];
                let Some(w) = v.role.client().and_then(|a| s.window_mut(a)) else {
                    return false;
                };
                if w.previous.is_some()
                    || w.minimized
                    || self.drag.is_some_and(|drag| drag.hwnd == h)
                {
                    return false;
                }
                w.b.y = (b.rect.y - d.rect.top as f32) / b.scale;
                return true;
            }
            let Some(rc) = native_rect(h, b.pid) else {
                return false;
            };
            if (rc.left - b.rect.x as i32).abs() > 2
                || width(rc) != b.rect.w as i32
                || height(rc) != b.rect.h as i32
            {
                return false;
            }
            let y = b.rect.y.round() as i32;
            rc.top == y
                || unsafe {
                    SetWindowPos(
                        h,
                        None,
                        rc.left,
                        y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
                    )
                    .is_ok()
                }
        });
        s.addons.frame |= g.running() || g.tracking() && held.is_some();
        s.addons.gravity = g;
    }
    pub(super) fn process_addons(&mut self) {
        let s = &mut self.host.state;
        if s.addons.island_on() && !TESTING.get() {
            if self.extras.listener.is_none() {
                unsafe {
                    let msg = RegisterWindowMessageW(w!("SHELLHOOK"));
                    if msg != 0 && RegisterShellHookWindow(self.host.hwnd).as_bool() {
                        SHELL_MESSAGE.set(msg);
                        self.extras.listener = Some(Listener(self.host.hwnd));
                    }
                }
            }
            let h = ATTENTION.replace(0);
            if h != 0 {
                s.island_attention(h)
            }
        } else {
            self.extras.listener = None
        }
        if s.addons.on(CLIP) && !TESTING.get() {
            if let Some(text) = self
                .extras
                .clipboard
                .get_or_insert_with(|| Clipboard::start(self.host.hwnd))
                .poll()
            {
                s.record_clip(text);
            }
        } else {
            self.extras.clipboard = None
        }
        let weather = s.tick_addons();
        let island = std::mem::take(&mut s.addons.island.dirty);
        let cursor = if s.addons.on(LIGHT) {
            let p = pointer();
            let index = display_for(&self.screens, p);
            let d = self.screens[index];
            Some((
                index,
                d.local(p.x, p.y, d.scale(s)),
                width(d.rect) as f32 / d.scale(s),
            ))
        } else {
            None
        };
        let visible = cursor.is_some_and(|(i, _, _)| self.fullscreen.get(i) != Some(&true));
        let sprite = s.animate_addons(cursor, visible);
        for v in &mut self.views {
            v.render |= match v.role {
                Island => island,
                Firefly => sprite,
                Desktop | Client(Settings) => weather,
                _ => false,
            };
        }
        self.gravity();
    }
}
