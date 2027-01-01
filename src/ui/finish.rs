//! Shared paint for the two configurable desktop surfaces and their swatches.
//! Only the material layer fades. Artwork, controls and labels keep full opacity.
use super::*;

impl AccessoryLook {
    pub fn colors(self, base: [Color; 2]) -> [Color; 2] {
        match self.palette {
            1 => [rgb(0x6046a5), rgb(0x1a193d)],
            2 => [rgb(0x13736f), rgb(0x072e3c)],
            3 => [rgb(0xa04d6a), rgb(0x391940)],
            _ => base,
        }
    }
    pub fn accent(self, base: Color) -> Color {
        match self.palette {
            1 => rgb(0xe0c1ff),
            2 => rgb(0x8dffe4),
            3 => rgb(0xffd09b),
            _ => base,
        }
    }
    pub fn shadow(self) -> f32 {
        ((self.transparency - 0.24) * 1.1).clamp(0., 0.8)
    }
}

impl Ui<'_> {
    pub(super) fn accessory_fill(
        &self,
        b: Rect,
        rad: f32,
        look: AccessoryLook,
        base: [Color; 2],
        wallpaper: bool,
    ) {
        let c = self.c;
        let [top, bottom] = look.colors(base);
        let alpha = 1. - look.transparency;
        let a = pt(b.x, b.y);
        let z = pt(b.end(), b.bot());
        // The alpha group also fades the edges of the shine, avoiding a stray
        // opaque reflection at full transparency. The outline is independent.
        if alpha > 0. {
            match look.material {
                1 => {
                    c.mask(b, rad, alpha);
                    if wallpaper {
                        self.art.glass(c, self.s.screen, b, 0., top.a(0.), 1.);
                    }
                    let tint = if wallpaper { 0.68 } else { 1. };
                    c.linear(
                        b,
                        0.,
                        a,
                        z,
                        top.mix(WHITE, 0.25).a(tint),
                        bottom.mix(WHITE, 0.10).a(tint),
                    );
                    c.gradient(b, 0., WHITE.a(0.1), WHITE.a(0.));
                    c.unmask();
                }
                2 => {
                    c.mask(b, rad, alpha);
                    c.linear(
                        b,
                        0.,
                        a,
                        z,
                        top.mix(rgb(0x428db7), 0.25),
                        bottom.mix(rgb(0x6c48a8), 0.32),
                    );
                    let k = b.w.max(b.h);
                    c.dot(
                        b.end() - k * 0.1,
                        b.bot() + k * 0.3,
                        k * 0.56,
                        rgb(0xed96ff).a(0.14),
                    );
                    c.linear(
                        b,
                        0.,
                        pt(b.x, b.bot()),
                        pt(b.cx(), b.y),
                        rgb(0x45ebff).a(0.20),
                        WHITE.a(0.),
                    );
                    c.gradient(b.row(0., b.h * 0.46), 0., WHITE.a(0.25), WHITE.a(0.));
                    c.unmask();
                }
                _ => c.linear(b, rad, a, z, top.a(alpha), bottom.a(alpha)),
            }
        }
        if look.outline > 0. {
            c.rim(b.inset(0.5), (rad - 0.5).max(0.), WHITE.a(look.outline), 1.);
        }
    }
    pub(super) fn accessory_sample(&self, b: Rect, target: Accessory, look: AccessoryLook) {
        let c = self.c;
        c.linear(
            b,
            10.,
            pt(b.x, b.y),
            pt(b.end(), b.bot()),
            rgb(0x93aee1),
            rgb(0x5c528b),
        );
        c.mask(b, 10., 1.);
        c.dot(
            b.x + b.w * 0.84,
            b.bot() + 13.,
            b.w * 0.57,
            rgb(0xecafd0).a(0.76),
        );
        c.dot(b.x, b.y - 12., b.w * 0.55, rgb(0x93cddf).a(0.82));
        c.unmask();
        match target {
            Accessory::Island => {
                let pill = b.centered((b.w - 14.).min(92.), 23.);
                self.accessory_fill(
                    pill,
                    11.5 * look.rounding,
                    look,
                    [rgb(0x131419), rgb(0x030305)],
                    false,
                );
                let ink = look.accent(rgb(0x8ce8c2));
                c.dot(pill.x + 12., pill.cy(), 3.5, ink);
                for (n, h) in [4., 9., 13., 6.].into_iter().enumerate() {
                    c.round(
                        pill.sub(pill.w - 24. + n as f32 * 4., (23. - h) / 2., 2.2, h),
                        1.1,
                        ink,
                    )
                }
            }
            Accessory::Weather => {
                let tile = b.centered((b.w - 14.).min(76.), 40.);
                self.accessory_fill(
                    tile,
                    9. * look.rounding,
                    look,
                    [rgb(0x2e7bd8), rgb(0x74c4ef)],
                    false,
                );
                c.strong("21°", tile.pad(7., 0.), 14., WHITE);
                let x = tile.end() - 13.;
                c.dot(x, tile.cy() - 3., 5., rgb(0xffdf7b));
                c.dot(x - 5., tile.cy() + 1., 4., WHITE);
                c.round(r(x - 11., tile.cy() + 1., 15., 5.), 2.5, WHITE);
            }
        }
    }
}
