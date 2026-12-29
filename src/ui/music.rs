//! The desktop player and the picker share one layout and control renderer.
//! Only desktop instances register input targets, in desktop coordinates.
use super::*;
use crate::now_playing::{MUSIC_WIDGET, STYLES, Transport};

struct Player<'a, 'b> {
    u: &'a Ui<'b>,
    frame: Rect,
    scale: f32,
    live: bool,
    ink: Color,
}

fn timestamp(seconds: u64) -> String {
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

impl Ui<'_> {
    pub(super) fn cover_art(&self, b: Rect, rad: f32) {
        let c = self.c;
        let mut cache = self.art.cover.borrow_mut();
        if let Some(art) = &self.s.track.cover {
            if cache.as_ref().is_none_or(|(key, _)| key != art) {
                *cache = art.0.upload(c).ok().map(|image| (art.clone(), image));
            }
            if let Some((_, bitmap)) = cache.as_ref() {
                c.cover(bitmap, b, rad, 1.);
                c.rim(b.inset(0.5), rad, WHITE.a(0.16), 1.);
                return;
            }
        } else {
            *cache = None;
        }
        // Album-free sessions and offline previews have their own artwork.
        c.linear(
            b,
            rad,
            pt(b.x, b.y),
            pt(b.end(), b.bot()),
            rgb(0xfd9876),
            rgb(0x8233ad),
        );
        let k = b.w.min(b.h) / 100.;
        for (i, h) in [20., 36., 55., 29., 46., 35., 18.].into_iter().enumerate() {
            let x = b.cx() + (i as f32 - 3.) * 8. * k;
            c.round(
                r(x - 2.3 * k, b.cy() - h * k / 2., 4.6 * k, h * k),
                2.3 * k,
                WHITE.a(0.94),
            );
        }
    }

    pub(super) fn music(&self, frame: Rect, style: usize, live: bool) {
        let (_, _, w, h) = STYLES[style];
        let scale = (frame.w / w).min(frame.h / h);
        if scale <= 0. {
            return;
        }
        let b = frame.centered(w, h);
        let ink = match style {
            1 => rgb(0x222344),
            7 => rgb(0x282528),
            _ => WHITE,
        };
        let p = Player {
            u: self,
            frame,
            scale,
            live,
            ink,
        };
        self.c.scaled(scale, frame.mid(), || p.draw(b, style));
    }
}
impl Player<'_, '_> {
    fn hit(&self, b: Rect, act: Act) -> bool {
        if !self.live {
            return false;
        }
        let k = self.scale;
        let frame = self.frame;
        let z = frame
            .centered(b.w * k, b.h * k)
            .shift((b.cx() - frame.cx()) * k, (b.cy() - frame.cy()) * k);
        self.u.region(z, act);
        self.u.over(z, act)
    }
    fn demo(&self) -> bool {
        !self.live && !self.u.s.track.available
    }

