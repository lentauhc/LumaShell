//! Follow the foreground window with live DWM thumbnails. Only our overlay
//! is positioned. No style, region, position or visibility changes to the
//! source HWND, no screen reads, cross-process code or synthetic input.
use super::*;
use std::time::{Duration, Instant};
use windows::Win32::{System::Threading::GetCurrentProcessId, UI::Accessibility::*};

const FRAME: Duration = Duration::from_millis(15);
thread_local! {
    static DIRTY:Cell<HWND>= const {Cell::new(HWND(std::ptr::null_mut()))};
}
unsafe extern "system" fn location(
    _: HWINEVENTHOOK,
    _: u32,
    h: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object == OBJID_WINDOW.0 && child == 0 && !h.is_invalid() {
        DIRTY.set(h);
    }
}
struct Hook(HWINEVENTHOOK);
impl Hook {
    fn new(tid: u32, pid: u32) -> Option<Self> {
        // Subscribe only to the foreground UI thread. This also covers custom
        // title bars that never enter the standard Windows move/size loop.
        let h = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(location),
                pid,
                tid,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        (!h.is_invalid()).then_some(Self(h))
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

struct Strip {
    handle: isize,
    src: RECT,
    dst: RECT,
}
impl Drop for Strip {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.handle);
        }
    }
}
struct Target(HWND);
impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

// DWM's source can include invisible resize borders or just the visible frame.
// Match the origin to the reported size rather than assuming a fixed inset.
fn thumbnail_frame(source: HWND, b: RECT, size: SIZE) -> RECT {
    let mut visible = RECT::default();
    let (w, h) = (size.cx, size.cy);
    if (width(b), height(b)) != (w, h)
        && unsafe {
            DwmGetWindowAttribute(
                source,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut visible as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            )
        }
        .is_ok()
        && (width(visible), height(visible)) == (w, h)
    {
        return visible;
    }
    at(
        b.left + (width(b) - w) / 2,
        b.top + (height(b) - h) / 2,
        w,
        h,
    )
}

// Keep the source entirely under the deformed image. The trailing side
// stretches while the top edge stays pinned to the system drag handle.
fn destination(src: RECT, pad: i32, weights: &[(f32, f32)], delta: (f32, f32)) -> RECT {
    let n = weights.len();
    let (dx, dy) = delta;
    let lag = (dx * weights[((src.top + src.bottom) / 2) as usize].0).round() as i32;
    let vertical = |y: i32| {
        let weight = if y as usize == n {
            1.
        } else {
            weights[y as usize].1
        };
        pad + y
            + (if dy >= 0. {
                dy * 0.86 * weight
            } else {
                dy * 0.65 * (1. - weight)
            })
            .round() as i32
    };
    RECT {
        left: pad + lag.min(0),
        right: pad + src.right + lag.max(0),
        top: vertical(src.top),
        bottom: vertical(src.bottom),
    }
}

