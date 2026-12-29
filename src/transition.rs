//! Time-based motion shared by both shells. Positions are computed from the
//! animation clock, never by advancing one step per input message.
use crate::geom::{Rect, r};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    #[default]
    Glide,
    Fade,
    Dust,
}

impl Style {
    pub fn seconds(self, base: f32, dock: bool, entering: bool) -> f32 {
        base * match self {
            Self::Glide if dock => 1.,
            Self::Glide if entering => 0.81,
            Self::Glide => 0.62,
            Self::Fade => 0.88,
            Self::Dust => 1.64,
        }
    }
}

// A reversible smoothstep makes both ends settle without an abrupt cut.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Copy)]
pub struct Fragment {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    start: f32,
    rate: f32,
    dx: f32,
    dy: f32,
    sweep: f32,
}
pub struct Dust {
    pub pieces: Vec<Fragment>,
    pub w: u32,
    pub h: u32,
}

impl Dust {
    pub fn new(w: u32, h: u32, block: u32) -> Self {
        let block = block.max(1);
        let mut seed = 614789u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.
        };
        let mut pieces = Vec::with_capacity((w.div_ceil(block) * h.div_ceil(block)) as usize);
        let reach = (w.min(h) as f32 * 0.25).clamp(26., 175.);
        for y in (0..h).step_by(block as usize) {
            for x in (0..w).step_by(block as usize) {
                let u = x as f32 / w as f32;
                let v = y as f32 / h as f32;
                // A wind front from the upper right, with a different delay
                // and velocity for each fragment. The last one ends before 1.
                let front = 0.39 * (1. - u) + 0.18 * v;
                let start = (front + (rand() - 0.46) * 0.24).clamp(0., 0.64);
                let lifetime = (0.29 + 0.30 * rand()).min(1. - start);
                pieces.push(Fragment {
                    x,
                    y,
                    w: block.min(w - x),
                    h: block.min(h - y),
                    start,
                    rate: 1. / lifetime,
                    dx: reach * (0.16 + 0.70 * rand()),
                    dy: -reach * (0.15 + 0.85 * rand()),
                    sweep: reach * (rand() - 0.5) * 0.66,
                });
            }
        }
        Self { pieces, w, h }
    }

    pub fn fine(w: u32, h: u32) -> Self {
        // Bound transient work on large/HiDPI displays.
        let block = ((w as f32 * h as f32 / 22000.).sqrt().ceil() as u32).max(4);
        Self::new(w, h, block)
    }

    #[cfg(windows)]
    pub fn live(w: u32, h: u32, hz: f32) -> Self {
        // A live region update crosses the window manager boundary. Stagger
        // the front so that only a bounded number move at the same instant.
        let budget = if hz >= 144. { 30. } else { 51. };
        let block = ((w as f32 * h as f32 / 210.).sqrt().ceil() as u32).max(9);
        let mut dust = Self::new(w, h, block);
        dust.pieces.sort_by(|a, b| a.start.total_cmp(&b.start));
        let count = dust.pieces.len().max(1) as f32;
        let life = (budget / count).clamp(0.08, 0.34);
        for (i, f) in dust.pieces.iter_mut().enumerate() {
            f.start = i as f32 * (1. - life) / (count - 1.).max(1.);
            f.rate = 1. / life;
        }
        dust
    }

    // CPU compositing for Cairo and machines without DirectComposition.
    // All channels are premultiplied, including partially transparent edges.
    pub fn paint(&self, src: &[u8], dst: &mut [u8], stride: usize, pad: usize, phase: f32) {
        dst.fill(0);
        let rows = dst.len() / stride;
        let cols = stride / 4;
        let pitch = self.w as usize * 4;
        debug_assert_eq!(src.len(), pitch * self.h as usize);
        for piece in &self.pieces {
            let Some((rect, alpha)) = piece.at(phase) else {
                continue;
            };
            let left = rect.x.round() as i32 + pad as i32;
            let top = rect.y.round() as i32 + pad as i32;
            let w = (rect.w.round() as usize).max(1);
            let h = (rect.h.round() as usize).max(1);
            if left < 0 || top < 0 || left as usize + w > cols || top as usize + h > rows {
                continue;
            }
            let src0 = piece.y as usize * pitch + piece.x as usize * 4;
            let dst0 = top as usize * stride + left as usize * 4;
            if alpha == 1. && w == piece.w as usize && h == piece.h as usize {
                for i in 0..h {
                    let a = src0 + i * pitch;
                    let b = dst0 + i * stride;
                    dst[b..b + w * 4].copy_from_slice(&src[a..a + w * 4]);
                }
                continue;
            }
            let opacity = (alpha * 255.).round() as u32;
            for row in 0..h {
                let y = src0 + row * piece.h as usize / h * pitch;
                let dest = dst0 + row * stride;
                for x in 0..w {
                    let pos = y + x * piece.w as usize / w * 4;
                    let to = dest + x * 4;
                    let behind = 255 - (u32::from(src[pos + 3]) * opacity + 127) / 255;
                    for channel in 0..4 {
                        dst[to + channel] = ((u32::from(src[pos + channel]) * opacity
                            + u32::from(dst[to + channel]) * behind
                            + 127)
                            / 255)
                            .min(255) as u8;
                    }
                }
            }
        }
    }
}
impl Fragment {
    /// Phase is zero for the intact image and one for the dispersed cloud.
    pub fn at(&self, phase: f32) -> Option<(Rect, f32)> {
        if phase >= 1. {
            return None;
        }
        let (x, y, w, h) = (self.x as f32, self.y as f32, self.w as f32, self.h as f32);
        if phase <= self.start {
            return Some((r(x, y, w, h), 1.));
        }
        let t = (phase - self.start) * self.rate;
        if t >= 1. {
            return None;
        }
        let travel = t * t;
        let scale = 1. - 0.87 * smooth(t);
        let curl = self.sweep * 4. * travel * (1. - t);
        let dx = self.dx * travel + curl;
        let dy = self.dy * t * (0.28 + 0.72 * t) + curl * 0.32;
        Some((
            r(
                x + dx + w * (1. - scale) * 0.5,
                y + dy + h * (1. - scale) * 0.5,
                w * scale,
                h * scale,
            ),
            1. - smooth(t * 0.99),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dust_starts_pixel_exact_and_reverses_without_alpha_leaks() {
        let (w, h) = (253, 131);
        let dust = Dust::fine(w, h);
        let src = [13, 39, 88, 107].repeat((w * h) as usize);
        let mut out = vec![0; src.len()];
        dust.paint(&src, &mut out, w as usize * 4, 0, 0.);
        assert!(out == src);
        dust.paint(&src, &mut out, w as usize * 4, 0, 0.49);
        let mid = out.clone();
        assert!(
            out.as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
        );
        assert!(
            out.contains(&0)
                && out.contains(&107)
                && out
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 0 && p[3] < 107)
        );
        dust.paint(&src, &mut out, w as usize * 4, 0, 1.);
        assert!(out.iter().all(|v| *v == 0));
        dust.paint(&src, &mut out, w as usize * 4, 0, 0.49);
        assert!(out == mid);
        assert!(Dust::fine(3840, 2160).pieces.len() < 24000);
    }
    #[test]
    fn fade_is_time_based_and_symmetric() {
        assert_eq!(smooth(0.), 0.);
        assert_eq!(smooth(1.), 1.);
        for i in 0..100 {
            let t = i as f32 / 100.;
            assert!((1. - smooth(t) - smooth(1. - t)).abs() < 0.00001);
            assert!(smooth(t) < smooth(t + 0.01));
        }
    }
}
