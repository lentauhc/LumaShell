use super::*;
pub const WIDTH: f32 = 96.;
pub const HEIGHT: f32 = 72.;
#[derive(Default)]
pub struct Sprites {
    pub time: f32,
    last: Option<Instant>,
    pub cursor: Option<usize>,
    pub trail: [Point; 6],
}
impl Sprites {
    pub fn step(&mut self, light: Option<Pack>, pointer: Option<(usize, Point, f32)>) -> bool {
        let now = Instant::now();
        let elapsed = self
            .last
            .map_or(0.04, |t| now.duration_since(t).as_secs_f32());
        if elapsed < 0.014 && self.cursor == pointer.map(|(d, _, _)| d) {
            return false;
        }
        self.last = Some(now);
        let dt = elapsed.min(0.08);
        self.time += dt;
        if let (Some(Pack::CursorCompanion { follow, .. }), Some((display, cursor, width))) =
            (light, pointer)
        {
            let target = pt(
                cursor.x
                    + if cursor.x > width - 46. { -23. } else { 23. }
                    + (self.time * 2.85).cos() * 6.,
                cursor.y + if cursor.y < 46. { 23. } else { -19. } + (self.time * 3.7).sin() * 6.,
            );
            if self.cursor != Some(display) || target.distance(self.trail[0]) > 750. {
                self.trail.fill(target);
            }
            self.cursor = Some(display);
            let mut last = target;
            for (ix, p) in self.trail.iter_mut().enumerate() {
                let k = 1. - (-dt * follow * if ix == 0 { 1. } else { 2.6 }).exp();
                p.x += (last.x - p.x) * k;
                p.y += (last.y - p.y) * k;
                last = *p;
            }
        } else {
            self.cursor = None
        }
        true
    }
}
impl Addons {
    pub fn sprite_bounds(&self, w: i32, h: i32, k: f32) -> (i32, i32, i32, i32) {
        let center = self.sprites.trail[0];
        let width = (WIDTH * k).ceil() as i32;
        let height = (HEIGHT * k).ceil() as i32;
        (
            ((center.x * k).round() as i32 - width / 2).clamp(0, (w - width).max(0)),
            ((center.y * k).round() as i32 - height / 2).clamp(0, (h - height).max(0)),
            width,
            height,
        )
    }
}