// Destroy the relationships before destroying their destination.
struct Mirror {
    bands: Vec<Strip>,
    target: Target,
    spring: Spring,
    offset: POINT,
    last: Option<Instant>,
    resting: bool,
    position: Option<POINT>,
    z: HWND,
}
impl Mirror {
    fn new(source: HWND, b: RECT, s: &State) -> Result<Self> {
        let target = Target(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                PANEL_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        });
        let register = || -> Result<Strip> {
            Ok(Strip {
                handle: unsafe { DwmRegisterThumbnail(target.0, source)? },
                src: RECT::default(),
                dst: RECT::default(),
            })
        };
        let first = register()?;
        let size = unsafe { DwmQueryThumbnailSourceSize(first.handle)? };
        let (w, h) = (size.cx, size.cy);
        if !(72..=8192).contains(&w)
            || !(64..=8192).contains(&h)
            || i64::from(w) * i64::from(h) > 12_000_000
            // Hidden diagnostic HWNDs may expose an iconic preview only.
            || (unsafe{IsWindowVisible(source)}.as_bool() && (width(b).abs_diff(w) > 80 || height(b).abs_diff(h) > 80))
        {
            return Err(E_INVALIDARG.into());
        }
        let frame = thumbnail_frame(source, b, size);
        let offset = POINT {
            x: frame.left - b.left,
            y: frame.top - b.top,
        };
        let dpi = unsafe { GetDpiForWindow(source) }.max(96);
        let pad = ((dpi as f32 / 96. * 54.) as i32)
            .min(w / 5)
            .min(h / 4)
            .clamp(8, 96);
        let spring = Spring::new(frame, s, pad);
        // Upload one blank backing surface. DWM keeps the actual window
        // content live and protected and shares all bands with one source.
        let (cw, ch) = (w + 2 * pad, h + 2 * pad);
        let mut blank = Dib::new(cw, ch)?;
        for p in blank.pixels().as_chunks_mut::<4>().0 {
            p[3] = 1;
        }
        blank.present(target.0, at(frame.left - pad, frame.top - pad, cw, ch))?;
        drop(blank);
        let count = (h / 6).clamp(12, 144);
        let mut bands = Vec::with_capacity(count as usize);
        bands.push(first);
        for _ in 1..count {
            bands.push(register()?);
        }
        for (i, band) in bands.iter_mut().enumerate() {
            let y = i as i32 * h / count;
            band.src = at(0, y, w, (i as i32 + 1) * h / count - y);
        }
        Ok(Self {
            bands,
            target,
            spring,
            offset,
            last: None,
            resting: false,
            position: None,
            z: if unsafe { GetWindowLongPtrW(source, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0
            {
                HWND_TOPMOST
            } else {
                HWND_TOP
            },
        })
    }
    // The pointer can travel much faster than the spring simulation. Carry
    // the current image along on every position event, even between frames.
    fn follow(&mut self, b: RECT) -> Result<()> {
        let p = POINT {
            x: b.left + self.offset.x - self.spring.margin,
            y: b.top + self.offset.y - self.spring.margin,
        };
        if self.position == Some(p) {
            return Ok(());
        }
        let mut flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        if self.position.is_some() || TESTING.get() {
            flags |= SWP_NOZORDER;
        } else {
            flags |= SWP_SHOWWINDOW;
        }
        unsafe {
            SetWindowPos(self.target.0, Some(self.z), p.x, p.y, 0, 0, flags)?;
        }
        self.position = Some(p);
        Ok(())
    }
    fn update(&mut self, b: RECT, held: bool, s: &State, now: Instant) -> Result<bool> {
        if !self.resting
            && self
                .last
                .is_some_and(|t| now.saturating_duration_since(t) < FRAME)
        {
            self.follow(b)?;
            return Ok(true);
        }
        let pad = self.spring.margin;
        let rc = at(
            b.left + self.offset.x,
            b.top + self.offset.y,
            width(b),
            height(b),
        );
        let delta = self.spring.step(now, rc, |k, t| s.plugins.sample(3, k, t));
        if delta.is_none() && !held {
            return Ok(false);
        }
        if delta.is_none() && self.resting {
            return Ok(true);
        }
        self.resting = delta.is_none();
        let delta = delta.unwrap_or_default();
        for band in &mut self.bands {
            let dst = destination(band.src, pad, &self.spring.weights, delta);
            if band.dst == dst {
                continue;
            }
            let flags = if self.last.is_some() {
                DWM_TNP_RECTDESTINATION
            } else {
                DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY
            };
            unsafe {
                DwmUpdateThumbnailProperties(
                    band.handle,
                    &DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: flags,
                        rcDestination: dst,
                        rcSource: band.src,
                        fVisible: true.into(),
                        opacity: 255,
                        ..Default::default()
                    },
                )?;
            }
            band.dst = dst;
        }
        self.follow(b)?;
        self.last = Some(now);
        Ok(true)
    }
}

