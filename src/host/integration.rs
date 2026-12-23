//! Optional Windows integration. No hooks, Explorer changes or work-area
//! changes. Edge panels are ordinary, non-activating layered tool windows.
use super::*;
use std::collections::HashMap;

pub struct Hotkeys {
    hwnd: HWND,
    pub enabled: bool,
}
impl Hotkeys {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            enabled: false,
        }
    }
    pub fn set(&mut self, enabled: bool) -> Result<()> {
        if enabled == self.enabled {
            return Ok(());
        }
        let hwnd = Some(self.hwnd);
        unsafe {
            if enabled {
                let flags = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                RegisterHotKey(hwnd, 901, flags, VK_SPACE.0 as u32)?;
                if let Err(e) = RegisterHotKey(hwnd, 902, flags, VK_D.0 as u32) {
                    let _ = UnregisterHotKey(hwnd, 901);
                    return Err(e);
                }
            } else {
                let _ = UnregisterHotKey(hwnd, 901);
                let _ = UnregisterHotKey(hwnd, 902);
            }
        }
        self.enabled = enabled;
        Ok(())
    }
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        let _ = self.set(false);
    }
}

struct Thumb(isize);
impl Drop for Thumb {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}
#[derive(Default)]
pub struct Previews {
    map: HashMap<isize, Thumb>,
}
impl Previews {
    pub fn sync(&mut self, h: HWND, s: &State) {
        if s.panel != Panel::Mission || TESTING.get() {
            self.map.clear();
            return;
        }
        self.map.retain(|id, _| {
            s.hits
                .iter()
                .any(|hit| hit.act == Act::Task(*id) && hit.rect.h > 150.)
        });
        for hit in &s.hits {
            let Act::Task(id) = hit.act else { continue };
            if hit.rect.h <= 150. {
                continue;
            }
            unsafe {
                let t = match self.map.entry(id) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let Ok(handle) = DwmRegisterThumbnail(h, HWND(id as *mut _)) else {
                            continue;
                        };
                        e.insert(Thumb(handle))
                    }
                };
                let Ok(src) = DwmQueryThumbnailSourceSize(t.0) else {
                    continue;
                };
                if src.cx <= 0 || src.cy <= 0 {
                    continue;
                }
                let b = hit.rect.sub(17., 14., hit.rect.w - 34., hit.rect.h - 65.);
                let k = (b.w / src.cx as f32).min(b.h / src.cy as f32);
                let dst = b.centered(k * src.cx as f32, k * src.cy as f32);
                let px = |n: f32| (n * s.scale).round() as i32;
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY,
                    rcDestination: RECT {
                        left: px(dst.x),
                        top: px(dst.y),
                        right: px(dst.end()),
                        bottom: px(dst.bot()),
                    },
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let _ = DwmUpdateThumbnailProperties(t.0, &props);
            }
        }
    }
}
const EDGE_CLASS: PCWSTR = w!("Luma.Desktop.Edge.1");
unsafe extern "system" fn edge_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let mut p = point(l);
                let _ = ClientToScreen(h, &mut p);
                push(Event::Edge(p, msg == WM_RBUTTONUP));
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(h), None);
            }
            WM_ERASEBKGND => return LRESULT(1),
            _ => return DefWindowProcW(h, msg, w, l),
        }
        LRESULT(0)
    }
}
struct Strip {
    hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    prior: HGDIOBJ,
    ptr: *mut u8,
    c: Canvas,
    art: Art,
    w: i32,
    h: i32,
    origin: POINT,
    top: bool,
    hits: Vec<Hit>,
    prior_pos: Point,
}
impl Strip {
    fn new(s: &State, art: &Art, top: bool, client: RECT) -> Result<Self> {
        unsafe {
            let inst: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                hInstance: inst,
                lpfnWndProc: Some(edge_proc),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: EDGE_CLASS,
                ..Default::default()
            };
            let _ = RegisterClassExW(&class);
            let sw = client.right - client.left;
            let sh = client.bottom - client.top;
            let thick = (220. * s.scale).ceil() as i32;
            let (x, y, w, h) = if top {
                (0, 0, sw, (36. * s.scale).ceil() as i32)
            } else {
                match s.pref.side {
                    1 => (0, 0, thick.min(sw), sh),
                    2 => ((sw - thick).max(0), 0, thick.min(sw), sh),
                    _ => (0, (sh - thick).max(0), sw, thick.min(sh)),
                }
            };
            if w < 1 || h < 1 {
                return Err(E_INVALIDARG.into());
            }
            let c = Canvas::new(None, w as u32, h as u32)?;
            let art = art.strip(&c)?;
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                EDGE_CLASS,
                w!("Luma Edge"),
                WS_POPUP,
                client.left + x,
                client.top + y,
                w,
                h,
                None,
                None,
                Some(inst),
                None,
            )?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DestroyWindow(hwnd);
                return Err(Error::from_thread());
            }
            let mut ptr = std::ptr::null_mut();
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut ptr, None, 0)
            {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            let prior = SelectObject(dc, bitmap.into());
            Ok(Self {
                hwnd,
                dc,
                bitmap,
                prior,
                ptr: ptr.cast(),
                c,
                art,
                w,
                h,
                origin: POINT { x, y },
                top,
                hits: vec![],
                prior_pos: pt(-999., -999.),
            })
        }
    }
    fn draw(&mut self, s: &mut State, art: &Art, client: RECT, show: bool) -> Result<()> {
        let origin = pt(
            self.origin.x as f32 / s.scale,
            self.origin.y as f32 / s.scale,
        );
        if !self.top {
            for (icon, _) in &s.dock_items {
                let key = match icon {
                    Icon::Link(i) => s.programs.get(*i).map(|p| &p.key),
                    Icon::Task(h) => s.tasks.iter().find(|t| t.hwnd == *h).map(|t| &t.file),
                    _ => None,
                };
                if let Some(key) = key
                    && !self.art.extra.contains_key(key)
                    && let Some(px) = art.extra_src.get(key)
                {
                    self.art.extra.insert(key.clone(), px.upload(&self.c)?);
                }
            }
        }
        self.hits = ui::edge(s, &self.c, &self.art, self.top, origin);
        self.c.end()?;
        unsafe {
            // The top-down DIB owns exactly w*h BGRA pixels for this render.
            let out =
                std::slice::from_raw_parts_mut(self.ptr, self.w as usize * self.h as usize * 4);
            self.c.copy_bgra(out)?;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let dst = POINT {
                x: client.left + self.origin.x,
                y: client.top + self.origin.y,
            };
            let size = SIZE {
                cx: self.w,
                cy: self.h,
            };
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
            if show && !IsWindowVisible(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        self.prior_pos = s.pointer;
        Ok(())
    }
}
impl Drop for Strip {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = SelectObject(self.dc, self.prior);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

#[derive(Default)]
pub struct Edges {
    strip: Option<Strip>,
    candidate: Option<(bool, Instant)>,
    pub client: RECT,
}
impl Edges {
    pub fn visible(&self) -> bool {
        self.strip.is_some()
    }
    pub fn hit(&self, p: POINT, scale: f32) -> Option<Hit> {
        let point = pt(
            (p.x - self.client.left) as f32 / scale,
            (p.y - self.client.top) as f32 / scale,
        );
        self.strip
            .as_ref()?
            .hits
            .iter()
            .rev()
            .find(|v| v.rect.contains(point))
            .copied()
    }
    pub fn hide(&mut self) {
        self.strip = None;
        self.candidate = None;
    }
    pub fn tick(&mut self, hwnd: HWND, s: &mut State, art: &Art, redraw: bool) -> Result<()> {
        let mut pos = POINT::default();
        let mut client = RECT::default();
        unsafe {
            GetCursorPos(&mut pos)?;
            GetWindowRect(hwnd, &mut client)?;
        }
        self.client = client;
        let p = pt(
            (pos.x - client.left) as f32 / s.scale,
            (pos.y - client.top) as f32 / s.scale,
        );
        let edge = match s.pref.side {
            1 => p.x,
            2 => s.screen.w - p.x,
            _ => s.screen.h - p.y,
        };
        let along = if s.pref.side == 0 { p.x } else { p.y };
        let center = if s.pref.side == 0 {
            s.dock_area.cx()
        } else {
            s.dock_area.cy()
        };
        let near = (along - center).abs() < s.dock_area.w.max(s.dock_area.h) * 0.5 + 18.;
        if !s.screen.contains(p) {
            self.hide();
            return Ok(());
        }
        if let Some(strip) = &self.strip {
            if if strip.top {
                p.y > 42.
            } else {
                edge > s.dock_area.w.min(s.dock_area.h) + 40. || !near
            } {
                self.hide();
                s.pointer = pt(-900., -900.);
                s.hover = Act::None;
                return Ok(());
            }
        } else {
            let top = p.y < 2.5;
            if !top && (edge > 2.5 || !near) {
                self.candidate = None;
                return Ok(());
            }
            if self.candidate.is_none_or(|(is_top, _)| is_top != top) {
                self.candidate = Some((top, Instant::now()));
                return Ok(());
            }
            if self
                .candidate
                .is_some_and(|(_, t)| t.elapsed().as_millis() < 340)
            {
                return Ok(());
            }
            let mut foreign = RECT::default();
            let full_app = unsafe {
                let active = GetForegroundWindow();
                GetWindowRect(active, &mut foreign).is_ok()
                    && !IsZoomed(active).as_bool()
                    && foreign.left <= client.left
                    && foreign.top <= client.top
                    && foreign.right >= client.right
                    && foreign.bottom >= client.bottom
            };
            if full_app {
                return Ok(());
            }
            self.strip = Some(Strip::new(s, art, top, client)?);
            s.dock_visible = 1.;
        }
        if let Some(strip) = &mut self.strip {
            if p == strip.prior_pos && !redraw && !s.animating {
                return Ok(());
            }
            s.pointer = p;
            s.hover = strip
                .hits
                .iter()
                .rev()
                .find(|hit| hit.rect.contains(p))
                .map(|hit| hit.act)
                .unwrap_or(Act::None);
            s.animating = false;
            s.arrange_dock();
            s.dock_visible = 1.;
            strip.draw(s, art, client, true)?;
        }
        Ok(())
    }
    pub fn check_surface(h: HWND, s: &mut State, art: &Art) -> Result<()> {
        let mut client = RECT::default();
        unsafe {
            GetWindowRect(h, &mut client)?;
        }
        for top in [true, false] {
            let mut strip = Strip::new(s, art, top, client)?;
            strip.draw(s, art, client, false)?;
            if strip.hits.is_empty() {
                return Err(E_FAIL.into());
            }
        }
        Ok(())
    }
}
