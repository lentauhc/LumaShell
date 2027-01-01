use super::*;
impl Ui<'_> {
    pub(super) fn settings(&self, b: Rect) {
        let c = self.c;
        let p = &self.p;
        let s = self.s;
        let sw = sidebar(Settings, b);
        let side = b.sub(0., 0., sw, b.h);
        let pg = s.settings.page;
        self.field(
            side.sub(14., 55., sw - 28., 31.),
            Field::Prefs,
            self.t("Поиск", "Search"),
            true,
        );
        let sideview = side.sub(0., 97., sw, b.h - 151.);
        let q = s.settings.filter.trim().to_lowercase();
        let offset = s.offset(Scroll::Side);
        let mut y = sideview.y - offset;
        self.clipped(sideview, || {
            if q.is_empty() {
                let user = r(side.x + 10., y, sw - 20., 60.);
                if self.over(user, Act::App(About)) {
                    c.round(user, 13., p.hover)
                }
                self.region(user, Act::App(About));
                let pic = user.sub(8., 7., 46., 46.);
                c.gradient(pic, 23., rgb(0xafb9cd), rgb(0x778398));
                let name = &s.system.user;
                let initials = name.chars().take(1).collect::<String>().to_uppercase();
                c.ctr(&initials, pic, 22., WHITE);
                c.strong(name, user.sub(65., 7., user.w - 73., 24.), 16., p.ink);
                c.txt(
                    self.t("Локальный профиль", "Local account"),
                    user.sub(65., 29., user.w - 69., 21.),
                    12.5,
                    p.sub,
                );
                y += 74.;
            }
            let mut rows = 0;
            for (i, pg2) in PAGES.into_iter().enumerate() {
                if !s.shell && matches!(pg2, Page::Shell | Page::Input | Page::System) {
                    continue;
                }
                let (title, icon, color) = pg2.info(s.en());
                if !q.is_empty()
                    && !(s.shell && pg2 == Page::System)
                    && !pg2.info(false).0.to_lowercase().contains(&q)
                    && !pg2.info(true).0.to_lowercase().contains(&q)
                {
                    continue;
                }
                if q.is_empty() && matches!(i, 3 | 5 | 14 | 18 | 20 | 23) {
                    y += 14.;
                }
                let row = r(side.x + 10., y, sw - 20., 32.);
                rows += 1;
                let selected = if !q.is_empty() && s.shell {
                    pg2 == Page::System
                } else {
                    pg == pg2
                        || pg2 == Page::Plugins && matches!(pg, Page::PluginLook(_))
                        || pg2 == Page::System && matches!(pg, Page::Section(_) | Page::Detail(_))
                };
                if selected || self.over(row, Act::Page(pg2)) {
                    c.round(row, 10., if selected { p.tint } else { p.hover });
                }
                let badge = row.sub(8., 4.5, 23., 23.);
                if pg2 == Page::Wallpaper {
                    c.cover(&self.art.samples[1], badge, 6., 1.);
                    c.rim(badge, 6., WHITE.a(0.22), 0.85);
                } else if pg2 == Page::Appearance {
                    c.gradient(badge, 6., rgb(0x262b3b), rgb(0x090e20));
                    c.dot(badge.cx(), badge.cy(), 8., WHITE);
                    self.clipped(badge.sub(11.5, 0., 11.5, 23.), || {
                        c.dot(badge.cx(), badge.cy(), 6.6, rgb(0x29344c));
                    });
                } else if pg2 == Page::General {
                    self.app_icon(Icon::Local(Settings), badge);
                } else {
                    self.badge(badge, icon, rgb(color));
                }
                c.label(
                    title,
                    row.sub(40., 0., row.w - 45., 32.),
                    14.,
                    if selected { Medium } else { Normal },
                    if selected { WHITE } else { p.ink },
                    Start,
                );
                self.region(row, Act::Page(pg2));
                y += 33.;
            }
            if rows == 0 {
                c.ctr(
                    self.t("Ничего не найдено", "No results"),
                    sideview.row(16., 32.),
                    14.,
                    p.sub,
                );
            }
        });
        self.scrollable(sideview, Scroll::Side, y - sideview.y + offset + 16.);
        // Keep the exit action reachable even while scrolling or filtering the list.
        let exit = side.sub(10., b.h - 44., sw - 20., 34.);
        let hot = self.over(exit, Act::Quit);
        c.rect(exit.row(-6., 1.).pad(4., 0.), p.sub.a(0.21));
        c.round(exit, 10., if hot { rgb(0xff544b).a(0.16) } else { p.hover });
        let ink = if hot {
            if p.dark { rgb(0xff8981) } else { rgb(0xb22119) }
        } else {
            p.ink
        };
        let x = exit.x + 18.;
        let cy = exit.cy();
        let line = |a, b, d, e| c.line(pt(x + a, cy + b), pt(x + d, cy + e), ink, 1.6);
        line(0., -7., -6., -7.);
        line(-6., -7., -6., 7.);
        line(-6., 7., 0., 7.);
        line(-2., 0., 8., 0.);
        line(4., -4., 8., 0.);
        line(4., 4., 8., 0.);
        c.strong(
            self.t("Выйти из Luma", "Quit Luma"),
            exit.sub(36., 0., exit.w - 39., exit.h),
            14.,
            ink,
        );
        self.region(exit, Act::Quit);
        let main = b.sub(sw, 0., b.w - sw, b.h);
        let nav = main.sub(18., 14., 70., 33.);
        self.pill(nav);
        for (i, ico) in ["\u{e76b}", "\u{e76c}"].into_iter().enumerate() {
            let z = nav.sub(35. * i as f32, 0., 35., 33.);
            let target = if i == 0 {
                s.settings.back.last()
            } else {
                s.settings.forward.last()
            };
            if let Some(&pg) = target {
                self.tool(
                    z,
                    ico,
                    if i == 0 { Act::GoBack } else { Act::Page(pg) },
                    false,
                );
            } else {
                c.sym(ico, z, 14., p.faint);
            }
        }
        c.rect(nav.sub(34.5, 8., 1., 17.), p.line);
        let title = if !q.is_empty() && s.shell {
            self.t("Результаты поиска", "Search results")
        } else if let Page::Detail(id) = pg
            && let Some(route) = s.catalog.pages.get(id)
        {
            route.name(s.en())
        } else {
            pg.info(s.en()).0
        };
        self.heading(main.sub(104., 0., main.w - 164., 60.), title);
        self.tool(
            main.sub(main.w - 49., 14., 33., 33.),
            "\u{e897}",
            Act::App(Help),
            false,
        );
        let view = main.sub(0., 59., main.w, main.h - 64.);
        let content = view.centered((main.w - 46.).min(760.), view.h);
        let top = content.y - s.offset(Scroll::Prefs);
        let mut rows = Rows {
            u: self,
            x: content.x,
            y: top + 8.,
            w: content.w,
        };
        self.clipped(view, || {
            if !q.is_empty() && s.shell {
                rows.system_search(&q);
            } else {
                rows.page(pg);
            }
        });
        self.scrollable(view, Scroll::Prefs, rows.y - top + 18.);
    }
    pub(super) fn switch(&self, b: Rect, act: Act, on: bool) {
        let c = self.c;
        let p = &self.p;
        let v = b.centered(37., 22.);
        c.round(v, 12., if on { p.tint } else { p.ink.a(0.21) });
        self.glass_control(v, 11.);
        c.rim(v, 12., BLACK.a(0.045), 0.85);
        let knob = v.sub(if on { 16.5 } else { 1.5 }, 1.5, 19., 19.);
        c.shadow(knob, 10., 2.7, 1., 0.19);
        c.round(knob, 10., WHITE);
        self.region(b, act);
    }
    pub(super) fn slider(&self, b: Rect, slide: Slide, value: f32) {
        let c = self.c;
        let p = &self.p;
        let v = value.clamp(0., 1.);
        let x = b.x + v * b.w;
        c.round(b.centered(b.w, 5.), 3., p.ink.a(0.16));
        c.round(r(b.x, b.cy() - 2.5, v * b.w, 5.), 3., p.tint);
        let knob = r(x - 9.5, b.cy() - 9.5, 19., 19.);
        c.shadow(knob, 10., 4.5, 1.4, 0.18);
        c.round(knob, 10., WHITE);
        c.rim(knob, 10., BLACK.a(0.095), 0.8);
        self.region(b, Act::Slide(slide))
    }
    pub(super) fn segment(&self, b: Rect, opts: &[(&str, Act)], selected: usize) {
        let c = self.c;
        let p = &self.p;
        c.round(b, b.h / 2., p.inset);
        let step = (b.w - 4.) / opts.len() as f32;
        for (i, &(title, act)) in opts.iter().enumerate() {
            let part = b.sub(2. + i as f32 * step, 2., step, b.h - 4.);
            if i == selected {
                c.shadow(part, part.h / 2., 2.2, 1., 0.105);
                c.round(part, part.h / 2., p.raised);
                c.rim(part, part.h / 2., p.line, 0.7);
            } else if self.over(part, act) {
                c.round(part, part.h / 2., p.hover);
            }
            c.ctr(title, part.pad(4., 0.), 13., p.ink);
            self.region(part, act);
        }
    }
}