fn eligible(h: HWND, rc: RECT, screens: &[Display]) -> bool {
    unsafe {
        if h.is_invalid()
            || !IsWindowVisible(h).as_bool()
            || IsIconic(h).as_bool()
            || IsZoomed(h).as_bool()
            || width(rc) < 72
            || height(rc) < 64
            || IsHungAppWindow(h).as_bool()
        {
            return false;
        }
        let style = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        if style.contains(WS_CHILD)
            || ex.contains(WS_EX_NOACTIVATE)
            || screens.iter().any(|&d| fullscreen::covers(rc, d, style))
        {
            return false;
        }
        let mut affinity = 0;
        if GetWindowDisplayAffinity(h, &mut affinity).is_ok() && affinity != WDA_NONE.0 {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4).is_ok()
            && cloaked != 0
        {
            return false;
        }
        !matches!(
            rescue::class_of(h).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "#32768"
        )
    }
}
fn moved(before: RECT, b: RECT) -> bool {
    width(before) == width(b)
        && height(before) == height(b)
        && (before.left != b.left || before.top != b.top)
}

#[derive(Default)]
pub(in crate::host::session) struct Follower {
    target: HWND,
    pid: u32,
    hook: Option<Hook>,
    previous: Option<RECT>,
    mirror: Option<Mirror>,
    blocked: bool,
    pressed: bool,
}
impl Follower {
    pub(in crate::host::session) fn reset(&mut self) {
        *self = Self::default();
        DIRTY.set(HWND::default());
    }
    fn watch(&mut self, h: HWND) {
        self.reset();
        self.target = h;
        if h.is_invalid() {
            return;
        }
        let mut pid = 0;
        let tid = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if tid == 0 || pid == 0 || pid == unsafe { GetCurrentProcessId() } {
            return;
        }
        self.pid = pid;
        self.previous = rect_of(h);
        self.hook = Hook::new(tid, pid);
    }
    pub(in crate::host::session) fn tick(&mut self, s: &State, screens: &[Display], active: bool) {
        if !active || !s.flexible() || TESTING.get() {
            if !self.target.is_invalid() {
                self.reset();
            }
            return;
        }
        let h = unsafe { GetForegroundWindow() };
        if self.target != h {
            self.watch(h);
        }
        if self.pid == 0 {
            return;
        }
        let dirty = DIRTY.replace(HWND::default()) == h;
        let held = unsafe {
            let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                VK_RBUTTON
            } else {
                VK_LBUTTON
            };
            GetAsyncKeyState(button.0 as i32) < 0
        };
        if !dirty && !held && !self.pressed && self.mirror.is_none() {
            return;
        }
        self.pressed = held;
        let Some(rc) = rect_of(h) else {
            self.reset();
            return;
        };
        if rescue::pid_of(h) != self.pid {
            self.reset();
            return;
        }
        self.advance(h, rc, held, s, screens, Instant::now());
    }
    fn advance(
        &mut self,
        h: HWND,
        rc: RECT,
        held: bool,
        s: &State,
        screens: &[Display],
        now: Instant,
    ) {
        let Some(prev) = self.previous.replace(rc) else {
            return;
        };
        if !held {
            self.blocked = false;
        }
        if width(prev) != width(rc) || height(prev) != height(rc) {
            // Resizing, snapping and changing DPI use the original compositor.
            self.mirror = None;
            return;
        }
        if self.mirror.is_some()
            && unsafe {
                IsIconic(h).as_bool() || IsZoomed(h).as_bool() || !IsWindowVisible(h).as_bool()
            }
        {
            self.mirror = None;
            return;
        }
        if self.mirror.is_none() {
            if self.blocked || !held || !moved(prev, rc) || !eligible(h, rc, screens) {
                return;
            }
            self.mirror = Mirror::new(h, prev, s).ok();
            self.blocked = self.mirror.is_none();
        }
        if let Some(m) = &mut self.mirror {
            match m.update(rc, held, s, now) {
                Ok(true) => (),
                Ok(false) => self.mirror = None,
                Err(_) => {
                    self.mirror = None;
                    self.blocked = held;
                }
            }
        }
    }
    pub(in crate::host::session) fn delay(&self) -> u32 {
        if let Some(m) = &self.mirror
            && !m.resting
        {
            return m.last.map_or(1, |t| {
                16u32.saturating_sub(t.elapsed().as_millis() as u32).max(1)
            });
        }
        if self.pressed { 32 } else { u32::MAX }
    }
}

