//! In-process window animation and the spring shared with the native window
//! follower. A drag owns one surface, including pauses before mouse-up.
mod flight;
mod frost;
pub(super) mod native;
use self::Kind::*;
use super::*;
use crate::transition::{Style as MotionStyle, smooth};
use flight::Flight;
use std::collections::VecDeque;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Open,
    Close,
    Fold,
    Restore,
    Jelly,
}
impl State {
    pub(super) fn flexible(&self) -> bool {
        self.pref.motion && self.plugins.active(3)
    }
}

struct Layer {
    hwnd: HWND,
    cloaked: Option<HWND>,
    dib: Option<Dib>,
}
impl Layer {
    fn new(bounds: RECT, kind: Kind, gpu: bool) -> Result<Self> {
        let (w, h) = (width(bounds), height(bounds));
        let dib = if !gpu { Some(Dib::new(w, h)?) } else { None };
        // During entry, a fast second click must not land in the application
        // underneath. Movement itself uses the client's existing mouse capture.
        let mut style = WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | if gpu {
                WS_EX_NOREDIRECTIONBITMAP
            } else {
                WS_EX_LAYERED
            };
        if matches!(kind, Close | Fold) {
            style |= WS_EX_TRANSPARENT;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                style,
                PANEL_CLASS,
                w!(""),
                WS_POPUP,
                bounds.left,
                bounds.top,
                w,
                h,
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        Ok(Self {
            hwnd,
            cloaked: None,
            dib,
        })
    }
    fn cover(&mut self, client: HWND) -> Result<()> {
        // An empty window region still leaves the acrylic/restore rectangle
        // behind. Hide all DWM visuals associated with the original together.
        Self::cloak(client, true)?;
        self.cloaked = Some(client);
        Ok(())
    }
    // This applies exclusively to a Luma client. Keep the HWND and mouse
    // capture alive, while removing its rectangular DWM shadow as one unit.
    fn cloak(client: HWND, on: bool) -> Result<()> {
        let value = BOOL::from(on);
        unsafe {
            DwmSetWindowAttribute(
                client,
                DWMWA_CLOAK,
                (&value as *const BOOL).cast(),
                size_of::<BOOL>() as u32,
            )
        }
    }
    fn reveal(&self) -> Result<()> {
        if !TESTING.get() {
            unsafe {
                if !IsWindowVisible(self.hwnd).as_bool() {
                    SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOMOVE,
                    )?;
                }
            }
        }
        Ok(())
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            if let Some(h) = self.cloaked.take() {
                let _ = Self::cloak(h, false);
                // Hide the overlay in the same compositor update. Waiting
                // for DWM here blends two copies of the translucent client.
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Sample only two solid diagnostic colors through a real minimized/restored
/// client, including the fully transparent first frame and the handoff.
#[cfg(test)]
pub(super) fn check_client_transition(
    v: &mut View,
    d: Display,
    s: &mut State,
    art: &Art,
    sample: impl Fn(u32) -> Result<u32>,
) -> TestResult {
    s.pref.plugins[2] = true;
    s.pref.motion = true;
    s.pref.use_animations = true;
    s.init_plugins();
    v.set_transitions(true);
    let pair = || -> Result<[u32; 2]> { Ok([sample(0xff0000)?, sample(0x0000ff)?]) };
    let diff = |p: [u32; 2]| {
        (p[0] & 255)
            .abs_diff(p[1] & 255)
            .min((p[1] >> 16).abs_diff(p[0] >> 16))
    };
    let mut device = Default::default();
    if matches!(
        std::env::var("LUMA_TEST_VIEW").as_deref(),
        Ok("frost" | "frost-settings")
    ) {
        s.pref.plugins[3] = true;
        s.init_plugins();
        let clear = pair()?;
        for theme in [1, 0] {
            s.pref.theme = theme;
            s.pref.style.finish = 1;
            v.paint(s, d, art)?;
            let _ = pair()?;
            let before = pair()?;
            let native = [sample(0x000000)?, sample(0x888888)?, sample(0xffffff)?];
            let _ = pair()?;
            let mut fx = Effect::begin(v, d, s, art, Jelly, &mut device)?;
            unsafe {
                SetWindowPos(
                    fx.layer.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )?;
            }
            assert!(fx.render(s, Some(v.rc), true)?);
            let held = pair()?;
            let Frames::Elastic(spring, source) = &mut fx.frame else {
                unreachable!()
            };
            spring.render(source, &mut fx.layer, v.rc, (-8., 7.))?;
            let bent = pair()?;
            let live = [sample(0x000000)?, sample(0x888888)?, sample(0xffffff)?];
            eprintln!("margin tones {theme} still={native:x?} jelly={live:x?}");
            let b = v.rc;
            // A solid background alone cannot reveal a blur extending into
            // the margins. Check high-contrast stripes just off both sides
            // and underneath, including space exposed by a reverse bend.
            for delta in [(-30., 22.), (26., -24.), (0., 0.), (-8., 7.)] {
                spring.render(source, &mut fx.layer, b, delta)?;
                let _ = sample(0xff0000)?;
                let rows = spring.rows(delta);
                let bottom = b.top + rows.len() as i32;
                let dc = unsafe { GetDC(None) };
                let mut points = Vec::new();
                for (y, (x, _)) in rows.enumerate().step_by(37) {
                    let x = b.left + x as i32 - spring.margin;
                    points.extend([
                        (x - 2, b.top + y as i32),
                        (x + width(b) + 1, b.top + y as i32),
                    ]);
                }
                for x in (b.left..b.right).step_by(39) {
                    points.push((x, bottom + 2));
                }
                let mismatches: Vec<_> = points
                    .into_iter()
                    .filter_map(|(x, y)| {
                        let expected = if (x - b.left).rem_euclid(8) < 4 {
                            0xff
                        } else {
                            0xff0000
                        };
                        let color = unsafe { GetPixel(dc, x, y) }.0;
                        (color != expected).then_some((x - b.left, y - b.top, color))
                    })
                    .collect();
                unsafe {
                    ReleaseDC(None, dc);
                }
                assert!(
                    mismatches.is_empty(),
                    "Jelly spill {delta:?} {mismatches:x?}"
                );
            }
            let _ = sample(0x00ff00)?;
            let green = sample(0x00ff00)?;
            let outside = unsafe {
                let dc = GetDC(None);
                let edges = [
                    (b.left - 24, b.top + 60),
                    (b.right + 24, b.bottom - 20),
                    (b.left + 90, b.bottom + 30),
                    (b.right - 60, b.bottom + 62),
                    (b.right + 12, b.top + 12),
                ];
                let p = edges.map(|(x, y)| GetPixel(dc, x, y).0);
                ReleaseDC(None, dc);
                p
            };
            eprintln!("margin {theme}: {outside:x?}");
            let mut submit = Vec::with_capacity(44);
            for i in 0..44 {
                let t = i as f32 * 0.3;
                let start = Instant::now();
                spring.render(source, &mut fx.layer, b, (t.sin() * 32., t.cos() * 24.))?;
                submit.push(start.elapsed().as_micros());
                unsafe {
                    DwmFlush()?;
                }
            }
            submit.sort_unstable();
            eprintln!(
                "frost {theme} frame submission in us p50={} p95={} max={}",
                submit[22], submit[41], submit[43]
            );
            drop(fx);
            let _ = sample(0xff0000)?;
            let after = pair()?;
            eprintln!(
                "frost {theme}: clear={clear:x?} before={before:x?} held={held:x?} bent={bent:x?} green={green:x} after={after:x?}"
            );
            assert!(
                diff(clear) > 40 && diff(before) < 15,
                "test requires DWM acrylic"
            );
            assert!(
                (green >> 8 & 255) > (bent[1] >> 8 & 255) + 10,
                "acrylic replaced by a flat tint"
            );
            for sample in [held, bent, after] {
                assert!(
                    diff(sample).abs_diff(diff(before)) < 15,
                    "lost Frosted during Jelly"
                );
            }
            assert!(
                outside.iter().all(|&p| p == 0x00ff00),
                "Jelly painted outside its silhouette"
            );
        }
        s.pref.style.finish = 0;
        return Ok(());
    }
    for style in [MotionStyle::Fade, MotionStyle::Glide, MotionStyle::Dust] {
        s.pref.window_motion = style;
        unsafe {
            let _ = ShowWindow(v.hwnd, SW_SHOWMINNOACTIVE);
            assert!(IsIconic(v.hwnd).as_bool());
        }
        let mut fx = Effect::begin(v, d, s, art, Restore, &mut device)?;
        unsafe {
            let _ = ShowWindow(v.hwnd, SW_SHOWNOACTIVATE);
            assert!(!IsIconic(v.hwnd).as_bool());
        }
        v.paint(s, d, art)?;
        let Frames::Flight(tex) = &mut fx.frame else {
            unreachable!()
        };
        let mut frame = |t| -> Result<[u32; 2]> {
            tex.paint(&mut fx.layer, s, Restore, t)?;
            unsafe {
                SetWindowPos(
                    fx.layer.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )?;
            }
            pair()
        };
        let blank = frame(0.)?;
        let half = frame(0.5)?;
        let end = frame(1.)?;
        let gpu = fx.accelerated();
        if std::env::var("LUMA_TEST_VIEW").as_deref() == Ok("timing") {
            let mut shown = vec![];
            let mut ticks = vec![];
            while fx.render(s, Some(v.rc), false)? {
                if let Frames::Flight(f) = &fx.frame
                    && let Some(pair) = f.shown()
                    && shown.last() != Some(&pair)
                {
                    shown.push(pair);
                }
                if ticks.len() < fx.frames() as usize {
                    ticks.push(Instant::now());
                }
                std::thread::sleep(fx.delay());
            }
            let mut gaps: Vec<_> = ticks
                .windows(2)
                .map(|p| p[1].duration_since(p[0]).as_secs_f64() * 1e3)
                .collect();
            gaps.sort_by(f64::total_cmp);
            let summary: Vec<_> = shown
                .windows(2)
                // The three held diagnostic colors above are intentionally
                // sampled for several refreshes. Only time the moving image.
                .filter(|p| p[0].0 > 3)
                .map(|p| (p[1].0.wrapping_sub(p[0].0), p[1].1.wrapping_sub(p[0].1)))
                .collect();
            let extra: u32 = summary.iter().map(|&(p, v)| v.saturating_sub(p)).sum();
            let displayed: u32 = summary.iter().map(|v| v.0).sum();
            let refreshes: u32 = summary.iter().map(|v| v.1).sum();
            eprintln!(
                "{style:?} budget={:.2}ms renders={} gap95={:.2}ms max={:.2}ms DXGI observed={displayed} refreshes={refreshes} extra_refreshes={extra}",
                fx.frame_ms(),
                ticks.len(),
                gaps[gaps.len() * 95 / 100],
                gaps[gaps.len() - 1]
            );
        }
        drop(fx);
        let after = pair()?;
        eprintln!(
            "{style:?} gpu={gpu} start={blank:06X?} half={half:06X?} end={end:06X?} restored={after:06X?}"
        );
        assert!(diff(blank) > 235, "rectangular backing left at restore");
        assert!(diff(end) > 30 && diff(after) > 30, "lost glass");
        assert!(diff(end).abs_diff(diff(after)) < 25, "opacity jumped");
        if style == MotionStyle::Fade {
            assert!(diff(half) > diff(end) + 15 && diff(half) + 15 < diff(blank));
        }
    }
    Ok(())
}

struct Spring {
    last: POINT,
    impulses: VecDeque<(Instant, f32, f32)>,
    bend: Option<(Instant, (f32, f32))>,
    weights: Vec<(f32, f32)>,
    strength: u8,
    margin: i32,
}
impl Spring {
    fn new(b: RECT, s: &State, margin: i32) -> Self {
        Self::sampled(b, s.pref.jelly_strength, margin, |k, t| {
            s.plugins.sample(3, k, t)
        })
    }
    fn sampled(b: RECT, strength: u8, margin: i32, curve: impl Fn(u32, f32) -> f32) -> Self {
        let rows = height(b);
        let weights = (0..rows)
            .map(|y| {
                let depth = y as f32 / (rows - 1).max(1) as f32;
                (curve(0, depth), curve(1, depth))
            })
            .collect();
        Self {
            last: POINT {
                x: b.left,
                y: b.top,
            },
            impulses: VecDeque::with_capacity(49),
            bend: None,
            weights,
            strength: strength.min(2),
            margin,
        }
    }
    fn step(
        &mut self,
        now: Instant,
        b: RECT,
        response: impl Fn(u32, f32) -> f32,
    ) -> Option<(f32, f32)> {
        let dx = self.last.x.saturating_sub(b.left);
        let dy = self.last.y.saturating_sub(b.top);
        self.last = POINT {
            x: b.left,
            y: b.top,
        };
        let gain = [0.21, 0.38, 0.58][self.strength as usize];
        if dx != 0 || dy != 0 {
            self.impulses
                .push_back((now, dx as f32 * gain, dy as f32 * gain));
        }
        // Each movement is a step input. Sum the analytic step responses,
        // allowing the bottom edge to overshoot after the mouse stops.
        while self.impulses.len() > 48
            || self
                .impulses
                .front()
                .is_some_and(|e| now.duration_since(e.0).as_secs_f32() > 0.68)
        {
            self.impulses.pop_front();
        }
        let Some(&(stamp, _, _)) = self.impulses.back() else {
            self.bend = None;
            return None;
        };
        let mut delta = (0., 0.);
        for &(at, x, y) in &self.impulses {
            let w = response(
                2 + self.strength as u32,
                now.duration_since(at).as_secs_f32(),
            );
            delta.0 += x * w;
            delta.1 += y * w;
        }
        let lag = now.duration_since(stamp).as_secs_f32();
        if lag > 0.20 && delta.0.abs().max(delta.1.abs()) < 0.35 {
            self.bend = None;
            self.impulses.clear();
            return None;
        }
        // Bound the stored spring energy, not just the drawn displacement.
        // Otherwise a long fling saturates tanh until the first zero crossing,
        // then flips the trailing edge across the whole margin in one frame.
        let max = self.margin.max(1) as f32;
        let limit = 1.8 * max;
        if delta.0.abs().max(delta.1.abs()) > limit {
            let sx = limit / delta.0.abs().max(limit);
            let sy = limit / delta.1.abs().max(limit);
            for (_, x, y) in &mut self.impulses {
                *x *= sx;
                *y *= sy;
            }
            delta = (delta.0 * sx, delta.1 * sy);
        }
        let mut bend = (max * (delta.0 / max).tanh(), max * (delta.1 / max).tanh());
        if let Some((at, prev)) = self.bend {
            // Only the bend is rate limited. Window position always follows
            // the latest pointer sample, including between rendered frames.
            let dt = now.saturating_duration_since(at).as_secs_f32();
            let travel = max * (dt * 28.).clamp(0.02, 2.);
            bend.0 = bend.0.clamp(prev.0 - travel, prev.0 + travel);
            bend.1 = bend.1.clamp(prev.1 - travel, prev.1 + travel);
        }
        self.bend = Some((now, bend));
        Some(bend)
    }
    fn rows(&self, delta: (f32, f32)) -> impl ExactSizeIterator<Item = (usize, usize)> + '_ {
        let h = self.weights.len();
        let pad = self.margin as usize;
        let len = (h as i32 + (delta.1 * 0.77).round() as i32).max(1) as usize;
        (0..len).map(move |y| {
            let v = y as f32 / (len - 1).max(1) as f32;
            let (wx, wy) = self.weights[(v * (h - 1) as f32).round() as usize];
            let sy = (y as f32 - (len as f32 - h as f32) * wy)
                .round()
                .clamp(0., (h - 1) as f32) as usize;
            let x = ((pad as f32 + wx * delta.0).round() as usize).min(pad * 2);
            (x, sy)
        })
    }
    fn render(
        &self,
        source: &mut ElasticImage,
        layer: &mut Layer,
        b: RECT,
        delta: (f32, f32),
    ) -> Result<()> {
        let source = match source {
            ElasticImage::Glass(surface) => return surface.present(layer.hwnd, self, b, delta),
            ElasticImage::Pixels(pixels) => pixels,
        };
        let w = width(b) as usize;
        let pad = self.margin as usize;
        let stride = (w + 2 * pad) * 4;
        let dib = layer.dib.as_mut().ok_or(E_FAIL)?;
        let target = dib.pixels();
        let rows = self.rows(delta);
        let len = rows.len();
        // Bend each scanline independently. Stretch vertically more at the
        // free edge, with an inverse map that keeps both ends anchored.
        for ((x, sy), row) in rows.zip(target.chunks_exact_mut(stride)) {
            let start = x * 4;
            row[..start].fill(0);
            row[start..start + 4 * w].copy_from_slice(&source[sy * w * 4..(sy + 1) * w * 4]);
            row[start + w * 4..].fill(0);
        }
        // Keep the layered HWND the same size throughout. Resizing this
        // surface for each vertical wobble exposes its old rectangle in DWM.
        target[len * stride..].fill(0);
        let (cw, ch) = dib.size();
        dib.present(
            layer.hwnd,
            at(b.left - self.margin, b.top, cw as i32, ch as i32),
        )
    }
}
enum ElasticImage {
    Pixels(Vec<u8>),
    Glass(Box<frost::Frost>),
}
enum Frames {
    Flight(Box<Flight>),
    Elastic(Spring, ElasticImage),
}
pub(super) struct Effect {
    client: HWND,
    kind: Kind,
    frame: Frames,
    layer: Layer,
    bounds: RECT,
    started: Instant,
    last: Option<Instant>,
    interval: Duration,
    next_frame: Instant,
    frames: u32,
    resting: bool,
}
// The frame clock follows the monitor containing the window. Round deadlines
// from the epoch so a single slow frame cannot push every later frame back.
fn refresh_interval(b: RECT) -> Duration {
    unsafe {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let monitor = MonitorFromRect(&b, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut mi.monitorInfo).as_bool()
            && EnumDisplaySettingsW(
                PCWSTR(mi.szDevice.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
            .as_bool()
            && mode.dmDisplayFrequency >= 30
        {
            return Duration::from_secs_f64(1. / mode.dmDisplayFrequency.min(240) as f64);
        }
    }
    FRAME_INTERVAL
}
fn next_tick(epoch: Instant, now: Instant, step: Duration) -> Instant {
    let frames = now.saturating_duration_since(epoch).as_nanos() / step.as_nanos() + 1;
    epoch + step * frames.min(u32::MAX as u128) as u32
}
fn dock_target(s: &State, d: Display, app: App) -> Point {
    let b = d.rect;
    let scale = d.scale(s);
    if let Some((_, icon)) = s.dock_items.iter().find(|v| v.0 == Icon::Local(app)) {
        return pt(
            b.left as f32 + icon.cx() * scale,
            b.top as f32 + icon.cy() * scale,
        );
    }
    match s.pref.side {
        1 => pt(b.left as f32 + 30., (b.top + b.bottom) as f32 * 0.5),
        2 => pt(b.right as f32 - 30., (b.top + b.bottom) as f32 * 0.5),
        _ => pt((b.left + b.right) as f32 * 0.5, b.bottom as f32 - 30.),
    }
}
impl Effect {
    fn begin(
        v: &mut View,
        d: Display,
        s: &mut State,
        art: &Art,
        kind: Kind,
        device: &mut crate::paint::LauncherDevice,
    ) -> Result<Self> {
        let app = v.role.client().ok_or_else(|| Error::from(E_INVALIDARG))?;
        let b = v.rc;
        let (w, h) = (width(b), height(b));
        if w < 32 || h < 32 || w as i64 * h as i64 > 8_500_000 {
            return Err(E_INVALIDARG.into());
        }
        let target = dock_target(s, d, app);
        let (frame, mut layer) = if kind == Jelly {
            let margin = ((58. * v.scale) as i32).clamp(12, 112).min(h / 3);
            let bounds = at(b.left - margin, b.top, w + margin * 2, h + margin * 2);
            let pixels = flight::software_snapshot(v, d, s, art)?;
            let (layer, source) = if let Backdrop::Frosted(dark) = Backdrop::for_client(s) {
                let layer = Layer::new(bounds, kind, true)?;
                let surface = frost::Frost::new(layer.hwnd, bounds, dark, b, &pixels, device)?;
                (layer, ElasticImage::Glass(Box::new(surface)))
            } else {
                (
                    Layer::new(bounds, kind, false)?,
                    ElasticImage::Pixels(pixels),
                )
            };
            (Frames::Elastic(Spring::new(b, s, margin), source), layer)
        } else {
            let (flight, layer) = Flight::new(v, d, s, art, kind, target, device)?;
            (Frames::Flight(Box::new(flight)), layer)
        };
        if matches!(kind, Open | Restore) {
            layer.cover(v.hwnd)?;
        }
        let interval = refresh_interval(b);
        let started = Instant::now();
        Ok(Self {
            client: v.hwnd,
            kind,
            layer,
            frame,
            bounds: b,
            started,
            last: None,
            next_frame: started,
            interval,
            frames: 0,
            resting: false,
        })
    }
    pub(super) fn delay(&self) -> Duration {
        self.next_frame.saturating_duration_since(Instant::now())
    }
    pub(super) fn frames(&self) -> u32 {
        self.frames
    }
    pub(super) fn accelerated(&self) -> bool {
        self.layer.dib.is_none()
    }
    pub(super) fn frame_ms(&self) -> f32 {
        self.interval.as_secs_f32() * 1000.
    }
    pub(super) fn moving(&self) -> bool {
        !self.resting
    }
    fn render(&mut self, s: &State, current: Option<RECT>, held: bool) -> Result<bool> {
        let now = Instant::now();
        if self.last.is_some() && !self.resting && now < self.next_frame {
            return Ok(true);
        }
        if self.last.is_none() {
            // Initial window creation and the first paint are outside the clock.
            self.started = now;
        }
        self.last = Some(now);
        self.next_frame = next_tick(self.started, now, self.interval);
        self.frames += 1;
        let b = self.bounds;
        match &mut self.frame {
            Frames::Elastic(spring, source) => {
                let Some(rc) = current else { return Ok(false) };
                if width(rc).abs_diff(width(b)) > 1 || height(rc).abs_diff(height(b)) > 1 {
                    return Ok(false);
                }
                let rc = at(rc.left, rc.top, width(b), height(b));
                let delta = spring.step(now, rc, |k, t| s.plugins.sample(3, k, t));
                if delta.is_none() && self.resting {
                    return Ok(held);
                }
                self.resting = delta.is_none() && held;
                spring.render(source, &mut self.layer, rc, delta.unwrap_or_default())?;
                if self.layer.cloaked.is_none() {
                    // Post the first complete frame before suppressing the original.
                    self.layer.reveal()?;
                    Layer::cloak(self.client, true)?;
                    self.layer.cloaked = Some(self.client);
                }
                if !held && delta.is_none() {
                    return Ok(false);
                }
            }
            Frames::Flight(flight) => {
                if matches!(self.kind, Open | Restore) && current != Some(b) {
                    return Ok(false);
                }
                let t = now.duration_since(self.started).as_secs_f32() / flight.duration;
                if t >= 1. {
                    return Ok(false);
                }
                flight.paint(&mut self.layer, s, self.kind, t)?;
            }
        }
        self.layer.reveal()?;
        Ok(true)
    }
}

impl Session {
    pub(super) fn begin_motion(&mut self, idx: usize, kind: Kind) {
        self.motion.take();
        let display = self.views[idx].display;
        if let Some(dock) = self.which(Dock, display) {
            self.views[dock].dock_context(&mut self.host.state);
        }
        let v = &mut self.views[idx];
        let d = self.screens[v.display];
        // Allocation and composition failures degrade to a normal HWND.
        self.motion = Effect::begin(
            v,
            d,
            &mut self.host.state,
            &self.host.art,
            kind,
            &mut self.graphics,
        )
        .ok();
    }
    pub(super) fn animate_clients(&mut self) {
        let s = &self.host.state;
        if !s.transitions() && !s.flexible() {
            self.motion.take();
            self.host.state.leaving = None;
            return;
        }
        let next = self.views.iter().enumerate().find_map(|(i, v)| {
            let app = v.role.client()?;
            let win = s.win(app);
            if s.transitions() {
                if win.is_none()
                    && !v.minimized
                    && s.leaving.as_ref().is_some_and(|l| l.win.app == app)
                {
                    return Some((i, Close));
                }
                if let Some(w) = win
                    && w.minimized != v.minimized
                {
                    return Some((i, if w.minimized { Fold } else { Restore }));
                }
            }
            if s.flexible()
                && self
                    .drag
                    .as_ref()
                    .is_some_and(|drag| drag.hwnd == v.hwnd && drag.edges == 0 && drag.dragged)
                && !self
                    .motion
                    .as_ref()
                    .is_some_and(|f| f.client == v.hwnd && f.kind == Jelly)
                && let Some(w) = win
                && !w.minimized
            {
                let d = self.screens[v.display];
                if d.device(w.b, d.scale(s)) != v.rc {
                    return Some((i, Jelly));
                }
            }
            None
        });
        if let Some((idx, kind)) = next {
            self.begin_motion(idx, kind);
        } else if let Some(fx) = &self.motion {
            let active = if fx.kind == Jelly {
                s.flexible()
            } else {
                s.transitions()
            };
            let keep = fx.kind == Close
                || self.views.iter().any(|v| {
                    v.hwnd == fx.client
                        && v.role.client().is_some_and(|a| {
                            s.win(a).is_some_and(|w| w.minimized == (fx.kind == Fold))
                        })
                });
            if !active || !keep {
                self.motion.take();
            }
        }
        self.host.state.leaving = None;
    }
    pub(super) fn motion_frame(&mut self) -> bool {
        let Some(fx) = &mut self.motion else {
            return false;
        };
        let rc = self
            .views
            .iter()
            .find(|v| v.hwnd == fx.client)
            .map(|v| v.rc);
        let held = self
            .drag
            .as_ref()
            .is_some_and(|d| d.hwnd == fx.client && d.edges == 0);
        if !fx.render(&self.host.state, rc, held).unwrap_or(false) {
            let client = fx.client;
            let covered = fx.layer.cloaked.is_some();
            self.motion.take();
            if covered && let Some(v) = self.views.iter_mut().find(|v| v.hwnd == client) {
                v.render = true;
            }
        }
        true
    }
}

// Exercised only by --shell-check --fx-test with real, hidden windows.
impl Effect {
    pub(super) fn drag_layer(&self) -> (HWND, (u32, u32)) {
        (
            self.layer.hwnd,
            self.layer.dib.as_ref().map_or((0, 0), Dib::size),
        )
    }
    pub(super) fn kind(&self) -> Kind {
        self.kind
    }
    pub(super) fn save_frame(&mut self, path: &Path) -> TestResult {
        let Some(dib) = self.layer.dib.as_mut() else {
            return Ok(());
        };
        let (w, h) = dib.size();
        let mut bytes = dib.pixels().to_vec();
        for p in bytes.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        image::save_buffer(path, &bytes, w, h, image::ColorType::Rgba8)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_deadlines_never_drift() {
        let epoch = Instant::now();
        for hz in [60., 90., 120., 144., 165., 240.] {
            let step = Duration::from_secs_f64(1. / hz);
            for i in 0..100 {
                let late = epoch + step * i + step / 3;
                assert_eq!(next_tick(epoch, late, step), epoch + step * (i + 1));
            }
        }
    }
    #[test]
    fn fast_reversals_are_bounded_at_every_refresh_rate() {
        let b = at(300, 200, 960, 632);
        for hz in [60, 90, 120, 144, 165, 240] {
            for strength in 0..3 {
                let mut spring = Spring::sampled(b, strength, 30, |_, t| t);
                let start = Instant::now();
                let dt = Duration::from_secs_f64(1. / hz as f64);
                let mut last = None::<(f32, f32)>;
                let mut rc = b;
                for i in 0..hz {
                    // Coalesced movements can be bigger than a whole display.
                    let sign = if i % 2 == 0 { 1 } else { -1 };
                    rc = at(sign * 3840, -sign * 2160, width(b), height(b));
                    let next = spring
                        .step(start + dt * i, rc, |_, t| (-10. * t).exp())
                        .unwrap();
                    assert_eq!((spring.last.x, spring.last.y), (rc.left, rc.top));
                    assert!(next.0.abs().max(next.1.abs()) <= 30.);
                    if let Some(p) = last {
                        let distance = (p.0 - next.0).abs().max((p.1 - next.1).abs());
                        assert!(
                            distance <= 30. * 28. / hz as f32 + 0.001,
                            "hz={hz}: {distance}"
                        );
                    }
                    last = Some(next);
                }
                assert!(
                    spring
                        .step(start + Duration::from_secs(2), rc, |_, _| 1.)
                        .is_none()
                );
                assert!(spring.bend.is_none());
            }
        }
    }
    #[test]
    fn spring_rests_without_a_timer() {
        let s = crate::showcase::fixture();
        let rc = at(400, 500, 400, 300);
        let mut spring = Spring::new(rc, &s, 50);
        let now = Instant::now();
        assert!(spring.step(now, rc, |_, _| 1.).is_none());
        let b = at(800, 340, 400, 300);
        let (x, y) = spring.step(now, b, |_, _| 1.).unwrap();
        assert!((-50. ..0.).contains(&x) && y > 0. && y <= 50.);
        assert!(
            spring
                .step(now + Duration::from_secs(1), b, |_, _| 1.)
                .is_none()
        );
    }
}
