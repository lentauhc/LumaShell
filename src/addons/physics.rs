//! Vertical rigid bodies in desktop coordinates. No hooks or timers are
//! owned by this solver. Only released windows enter the moving set.
use super::*;
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Body {
    pub id: isize,
    pub pid: u32,
    pub rect: Rect,
    pub area: Rect,
    pub scale: f32,
}
impl Body {
    pub fn fits(self) -> bool {
        self.rect.w >= 50.
            && self.rect.h >= 40.
            && self.rect.h <= self.area.h
            && self.rect.w <= self.area.w + 2.
            && self.rect.y >= self.area.y - 10. * self.scale.max(1.)
            && self.rect.bot() < self.area.bot() - 1.
    }
}
#[derive(Default)]
pub struct World {
    moving: Vec<Motion>,
    walls: Vec<Body>,
    last: Option<Instant>,
    grab: Option<Body>,
    down: bool,
}
struct Motion {
    body: Body,
    vy: f32,
    age: f32,
    settled: bool,
}
impl World {
    pub fn running(&self) -> bool {
        !self.moving.is_empty()
    }
    pub fn tracking(&self) -> bool {
        self.down
    }
    pub fn cancel(&mut self, id: isize) {
        self.moving.retain(|m| m.body.id != id);
    }
    pub fn observe(&mut self, pressed: bool, current: Option<Body>) -> Option<Body> {
        if pressed {
            // The compositor can deliver button state one tick before the new
            // foreground window. Start measuring that window when it gains focus,
            // keeping its initial geometry throughout the rest of the drag.
            if let Some(b) = current
                && self.grab.is_none_or(|a| a.id != b.id)
            {
                self.grab = Some(b);
                self.cancel(b.id);
            }
            self.down = true;
            return None;
        }
        self.down = false;
        let a = self.grab.take()?;
        let b = current?;
        (a.id == b.id
            && a.pid == b.pid
            && (a.rect.w - b.rect.w).abs() < 2.
            && (a.rect.h - b.rect.h).abs() < 2.
            && a.rect.mid().distance(b.rect.mid()) >= 4.
            && b.fits())
        .then_some(b)
    }
    pub fn start(&mut self, b: Body) {
        if !b.fits() {
            return;
        }
        self.cancel(b.id);
        if !self.running() {
            self.last = None
        }
        self.moving.push(Motion {
            body: b,
            vy: 0.,
            age: 0.,
            settled: false,
        });
    }
    pub fn set_walls(&mut self, mut walls: Vec<Body>) {
        walls.retain(|w| !self.moving.iter().any(|m| m.body.id == w.id));
        self.walls = walls;
    }
    pub fn tick(&mut self, p: Pack, mut apply: impl FnMut(Body) -> bool) {
        if !self.running() {
            return;
        }
        let t = Instant::now();
        let elapsed = self
            .last
            .replace(t)
            .map_or(1. / 120., |old| t.duration_since(old).as_secs_f32());
        self.integrate(p, elapsed.min(0.066));
        self.moving.retain_mut(|m| apply(m.body) && !m.settled);
        if !self.running() {
            self.walls.clear()
        }
    }
    fn integrate(&mut self, p: Pack, elapsed: f32) {
        let Pack::GravityMode {
            acceleration,
            restitution,
            friction,
        } = p
        else {
            return;
        };
        let steps = (elapsed * 180.).ceil().max(1.) as usize;
        let h = elapsed / steps as f32;
        // Resolve lower windows first. A resting window supports every body
        // above it, including when both reached the floor in this frame.
        self.moving
            .sort_by(|a, b| b.body.rect.y.total_cmp(&a.body.rect.y));
        for _ in 0..steps {
            for idx in 0..self.moving.len() {
                let (lower, rest) = self.moving.split_at_mut(idx);
                let m = &mut rest[0];
                let body = m.body;
                let b = body.rect;
                let scale = body.scale;
                let mut floor = body.area.bot();
                let mut support = 0.;
                let mut ceiling = body.area.y;
                for (other, v) in self
                    .walls
                    .iter()
                    .map(|w| (w, 0.))
                    .chain(lower.iter().map(|v| (&v.body, v.vy)))
                {
                    let o = other.rect;
                    if b.end().min(o.end()) - b.x.max(o.x) < 4. * scale {
                        continue;
                    }
                    if o.y >= b.bot() - 1. && o.y < floor {
                        floor = o.y;
                        support = v
                    }
                    if o.bot() <= b.y + 1. && o.bot() > ceiling {
                        ceiling = o.bot()
                    }
                }
                m.age += h;
                m.vy += acceleration * scale * h;
                let mut y = b.y + m.vy * h;
                let bound = floor - b.h;
                m.settled = false;
                if y >= bound {
                    let impact = (m.vy - support).max(0.);
                    y = bound;
                    m.vy = support - impact * restitution;
                    if impact < scale * 85. {
                        m.vy = support;
                        m.settled = support.abs() < 0.01;
                    }
                } else if y < ceiling {
                    y = ceiling;
                    m.vy = m.vy.abs() * restitution;
                }
                // Air damping, plus a hard stop for trapped or resized windows.
                m.vy *= (-friction * 0.04 * h).exp();
                m.body.rect.y = y.clamp(body.area.y, body.area.bot() - b.h);
                m.settled |= m.age > 3.5;
            }
        }
        for m in &self.moving {
            if m.settled {
                self.walls.push(m.body)
            }
        }
    }
}

