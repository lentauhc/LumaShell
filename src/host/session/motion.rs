//! Short-lived compositor for our own client windows only. Capture one frame
//! from the Luma model, never from another process or the screen. The actual
//! HWND keeps focus and capture. No surface or timer survives the transition.
use self::Kind::*;
use super::*;
use crate::paint::Bitmap;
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
    pub(super) fn transitions(&self) -> bool {
        self.pref.motion && self.pref.use_animations && self.plugins.active(2)
    }
    fn flexible(&self) -> bool {
        self.pref.motion && self.plugins.active(3)
    }
}

struct Layer {
    hwnd: HWND,
    clipped: Option<HWND>,
    dib: Dib,
}
impl Layer {
    fn new(w: i32, h: i32, kind: Kind) -> Result<Self> {
        let dib = Dib::new(w, h)?;
        // During entry, a fast second click must not land in the application
        // underneath. Movement itself uses the client's existing mouse capture.
        let mut style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        if matches!(kind, Close | Fold) {
            style |= WS_EX_TRANSPARENT;
        }
        let hwnd = unsafe {
            CreateWindowExW(
                style,
                PANEL_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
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
            clipped: None,
            dib,
        })
    }
    fn cover(&mut self, client: HWND) -> Result<()> {
        // Luma client HWNDs normally have no region. Windows owns the empty
        // region after success. Keep the existing mouse capture during a drag.
        unsafe {
            let clip = CreateRectRgn(0, 0, 0, 0);
            if clip.is_invalid() {
                return Err(Error::from_thread());
            }
            if SetWindowRgn(client, Some(clip), false) == 0 {
                let _ = DeleteObject(clip.into());
                return Err(E_FAIL.into());
            }
            self.clipped = Some(client);
        }
        Ok(())
    }
    fn reveal(&self) {
        if !TESTING.get() {
            unsafe {
                if !IsWindowVisible(self.hwnd).as_bool() {
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOMOVE,
                    );
                }
            }
        }
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            if let Some(h) = self.clipped.take() {
                SetWindowRgn(h, None, true);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

struct Spring {
    source: Vec<u8>,
    last: POINT,
    impulses: VecDeque<(Instant, f32, f32)>,
    weights: Vec<(f32, f32)>,
    strength: u8,
    margin: i32,
}
impl Spring {
    fn new(pixels: Vec<u8>, b: RECT, s: &State, margin: i32) -> Self {
        let rows = height(b);
        let weights = (0..rows)
            .map(|y| {
                let depth = y as f32 / (rows - 1).max(1) as f32;
                (s.plugins.sample(3, 0, depth), s.plugins.sample(3, 1, depth))
            })
            .collect();
        Self {
            source: pixels,
            last: POINT {
                x: b.left,
                y: b.top,
            },
            impulses: VecDeque::with_capacity(48),
            weights,
            strength: s.pref.jelly_strength.min(2),
            margin,
        }
    }
    fn step(
        &mut self,
        now: Instant,
        b: RECT,
        response: impl Fn(u32, f32) -> f32,
    ) -> Option<(f32, f32)> {
        let dx = self.last.x - b.left;
        let dy = self.last.y - b.top;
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
        let &(stamp, _, _) = self.impulses.back()?;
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
            return None;
        }
        let max = self.margin as f32;
        Some((max * (delta.0 / max).tanh(), max * (delta.1 / max).tanh()))
    }
    fn render(&self, layer: &mut Layer, b: RECT, delta: (f32, f32)) -> Result<()> {
        let (w, h) = (width(b) as usize, height(b) as usize);
        let pad = self.margin as usize;
        let stride = (w + 2 * pad) * 4;
        let target = layer.dib.pixels();
        let len = (h as i32 + (delta.1 * 0.77).round() as i32).max(1) as usize;
        // Bend each scanline independently. Stretch vertically more at the
        // free edge, with an inverse map that keeps both ends anchored.
        for (y, row) in target.chunks_exact_mut(stride).take(len).enumerate() {
            let v = y as f32 / (len - 1).max(1) as f32;
            let (wx, wy) = self.weights[(v * (h - 1) as f32).round() as usize];
            let sy = (y as f32 - (len as f32 - h as f32) * wy)
                .round()
                .clamp(0., (h - 1) as f32) as usize;
            let start = ((pad as f32 + wx * delta.0).round() as usize).min(pad * 2) * 4;
            row[..start].fill(0);
            row[start..start + 4 * w].copy_from_slice(&self.source[sy * w * 4..(sy + 1) * w * 4]);
            row[start + w * 4..].fill(0);
        }
        layer.dib.present(
            layer.hwnd,
            at(b.left - self.margin, b.top, stride as i32 / 4, len as i32),
        )
    }
}
enum Frames {
    Zoom(Box<(Canvas, Bitmap)>),
    Elastic(Spring),
}
pub(super) struct Effect {
    client: HWND,
    kind: Kind,
    frame: Frames,
    layer: Layer,
    bounds: RECT,
    target: Point,
    started: Instant,
    last: Option<Instant>,
}
fn round_corners(data: &mut [u8], w: usize, h: usize, scale: f32) {
    let r = ((8. * scale).round() as usize).min(w / 2).min(h / 2);
    for y in 0..r {
        for x in 0..r {
            let d = (r as f32 - x as f32 - 0.5).hypot(r as f32 - y as f32 - 0.5);
            let factor = (r as f32 + 0.5 - d).clamp(0., 1.);
            for i in [
                y * w + x,
                (y + 1) * w - 1 - x,
                (h - 1 - y) * w + x,
                (h - y) * w - 1 - x,
            ] {
                for v in &mut data[4 * i..4 * i + 4] {
                    *v = (*v as f32 * factor).round() as u8;
                }
            }
        }
    }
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
    fn begin(v: &mut View, d: Display, s: &mut State, art: &Art, kind: Kind) -> Result<Self> {
        let app = v.role.client().ok_or_else(|| Error::from(E_INVALIDARG))?;
        let b = v.rc;
        let (w, h) = (width(b), height(b));
        if w < 32 || h < 32 || w as i64 * h as i64 > 8_500_000 {
            return Err(E_INVALIDARG.into());
        }
        let margin = if kind == Jelly {
            ((58. * v.scale) as i32).clamp(12, 112).min(h / 3)
        } else {
            (w.max(h) / 70 + 12).max(18)
        };
        let (cw, ch) = (w + 2 * margin, h + 2 * margin);
        let target = dock_target(s, d, app);
        let c = Canvas::new(None, cw as u32, ch as u32)?;
        let mut gpu = View::art_for(v.role, art, &c)?;
        if app == Preview
            && let Some((key, img)) = &art.photo_src
        {
            gpu.photo = Some((key.clone(), img.upload(&c)?));
        }
        v.context(s, d);
        c.begin(s.scale);
        ui::scene(s, &c, &gpu, ui::Scene::Client(app));
        v.finish(s);
        c.end()?;
        drop(gpu);
        let mut source = vec![0u8; w as usize * h as usize * 4];
        c.copy_region(&mut source, w, h, w)?;
        round_corners(&mut source, w as usize, h as usize, v.scale);
        let frame = if kind == Jelly {
            Frames::Elastic(Spring::new(source, b, s, margin))
        } else {
            let img = c.upload(w as u32, h as u32, &source)?;
            Frames::Zoom(Box::new((c, img)))
        };
        let mut layer = Layer::new(cw, ch, kind)?;
        if matches!(kind, Open | Restore | Jelly) {
            layer.cover(v.hwnd)?;
        }
        Ok(Self {
            client: v.hwnd,
            kind,
            layer,
            frame,
            bounds: b,
            target,
            started: Instant::now(),
            last: None,
        })
    }
    fn render(&mut self, s: &State, current: Option<RECT>) -> Result<bool> {
        let now = Instant::now();
        if self
            .last
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(15))
        {
            return Ok(true);
        }
        self.last = Some(now);
        let b = self.bounds;
        let (w, h) = (width(b) as f32, height(b) as f32);
        match &mut self.frame {
            Frames::Elastic(spring) => {
                let Some(rc) = current else { return Ok(false) };
                if width(rc) != width(b) || height(rc) != height(b) {
                    return Ok(false);
                }
                let Some(delta) = spring.step(now, rc, |k, t| s.plugins.sample(3, k, t)) else {
                    return Ok(false);
                };
                spring.render(&mut self.layer, rc, delta)?;
            }
            Frames::Zoom(pair) => {
                let forward = matches!(self.kind, Open | Restore);
                if forward && current != Some(b) {
                    return Ok(false);
                }
                let to_dock = matches!(self.kind, Fold | Restore);
                let duration = s.duration()
                    * if to_dock {
                        1.0
                    } else if forward {
                        0.81
                    } else {
                        0.56
                    };
                let t = now.duration_since(self.started).as_secs_f32() / duration;
                if t >= 1. {
                    return Ok(false);
                }
                let amount = match self.kind {
                    Open => s.plugins.sample(2, 0, t),
                    Close => 1. - s.plugins.sample(2, 1, t),
                    Restore => s.plugins.sample(2, 2, t),
                    _ => 1. - s.plugins.sample(2, 2, t),
                };
                let opacity = s.plugins.sample(2, 3, if forward { t } else { 1. - t });
                let scale = lerp(if to_dock { 0.085 } else { 0.84 }, 1., amount);
                let mid = pt(
                    (b.left + b.right) as f32 * 0.5,
                    (b.top + b.bottom) as f32 * 0.5,
                );
                let end = if to_dock {
                    self.target
                } else {
                    pt(mid.x, mid.y + 18.)
                };
                let x = lerp(end.x, mid.x, amount);
                let y = lerp(end.y, mid.y, amount)
                    - if to_dock {
                        64. * amount * (1. - amount)
                    } else {
                        0.
                    };
                let (ww, hh) = (w * scale, h * scale);
                let area = r(9., 8., ww, hh);
                let (c, img) = pair.as_ref();
                c.begin_frame(1.);
                c.clear_alpha();
                c.shadow(area, 7. * scale, 8., 2., 0.20 * opacity);
                c.bitmap(img, area, None, opacity);
                c.end()?;
                let rc = at(
                    (x - ww * 0.5 - 9.).round() as i32,
                    (y - hh * 0.5 - 8.).round() as i32,
                    ww.ceil() as i32 + 18,
                    hh.ceil() as i32 + 18,
                );
                self.layer.dib.paint(self.layer.hwnd, c, rc)?;
            }
        }
        self.layer.reveal();
        Ok(true)
    }
}