// A simple vertical layout shared by all settings sections.
struct Rows<'b, 'a> {
    u: &'b Ui<'a>,
    x: f32,
    y: f32,
    w: f32,
}
impl Rows<'_, '_> {
    fn take(&mut self, h: f32, gap: f32) -> Rect {
        let b = r(self.x, self.y, self.w, h);
        self.y += h + gap;
        b
    }
    fn group(&mut self, n: usize) -> Rect {
        let b = self.take(46. * n as f32 + 4., 13.);
        self.u.card(b);
        for i in 1..n {
            self.u.c.rect(
                b.sub(15., 2. + 46. * i as f32, b.w - 30., 0.8),
                self.u.p.line,
            );
        }
        b
    }
    fn desktop_plugins(&mut self, items: [(&str, &str, u32, &str); crate::addons::FILES.len()]) {
        use crate::addons::*;
        let u = self.u;
        let c = u.c;
        let p = &u.p;
        let s = u.s;
        let t = |ru, en| tr(s.en(), ru, en);
        let only = match s.settings.page {
            Page::PluginLook(Accessory::Island) => Some(DYNAMIC),
            Page::PluginLook(Accessory::Weather) => Some(WEATHER),
            _ => None,
        };
        for (i, (name, glyph, tint, desc)) in items.into_iter().enumerate() {
            if only.is_some_and(|id| i != id) {
                continue;
            }
            let on = s.addons.on(i);
            let action = Act::Addon(i);
            let label = if on {
                t("Отключить", "Disable")
            } else {
                t("Включить", "Enable")
            };
            let bw = (c.width(label, 13., Normal) + 28.).max(88.);
            let width = (self.w - bw - 90.).max(90.);
            let body = c.run(desc, 12.5, Normal, width, true);
            let b = self.take((body.height + 44.).max(68.), 9.);
            u.card(b);
            let ic = b.sub(13., (b.h - 36.) / 2., 36., 36.);
            let col = rgb(tint);
            c.gradient(ic, 10., col.mix(WHITE, 0.25), col);
            u.addon_icon(ic, i, glyph);
            c.strong(name, b.sub(60., 10., width, 20.), 14.5, p.ink);
            c.place(&body, pt(b.x + 60., b.y + 33.), p.sub);
            let btn = b.sub(b.w - bw - 13., (b.h - 28.) / 2., bw, 28.);
            let color = if on { p.sub } else { p.tint };
            c.round(
                btn,
                14.,
                color.a(if u.over(btn, action) { 0.26 } else { 0.135 }),
            );
            c.ctr(label, btn, 13., if on { p.ink } else { p.tint });
            u.region(btn, action);
            if !on {
                continue;
            }
            if i == DYNAMIC {
                self.accessory_settings(Accessory::Island);
            } else if i == CLIP {
                let b = self.group(1);
                self.action(
                    b,
                    0,
                    t("Очистить историю", "Clear history"),
                    &s.addons.island.entries.len().to_string(),
                    Act::Island(Command::Clear),
                );
            } else if i == WEATHER {
                let b = self.take(34., 7.);
                u.field(
                    b.sub(0., 0., b.w - 108., 33.),
                    Field::City,
                    t("Название города", "City name"),
                    false,
                );
                u.button(
                    b.sub(b.w - 100., 2., 100., 29.),
                    t("Обновить", "Refresh"),
                    Act::SetCity,
                    true,
                );
                let msg = s.weather_label();
                self.note(&msg);
                self.accessory_settings(Accessory::Weather);
            } else if i == GRAVITY {
                let b = self.group(1);
                self.action(
                    b,
                    0,
                    t("Уронить окна Luma", "Drop Luma windows"),
                    "",
                    Act::DropWindows,
                );
            }
        }
    }
    fn accessory_settings(&mut self, which: Accessory) {
        let u = self.u;
        let p = &u.p;
        let c = u.c;
        let t = |ru, en| tr(u.s.en(), ru, en);
        let (mut look, first) = match which {
            Accessory::Weather => (u.s.pref.weather_look, t("Небо", "Sky")),
            Accessory::Island => (u.s.pref.island_look, t("Графит", "Graphite")),
        };
        let rows = [
            (
                t("Прозрачность", "Transparency"),
                LookSlider::Transparency,
                look.transparency,
            ),
            (
                t("Обводка", "Outline opacity"),
                LookSlider::Outline,
                look.outline,
            ),
            (
                t("Скругление", "Corners"),
                LookSlider::Rounding,
                look.rounding,
            ),
        ];
        // Only the previews follow the thumb. The real surface is updated on release.
        for &(_, slot, _) in &rows {
            let slide = Slide::Look(which, slot);
            if let Some(x) = u.s.slider_preview(slide, Some(Settings)) {
                let v = slide.value(x);
                match slot {
                    LookSlider::Transparency => look.transparency = v,
                    LookSlider::Outline => look.outline = v,
                    LookSlider::Rounding => look.rounding = v,
                }
            }
        }
        let title = self.take(30., 5.);
        let heading = match which {
            Accessory::Island => t("Стиль островка", "Island style"),
            Accessory::Weather => t("Стиль погоды", "Weather style"),
        };
        c.strong(heading, title.pad(3., 0.), 14., p.ink);
        let reset = title.sub(title.w - 94., 1., 94., 28.);
        let a = Act::Look(which, LookChoice::Reset);
        if u.over(reset, a) {
            c.round(reset, 12., p.tint.a(0.1))
        }
        c.ctr(t("Сбросить", "Reset"), reset, 13., p.tint);
        u.region(reset, a);
        let swatches = self.take(87., 9.);
        let width = (swatches.w - 24.) / 4.;
        if swatches.intersect(u.clip.get()).h > 0. {
            for (j, title) in [
                first,
                t("Ирис", "Iris"),
                t("Мята", "Mint"),
                t("Закат", "Sunset"),
            ]
            .into_iter()
            .enumerate()
            {
                let b = swatches.sub((width + 8.) * j as f32, 0., width, swatches.h);
                let action = Act::Look(which, LookChoice::Palette(j as u8));
                let active = j == look.palette as usize;
                let preview = b.row(0., 62.);
                let color = if active { p.tint } else { p.ink };
                if active || u.over(b, action) {
                    c.rim(
                        preview.inset(1.),
                        14.,
                        color.a(if active { 1. } else { 0.3 }),
                        2.,
                    );
                }
                u.accessory_sample(
                    preview.inset(4.),
                    which,
                    AccessoryLook {
                        palette: j as u8,
                        ..look
                    },
                );
                c.ctr(title, b.row(62., 23.), 12.5, color);
                u.region(b, action);
            }
        }
        let layout = |n| Act::Look(which, LookChoice::Layout(n));
        self.options(
            t("Формат", "Layout"),
            &[
                (t("Мини", "Mini"), layout(0)),
                (t("Обычный", "Standard"), layout(1)),
                (t("Подробный", "Detailed"), layout(2)),
            ],
            look.layout as usize,
        );
        let mat = |n| Act::Look(which, LookChoice::Material(n));
        self.options(
            t("Материал", "Material"),
            &[
                (t("Стекло", "Clear"), mat(0)),
                (t("Дымка", "Mist"), mat(1)),
                (t("Призма", "Prism"), mat(2)),
            ],
            look.material as usize,
        );
        let b = self.group(rows.len());
        for (j, (label, slot, v)) in rows.into_iter().enumerate() {
            self.range(
                b,
                j,
                label,
                Slide::Look(which, slot),
                v,
                &format!("{:.0}%", v * 100.),
            );
        }
    }
    fn section(&mut self, msg: &str) {
        let b = self.take(29., 4.);
        self.u.c.strong(msg, b.pad(3., 0.), 14., self.u.p.ink)
    }
    fn note(&mut self, msg: &str) {
        let c = self.u.c;
        let run = c.run(msg, 13., Normal, self.w - 10., true);
        let b = self.take(run.height + 2., 14.);
        c.place(&run, pt(b.x + 5., b.y), self.u.p.sub);
    }
    fn action(&self, b: Rect, i: usize, name: &str, value: &str, act: Act) {
        let u = self.u;
        let c = u.c;
        let p = &u.p;
        let z = b.row(2. + i as f32 * 46., 46.);
        let arrow = act != Act::None;
        if arrow && u.over(z, act) {
            c.round(z.inset(3.), 9., p.hover);
        }
        let right = if arrow { 35. } else { 16. };
        let value_w = (c.width(value, 13.5, Normal) + 9.).min(z.w * 0.55);
        c.txt(
            name,
            z.sub(16., 0., z.w - 25. - value_w - right, z.h),
            14.,
            p.ink,
        );
        c.right(
            value,
            z.sub(z.w - right - value_w, 0., value_w, z.h),
            13.5,
            p.sub,
        );
        if arrow {
            c.sym("\u{e76c}", z.sub(z.w - 32., 0., 22., z.h), 12., p.faint);
            u.region(z, act);
        }
    }
    fn toggles(&mut self, rows: &[(&str, Toggle, bool)]) {
        let u = self.u;
        let b = self.group(rows.len());
        for (i, &(label, t, on)) in rows.iter().enumerate() {
            let z = b.row(2. + 46. * i as f32, 46.);
            u.c.txt(label, z.sub(16., 0., z.w - 91., z.h), 14., u.p.ink);
            u.region(z, Act::Toggle(t));
            u.switch(z.sub(z.w - 63., 0., 57., z.h), Act::Toggle(t), on);
        }
    }
    fn range(&self, b: Rect, i: usize, name: &str, sl: Slide, value: f32, desc: &str) {
        let u = self.u;
        let z = b.row(2. + 46. * i as f32, 46.);
        u.c.txt(name, z.sub(16., 0., z.w * 0.40 - 20., z.h), 14., u.p.ink);
        let preview = u.s.slider_preview(sl, Some(Settings));
        let caption = preview.map(|x| {
            let v = sl.value(x);
            match sl {
                Slide::Input(crate::settings_db::InputSetting::Delay) => {
                    format!("{:.0}", (v + 1.) * 250.)
                }
                Slide::Input(_) => format!("{v:.0}"),
                Slide::Size | Slide::DockMargin => format!("{v:.0} px"),
                _ => format!("{:.0}%", v * 100.),
            }
        });
        u.slider(
            z.sub(z.w * 0.42, 4., z.w * 0.57 - 82., 38.),
            sl,
            preview.unwrap_or(value),
        );
        let b = z.sub(z.w - 75., 0., 59., z.h);
        if let Some(text) = caption {
            u.c.round(b.centered(b.w, 24.), 8., u.p.tint.a(0.12));
            u.c.ctr(&text, b, 13.5, u.p.tint);
        } else {
            u.c.right(desc, b, 13.5, u.p.sub);
        }
    }
    fn language(&mut self) {
        let u = self.u;
        let b = self.group(1);
        u.c.txt(
            u.t("Язык интерфейса", "Language"),
            b.pad(16., 0.),
            14.,
            u.p.ink,
        );
        let en = u.s.en();
        u.segment(
            b.sub(b.w - 220., 10., 206., 30.),
            &[
                (
                    "Русский",
                    if en {
                        Act::Toggle(Toggle::Language)
                    } else {
                        Act::Block
                    },
                ),
                (
                    "English",
                    if !en {
                        Act::Toggle(Toggle::Language)
                    } else {
                        Act::Block
                    },
                ),
            ],
            en as usize,
        );
    }
    fn themes(&mut self) {
        let u = self.u;
        let s = u.s;
        let c = u.c;
        let p = &u.p;
        let b = self.take(142., 13.);
        u.card(b);
        let step = (b.w - 30.) / 3.;
        for (i, title) in [
            u.t("Светлое", "Light"),
            u.t("Тёмное", "Dark"),
            u.t("Авто", "Auto"),
        ]
        .into_iter()
        .enumerate()
        {
            let part = b.sub(15. + step * i as f32, 0., step, b.h);
            let tile = part.row(16., 85.).centered((step - 20.).min(142.), 85.);
            let selected = s.pref.theme == i as u8;
            c.shadow(tile, 10., 5., 2., 0.11);
            c.cover(&u.art.wall, tile, 10., 1.);
            c.mask(tile, 10., 1.);
            let half = |dark: bool| {
                let side = if dark { rgb(0x232327) } else { WHITE };
                let ink = if dark { WHITE } else { BLACK };
                let win = tile.sub(tile.w * 0.28, 14., tile.w * 0.77, 79.);
                c.shadow(win, 6., 6., 0., 0.19);
                c.round(win, 6., side);
                c.round(win.sub(8., 7., 38., 4.), 2., ink.a(0.20));
                c.round(win.sub(8., 17., win.w * 0.7, 4.), 2., ink.a(0.14));
                let front = tile.sub(-8., 30., tile.w * 0.72, 60.);
                c.shadow(front, 7., 8., 3., 0.27);
                c.round(front, 7., side.a(0.91));
                for n in 0..3 {
                    c.dot(
                        front.x + 15. + 6. * n as f32,
                        front.y + 7.,
                        1.9,
                        [rgb(0xff5f57), rgb(0xfebc2e), rgb(0x28c840)][n],
                    );
                }
                c.round(front.sub(12., 15., front.w - 18., 8.), 3., p.tint);
                for j in 0..3 {
                    c.round(
                        front.sub(14., 29. + j as f32 * 8., front.w - 31., 3.8),
                        2.,
                        ink.a(0.16),
                    );
                }
            };
            if i == 2 {
                for j in 0..2 {
                    u.clipped(
                        tile.sub(tile.w / 2. * j as f32, 0., tile.w / 2., tile.h),
                        || half(j == 1),
                    );
                }
            } else {
                half(i == 1)
            }
            c.unmask();
            c.rim(
                tile.inset(-3.),
                13.,
                if selected { p.tint } else { p.line },
                if selected { 3. } else { 0.7 },
            );
            c.label(
                title,
                part.row(106., 31.),
                13.5,
                if selected { Medium } else { Normal },
                p.ink,
                Center,
            );
            u.region(part, Act::Theme(i as u8));
        }
    }
    fn accent(&mut self) {
        let b = self.group(1);
        let u = self.u;
        let c = u.c;
        let p = &u.p;
        let step = (b.w * 0.57 / 8.).min(32.);
        c.txt(
            u.t("Цвет акцента", "Accent color"),
            b.sub(16., 0., b.w - step * 8. - 38., b.h),
            14.,
            p.ink,
        );
        for (i, &col) in ACCENTS.iter().enumerate() {
            let x = b.end() - 15. - step * (7.5 - i as f32);
            let r = r(x - step / 2., b.y, step, b.h);
            let dot = r.sq(21.);
            c.gradient(dot, 12., rgb(col).mix(WHITE, 0.16), rgb(col));
            if u.s.pref.accent == i {
                c.sym("\u{e73e}", dot, 12., WHITE);
                c.rim(dot.inset(-2.), 13., rgb(col), 1.5);
            }
            u.region(r, Act::Accent(i));
        }
    }
    fn wallpaper(&mut self) {
        let u = self.u;
        if u.s.shell {
            self.live_wallpaper();
            return;
        }
        let s = u.s;
        let c = u.c;
        let p = &u.p;
        let names = [
            u.t("Шёлк", "Silk"),
            u.t("Сумерки", "Dusk"),
            u.t("Залив", "Cove"),
            u.t("Закат", "Sunset"),
            u.t("Графит", "Graphite"),
            u.t("Своя фотография", "Custom photo"),
        ];
        let b = self.take(148., 16.);
        u.card(b);
        let thumb = b.sub(16., 16., 188., 116.);
        c.cover(&u.art.wall, thumb, 11., 1.);
        c.rim(thumb, 11., p.line, 1.);
        c.strong(
            names[s.pref.wall],
            b.sub(228., 23., b.w - 239., 28.),
            18.,
            p.ink,
        );
        c.txt(
            u.t("Заполнение экрана", "Fill screen"),
            b.sub(228., 50., b.w - 236., 21.),
            13.,
            p.sub,
        );
        u.button(
            b.sub(228., 84., 177., 32.),
            u.t("Выбрать фото…", "Choose photo…"),
            Act::Picture,
            false,
        );
        self.section(u.t("Коллекция", "Collection"));
        let step = (self.w - 25.) / 3.;
        for i in 0..5 {
            let b = r(
                self.x + i as f32 % 3. * (step + 12.),
                self.y + (i / 3) as f32 * (step * 0.58 + 43.),
                step,
                step * 0.58,
            );
            c.cover(&u.art.samples[i], b, 12., 1.);
            c.rim(
                b.inset(-2.4),
                14.,
                if i == s.pref.wall { p.tint } else { p.line },
                if i == s.pref.wall { 3. } else { 0.6 },
            );
            c.ctr(names[i], b.row(b.h + 2., 32.), 13., p.sub);
            u.region(b, Act::Wall(i));
        }
        self.y += 2. * (step * 0.58 + 43.);
        self.note(u.t(
            "Обои применяются только в Luma. Для своего фона выберите изображение на компьютере.",
            "Wallpapers apply to Luma only. Choose any supported image on your PC.",
        ));
    }
    fn options(&mut self, label: &str, opts: &[(&str, Act)], selected: usize) {
        let u = self.u;
        let narrow = self.w < 466.;
        let h = if narrow { 79. } else { 51. };
        let b = self.take(h, 11.);
        u.card(b);
        let width = if narrow {
            self.w - 24.
        } else {
            (self.w * 0.62).clamp(290., 410.)
        };
        let area = if narrow {
            b.sub(12., 36., width, 32.)
        } else {
            b.sub(b.w - width - 12., 9., width, 32.)
        };
        u.c.txt(
            label,
            if narrow {
                b.sub(15., 1., b.w - 30., 34.)
            } else {
                b.sub(15., 0., b.w - width - 32., b.h)
            },
            14.,
            u.p.ink,
        );
        u.segment(area, opts, selected)
    }
    fn glass_options(&mut self) {
        let u = self.u;
        let c = u.c;
        let s = u.s;
        let st = &s.pref.style;
        let t = |ru, en| u.t(ru, en);
        let active = s.glass().is_some();
        let b = self.take(116., 14.);
        c.cover(&u.art.wall, b, 18., 1.);
        c.linear(
            b,
            18.,
            pt(b.x, b.cy()),
            pt(b.end(), b.cy()),
            rgb(0x101a35).a(0.80),
            rgb(0x141733).a(0.24),
        );
        let logo = b.sub(17., 29., 58., 58.);
        c.gradient(logo, 17., rgb(0x91eaff), rgb(0x5065e3));
        c.mask(logo, 17., 1.);
        for (dx, dy, radius) in [(13., 23., 17.), (36., 40., 22.)] {
            let v = logo
                .sub(dx, dy, radius, radius)
                .centered(2. * radius, 2. * radius);
            c.gradient(v, radius, WHITE.a(0.78), rgb(0x9c5be7).a(0.42));
            c.rim(v, radius, WHITE.a(0.86), 1.);
        }
        c.unmask();
        c.rim(logo.inset(0.55), 16.5, WHITE.a(0.75), 1.);
        let button = b.sub(b.w - 130., 41., 114., 34.);
        let title = b.sub(89., 21., b.w - 225., 30.);
        c.strong("Liquid Glass", title, 19., WHITE);
        let label = if active {
            t("Отключить", "Disable")
        } else if s.material.is_some() {
            t("Применить", "Apply")
        } else {
            t("Из файла…", "From file…")
        };
        let desc = if s.material.is_none() {
            t("Выберите файл LumaGlass.luma", "Choose LumaGlass.luma")
        } else {
            t(
                "Стекло, блики и преломление света",
                "Glass, highlights and refraction",
            )
        };
        let text = c.run(desc, 13., Normal, title.w.max(60.), true);
        c.place(&text, pt(title.x, b.y + 55.), WHITE.a(0.91));
        c.round(
            button,
            17.,
            WHITE.a(if u.hot(Act::GlassPlugin) { 0.82 } else { 0.97 }),
        );
        c.ctr(label, button, 13.5, rgb(0x1f3153));
        u.region(button, Act::GlassPlugin);
        c.rim(b.inset(0.5), 17.5, WHITE.a(0.32), 1.);
        if !active {
            return;
        }
        self.options(
            t("Материал", "Material"),
            &[
                (t("Чистое", "Clear"), Act::Finish(0)),
                (t("Матовое", "Frosted"), Act::Finish(1)),
                (t("Призма", "Prism"), Act::Finish(2)),
            ],
            st.finish as usize,
        );
        let b = self.group(3);
        for (i, (label, sl, x)) in [
            (
                t("Прозрачность", "Transparency"),
                Slide::Glass,
                s.pref.glass,
            ),
            (t("Блики", "Highlights"), Slide::Shine, st.shine),
            (
                t("Преломление", "Refraction"),
                Slide::Refraction,
                st.refraction,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.range(b, i, label, sl, x, &format!("{:.0}%", x * 100.));
        }
        self.toggles(&[(
            t("Усилить контраст текста", "Increase text contrast"),
            Toggle::Contrast,
            st.contrast,
        )]);
        self.section(t("Где использовать стекло", "Apply glass to"));
        self.toggles(&[
            ("Dock", Toggle::GlassDock, st.glass_dock),
            (t("Строка меню", "Menu bar"), Toggle::GlassBar, st.glass_bar),
            (
                t("Окна Luma", "Luma windows"),
                Toggle::GlassWindows,
                st.glass_windows,
            ),
            (
                t("Меню, поиск и Launchpad", "Menus, search and Launchpad"),
                Toggle::GlassMenus,
                st.glass_menus,
            ),
            (
                t("Виджеты", "Widgets"),
                Toggle::GlassWidgets,
                st.glass_widgets,
            ),
            (
                t("Блики на значках", "Icon highlights"),
                Toggle::GlassIcons,
                st.glass_icons,
            ),
        ]);
    }
    fn dock_design(&mut self) {
        let u = self.u;
        let st = &u.s.pref.style;
        let t = |ru, en| u.t(ru, en);
        let b = self.group(4);
        self.range(
            b,
            0,
            t("Интервал", "Spacing"),
            Slide::DockGap,
            (st.gap - 0.06) / 0.64,
            &format!("{:.0}%", st.gap * 100.),
        );
        self.range(
            b,
            1,
            t("От края", "Edge inset"),
            Slide::DockMargin,
            st.margin / 28.,
            &format!("{:.0} px", st.margin),
        );
        self.range(
            b,
            2,
            t("Скругление", "Roundness"),
            Slide::Rounding,
            st.rounding,
            &format!("{:.0}%", st.rounding * 100.),
        );
        self.range(
            b,
            3,
            t("Цвет акцента", "Accent tint"),
            Slide::DockTint,
            st.dock_tint,
            &format!("{:.0}%", st.dock_tint * 100.),
        );
        let vertical = u.s.pref.side != 0;
        self.options(
            t("Выравнивание", "Alignment"),
            &[
                (
                    if vertical {
                        t("Сверху", "Top")
                    } else {
                        t("Слева", "Left")
                    },
                    Act::DockAlign(0),
                ),
                (t("По центру", "Center"), Act::DockAlign(1)),
                (
                    if vertical {
                        t("Снизу", "Bottom")
                    } else {
                        t("Справа", "Right")
                    },
                    Act::DockAlign(2),
                ),
            ],
            st.align as usize,
        );
        self.options(
            t("Индикаторы", "Indicators"),
            &[
                (t("Точка", "Dot"), Act::Indicator(0)),
                (t("Полоска", "Line"), Act::Indicator(1)),
                (t("Свечение", "Glow"), Act::Indicator(2)),
            ],
            st.indicator as usize,
        );
        self.toggles(&[
            (
                t("Отскок значка при запуске", "Bounce on launch"),
                Toggle::Bounce,
                st.bounce,
            ),
            (
                t("Разделитель", "Show separator"),
                Toggle::Separator,
                st.separator,
            ),
            (
                t("Папка загрузок", "Downloads folder"),
                Toggle::Downloads,
                st.downloads,
            ),
            (t("Корзина", "Trash"), Toggle::Trash, st.trash),
        ]);
    }
    fn desktop_design(&mut self) {
        let u = self.u;
        let st = &u.s.pref.style;
        let t = |ru, en| u.t(ru, en);
        self.section(t("Значки на рабочем столе", "Desktop icons"));
        let b = self.group(1);
        self.range(
            b,
            0,
            t("Размер значков", "Icon size"),
            Slide::IconScale,
            (st.icon_scale - 0.65) / 0.50,
            &format!("{:.0}%", st.icon_scale * 100.),
        );
        self.toggles(&[
            (
                t("Названия под значками", "Show icon labels"),
                Toggle::Labels,
                st.labels,
            ),
            (
                t("Тёмный фон под названиями", "Dark background behind labels"),
                Toggle::LabelPlate,
                st.label_plate,
            ),
        ]);
    }
    fn menu_design(&mut self) {
        let u = self.u;
        let t = |ru, en| u.t(ru, en);
        let st = &u.s.pref.style;
        self.options(
            t("Форма", "Style"),
            &[
                (t("Обычная", "Default"), Act::BarLook(0)),
                (t("Капсула", "Capsule"), Act::BarLook(1)),
                (t("Плотная", "Solid"), Act::BarLook(2)),
            ],
            st.bar as usize,
        );
        let b = self.group(1);
        self.range(
            b,
            0,
            t("Затемнение", "Dimming"),
            Slide::BarShade,
            st.bar_shade,
            &format!("{:.0}%", st.bar_shade * 100.),
        );
        self.toggles(&[
            (
                t("Показывать имя приложения", "Show app name"),
                Toggle::AppName,
                st.app_name,
            ),
            (
                t("Показывать пункты меню", "Show menu titles"),
                Toggle::MenuLabels,
                st.menus,
            ),
        ]);
    }
    fn dock(&mut self) {
        let u = self.u;
        let c = u.c;
        let s = u.s;
        let p = &u.p;
        let f = &s.pref;
        let b = self.take(113., 14.);
        c.cover(&u.art.wall, b, 15., 1.);
        let icons = s.dock();
        let count = icons.len().min(8);
        let width = (count as f32 - 1.) * f.style.pitch() + 1.72;
        let size = (f.dock_size * 0.82).min((b.w - 40.) / width).min(51.);
        let shelf = b.sub(
            f.style.dock_start(b.w, size * width),
            (b.h - size * 1.74) * 0.5,
            size * width,
            size * 1.74,
        );
        u.dock_glass(b, shelf, shelf.h * 0.5 * f.style.rounding);
        for (i, icon) in icons.into_iter().take(count).enumerate() {
            let icon_box = shelf.sub(
                size * (0.36 + i as f32 * f.style.pitch()),
                size * 0.36,
                size,
                size,
            );
            u.draw_icon(icon, icon_box, Some(Surface::Dock));
            if f.indicators && (i == 0 || i == 3) {
                u.dock_indicator(pt(icon_box.cx(), shelf.bot() - size * 0.145), size, false);
            }
        }
        let header = self.take(29., 4.);
        c.strong(
            u.t("Прозрачность", "Transparency"),
            header.pad(3., 0.),
            14.,
            p.ink,
        );
        let bg = f.style.dock_transparency;
        let border = f.style.dock_border_transparency;
        if bg.is_some() || border > 0. {
            let reset = header.sub(header.w - 111., 0., 108., header.h);
            if u.over(reset, Act::ResetDockTransparency) {
                c.round(reset, 8., p.hover);
            }
            c.right(u.t("Сбросить", "Reset"), reset.pad(6., 0.), 13.5, p.tint);
            u.region(reset, Act::ResetDockTransparency);
        }
        let b = self.group(2);
        self.range(
            b,
            0,
            u.t("Фон Dock", "Dock background"),
            Slide::DockTransparency,
            bg.unwrap_or(f.glass),
            &bg.map_or_else(
                || u.t("Авто", "Auto").to_owned(),
                |v| format!("{:.0}%", v * 100.),
            ),
        );
        self.range(
            b,
            1,
            u.t("Обводка Dock", "Dock outline"),
            Slide::DockBorderTransparency,
            border,
            &format!("{:.0}%", border * 100.),
        );
        let b = self.group(3);
        self.range(
            b,
            0,
            u.t("Размер", "Size"),
            Slide::Size,
            (f.dock_size - 28.) / 50.,
            &format!("{:.0} px", f.dock_size),
        );
        self.range(
            b,
            1,
            u.t("Увеличение", "Magnification"),
            Slide::Zoom,
            f.zoom - 1.1,
            &format!("{:.0}%", f.zoom * 100.),
        );
        c.txt(
            u.t("Положение", "Position"),
            b.sub(16., 94., 160., 46.),
            14.,
            p.ink,
        );
        u.segment(
            b.sub(b.w - 285., 102., 270., 30.),
            &[
                (u.t("Слева", "Left"), Act::Side(1)),
                (u.t("Снизу", "Bottom"), Act::Side(0)),
                (u.t("Справа", "Right"), Act::Side(2)),
            ],
            [1, 0, 2][f.side as usize],
        );
        self.toggles(&[
            (
                u.t("Увеличивать значки при наведении", "Magnify icons on hover"),
                Toggle::Enlarge,
                f.enlarge,
            ),
            (
                u.t(
                    "Автоматически скрывать Dock",
                    "Automatically hide and show the Dock",
                ),
                Toggle::Hide,
                f.hide,
            ),
            (
                u.t(
                    "Индикаторы открытых приложений",
                    "Show indicators for open applications",
                ),
                Toggle::Indicators,
                f.indicators,
            ),
            (
                u.t(
                    system_text(
                        "Показывать открытые окна Windows",
                        "Показывать открытые окна Linux",
                    ),
                    system_text("Show running Windows tasks", "Show running Linux tasks"),
                ),
                Toggle::Recent,
                f.recent,
            ),
            (
                u.t("Показывать названия при наведении", "Show names on hover"),
                Toggle::Names,
                f.show_names,
            ),
        ]);
        self.section(u.t("Внешний вид Dock", "Dock appearance"));
        self.dock_design();
        self.desktop_design();
        if !u.s.shell {
            self.section(u.t(
                system_text("Поверх программ Windows", "Поверх программ Linux"),
                system_text("Over Windows apps", "Over Linux apps"),
            ));
            self.toggles(&[
                (
                    u.t("Панели у края экрана", "Reveal bars at screen edges"),
                    Toggle::Edge,
                    f.edge_bars,
                ),
                (
                    u.t(
                        "Вызывать Luma из других приложений",
                        system_text(
                            "Use Luma shortcuts in Windows",
                            "Use Luma shortcuts in Linux",
                        ),
                    ),
                    Toggle::Global,
                    f.hotkeys,
                ),
            ]);
            self.note(u.t("Когда Luma открыта на весь экран, задержите указатель у верхнего края или со стороны Dock. Отведите его, чтобы спрятать панель. Ctrl + Alt + Пробел открывает Spotlight, Ctrl + Alt + D возвращает Luma.","While Luma is in full screen, rest the pointer against the top edge or Dock edge. Move away to hide. Ctrl + Alt + Space opens Spotlight, Ctrl + Alt + D returns to Luma."));
        } else {
            self.toggles(&[(
                u.t(
                    system_text(
                        "Синхронизировать закрепления Windows",
                        "Синхронизировать избранное",
                    ),
                    system_text("Sync Windows pins", "Sync desktop favorites"),
                ),
                Toggle::SyncPins,
                f.sync_pins,
            )]);
            #[cfg(windows)]
            {
                self.toggles(&[(
                    u.t(
                        "Синхронизировать «Быстрый доступ»",
                        "Sync Explorer Quick access",
                    ),
                    Toggle::QuickAccess,
                    f.sync_quick_access,
                )]);
                self.note(u.t("Приложения Windows синхронизируются с Dock, а папки быстрого доступа — с Finder. Перетаскивание значков меняет порядок только в Dock.", "Windows apps sync with the Dock. Quick access folders sync with Finder. Dragging only changes the order in the Dock."));
            }
            let b = self.group(1);
            self.action(
                b,
                0,
                u.t(
                    system_text("Восстановить порядок Windows", "Вернуть избранное"),
                    system_text("Restore Windows pin order", "Restore desktop favorites"),
                ),
                "",
                Act::ImportPins,
            );
        }
        self.section(u.t("Рабочий стол", "Desktop"));
        self.toggles(&[
            (
                u.t("Показывать значки на рабочем столе", "Show desktop icons"),
                Toggle::Desktop,
                f.show_desktop,
            ),
            (
                u.t("Анимация при открытии окон", "Animate opening windows"),
                Toggle::Animate,
                f.use_animations,
            ),
        ]);
        if s.shell {
            let b = self.group(1);
            self.action(
                b,
                0,
                u.t(
                    system_text(
                        "Вернуть расположение из Windows",
                        "Импортировать расположение значков",
                    ),
                    system_text("Restore Windows icon layout", "Import desktop icon layout"),
                ),
                "",
                Act::ImportDesktop,
            );
            self.note(u.t("Чтобы скрыть отдельный значок, нажмите на него правой кнопкой и выберите «Скрыть с рабочего стола». Файл останется в Finder.","Right-click a desktop icon and choose Hide from Desktop. Its file remains in Finder."));
            if !f.hidden_desktop_items.is_empty() {
                self.section(u.t("Скрытые значки", "Hidden icons"));
                let b = self.group(f.hidden_desktop_items.len() + 1);
                self.action(
                    b,
                    0,
                    u.t("Вернуть все значки", "Restore all icons"),
                    &f.hidden_desktop_items.len().to_string(),
                    Act::File(FilesCmd::RestoreDesktopItems(None)),
                );
                for (i, path) in f.hidden_desktop_items.iter().enumerate() {
                    let z = b.row(2. + 46. * (i + 1) as f32, 46.);
                    if z.bot() < 0. || z.y > s.screen.h {
                        continue;
                    }
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.action(
                        b,
                        i + 1,
                        &name,
                        u.t("Вернуть", "Restore"),
                        Act::File(FilesCmd::RestoreDesktopItems(Some(i))),
                    );
                }
            }
        }
        self.note(u.t("Перетаскивайте значки в Dock, чтобы изменить их порядок. Правый клик открывает меню закрепления и назначения программ.","Drag Dock icons to reorder. Right-click to pin, unpin or assign an installed app."));
    }
    fn page(&mut self, pg: Page) {
        let u = self.u;
        let t = |a, b| u.t(a, b);
        let s = u.s;
        let f = &s.pref;
        let st = &s.status;
        let c = u.c;
        let p = &u.p;
        let pct = |n: f32| format!("{:.0}%", n * 100.);
        match pg {
            Page::Plugins | Page::PluginLook(_) => {
                if pg == Page::Plugins {
                    self.glass_options();
                    self.section(t("Рабочий стол и островок", "Desktop and island"));
                    self.note(t("Каждый плагин включается отдельно. Luma ищет файлы .luma в папках Plugins и «Загрузки».","Enable each plugin separately. Luma finds .luma files in Plugins or Downloads."));
                }
                let desktop = [
                    (
                        "Dynamic Island",
                        "\u{e995}",
                        0x38394b,
                        t(
                            "Музыка, уведомления Luma, питание, звук и сеть вверху экрана.",
                            "Music, Luma alerts, power, volume and network at the top of the screen.",
                        ),
                    ),
                    (
                        "Clipboard Island",
                        "\u{e8c8}",
                        0x7166db,
                        t(
                            "Включает Dynamic Island. Хранит до 16 скопированных текстов в памяти до выхода или отключения. Возможны пароли.",
                            "Enables Dynamic Island. Stores up to 16 copied texts in memory until exit or disable. May include passwords.",
                        ),
                    ),
                    (
                        "Weather Desktop",
                        "\u{e706}",
                        0x308fce,
                        t(
                            "Погода на рабочем столе. Название города отправляется в Open-Meteo.",
                            "Desktop weather. Your city name is sent to Open-Meteo.",
                        ),
                    ),
                    (
                        "Cursor Companion",
                        "\u{e734}",
                        0xed9626,
                        t(
                            "Светлячок с мягким следом летит за курсором.",
                            "A firefly with a soft trail follows your pointer.",
                        ),
                    ),
                    (
                        "Gravity Mode",
                        "\u{e74b}",
                        0x9863d6,
                        t(
                            "Отпустите окно после перетаскивания. Оно упадёт и отскочит от других окон или нижнего края.",
                            "Release a dragged window and watch it fall and bounce off other windows or the bottom edge.",
                        ),
                    ),
                ];
                self.desktop_plugins(desktop);
                if !s.shell || matches!(pg, Page::PluginLook(_)) {
                    return;
                }
                self.section(t("Другие плагины", "More plugins"));
                self.note(t(
                    system_text("Для Tray поместите LumaTray.exe в «Загрузки» или Plugins рядом с Luma. Для остальных плагинов нажмите «Скачать», затем «Применить».","Скачайте нужные плагины с GitHub и нажмите «Применить». Их можно отключить в любой момент."),
                    system_text("For Tray, put LumaTray.exe in Downloads or the Plugins folder next to Luma. For other plugins, select Download, then Apply.", "Download plugins individually from GitHub, then select Apply. Disable them here at any time.")
                ));
                let catalog = [
                    (
                        "Tray",
                        "\u{e91c}",
                        0x347ef0,
                        t(
                            system_text(
                                "Кнопка «•••» открывает скрытые значки Windows с их обычными меню.",
                                "Индикаторы приложений в меню «•••» верхней панели.",
                            ),
                            system_text(
                                "The ••• button opens the Windows hidden icons flyout with native menus.",
                                "Show StatusNotifier items in the ••• menu.",
                            ),
                        ),
                    ),
                    (
                        "Animations",
                        "\u{e7c1}",
                        0xab55de,
                        t(
                            "Листайте Launchpad мышью. Значки растут при наведении.",
                            "Swipe through Launchpad and zoom desktop icons on hover.",
                        ),
                    ),
                    (
                        t("Анимации окон", "Window Motion"),
                        "\u{e8a7}",
                        0x168fdd,
                        t(
                            "Выберите движение, плавное затухание или рассыпание в пыль.",
                            "Choose a glide, a soft fade or a cloud of dust.",
                        ),
                    ),
                    (
                        t("Желейные окна", "Jelly Windows"),
                        "\u{e7c9}",
                        0x14ad88,
                        t(
                            system_text(
                                "Окна Luma и приложений Windows пружинят при перетаскивании.",
                                "Для окон Luma в X11 и совместимых приложений в KWin.",
                            ),
                            system_text(
                                "Luma and Windows apps flex and spring back as you drag them.",
                                "Flex Luma windows on X11 and supported apps under KWin.",
                            ),
                        ),
                    ),
                    (
                        t("Звуки кнопок", "Button Sounds"),
                        "\u{e767}",
                        0xf57936,
                        t(
                            "Мягкие щелчки кнопок и переключателей Luma.",
                            "Subtle feedback for Luma buttons and switches.",
                        ),
                    ),
                ];
                for (i, (name, glyph, tint, desc)) in catalog.into_iter().enumerate() {
                    let busy = s.plugins.busy(i);
                    let enabled = s.plugins.active(i);
                    let label = if busy {
                        t("Загрузка…", "Downloading…")
                    } else if enabled {
                        t("Отключить", "Disable")
                    } else if s.plugins.installed(i) {
                        t("Применить", "Apply")
                    } else {
                        t("Скачать", "Download")
                    };
                    let bw = (c.width(label, 13., Normal) + 28.).max(89.);
                    let width = (self.w - bw - 92.).max(90.);
                    let body = c.run(desc, 12.5, Normal, width, true);
                    let b = self.take((body.height + 43.).max(69.), 9.);
                    u.card(b);
                    let ic = b.sub(14., (b.h - 35.) / 2., 35., 35.);
                    c.gradient(ic, 9., rgb(tint).mix(WHITE, 0.23), rgb(tint));
                    match i {
                        0 => {
                            c.rim(ic.inset(7.5), 5., WHITE, 1.65);
                            for offset in [-4.6, 0., 4.6] {
                                c.dot(ic.cx() + offset, ic.cy(), 1.35, WHITE);
                            }
                        }
                        1 => {
                            for x in [-4.5, 4.5] {
                                let mid = ic.cx() + x;
                                c.line(
                                    pt(mid - 3., ic.cy() - 7.),
                                    pt(mid + 3., ic.cy()),
                                    WHITE,
                                    2.2,
                                );
                                c.line(
                                    pt(mid + 3., ic.cy()),
                                    pt(mid - 3., ic.cy() + 7.),
                                    WHITE,
                                    2.2,
                                );
                            }
                        }
                        3 => {
                            for j in 0..3 {
                                let offset = (j as f32 - 1.) * 5.;
                                let wave = |x: f32| {
                                    pt(ic.cx() + x, ic.cy() + offset + 2. * (x * 0.28).sin())
                                };
                                for n in -10..10 {
                                    c.line(wave(n as f32), wave((n + 1) as f32), WHITE, 1.9);
                                }
                            }
                        }
                        _ => c.sym(glyph, ic, 19., WHITE),
                    }
                    c.strong(name, b.sub(62., 10., width, 19.), 14.5, p.ink);
                    c.place(&body, pt(b.x + 62., b.y + 32.), p.sub);
                    let button = b.sub(b.w - bw - 14., (b.h - 27.) / 2., bw, 27.);
                    let act = Act::Plugin(i);
                    let over = !busy && u.over(button, act);
                    c.round(
                        button,
                        13.5,
                        if enabled {
                            p.sub.a(if over { 0.24 } else { 0.13 })
                        } else {
                            p.tint.a(if over { 0.26 } else { 0.13 })
                        },
                    );
                    c.ctr(
                        label,
                        button,
                        13.,
                        if enabled || busy { p.ink } else { p.tint },
                    );
                    if !busy {
                        u.region(button, act);
                    }
                    if i == 2 && enabled {
                        use crate::transition::Style;
                        self.section(t("Эффект для окон", "Window effect"));
                        let b = self.take(33., 12.);
                        u.segment(
                            b,
                            &[
                                (t("Полёт", "Glide"), Act::WindowMotion(Style::Glide)),
                                (t("Затухание", "Fade"), Act::WindowMotion(Style::Fade)),
                                (t("Пыль", "Dust"), Act::WindowMotion(Style::Dust)),
                            ],
                            f.window_motion as usize,
                        );
                        #[cfg(windows)]
                        self.toggles(&[(
                            t("Окна других приложений", "Other applications"),
                            Toggle::AnimateApps,
                            f.animate_apps,
                        )]);
                    }
                }
                if s.plugins.active(4) {
                    self.section(t("Громкость щелчков", "Click volume"));
                    let b = self.take(33., 12.);
                    u.segment(
                        b,
                        &[
                            (t("Тихо", "Soft"), Act::ClickLevel(0)),
                            (t("Обычно", "Normal"), Act::ClickLevel(1)),
                            (t("Громко", "Loud"), Act::ClickLevel(2)),
                        ],
                        f.click_level as usize,
                    );
                }
                if s.plugins.active(3) {
                    self.section(t("Упругость окон", "Window elasticity"));
                    let b = self.take(33., 12.);
                    u.segment(
                        b,
                        &[
                            (t("Слабо", "Subtle"), Act::JellyStrength(0)),
                            (t("Умеренно", "Medium"), Act::JellyStrength(1)),
                            (t("Сильно", "Strong"), Act::JellyStrength(2)),
                        ],
                        f.jelly_strength as usize,
                    );
                }
                if s.plugins.active(1) {
                    self.toggles(&[
                        (
                            t("Листание страниц", "Page transitions"),
                            Toggle::Fx(0),
                            f.fx[0],
                        ),
                        (
                            t("Увеличение значков при наведении", "Desktop hover zoom"),
                            Toggle::Fx(1),
                            f.fx[1],
                        ),
                        (
                            t("Открытие Launchpad", "Launchpad entrance"),
                            Toggle::Fx(2),
                            f.fx[2],
                        ),
                    ]);
                }
                if s.plugins.active(1) || s.plugins.active(2) {
                    self.section(t("Скорость анимаций", "Animation speed"));
                    let b = self.take(33., 12.);
                    u.segment(
                        b,
                        &[
                            (t("Медленно", "Slow"), Act::Speed(0)),
                            (t("Обычно", "Normal"), Act::Speed(1)),
                            (t("Быстро", "Fast"), Act::Speed(2)),
                        ],
                        f.speed as usize,
                    );
                }
                if (1..=3).any(|i| s.plugins.active(i)) {
                    let mut switches = vec![(
                        t("Анимации интерфейса", "Interface motion"),
                        Toggle::Motion,
                        f.motion,
                    )];
                    if s.plugins.active(2) {
                        switches.push((
                            t("Переходы окон", "Window transitions"),
                            Toggle::Animate,
                            f.use_animations,
                        ));
                    }
                    self.toggles(&switches);
                }
            }
            Page::Shell => self.shell(),
            Page::Input => self.input_devices(),
            Page::System => self.system(),
            Page::Section(i) => self.category(i),
            Page::Detail(i) => self.detail(i),
            Page::Appearance => {
                self.themes();
                self.accent();
                let link = self.group(1);
                self.action(
                    link,
                    0,
                    "Liquid Glass",
                    if s.glass().is_some() {
                        t("Включено", "Enabled")
                    } else {
                        t("Плагины", "Plugins")
                    },
                    Act::Page(Page::Plugins),
                );
                let b = self.group(1);
                self.range(
                    b,
                    0,
                    t("Прозрачность стекла", "Glass transparency"),
                    Slide::Glass,
                    f.glass,
                    &pct(f.glass),
                );
                self.language();
                self.toggles(&[
                    (
                        t("Эффекты движения", "Motion effects"),
                        Toggle::Motion,
                        f.motion,
                    ),
                    (
                        if s.shell {
                            t(
                                system_text(
                                    "Открывать Luma при входе в Windows",
                                    "Открывать Luma при входе в Linux",
                                ),
                                "Open Luma at sign-in",
                            )
                        } else {
                            t("Начинать в полноэкранном режиме", "Start in full screen")
                        },
                        if s.shell { Toggle::Login } else { Toggle::Full },
                        if s.shell {
                            s.auto_start
                        } else {
                            f.open_fullscreen
                        },
                    ),
                ]);
                let b = self.group(3);
                self.action(b, 0, t("Обои", "Wallpaper"), "", Act::Page(Page::Wallpaper));
                self.action(
                    b,
                    2,
                    t(
                        "Сбросить стили панелей и стекла",
                        "Reset bar and glass styles",
                    ),
                    "",
                    Act::ResetStyle,
                );
                self.action(
                    b,
                    1,
                    t("Вернуть исходный вид…", "Reset appearance…"),
                    "",
                    Act::Panel(Panel::ConfirmReset),
                );
            }
            Page::Widgets => {
                self.toggles(&[
                    (
                        t("Зафиксировать виджеты", "Lock widget positions"),
                        Toggle::LockWidgets,
                        f.widgets_locked,
                    ),
                    (
                        t("Музыка на рабочем столе", "Music on desktop"),
                        Toggle::MusicWidget,
                        f.music_widget,
                    ),
                ]);
                self.section(t("Стиль плеера", "Player style"));
                let cell = (self.w - 12.) * 0.5;
                for (i, &(ru, en, w, h)) in crate::now_playing::STYLES.iter().enumerate() {
                    let z = r(
                        self.x + (i % 2) as f32 * (cell + 12.),
                        self.y + (i / 2) as f32 * 151.,
                        cell,
                        139.,
                    );
                    if z.intersect(u.clip.get()).h <= 0. {
                        continue;
                    }
                    let act = Act::MusicStyle(i);
                    let selected = f.music_style == i;
                    u.card(z);
                    let stage = z.inset(4.).row(0., 99.);
                    c.cover(&u.art.wall, stage, 10., 1.);
                    let scale = ((stage.w - 18.) / w).min((stage.h - 12.) / h);
                    u.music(stage.centered(w * scale, h * scale), i, false);
                    c.strong(t(ru, en), z.sub(13., 103., z.w - 50., 35.), 13., p.ink);
                    if selected {
                        c.rim(z.inset(1.), 12., p.tint, 2.);
                        let check = z.sub(z.w - 33., 110., 19., 19.);
                        c.round(check, 10., p.tint);
                        c.sym("\u{e73e}", check, 11., WHITE);
                    } else if u.over(z, act) {
                        c.rim(z.inset(1.), 12., p.tint.a(0.6), 1.5);
                    }
                    u.region(z, act);
                }
                self.y += 151. * crate::now_playing::STYLES.len().div_ceil(2) as f32;
                self.note(t("Включите музыку в плеере или браузере. Обложка и перемотка доступны, если их поддерживает плеер.","Start playback in an app or browser. Artwork and seeking depend on the player."));
                self.section(t("Другие виджеты", "Other widgets"));
                let width = self.w;
                let step = ((width - 18.) * 0.5).min(290.);
                for (i, label) in [
                    Clock.title(s.en()),
                    Calendar.title(s.en()),
                    Reminders.title(s.en()),
                    t("Аккумулятор", "Battery"),
                ]
                .into_iter()
                .enumerate()
                {
                    let z = r(
                        self.x + width / 2. - step - 8. + (i % 2) as f32 * (step + 16.),
                        self.y + (i / 2) as f32 * 235.,
                        step,
                        220.,
                    );
                    u.card(z);
                    let sample = z.row(0., 176.);
                    c.cover(&u.art.wall, sample, 14., 1.);
                    u.widget(i, sample.sq(148.), false);
                    c.strong(label, z.sub(13., 176., z.w - 72., 44.), 13.5, p.ink);
                    let act = Act::Toggle(Toggle::Widget(i));
                    u.region(z, act);
                    u.switch(z.sub(z.w - 59., 176., 52., 44.), act, f.widgets[i]);
                }
                self.y += 470.;
                if f.widgets_locked {
                    self.note(t("Положение всех виджетов зафиксировано. Щелчки и кнопки плеера по-прежнему работают.","Widget positions are locked. Clicks and playback controls still work."));
                } else {
                    self.note(t("Перетаскивайте виджеты по рабочему столу. Щелчок открывает приложение, правый клик возвращает к настройкам.","Drag widgets on the desktop. Click one to open its app or right-click for settings."));
                }
                if !f.widgets_locked {
                    let b = self.group(1);
                    self.action(
                        b,
                        0,
                        t("Сбросить позиции виджетов", "Reset widget positions"),
                        "",
                        Act::ResetWidgets,
                    );
                }
            }
            Page::Dock => self.dock(),
            Page::Wallpaper => self.wallpaper(),
            Page::General => {
                let b = self.group(4);
                self.action(
                    b,
                    0,
                    t("Об этом компьютере", "About this PC"),
                    &s.system.os,
                    Act::App(About),
                );
                self.action(
                    b,
                    1,
                    t("Хранилище", "Storage"),
                    &bytes(s.system.disk, s.en()),
                    Act::Page(Page::Storage),
                );
                self.action(
                    b,
                    2,
                    t("Дата и время", "Date & Time"),
                    &s.time.day.short(s.en()),
                    Act::Page(Page::Clock),
                );
                self.action(
                    b,
                    3,
                    t("Приложения", "Applications"),
                    &format!("{}", s.programs.len()),
                    Act::Page(Page::Apps),
                );
                self.language();
                self.toggles(&[
                    (
                        t(
                            "Показывать скрытые файлы в Finder",
                            "Show hidden files in Finder",
                        ),
                        Toggle::Hidden,
                        f.hidden_files,
                    ),
                    (
                        if s.shell {
                            t(
                                system_text(
                                    "Открывать Luma при входе в Windows",
                                    "Открывать Luma при входе в Linux",
                                ),
                                "Open Luma at sign-in",
                            )
                        } else {
                            t("Открывать Luma на весь экран", "Open Luma in full screen")
                        },
                        if s.shell { Toggle::Login } else { Toggle::Full },
                        if s.shell {
                            s.auto_start
                        } else {
                            f.open_fullscreen
                        },
                    ),
                ]);
                let b = self.group(3);
                self.action(b, 0, t("Справка Luma", "Luma Help"), "", Act::App(Help));
                self.action(
                    b,
                    1,
                    t(
                        system_text("Системные параметры Windows", "Системные параметры Linux"),
                        system_text("Windows Settings", "Linux Settings"),
                    ),
                    "",
                    Act::Open("ms-settings:"),
                );
                self.action(
                    b,
                    2,
                    t(
                        system_text("Обновление Windows", "Обновление Linux"),
                        system_text("Windows Update", "Linux Update"),
                    ),
                    "",
                    Act::Open("ms-settings:windowsupdate"),
                );
            }
            Page::Control | Page::MenuBar => {
                self.menu_design();
                self.section(t("Строка меню", "Menu Bar"));
                self.toggles(&[
                    (t("Значок сети", "Network"), Toggle::Wifi, f.show_wifi),
                    (t("Аккумулятор", "Battery"), Toggle::Battery, f.show_battery),
                    (
                        t("Заряд в процентах", "Show percentage"),
                        Toggle::Percent,
                        f.percent,
                    ),
                    (t("Громкость", "Sound"), Toggle::Sound, f.sound_icon),
                    (
                        t("Значок поиска Spotlight", "Spotlight icon"),
                        Toggle::Search,
                        f.show_search,
                    ),
                ]);
                self.section(t("Часы", "Clock"));
                self.toggles(&[
                    (t("Показывать дату", "Show date"), Toggle::Date, f.date),
                    (
                        t("Показывать секунды", "Show seconds"),
                        Toggle::Seconds,
                        f.seconds,
                    ),
                    (
                        t("24-часовой формат", "24-hour time"),
                        Toggle::Time24,
                        f.time24,
                    ),
                ]);
                let b = self.group(1);
                self.action(
                    b,
                    0,
                    t("Открыть Пункт управления", "Open Control Center"),
                    "Ctrl + J",
                    Act::Panel(Panel::Center),
                );
            }
            Page::Display | Page::Access => {
                let b = self.take(149., 16.);
                u.card(b);
                let display = b.row(15., 89.).centered(152., 89.);
                c.round(display.inset(-4.), 9., rgb(0x131316));
                c.cover(&u.art.wall, display, 6., 1.);
                c.ctr(
                    &format!(
                        "{} × {}   ·   {}%",
                        (if s.shell {
                            s.display_size.w
                        } else {
                            s.screen.w
                        } * s.scale)
                            .round(),
                        (if s.shell {
                            s.display_size.h
                        } else {
                            s.screen.h
                        } * s.scale)
                            .round(),
                        (f.scale * 100.).round()
                    ),
                    b.row(111., 33.),
                    13.,
                    p.sub,
                );
                if s.shell {
                    self.displays();
                }
                let b = self.group(1);
                self.range(
                    b,
                    0,
                    t("Масштаб Luma", "Luma scale"),
                    Slide::Scale,
                    (f.scale - 0.8) / 0.7,
                    &pct(f.scale),
                );
                self.section(t("Яркость мониторов", "Display brightness"));
                let lights = &s.brightness;
                let rows = &lights.monitors;
                if rows.is_empty() {
                    self.note(if lights.loading() {
                        t("Проверка мониторов…", "Checking displays…")
                    } else {
                        t(
                            "Управление яркостью недоступно.",
                            "Brightness control unavailable.",
                        )
                    });
                } else {
                    let all = rows.iter().filter(|v| v.value.is_some()).count() > 1;
                    let b = self.group(rows.len() + usize::from(all));
                    if all && let Some(value) = lights.average() {
                        self.range(
                            b,
                            0,
                            t("Все экраны", "All displays"),
                            Slide::Brightness(None),
                            value,
                            &pct(value),
                        );
                    }
                    for (i, row) in rows.iter().enumerate() {
                        let title = format!(
                            "{} {}  ·  {}",
                            t("Экран", "Display"),
                            row.display + 1,
                            row.protocol
                        );
                        let line = i + usize::from(all);
                        if let Some(n) = row.value {
                            self.range(
                                b,
                                line,
                                &title,
                                Slide::Brightness(Some(i)),
                                n as f32 / 100.,
                                &format!("{n}%"),
                            );
                        } else {
                            self.action(b, line, &title, t("Недоступно", "Unavailable"), Act::None);
                        }
                    }
                    if rows.iter().any(|r| r.failed) {
                        self.note(t("Монитор не подтвердил изменение яркости. Проверьте режим изображения и HDR.","The monitor did not confirm the new brightness. Check the picture mode and HDR."));
                    }
                    if rows.iter().any(|r| r.value.is_none()) {
                        self.note(t("Для внешнего монитора включите DDC/CI в меню самого монитора. Некоторые экраны и переходники не поддерживают управление яркостью.","Enable DDC/CI in the monitor menu. Some displays and adapters do not support brightness controls."));
                    }
                }
                self.toggles(&[
                    (
                        t("Тёплые цвета вечером", "Warm colors"),
                        Toggle::Warm,
                        f.warm,
                    ),
                    (
                        t("Анимации и движение", "Animations and motion"),
                        Toggle::Motion,
                        f.motion,
                    ),
                ]);
                self.note(t("Масштаб и яркость изменятся, когда вы отпустите ползунок. Чтобы отменить изменение, нажмите Esc. Масштаб ограничен размером экрана.","Release the slider to apply scale or brightness. Press Esc to cancel. Scale is limited by your screen size."));
                let b = self.group(2);
                self.action(
                    b,
                    0,
                    t(
                        system_text("Параметры дисплея Windows", "Параметры дисплея Linux"),
                        system_text("Windows display settings", "Linux display settings"),
                    ),
                    "",
                    Act::Open("ms-settings:display"),
                );
                self.action(
                    b,
                    1,
                    t(
                        system_text(
                            "Специальные возможности Windows",
                            "Специальные возможности Linux",
                        ),
                        system_text("Windows accessibility", "Linux accessibility"),
                    ),
                    "",
                    Act::Open("ms-settings:easeofaccess"),
                );
            }
            Page::Sound => {
                let b = self.group(2);
                self.range(
                    b,
                    0,
                    t("Выходная громкость", "Output volume"),
                    Slide::Volume,
                    st.sound,
                    &pct(st.sound),
                );
                self.action(
                    b,
                    1,
                    t("Звук системы", "System sound"),
                    if !st.audio {
                        t("Недоступно", "Unavailable")
                    } else if st.muted {
                        t("Выкл.", "Off")
                    } else {
                        t("Вкл.", "On")
                    },
                    Act::Mute,
                );
                self.note(t(
                    system_text(
                        "Ползунок регулирует громкость текущего устройства вывода Windows.",
                        "Ползунок регулирует громкость текущего устройства вывода Linux.",
                    ),
                    system_text(
                        "The slider controls your current Windows output device.",
                        "The slider controls your current Linux output device.",
                    ),
                ));
                let b = self.group(2);
                self.action(
                    b,
                    0,
                    t("Устройства ввода и вывода", "Input and output devices"),
                    system_text("Windows", "Linux"),
                    Act::Open("ms-settings:sound"),
                );
                self.action(
                    b,
                    1,
                    t("Микшер громкости", "Volume mixer"),
                    system_text("Windows", "Linux"),
                    Act::Open("ms-settings:apps-volume"),
                );
                let b = self.group(1);
                self.action(b, 0, t("Открыть музыку", "Open Music"), "", Act::App(Music));
            }
            Page::Network | Page::Bluetooth => {
                let net = pg == Page::Network;
                let b = self.take(163., 16.);
                u.card(b);
                let (name, sym, color) = pg.info(s.en());
                u.badge(b.row(20., 64.).sq(64.), sym, rgb(color));
                c.ctr(name, b.row(91., 26.), 18., p.ink);
                let desc = if net {
                    if st.online {
                        t("Есть подключение к сети", "Network connected")
                    } else {
                        t("Нет подключения к сети", "Network offline")
                    }
                } else {
                    t(
                        system_text(
                            "Устройства Bluetooth в Windows",
                            "Устройства Bluetooth в Linux",
                        ),
                        system_text("Windows Bluetooth devices", "Linux Bluetooth devices"),
                    )
                };
                c.ctr(desc, b.row(116., 30.), 14., p.sub);
                let b = self.group(3);
                if net {
                    self.action(
                        b,
                        0,
                        t("Сети Wi-Fi", "Wi-Fi networks"),
                        system_text("Windows", "Linux"),
                        Act::Open("ms-settings:network-wifi"),
                    );
                    self.action(
                        b,
                        1,
                        t("Сеть и Интернет", "Network & internet"),
                        "",
                        Act::Open("ms-settings:network-status"),
                    );
                    self.action(
                        b,
                        2,
                        t("Проводное подключение", "Ethernet"),
                        "",
                        Act::Open("ms-settings:network-ethernet"),
                    );
                    self.toggles(&[(
                        t("Показывать значок в строке меню", "Show in menu bar"),
                        Toggle::Wifi,
                        f.show_wifi,
                    )]);
                } else {
                    self.action(
                        b,
                        0,
                        t("Подключение устройств", "Pair devices"),
                        system_text("Windows", "Linux"),
                        Act::Open("ms-settings:bluetooth"),
                    );
                    self.action(
                        b,
                        1,
                        t("Мышь", "Mouse"),
                        "",
                        Act::Open("ms-settings:mousetouchpad"),
                    );
                    self.action(
                        b,
                        2,
                        t("Принтеры и сканеры", "Printers & scanners"),
                        "",
                        Act::Open("ms-settings:printers"),
                    );
                }
            }
            Page::Focus | Page::Notifications => {
                self.toggles(&[
                    (
                        t("Не беспокоить в Luma", "Do Not Disturb in Luma"),
                        Toggle::Focus,
                        f.focus,
                    ),
                    (
                        t("Всплывающие подсказки", "Show helpful tips"),
                        Toggle::Hints,
                        f.hints,
                    ),
                ]);
                self.note(t(system_text("Фокусирование скрывает всплывающие напоминания Luma. Уведомления других программ управляются в Windows.", "Фокусирование скрывает всплывающие напоминания Luma. Уведомления других программ управляются в Linux."),system_text("Focus hides reminders in Luma. Notifications from other apps are controlled in Windows.", "Focus hides reminders in Luma. Notifications from other apps are controlled in Linux.")));
                let b = self.group(3);
                self.action(
                    b,
                    0,
                    t("Центр уведомлений Luma", "Luma Notification Center"),
                    "",
                    Act::Panel(Panel::Today),
                );
                self.action(
                    b,
                    1,
                    t(
                        system_text("Уведомления Windows", "Уведомления Linux"),
                        system_text("Windows notifications", "Linux notifications"),
                    ),
                    "",
                    Act::Open("ms-settings:notifications"),
                );
                self.action(
                    b,
                    2,
                    t(
                        system_text("Фокусировка Windows", "Фокусировка Linux"),
                        system_text("Windows focus", "Linux focus"),
                    ),
                    "",
                    Act::Open("ms-settings:quiethours"),
                );
            }
            Page::Keyboard => {
                if s.shell {
                    self.hotkeys();
                    return;
                }
                self.toggles(&[(
                    t(
                        "Сочетания в других приложениях",
                        system_text("Use shortcuts in Windows", "Use shortcuts in Linux"),
                    ),
                    Toggle::Global,
                    f.hotkeys,
                )]);
                self.note(t("Ctrl + Alt + Пробел открывает Spotlight. Ctrl + Alt + D возвращает Luma на передний план.","Ctrl + Alt + Space opens Spotlight. Ctrl + Alt + D brings Luma forward."));
                self.section(t("Сочетания клавиш в Luma", "Luma shortcuts"));
                let rows = [
                    (t("Строка меню", "Menu Bar"), "Ctrl + F2"),
                    (t("Поиск Spotlight", "Spotlight"), "Ctrl + Space"),
                    (t("Приложения", "Applications"), "F4"),
                    ("Mission Control", "F3"),
                    (t("Пункт управления", "Control Center"), "Ctrl + J"),
                    (t("Новый Finder", "Open Finder"), "Ctrl + N"),
                    (t("Системные настройки", "Settings"), "Ctrl + ,"),
                    (t("Закрыть окно", "Close window"), "Ctrl + W"),
                    (t("Полный экран", "Full screen"), "F11"),
                    (t("Выйти из Luma", "Quit Luma"), "Alt + F4"),
                ];
                let b = self.group(rows.len());
                for (i, (name, key)) in rows.into_iter().enumerate() {
                    self.action(b, i, name, key, Act::None);
                }
                let b = self.group(1);
                self.action(
                    b,
                    0,
                    t("Язык и ввод", "Language & typing"),
                    system_text("Windows", "Linux"),
                    Act::Open("ms-settings:typing"),
                );
            }
            Page::Privacy => {
                self.section(t("Данные на этом компьютере", "On this PC"));
                self.note(t("Luma сохраняет настройки, заметки, доску, контакты и напоминания локально в файле workspace.json / shell.json. Содержимое файла не зашифровано. Внешние программы открываются со своими настройками конфиденциальности.","Luma saves preferences, notes, sketches, contacts and reminders in a local, unencrypted workspace.json / shell.json file. External programs have their own privacy settings."));
                self.note(t(
                    "В режиме оболочки Finder может открывать локальные папки. Автозапуск включается отдельно.",
                    "In shell mode Finder can open local folders. Launch at login is optional.",
                ));
                self.toggles(&[
                    (
                        t(
                            "Показывать открытые окна в Dock",
                            "Show running apps in Dock",
                        ),
                        Toggle::Recent,
                        f.recent,
                    ),
                    (
                        t("Показывать файлы рабочего стола", "Show desktop files"),
                        Toggle::Desktop,
                        f.show_desktop,
                    ),
                ]);
                let b = self.group(2);
                self.action(
                    b,
                    0,
                    t(
                        system_text("Конфиденциальность Windows", "Конфиденциальность Linux"),
                        system_text("Windows privacy", "Linux privacy"),
                    ),
                    "",
                    Act::Open("ms-settings:privacy"),
                );
                self.action(
                    b,
                    1,
                    t(
                        system_text("Безопасность Windows", "Безопасность Linux"),
                        system_text("Windows Security", "Linux Security"),
                    ),
                    "",
                    Act::Open("windowsdefender:"),
                );
            }
            Page::Apps => {
                let b = self.group(3);
                self.action(
                    b,
                    0,
                    t("Приложения", "Applications"),
                    &s.programs.len().to_string(),
                    Act::Panel(Panel::Launchpad),
                );
                self.action(
                    b,
                    1,
                    t("Обновить список", "Refresh list"),
                    "",
                    Act::RefreshApps,
                );
                self.action(
                    b,
                    2,
                    t("Приложения по умолчанию", "Default apps"),
                    system_text("Windows", "Linux"),
                    Act::Open("ms-settings:defaultapps"),
                );
                self.section(t("Назначение значков", "Icon assignments"));
                let choices = [
                    Browser, Messages, Mail, Maps, Camera, Phone, Slides, Sheets, Pages, Store,
                    Games, Devices, Music, Videos, Photos,
                ];
                let b = self.group(choices.len());
                for (i, a) in choices.into_iter().enumerate() {
                    let assigned = f
                        .overrides
                        .iter()
                        .find(|(k, _)| *k == a)
                        .and_then(|(_, id)| s.programs.iter().find(|l| &l.key == id))
                        .map(|l| l.name.as_str())
                        .unwrap_or(t("По умолчанию", "Default"));
                    self.action(b, i, a.title(s.en()), assigned, Act::Panel(Panel::Bind(a)));
                }
            }
            Page::Power | Page::Storage => {
                let storage = pg == Page::Storage;
                let b = self.take(136., 16.);
                u.card(b);
                let ratio = if storage {
                    1. - s.system.space as f32 / s.system.disk.max(1) as f32
                } else {
                    st.battery.unwrap_or(100) as f32 / 100.
                };
                let label = if storage {
                    format!(
                        "{}  /  {}",
                        bytes(s.system.disk.saturating_sub(s.system.space), s.en()),
                        bytes(s.system.disk, s.en())
                    )
                } else if st.battery.is_some() {
                    pct(ratio)
                } else {
                    t("Питание от сети", "AC power").into()
                };
                c.strong(&label, b.sub(20., 14., b.w - 40., 32.), 21., p.ink);
                let bar = b.sub(20., 58., b.w - 40., 15.);
                c.round(bar, 8., p.inset);
                c.round(
                    bar.sub(0., 0., ratio.clamp(0., 1.) * bar.w, bar.h),
                    8.,
                    if storage { p.tint } else { rgb(0x2ac251) },
                );
                let text = if storage {
                    format!(
                        "{} {}",
                        t("Доступно", "Available"),
                        bytes(s.system.space, s.en())
                    )
                } else if st.battery.is_none() {
                    t("Аккумулятор не обнаружен", "No battery detected").into()
                } else if st.ac {
                    t("Подключено питание", "Power adapter connected").into()
                } else {
                    t("Работа от аккумулятора", "On battery").into()
                };
                c.txt(&text, b.sub(20., 85., b.w - 40., 30.), 14., p.sub);
                if storage {
                    let b = self.group(3);
                    self.action(
                        b,
                        0,
                        t("Открыть файлы", "Open files"),
                        "Finder",
                        Act::App(Finder),
                    );
                    self.action(
                        b,
                        1,
                        t("Мониторинг системы", "Activity Monitor"),
                        "",
                        Act::App(Monitor),
                    );
                    self.action(
                        b,
                        2,
                        t("Управление хранилищем", "Manage storage"),
                        system_text("Windows", "Linux"),
                        Act::Open("ms-settings:storagesense"),
                    );
                } else {
                    self.toggles(&[
                        (
                            t("Показывать аккумулятор", "Show battery"),
                            Toggle::Battery,
                            f.show_battery,
                        ),
                        (
                            t("Заряд в процентах", "Show percentage"),
                            Toggle::Percent,
                            f.percent,
                        ),
                    ]);
                    let b = self.group(1);
                    self.action(
                        b,
                        0,
                        t("Питание и батарея", "Power & battery"),
                        system_text("Windows", "Linux"),
                        Act::Open("ms-settings:powersleep"),
                    );
                }
            }
            Page::Clock => {
                let b = self.take(135., 16.);
                u.card(b);
                c.label(
                    &s.time.clock(f.time24, true),
                    b.row(12., 73.),
                    49.,
                    Light,
                    p.ink,
                    Center,
                );
                c.ctr(
                    &format!("{}   {}", s.time.day.short(s.en()), s.time.day.y),
                    b.row(84., 32.),
                    16.,
                    p.sub,
                );
                self.toggles(&[
                    (
                        t("24-часовой формат", "24-hour time"),
                        Toggle::Time24,
                        f.time24,
                    ),
                    (
                        t("Показывать секунды", "Show seconds"),
                        Toggle::Seconds,
                        f.seconds,
                    ),
                    (t("Показывать дату", "Show date"), Toggle::Date, f.date),
                ]);
                let b = self.group(2);
                self.action(
                    b,
                    0,
                    t("Часы и таймер", "Clock and timer"),
                    "",
                    Act::App(Clock),
                );
                self.action(
                    b,
                    1,
                    t("Часовой пояс и время", "Time zone and clock"),
                    system_text("Windows", "Linux"),
                    Act::Open("ms-settings:dateandtime"),
                );
            }
        }
    }
}

impl Rows<'_, '_> {
    fn displays(&mut self) {
        let u = self.u;
        if u.s.displays.is_empty() {
            return;
        }
        let b = self.group(u.s.displays.len());
        for (i, label) in u.s.displays.iter().enumerate() {
            self.action(
                b,
                i,
                label,
                if i == 0 {
                    u.t("Основной", "Primary")
                } else {
                    u.t("Дополнительный", "Extended")
                },
                Act::Open("ms-settings:display"),
            );
        }
    }
    fn shell(&mut self) {
        let u = self.u;
        let t = |a, b| u.t(a, b);
        let s = u.s;
        let b = self.take(79., 17.);
        u.card(b);
        let display = b.sub(20., 14., 80., 46.);
        u.c.round(display.inset(-3.), 7., rgb(0x202125));
        u.c.cover(&u.art.wall, display, 5., 1.);
        u.c.round(display.sub(8., 37., 64., 7.), 3.5, WHITE.a(0.44));
        for i in 0..9 {
            let ico = [
                Finder, Apps, Browser, Mail, Notes, Calendar, Music, Settings, Trash,
            ][i];
            u.app_icon(
                Icon::Local(ico),
                display.sub(12. + i as f32 * 6.45, 38., 5.2, 5.2),
            );
        }
        u.c.strong(
            "Luma Shell",
            b.sub(122., 14., b.w - 140., 26.),
            18.,
            u.p.ink,
        );
        let detail = format!(
            "{} · {} {}   ·   {} {}",
            s.system.user,
            s.displays.len(),
            t("экрана", "displays"),
            s.pref.dock.len(),
            t("значков в Dock", "Dock items")
        );
        u.c.txt(&detail, b.sub(122., 40., b.w - 138., 25.), 13., u.p.sub);
        #[cfg(windows)]
        {
            self.section(t("Файловый менеджер", "File manager"));
            let choice = self.take(35., 8.);
            u.segment(
                choice,
                &[
                    ("Finder", Act::FileManager(true)),
                    (
                        t("Проводник Windows", "File Explorer"),
                        Act::FileManager(false),
                    ),
                ],
                usize::from(!s.pref.route_folders),
            );
            self.note(if s.pref.route_folders {
                t(
                    "Win + E, Dock и обычные папки открываются в Finder, пока работает Luma.",
                    "Win + E, the Dock and folders open in Finder while Luma is running.",
                )
            } else {
                t(
                    "Win + E, Dock и папки открываются в Проводнике Windows.",
                    "Win + E, the Dock and folders open in File Explorer.",
                )
            });
        }
        self.toggles(&[
            (
                t(
                    system_text(
                        "Запускать при входе в Windows",
                        "Запускать при входе в Linux",
                    ),
                    "Start at sign-in",
                ),
                Toggle::Login,
                s.auto_start,
            ),
            (
                t(
                    system_text(
                        "Заменять панель задач на Dock",
                        "Оставлять место для панелей",
                    ),
                    system_text(
                        "Use Dock instead of the Windows taskbar",
                        "Reserve screen space for the bars",
                    ),
                ),
                Toggle::Bars,
                s.pref.bars,
            ),
            (
                t(
                    system_text(
                        "Открывать приложения клавишей Win",
                        "Сочетания Luma с Super",
                    ),
                    system_text(
                        "Use the Windows key for Launchpad",
                        "Luma shortcuts with Super",
                    ),
                ),
                Toggle::StartKeys,
                s.pref.start_keys,
            ),
            #[cfg(target_os = "linux")]
            (
                t(
                    system_text(
                        "Открывать папки в Finder",
                        "Открывать папки в Finder в сеансе Luma",
                    ),
                    system_text(
                        "Open folders in Finder",
                        "Use Finder for folders in a Luma session",
                    ),
                ),
                Toggle::FolderRouting,
                s.pref.route_folders,
            ),
            (
                t(
                    system_text(
                        "Синхронизировать закрепления Windows",
                        "Синхронизировать избранное",
                    ),
                    system_text("Sync Windows pins", "Sync desktop favorites"),
                ),
                Toggle::SyncPins,
                s.pref.sync_pins,
            ),
        ]);
        let b = self.group(3);
        self.action(
            b,
            0,
            t(
                system_text("Все параметры Windows", "Все параметры Linux"),
                system_text("All Windows settings", "All Linux settings"),
            ),
            system_text("Win + I", "Super + I"),
            Act::Page(Page::System),
        );
        self.action(
            b,
            1,
            t("Сочетания клавиш", "Keyboard shortcuts"),
            "",
            Act::Page(Page::Keyboard),
        );
        self.action(
            b,
            2,
            t("Порядок и размер значков", "Dock icons & size"),
            "Dock",
            Act::Page(Page::Dock),
        );
        if s.competing_bars {
            self.section(t("Другие панели", "Other panels"));
            self.toggles(&[(
                t(
                    "Скрывать панели DockTaskbar на время работы Luma",
                    "Hide DockTaskbar strips while Luma is running",
                ),
                Toggle::OtherBars,
                s.pref.hide_other_bars,
            )]);
        }
        self.section(t("Мониторы", "Displays"));
        self.displays();
        let b = self.group(1);
        self.action(
            b,
            0,
            t(
                system_text("Вернуться в Windows", "Завершить Luma"),
                system_text("Return to Windows", "Quit Luma"),
            ),
            system_text("Ctrl + Alt + Backspace", "Ctrl + Alt + Shift + Esc"),
            Act::Quit,
        );
        self.note(t(system_text("При выходе Luma освободит сочетания клавиш и вернёт панель задач. Чтобы не запускать оболочку после перезагрузки, отключите запуск при входе.", "Для полной замены панелей выберите сеанс Luma при входе в систему. В других окружениях часть сочетаний может быть занята."),system_text("Quitting releases the shortcuts and restores the taskbar. Disable Start at sign-in to stop automatic launch after restarting Windows.", "Choose the Luma session at sign-in for a complete desktop. Other environments may reserve some shortcuts.")));
    }
    fn hotkeys(&mut self) {
        let u = self.u;
        let t = |a, b| u.t(a, b);
        self.toggles(&[(
            t(
                system_text("Сочетания с клавишей Windows", "Сочетания с клавишей Super"),
                system_text("Use Windows key shortcuts", "Use Super shortcuts"),
            ),
            Toggle::StartKeys,
            u.s.pref.start_keys,
        )]);
        let rows = [
            (
                t("Приложения", "Launchpad"),
                system_text("Win  /  Ctrl + Esc", "Super / Ctrl + Esc"),
            ),
            (
                u.s.title(Icon::Local(Finder)),
                system_text("Win + E", "Super + E"),
            ),
            (
                t("Системные настройки", "System Settings"),
                system_text("Win + I", "Super + I"),
            ),
            ("Spotlight", system_text("Win + S", "Super + S")),
            (
                t(
                    system_text("Вернуться в Windows", "Завершить Luma"),
                    system_text("Return to Windows", "Quit Luma"),
                ),
                system_text("Ctrl + Alt + Backspace", "Ctrl + Alt + Shift + Esc"),
            ),
        ];
        let b = self.group(rows.len());
        for (i, (label, key)) in rows.into_iter().enumerate() {
            self.action(b, i, label, key, Act::None);
        }
        self.section(t("В окнах Luma", "Inside Luma windows"));
        let rows = [
            (t("Строка меню", "Menu Bar"), "Ctrl + F2"),
            ("Mission Control", "F3"),
            (t("Приложения", "Launchpad"), "F4"),
            (t("Пункт управления", "Control Center"), "Ctrl + J"),
            (t("Закрыть окно", "Close window"), "Alt + F4"),
        ];
        let b = self.group(rows.len());
        for (i, (label, key)) in rows.into_iter().enumerate() {
            self.action(b, i, label, key, Act::None);
        }
        self.toggles(&[(
            t(
                "Дополнительные глобальные сочетания",
                "Extra global shortcuts",
            ),
            Toggle::Global,
            u.s.pref.hotkeys,
        )]);
        self.note(t(
            "Ctrl + Alt + Пробел открывает Spotlight. Ctrl + Alt + D сворачивает окна Luma.",
            "Ctrl + Alt + Space opens Spotlight. Ctrl + Alt + D hides Luma windows.",
        ));
    }
    fn input_devices(&mut self) {
        use crate::settings_db::InputSetting::*;
        let u = self.u;
        let t = |a, b| u.t(a, b);
        for (section, rows) in [
            (
                t("Мышь", "Mouse"),
                [
                    (Pointer, t("Скорость указателя", "Pointer speed")),
                    (Wheel, t("Прокрутка, строк", "Lines per scroll")),
                ],
            ),
            (
                t("Клавиатура", "Keyboard"),
                [
                    (Rate, t("Скорость повтора", "Repeat rate")),
                    (Delay, t("Задержка, мс", "Delay, ms")),
                ],
            ),
        ] {
            self.section(section);
            let b = self.group(2);
            for (i, (k, title)) in rows.into_iter().enumerate() {
                if let Some(current) = u.s.input.get(k) {
                    let (min, max) = k.range();
                    let val = (current.clamp(min, max) - min) as f32 / (max - min) as f32;
                    let label = match k {
                        Wheel if current == u32::MAX => t("Страница", "Page").into(),
                        Delay => ((current + 1) * 250).to_string(),
                        _ => current.to_string(),
                    };
                    self.range(b, i, title, Slide::Input(k), val, &label);
                } else {
                    self.action(b, i, title, t("Недоступно", "Unavailable"), Act::None);
                }
            }
        }
        self.note(t(
            system_text(
                "Изменения действуют во всех программах Windows после отпускания ползунка.",
                "Изменения действуют во всех программах Linux после отпускания ползунка.",
            ),
            system_text(
                "Changes take effect across Windows when you release the slider.",
                "Changes take effect across Linux when you release the slider.",
            ),
        ));
        let b = self.group(4);
        self.action(
            b,
            0,
            t("Указатель мыши", "Mouse pointer"),
            "",
            Act::Open("ms-settings:easeofaccess-mousepointer"),
        );
        self.action(
            b,
            1,
            t("Сенсорная панель", "Touchpad"),
            "",
            Act::Open("ms-settings:devices-touchpad"),
        );
        self.action(
            b,
            2,
            t("Раскладки и язык", "Language & input"),
            "",
            Act::Open("ms-settings:regionlanguage"),
        );
        self.action(
            b,
            3,
            t("Сочетания клавиш", "Keyboard shortcuts"),
            "",
            Act::Page(Page::Keyboard),
        );
    }
    fn system(&mut self) {
        use crate::settings_db::{GROUPS, group};
        let u = self.u;
        let s = u.s;
        let count = s.catalog.items.len();
        let b = self.take(66., 15.);
        u.card(b);
        u.badge(b.sub(15., 13., 40., 40.), "\u{e713}", rgb(0x666c7a));
        u.c.strong(
            u.t("Поиск по настройкам компьютера", "Search computer settings"),
            b.sub(69., 9., b.w - 85., 24.),
            15.,
            u.p.ink,
        );
        let sub = if count > 0 {
            format!(
                "{} {}   ·   {} {}",
                s.catalog.pages.len(),
                u.t("страниц", "pages"),
                count,
                u.t(
                    system_text("подсказок Windows", "подсказок Linux"),
                    system_text("Windows search entries", "Linux search entries")
                )
            )
        } else {
            u.t(
                "Используйте поиск слева",
                "Use the search field on the left",
            )
            .to_owned()
        };
        u.c.txt(&sub, b.sub(69., 32., b.w - 85., 24.), 13., u.p.sub);
        u.region(b, Act::Field(Field::Prefs));
        let mut i = 0;
        while i < GROUPS {
            let cols = if self.w >= 480. { 2 } else { 1 };
            let row = self.take(65., 10.);
            for col in 0..cols {
                if i >= GROUPS {
                    break;
                }
                let w = (row.w + 10.) / cols as f32 - 10.;
                let tile = row.sub((w + 10.) * col as f32, 0., w, row.h);
                let (name, sym, color) = group(i, s.en());
                let act = Act::Page(Page::Section(i));
                u.card(tile);
                if u.over(tile, act) {
                    u.c.round(tile.inset(1.), 12., u.p.hover);
                }
                u.badge(tile.sub(12., 15., 35., 35.), sym, rgb(color));
                u.c.label(
                    name,
                    tile.sub(59., 0., tile.w - 83., tile.h),
                    13.65,
                    Medium,
                    u.p.ink,
                    Start,
                );
                u.c.sym(
                    "\u{e76c}",
                    tile.sub(tile.w - 24., 0., 17., tile.h),
                    11.,
                    u.p.faint,
                );
                u.region(tile, act);
                i += 1;
            }
        }
        let b = self.group(1);
        self.action(
            b,
            0,
            u.t(
                system_text(
                    "Открыть штатные параметры Windows",
                    "Открыть штатные параметры Linux",
                ),
                system_text("Open Windows Settings", "Open Linux Settings"),
            ),
            "",
            Act::Open("ms-settings:"),
        );
        self.note(u.t(
            system_text(
                "Доступность отдельных страниц зависит от устройства и версии Windows.",
                "Для некоторых разделов нужен диспетчер настроек вашего окружения.",
            ),
            system_text(
                "Some pages depend on your hardware and Windows edition.",
                "Some pages require your desktop's settings manager.",
            ),
        ));
    }
    fn category(&mut self, section: usize) {
        let u = self.u;
        let s = u.s;
        let b = self.group(1);
        self.action(
            b,
            0,
            u.t("Все разделы", "All categories"),
            "",
            Act::Page(Page::System),
        );
        if section == 0 {
            let b = self.group(2);
            self.action(
                b,
                0,
                u.t("Дисплеи и масштаб Luma", "Displays and Luma scale"),
                "",
                Act::Page(Page::Display),
            );
            self.range(
                b,
                1,
                u.t("Громкость", "Volume"),
                Slide::Volume,
                s.status.sound,
                &format!("{}%", (s.status.sound * 100.).round()),
            );
        } else if section == 1 {
            let b = self.group(1);
            self.action(
                b,
                0,
                u.t("Скорость мыши и клавиш", "Mouse & keyboard speed"),
                "",
                Act::Page(Page::Input),
            );
        } else if section == 3 {
            let b = self.group(2);
            self.action(
                b,
                0,
                u.t("Оформление Luma", "Luma appearance"),
                "",
                Act::Page(Page::Appearance),
            );
            self.action(
                b,
                1,
                u.t("Рабочий стол и Dock", "Desktop & Dock"),
                "",
                Act::Page(Page::Dock),
            );
        }
        let pages = s
            .catalog
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.section == section)
            .collect::<Vec<_>>();
        for chunk in pages.chunks(9) {
            let b = self.group(chunk.len());
            for (i, &(idx, page)) in chunk.iter().enumerate() {
                if b.y + i as f32 * 46. > s.screen.h {
                    continue;
                }
                self.action(b, i, page.name(s.en()), "", Act::Page(Page::Detail(idx)));
            }
        }
    }
    fn detail(&mut self, idx: usize) {
        let u = self.u;
        let s = u.s;
        let Some(page) = s.catalog.pages.get(idx) else {
            return;
        };
        let (name, sym, col) = crate::settings_db::group(page.section, s.en());
        let b = self.take(72., 12.);
        u.card(b);
        u.badge(b.sub(15., 14., 44., 44.), sym, rgb(col));
        u.c.strong(
            page.name(s.en()),
            b.sub(73., 10., b.w - 82., 27.),
            16.,
            u.p.ink,
        );
        u.c.txt(name, b.sub(73., 37., b.w - 82., 22.), 13., u.p.sub);
        if let Some(pg) = match page.id {
            "sound" | "sound-defaultoutputproperties" => Some(Page::Sound),
            "mousetouchpad" | "devices-keyboard" | "keyboard-advanced" | "typing" => {
                Some(Page::Input)
            }
            "display" => Some(Page::Display),
            "personalization-background" => Some(Page::Wallpaper),
            "taskbar" => Some(Page::Dock),
            "personalization-colors" => Some(Page::Appearance),
            _ => None,
        } {
            let b = self.group(1);
            self.action(b, 0, pg.info(s.en()).0, "Luma", Act::Page(pg));
        }
        let b = self.group(1);
        self.action(
            b,
            0,
            u.t(
                system_text("Открыть страницу в Windows", "Открыть страницу в Linux"),
                system_text("Open page in Windows", "Open page in Linux"),
            ),
            "↗",
            Act::WindowsPage(idx),
        );
        let items = s
            .catalog
            .items
            .iter()
            .filter(|it| it.page == idx)
            .collect::<Vec<_>>();
        if !items.is_empty() {
            self.section(u.t("На этой странице", "On this page"));
        }
        for chunk in items.chunks(8) {
            let b = self.group(chunk.len());
            for (i, it) in chunk.iter().enumerate() {
                if b.y + 46. * i as f32 <= s.screen.h {
                    self.action(b, i, &it.title, "↗", Act::WindowsPage(idx));
                }
            }
        }
        self.note(u.t(
            system_text(
                "Windows может скрывать параметры, которые недоступны для этого устройства.",
                "Доступные параметры зависят от окружения рабочего стола.",
            ),
            system_text(
                "Windows may hide settings unavailable on this device.",
                "Available settings depend on the current desktop environment.",
            ),
        ));
    }
    fn system_search(&mut self, q: &str) {
        let u = self.u;
        let s = u.s;
        let results = s.catalog.search(q);
        if results.is_empty() {
            self.note(u.t(
                system_text(
                    "Совпадений в Windows нет. Проверьте разделы Luma слева.",
                    "Совпадений в Linux нет. Проверьте разделы Luma слева.",
                ),
                system_text(
                    "No Windows matches. Check the Luma sections on the left.",
                    "No Linux matches. Check the Luma sections on the left.",
                ),
            ));
            return;
        }
        for r in results {
            let b = self.take(60., 8.);
            if b.bot() < 44. || b.y > s.screen.h {
                continue;
            }
            let page = &s.catalog.pages[r.page];
            let (name, sym, color) = crate::settings_db::group(page.section, s.en());
            let (title, subtitle) = if let Some(i) = r.entry {
                (s.catalog.items[i].title.as_str(), page.name(s.en()))
            } else {
                (page.name(s.en()), name)
            };
            let act = Act::Page(Page::Detail(r.page));
            u.card(b);
            if u.over(b, act) {
                u.c.round(b.inset(1.), 11., u.p.hover);
            }
            u.badge(b.sub(13., 13., 34., 34.), sym, rgb(color));
            u.c.label(
                title,
                b.sub(61., 7., b.w - 97., 25.),
                14.,
                Medium,
                u.p.ink,
                Start,
            );
            u.c.txt(subtitle, b.sub(61., 30., b.w - 97., 21.), 12.5, u.p.sub);
            u.c.sym("\u{e76c}", b.sub(b.w - 29., 0., 22., b.h), 12., u.p.faint);
            u.region(b, act);
        }
    }
}