impl State {
    pub fn preview_drop(&mut self, app: Option<crate::data::App>) {
        if self.shell || !self.addons.on(GRAVITY) {
            return;
        }
        let floor = self.work_area();
        let mut walls = vec![];
        for win in self
            .wins
            .iter()
            .filter(|w| !w.minimized && w.previous.is_none() && w.tile.is_none())
        {
            let b = Body {
                id: win.app as isize,
                pid: 0,
                rect: win.b,
                area: floor,
                scale: 1.,
            };
            if app.is_none_or(|a| a == win.app) {
                self.addons.gravity.start(b)
            }
            walls.push(b);
        }
        self.addons.gravity.set_walls(walls);
    }
    pub fn preview_physics(&mut self) -> bool {
        if self.shell {
            return false;
        }
        let Some(pack) = self.addons.packs[GRAVITY] else {
            return false;
        };
        if std::mem::take(&mut self.addons.drop_all) {
            self.preview_drop(None)
        }
        let g = &mut self.addons.gravity;
        let active = g.running();
        g.tick(pack, |b| {
            let Some(w) = self.wins.iter_mut().find(|w| w.app as isize == b.id) else {
                return false;
            };
            if w.minimized || w.previous.is_some() || w.tile.is_some() {
                return false;
            }
            w.b.y = b.rect.y;
            true
        });
        self.addons.frame |= g.running();
        active
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn pack() -> Pack {
        Pack::GravityMode {
            acceleration: 2140.,
            restitution: 0.38,
            friction: 3.2,
        }
    }
    fn body(id: isize, y: f32) -> Body {
        Body {
            id,
            pid: 14,
            rect: r(-730., y, 244., 113.),
            area: r(-970., -50., 970., 730.),
            scale: 1.,
        }
    }
    #[test]
    fn stack_bounces_and_settles_without_tunneling() {
        for rate in [24., 60., 144.] {
            let mut w = World::default();
            w.start(body(1, 5.));
            w.start(body(2, 235.));
            w.set_walls(vec![body(3, 550.)]);
            let mut bounce = false;
            for _ in 0..(rate * 3.) as usize {
                w.integrate(pack(), 1. / rate);
                let low = &w.moving[0];
                let high = &w.moving[1];
                assert!(low.body.rect.bot() <= 550.01);
                assert!(high.body.rect.bot() <= low.body.rect.y + 0.01);
                bounce |= low.vy < -10.;
                w.walls.truncate(1);
            }
            assert!(bounce);
            assert!(w.moving.iter().all(|m| m.settled));
            assert_eq!(w.moving[1].body.rect.bot(), 437.);
        }
    }
    #[test]
    fn late_focus_after_button_press_tracks_only_the_new_window() {
        let mut w = World::default();
        w.observe(true, Some(body(2, 435.)));
        w.observe(true, Some(body(1, 104.)));
        w.observe(true, Some(body(1, 75.)));
        let b = w.observe(false, Some(body(1, 75.))).unwrap();
        assert_eq!(b.id, 1);
        assert_eq!(b.rect.y, 75.);
        w.observe(true, Some(body(2, 435.)));
        w.observe(true, Some(body(1, 75.)));
        assert!(w.observe(false, Some(body(1, 75.))).is_none());
    }
    #[test]
    fn ignore_clicks_resizes_and_reused_handles() {
        let mut w = World::default();
        let a = body(1, 20.);
        for b in [
            a,
            body(2, 100.),
            Body {
                pid: 999,
                ..body(1, 100.)
            },
            Body {
                rect: r(-700., 100., 200., 200.),
                ..a
            },
        ] {
            w.observe(true, Some(a));
            assert!(w.observe(false, Some(b)).is_none());
        }
        w.observe(true, Some(a));
        let b = w.observe(false, Some(body(1, 100.))).unwrap();
        w.start(b);
        w.observe(true, Some(b));
        assert!(!w.running());
    }
}
