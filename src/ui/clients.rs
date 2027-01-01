use super::*;
impl Ui<'_> {
    pub(super) fn client(&self, b: Rect, a: App) {
        match a {
            Calculator => self.calculator(b),
            Notes => self.notes(b),
            Calendar => self.calendar(b),
            Clock => self.time_app(b),
            Reminders => self.reminders(b),
            Contacts => self.people(b),
            Board => self.board(b),
            Browser => self.browser(b),
            Monitor => self.monitor(b),
            About => self.about(b),
            Help => self.help(b),
            _ => self.title(b, a),
        }
    }
    fn calculator(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let calc = &s.work.calc;
        c.right(
            &calc.history,
            b.sub(23., 25., b.w - 46., 31.),
            18.,
            WHITE.a(0.66),
        );
        let v = calc.display();
        let w = c.width(v, 59., Light);
        c.label(
            v,
            b.sub(18., 50., b.w - 36., 74.),
            (59. * ((b.w - 39.) / w.max(1.)).min(1.)).max(21.),
            Light,
            WHITE,
            End,
        );
        for (i, key) in [
            "AC", "±", "%", "÷", "7", "8", "9", "×", "4", "5", "6", "−", "1", "2", "3", "+", "⌫",
            "0", ".", "=",
        ]
        .into_iter()
        .enumerate()
        {
            let x = i % 4;
            let y = i / 4;
            let k = b.sub(15. + x as f32 * 77.5, 130. + y as f32 * 69., 70.5, 61.);
            let act = Act::Calc(key);
            let bg = if x == 3 {
                rgb(0xff9f0a)
            } else if y == 0 {
                WHITE.a(0.36)
            } else {
                WHITE.a(0.13)
            };
            c.round(k, 31., bg);
            c.rim(k, 31., WHITE.a(0.105), 0.85);
            if self.over(k, act) {
                c.round(k, 31., WHITE.a(0.14));
            }
            c.label(
                key,
                k,
                if x == 3 {
                    32.
                } else if key == "AC" || key == "⌫" {
                    22.
                } else {
                    26.
                },
                Normal,
                WHITE,
                Center,
            );
            self.region(k, act)
        }
    }
    fn notes(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let w = sidebar(Notes, b);
        let notes = &s.pref.notes;
        let yellow = rgb(0xedab13);
        let tools = b.sub(w - 87., 12., 75., 33.);
        self.pill(tools);
        self.tool(
            tools.sub(2., 0., 35., 33.),
            "\u{e74d}",
            Act::RemoveNote,
            false,
        );
        self.tool(
            tools.sub(38., 0., 35., 33.),
            "\u{e70f}",
            Act::AddNote,
            false,
        );
        self.field(
            b.sub(14., 56., w - 28., 31.),
            Field::NoteFilter,
            self.t("Поиск заметок", "Search notes"),
            true,
        );
        let list = b.sub(9., 100., w - 18., b.h - 113.);
        let mut n = 0;
        self.clipped(list, || {
            let q = s.work.note_filter.to_lowercase();
            for (i, note) in notes.iter().enumerate() {
                if !q.is_empty() && !note.text.to_lowercase().contains(&q) {
                    continue;
                }
                let row = list.row(n as f32 * 74. - s.offset(Scroll::Notes), 72.);
                n += 1;
                if row.bot() < list.y || row.y > list.bot() {
                    continue;
                }
                let active = i == s.work.note;
                let act = Act::Note(i);
                if active || self.over(row, act) {
                    c.round(
                        row,
                        13.,
                        if active {
                            yellow.a(if p.dark { 0.36 } else { 0.30 })
                        } else {
                            p.hover
                        },
                    );
                }
                let mut lines = note.text.lines().filter(|q| !q.trim().is_empty());
                let title = lines.next().unwrap_or(self.t("Новая заметка", "New Note"));
                c.strong(title, row.sub(15., 6., row.w - 28., 23.), 15., p.ink);
                c.txt(
                    lines
                        .next()
                        .unwrap_or(self.t("Нет дополнительного текста", "No additional text")),
                    row.sub(15., 27., row.w - 28., 20.),
                    13.,
                    p.sub,
                );
                c.txt(
                    &note.stamp,
                    row.sub(15., 47., row.w - 28., 18.),
                    12.,
                    p.faint,
                );
                self.region(row, act);
            }
        });
        self.scrollable(list, Scroll::Notes, n as f32 * 74.);
        let body = b.sub(w, 0., b.w - w, b.h);
        if notes.is_empty() {
            self.no_results(body, "\u{e70f}", self.t("Заметок пока нет", "No notes yet"));
            self.button(
                body.row(body.h / 2. + 55., 35.).centered(180., 35.),
                self.t("Создать заметку", "New Note"),
                Act::AddNote,
                true,
            );
            return;
        }
        let a = body.sub(18., 13., 102., 33.);
        self.pill(a);
        self.tool(
            a.sub(0., 0., 34., 33.),
            "\u{e7a7}",
            Act::Edit(Edit::Undo),
            false,
        );
        self.tool(
            a.sub(34., 0., 34., 33.),
            "\u{e7a6}",
            Act::Edit(Edit::Redo),
            false,
        );
        self.tool(
            a.sub(68., 0., 34., 33.),
            "\u{e8c8}",
            Act::Edit(Edit::Copy),
            false,
        );
        c.right(
            &format!(
                "{} {}",
                s.text(Field::Note).chars().count(),
                self.t("симв.", "chars")
            ),
            body.sub(body.w - 153., 0., 128., 55.),
            12.,
            p.sub,
        );
        if let Some(n) = notes.get(s.work.note) {
            c.ctr(&n.stamp, body.row(53., 22.), 12., p.sub);
        }
        let text = body.sub(29., 87., body.w - 53., body.h - 113.);
        self.region(text, Act::Field(Field::Note));
        self.edit_text(
            text,
            Field::Note,
            self.t("Начните писать…", "Start typing…"),
            17.,
            Normal,
            p.ink,
        );
    }
    pub(super) fn month_grid(&self, b: Rect, day: Day, mini: bool) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let label = format!("{} {}", day.mon(s.en()), day.y);
        let h = if mini { 34. } else { 49. };
        c.strong(
            &label,
            b.sub(2., 0., b.w - 95., h),
            if mini { 16. } else { 24. },
            p.ink,
        );
        let controls = b.sub(b.w - 77., (h - 30.) / 2., 76., 30.);
        self.tool(
            controls.sub(0., 0., 29., 30.),
            "\u{e76b}",
            Act::Month(-1),
            false,
        );
        self.tool(
            controls.sub(45., 0., 29., 30.),
            "\u{e76c}",
            Act::Month(1),
            false,
        );
        self.region(controls.sub(29., 0., 16., 30.), Act::Now);
        c.dot(controls.cx(), controls.cy(), 2.35, p.sub);
        let grid = b.sub(0., h + 24., b.w, b.h - h - 24.);
        let w = grid.w / 7.;
        let rh = grid.h / 6.;
        for (i, name) in days(s.en()).into_iter().enumerate() {
            c.ctr(
                name,
                r(grid.x + i as f32 * w, grid.y - 25., w, 23.),
                12.,
                if i > 4 { p.faint } else { p.sub },
            );
        }
        for i in 0..42 {
            let d = day.grid(i);
            let cell = r(
                grid.x + (i % 7) as f32 * w,
                grid.y + (i / 7) as f32 * rh,
                w,
                rh,
            );
            let sel = day == d;
            let today = s.time.day == d;
            let act = Act::Date(d);
            let tasks = s
                .pref
                .todos
                .iter()
                .filter(|v| !v.done && v.date == d.key())
                .collect::<Vec<_>>();
            if !mini {
                c.rim(cell, 0., p.line, 0.64);
                if sel || self.over(cell, act) {
                    c.rect(cell, if sel { p.tint.a(0.10) } else { p.hover });
                }
            }
            let tag = if mini {
                cell.sq((rh - 1.).min(27.))
            } else {
                cell.sub(cell.w - 31., 3., 26., 26.)
            };
            if today || mini && sel {
                c.round(tag, tag.h / 2., if today { rgb(0xfa3c44) } else { p.tint });
            } else if mini && self.over(cell, act) {
                c.round(tag, tag.h / 2., p.hover);
            }
            let ink = if today || mini && sel {
                WHITE
            } else if d.m != day.m {
                p.faint
            } else if i % 7 > 4 {
                p.sub
            } else {
                p.ink
            };
            c.label(
                &d.d.to_string(),
                tag,
                if mini { 13. } else { 14. },
                if today || sel { Medium } else { Normal },
                ink,
                Center,
            );
            if !tasks.is_empty() {
                if mini || rh < 49. {
                    c.dot(cell.cx(), cell.bot() - 2., 1.7, p.tint);
                } else {
                    let z = cell.sub(3., 31., w - 6., 17.);
                    c.round(z, 4., p.tint.a(0.15));
                    c.txt(&tasks[0].text, z.pad(3., 0.), 11.5, p.tint);
                }
            }
            self.region(cell, act);
        }
    }
    fn calendar(&self, b: Rect) {
        let c = self.c;
        let s = self.s;
        let p = &self.p;
        let w = sidebar(Calendar, b);
        let d = s.work.day;
        let area = b.sub(15., 67., w - 30., b.h - 80.);
        c.strong(d.mon(s.en()), area.row(0., 35.).pad(4., 0.), 22., p.ink);
        c.label(
            &d.d.to_string(),
            area.row(32., 89.),
            74.,
            Light,
            rgb(0xf33e48),
            Start,
        );
        c.strong(
            &format!("{}   ·   {}", d.wd(s.en()), d.y),
            area.row(123., 24.).pad(4., 0.),
            14.,
            p.sub,
        );
        self.button(
            area.row(159., 32.),
            self.t("Сегодня", "Today"),
            Act::Now,
            false,
        );
        c.strong(self.t("События", "Events"), area.row(209., 26.), 14., p.ink);
        let items = area.sub(0., 238., area.w, (area.h - 288.).max(0.));
        let mut count = 0;
        self.clipped(items, || {
            for (i, ev) in s
                .pref
                .todos
                .iter()
                .enumerate()
                .filter(|(_, v)| v.date == d.key())
            {
                let z = items.row(count as f32 * 33. - s.offset(Scroll::Events), 30.);
                count += 1;
                c.dot(z.x + 6., z.cy(), 4., if ev.done { p.faint } else { p.tint });
                c.txt(
                    &ev.text,
                    z.sub(19., 0., z.w - 23., z.h),
                    13.5,
                    if ev.done { p.faint } else { p.ink },
                );
                self.region(z, Act::Todo(i));
            }
            if count == 0 {
                c.txt(
                    self.t("Нет событий", "No events"),
                    items.row(0., 27.),
                    13.,
                    p.sub,
                );
            }
        });
        self.scrollable(items, Scroll::Events, count as f32 * 33.);
        self.button(
            area.row(area.h - 38., 34.),
            self.t("+  Событие", "+  Add event"),
            Act::Event,
            true,
        );
        self.month_grid(b.sub(w + 19., 12., b.w - w - 38., b.h - 33.), d, false);
    }
    fn reminders(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let w = sidebar(Reminders, b);
        let head = self.t("Напоминания", "Reminders");
        c.strong(head, b.sub(19., 66., w - 34., 29.), 17., p.ink);
        let labels = [
            self.t("Все", "All"),
            self.t("Сегодня", "Today"),
            self.t("По дате", "Scheduled"),
            self.t("Выполнено", "Completed"),
        ];
        let active = s.work.todo_filter;
        let matches = |v: &Todo, i: u8| match i {
            1 => v.date == s.time.day.key() && !v.done,
            2 => !v.date.is_empty() && !v.done,
            3 => v.done,
            _ => !v.done,
        };
        for (i, title) in labels.iter().enumerate() {
            let z = b.sub(12., 111. + i as f32 * 48., w - 24., 42.);
            let sel = i as u8 == active;
            let act = Act::TodoFilter(i as u8);
            if sel || self.over(z, act) {
                c.round(z, 13., if sel { p.selected } else { p.hover });
            }
            let count = s.pref.todos.iter().filter(|v| matches(v, i as u8)).count();
            self.badge(
                z.sub(8., 9., 24., 24.),
                ["\u{e8fd}", "\u{e787}", "\u{e823}", "\u{e73e}"][i],
                rgb([0x50576b, 0x0087ff, 0xed4d47, 0x35bf65][i]),
            );
            c.strong(title, z.sub(40., 0., z.w - 73., z.h), 14., p.ink);
            c.right(&count.to_string(), z.pad(13., 0.), 14., p.sub);
            self.region(z, act);
        }
        let main = b.sub(w + 23., 10., b.w - w - 46., b.h - 20.);
        let title = if active == 2 {
            format!("{}   ·   {}", labels[2], s.work.day.short(s.en()))
        } else {
            labels[active as usize].into()
        };
        c.strong(&title, main.row(8., 44.), 24., p.tint);
        self.field(
            main.sub(0., 65., main.w - 48., 36.),
            Field::Todo,
            self.t("Добавить напоминание", "Add a reminder"),
            false,
        );
        let add = main.sub(main.w - 36., 65., 36., 36.);
        c.round(add, 18., p.tint);
        c.sym("\u{e710}", add, 16., WHITE);
        self.region(add, Act::AddTodo);
        let list = main.sub(0., 117., main.w, main.h - 125.);
        let mut n = 0;
        self.clipped(list, || {
            for (i, v) in s
                .pref
                .todos
                .iter()
                .enumerate()
                .filter(|(_, v)| matches(v, active))
            {
                let z = list.row(n as f32 * 51. - s.offset(Scroll::Todos), 51.);
                n += 1;
                if z.bot() < list.y || z.y > list.bot() {
                    continue;
                }
                let radio = z.sub(4., 15., 21., 21.);
                c.rim(radio, 11., if v.done { p.tint } else { p.faint }, 1.3);
                if v.done {
                    c.round(radio.inset(3.), 10., p.tint);
                }
                c.txt(
                    &v.text,
                    z.sub(38., 0., z.w - 178., z.h),
                    15.,
                    if v.done { p.faint } else { p.ink },
                );
                c.right(&v.date, z.sub(z.w - 130., 0., 94., z.h), 12., p.sub);
                c.rect(z.sub(33., z.h - 1., z.w - 33., 0.7), p.line);
                self.region(z, Act::Todo(i));
                if z.contains(s.pointer) {
                    self.tool(
                        z.sub(z.w - 30., 11., 29., 29.),
                        "\u{e74d}",
                        Act::RemoveTodo(i),
                        false,
                    );
                }
            }
            if n == 0 {
                self.no_results(list, "\u{e73e}", self.t("Список пуст", "No reminders"));
            }
        });
        self.scrollable(list, Scroll::Todos, n as f32 * 51.);
    }
    fn people(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let w = sidebar(Contacts, b);
        c.strong(
            Contacts.title(s.en()),
            b.sub(19., 54., w - 36., 40.),
            20.,
            p.ink,
        );
        self.tool(
            b.sub(w - 58., 12., 35., 35.),
            "\u{e710}",
            Act::AddContact,
            false,
        );
        let list = b.sub(10., 105., w - 20., b.h - 123.);
        self.clipped(list, || {
            for (i, v) in s.pref.contacts.iter().enumerate() {
                let z = list.row(i as f32 * 40. - s.offset(Scroll::Contacts), 38.);
                if z.bot() < list.y || z.y > list.bot() {
                    continue;
                }
                let a = Act::Contact(i);
                if s.work.contact == i || self.over(z, a) {
                    c.round(z, 10., p.selected);
                }
                c.sym("\u{e77b}", z.sub(6., 0., 28., 38.), 16., p.sub);
                c.strong(
                    if v.name.is_empty() {
                        self.t("Новый контакт", "New Contact")
                    } else {
                        &v.name
                    },
                    z.sub(42., 0., z.w - 55., z.h),
                    14.,
                    p.ink,
                );
                self.region(z, a);
            }
        });
        self.scrollable(list, Scroll::Contacts, s.pref.contacts.len() as f32 * 40.);
        let main = b.sub(w + 33., 0., b.w - w - 66., b.h);
        if s.pref.contacts.is_empty() {
            self.no_results(main, "\u{e77b}", self.t("Нет контактов", "No contacts"));
            self.button(
                main.row(main.h / 2. + 58., 35.).centered(180., 35.),
                self.t("Добавить контакт", "Add contact"),
                Act::AddContact,
                true,
            );
            return;
        }
        let pic = main.row(44., 86.).sq(86.);
        c.gradient(pic, 43., rgb(0xa6b1c2), rgb(0x768297));
        c.sym("\u{e77b}", pic, 48., WHITE);
        c.ctr(
            self.t("Карточка контакта", "Contact card"),
            main.row(140., 33.),
            19.,
            p.ink,
        );
        self.field(
            main.row(193., 37.),
            Field::ContactName,
            self.t("Имя", "Name"),
            false,
        );
        self.field(
            main.row(241., 37.),
            Field::ContactInfo,
            self.t("Электронная почта или телефон", "Email or phone"),
            false,
        );
        self.button(
            main.sub(0., 303., 143., 34.),
            self.t("Удалить", "Delete"),
            Act::RemoveContact,
            false,
        );
        self.button(
            main.sub(main.w - 150., 303., 150., 34.),
            self.t("Связаться", "Contact"),
            Act::ContactMail,
            true,
        );
    }
    fn time_app(&self, b: Rect) {
        let c = self.c;
        let s = self.s;
        let p = &self.p;
        let w = &s.work;
        let tabs = [
            (self.t("Часы", "Clock"), Act::ClockTab(0)),
            (self.t("Секундомер", "Stopwatch"), Act::ClockTab(1)),
            (self.t("Таймер", "Timer"), Act::ClockTab(2)),
        ];
        self.segment(b.sub(118., 14., 384., 34.), &tabs, w.clock_tab as usize);
        match w.clock_tab {
            0 => {
                let face = b.row(73., 221.).sq(221.);
                let ink = p.ink;
                c.shadow(face, 111., 13., 6., 0.15);
                c.round(face, 111., p.raised);
                for i in 0..60 {
                    let (sin, cos) = (i as f32 / 60. * std::f32::consts::TAU).sin_cos();
                    let at = |radius: f32| pt(face.cx() + sin * radius, face.cy() - cos * radius);
                    let big = i % 5 == 0;
                    c.line(
                        at(103.),
                        at(if big { 93. } else { 99. }),
                        if big { ink } else { p.sub },
                        if big { 2.3 } else { 1.2 },
                    );
                    if big {
                        let q = at(79.);
                        c.ctr(
                            &(if i == 0 { 12 } else { i / 5 }).to_string(),
                            r(q.x - 14., q.y - 13., 28., 26.),
                            17.,
                            ink,
                        );
                    }
                }
                self.clock_hands(face, ink);
                c.label(
                    &s.time.clock(s.pref.time24, true),
                    b.row(308., 57.),
                    39.,
                    Light,
                    ink,
                    Center,
                );
                c.ctr(
                    &format!("{}  ·  {}", s.time.day.short(s.en()), s.time.day.y),
                    b.row(370., 31.),
                    16.,
                    p.sub,
                );
            }
            1 | 2 => {
                let timer = w.clock_tab == 2;
                let clock = if timer { &w.timer } else { &w.watch };
                let value = if timer {
                    w.timer_length.saturating_sub(clock.value())
                } else {
                    clock.value()
                };
                let running = clock.since.is_some();
                c.label(
                    &duration(value, !timer),
                    b.row(84., 103.),
                    70.,
                    Light,
                    p.ink,
                    Center,
                );
                let start = b.sub(b.w - 166., 198., 125., 43.);
                let title = if running {
                    self.t("Стоп", "Stop")
                } else {
                    self.t("Старт", "Start")
                };
                self.button(
                    start,
                    title,
                    if timer { Act::Countdown } else { Act::Watch },
                    true,
                );
                self.button(
                    b.sub(41., 198., 125., 43.),
                    if !timer && running {
                        self.t("Круг", "Lap")
                    } else {
                        self.t("Сброс", "Reset")
                    },
                    if timer { Act::ResetTime } else { Act::WatchLap },
                    false,
                );
                if timer {
                    c.ctr(
                        self.t("Длительность в минутах", "Duration in minutes"),
                        b.row(273., 35.),
                        14.,
                        p.sub,
                    );
                    self.field(
                        b.row(316., 39.).centered(134., 39.),
                        Field::Timer,
                        "5",
                        false,
                    );
                } else {
                    for (i, lap) in clock.laps.iter().take(4).enumerate() {
                        let z = b.row(263. + i as f32 * 38., 38.).pad(44., 0.);
                        c.rect(z.row(0., 1.), p.line);
                        c.strong(
                            &format!("{} {}", self.t("Круг", "Lap"), clock.laps.len() - i),
                            z,
                            15.,
                            p.ink,
                        );
                        c.right(&duration(*lap, true), z, 15., p.ink);
                    }
                }
            }
            _ => (),
        }
    }
    fn board(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let toolbar = b.sub(98., 11., b.w - 119., 37.);
        self.pill(toolbar);
        let gap = ((toolbar.w - 188.) / 8.).min(36.);
        for (i, &color) in COLORS.iter().enumerate() {
            let z = toolbar.sub(9. + i as f32 * gap, 0., gap, 37.);
            c.dot(z.cx(), z.cy(), 9., rgb(color));
            c.rim(z.sq(18.), 9., BLACK.a(0.15), 1.);
            if i == s.work.pen {
                c.rim(z.sq(24.), 13., p.tint, 1.6);
            }
            self.region(z, Act::Pen(i));
        }
        let thickness = toolbar.sub(toolbar.w - 172., 1., 48., 35.);
        c.dot(
            thickness.cx(),
            thickness.cy(),
            s.work.thick / 2. + 1.,
            p.ink,
        );
        self.region(thickness, Act::Thickness);
        self.tool(
            toolbar.sub(toolbar.w - 122., 1., 35., 35.),
            "\u{e7a7}",
            Act::UndoStroke,
            false,
        );
        self.tool(
            toolbar.sub(toolbar.w - 84., 1., 35., 35.),
            "\u{e74d}",
            Act::Panel(Panel::ConfirmClear),
            false,
        );
        self.tool(
            toolbar.sub(toolbar.w - 46., 1., 35., 35.),
            "\u{e74e}",
            Act::DownloadBoard,
            false,
        );
        let area = b.sub(12., 61., b.w - 24., b.h - 74.);
        self.drawing.set(area);
        c.round(area, 15., WHITE);
        c.rim(area, 15., p.line, 1.);
        self.clipped(area, || {
            for y in 1..(area.h / 23.) as i32 {
                for x in 1..(area.w / 23.) as i32 {
                    c.dot(
                        area.x + x as f32 * 23.,
                        area.y + y as f32 * 23.,
                        0.92,
                        BLACK.a(0.11),
                    );
                }
            }
            draw_strokes(c, &s.pref.strokes, area, 1.);
        });
        self.region(area, Act::Board);
    }
    fn browser(&self, b: Rect) {
        let c = self.c;
        let p = &self.p;
        self.title(b, Browser);
        self.app_icon(Icon::Local(Browser), b.row(75., 77.).sq(77.));
        let main = b.centered((b.w - 114.).min(670.), b.h);
        c.ctr(
            self.t("Поиск в Интернете", "Search the web"),
            main.row(163., 41.),
            24.,
            p.ink,
        );
        let entry = main.row(223., 45.);
        self.field(
            entry.sub(0., 0., entry.w - 58., 45.),
            Field::Web,
            self.t(
                "Поисковый запрос или адрес сайта",
                "Search or enter a website",
            ),
            true,
        );
        let go = entry.sub(entry.w - 45., 0., 45., 45.);
        c.round(go, 23., p.tint);
        c.sym("\u{e72a}", go, 20., WHITE);
        self.region(go, Act::RunWeb);
        c.ctr(
            self.t(
                system_text(
                    "Сайты открываются в вашем браузере Windows",
                    "Сайты открываются в вашем браузере Linux",
                ),
                system_text(
                    "Links open in your default Windows browser",
                    "Links open in your default Linux browser",
                ),
            ),
            main.row(276., 32.),
            14.,
            p.sub,
        );
        self.button(
            main.row(327., 34.).centered(205., 34.),
            self.t("Выбрать приложение…", "Choose application…"),
            Act::Panel(Panel::Bind(Browser)),
            false,
        );
    }
    fn about(&self, b: Rect) {
        let c = self.c;
        let s = self.s;
        let p = &self.p;
        let sys = &s.system;
        let display = b.row(53., 95.).centered(167., 95.);
        c.shadow(display, 7., 8., 5., 0.22);
        c.round(display.inset(-4.), 7., rgb(0x171719));
        c.cover(&self.art.wall, display, 4., 1.);
        c.gradient(
            display.sub(-16., 98., 199., 7.),
            3.,
            rgb(0xe7e9ef),
            rgb(0x888e99),
        );
        c.ctr(
            if s.shell {
                "Luma Shell"
            } else {
                "Luma Desktop"
            },
            b.row(175., 41.),
            26.,
            p.ink,
        );
        c.ctr(
            &format!(
                "{} {}   ·   Rust",
                self.t("Версия", "Version"),
                env!("CARGO_PKG_VERSION")
            ),
            b.row(214., 25.),
            13.,
            p.sub,
        );
        let data = [
            (self.t("Процессор", "Processor"), sys.cpu.clone()),
            (self.t("Графика", "Graphics"), sys.gpu.clone()),
            (self.t("Память", "Memory"), bytes(sys.ram, s.en())),
            (self.t("Система", "System"), sys.os.clone()),
            (self.t("Экран", "Display"), {
                let size = if s.shell { s.display_size } else { s.screen };
                format!("{:.0} × {:.0}", size.w * s.scale, size.h * s.scale)
            }),
        ];
        for (i, (label, value)) in data.into_iter().enumerate() {
            let row = b.row(252. + i as f32 * 28., 28.);
            c.right(label, row.sub(14., 0., 103., 28.), 13., p.sub);
            c.strong(&value, row.sub(130., 0., 245., 28.), 13., p.ink);
        }
        self.button(
            b.row(415., 34.).centered(192., 34.),
            self.t("Подробнее…", "More Info…"),
            Act::Open("ms-settings:about"),
            false,
        );
    }
    fn monitor(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let m = &s.system;
        self.title(b, Monitor);
        let main = b.pad(22., 0.);
        for (i, (name, amount, ratio, color)) in [
            (
                self.t("Процессор", "Processor"),
                format!("{:.0}%", m.cpu_load * 100.),
                m.cpu_load,
                rgb(0x0985fe),
            ),
            (
                self.t("Оперативная память", "Memory"),
                format!(
                    "{} / {}",
                    bytes(m.ram.saturating_sub(m.free), s.en()),
                    bytes(m.ram, s.en())
                ),
                1. - m.free as f32 / m.ram.max(1) as f32,
                rgb(0x39bb67),
            ),
            (
                self.t("Системный диск", "System drive"),
                format!(
                    "{} / {}",
                    bytes(m.disk.saturating_sub(m.space), s.en()),
                    bytes(m.disk, s.en())
                ),
                1. - m.space as f32 / m.disk.max(1) as f32,
                rgb(0x9774ee),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let z = main.row(62. + i as f32 * 88., 78.);
            self.card(z);
            c.strong(name, z.sub(16., 7., 226., 31.), 15., p.ink);
            c.right(&amount, z.pad(17., 0.).row(7., 31.), 14., p.sub);
            let track = z.sub(16., 48., z.w - 32., 11.);
            c.round(track, 6., p.inset);
            c.round(
                track.sub(0., 0., track.w * ratio.clamp(0., 1.), 11.),
                6.,
                color,
            );
        }
        let graph = main.row(330., b.h - 395.);
        c.round(graph, 8., p.inset);
        for (i, &v) in m.history.iter().rev().enumerate() {
            let x = graph.end() - graph.w * (i + 1) as f32 / 80.;
            c.rect(
                r(
                    x,
                    graph.bot() - v * graph.h,
                    graph.w / 80. - 1.,
                    v * graph.h,
                ),
                p.tint.a(0.74),
            );
        }
        c.txt(
            &format!(
                "{}  {}:{:02}",
                self.t("Время работы", "Uptime"),
                m.uptime / 3600,
                m.uptime / 60 % 60
            ),
            main.row(b.h - 56., 45.),
            14.,
            p.sub,
        );
        self.button(
            main.sub(main.w - 191., b.h - 52., 191., 34.),
            self.t("Диспетчер задач", "Task Manager"),
            Act::Open("taskmgr.exe"),
            false,
        );
    }
    fn help(&self, b: Rect) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        self.title(b, Help);
        let view = b.sub(24., 56., b.w - 48., b.h - 68.);
        let rows=[
            (self.t("Быстрый выход","Quick exit"),if s.shell{self.t(system_text("Ctrl + Alt + Backspace возвращает панели Windows. Win открывает приложения, Win + E — выбранный файловый менеджер, Win + I — настройки, Win + S — поиск.", "Ctrl + Alt + Shift + Esc завершает Luma. В сеансе Luma клавиша Super открывает приложения, Super + E — Finder, Super + I — настройки, Super + S — поиск."),system_text("Ctrl + Alt + Backspace restores Windows. Win opens apps, Win + E opens your file manager, Win + I opens Settings and Win + S opens Search.", "Ctrl + Alt + Shift + Esc quits Luma. In a Luma session Super opens apps, Super + E opens Finder, Super + I opens settings and Super + S opens Search."))}else{self.t("Esc закрывает меню или возвращает оконный режим. F11 переключает полный экран. Alt + F4 завершает Luma.","Esc dismisses menus or returns to a window. F11 toggles full screen. Alt + F4 exits Luma.")}),
            (self.t("Приложения и поиск","Apps and search"),self.t("Нажмите второй значок Dock или F4. Печатайте для поиска, листайте колёсиком и нажмите Enter для запуска. Ctrl + Пробел открывает Spotlight.","Click the second Dock icon or press F4. Type to search, use the wheel to change pages and Enter to launch. Ctrl + Space opens Spotlight.")),
            ("Dock",self.t(system_text("Правый клик по значку открывает команды настройки. Перетащите значок вдоль панели, чтобы изменить порядок. Внешние приложения открываются в Windows.", "Правый клик по значку открывает команды настройки. Перетащите значок вдоль панели, чтобы изменить порядок. Внешние приложения открываются в Linux."),system_text("Right-click an icon to configure it. Drag along the Dock to reorder. External apps open in Windows.", "Right-click an icon to configure it. Drag along the Dock to reorder. External apps open in Linux."))),
            ("Finder",self.t("Двойной клик открывает файл или папку. Пробел включает быстрый просмотр. Ctrl + L позволяет ввести путь. Ctrl + Shift + N создаёт папку.","Double-click a file or folder to open it. Space opens Quick Look. Ctrl + L edits the current path. Ctrl + Shift + N creates a folder.")),
            (self.t("Работа с окнами","Window management"),self.t(system_text("F3 показывает окна, F10 скрывает их. Двойной клик на заголовке разворачивает окно. Ctrl + W закрывает его. Для возврата из Windows используйте Alt + Tab.", "F3 показывает окна, F10 скрывает их. Двойной клик на заголовке разворачивает окно. Ctrl + W закрывает его. Для возврата из Linux используйте Alt + Tab."),system_text("F3 shows open windows, F10 hides them. Double-click a title bar to zoom. Ctrl + W closes the current window. Use Alt + Tab to return from Windows.", "F3 shows open windows, F10 hides them. Double-click a title bar to zoom. Ctrl + W closes the current window. Use Alt + Tab to return from Linux."))),
            (self.t("Системные настройки","System Settings"),self.t(system_text("Ctrl + запятая открывает настройки Luma. Системные разделы с пометкой Windows открывают соответствующие параметры компьютера.", "Ctrl + запятая открывает настройки Luma. Системные разделы с пометкой Linux открывают соответствующие параметры компьютера."),system_text("Ctrl + comma opens Luma settings. Sections marked Windows open settings on your computer.", "Ctrl + comma opens Luma settings. Sections marked Linux open settings on your computer."))),
            (self.t("Личные данные","Personal data"),self.t(system_text("Заметки, контакты и задачи хранятся в профиле Windows на этом компьютере. Встроенной синхронизации с iCloud нет.", "Заметки, контакты и задачи хранятся в профиле Linux на этом компьютере. Встроенной синхронизации с iCloud нет."),system_text("Notes, contacts and tasks are stored in your Windows profile on this PC. This app does not sync with iCloud.", "Notes, contacts and tasks are stored in your Linux profile on this PC. This app does not sync with iCloud."))),
        ];
        let mut y = view.y - s.offset(Scroll::Help);
        self.clipped(view, || {
            for (title, desc) in rows {
                let run = c.run(desc, 14.5, Normal, view.w - 42., true);
                let z = r(view.x + 3., y, view.w - 9., run.height + 59.);
                self.card(z);
                c.strong(title, z.sub(16., 8., z.w - 26., 26.), 16., p.ink);
                c.place(&run, pt(z.x + 16., y + 38.), p.sub);
                y += z.h + 12.;
            }
        });
        self.scrollable(view, Scroll::Help, y - view.y + s.offset(Scroll::Help));
    }
}
pub fn draw_strokes(c: &Canvas, strokes: &[Stroke], area: Rect, scale: f32) {
    for stroke in strokes {
        let col = rgb(stroke.color);
        let thickness = stroke.thickness * scale;
        let mut prior = None;
        for &[x, y] in &stroke.pts {
            let pos = pt(area.x + x * area.w, area.y + y * area.h);
            if let Some(prev) = prior {
                c.line(prev, pos, col, thickness);
            }
            c.dot(pos.x, pos.y, thickness / 2., col);
            prior = Some(pos);
        }
    }
}
