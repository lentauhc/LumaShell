//! One live image per drag. Windows still owns the actual move loop, input
//! and snapping. Only the temporary presentation is driven by this module.
pub(in crate::host::session) mod opacity;
mod transitions;
pub(in crate::host::session) use transitions::{External, notice};
#[cfg(test)]
mod visual;
mod worker;
use super::*;
use std::time::{Duration, Instant};
use windows::Win32::{System::Threading::GetCurrentProcessId, UI::Accessibility::*};
pub(in crate::host::session) use worker::Worker;

struct Drag<'a> {
    controller: HWND,
    plugins: &'a plugins::Plugins,
    strength: u8,
    screens: &'a [Display],
}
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
    fn listen(event: u32, tid: u32, pid: u32, flags: u32) -> Option<Self> {
        // Subscribe only to the foreground UI thread. This also covers custom
        // title bars that never enter the standard Windows move/size loop.
        let h = unsafe {
            SetWinEventHook(
                event,
                event,
                None,
                Some(location),
                pid,
                tid,
                WINEVENT_OUTOFCONTEXT | flags,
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
        && rect_of(source) == Some(b)
        && visible.left.abs_diff(b.left) <= width(b).abs_diff(w)
        && visible.top.abs_diff(b.top) <= height(b).abs_diff(h)
    {
        return visible;
    }
    at(b.left + (width(b) - w) / 2, b.top, w, h)
}

// The leading edge stays under the pointer. Translate each strip as a
// whole rather than stretching it across the original, which duplicated
// vertical dividers, text and the bottom corners on rapid direction changes.
fn destination(src: RECT, pad: i32, weights: &[(f32, f32)], delta: (f32, f32)) -> RECT {
    let (dx, dy) = delta;
    let lag = (dx * weights[((src.top + src.bottom - 1) / 2) as usize].0).round() as i32;
    let vertical = |y: i32| {
        let weight = if y as usize >= weights.len() {
            1.
        } else {
            weights[y as usize].1
        };
        pad + y + (dy * 0.72 * weight).round() as i32
    };
    RECT {
        left: pad + lag,
        right: pad + src.right + lag,
        top: vertical(src.top),
        bottom: vertical(src.bottom),
    }
}
// DWM can composite halfway through these independent thumbnail updates.
// All shared edges travel in the same direction. Extend the strip gaining
// pixels before retracting its neighbour, including on the way back to rest.
fn band_order(count: usize, last_y: f32, next_y: f32) -> impl Iterator<Item = usize> {
    (0..count).map(move |i| if next_y < last_y { count - 1 - i } else { i })
}
fn band_count(height: i32) -> i32 {
    // A short window can bend just as far as a long one. Keep the edge
    // smooth on dialogs without increasing the budget for large windows.
    (height / 5).clamp(8, 32)
}

// Field order matters. Restore source opacity before dropping the live
// relationships and finally their destination, including all error paths.
struct Mirror {
    lease: Option<opacity::Lease>,
    source: HWND,
    bands: Vec<Strip>,
    target: Target,
    spring: Spring,
    offset: POINT,
    deadline: Option<Instant>,
    interval: Duration,
    resting: bool,
    last_y: f32,
    position: Option<POINT>,
    z: HWND,
}
impl Drop for Mirror {
    fn drop(&mut self) {
        if let Some(lease) = &self.lease
            && lease.reveal()
        {
            // Removing the layered style can wait for the source's message
            // loop. Hide the mirror before that wait, particularly on snap.
            unsafe {
                let _ = ShowWindow(self.target.0, SW_HIDE);
            }
        }
    }
}
impl Mirror {
    fn new(source: HWND, b: RECT, env: &Drag) -> Result<Self> {
        let target = Target(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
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
        // b is the previous event position, possibly hundreds of pixels
        // away. DWM reports *current* absolute screen coordinates. Only the
        // non-client inset belongs in the permanent offset.
        let current = rect_of(source).ok_or(Error::from(E_FAIL))?;
        if (width(current), height(current)) != (width(b), height(b)) {
            return Err(E_FAIL.into());
        }
        let visible = thumbnail_frame(source, current, size);
        let offset = POINT {
            x: visible.left - current.left,
            y: visible.top - current.top,
        };
        let frame = at(b.left + offset.x, b.top + offset.y, w, h);
        let dpi = unsafe { GetDpiForWindow(source) }.max(96);
        let pad = ((dpi as f32 / 96. * [13., 21., 30.][env.strength.min(2) as usize]) as i32)
            .min(w / 5)
            .min(h / 4)
            .clamp(8, 52);
        let spring = Spring::sampled(frame, env.strength, pad, |k, t| env.plugins.sample(3, k, t));
        // Upload one blank backing surface. DWM keeps the actual window
        // content live and protected and shares all bands with one source.
        let (cw, ch) = (w + 2 * pad, h + 2 * pad);
        let mut blank = Dib::new(cw, ch)?;
        // Fast memset, one upload per drag, no screen capture or image copies
        // on subsequent frames. A nonzero alpha keeps DWM composition active.
        blank.pixels().fill(1);
        blank.present(target.0, at(visible.left - pad, visible.top - pad, cw, ch))?;
        drop(blank);
        let count = band_count(h);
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
            lease: None,
            source,
            bands,
            target,
            spring,
            offset,
            deadline: None,
            interval: refresh_interval(b),
            resting: false,
            last_y: 0.,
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
    fn follow(&mut self, b: RECT, show: bool) -> Result<()> {
        let p = POINT {
            x: b.left + self.offset.x - self.spring.margin,
            y: b.top + self.offset.y - self.spring.margin,
        };
        if self.position == Some(p) {
            return Ok(());
        }
        let mut flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        if self.position.is_some() || !show {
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
    fn place_strip(&mut self, index: usize, delta: (f32, f32)) -> Result<()> {
        let pad = self.spring.margin;
        let band = &mut self.bands[index];
        let dst = destination(band.src, pad, &self.spring.weights, delta);
        if band.dst == dst {
            return Ok(());
        }
        let flags = if self.deadline.is_some() {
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
                    // The source RECT includes the invisible resize
                    // border even when DWM reports the smaller visible size.
                    rcSource: at(
                        band.src.left + self.offset.x,
                        band.src.top + self.offset.y,
                        width(band.src),
                        height(band.src),
                    ),
                    fVisible: true.into(),
                    opacity: 255,
                    ..Default::default()
                },
            )?;
        }
        band.dst = dst;
        Ok(())
    }
    fn update(&mut self, b: RECT, held: bool, env: &Drag, now: Instant) -> Result<bool> {
        if let Some(lease) = &mut self.lease {
            lease.maintain(now)?;
        }
        if self.position.is_some() {
            self.follow(b, true)?;
        }
        if !self.resting && self.deadline.is_some_and(|due| now < due) {
            return Ok(true);
        }
        let rc = at(
            b.left + self.offset.x,
            b.top + self.offset.y,
            width(b),
            height(b),
        );
        let delta = self
            .spring
            .step(now, rc, |k, t| env.plugins.sample(3, k, t));
        if delta.is_none() && self.resting {
            return Ok(held);
        }
        self.resting = delta.is_none();
        let delta = delta.unwrap_or_default();
        for index in band_order(self.bands.len(), self.last_y, delta.1) {
            self.place_strip(index, delta)?;
        }
        self.last_y = delta.1;
        if self.position.is_none() {
            let live = unsafe { IsWindowVisible(self.source) }.as_bool();
            let still_dragging = || {
                TESTING.get() || (unsafe { GetForegroundWindow() } == self.source && button_down())
            };
            if !TESTING.get() && (!live || !still_dragging()) {
                return Ok(false);
            }
            if live {
                self.lease = Some(opacity::Lease::prepare(self.source, env.controller)?);
            }
            // At setup the mouse may already have moved several hundred
            // pixels. Re-read the authoritative bounds before showing.
            let latest = if live {
                rect_of(self.source).ok_or(Error::from(E_FAIL))?
            } else {
                b
            };
            if (width(latest), height(latest)) != (width(b), height(b)) {
                return Err(E_FAIL.into());
            }
            if live && (!still_dragging() || !unsafe { IsWindowVisible(self.source) }.as_bool()) {
                return Ok(false);
            }
            self.follow(latest, live)?;
            if let Some(lease) = &self.lease {
                lease.fade()?;
            }
        }
        let base = self.deadline.unwrap_or(now).min(now);
        self.deadline = Some(next_tick(base, now, self.interval));
        Ok(held || !self.resting)
    }
}

fn eligible(h: HWND, rc: RECT, screens: &[Display]) -> bool {
    unsafe {
        if h.is_invalid()
            || !IsWindowVisible(h).as_bool()
            || IsIconic(h).as_bool()
            || IsZoomed(h).as_bool()
            || !(72..=8192).contains(&width(rc))
            || !(64..=8192).contains(&height(rc))
            || IsHungAppWindow(h).as_bool()
        {
            return false;
        }
        let style = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        if style.contains(WS_CHILD)
            || !opacity::supported(h, ex)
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

fn button_down() -> bool {
    unsafe {
        let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(button.0 as i32) < 0
    }
}
fn likely_drag(h: HWND, b: RECT) -> bool {
    if TESTING.get() {
        return true;
    }
    // Native move/size and custom title bars can both use mouse capture.
    let mut gui = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let tid = GetWindowThreadProcessId(h, None);
        if GetGUIThreadInfo(tid, &mut gui).is_ok()
            && (gui.hwndMoveSize == h || gui.hwndCapture == h)
        {
            return true;
        }
    }
    let p = pointer();
    (b.left - 12..b.right + 12).contains(&p.x) && (b.top - 12..b.bottom + 12).contains(&p.y)
}
#[derive(Default)]
struct Follower {
    target: HWND,
    pid: u32,
    hook: Option<Hook>,
    previous: Option<RECT>,
    mirror: Option<Mirror>,
    blocked: bool,
    pressed: bool,
}
impl Follower {
    fn reset(&mut self) {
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
        self.hook = Hook::listen(
            EVENT_OBJECT_LOCATIONCHANGE,
            tid,
            pid,
            WINEVENT_SKIPOWNPROCESS,
        );
    }
    fn tick(&mut self, env: &Drag, h: HWND, held: bool) {
        if self.target != h {
            self.watch(h);
        }
        if self.pid == 0 {
            return;
        }
        let dirty = DIRTY.replace(HWND::default()) == h;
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
        self.advance(h, rc, held, env, Instant::now());
    }
    fn advance(&mut self, h: HWND, rc: RECT, held: bool, env: &Drag, now: Instant) {
        let Some(prev) = self.previous.replace(rc) else {
            return;
        };
        if !held {
            self.blocked = false;
        }
        if width(prev) != width(rc) || height(prev) != height(rc) {
            // Resizing, snapping and changing DPI use the original compositor.
            self.mirror = None;
            self.blocked = held;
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
            if self.blocked
                || !held
                || !moved(prev, rc)
                || !likely_drag(h, rc)
                || !eligible(h, rc, env.screens)
            {
                return;
            }
            self.mirror = Mirror::new(h, prev, env).ok();
            self.blocked = self.mirror.is_none();
        }
        if let Some(m) = &mut self.mirror {
            match m.update(rc, held, env, now) {
                Ok(true) => (),
                Ok(false) => self.mirror = None,
                Err(_) => {
                    self.mirror = None;
                    self.blocked = held;
                }
            }
        }
    }
    fn delay(&self) -> u32 {
        if let Some(m) = &self.mirror
            && !m.resting
        {
            return m.deadline.map_or(1, |due| {
                due.saturating_duration_since(Instant::now())
                    .as_micros()
                    .div_ceil(1000)
                    .max(1) as u32
            });
        }
        if self.pressed { 24 } else { u32::MAX }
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
    let env = Drag {
        controller: h,
        plugins: &s.plugins,
        strength: s.pref.jelly_strength,
        screens: &[],
    };
    let mut m = Mirror::new(h, b, &env)?;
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
        if !m.update(shifted(x as i32, y as i32), true, &env, frame(i))? {
            return Err("drag expired early".into());
        }
        for pair in m.bands.windows(2) {
            if pair[0].dst.bottom != pair[1].dst.top {
                return Err("visible seam".into());
            }
        }
    }
    let ms = began.elapsed().as_secs_f32() * 1000. / 90.;
    m.update(b, true, &env, frame(91))?;
    if !m.update(b, true, &env, frame(150))? || !m.resting {
        return Err("did not park while held".into());
    }
    if !m.update(shifted(-130, 32), true, &env, frame(151))? || m.resting {
        return Err("no restart".into());
    }
    if m.bands[0].dst.left == m.bands.last().unwrap().dst.left
        && m.bands[0].dst.right == m.bands.last().unwrap().dst.right
    {
        return Err("no deformation".into());
    }
    if m.update(shifted(-130, 32), false, &env, frame(220))? {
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
    fn every_partial_drag_update_keeps_the_window_solid() {
        // The compositor can present *between* two property changes. Check
        // every possible prefix, even if the final rectangles meet exactly.
        let mut worst_gap = 0;
        let mut frames = 0;
        for h in [64, 97, 136, 277, 632, 960, 1080, 1440, 2160, 4320] {
            let weights = (0..h)
                .map(|y| {
                    let t = y as f32 / (h - 1) as f32;
                    (t * t * (2.65 - 1.65 * t), t * (0.48 + 0.52 * t))
                })
                .collect::<Vec<_>>();
            let count = band_count(h);
            let sources = (0..count)
                .map(|i| {
                    let y = i * h / count;
                    at(0, y, 950, (i + 1) * h / count - y)
                })
                .collect::<Vec<_>>();
            for pad in [13, 21, 30, 52].map(|p| p.min(h / 4)) {
                let render = |i: usize, y: f32| destination(sources[i], pad, &weights, (-y, y));
                let mut current = (0..sources.len())
                    .map(|i| render(i, 0.))
                    .collect::<Vec<_>>();
                let mut last_y = 0.;
                let max = pad as f32;
                for y in [max, max - 1., max - 2., -max, max, -max, 0., -1., 1., 0.] {
                    for i in band_order(sources.len(), last_y, y) {
                        current[i] = render(i, y);
                        frames += 1;
                        for pair in current.windows(2) {
                            let (a, b) = (pair[0], pair[1]);
                            worst_gap = worst_gap.max(b.top - a.bottom);
                            assert!(a.left < b.right && b.left < a.right);
                        }
                    }
                    assert!(current.windows(2).all(|p| p[0].bottom == p[1].top));
                    last_y = y;
                }
            }
        }
        assert_eq!(
            worst_gap, 0,
            "uncovered scanlines across {frames} intermediate states"
        );
    }
    #[test]
    fn keep_dialog_edges_smooth() {
        assert_eq!(band_count(277), band_count(830));
        assert_eq!(band_count(2160), 32);
    }
    #[test]
    fn no_gaps_at_negative_origin_or_high_dpi() {
        for h in [64, 97, 129, 277, 410, 1080, 2160] {
            assert!(band_count(h) <= 32);
            let pad = (h / 4).min(52);
            let weights = (0..h)
                .map(|y| {
                    let x = y as f32 / h as f32;
                    (x * x, x)
                })
                .collect::<Vec<_>>();
            for delta in [
                (0f32, 0f32),
                (55., 55.),
                (-55., -55.),
                (-29., 51.),
                (17., -5.),
            ] {
                let mut bottom = None;
                let count = band_count(h);
                let delta = (
                    delta.0.clamp(-(pad as f32), pad as f32),
                    delta.1.clamp(-(pad as f32), pad as f32),
                );
                for i in 0..count {
                    let y = i * h / count;
                    let src = at(0, y, 1311, (i + 1) * h / count - y);
                    let dst = destination(src, pad, &weights, delta);
                    assert!(
                        dst.left >= 0
                            && dst.right <= src.right + pad * 2
                            && width(dst) == width(src)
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
            // Keep processing synchronous style notifications as a real
            // Windows drag loop does. Sleeping for 14 ms here twice adds
            // two artificial frames to the startup timing. Keep the slow
            // variant to exercise a deliberately unresponsive source too.
            messages();
            let period = Duration::from_millis(14);
            if std::env::var_os("LUMA_TEST_SLOW_PUMP").is_some() {
                std::thread::sleep(period);
            } else {
                let stamp = Instant::now();
                while let Some(left) = period.checked_sub(stamp.elapsed()) {
                    unsafe {
                        MsgWaitForMultipleObjectsEx(
                            None,
                            left.as_millis().max(1) as u32,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        );
                    }
                    messages();
                }
            }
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
        let original = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
        eprintln!(
            "initial class={:X} ex={original:X} supported={} eligible={}",
            unsafe { GetClassLongPtrW(h, GCL_STYLE) },
            opacity::supported(h, WINDOW_EX_STYLE(original as u32)),
            eligible(h, rect_of(h).unwrap(), &[])
        );
        // Simulate a lost renderer. The guard must release only our marker,
        // including when the actual source belongs to a second process.
        let lease = opacity::Lease::prepare(h, _controller.0)?;
        lease.fade()?;
        opacity::recover(std::process::id().wrapping_add(1));
        assert_ne!(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }, original);
        opacity::recover(std::process::id());
        assert_eq!(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }, original);
        drop(lease);
        if std::env::var_os("LUMA_TEST_JELLY_WORKER").is_some() {
            worker::check(_controller.0, h, child.id(), original)?;
            assert!(child.wait()?.success());
            return Ok(());
        }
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
        let mut timed = Vec::new();
        let mut first = Duration::ZERO;
        while start.elapsed().as_secs() < 6 && child.try_wait()?.is_none() {
            messages();
            if DIRTY.replace(HWND::default()) == h {
                events += 1;
            }
            if let Some(rc) = rect_of(h) {
                let env = Drag {
                    controller: _controller.0,
                    plugins: &s.plugins,
                    strength: s.pref.jelly_strength,
                    screens: &[],
                };
                let previous = follow.mirror.as_ref().and_then(|m| m.deadline);
                let began = Instant::now();
                follow.advance(h, rc, true, &env, began);
                if let Some(m) = &follow.mirror {
                    let spent = began.elapsed();
                    if shown == 0 {
                        first = spent;
                    } else if m.deadline != previous {
                        timed.push(spent);
                    }
                    assert!(m.position.is_some());
                    assert!(m.lease.is_some());
                    assert!(m.bands.len() <= 32);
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
                    assert_eq!(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }, original);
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
        timed.sort();
        assert!(timed.len() >= 8);
        eprintln!(
            "CPU-side submission, first {first:?}, {} frames, mean {:?}, p95 {:?}, max {:?}",
            timed.len(),
            timed.iter().sum::<Duration>() / timed.len() as u32,
            timed[timed.len() * 95 / 100],
            timed.last().unwrap()
        );
        assert_eq!((source_width, source_height), (1200, 830));
        follow.reset();
        assert!(!unsafe { IsWindow(Some(seen.unwrap())) }.as_bool());
        Ok(())
    }
}
