use super::*;
use FilesCmd as F;
impl Ui<'_> {
    pub(super) fn file_icon(&self, f: &File, b: Rect) {
        let c = self.c;
        let texture = self.art.texture(c, &f.id());
        if f.kind == Kind::Dir && texture.is_none() {
            self.folder_icon(b, false);
            return;
        }
        if let Some(texture) = texture.as_ref() {
            let image = &texture.bitmap;
            if f.kind == Kind::Image && !texture.transparent {
                let size = bitmap_size(image);
                let ratio = (b.w / size.width).min(b.h / size.height);
                let v = b.centered(size.width * ratio, size.height * ratio);
                c.shadow(v, 3., 4., 1., 0.16);
                c.round(v.inset(-1.6), 3., WHITE);
                c.bitmap(image, v, None, 1.);
            } else {
                c.fit(image, b)
            }
            return;
        }
        if f.kind == Kind::Audio {
            self.app_icon(Icon::Local(Music), b);
            return;
        }
        if f.kind == Kind::Movie {
            self.app_icon(Icon::Local(Videos), b);
            return;
        }
        let d = b.w;
        let z = b.pad(d * 0.115, 0.);
        c.shadow(z, d * 0.095, 3., 1., 0.13);
        c.gradient(z, d * 0.095, WHITE, rgb(0xe8ebef));
        c.rim(z, d * 0.095, BLACK.a(0.14), 0.75);
        let (ico, color) = match f.kind {
            Kind::Archive => ("\u{e862}", 0xae8850),
            Kind::Image => ("\u{eb9f}", 0x147fe7),
            Kind::AppFile => ("\u{e71d}", 0x2d8eee),
            Kind::Pdf => ("\u{ea90}", 0xe73433),
            Kind::Text => ("\u{e8a5}", 0x8b96a3),
            _ => ("\u{e7c3}", 0x7b8899),
        };
        c.sym(ico, z.row(0.03 * d, 0.67 * d), d * 0.445, rgb(color));
        let ext = f.ext();
        if ext.len() <= 5 && d > 24. {
            c.ctr(&ext, z.row(d * 0.65, d * 0.27), d * 0.16, rgb(color));
        }
    }
    pub(super) fn desktop_files(&self) {
        let s = self.s;
        let c = self.c;
        for (i, f) in s.desktop.entries.iter().enumerate() {
            let Some(b) = s.desktop_rect(i) else { continue };
            let act = Act::File(F::Desk(i));
            let selected = s.desktop.selected_at(i);
            if selected || self.over(b, act) {
                c.round(b, 12., WHITE.a(if selected { 0.33 } else { 0.14 }));
            }
            let st = &s.pref.style;
            let d = (b.h * 0.58).min(b.w * 0.72) * st.icon_scale;
            let icon = if st.labels { b.row(3., d) } else { b };
            self.file_icon(f, icon.sq(d * s.icon_zoom(i)));
            if st.labels {
                let name = b.row(d + 4., (b.h - d - 5.).max(1.));
                let label = f.desktop_label();
                let font = (b.h * 0.17).clamp(8., 13.);
                if selected {
                    c.round(name, 6., self.p.tint);
                } else if st.label_plate {
                    let plate = name.centered(
                        (c.width(label, font, Normal) + 14.).min(b.w),
                        name.h.min(font + 8.),
                    );
                    c.round(plate, 8., BLACK.a(0.43));
                    c.rim(plate, 8., WHITE.a(0.20), 0.8);
                }
                c.ctr(label, name.shift(0., 1.), font, BLACK.a(0.62));
                c.ctr(label, name, font, WHITE);
            }
            self.region(b, act);
        }
    }
    pub(super) fn finder(&self, b: Rect) {
        let c = self.c;
        let s = self.s;
        let p = &self.p;
        let f = &s.finder;
        let sw = sidebar(Finder, b);
        let side = b.sub(0., 58., sw, b.h - 65.);
        let mut y = side.y - s.offset(Scroll::About);
        self.clipped(side, || {
            let places = s.folders.len();
            let quick = places + s.pref.pinned_dirs.len();
            let builtins = places.min(7);
            // Keep indices stable for keyboard navigation and Spotlight while
            // placing Quick access just under Favorites, before disks.
            for i in (0..builtins)
                .chain(quick..s.folder_count())
                .chain(builtins..quick)
            {
                if i == 0 || i == 7 || i == places || i == quick {
                    if i != 0 {
                        y += 12.;
                    }
                    let msg = if i == 0 {
                        self.t("Избранное", "Favorites")
                    } else if i == quick {
                        self.t("Быстрый доступ", "Quick access")
                    } else if i == 7 && i < places {
                        self.t("Места", "Locations")
                    } else {
                        self.t("Закреплено", "Pinned")
                    };
                    c.strong(msg, r(side.x + 20., y, sw - 24., 25.), 12., p.sub);
                    y += 26.;
                }
                let name = s.folder_label(i);
                let target = s.folder_at(i);
                let selected = target == Some(&f.path);
                let act = Act::File(F::Sidebar(i));
                let z = r(side.x + 10., y, sw - 20., 33.);
                if selected || self.over(z, act) {
                    c.round(z, 10., if selected { p.selected } else { p.hover });
                }
                let ico = [
                    "\u{e80f}", "\u{e7f4}", "\u{e8a5}", "\u{e896}", "\u{eb9f}", "\u{e8d6}",
                    "\u{e714}",
                ]
                .get(i)
                .copied()
                .unwrap_or(if i < s.folders.len() {
                    "\u{eda2}"
                } else {
                    "\u{e8b7}"
                });
                c.sym(ico, z.sub(7., 0., 24., z.h), 16.5, p.tint);
                c.label(
                    &name,
                    z.sub(39., 0., z.w - 46., z.h),
                    14.,
                    if selected { Medium } else { Normal },
                    p.ink,
                    Start,
                );
                self.region(z, act);
                y += 34.;
            }
            y += 11.;
            let apps = r(side.x + 11., y, sw - 22., 34.);
            if self.over(apps, Act::Panel(Panel::Launchpad)) {
                c.round(apps, 10., p.hover);
            }
            c.sym("\u{e71d}", apps.sub(7., 0., 24., 34.), 17., p.tint);
            c.txt(
                Apps.title(s.en()),
                apps.sub(39., 0., apps.w - 46., 34.),
                14.,
                p.ink,
            );
            self.region(apps, Act::Panel(Panel::Launchpad));
            y += 39.;
        });
        self.scrollable(side, Scroll::About, y - side.y + s.offset(Scroll::About));
        let pane = b.sub(sw, 0., b.w - sw, b.h);
        let title = s
            .folders
            .iter()
            .position(|p| p == &f.path)
            .map(|j| s.folder_label(j))
            .unwrap_or_else(|| {
                f.path
                    .file_name()
                    .unwrap_or(f.path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            });
        let nav = pane.sub(14., 13., 96., 34.);
        self.pill(nav);
        for (i, (ico, act, ok)) in [
            ("\u{e76b}", F::Back, !f.back.is_empty()),
            ("\u{e76c}", F::Forward, !f.forward.is_empty()),
            ("\u{e74a}", F::Up, f.path.parent().is_some()),
        ]
        .into_iter()
        .enumerate()
        {
            let z = nav.sub(i as f32 * 32., 0., 32., 34.);
            if ok {
                self.tool(z, ico, Act::File(act), false)
            } else {
                c.sym(ico, z, 14., p.faint)
            }
        }
        if s.work.editor.focus == Some(Field::Address) {
            self.field(
                pane.sub(121., 13., pane.w - 139., 35.),
                Field::Address,
                self.t("Путь к папке", "Folder path"),
                false,
            );
        } else {
            let search = (pane.w * 0.22).clamp(102., 203.);
            let icons = if pane.w < 550. { 3 } else { 5 };
            let group = pane.sub(
                pane.w - search - 25. - icons as f32 * 32.,
                13.,
                icons as f32 * 32.,
                34.,
            );
            self.pill(group);
            self.heading(pane.sub(123., 0., group.x - pane.x - 131., 60.), &title);
            for (i, (ico, act, sel)) in [
                ("\u{e80a}", Act::File(F::Grid(true)), !s.pref.list_view),
                ("\u{e8fd}", Act::File(F::Grid(false)), s.pref.list_view),
                ("\u{e8cb}", Act::Panel(Panel::Menu(Menu::Sort)), false),
                ("\u{e8f4}", Act::File(F::New), false),
                ("\u{e734}", Act::File(F::Pin), s.folder_pinned(&f.path)),
            ]
            .into_iter()
            .take(icons)
            .enumerate()
            {
                self.tool(group.sub(32. * i as f32, 1., 32., 32.), ico, act, sel);
            }
            self.field(
                pane.sub(pane.w - search - 14., 13., search, 34.),
                Field::Finder,
                self.t("Поиск", "Search"),
                true,
            );
        }
        let top = if s.shell {
            let bar = pane.sub(10., 60., pane.w - 20., 34.);
            let new_tab = bar.sub(bar.w - 32., 1., 32., 32.);
            self.tool(new_tab, "\u{e710}", Act::File(F::AddTab), false);
            let slots = ((bar.w - 40.) / 111.).floor().max(1.) as usize;
            let count = s.tab_count();
            let first = s
                .browser
                .active
                .saturating_sub(slots - 1)
                .min(count.saturating_sub(slots));
            let visible = slots.min(count);
            let width = (bar.w - 38.) / visible as f32;
            for i in first..first + visible {
                let Some(tab) = s.tab(i) else { continue };
                let cell = bar.sub(width * (i - first) as f32, 1., width - 3., 31.);
                let active = s.browser.active == i;
                let act = Act::File(F::SwitchTab(i));
                let name = tab
                    .path
                    .file_name()
                    .unwrap_or(tab.path.as_os_str())
                    .to_string_lossy();
                c.round(
                    cell,
                    9.,
                    if active {
                        p.selected
                    } else if self.over(cell, act) {
                        p.hover
                    } else {
                        p.ink.a(0.035)
                    },
                );
                self.region(cell, act);
                c.sym("\u{e8b7}", cell.sub(7., 0., 20., 31.), 14., p.tint);
                c.txt(&name, cell.sub(31., 0., cell.w - 59., 31.), 12.8, p.ink);
                if count > 1 {
                    self.tool(
                        cell.sub(cell.w - 26., 4., 23., 23.),
                        "\u{e711}",
                        Act::File(F::CloseTab(i)),
                        false,
                    );
                }
            }
            98.
        } else {
            61.
        };
        let view = pane.sub(0., top, pane.w, pane.h - top - 39.);
        if s.shell {
            self.region(view, Act::File(F::ClearSelection));
        }
        self.folder_view(view, f, false);
        let foot = pane.sub(0., pane.h - 39., pane.w, 39.);
        c.rect(foot.row(0., 0.8), p.line);
        c.sym("\u{e8b7}", foot.sub(13., 0., 23., 39.), 14., p.tint);
        let count = if f.selected_set.len() > 1 {
            format!("{} / {}", f.selected_set.len(), f.entries.len())
        } else {
            format!("{} {}", f.entries.len(), self.t("объектов", "items"))
        };
        let addr = foot.sub(43., 0., foot.w - 184., 39.);
        self.region(addr, Act::File(F::Address));
        c.txt(&f.path.to_string_lossy(), addr, 12.5, p.sub);
        c.right(&count, foot.sub(foot.w - 139., 0., 93., 39.), 12.5, p.sub);
        self.tool(
            foot.sub(foot.w - 43., 4., 30., 30.),
            "\u{e8a7}",
            Act::File(F::Explorer),
            false,
        );
    }
    fn folder_view(&self, view: Rect, f: &Folder, library: bool) {
        let c = self.c;
        let s = self.s;
        let p = &self.p;
        let entries = f.visible();
        let list = s.pref.list_view && !library;
        let scroll = if library {
            Scroll::Library
        } else {
            Scroll::Finder
        };
        let off = s.offset(scroll);
        if entries.is_empty() {
            let (ico, msg) = if f.loading {
                ("\u{e895}", self.t("Загрузка…", "Loading…"))
            } else if f.error {
                (
                    "\u{e72e}",
                    self.t("Не удалось открыть папку", "Unable to open folder"),
                )
            } else if !f.filter.is_empty() {
                ("\u{e721}", self.t("Ничего не найдено", "No results"))
            } else {
                (
                    "\u{e8b7}",
                    self.t("Здесь пока пусто", "This folder is empty"),
                )
            };
            self.no_results(view, ico, msg);
            self.scrollable(view, scroll, 0.);
            return;
        }
        let cols = if list {
            1
        } else {
            (view.w / if library { 154. } else { 116. }).floor().max(1.) as usize
        };
        let width = (view.w - 18.) / cols as f32;
        let h = if list {
            34.
        } else if library {
            160.
        } else {
            112.
        };
        let body = if list {
            let head = view.row(0., 28.);
            c.rect(head, p.inset);
            c.strong(
                self.t("Имя", "Name"),
                head.sub(25., 0., head.w - 172., 28.),
                12.5,
                p.sub,
            );
            c.right(
                self.t("Размер", "Size"),
                head.sub(head.w - 147., 0., 118., 28.),
                12.5,
                p.sub,
            );
            self.region(head, Act::File(F::Sort(Sort::Name)));
            self.region(
                head.sub(head.w - 150., 0., 150., 28.),
                Act::File(F::Sort(Sort::Size)),
            );
            view.sub(0., 28., view.w, view.h - 28.)
        } else {
            view
        };
        let total = entries.len().div_ceil(cols) as f32 * h + 15.;
        let start = (off / h).floor() as usize * cols;
        self.clipped(body, || {
            for (pos, &idx) in entries
                .iter()
                .enumerate()
                .skip(start)
                .take((body.h / h + 2.) as usize * cols)
            {
                let z = r(
                    body.x + 9. + (pos % cols) as f32 * width,
                    body.y + 6. + (pos / cols) as f32 * h - off,
                    width,
                    h,
                );
                let file = &f.entries[idx];
                let selected = f.selected_at(idx);
                let act = Act::File(if library {
                    F::Library(idx)
                } else {
                    F::Item(idx)
                });
                if list {
                    if selected || self.over(z, act) || pos % 2 == 1 {
                        c.round(
                            z,
                            7.,
                            if selected {
                                p.tint
                            } else if self.over(z, act) {
                                p.hover
                            } else {
                                p.ink.a(0.032)
                            },
                        );
                    }
                    self.file_icon(file, z.sub(10., 6., 22., 22.));
                    c.txt(
                        &file.name,
                        z.sub(42., 0., z.w - 191., z.h),
                        14.,
                        if selected { WHITE } else { p.ink },
                    );
                    c.right(
                        &file.desc(s.en()),
                        z.sub(z.w - 152., 0., 135., z.h),
                        12.,
                        if selected { WHITE.a(0.8) } else { p.sub },
                    );
                } else {
                    let thumb = z.row(4., z.h - 37.).sq(if library {
                        (width - 25.).min(113.)
                    } else {
                        61.
                    });
                    if selected || self.over(z, act) {
                        c.round(
                            thumb.inset(-6.),
                            13.,
                            if selected { p.selected } else { p.hover },
                        );
                    }
                    self.file_icon(file, thumb);
                    let tag = z.row(z.h - 29., 23.).pad(5., 0.);
                    if selected {
                        c.round(tag, 6., p.tint);
                    }
                    c.label(
                        &file.name,
                        tag.pad(2., 0.),
                        13.,
                        Normal,
                        if selected { WHITE } else { p.ink },
                        Center,
                    );
                }
                self.region(z, act);
            }
        });
        self.scrollable(body, scroll, total);
    }
    pub(super) fn stack(&self) {
        let s = self.s;
        let p = &self.p;
        let c = self.c;
        let f = &s.downloads;
        let h = if f.entries.is_empty() {
            232.
        } else {
            (f.entries.len().min(8) as f32 * 49. + 115.).min(s.screen.h - 120.)
        };
        let b = r(s.anchor.cx() - 190., s.anchor.y - h - 9., 380., h).keep_in(s.screen.inset(11.));
        self.panel(b, 25.);
        self.heading(b.sub(22., 4., 290., 48.), Downloads.title(s.en()));
        self.tool(
            b.sub(b.w - 49., 11., 31., 31.),
            "\u{e72c}",
            Act::File(F::Refresh),
            false,
        );
        let body = b.sub(10., 51., 360., h - 112.);
        self.clipped(body, || {
            if f.entries.is_empty() {
                self.no_results(
                    body,
                    "\u{e896}",
                    if f.loading {
                        self.t("Загрузка…", "Loading…")
                    } else {
                        self.t("Загрузок нет", "No downloads")
                    },
                );
            }
            let off = s.offset(Scroll::Stack);
            for (i, file) in f
                .entries
                .iter()
                .enumerate()
                .skip((off / 49.) as usize)
                .take(10)
            {
                let z = body.row(i as f32 * 49. - off, 49.);
                let act = Act::File(F::Stack(i));
                if self.over(z, act) {
                    c.round(z, 10., p.hover);
                }
                self.file_icon(file, z.sub(10., 8., 33., 33.));
                c.strong(&file.name, z.sub(56., 3., 280., 23.), 14., p.ink);
                c.txt(&file.desc(s.en()), z.sub(56., 24., 278., 21.), 12., p.sub);
                self.region(z, act);
            }
        });
        self.scrollable(body, Scroll::Stack, f.entries.len() as f32 * 49.);
        self.button(
            b.sub(16., h - 48., 348., 33.),
            self.t("Открыть в Finder", "Open in Finder"),
            Act::File(F::RevealDownloads),
            false,
        );
    }
    pub(super) fn preview(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let Some(file) = &s.work.quick else { return };
        self.heading(b.sub(100., 0., b.w - 268., 57.), &file.name);
        self.button(
            b.sub(b.w - 146., 13., 128., 32.),
            self.t("Открыть…", "Open…"),
            Act::CopyPreview,
            false,
        );
        let view = b.sub(10., 58., b.w - 20., b.h - 104.);
        c.round(view, 15., p.inset);
        if let Some((key, img)) = &self.art.photo
            && key == &file.id()
        {
            c.fit(img, view.inset(8.));
        } else if !s.work.preview.is_empty() {
            let txt = c.run(&s.work.preview, 14., Mono, view.w - 36., true);
            self.clipped(view.inset(6.), || {
                c.place(
                    &txt,
                    pt(view.x + 17., view.y + 14. - s.offset(Scroll::Preview)),
                    p.ink,
                )
            });
            self.scrollable(view, Scroll::Preview, txt.height + 29.);
        } else {
            self.file_icon(file, view.sq(108.).shift(0., -28.));
            c.ctr(&file.name, view.row(view.h / 2. + 43., 29.), 18., p.ink);
            c.ctr(
                &file.desc(s.en()),
                view.row(view.h / 2. + 73., 25.),
                14.,
                p.sub,
            );
        }
        c.txt(
            &file.path.to_string_lossy(),
            b.sub(23., b.h - 45., b.w - 47., 40.),
            13.,
            p.sub,
        );
    }
    pub(super) fn media(&self, b: Rect, a: App) {
        let s = self.s;
        let p = &self.p;
        let c = self.c;
        let f = &s.library;
        self.app_icon(Icon::Local(a), b.sub(98., 13., 33., 33.));
        self.heading(b.sub(144., 0., b.w - 401., 59.), a.title(s.en()));
        self.field(
            b.sub(b.w - 220., 12., 200., 35.),
            Field::Library,
            self.t("Поиск", "Search"),
            true,
        );
        let band = b.sub(16., 61., b.w - 32., 45.);
        self.tool(
            band.sub(3., 5., 34., 34.),
            "\u{e76b}",
            Act::File(F::Back),
            false,
        );
        self.tool(
            band.sub(37., 5., 34., 34.),
            "\u{e74a}",
            Act::File(F::Up),
            false,
        );
        c.txt(
            &f.path.to_string_lossy(),
            band.sub(82., 0., band.w - 245., 45.),
            14.,
            p.sub,
        );
        self.button(
            band.sub(band.w - 152., 5., 151., 33.),
            self.t(
                system_text("В Проводнике", "В файловом менеджере"),
                system_text("Show in Explorer", "Show in file manager"),
            ),
            Act::File(F::Explorer),
            false,
        );
        let extra = if a == Music {
            let z = b.sub(20., b.h - 83., b.w - 40., 69.);
            self.card(z);
            self.player(z);
            82.
        } else {
            0.
        };
        self.folder_view(b.sub(7., 110., b.w - 14., b.h - 122. - extra), f, true);
    }
}