impl Rows<'_, '_> {
    fn live_wallpaper(&mut self) {
        let u = self.u;
        let p = &u.p;
        let c = u.c;
        let t = |a, b| u.t(a, b);
        let s = u.s;
        let f = &s.pref;
        let names = [
            t("Шёлк", "Silk"),
            t("Сумерки", "Dusk"),
            t("Залив", "Cove"),
            t("Закат", "Sunset"),
            t("Графит", "Graphite"),
        ];
        let b = self.take(154., 14.);
        u.card(b);
        let w = (b.w * 0.37).clamp(117., 228.);
        let poster = b.sub(16., 17., w, 120.);
        c.round(poster, 12., rgb(0x141419));
        c.mask(poster, 12., 1.);
        match f.wallpaper_fit {
            1 => c.fit(&u.art.wall, poster),
            2 => c.bitmap(&u.art.wall, poster, None, 1.),
            _ => c.cover(&u.art.wall, poster, 0., 1.),
        };
        c.unmask();
        c.rim(poster, 12., p.line, 1.);
        let x = w + 34.;
        let text_w = b.w - x - 12.;
        let path = std::path::Path::new(&f.picture);
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = if s.wall_pending {
            t("Открываю файл…", "Opening…")
        } else if f.wall == 5 {
            &file_name
        } else {
            names[f.wall]
        };
        let animated = s.wall_meta.is_some_and(|meta| meta.3);
        let info = if let Some((engine, w, h, _)) = s.wall_meta {
            format!("{w} × {h}  ·  {engine}")
        } else {
            t("На всех экранах", "All displays").to_string()
        };
        c.strong(name, b.sub(x, 18., text_w, 27.), 16.5, p.ink);
        c.txt(&info, b.sub(x, 45., text_w, 21.), 12.8, p.sub);
        let status = if animated {
            if f.pause_wallpaper {
                t("На паузе", "Paused")
            } else if s.paused_automatically {
                t("Автопауза", "Auto-paused")
            } else {
                t("Повтор без звука", "Looping · muted")
            }
        } else {
            t("Изображение", "Still image")
        };
        c.txt(status, b.sub(x, 65., text_w, 22.), 12.8, p.sub);
        let action = b.sub(
            x,
            97.,
            (text_w - if animated { 46. } else { 5. }).min(196.),
            34.,
        );
        u.button(
            action,
            t("Выбрать файл…", "Choose file…"),
            Act::Picture,
            true,
        );
        if animated {
            u.tool(
                b.sub(x + action.w + 7., 98., 32., 32.),
                if f.pause_wallpaper {
                    "\u{e768}"
                } else {
                    "\u{e769}"
                },
                Act::Toggle(Toggle::WallpaperPause),
                false,
            );
        }
        self.note(t("Перетащите сюда фотографию, GIF или видео. Подойдут MP4, MOV, MKV, WebM, AVI и другие форматы с доступным кодеком.","Drop a photo, GIF or movie here. MP4, MOV, MKV, WebM, AVI and other formats depend on installed codecs."));
        let b = self.take(40., 12.);
        u.segment(
            b,
            &[
                (t("Заполнить", "Fill"), Act::Fit(0)),
                (t("Вписать", "Fit"), Act::Fit(1)),
                (t("Растянуть", "Stretch"), Act::Fit(2)),
            ],
            f.wallpaper_fit as usize,
        );
        if animated {
            self.section(t("Анимация", "Playback"));
            let b = self.group(1);
            c.txt(
                t("Кадров в секунду", "Frame limit"),
                b.sub(14., 0., b.w * 0.41, b.h),
                14.,
                p.ink,
            );
            let selected = [15, 24, 30, 60]
                .iter()
                .position(|v| *v == f.wallpaper_fps)
                .unwrap_or(2);
            u.segment(
                b.sub(b.w * 0.44, 8., b.w * 0.56 - 14., 34.),
                &[
                    ("15", Act::FrameRate(15)),
                    ("24", Act::FrameRate(24)),
                    ("30", Act::FrameRate(30)),
                    ("60", Act::FrameRate(60)),
                ],
                selected,
            );
            self.toggles(&[
                (
                    t("Приостановить при работе от батареи", "Pause on battery"),
                    Toggle::WallpaperPower,
                    f.battery_saver,
                ),
                (
                    t(
                        "Остановить, когда рабочий стол закрыт",
                        "Pause when desktop is covered",
                    ),
                    Toggle::WallpaperCovered,
                    f.pause_covered,
                ),
            ]);
        }
        self.section(t("Коллекция", "Collection"));
        let step = (self.w - 24.) / 3.;
        for (i, name) in names.into_iter().enumerate() {
            let b = r(
                self.x + (i % 3) as f32 * (step + 12.),
                self.y + (i / 3) as f32 * (step * 0.56 + 39.),
                step,
                step * 0.56,
            );
            c.cover(&u.art.samples[i], b, 12., 1.);
            c.rim(
                b.inset(-2.4),
                14.,
                if i == f.wall { p.tint } else { p.line },
                if i == f.wall { 3. } else { 0.6 },
            );
            c.ctr(name, b.row(b.h + 2., 30.), 13., p.sub);
            u.region(b, Act::Wall(i));
        }
        let b = r(
            self.x + 2. * (step + 12.),
            self.y + step * 0.56 + 39.,
            step,
            step * 0.56,
        );
        c.round(b, 12., p.hover);
        c.sym("\u{e710}", b, 27., p.tint);
        c.ctr(t("Свои обои", "Custom"), b.row(b.h + 2., 30.), 13., p.sub);
        u.region(b, Act::Picture);
        self.y += 2. * (step * 0.56 + 39.);
        if !f.recent_wallpapers.is_empty() {
            self.section(t("Недавние", "Recent"));
            let b = self.group(f.recent_wallpapers.len());
            for (i, path) in f.recent_wallpapers.iter().enumerate() {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let ext = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_uppercase();
                self.action(b, i, &name, &ext, Act::RecentWall(i));
            }
        }
        self.note(t(
            "Файл остаётся на месте. При следующем входе Luma откроет его по сохранённому пути.",
            "The original file stays in its folder. Luma reopens the saved path when you sign in.",
        ));
    }
}
