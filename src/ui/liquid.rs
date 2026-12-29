//! Native alpha surfaces let the compositor supply the live scene. Desktop
//! widgets, previews and opaque targets still sample the wallpaper texture.
use super::*;
use crate::glass::{Pack, SIDE};

#[derive(Clone, Copy)]
pub(super) enum Surface {
    Dock,
    DockTip,
    Bar,
    Window,
    Menu,
    Widget,
    Search,
}

impl Ui<'_> {
    pub(super) fn live_glass(&self, surface: Surface) -> bool {
        self.s.shell
            && !self.s.demo
            && self.c.live_backdrop
            && !matches!(surface, Surface::Widget)
            && self.material(surface).is_some()
    }
    pub(super) fn material(&self, surface: Surface) -> Option<&Pack> {
        let st = &self.s.pref.style;
        let on = match surface {
            Surface::Dock | Surface::DockTip => st.glass_dock,
            Surface::Bar => st.glass_bar,
            Surface::Window => st.glass_windows,
            Surface::Menu | Surface::Search => st.glass_menus,
            Surface::Widget => st.glass_widgets,
        };
        if on { self.s.glass() } else { None }
    }
    pub(super) fn client_backdrop(&self) -> Rect {
        let s = self.s;
        if !s.shell || self.owner.get().is_none() || s.display_size.w <= 0. {
            return s.screen;
        }
        let origin = s.surface_origin;
        // Some Wayland compositors withhold global coordinates. Centre the
        // sample in that case instead of sampling beyond the wallpaper.
        let d = s.display_size;
        let p = if origin.x == 0. && origin.y == 0. && cfg!(target_os = "linux") {
            pt((d.w - s.screen.w) * 0.5, (d.h - s.screen.h) * 0.5)
        } else {
            origin
        };
        d.shift(-p.x, -p.y)
    }
    // One shared, stretched eight-piece border. No per-frame pixel loops.
    pub(super) fn liquid_rim(&self, pack: &Pack, b: Rect, rad: f32, strength: f32) {
        if strength <= 0. || b.w <= 1. || b.h <= 1. {
            return;
        }
        let c = self.c;
        let radius = rad.min(b.h * 0.5).min(b.w * 0.5).max(0.);
        if radius >= 5. {
            if self.art.lens.get().is_none()
                && let Ok(bitmap) = c.upload(SIDE as u32, SIDE as u32, pack.pixels())
            {
                let _ = self.art.lens.set(bitmap);
            }
            if let Some(bitmap) = self.art.lens.get() {
                let segments = |start: f32, size: f32| {
                    [
                        (start, radius, 0., 63.),
                        (start + radius, size - 2. * radius, 63., 2.),
                        (start + size - radius, radius, 65., 63.),
                    ]
                };
                for (x, w, sx, sw) in segments(b.x, b.w) {
                    for (y, h, sy, sh) in segments(b.y, b.h) {
                        if w < 0.1 || h < 0.1 || sw == 2. && sh == 2. {
                            continue;
                        }
                        c.bitmap(
                            bitmap,
                            r(x, y, w, h),
                            Some(r(sx, sy, sw, sh)),
                            strength.min(1.),
                        );
                    }
                }
            }
        }
        let px = 1. / self.s.scale.max(0.7);
        c.rim(
            b.inset(px * 0.5),
            (radius - px * 0.5).max(0.),
            WHITE.a(strength * 0.48),
            px,
        );
        c.clip(b.row(0., b.h * 0.42));
        c.rim(
            b.inset(px * 1.45),
            (radius - px * 1.45).max(0.),
            WHITE.a(strength * 0.42),
            px,
        );
        c.unclip();
    }
    /// Bend the reduced texture at the perimeter using the sampled curvature
    /// in the pack. Only edge strips change, avoiding an extra screen copy.
    fn refract(&self, pack: &Pack, b: Rect, bounds: Rect, amount: f32) {
        if amount < 0.01 || b.w < 20. || b.h < 20. {
            return;
        }
        let size = bitmap_size(&self.art.frost);
        let sx = size.width / bounds.w;
        let sy = size.height / bounds.h;
        let band = (b.w.min(b.h) * 0.24).min(14.);
        let step = band / pack.bend().len() as f32;
        let sample = |area: Rect, dx: f32, dy: f32| {
            let dst = area.intersect(bounds);
            if dst.w <= 0. || dst.h <= 0. {
                return;
            }
            let src = r(
                (dst.x - bounds.x + dx).clamp(0., (bounds.w - dst.w).max(0.)) * sx,
                (dst.y - bounds.y + dy).clamp(0., (bounds.h - dst.h).max(0.)) * sy,
                dst.w * sx,
                dst.h * sy,
            );
            self.c
                .bitmap(&self.art.frost, dst, Some(src), amount.min(1.));
        };
        for (i, &bend) in pack.bend().iter().enumerate() {
            let d = i as f32 * step;
            let offset = bend as f32 / 255. * band * 2.45 * amount;
            sample(b.row(d, step), 0., offset);
            sample(b.row(b.h - d - step, step), 0., -offset);
            sample(b.sub(d, 0., step, b.h), offset, 0.);
            sample(b.sub(b.w - d - step, 0., step, b.h), -offset, 0.);
        }
    }
    // Simulate edge refraction without sampling other applications.
    pub(super) fn lens_edge(&self, pack: &Pack, b: Rect, rad: f32, lens: f32) {
        if lens <= 0. {
            return;
        }
        let step = 1. / self.s.scale.max(0.7);
        let color = self.p.tint.mix(WHITE, 0.55);
        for (i, &bend) in pack.bend().iter().enumerate() {
            let inset = (i as f32 + 0.5) * step;
            let alpha = 0.12 * lens * (bend as f32 / 255.);
            self.c
                .rim(b.inset(inset), (rad - inset).max(0.), color.a(alpha), step);
        }
    }
    /// Returns false when the selected surface should use the classic style.
    pub(super) fn liquid(
        &self,
        surface: Surface,
        screen: Rect,
        b: Rect,
        radius: f32,
        dark: bool,
    ) -> bool {
        let Some(pack) = self.material(surface) else {
            return false;
        };
        let s = self.s;
        let style = &s.pref.style;
        let effect = pack.optics(style);
        let rim = if matches!(surface, Surface::Dock) {
            1. - style.dock_border_transparency
        } else {
            1.
        };
        let c = self.c;
        let rad = radius.max(0.).min(b.h.min(b.w) * 0.5);
        let reading = matches!(
            surface,
            Surface::Menu | Surface::Widget | Surface::Window | Surface::Search
        );
        let animated = s.wall_meta.is_some_and(|m| m.3);
        let clarity = effect.clarity * s.pref.glass;
        let backing = if dark { rgb(0x10131f) } else { rgb(0xf7faff) };
        let live = self.live_glass(surface);
        let body = if live && reading {
            let transmission = if style.contrast {
                0.12
            } else if matches!(surface, Surface::Window) {
                0.73
            } else {
                0.51
            };
            1. - transmission * clarity
        } else if reading {
            if style.contrast {
                0.91
            } else {
                0.84 - 0.51 * clarity
            }
        } else if matches!(surface, Surface::Bar) {
            0.46 - 0.25 * clarity
        } else {
            0.38 - 0.34 * clarity
        };
        let opacity = if live {
            0.
        } else if reading {
            0.78 + 0.22 * effect.frost
        } else if animated {
            0.
        } else {
            0.13 + 0.64 * effect.frost
        };
        if opacity > 0. {
            let size = bitmap_size(&self.art.frost);
            let (sx, sy) = (screen.w / size.width, screen.h / size.height);
            let bounds = match s.pref.wallpaper_fit {
                1 => screen.centered(size.width * sx.min(sy), size.height * sx.min(sy)),
                2 => screen,
                _ => screen.centered(size.width * sx.max(sy), size.height * sx.max(sy)),
            };
            let part = b.intersect(bounds);
            c.mask(b, rad, 1.);
            if part.w > 0. && part.h > 0. {
                let (x, y) = (size.width / bounds.w, size.height / bounds.h);
                c.bitmap(
                    &self.art.frost,
                    part,
                    Some(r(
                        (part.x - bounds.x) * x,
                        (part.y - bounds.y) * y,
                        part.w * x,
                        part.h * y,
                    )),
                    opacity,
                );
                self.refract(pack, b, bounds, effect.lens * rim);
            }
            c.unmask();
        }
        c.round(b, rad, backing.mix(self.p.tint, effect.tint * 0.45).a(body));
        if live {
            self.lens_edge(pack, b, rad, effect.lens * rim);
        }
        if effect.shine > 0. {
            let spec = effect.shine;
            c.linear(
                b,
                rad,
                pt(b.x, b.y),
                pt(b.end(), b.bot()),
                WHITE.a(spec * if dark { 0.13 } else { 0.29 }),
                self.p.tint.a(spec * effect.tint * 0.34),
            );
            c.gradient(b, rad, WHITE.a(spec * 0.10), BLACK.a(spec * 0.06));
            // Glints follow the pointer, using the existing hover redraws.
            let dir = if b.contains(s.pointer) {
                ((s.pointer.x - b.x) / b.w).clamp(0.05, 0.95)
            } else {
                0.22
            };
            let start = pt(b.x + b.w * dir, b.y);
            let end = pt(start.x + b.w * 0.16, b.y + (b.h * 0.63).min(90.));
            c.linear(
                b,
                rad,
                start,
                end,
                WHITE.a(spec * if dark { 0.08 } else { 0.18 }),
                WHITE.a(0.),
            );
        }
        if !matches!(surface, Surface::Window) {
            self.liquid_rim(pack, b, rad, effect.shine * rim);
        }
        true
    }
    pub(super) fn icon_gloss(&self, b: Rect, surface: Surface) {
        if !self.s.pref.style.glass_icons || b.w < 16. {
            return;
        }
        let Some(pack) = self.material(surface) else {
            return;
        };
        let strength = pack.optics(&self.s.pref.style).shine;
        if strength < 0.01 {
            return;
        }
        let radius = b.w * 0.238;
        let c = self.c;
        c.linear(
            b,
            radius,
            pt(b.x, b.y),
            pt(b.cx(), b.cy()),
            WHITE.a(strength * 0.41),
            WHITE.a(0.),
        );
        c.rim(b.inset(0.55), radius - 0.55, WHITE.a(strength * 0.55), 1.);
        c.clip(b.row(0., b.h * 0.44));
        c.rim(b.inset(1.65), radius - 1.65, WHITE.a(strength * 0.28), 1.);
        c.unclip();
    }
    pub(super) fn glass_control(&self, b: Rect, rad: f32) {
        if b.intersect(self.clip.get()).h <= 0. {
            return;
        }
        let target = if self.owner.get().is_some() {
            Surface::Window
        } else {
            Surface::Menu
        };
        if let Some(pack) = self.material(target) {
            let k = pack.optics(&self.s.pref.style).shine;
            if k > 0. {
                self.c.gradient(b, rad, WHITE.a(0.17 * k), WHITE.a(0.));
                self.c.rim(
                    b.inset(0.55),
                    (rad - 0.55).max(0.),
                    WHITE.a(if self.p.dark { 0.28 * k } else { 0.77 * k }),
                    1.,
                );
            }
        }
    }
}
