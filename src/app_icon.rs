//! Trim only empty gutters on the worker. Direct2D and Cairo both accept
//! premultiplied BGRA, including the original antialiasing and drop shadows.
use crate::assets::Pixels;

impl Pixels {
    #[cfg(windows)]
    pub fn normalize_shell_icon(&mut self) {
        // Explorer can put a legacy 48px icon in the middle of a larger
        // transparent tile with a faint frame. Only remove the frame when
        // there is a completely empty band separating it from the glyph.
        let side = self.w as usize;
        if self.w == self.h && side >= 64 {
            let alpha = |x, y| self.bgra[(y * side + x) * 4 + 3];
            let last = side - 1;
            let frame = (side / 8..side * 7 / 8).all(|n| {
                [
                    alpha(n, 1),
                    alpha(n, last - 1),
                    alpha(1, n),
                    alpha(last - 1, n),
                ]
                .iter()
                .all(|a| (1..=95).contains(a))
            });
            let inset = (side - 48) / 2;
            let edge = 5;
            if frame
                && (edge..side - edge).all(|n| {
                    (edge..inset).all(|i| {
                        alpha(i, n) | alpha(last - i, n) | alpha(n, i) | alpha(n, last - i) == 0
                    })
                })
            {
                for (y, row) in self.bgra.chunks_exact_mut(side * 4).enumerate() {
                    if (inset..side - inset).contains(&y) {
                        row[..inset * 4].fill(0);
                        row[(side - inset) * 4..].fill(0);
                    } else {
                        row.fill(0);
                    }
                }
            }
        }
        // Some icon providers return straight-alpha edge pixels. Invalid
        // premultiplied channels would otherwise glow on dark backgrounds.
        for color in self.bgra.as_chunks_mut::<4>().0 {
            let a = color[3];
            if color[..3].iter().any(|v| *v > a) {
                for v in &mut color[..3] {
                    *v = ((u16::from(*v) * u16::from(a) + 127) / 255) as u8;
                }
            }
        }
    }

    pub fn app_icon(mut self) -> Option<Self> {
        if self.w == 0 || self.h == 0 || self.bgra.len() != self.w as usize * self.h as usize * 4 {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        for (y, row) in self.bgra.chunks_exact_mut(self.w as usize * 4).enumerate() {
            for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                // Some legacy icons leave RGB data in fully transparent pixels.
                if p[3] == 0 {
                    *p = [0; 4];
                    continue;
                }
                let (x, y) = (x as u32, y as u32);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        // Preserve the fallback for Windows' generic blank app icon.
        if w * 10 > h * 12 && w * 10 < h * 15 {
            let pixel = |x| {
                let i = (((y0 + h / 2) * self.w + x0 + x) * 4) as usize;
                &self.bgra[i..i + 4]
            };
            let center = pixel(w / 2);
            if center[0] > 155
                && center[1] > 80
                && center[2] < 32
                && [pixel(w / 5), pixel(4 * w / 5)]
                    .iter()
                    .all(|p| p[0] > 185 && p[1] > 185 && p[2] > 185 && p[3] > 230)
            {
                return None;
            }
        }
        // Keep the native resolution. Padding every glyph to a 112x112 tile
        // used to waste memory and introduce an opaque background.
        if (w, h) != (self.w, self.h) {
            let stride = w as usize * 4;
            for row in 0..h {
                let start = (((y0 + row) * self.w + x0) * 4) as usize;
                self.bgra
                    .copy_within(start..start + stride, row as usize * stride);
            }
            self.bgra.truncate(stride * h as usize);
            self.bgra.shrink_to_fit();
            self.w = w;
            self.h = h;
        }
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn legacy_shell_frame_is_distinct_from_the_icon() {
        let make = |border| {
            Pixels::generate(112, 112, |x, y| {
                if !(3..109).contains(&x) || !(3..109).contains(&y) {
                    [255, 255, 255, border]
                } else if (32..80).contains(&x) && (32..80).contains(&y) {
                    [255, 0, 128, 128]
                } else {
                    [0; 4]
                }
            })
        };
        let mut legacy = make(51);
        legacy.normalize_shell_icon();
        let icon = legacy.app_icon().unwrap();
        assert_eq!((icon.w, icon.h), (48, 48));
        assert_eq!(&icon.bgra[..4], [128, 0, 64, 128]);
        let mut real = make(255);
        real.normalize_shell_icon();
        assert_eq!(real.app_icon().unwrap().w, 112);
    }

    #[test]
    fn symbols_keep_their_silhouette_and_soft_edges() {
        for v in [0, 255] {
            let glyph = Pixels::generate(24, 24, |x, y| {
                if (8..16).contains(&x) || (8..16).contains(&y) {
                    [v, v, v, 255]
                } else if x == 7 {
                    [v.min(96), 0, 0, 96]
                } else {
                    [255, 255, 255, 0]
                }
            })
            .app_icon()
            .unwrap();
            let p = |x: usize, y: usize| &glyph.bgra[(y * 24 + x) * 4..][..4];
            assert_eq!(p(4, 4), [0; 4]);
            assert_eq!(p(7, 4), [v.min(96), 0, 0, 96]);
            assert_eq!(p(12, 12), [v, v, v, 255]);
        }
    }

    #[test]
    fn trims_empty_rows_without_filling_holes_or_upscaling() {
        let ring = Pixels::generate(60, 48, |x, y| {
            if (4..44).contains(&x) && (8..32).contains(&y) && !(12..36).contains(&x) {
                [0, 45, 66, 70]
            } else {
                [0; 4]
            }
        })
        .app_icon()
        .unwrap();
        assert_eq!((ring.w, ring.h), (40, 24));
        assert_eq!(ring.bgra.len(), 40 * 24 * 4);
        for row in ring.bgra.as_chunks::<160>().0 {
            assert_eq!(&row[..4], [0, 45, 66, 70]);
            assert_eq!(&row[80..84], [0; 4]);
            assert_eq!(&row[156..], [0, 45, 66, 70]);
        }
    }

    #[test]
    fn empty_icon_uses_initial() {
        assert!(Pixels::generate(64, 64, |_, _| [0; 4]).app_icon().is_none());
    }
}
