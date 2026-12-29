use super::*;

impl Ui<'_> {
    fn backdrop(&self) {
        let c = self.c;
        let s = self.s;
        let p = if s.demo || !s.pref.motion {
            1.
        } else {
            ease(s.panel_since.elapsed().as_secs_f32() / 0.23)
        };
        if self.live_glass(Surface::Search) {
            let transmission = if s.pref.style.contrast { 0.08 } else { 0.29 };
            c.rect(
                s.screen,
                rgb(0x11101f).a((1. - transmission * s.pref.glass) * p),
            );
        } else {
            c.cover(&self.art.frost, s.screen, 0., 0.94 * p);
            c.rect(s.screen, rgb(0x11101f).a(0.34 * p));
        }
        self.region(s.screen, Act::Dismiss);
    }
    pub(super) fn launchpad(&self) {
        let s = self.s;
        let c = self.c;
        let t = |a, b| self.t(a, b);
        self.backdrop();
        let q = &s.search;
        let icons = s.apps();
        let area = s.work_area();
        let top = (s.screen.h * 0.063).clamp(20., 76.);
        let head = r(area.cx() - 193., top, 386., 42.);
        if !self.liquid(Surface::Search, s.screen, head, 21., true) {
            c.round(head, 21., BLACK.a(0.23));
        }
        c.rim(head, 21., WHITE.a(0.28), 1.);
        c.sym(
            "\u{e721}",
            head.sub(11., 0., 30., head.h),
            16.,
            WHITE.a(0.88),
        );
        self.edit_text(
            head.sub(45., 0., head.w - 80., head.h),
            Field::Query,
            t("Поиск приложений", "Search applications"),
            16.,
            Normal,
            WHITE,
        );
        self.region(head, Act::Field(Field::Query));
        if q.text.is_empty() {
            c.round(head.sub(head.w - 47., 10., 36., 22.), 6., WHITE.a(0.13));
            c.ctr(
                "F4",
                head.sub(head.w - 47., 10., 36., 22.),
                12.,
                WHITE.a(0.85),
            );
        } else {
            let x = head.sub(head.w - 37., 1., 33., 40.);
            c.sym("\u{e711}", x, 14., WHITE);
            self.region(x, Act::Clear(Field::Query));
        }
        let tabs = head.row(52., 30.).centered(358., 30.);
        if self.material(Surface::Search).is_some() {
            c.round(tabs, 15., BLACK.a(0.15));
            self.glass_control(tabs, 15.);
        }
        let labels = [
            t("Все", "All"),
            "Luma",
            system_text("Windows", "Linux"),
            t("В Dock", "In Dock"),
        ];
        for (i, name) in labels.into_iter().enumerate() {
            let b = tabs.sub(i as f32 * 89.5, 0., 89.5, 30.);
            let act = Act::Category(i as u8);
            if q.category == i as u8 || self.over(b, act) {
                c.round(
                    b,
                    16.,
                    WHITE.a(if q.category == i as u8 { 0.25 } else { 0.11 }),
                );
            }
            c.ctr(name, b, 13.7, WHITE);
            self.region(b, act);
        }
        let cols = q.cols;
        let rows = q.capacity / cols;
        let grid = r(
            area.x + 10.,
            tabs.bot() + 14.,
            area.w - 20.,
            (area.bot() - tabs.bot() - 58.).max(182.),
        );
        let cell_w = (grid.w / cols as f32).min(162.);
        let cell_h = (grid.h / rows as f32).min(154.);
        let gx = grid.cx() - cell_w * cols as f32 / 2.;
        let location = if s.fx(0) {
            s.plugins.page
        } else {
            q.page as f32
        };
        let scale = s.entry_scale();
        for page in location.floor() as usize..=location.ceil() as usize {
            let gx = gx + (page as f32 - location) * s.screen.w;
            let total_rows = icons
                .len()
                .saturating_sub(page * q.capacity)
                .min(q.capacity)
                .div_ceil(cols);
            let gy = grid.y + ((grid.h - cell_h * total_rows as f32) * 0.22).max(0.);
            let d = (cell_h * 0.55).min(cell_w * 0.67).min(78.);
            for (i, &icon) in icons
                .iter()
                .skip(page * q.capacity)
                .take(q.capacity)
                .enumerate()
            {
                let b = r(
                    gx + (i % cols) as f32 * cell_w,
                    gy + (i / cols) as f32 * cell_h,
                    cell_w,
                    cell_h,
                );
                // During a swipe the two page ranges overlap the viewport,
                // but most of the cells on one of them are completely offscreen.
                if b.end() <= 0. || b.x >= s.screen.w {
                    continue;
                }
                let act = Act::Launch(icon);
                let sel = i + q.capacity * page == q.sel && (!q.text.is_empty() || q.sel != 0);
                let active = !s.plugins.swipe && self.over(b, act);
                if sel || active {
                    c.round(b.inset(6.), 23., WHITE.a(if active { 0.14 } else { 0.08 }));
                    if sel {
                        c.rim(b.inset(6.), 23., WHITE.a(0.39), 1.1);
                    }
                }
                let a = b.sq(d * scale).shift(0., -11.);
                let a = if active { a.inset(-2.) } else { a };
                self.app_icon(icon, a);
                self.icon_gloss(a, Surface::Search);
                let z = r(b.x + 4., a.bot() + 6., b.w - 8., 24.);
                let title = s.title(icon);
                c.ctr(title, z.shift(0., 1.), 14., BLACK.a(0.48));
                c.ctr(title, z, 14., WHITE);
                self.region(b, act);
            }
        }
        if icons.is_empty() {
            let msg = if !s.loaded {
                t("Загрузка приложений…", "Loading applications…")
            } else {
                t("Ничего не найдено", "No results")
            };
            c.ctr(msg, grid, 19., WHITE.a(0.8));
        }
        let n = icons.len().div_ceil(q.capacity);
        let y = area.bot() - 17.;
        if n > 1 {
            let start = q.page.saturating_sub(9).min(n.saturating_sub(19));
            let count = (n - start).min(19);
            for i in 0..count {
                let x = area.cx() + (i as f32 - (count - 1) as f32 * 0.5) * 18.;
                c.dot(
                    x,
                    y,
                    3.4 + 0.6 * (1. - (location - (start + i) as f32).abs()).max(0.),
                    WHITE.a(0.38 + 0.62 * (1. - (location - (start + i) as f32).abs()).max(0.)),
                );
                self.region(r(x - 9., y - 12., 18., 24.), Act::GridPage(start + i));
            }
        }
        if s.pref.hints && grid.h > 470. && q.page == 0 && !s.programs.is_empty() {
            let msg = self.t(
                "Правый клик по значку откроет меню Dock",
                "Right-click an app for Dock options",
            );
            c.ctr(
                msg,
                r(area.cx() - 235., area.bot() - 56., 470., 23.),
                12.,
                WHITE.a(0.78),
            );
        }
        let close = r(s.screen.w - 57., 20., 36., 36.);
        c.round(close, 18., BLACK.a(0.13));
        c.sym("\u{e711}", close, 14., WHITE);
        self.region(close, Act::Dismiss);
    }
    pub(super) fn spotlight(&self) {
        let c = self.c;
        let s = self.s;
        let p = &self.p;
        let assign = if let Panel::Bind(a) = s.panel {
            Some(a)
        } else {
            None
        };
        let results = if assign.is_some() {
            s.apps().into_iter().map(Match::Launch).collect()
        } else {
            s.results()
        };
        let n = results.len().clamp(1, 8);
        let h = if assign.is_some() { 48. } else { 0. };
        let height = 112. + n as f32 * 47. + h;
        let b = r(
            s.screen.cx() - 323.,
            (s.screen.h * 0.205).min((s.screen.h - height) / 2.),
            646.,
            height,
        )
        .keep_in(s.screen.inset(13.));
        c.rect(s.screen, BLACK.a(0.09));
        self.panel(b, 29.);
        if let Some(a) = assign {
            let z = b.sub(20., 14., b.w - 40., 33.);
            self.app_icon(Icon::Local(a), z.sub(2., 1., 31., 31.));
            c.strong(
                &format!(
                    "{}  ·  {}",
                    a.title(s.en()),
                    self.t("Выбор программы", "Choose application")
                ),
                z.sub(44., 0., 380., z.h),
                16.,
                p.ink,
            );
            self.button(
                z.sub(z.w - 156., 1., 156., 31.),
                self.t("По умолчанию", "Restore default"),
                Act::ClearBinding(a),
                false,
            );
        }
        let field = b.sub(16., h + 4., b.w - 32., 60.);
        c.sym("\u{e721}", field.sub(3., 0., 36., 60.), 23., p.sub);
        self.edit_text(
            field.sub(50., 0., field.w - 119., 60.),
            Field::Query,
            if assign.is_some() {
                self.t(
                    system_text("Поиск в Windows", "Поиск в Linux"),
                    system_text("Search Windows", "Search Linux"),
                )
            } else {
                self.t("Поиск Spotlight", "Spotlight Search")
            },
            25.,
            Normal,
            p.ink,
        );
        self.region(field, Act::Field(Field::Query));
        if !s.search.text.is_empty() {
            self.tool(
                field.sub(field.w - 36., 12., 35., 35.),
                "\u{e711}",
                Act::Clear(Field::Query),
                false,
            );
        } else {
            c.ctr("esc", field.sub(field.w - 46., 12., 40., 35.), 14., p.faint);
        }
        c.rect(b.sub(0., h + 66., b.w, 0.85), p.line);
        let label = if assign.is_some() {
            self.t("Установленные приложения", "Installed apps")
        } else if s.search.text.is_empty() {
            self.t("Предложения", "Suggestions")
        } else {
            self.t("Результаты поиска", "Search results")
        };
        c.strong(label, b.sub(22., h + 68., b.w - 40., 28.), 12.5, p.sub);
        let list = b.sub(10., h + 97., b.w - 20., 47. * n as f32);
        self.clipped(list, || {
            let off = s.offset(Scroll::Apps);
            for (i, result) in results.iter().enumerate() {
                let z = list.row(i as f32 * 47. - off, 47.);
                if z.bot() <= list.y || z.y >= list.bot() {
                    continue;
                }
                let selected = s.search.sel == i;
                if selected || self.over(z, Act::Spot(i)) {
                    c.round(z, 12., if selected { p.tint } else { p.hover });
                }
                let img = z.sub(13., 7., 33., 33.);
                let (title, sub) = match result {
                    Match::Launch(icon) => {
                        self.app_icon(*icon, img);
                        (
                            s.title(*icon).to_string(),
                            if matches!(icon, Icon::Link(_)) {
                                system_text("Windows", "Linux")
                            } else if matches!(icon, Icon::Task(_)) {
                                self.t("Открытое окно", "Open window")
                            } else {
                                self.t("Приложение", "Application")
                            },
                        )
                    }
                    Match::Prefs(pg) => {
                        let (name, ico, color) = pg.info(s.en());
                        self.badge(img, ico, rgb(color));
                        (name.to_owned(), Settings.title(s.en()))
                    }
                    Match::Folder(i) => {
                        self.folder_icon(img, false);
                        (s.folder_label(*i), "Finder")
                    }
                    Match::File(i) => {
                        let f = &s.finder.entries[*i];
                        self.file_icon(f, img);
                        (f.name.clone(), self.t("Файл в Finder", "File in Finder"))
                    }
                    Match::Note(i) => {
                        self.app_icon(Icon::Local(Notes), img);
                        (
                            s.pref.notes[*i]
                                .text
                                .lines()
                                .next()
                                .unwrap_or_default()
                                .to_owned(),
                            Notes.title(s.en()),
                        )
                    }
                    Match::Math(res) => {
                        self.app_icon(Icon::Local(Calculator), img);
                        (
                            format!("{} = {res}", s.search.text),
                            self.t("Скопировать", "Copy result"),
                        )
                    }
                    Match::Web => {
                        self.app_icon(Icon::Local(Browser), img);
                        (
                            format!("{} «{}»", self.t("Искать", "Search for"), s.search.text),
                            self.t("В Интернете", "Web search"),
                        )
                    }
                };
                c.strong(
                    &title,
                    z.sub(58., 0., z.w - 260., z.h),
                    15.5,
                    if selected { WHITE } else { p.ink },
                );
                c.right(
                    sub,
                    z.sub(z.w - 200., 0., 179., z.h),
                    13.,
                    if selected { WHITE.a(0.84) } else { p.sub },
                );
                self.region(z, Act::Spot(i));
            }
            if results.is_empty() {
                c.ctr(self.t("Ничего не найдено", "No matches"), list, 14., p.sub);
            }
        });
        self.scrollable(list, Scroll::Apps, results.len() as f32 * 47.);
    }
    pub(super) fn mission(&self) {
        let c = self.c;
        let s = self.s;
        self.backdrop();
        c.ctr("Mission Control", s.screen.row(19., 48.), 25., WHITE);
        let (area, cols, h) = s.mission_grid();
        let n = s.wins.len() + s.tasks.len();
        if n == 0 {
            c.ctr(
                self.t("Нет открытых окон", "No open windows"),
                area,
                20.,
                WHITE.a(0.89),
            );
            return;
        }
        let w = (area.w / cols as f32).min(560.);
        let start = area.cx() - w * cols as f32 / 2.;
        let height = h * n.div_ceil(cols) as f32;
        self.clipped(area, || {
            for i in 0..n {
                let cell = r(
                    start + i.rem_euclid(cols) as f32 * w,
                    area.y + ((area.h - height) / 2.).max(0.) + i.div_euclid(cols) as f32 * h
                        - s.offset(Scroll::Tasks),
                    w,
                    h,
                );
                if cell.bot() < area.y || cell.y > area.bot() {
                    continue;
                }
                let view = cell.sub(13., 10., w - 26., h - 57.);
                let (icon, action, thumb) = if let Some(win) = s.wins.get(i) {
                    let scale = (view.w / win.b.w).min(view.h / win.b.h);
                    let z = view.centered(win.b.w * scale, win.b.h * scale);
                    c.transform(scale, win.b.mid(), z.mid());
                    let old_hits = self.hits.borrow().len();
                    let old_areas = self.areas.borrow().len();
                    let clip = self.clip.replace(s.screen);
                    let mut win = win.clone();
                    win.start = win
                        .start
                        .checked_sub(std::time::Duration::from_secs(1))
                        .unwrap_or(win.start);
                    self.window(&win);
                    self.hits.borrow_mut().truncate(old_hits);
                    self.areas.borrow_mut().truncate(old_areas);
                    self.clip.set(clip);
                    c.reset();
                    (Icon::Local(win.app), Act::Focus(win.app), z)
                } else {
                    let task = &s.tasks[i - s.wins.len()];
                    let icon = Icon::Task(task.hwnd);
                    let z = view.centered((view.h * 1.6).min(view.w), view.h);
                    c.round(z, 17., WHITE.a(0.17));
                    c.rim(z, 17., WHITE.a(0.27), 1.);
                    self.app_icon(icon, z.sq((z.h * 0.55).min(76.)));
                    (icon, Act::Task(task.hwnd), z)
                };
                if s.nav
                    .map_or_else(|| thumb.contains(s.pointer), |active| active == i)
                {
                    c.rim(thumb.inset(-3.), 16., rgb(0x3396ff), 4.);
                }
                let name = s.title(icon);
                let title = cell
                    .row(h - 38., 29.)
                    .centered((c.width(name, 14., Medium) + 30.).min(w - 20.), 29.);
                c.round(title, 15., BLACK.a(0.34));
                c.ctr(name, title.pad(10., 0.), 14., WHITE);
                self.region(cell, action);
            }
        });
        self.scrollable(area, Scroll::Tasks, height);
    }
}