    fn meta(&self, b: Rect, size: f32) {
        let u = self.u;
        let t = &u.s.track;
        let (title, artist) = if self.demo() {
            ("Afterglow", "Luma Studio")
        } else if !t.available {
            (
                u.t("Нет музыки", "Not playing"),
                u.t("Откройте плеер", "Open a player"),
            )
        } else {
            (
                if t.title.is_empty() {
                    u.t("Музыка", "Music")
                } else {
                    t.title.as_str()
                },
                if t.artist.is_empty() {
                    if t.playing {
                        u.t("Сейчас играет", "Now playing")
                    } else {
                        u.t("На паузе", "Paused")
                    }
                } else {
                    t.artist.as_str()
                },
            )
        };
        let line = size * 1.25;
        u.c.clip(b);
        u.c.strong(title, b.row(b.h * 0.5 - line, line), size, self.ink);
        u.c.txt(
            artist,
            b.row(b.h * 0.5, line),
            size * 0.81,
            self.ink.a(0.78),
        );
        u.c.unclip();
    }
    fn button(&self, b: Rect, act: Act, size: f32) {
        let u = self.u;
        let t = &u.s.track;
        let enabled = match act {
            Act::Media(verb) => t.supports(verb) || self.demo(),
            Act::Mute => u.s.status.audio || self.demo(),
            _ => true,
        };
        if enabled && self.hit(b, act) {
            u.c.round(b, b.w.min(b.h) * 0.4, self.ink.a(0.13));
        } else if !enabled && t.available {
            self.hit(b, Act::Block);
        }
        let ink = self.ink.a(if enabled { 1. } else { 0.38 });
        match act {
            Act::Media(Transport::Toggle) if t.playing || self.demo() => {
                for dx in [-0.21, 0.21] {
                    u.c.round(
                        b.centered(size * 0.245, size * 0.88).shift(dx * size, 0.),
                        size * 0.065,
                        ink,
                    );
                }
            }
            Act::Page(Page::Widgets) => {
                for x in [-6., 0., 6.] {
                    u.c.dot(b.cx() + x, b.cy(), 1.85, ink);
                }
            }
            _ => {
                let glyph = match act {
                    Act::Media(Transport::Prev) => "\u{e892}",
                    Act::Media(Transport::Next) => "\u{e893}",
                    Act::Mute if u.s.status.muted => "\u{e74f}",
                    Act::Mute => "\u{e767}",
                    _ => "\u{e768}",
                };
                u.c.sym(glyph, b, size, ink);
            }
        }
    }
    fn controls(&self, b: Rect, size: f32) {
        let w = b.w / 3.;
        for (i, verb) in [Transport::Prev, Transport::Toggle, Transport::Next]
            .into_iter()
            .enumerate()
        {
            let btn = b.sub(i as f32 * w, 0., w, b.h);
            self.button(
                btn.centered(w.min(b.h + 4.), b.h),
                Act::Media(verb),
                if i == 1 { size } else { size * 0.76 },
            );
        }
    }
    fn bar(&self, b: Rect, value: f32, height: f32, slide: Option<Slide>) -> f32 {
        let u = self.u;
        let preview = slide
            .filter(|_| self.live)
            .and_then(|s| u.s.slider_preview(s, None));
        let fraction = preview.unwrap_or(value).clamp(0., 1.);
        let hover = slide.is_some_and(|s| self.hit(b, Act::Slide(s)));
        let line = b.centered(b.w, height);
        u.c.round(line, height * 0.5, self.ink.a(0.25));
        if fraction > 0. {
            u.c.round(
                r(line.x, line.y, line.w * fraction, line.h),
                height * 0.5,
                self.ink,
            );
        }
        if hover || preview.is_some() {
            u.c.dot(line.x + line.w * fraction, line.cy(), 4.8, self.ink);
        }
        fraction
    }
    fn timeline(&self, b: Rect, labels: bool) {
        let u = self.u;
        let t = &u.s.track;
        let (elapsed, duration) = if self.demo() {
            (83, 256)
        } else {
            (t.elapsed, t.duration)
        };
        let value = if duration > 0 {
            elapsed as f32 / duration as f32
        } else {
            0.
        };
        let amount = self.bar(
            b,
            value,
            if labels { 3.8 } else { 3. },
            t.seekable.then_some(Slide::Seek(t.item)),
        );
        if labels {
            let (left, right) = if duration > 0 {
                (
                    timestamp((amount as f64 * duration as f64).round() as u64),
                    timestamp(duration),
                )
            } else if t.available {
                (timestamp(elapsed), String::new())
            } else {
                ("–:––".into(), "–:––".into())
            };
            let row = b.row(b.h * 0.5 + 5., 15.);
            u.c.txt(&left, row, 10., self.ink.a(0.81));
            u.c.right(&right, row, 10., self.ink.a(0.81));
        }
    }
    fn volume(&self, b: Rect) {
        let status = &self.u.s.status;
        self.button(b.sub(0., 0., 25., b.h), Act::Mute, 14.);
        self.bar(
            b.sub(31., 0., b.w - 34., b.h),
            if status.muted { 0. } else { status.sound },
            3.,
            status.audio.then_some(Slide::Volume),
        );
    }
    fn draw(&self, b: Rect, style: usize) {
        let u = self.u;
        let c = u.c;
        let rad = match style {
            1 | 4 => b.h / 2.,
            6 => 26.,
            7 => 18.,
            _ => 22.,
        };
        let z = |x, y, w, h| b.sub(x, y, w, h);
        c.shadow(b, rad, 16., 6., 0.22);
        if matches!(style, 0 | 1 | 4) {
            let tint = if style == 1 {
                rgb(0xdcdeff).a(0.63)
            } else {
                rgb(0x10121b).a(0.53)
            };
            if self.live && u.liquid(Surface::Widget, u.s.screen, b, rad, style != 1) {
                c.round(b, rad, tint.a(0.57));
            } else if self.live {
                u.art.glass(c, u.s.screen, b, rad, tint, 0.94);
            } else {
                c.round(b, rad, tint);
            }
            let shine = if style == 1 {
                WHITE.a(0.48)
            } else {
                WHITE.a(0.115)
            };
            c.linear(
                b,
                rad,
                pt(b.x, b.y),
                pt(b.end(), b.bot()),
                shine,
                shine.a(0.02),
            );
        }
        match style {
            0 => {
                self.meta(z(22., 13., 268., 52.), 20.);
                self.button(z(292., 16., 38., 34.), Act::Page(Page::Widgets), 16.);
                self.timeline(z(22., 66., 304., 18.), true);
                u.cover_art(z(23., 110., 34., 34.), 8.);
                self.controls(z(78., 104., 192., 46.), 25.);
                self.button(z(287., 108., 39., 39.), Act::Mute, 20.);
            }
            1 | 4 => {
                let tiny = style == 4;
                let side = if tiny { 40. } else { 56. };
                let x = (b.h - side) * 0.5 + 3.;
                u.cover_art(z(x, x - 3., side, side), if tiny { 11. } else { 15. });
                let start = x + side + if tiny { 10. } else { 14. };
                let end = if tiny { 47. } else { 65. };
                self.meta(
                    z(start, 1., b.w - start - end, b.h - 2.),
                    if tiny { 13.5 } else { 17. },
                );
                self.button(
                    z(b.w - end, 0., end, b.h).sq(if tiny { 33. } else { 42. }),
                    Act::Media(Transport::Toggle),
                    if tiny { 16. } else { 21. },
                );
            }
            2 => {
                c.gradient(b, rad, rgb(0x2c2b31), rgb(0x111014));
                let sleeve = z(12., 12., 200., 140.);
                c.round(sleeve, 15., BLACK.a(0.56));
                c.mask(sleeve, 15., 1.);
                u.cover_art(sleeve, 0.);
                c.gradient(sleeve, 0., BLACK.a(0.22), BLACK.a(0.97));
                c.unmask();
                u.cover_art(z(25., 23., 53., 53.), 10.);
                for (i, height) in [
                    6., 13., 21., 11., 16., 25., 19., 9., 15., 8., 19., 14., 26., 13., 7., 16., 9.,
                ]
                .into_iter()
                .enumerate()
                {
                    c.round(
                        z(92. + 6. * i as f32, 50. - height / 2., 3., height),
                        1.5,
                        WHITE.a(0.55),
                    );
                }
                self.meta(z(25., 79., 173., 34.), 14.);
                self.timeline(z(25., 112., 173., 16.), true);
                for (i, act) in [
                    Act::Mute,
                    Act::Media(Transport::Toggle),
                    Act::Media(Transport::Prev),
                    Act::Media(Transport::Next),
                ]
                .into_iter()
                .enumerate()
                {
                    let key = z(
                        219. + (i % 2) as f32 * 60.,
                        12. + (i / 2) as f32 * 73.,
                        54.,
                        67.,
                    );
                    c.gradient(
                        key,
                        13.,
                        WHITE.a(if i == 1 { 0.16 } else { 0.08 }),
                        WHITE.a(0.045),
                    );
                    c.rim(key.inset(0.5), 12., WHITE.a(0.08), 1.);
                    self.button(key, act, if i == 1 { 20. } else { 17. });
                }
            }
            3 => {
                c.linear(
                    b,
                    rad,
                    pt(b.x, b.y),
                    pt(b.cx(), b.bot()),
                    rgb(0x444c69),
                    rgb(0x191c25),
                );
                u.cover_art(z(16., 16., 170., 170.), 13.);
                self.meta(z(206., 19., 165., 46.), 17.);
                self.timeline(z(206., 67., 165., 18.), true);
                self.controls(z(204., 102., 170., 42.), 23.);
                self.volume(z(201., 154., 173., 26.));
            }
            5 => {
                c.linear(
                    b,
                    rad,
                    pt(b.x, b.y),
                    pt(b.end(), b.bot()),
                    rgb(0x55312d),
                    rgb(0x1a181b),
                );
                let disc = z(12., 12., 114., 114.);
                c.round(disc, 57., rgb(0x0b0a0e));
                for j in 0..10 {
                    let ring = disc.inset(2. + j as f32 * 2.5);
                    c.rim(
                        ring,
                        ring.w / 2.,
                        WHITE.a(if j % 3 == 0 { 0.14 } else { 0.06 }),
                        1.,
                    );
                }
                u.cover_art(disc.sq(57.), 28.5);
                c.dot(disc.cx(), disc.cy(), 4., rgb(0x181219));
                self.meta(z(141., 15., 177., 44.), 17.);
                self.timeline(z(141., 61., 177., 17.), false);
                self.controls(z(140., 83., 180., 40.), 21.);
            }
            6 => {
                u.cover_art(b, rad);
                c.linear(
                    b,
                    rad,
                    pt(b.cx(), b.y),
                    pt(b.cx(), b.bot() - 30.),
                    BLACK.a(0.09),
                    rgb(0x0d0919).a(0.95),
                );
                self.meta(z(17., 90., 174., 42.), 17.);
                self.timeline(z(18., 134., 172., 16.), false);
                self.controls(z(14., 154., 180., 42.), 22.);
            }
            _ => {
                c.round(b, rad, rgb(0xfffaf2));
                u.cover_art(z(12., 12., 92., 92.), 10.);
                self.meta(z(120., 12., 185., 39.), 16.);
                self.timeline(z(120., 52., 185., 15.), false);
                self.controls(z(115., 70., 180., 34.), 18.);
            }
        }
        let active = self.live && u.hot(Act::Widget(MUSIC_WIDGET));
        c.rim(
            b.inset(0.6),
            rad - 0.6,
            WHITE.a(if active {
                0.78
            } else if style == 1 {
                0.72
            } else if style == 0 || style == 4 {
                0.35
            } else {
                0.14
            }),
            1.2,
        );
    }
}

