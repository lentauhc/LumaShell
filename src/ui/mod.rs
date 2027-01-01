use crate::{assets::Art, data::*, files::*, geom::*, model::*, paint::*, tools::*};
use std::{
    cell::{Cell, RefCell},
    time::Instant,
};
mod clients;
mod desktop;
mod finder;
mod finish;
mod island;
mod launcher;
mod liquid;
mod nature;
use liquid::Surface;
mod menus;
mod music;
pub use music::music_gallery;
mod settings;
mod widgets;
mod windows;

pub struct Palette {
    pub dark: bool,
    pub ink: Color,
    pub sub: Color,
    pub faint: Color,
    pub line: Color,
    pub card: Color,
    pub base: Color,
    pub tint: Color,
    pub inset: Color,
    pub hover: Color,
    pub selected: Color,
    pub raised: Color,
    pub panel: Color,
}
impl Palette {
    fn new(s: &State) -> Self {
        let dark = s.dark();
        let tint = s.accent();
        let opacity = 1. - s.pref.glass * 0.24;
        if dark {
            let ink = rgb(0xf9f9fb);
            Self {
                dark,
                ink,
                sub: ink.a(0.68),
                faint: ink.a(0.47),
                line: WHITE.a(0.11),
                card: WHITE.a(0.059),
                base: rgb(0x232326),
                tint,
                inset: WHITE.a(0.09),
                hover: WHITE.a(0.095),
                selected: WHITE.a(0.165),
                raised: rgb(0x525255),
                panel: rgb(0x252529).a(opacity),
            }
        } else {
            let ink = rgb(0x1b1b1e);
            Self {
                dark,
                ink,
                sub: ink.a(0.64),
                faint: ink.a(0.45),
                line: BLACK.a(0.092),
                card: WHITE.a(0.78),
                base: rgb(0xf7f7f9),
                tint,
                inset: BLACK.a(0.052),
                hover: BLACK.a(0.056),
                selected: BLACK.a(0.107),
                raised: WHITE,
                panel: rgb(0xf6f6f8).a(opacity),
            }
        }
    }
    fn choose(&self, light: u32, dark: u32) -> Color {
        rgb(if self.dark { dark } else { light })
    }
}
struct Ui<'a> {
    s: &'a State,
    c: &'a Canvas,
    art: &'a Art,
    p: Palette,
    hits: RefCell<Vec<Hit>>,
    areas: RefCell<Vec<Area>>,
    owner: Cell<Option<App>>,
    clip: Cell<Rect>,
    drawing: Cell<Rect>,
}
#[derive(Clone, Copy)]
pub enum Scene {
    All,
    Wallpaper(bool),
    Client(App),
    Overlay,
    Toast,
    Island,
    Firefly,
    Update(Point),
}
pub fn draw(s: &mut State, c: &Canvas, art: &Art) {
    scene(s, c, art, Scene::All);
}
pub fn scene(s: &mut State, c: &Canvas, art: &Art, scene: Scene) {
    if matches!(scene, Scene::All | Scene::Wallpaper(_)) {
        s.arrange_desktop();
    }
    let hits = std::mem::take(&mut s.hits);
    let areas = std::mem::take(&mut s.areas);
    let u = Ui {
        s,
        c,
        art,
        p: Palette::new(s),
        hits: RefCell::new(hits),
        areas: RefCell::new(areas),
        owner: Cell::new(None),
        clip: Cell::new(s.screen),
        drawing: Default::default(),
    };
    u.hits.borrow_mut().clear();
    u.areas.borrow_mut().clear();
    match scene {
        Scene::All => u.render(),
        Scene::Wallpaper(_primary) => {
            match s.pref.wallpaper_fit {
                1 => c.fit(&art.wall, s.screen),
                2 => c.bitmap(&art.wall, s.screen, None, 1.),
                _ => c.cover(&art.wall, s.screen, 0., 1.),
            }
            u.region(s.screen, Act::Desktop);
            if s.pref.show_desktop {
                u.desktop_files();
            }
            u.widgets();
            if s.pref.warm {
                c.rect(s.screen, rgb(0xff8b31).a(0.135));
            }
        }
        Scene::Client(app) => {
            if let Some(mut win) = s
                .win(app)
                .or_else(|| s.leaving.as_ref().map(|l| &l.win).filter(|w| w.app == app))
                .cloned()
            {
                win.b = s.screen;
                if u.live_glass(Surface::Window) {
                    c.clear_alpha();
                } else {
                    c.rect(s.screen, u.p.base);
                }
                u.window(&win);
            }
        }
        Scene::Overlay => {
            c.clear_alpha();
            c.rect(s.screen, BLACK.a(1. / 255.));
            if s.panel == Panel::Mission {
                u.mission();
            }
            if matches!(s.panel, Panel::Launchpad | Panel::Menu(Menu::Launcher)) {
                u.launchpad();
                u.dock();
            }
            u.popup();
        }
        Scene::Toast => u.toast(),
        Scene::Island => u.island(),
        Scene::Firefly => u.firefly(),
        Scene::Update(origin) => {
            let b = r(origin.x + 7., origin.y + 6., 112., 30.);
            let hot = u.over(b, Act::InstallUpdate);
            c.shadow(b, 15., 5., 2., 0.16);
            c.round(b, 15., u.p.base.a(if hot { 0.98 } else { 0.89 }));
            c.rim(
                b.inset(0.5),
                14.5,
                WHITE.a(if u.p.dark { 0.21 } else { 0.72 }),
                1.,
            );
            c.sym("\u{e118}", b.sub(10., 0., 18., 30.), 14., u.p.tint);
            c.ctr(
                u.t("Обновить", "Update"),
                b.sub(28., 0., 76., 30.),
                13.,
                u.p.ink,
            );
            u.region(b, Act::InstallUpdate);
        }
    }
    let Ui {
        hits,
        areas,
        drawing,
        ..
    } = u;
    s.hits = hits.into_inner();
    s.areas = areas.into_inner();
    s.draw_area = drawing.get();
}
impl Ui<'_> {
    fn t<'b>(&self, a: &'b str, b: &'b str) -> &'b str {
        self.s.t(a, b)
    }
    fn region(&self, b: Rect, act: Act) {
        let rect = b.intersect(self.clip.get());
        if rect.w > 0. && rect.h > 0. {
            self.hits.borrow_mut().push(Hit {
                rect,
                act,
                owner: self.owner.get(),
            });
        }
    }
    fn scrollable(&self, b: Rect, zone: Scroll, total: f32) {
        let max = (total - b.h).max(0.);
        self.areas.borrow_mut().push(Area {
            owner: self.owner.get(),
            zone,
            rect: b,
            max,
        });
        if max > 0. && (b.contains(self.s.pointer) || self.s.offset(zone) > 0.) {
            let h = (b.h * b.h / total).max(20.);
            let y = b.y + 3. + (b.h - 6. - h) * (self.s.offset(zone) / max).clamp(0., 1.);
            let act = Act::Scroll(zone);
            let thumb = r(b.end() - 8., y, 6., h);
            self.c.round(
                thumb,
                3.,
                self.p.ink.a(if self.hot(act) { 0.50 } else { 0.25 }),
            );
            self.region(thumb.pad(-3., 0.), act);
        }
    }
    fn clipped(&self, b: Rect, draw: impl FnOnce()) {
        let old = self.clip.get();
        self.clip.set(b.intersect(old));
        self.c.clip(b);
        draw();
        self.c.unclip();
        self.clip.set(old);
    }
    fn hot(&self, act: Act) -> bool {
        self.s.hover == act
    }
    fn over(&self, b: Rect, act: Act) -> bool {
        b.contains(self.s.pointer) && self.hot(act)
    }
    fn panel(&self, b: Rect, rad: f32) {
        let c = self.c;
        c.shadow(b, rad, 24., 8., 0.25);
        if self.liquid(Surface::Menu, self.s.screen, b, rad, self.p.dark) {
            self.region(b, Act::Block);
            return;
        }
        self.art.glass(c, self.s.screen, b, rad, self.p.panel, 0.90);
        c.rim(
            b.inset(0.7),
            rad - 0.7,
            WHITE.a(if self.p.dark { 0.23 } else { 0.76 }),
            1.1,
        );
        c.rim(b, rad, BLACK.a(0.19), 0.8);
        self.region(b, Act::Block);
    }
    fn card(&self, b: Rect) {
        let glass = self
            .material(if self.owner.get().is_some() {
                Surface::Window
            } else {
                Surface::Menu
            })
            .is_some();
        let fill = if glass && !self.s.pref.style.contrast {
            if self.p.dark {
                WHITE.a(0.104)
            } else {
                WHITE.a(0.46)
            }
        } else {
            self.p.card
        };
        self.c.round(b, 13., fill);
        self.glass_control(b, 13.);
        self.c.rim(b, 13., self.p.line, 0.8);
    }
    fn button(&self, b: Rect, title: &str, act: Act, primary: bool) {
        let c = self.c;
        let p = &self.p;
        let rad = b.h / 2.;
        let fill = if primary { p.tint } else { p.raised };
        c.shadow(b, rad, 2.5, 1., if primary { 0.13 } else { 0.08 });
        c.round(b, rad, fill);
        self.glass_control(b, rad);
        c.rim(b, rad, if primary { BLACK.a(0.05) } else { p.line }, 0.85);
        if self.over(b, act) {
            c.round(b, rad, if primary { WHITE.a(0.12) } else { p.hover })
        }
        c.ctr(
            title,
            b.pad(7., 0.),
            13.,
            if primary { WHITE } else { p.ink },
        );
        self.region(b, act)
    }
    fn tool(&self, b: Rect, icon: &str, act: Act, selected: bool) {
        if selected || self.over(b, act) {
            self.c.round(
                b,
                b.h / 2.,
                if selected {
                    self.p.selected
                } else {
                    self.p.hover
                },
            );
        }
        self.c.sym(icon, b, 15.5, self.p.ink);
        self.region(b, act)
    }
    fn pill(&self, b: Rect) {
        let c = self.c;
        let p = &self.p;
        c.shadow(b, b.h / 2., 2., 1., 0.052);
        c.round(
            b,
            b.h / 2.,
            p.choose(0xffffff, 0x3c3c40)
                .a(if self.material(Surface::Window).is_some() {
                    0.50
                } else {
                    1.
                }),
        );
        self.glass_control(b, b.h / 2.);
        c.rim(b, b.h / 2., p.line, 0.8);
    }
    fn badge(&self, b: Rect, sym: &str, col: Color) {
        let k = b.w * 0.245;
        self.c
            .gradient(b, k, col.mix(WHITE, 0.18), col.mix(BLACK, 0.055));
        self.c.rim(b.inset(0.4), k, WHITE.a(0.22), 0.8);
        self.c.sym(sym, b, b.w * 0.66, WHITE);
    }
    fn app_icon(&self, icon: Icon, b: Rect) {
        self.draw_icon(icon, b, None);
    }
    fn draw_icon(&self, icon: Icon, b: Rect, gloss: Option<Surface>) {
        let c = self.c;
        let d = b.w;
        let s = self.s;
        let rad = d * 0.24;
        match icon {
            Icon::Local(Finder) if s.windows_folders() => {
                c.shadow(
                    b.pad(d * 0.035, d * 0.12),
                    rad * 0.44,
                    d * 0.055,
                    d * 0.04,
                    0.2,
                );
                c.round(
                    b.sub(d * 0.03, d * 0.1, d * 0.48, d * 0.35),
                    d * 0.085,
                    rgb(0xf5a621),
                );
                c.round(
                    b.sub(d * 0.03, d * 0.19, d * 0.94, d * 0.68),
                    d * 0.07,
                    rgb(0xf8b637),
                );
                c.round(
                    b.sub(d * 0.08, d * 0.26, d * 0.84, d * 0.5),
                    d * 0.04,
                    WHITE,
                );
                c.gradient(
                    b.sub(d * 0.03, d * 0.33, d * 0.94, d * 0.55),
                    d * 0.08,
                    rgb(0xffe681),
                    rgb(0xffc437),
                );
                c.gradient(
                    b.sub(d * 0.27, d * 0.66, d * 0.46, d * 0.24),
                    d * 0.055,
                    rgb(0x359ef8),
                    rgb(0x1062be),
                );
                c.round(
                    b.sub(d * 0.39, d * 0.68, d * 0.22, d * 0.06),
                    d * 0.025,
                    rgb(0x093766),
                );
            }
            Icon::Local(a) if (a as usize) < 23 && a != Calendar => {
                c.shadow(b, rad, d * 0.045, d * 0.025, 0.16);
                if let Some(img) = self.art.icon(c, a as usize) {
                    c.bitmap(img, b, None, 1.);
                }
            }
            Icon::Local(Calendar) => {
                c.shadow(b, rad, 2., 1., 0.15);
                c.gradient(b, rad, WHITE, rgb(0xf8f8fa));
                let t = s.time.day;
                c.ctr(
                    t.wd(s.en()),
                    b.row(0.056 * d, 0.29 * d),
                    (0.208 * d * 8.).round() / 8.,
                    rgb(0xf21d2d),
                );
                c.label(
                    &t.d.to_string(),
                    b.row(0.235 * d, 0.68 * d),
                    (d * 0.61 * 8.).round() / 8.,
                    Light,
                    BLACK,
                    Center,
                );
            }
            Icon::Local(Downloads) => self.folder_icon(b, true),
            Icon::Local(Trash) => {
                let v = b.pad(d * 0.09, d * 0.025);
                c.shadow(v, 0.1 * d, d * 0.05, 1., 0.13);
                for i in 0..20 {
                    let t = i as f32 / 20.;
                    let a = v.pad(t * d * 0.084, 0.);
                    let z = r(a.x, v.y + t * v.h, a.w, v.h * 0.065);
                    c.linear(
                        z,
                        0.,
                        pt(z.x, z.y),
                        pt(z.end(), z.y),
                        rgb(0xc7ccce),
                        rgb(0x78818a),
                    );
                    c.rect(z.pad(1., 0.), WHITE.a(0.45 * t));
                    c.rect(z.pad(2., 0.), BLACK.a(0.19 * (1. - t)));
                }
                c.round(
                    v.row(-0.004 * d, d * 0.17).pad(-1., 0.),
                    0.09 * d,
                    rgb(0xd8d9d9),
                );
                c.round(
                    v.row(0.022 * d, d * 0.105).pad(0.6, 0.),
                    d * 0.055,
                    rgb(0x687076),
                );
                c.round(
                    v.row(v.h - d * 0.09, d * 0.1).pad(0.083 * d, 0.),
                    0.06 * d,
                    WHITE.a(0.42),
                );
            }
            Icon::Local(Calculator) => {
                c.gradient(b, rad, rgb(0x5b5d60), rgb(0x17181a));
                for y in 0..3 {
                    for x in 0..3 {
                        c.dot(
                            b.x + d * (0.255 + x as f32 * 0.245),
                            b.y + d * (0.32 + y as f32 * 0.23),
                            d * 0.088,
                            if x == 2 {
                                rgb(0xff9e13)
                            } else if y == 0 {
                                rgb(0xd4d6d9)
                            } else {
                                rgb(0x7d8087)
                            },
                        )
                    }
                }
            }
            Icon::Local(Clock) => {
                c.round(b, rad, rgb(0x17181a));
                c.dot(b.cx(), b.cy(), d * 0.421, WHITE);
                self.clock_hands(b, BLACK);
            }
            Icon::Local(Monitor) => {
                c.gradient(b, rad, rgb(0x383d48), rgb(0x14161a));
                let mut last = pt(b.x + d * 0.1, b.cy());
                for (x, y) in [
                    (0.3, 0.5),
                    (0.38, 0.33),
                    (0.48, 0.72),
                    (0.6, 0.21),
                    (0.69, 0.5),
                    (0.9, 0.5),
                ] {
                    let p = pt(b.x + x * d, b.y + y * d);
                    c.line(last, p, rgb(0x44ed97), d * 0.04);
                    last = p;
                }
            }
            Icon::Local(About) => self.badge(b, "\u{e7f4}", rgb(0x257ddd)),
            Icon::Local(Help) => self.badge(b, "\u{e897}", rgb(0x198aff)),
            Icon::Local(Preview) => self.badge(b, "\u{eb9f}", rgb(0x2472bc)),
            Icon::Link(_) | Icon::Task(_) => {
                let key = match icon {
                    Icon::Link(i) => s.programs.get(i).map(|l| &l.key),
                    Icon::Task(h) => s.tasks.iter().find(|t| t.hwnd == h).map(|t| &t.file),
                    _ => None,
                };
                let texture = key.and_then(|k| self.art.texture(c, k));
                if let Some(img) = &texture {
                    let size = bitmap_size(&img.bitmap);
                    // Do not paint a rectangular shadow, rim or gloss across
                    // transparent corners or cut-outs in the supplied image.
                    if img.transparent || size.width != size.height {
                        c.fit(&img.bitmap, b);
                        return;
                    }
                }
                c.shadow(b, rad, d * 0.052, d * 0.028, 0.18);
                if let Some(img) = texture {
                    c.mask(b, rad, 1.);
                    c.fit(&img.bitmap, b);
                    c.unmask();
                } else {
                    let title = s.title(icon);
                    let hue = key
                        .map_or(title, |k| k.as_str())
                        .bytes()
                        .fold(13usize, |a, v| a.wrapping_mul(31).wrapping_add(v as usize));
                    let ink =
                        rgb([0x2874ef, 0x6552db, 0x137ab3, 0xbd437a, 0x2a9e88, 0x5855cc][hue % 6]);
                    c.gradient(b, rad, ink.mix(WHITE, 0.25), ink.mix(BLACK, 0.14));
                    let initial = title
                        .chars()
                        .find(|v| v.is_alphanumeric())
                        .unwrap_or('•')
                        .to_uppercase()
                        .to_string();
                    c.label(&initial, b, d * 0.56, Medium, WHITE, Center);
                }
                c.rim(b.inset(0.45), rad, WHITE.a(0.19), 0.8);
            }
            _ => (),
        }
        if let Some(surface) = gloss
            && !matches!(icon, Icon::Local(Downloads | Trash))
        {
            self.icon_gloss(b, surface);
        }
    }
    fn folder_icon(&self, b: Rect, download: bool) {
        let c = self.c;
        let d = b.w;
        let box_ = b.centered(d * 1.07, d * 0.835);
        let rad = d * 0.082;
        c.shadow(box_, rad, d * 0.05, 1., 0.13);
        c.round(
            box_.sub(0., -d * 0.05, d * 0.43, d * 0.32),
            rad,
            rgb(0x65ccfa),
        );
        c.round(box_.row(d * 0.03, box_.h - d * 0.03), rad, rgb(0x2799da));
        c.round(box_.pad(d * 0.035, d * 0.09), rad, WHITE.a(0.95));
        let top = box_.row(d * 0.115, box_.h - d * 0.115);
        c.gradient(top, rad, rgb(0x82d9fe), rgb(0x41b2ed));
        c.rim(top, rad, rgb(0x1a8cc4).a(0.8), 0.7);
        if download {
            let s = top.sq(d * 0.39);
            c.rim(s, d * 0.2, rgb(0x126b9c).a(0.5), 1.3);
            c.sym("\u{e74b}", s, d * 0.25, rgb(0x126b9c).a(0.74));
        }
    }
    fn clock_hands(&self, b: Rect, ink: Color) {
        let time = self.s.time;
        let m = time.m as f32;
        let h = time.h as f32 + m / 60.;
        for (v, len, w, col) in [
            (h / 12., 0.21, 0.048, ink),
            (m / 60., 0.335, 0.035, ink),
            (time.s as f32 / 60., 0.36, 0.016, rgb(0xf9860e)),
        ] {
            let (sin, cos) = (v * std::f32::consts::TAU).sin_cos();
            self.c.line(
                b.mid(),
                pt(b.cx() + b.w * len * sin, b.cy() - b.w * len * cos),
                col,
                b.w * w,
            );
        }
        self.c.dot(b.cx(), b.cy(), b.w * 0.031, rgb(0xfa760e));
    }
    fn field(&self, b: Rect, f: Field, placeholder: &str, search: bool) {
        let c = self.c;
        let p = &self.p;
        let active = self.s.work.editor.focus == Some(f);
        c.round(b, b.h / 2., p.inset);
        self.glass_control(b, b.h / 2.);
        if active {
            c.rim(b, b.h / 2., p.tint.a(0.65), 2.)
        }
        let x = if search {
            c.sym("\u{e721}", b.sub(7., 0., 22., b.h), 13., p.sub);
            32.
        } else {
            12.
        };
        let reset = search && !self.s.text(f).is_empty();
        self.edit_text(
            b.sub(x, 0., b.w - x - if reset { 28. } else { 10. }, b.h),
            f,
            placeholder,
            13.5,
            Normal,
            p.ink,
        );
        self.region(b, Act::Field(f));
        if reset {
            let z = b.sub(b.w - 26., 0., 24., b.h);
            c.sym("\u{e711}", z, 11., p.sub);
            self.region(z, Act::Clear(f));
        }
    }
    fn edit_text(&self, b: Rect, f: Field, placeholder: &str, sz: f32, face: Face, ink: Color) {
        let s = self.s;
        let c = self.c;
        let value = s.text(f);
        let e = &s.work.editor;
        let active = e.focus == Some(f);
        let wrap = f == Field::Note;
        let run = c.run(value, sz, face, if wrap { b.w } else { 100000. }, wrap);
        let mut pos = pt(b.x, if wrap { b.y } else { b.cy() - run.height / 2. });
        let mut caret = pt(0., 0.);
        let mut ht = sz * 1.31;
        if active {
            let info = run.caret(value, e.caret);
            caret = pt(info.x, info.y);
            if info.h > 0. {
                ht = info.h;
            }
            if !wrap {
                pos.x -= (caret.x - b.w + 3.).max(0.);
            }
        }
        if wrap {
            pos.y -= s.offset(Scroll::NoteText);
            self.scrollable(b, Scroll::NoteText, run.height + 32.);
        }
        self.clipped(b, || {
            if value.is_empty() {
                c.txt(
                    placeholder,
                    r(b.x, if wrap { b.y } else { b.cy() - ht / 2. }, b.w, ht),
                    sz,
                    if f == Field::Query && s.panel == Panel::Launchpad {
                        WHITE.a(0.76)
                    } else {
                        self.p.faint
                    },
                );
            }
            if active && e.caret != e.anchor && e.range().end <= value.len() {
                for area in run.selection(value, e.range(), pos) {
                    c.rect(area, self.p.tint.a(0.31));
                }
            }
            if !value.is_empty() {
                c.place(&run, pos, ink)
            }
            if active {
                let on = (s.blink.elapsed().as_millis() / 530).is_multiple_of(2);
                let bar = r(pos.x + caret.x, pos.y + caret.y + 1., 1.65, ht - 2.);
                if cfg!(windows) && s.shell && f == Field::Query && s.panel == Panel::Launchpad {
                    let k = s.scale;
                    let pixels = r(bar.x * k, bar.y * k, bar.w * k, bar.h * k);
                    c.search_caret.set(Some((pixels, self.p.tint, on)));
                } else if on {
                    c.rect(bar, self.p.tint);
                }
            }
        });
    }
}
pub use clients::draw_strokes;
use windows::sidebar;

/// Draw just the interactive strip in a separate per-pixel-alpha window.
#[cfg(windows)]
pub fn edge(s: &State, c: &Canvas, art: &Art, top: bool, origin: Point) -> Vec<Hit> {
    edge_scaled(s, c, art, top, origin, s.scale)
}
pub fn edge_scaled(
    s: &State,
    c: &Canvas,
    art: &Art,
    top: bool,
    origin: Point,
    scale: f32,
) -> Vec<Hit> {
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
    c.begin_frame(scale);
    c.clear_alpha();
    c.transform(1., origin, pt(0., 0.));
    if top {
        // A totally clear pixel on a layered window passes clicks to the
        // underlying desktop. Keep a near-invisible hit surface for menus.
        let tint = (1. - s.pref.glass).powi(3) * 0.48 + 1. / 255.;
        let idle = if s.pref.style.bar == 0 && u.material(Surface::Bar).is_none() {
            tint
        } else {
            1. / 255.
        };
        c.rect(s.screen.row(0., 35.), rgb(0x171724).a(idle));
        u.topbar();
    } else {
        u.dock();
    }
    c.reset();
    u.hits.into_inner()
}