// Hidden-window integration check: the test handle points at a native, unowned
// window. The test never posts input or changes the source.
pub(in crate::host::session) fn exercise(h: HWND, s: &State) -> TestResult<String> {
    if !TESTING.get() {
        return Err("diagnostic mode only".into());
    }
    let b = rect_of(h).ok_or("source bounds")?;
    let original = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
    let start = Instant::now();
    let mut m = Mirror::new(h, b, s)?;
    let init = start.elapsed().as_secs_f32() * 1000.;
    let ids = m
        .bands
        .iter()
        .map(|band| band.handle)
        .collect::<std::collections::HashSet<_>>();
    if ids.len() != m.bands.len() {
        return Err("duplicate thumbnail registration".into());
    }
    let began = Instant::now();
    let shifted = |x: i32, y: i32| at(b.left + x, b.top + y, width(b), height(b));
    let frame = |i: u64| began + Duration::from_millis(i * 17);
    for i in 0..90 {
        let x = (i as f32 * 0.11).sin() * 210.;
        let y = (i as f32 * 0.1).cos() * 100.;
        if !m.update(shifted(x as i32, y as i32), true, s, frame(i))? {
            return Err("drag expired early".into());
        }
        for pair in m.bands.windows(2) {
            if pair[0].dst.bottom != pair[1].dst.top {
                return Err("visible seam".into());
            }
        }
    }
    let ms = began.elapsed().as_secs_f32() * 1000. / 90.;
    m.update(b, true, s, frame(91))?;
    if !m.update(b, true, s, frame(150))? || !m.resting {
        return Err("did not park while held".into());
    }
    if !m.update(shifted(-130, 32), true, s, frame(151))? || m.resting {
        return Err("no restart".into());
    }
    if m.bands[0].dst.left == m.bands.last().unwrap().dst.left
        && m.bands[0].dst.right == m.bands.last().unwrap().dst.right
    {
        return Err("no deformation".into());
    }
    if m.update(shifted(-130, 32), false, s, frame(220))? {
        return Err("did not settle".into());
    }
    let dest = m.target.0;
    drop(m);
    if unsafe { IsWindow(Some(dest)).as_bool() || GetWindowLongPtrW(h, GWL_EXSTYLE) != original }
        || rect_of(h) != Some(b)
    {
        return Err("native cleanup".into());
    }
    Ok(format!(
        "Native DWM: {} independent bands / first frame {init:.2} ms / mean update {ms:.2} ms, pause + resume, no changes to source.\n",
        ids.len()
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_gaps_at_negative_origin_or_high_dpi() {
        for h in [97, 410, 1080, 2160] {
            let pad = 55;
            let weights = (0..h)
                .map(|y| {
                    let x = y as f32 / h as f32;
                    (x * x, x)
                })
                .collect::<Vec<_>>();
            for delta in [(0., 0.), (55., 55.), (-55., -55.), (-29., 51.), (17., -5.)] {
                let mut bottom = None;
                for i in 0..72 {
                    let y = i * h / 72;
                    let src = at(0, y, 1311, (i + 1) * h / 72 - y);
                    let dst = destination(src, pad, &weights, delta);
                    assert!(
                        dst.left >= 0
                            && dst.right <= src.right + pad * 2
                            && dst.left <= pad
                            && dst.right >= src.right + pad
                    );
                    assert!(dst.top >= 0 && dst.bottom <= h + 2 * pad && height(dst) > 0);
                    if let Some(last) = bottom {
                        assert_eq!(last, dst.top);
                    }
                    bottom = Some(dst.bottom);
                    if delta == (0., 0.) {
                        assert_eq!(dst, at(pad, pad + y, 1311, height(src)));
                    }
                }
            }
        }
        assert!(moved(at(40, 30, 1400, 880), at(-1840, 50, 1400, 880)));
        assert!(!moved(at(40, 30, 1400, 880), at(30, 30, 1410, 880)));
    }
}

// Exercises the same out-of-process WinEvent notifications as custom title
// bars. No keyboard/mouse injection, focus changes or visible test windows.
#[cfg(test)]
mod process_check {
    use super::*;
    use std::{os::windows::process::CommandExt, process::Command};
    fn messages() {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    fn fixture(title: &str) -> TestResult {
        let x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } - 4096;
        let h = Target(unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                &HSTRING::from(title),
                WS_POPUP | WINDOW_STYLE(6),
                x,
                0,
                1200,
                830,
                None,
                None,
                None,
                None,
            )?
        });
        for i in 0..123 {
            let shift = if i < 24 {
                0
            } else if i < 87 {
                (i - 24) * 5
            } else {
                310
            };
            unsafe {
                SetWindowPos(
                    h.0,
                    Some(HWND_BOTTOM),
                    x + shift,
                    80 + shift / 5,
                    1200,
                    if i < 105 { 830 } else { 890 },
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )?;
                let _ = UpdateWindow(h.0);
            }
            messages();
            std::thread::sleep(Duration::from_millis(14));
        }
        Ok(())
    }
    #[test]
    #[ignore = "two-process diagnostic with the pinned Jelly plugin"]
    fn native_custom_drag() -> TestResult {
        if let Ok(title) = std::env::var("LUMA_FIXTURE_TITLE") {
            return fixture(&title);
        }
        TESTING.set(true);
        let _apt = platform::Apartment::new()?;
        let _controller = Target(controller(true)?);
        let mut s = crate::showcase::fixture();
        s.pref.plugins[3] = true;
        s.pref.motion = true;
        s.init_plugins();
        assert!(s.flexible());
        let title = format!("Luma.Jelly.Check.{}", std::process::id());
        let mut child = Command::new(std::env::current_exe()?)
            .args(["native_custom_drag", "--ignored", "--nocapture"])
            .creation_flags(0x08000000)
            .env("LUMA_FIXTURE_TITLE", &title)
            .spawn()?;
        let start = Instant::now();
        let h = loop {
            messages();
            if let Ok(h) = unsafe { FindWindowW(w!("STATIC"), &HSTRING::from(title.as_str())) }
                && rescue::pid_of(h) == child.id()
                && unsafe { IsWindowVisible(h) }.as_bool()
            {
                break h;
            }
            if start.elapsed().as_secs() > 5 {
                return Err("fixture did not start".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut follow = Follower::default();
        follow.watch(h);
        assert!(follow.hook.is_some());
        let mut events = 0;
        let mut shown = 0;
        let mut seen = None;
        let mut resized = false;
        let mut source_width = 0;
        let mut source_height = 0;
        let mut count = 0;
        while start.elapsed().as_secs() < 6 && child.try_wait()?.is_none() {
            messages();
            if DIRTY.replace(HWND::default()) == h {
                events += 1;
            }
            if let Some(rc) = rect_of(h) {
                follow.advance(h, rc, true, &s, &[], Instant::now());
                if let Some(m) = &follow.mirror {
                    assert!(m.position.is_some());
                    let target = m.target.0;
                    if let Some(old) = seen {
                        assert_eq!(old, target, "overlay was replaced mid-drag");
                    }
                    seen = Some(target);
                    let src = m.bands.last().unwrap().src;
                    source_width = src.right;
                    source_height = src.bottom;
                    count = m.bands.len();
                    shown += 1;
                }
                if height(rc) == 890 && seen.is_some() {
                    assert!(follow.mirror.is_none(), "stretch during resize");
                    resized = true;
                }
            }
            std::thread::sleep(Duration::from_millis(6));
        }
        assert!(child.wait()?.success());
        eprintln!(
            "Cross-process movement: {events} event batches, {shown} samples, {source_width}x{source_height}, {count} bands"
        );
        assert!(events > 4 && shown > 8 && resized);
        assert_eq!((source_width, source_height), (1200, 830));
        follow.reset();
        assert!(!unsafe { IsWindow(Some(seen.unwrap())) }.as_bool());
        Ok(())
    }
}