// Stable layout for --gallery using the same drawing path as the widgets.
pub fn music_gallery(s: &State, c: &Canvas, art: &Art) {
    let u = Ui {
        s,
        c,
        art,
        p: Palette::new(s),
        hits: Default::default(),
        areas: Default::default(),
        owner: Cell::new(None),
        clip: Cell::new(s.screen),
        drawing: Default::default(),
    };
    c.cover(&art.frost, s.screen, 0., 1.);
    c.linear(
        s.screen,
        0.,
        pt(0., 0.),
        pt(1500., 1046.),
        rgb(0x201d41).a(0.57),
        rgb(0x0c0f25).a(0.76),
    );
    c.strong("Музыка", r(85., 45., 800., 79.), 58., WHITE);
    c.right(
        concat!("Luma Shell   /   ", env!("CARGO_PKG_VERSION")),
        r(820., 67., 704., 55.),
        23.,
        WHITE.a(0.83),
    );
    for (i, x, y, k) in [
        (0, 308., 283., 1.21),
        (5, 308., 585., 1.2),
        (4, 308., 852., 1.36),
        (3, 805., 342., 1.2),
        (6, 805., 760., 1.48),
        (1, 1302., 272., 1.21),
        (2, 1302., 552., 1.21),
        (7, 1302., 830., 1.24),
    ] {
        let (label, _, w, h) = STYLES[i];
        let b = r(x - w * k / 2., y - h * k / 2., w * k, h * k);
        u.music(b, i, false);
        c.ctr(
            label,
            r(x - 210., b.bot() + 16., 420., 32.),
            20.,
            WHITE.a(0.85),
        );
    }
}
