use super::*;
impl Ui<'_> {
    pub(super) fn window(&self, w: &Window) {
        let c = self.c;
        let s = self.s;
        let b = w.b;
        let app = w.app;
        let focused = s.active() == Some(app);
        // The OS clips and shadows native windows. Render those edges when
        // composing the whole desktop into a single preview image.
        let native = s.shell && !s.demo;
        let rad = if native {
            2.
        } else if w.previous.is_some() {
            16.
        } else {
            25.
        };
        self.owner.set(Some(app));
        let progress = if !s.demo && !s.shell && s.pref.motion && s.pref.use_animations {
            ease(w.start.elapsed().as_secs_f32() / 0.22)
        } else {
            1.
        };
        if progress < 1. {
            let pivot = pt(
                lerp(w.origin.x, b.cx(), progress),
                lerp(w.origin.y, b.cy(), progress),
            );
            c.transform(0.74 + 0.26 * progress, b.mid(), pivot);
            c.mask(b.inset(-40.), 0., progress.max(0.08));
        }
        if !native {
            c.shadow(
                b,
                rad,
                if focused { 29. } else { 18. },
                if focused { 11. } else { 6. },
                if focused { 0.28 } else { 0.16 },
            );
            c.rim(b.inset(-0.45), rad + 0.45, BLACK.a(0.20), 0.9);
        }
        self.region(b, Act::Focus(app));
        self.region(b.row(0., 62.), Act::Move(app));
        c.mask(b, rad, 1.);
        let split = matches!(
            app,
            Finder | Settings | Notes | Calendar | Reminders | Contacts
        );
        let liquid = self.liquid(
            Surface::Window,
            self.client_backdrop(),
            b,
            rad,
            self.p.dark || app == Calculator,
        );
        if liquid {
            if split {
                let sw = sidebar(app, b);
                let main = b.sub(sw, 0., b.w - sw, b.h);
                c.rect(
                    main,
                    if self.p.dark {
                        rgb(0x0b0f18).a(0.32)
                    } else {
                        WHITE.a(0.39)
                    },
                );
                c.rect(
                    r(main.x, b.y, 1., b.h),
                    WHITE.a(if self.p.dark { 0.16 } else { 0.68 }),
                );
            } else if app == Calculator {
                c.rect(b, BLACK.a(0.36));
            }
        } else if split {
            let sw = sidebar(app, b);
            let k = 1. - s.pref.glass * 0.31;
            self.art.glass(
                c,
                s.screen,
                b,
                0.,
                self.p.choose(0xf4f4f7, 0x27272c).a(k),
                0.94,
            );
            let main = b.sub(sw, 0., b.w - sw, b.h);
            c.rect(
                main,
                if matches!(app, Notes | Finder | Calendar | Contacts | Reminders) {
                    self.p.choose(0xffffff, 0x212124)
                } else {
                    self.p.base
                },
            );
            c.rect(r(main.x, b.y, 0.85, b.h), self.p.line);
        } else if app == About || app == Clock {
            self.art.glass(c, s.screen, b, 0., self.p.panel, 0.92);
        } else if app == Calculator {
            self.art
                .glass(c, s.screen, b, 0., rgb(0x1c1c20).a(0.88), 0.92);
        } else {
            c.rect(b, self.p.base);
        }
        self.clipped(b, || match app {
            Settings => self.settings(b),
            Finder => self.finder(b),
            Preview => self.preview(b),
            Photos | Videos | Music => self.media(b, app),
            _ => self.client(b, app),
        });
        if let Some(pack) = self.material(Surface::Window) {
            self.liquid_rim(pack, b, rad, pack.optics(&s.pref.style).shine);
        }
        self.traffic(b, app, focused);
        c.unmask();
        c.rim(
            b.inset(0.55),
            rad - 0.55,
            WHITE.a(if self.p.dark || app == Calculator {
                0.145
            } else {
                0.62
            }),
            1.,
        );
        if !app.fixed() {
            for (zone, v) in [
                (b.sub(-4., 9., 8., b.h - 18.), 1),
                (b.sub(b.w - 4., 9., 8., b.h - 18.), 2),
                (b.sub(9., -4., b.w - 18., 8.), 4),
                (b.sub(9., b.h - 4., b.w - 18., 8.), 8),
                (b.sub(-3., -3., 18., 18.), 5),
                (b.sub(b.w - 15., -3., 18., 18.), 6),
                (b.sub(-3., b.h - 15., 18., 18.), 9),
                (b.sub(b.w - 15., b.h - 15., 18., 18.), 10),
            ] {
                self.region(zone, Act::Resize(app, v));
            }
        }
        if progress < 1. {
            c.unmask();
            c.reset();
        }
        self.owner.set(None);
    }
    fn traffic(&self, b: Rect, app: App, focus: bool) {
        let c = self.c;
        let s = self.s;
        let y = b.y
            + if matches!(app, Calculator | About) {
                23.
            } else {
                29.
            };
        let hover = r(b.x + 13., y - 12., 66., 24.).contains(s.pointer) && s.panel == Panel::Closed;
        for (i, (col, act)) in [
            (0xff5f57, Act::Close(app)),
            (0xfebc2e, Act::Fold(app)),
            (0x28c840, Act::Max(app)),
        ]
        .into_iter()
        .enumerate()
        {
            let x = b.x + 24. + 20.5 * i as f32;
            let enable = !(i == 2 && app.fixed());
            let fill = if (focus || hover) && enable {
                rgb(col)
            } else {
                self.p.choose(0xc9c9cb, 0x606066)
            };
            c.dot(x, y, 6.65, BLACK.a(0.105));
            c.dot(x, y, 6.15, fill);
            if enable {
                let ink = BLACK.a(0.60);
                if hover {
                    let line =
                        |x1, y1, x2, y2| c.line(pt(x + x1, y + y1), pt(x + x2, y + y2), ink, 1.4);
                    match i {
                        0 => {
                            line(-2.9, -2.9, 2.9, 2.9);
                            line(-2.9, 2.9, 2.9, -2.9);
                        }
                        1 => line(-3.75, 0., 3.75, 0.),
                        _ => {
                            line(-3., 1., -3., -3.);
                            line(-3.65, -3., 1., -3.);
                            line(3., -1., 3., 3.);
                            line(3.65, 3., -1., 3.);
                        }
                    }
                }
                self.region(r(x - 9.75, y - 10., 19.5, 20.), act);
            }
        }
    }
    pub(super) fn title(&self, b: Rect, a: App) {
        self.c.ctr(
            a.title(self.s.en()),
            b.row(0., 57.).pad(94., 0.),
            16.,
            self.p.ink,
        )
    }
    pub(super) fn heading(&self, b: Rect, t: &str) {
        self.c.strong(t, b, 16.7, self.p.ink);
    }
    pub(super) fn no_results(&self, b: Rect, icon: &str, msg: &str) {
        self.c
            .sym(icon, b.row(b.h / 2. - 53., 52.), 42., self.p.faint);
        self.c.ctr(msg, b.row(b.h / 2. + 6., 32.), 16., self.p.sub);
    }
    pub(super) fn confirm(&self) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let b = s.screen.centered(384., 204.);
        c.rect(s.screen, BLACK.a(0.16));
        self.panel(b, 27.);
        let recycle = format!(
            "{} {}. {}",
            self.t("Выбрано объектов —", "Selected items —"),
            s.browser.recycle.len(),
            self.t(
                system_text(
                    "Windows дополнительно предупредит, если объект нельзя переместить в Корзину.",
                    "Linux дополнительно предупредит, если объект нельзя переместить в Корзину."
                ),
                system_text(
                    "Windows will prompt again if an item cannot be recycled.",
                    "Linux will prompt again if an item cannot be recycled."
                )
            )
        );
        let (title,body,btn,act)=match s.panel{
            Panel::ConfirmRecycle=>(self.t("Переместить в Корзину?","Move to Trash?"),recycle.as_str(),self.t("В Корзину","Move to Trash"),Act::File(FilesCmd::RecycleNow)),
            Panel::FolderName if s.browser.rename.is_some()=>(self.t("Переименовать","Rename"),"",self.t("Сохранить","Save"),Act::File(FilesCmd::Create)),
            Panel::FolderName=>(self.t("Новая папка","New Folder"),"",self.t("Создать","Create"),Act::File(FilesCmd::Create)),
            Panel::ConfirmClear=>(self.t("Очистить доску?","Clear the board?"),self.t("Все линии на этой доске будут удалены.","All strokes on this board will be removed."),self.t("Очистить","Clear"),Act::Erase),
            _=>(self.t("Вернуть исходный вид?","Reset appearance?"),self.t("Настройки оформления и Dock вернутся к исходным. Заметки, задачи и контакты сохранятся.","Restore the original appearance and Dock. Your notes, reminders and contacts will stay."),self.t("Вернуть","Reset"),Act::Reset)
        };
        c.ctr(title, b.row(16., 40.), 19., p.ink);
        if s.panel == Panel::FolderName {
            self.field(
                b.sub(25., 78., b.w - 50., 36.),
                Field::NewFolder,
                self.t("Имя папки", "Folder name"),
                false,
            );
        } else {
            c.para(body, b.sub(26., 61., b.w - 52., 75.), 14., p.sub);
        }
        self.button(
            b.sub(22., 145., 163., 36.),
            self.t("Отменить", "Cancel"),
            Act::Dismiss,
            false,
        );
        self.button(b.sub(199., 145., 163., 36.), btn, act, true);
    }
}
pub(super) fn sidebar(a: App, b: Rect) -> f32 {
    let w: f32 = match a {
        Settings => 238.,
        Finder => 202.,
        Calendar => 212.,
        Contacts => 240.,
        Notes => 246.,
        Reminders => 222.,
        _ => 0.,
    };
    w.min(b.w * 0.331)
}