impl Session {
    pub(super) fn begin_motion(&mut self, idx: usize, kind: Kind) {
        self.motion.take();
        let v = &mut self.views[idx];
        let d = self.screens[v.display];
        // Allocation and composition failures degrade to a normal HWND.
        self.motion = Effect::begin(v, d, &mut self.host.state, &self.host.art, kind).ok();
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
        if !fx.render(&self.host.state, rc).unwrap_or(false) {
            let client = fx.client;
            let covered = fx.layer.clipped.is_some();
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
    pub(super) fn kind(&self) -> Kind {
        self.kind
    }
    pub(super) fn save_frame(&mut self, path: &Path) -> TestResult {
        let (w, h) = self.layer.dib.size();
        let mut bytes = self.layer.dib.pixels().to_vec();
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
    fn rounded_corners_preserve_interior() {
        let mut bytes = vec![255; 48 * 36 * 4];
        round_corners(&mut bytes, 48, 36, 1.);
        assert_eq!(&bytes[0..4], &[0; 4]);
        assert_eq!(bytes[(48 * 18 + 24) * 4 + 3], 255);
        assert_eq!(&bytes[bytes.len() - 4..], &[0; 4]);
    }
    #[test]
    fn spring_rests_without_a_timer() {
        let s = crate::showcase::fixture();
        let rc = at(400, 500, 400, 300);
        let mut spring = Spring::new(vec![], rc, &s, 50);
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
