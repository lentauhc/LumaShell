//! Create a Dock texture on the icon worker. Both monitors and Launchpad
//! reuse the same pixels. Finder receives the untouched Windows thumbnail.
use crate::{assets::Pixels, geom::*};
const SIDE: u32 = 112;

impl Pixels {
    pub fn app_icon(self) -> Option<Self> {
        // Ignore transparent gutters and the drop shadow supplied by some
        // applications. Keep aspect ratio even for non-square artwork.
        let src = image::RgbaImage::from_raw(self.w, self.h, self.bgra)?;
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        let mut sum = [0u64; 3];
        let mut count = 0u64;
        for (x, y, p) in src.enumerate_pixels() {
            if p[3] < 100 {
                continue;
            }
            x0 = x0.min(x);
            x1 = x1.max(x + 1);
            y0 = y0.min(y);
            y1 = y1.max(y + 1);
            if p[3] > 212 {
                for j in 0..3 {
                    sum[j] += p[j] as u64;
                }
                count += 1;
            }
        }
        if count == 0 {
            return None;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        let crop = image::imageops::crop_imm(&src, x0, y0, w, h);
        let side = w.max(h);
        let coverage = count as f32 / (side * side) as f32;
        let avg = sum.map(|v| (v / count) as u32);
        let tone = rgb(avg[2] << 16 | avg[1] << 8 | avg[0]);
        let bright = avg[2] * 3 + avg[1] * 6 + avg[0] > 1660;
        // Detect Windows' stock blank application image. Use an initial
        // instead of a row of indistinguishable generic window icons.
        if w * 10 > h * 12 && w * 10 < h * 15 {
            let center = src.get_pixel(x0 + w / 2, y0 + h / 2);
            let left = src.get_pixel(x0 + w / 5, y0 + h / 2);
            let right = src.get_pixel(x0 + 4 * w / 5, y0 + h / 2);
            if center[0] > 155
                && center[1] > 80
                && center[2] < 32
                && [left, right]
                    .iter()
                    .all(|p| p[0] > 185 && p[1] > 185 && p[2] > 185 && p[3] > 230)
            {
                return None;
            }
        }
        // For round or already square artwork extend the edge colour into
        // the small corner gaps. For cut-out symbols choose a contrasting
        // backing, so white logos also stay visible on a bright wallpaper.
        let ring = (0..48)
            .map(|n| {
                let t = n as f32 * std::f32::consts::TAU / 48.;
                let (y, x) = t.sin_cos();
                let p = src.get_pixel(
                    x0 + ((0.5 + 0.455 * x) * w as f32) as u32,
                    y0 + ((0.5 + 0.455 * y) * h as f32) as u32,
                );
                (y, p)
            })
            .collect::<Vec<_>>();
        let solid = coverage > 0.68 && ring.iter().filter(|(_, p)| p[3] >= 180).count() >= 44;
        let median = |upper: bool| {
            let mut result = 0;
            for k in 0..3 {
                let mut samples: Vec<_> = ring
                    .iter()
                    .filter(|(y, p)| (*y < 0.) == upper && p[3] >= 180)
                    .map(|(_, p)| p[k])
                    .collect();
                samples.sort_unstable();
                result |= (*samples.get(samples.len() / 2).unwrap_or(&0) as u32) << (8 * k);
            }
            rgb(result)
        };
        let (top, bottom, fraction) = if solid {
            (median(true), median(false), 1.)
        } else if bright {
            (rgb(0x344061).mix(tone, 0.08), rgb(0x101329), 0.78)
        } else {
            (
                rgb(0xffffff).mix(tone, 0.045),
                rgb(0xe4e8f2).mix(tone, 0.23),
                0.84,
            )
        };
        let k = SIDE as f32 * fraction / side as f32;
        let (tw, th) = (
            ((w as f32 * k).round() as u32).clamp(1, SIDE),
            ((h as f32 * k).round() as u32).clamp(1, SIDE),
        );
        let image = image::imageops::resize(
            &crop.to_image(),
            tw,
            th,
            image::imageops::FilterType::Triangle,
        );
        let (ox, oy) = ((SIDE - tw) / 2, (SIDE - th) / 2);
        Some(Pixels::generate(SIDE, SIDE, |x, y| {
            let n = SIDE as f32;
            let r = n * 0.238;
            let dist = |u: u32| ((u as f32 + 0.5 - n * 0.5).abs() - (n * 0.5 - r)).max(0.);
            let inset = r - dist(x).hypot(dist(y));
            let alpha = (inset + 0.5).clamp(0., 1.);
            if alpha == 0. {
                return [0; 4];
            }
            let v = (y as f32 + 0.5) / n;
            let base = top.mix(bottom, v);
            let fg = if x >= ox && x < ox + tw && y >= oy && y < oy + th {
                image.get_pixel(x - ox, y - oy).0
            } else {
                [0; 4]
            };
            let fade = if solid && coverage < 0.85 {
                let distance = (x as f32 + 0.5 - n * 0.5).hypot(y as f32 + 0.5 - n * 0.5) / n;
                ((distance - 0.428) / 0.055).clamp(0., 1.)
            } else {
                0.
            };
            let mut out = [0; 4];
            let shine = (1. - v).powi(3) * 0.062 + (1.8 - inset).clamp(0., 1.) * (1. - v) * 0.32;
            for j in 0..3 {
                let bg = ((base.0 >> (j * 8)) & 255) as f32;
                let raw = fg[j] as f32 + bg * (1. - fg[3] as f32 / 255.);
                out[j] = (lerp(lerp(raw.min(255.), bg, fade), 255., shine) * alpha).round() as u8;
            }
            out[3] = (255. * alpha).round() as u8;
            out
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn white_and_dark_symbols_retain_contrast_and_alpha() {
        for v in [0, 255] {
            let tile = Pixels::generate(24, 24, |x, y| {
                if (8..16).contains(&x) || (8..16).contains(&y) {
                    [v, v, v, 255]
                } else {
                    [0; 4]
                }
            })
            .app_icon()
            .unwrap();
            let p = |x: usize, y: usize| &tile.bgra[(y * SIDE as usize + x) * 4..][..4];
            assert_eq!(p(0, 0)[3], 0);
            assert_eq!(p(56, 56)[3], 255);
            assert!(p(56, 56)[0].abs_diff(p(25, 25)[0]) > 130);
            assert!(
                tile.bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|&v| v <= p[3]))
            );
        }
    }
    #[test]
    fn empty_icon_uses_initial() {
        assert!(Pixels::generate(64, 64, |_, _| [0; 4]).app_icon().is_none());
    }
}
