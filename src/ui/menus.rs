use super::*;
use FilesCmd as F;
impl State {
    pub fn menu_items(&self, m: Menu) -> Vec<(String, String, Act)> {
        let s = self;
        let t = |a, b| self.t(a, b);
        let a = s.active().unwrap_or(Finder);
        let pin_label = |path: &std::path::Path| {
            if s.sync_folders() && s.quick.paths.iter().any(|p| same_folder(p, path)) {
                t("Открепить от быстрого доступа", "Unpin from Quick access")
            } else if s.folder_pinned(path) {
                t("Убрать из избранного", "Remove from Favorites")
            } else if s.sync_folders() {
                t("Закрепить в быстром доступе", "Pin to Quick access")
            } else {
                t("Добавить в избранное", "Add to Favorites")
            }
        };
        let mut opts = Vec::new();
        let mut item =
            |title: &str, key: &str, act: Act| opts.push((title.to_string(), key.to_string(), act));
        macro_rules! sep {
            () => {
                item("", "", Act::None)
            };
        }
        match m {
            Menu::Tray => {
                if s.plugins.buttons.is_empty() {
                    item(
                        if s.plugins.tray_pending() {
                            t("Чтение трея…", "Reading tray…")
                        } else {
                            t(
                                system_text("Трей Windows недоступен", "Трей Linux недоступен"),
                                system_text("Windows tray unavailable", "Linux tray unavailable"),
                            )
                        },
                        "",
                        Act::None,
                    );
                }
                for (id, name) in &s.plugins.buttons {
                    item(name, "", Act::TrayItem(*id));
                }
                sep!();
                item(
                    t("Настроить плагины…", "Plugin settings…"),
                    "",
                    Act::Page(Page::Plugins),
                );
            }
            Menu::Apple => {
                item(
                    t("Об этом компьютере", "About This PC"),
                    "",
                    Act::App(About),
                );
                sep!();
                item(
                    t("Системные настройки…", "System Settings…"),
                    "Ctrl ,",
                    Act::App(Settings),
                );
                item(t("Магазин приложений…", "App Store…"), "", Act::App(Store));
                item(
                    t("Приложения", "Applications"),
                    "F4",
                    Act::Panel(Panel::Launchpad),
                );
                sep!();
                item(
                    t("Мониторинг системы", "Activity Monitor"),
                    "",
                    Act::App(Monitor),
                );
                item(
                    t("Открытые окна", "Mission Control"),
                    "F3",
                    Act::Panel(Panel::Mission),
                );
                item(
                    t("Поиск Spotlight", "Spotlight Search"),
                    "Ctrl Space",
                    Act::Panel(Panel::Spotlight),
                );
                sep!();
                if s.shell {
                    item(
                        t("Оболочка и мониторы…", "Shell & displays…"),
                        "",
                        Act::Page(Page::Shell),
                    );
                    item(
                        t(
                            system_text("Все параметры Windows…", "Все параметры Linux…"),
                            system_text("All Windows settings…", "All Linux settings…"),
                        ),
                        system_text("Win I", "Super I"),
                        Act::Page(Page::System),
                    );
                } else {
                    item(
                        if s.full {
                            t("Выйти из полного экрана", "Exit Full Screen")
                        } else {
                            t("На весь экран", "Enter Full Screen")
                        },
                        "F11",
                        Act::Fullscreen,
                    );
                    item(t("Свернуть Luma", "Minimize Luma"), "", Act::Minimize);
                }
                item(
                    t("Питание и сон…", "Power & Sleep…"),
                    "",
                    Act::Open("ms-settings:powersleep"),
                );
                #[cfg(target_os = "linux")]
                item(
                    t("Завершение сеанса…", "Shut Down…"),
                    "Alt F4",
                    Act::Open("luma:power"),
                );
                if !s.shell {
                    item(
                        t(
                            system_text("Параметры Windows…", "Параметры Linux…"),
                            system_text("Windows Settings…", "Linux Settings…"),
                        ),
                        "",
                        Act::Open("ms-settings:"),
                    );
                }
                sep!();
                if s.shell {
                    item(
                        t(
                            system_text("Вернуться в Windows", "Завершить Luma"),
                            system_text("Return to Windows", "Quit Luma"),
                        ),
                        system_text("Ctrl Alt ⌫", "Ctrl Alt Shift Esc"),
                        Act::Quit,
                    );
                } else {
                    item(t("Завершить Luma", "Quit Luma"), "Alt F4", Act::Quit);
                }
            }
            Menu::App => {
                if s.shell
                    && let Some(h) = s.external
                    && let Some(fg) = s.tasks.iter().find(|v| v.hwnd == h)
                {
                    item(&s.front_name, "", Act::Task(h));
                    sep!();
                    for task in s
                        .tasks
                        .iter()
                        .filter(|v| v.pid == fg.pid || !v.file.is_empty() && v.file == fg.file)
                        .take(8)
                    {
                        item(
                            &task.title,
                            if h == task.hwnd { "✓" } else { "" },
                            Act::Task(task.hwnd),
                        );
                    }
                    sep!();
                    item(
                        t("Свернуть", "Minimize"),
                        "",
                        Act::Manage(h, WindowCommand::Minimize),
                    );
                    item(
                        t("Развернуть или восстановить", "Zoom or restore"),
                        "",
                        Act::Manage(h, WindowCommand::Zoom),
                    );
                    item(
                        t("Закрыть окно", "Close window"),
                        "Alt F4",
                        Act::Manage(h, WindowCommand::Close),
                    );
                    return opts;
                }
                item(
                    &format!("{} {}", t("Открыть", "Open"), a.title(s.en())),
                    "",
                    Act::App(a),
                );
                item(t("Настройки…", "Settings…"), "Ctrl ,", Act::App(Settings));
                sep!();
                item(
                    t("Скрыть все окна", "Hide All Windows"),
                    "F10",
                    Act::HideAll,
                );
                if let Some(a) = s.active() {
                    item(
                        &format!("{} {}", t("Закрыть", "Close"), a.title(s.en())),
                        "Ctrl W",
                        Act::Close(a),
                    );
                }
                if !s.shell {
                    item(t("Завершить Luma", "Quit Luma"), "Alt F4", Act::Quit);
                }
            }
            Menu::File => {
                item(
                    t("Открыть Finder", "Open Finder"),
                    "Ctrl N",
                    Act::App(Finder),
                );
                item(t("Новая заметка", "New Note"), "", Act::AddNote);
                item(
                    t("Новое напоминание", "New Reminder"),
                    "",
                    Act::App(Reminders),
                );
                if a == Finder {
                    item(
                        t("Новая папка…", "New Folder…"),
                        "Ctrl Shift N",
                        Act::File(F::New),
                    );
                    if s.finder.picked().is_some() {
                        item(t("Открыть", "Open"), "Enter", Act::File(F::Open));
                        item(
                            t("Быстрый просмотр", "Quick Look"),
                            "Space",
                            Act::File(F::Quick),
                        );
                    }
                }
                sep!();
                item(
                    t("Загрузки", "Downloads"),
                    "",
                    Act::File(F::RevealDownloads),
                );
                if s.active().is_some() {
                    item(t("Закрыть окно", "Close Window"), "Ctrl W", Act::Close(a));
                }
            }
            Menu::Edit => {
                for (label, key, act) in [
                    (t("Отменить", "Undo"), "Ctrl Z", Edit::Undo),
                    (t("Повторить", "Redo"), "Ctrl Y", Edit::Redo),
                    (t("Вырезать", "Cut"), "Ctrl X", Edit::Cut),
                    (t("Скопировать", "Copy"), "Ctrl C", Edit::Copy),
                    (t("Вставить", "Paste"), "Ctrl V", Edit::Paste),
                    (t("Выбрать всё", "Select All"), "Ctrl A", Edit::All),
                ] {
                    if act == Edit::Cut {
                        sep!();
                    }
                    item(
                        label,
                        key,
                        if s.work.editor.focus.is_some()
                            || s.shell
                                && a == Finder
                                && matches!(act, Edit::Copy | Edit::Cut | Edit::Paste | Edit::All)
                        {
                            Act::Edit(act)
                        } else if act == Edit::Copy && a == Finder && s.finder.picked().is_some() {
                            Act::File(F::Copy)
                        } else {
                            Act::None
                        },
                    );
                }
            }
            Menu::View => {
                item(
                    t("В виде значков", "As Icons"),
                    "Ctrl 1",
                    Act::File(F::Grid(true)),
                );
                item(t("Списком", "As List"), "Ctrl 2", Act::File(F::Grid(false)));
                item(
                    t("Показать скрытые файлы", "Show Hidden Files"),
                    if s.pref.hidden_files { "✓" } else { "" },
                    Act::Toggle(Toggle::Hidden),
                );
                sep!();
                item(t("Обои…", "Wallpaper…"), "", Act::Page(Page::Wallpaper));
                item(
                    t("Оформление…", "Appearance…"),
                    "",
                    Act::Page(Page::Appearance),
                );
                item(t("Полный экран", "Full Screen"), "F11", Act::Fullscreen);
            }
            Menu::Go => {
                item(
                    t("Перейти к папке…", "Go to Folder…"),
                    "Ctrl L",
                    Act::File(F::Address),
                );
                sep!();
                for i in 0..s.folders.len().min(12) {
                    item(&s.folder_label(i), "", Act::File(F::Sidebar(i)));
                }
                sep!();
                item(
                    t("Приложения", "Applications"),
                    "F4",
                    Act::Panel(Panel::Launchpad),
                );
            }
            Menu::Window => {
                if s.shell
                    && let Some(h) = s.external
                {
                    item(
                        t("Свернуть", "Minimize"),
                        "",
                        Act::Manage(h, WindowCommand::Minimize),
                    );
                    item(
                        t("Развернуть или восстановить", "Zoom or restore"),
                        "",
                        Act::Manage(h, WindowCommand::Zoom),
                    );
                    sep!();
                } else if let Some(a) = s.active() {
                    item(t("Свернуть", "Minimize"), "Ctrl M", Act::Fold(a));
                    if !a.fixed() {
                        item(t("Масштабировать", "Zoom"), "", Act::Max(a));
                        item(
                            t("Слева на экране", "Tile Window Left"),
                            "",
                            Act::Tile(a, true),
                        );
                        item(
                            t("Справа на экране", "Tile Window Right"),
                            "",
                            Act::Tile(a, false),
                        );
                    }
                    sep!();
                }
                item(
                    t("Показать рабочий стол", "Show Desktop"),
                    "F10",
                    Act::HideAll,
                );
                item("Mission Control", "F3", Act::Panel(Panel::Mission));
                sep!();
                if s.shell {
                    for task in s.tasks.iter().take(7) {
                        item(
                            &task.title,
                            if s.external == Some(task.hwnd) {
                                "✓"
                            } else if task.minimized {
                                "–"
                            } else {
                                ""
                            },
                            Act::Task(task.hwnd),
                        );
                    }
                }
                for w in s.wins.iter().rev().take(if s.shell { 5 } else { 10 }) {
                    item(
                        w.app.title(s.en()),
                        if s.active() == Some(w.app) {
                            "✓"
                        } else if w.minimized {
                            "–"
                        } else {
                            ""
                        },
                        Act::Focus(w.app),
                    );
                }
            }
            Menu::Help => {
                item(t("Справка Luma", "Luma Help"), "F1", Act::App(Help));
                item(
                    t("Сочетания клавиш", "Keyboard Shortcuts"),
                    "",
                    Act::Page(Page::Keyboard),
                );
                item(
                    t("Об этом компьютере", "About This PC"),
                    "",
                    Act::App(About),
                );
            }
            Menu::Desktop => {
                if s.shell && s.wall_meta.is_some_and(|meta| meta.3) {
                    item(
                        if s.pref.pause_wallpaper {
                            t("Продолжить анимацию обоев", "Play wallpaper")
                        } else {
                            t("Приостановить обои", "Pause wallpaper")
                        },
                        "",
                        Act::Toggle(Toggle::WallpaperPause),
                    );
                }
                if s.shell {
                    item(
                        t("Открыть в Finder", "Open in Finder"),
                        "",
                        Act::File(F::Sidebar(1)),
                    );
                    item(t("Вставить", "Paste"), "Ctrl V", Act::File(F::PasteFiles));
                }
                item(t("Новая папка…", "New Folder…"), "", Act::File(F::New));
                if !s.shell {
                    item(
                        t("Открыть рабочий стол", "Open Desktop"),
                        "",
                        Act::File(F::Sidebar(1)),
                    );
                }
                sep!();
                item(
                    if s.pref.show_desktop {
                        t("Скрыть все значки", "Hide Desktop Icons")
                    } else {
                        t("Показать все значки", "Show Desktop Icons")
                    },
                    "",
                    Act::Toggle(Toggle::Desktop),
                );
                if !s.pref.hidden_desktop_items.is_empty() {
                    item(
                        t("Вернуть скрытые значки", "Restore Hidden Icons"),
                        &s.pref.hidden_desktop_items.len().to_string(),
                        Act::File(F::RestoreDesktopItems(None)),
                    );
                }
                item(
                    t("Изменить виджеты…", "Edit Widgets…"),
                    "",
                    Act::Page(Page::Widgets),
                );
                item(
                    t("Изменить обои…", "Change Wallpaper…"),
                    "",
                    Act::Page(Page::Wallpaper),
                );
                item(
                    t("Настроить Dock…", "Dock Settings…"),
                    "",
                    Act::Page(Page::Dock),
                );
                item(
                    t("Настройки дисплея…", "Display Settings…"),
                    "",
                    Act::Page(Page::Display),
                );
                sep!();
                item(
                    t("Системные настройки…", "System Settings…"),
                    "Ctrl ,",
                    Act::App(Settings),
                );
            }
            Menu::Launcher | Menu::Dock => {
                let icon = s.menu_target;
                if icon != Icon::Empty {
                    item(
                        &format!("{} {}", t("Открыть", "Open"), s.title(icon)),
                        "",
                        Act::Launch(icon),
                    );
                    if !matches!(icon, Icon::Local(Finder | Apps | Trash | Downloads)) {
                        item(
                            if s.pinned(icon) {
                                t("Убрать из Dock", "Remove from Dock")
                            } else {
                                t("Закрепить в Dock", "Pin to Dock")
                            },
                            "",
                            Act::Pin(icon),
                        );
                    }
                    if s.shell && matches!(icon, Icon::Link(_) | Icon::Task(_)) {
                        let tasks: Vec<_> = s
                            .tasks
                            .iter()
                            .filter(|task| match icon {
                                Icon::Link(i) => s
                                    .programs
                                    .get(i)
                                    .is_some_and(|link| matches_task(link, task)),
                                Icon::Task(h) => s
                                    .tasks
                                    .iter()
                                    .find(|t| t.hwnd == h)
                                    .is_some_and(|t| same_program(t, task)),
                                _ => false,
                            })
                            .take(8)
                            .collect();
                        if let Some(active) = tasks
                            .iter()
                            .find(|t| Some(t.hwnd) == s.external)
                            .or_else(|| tasks.first())
                        {
                            sep!();
                            for t in &tasks {
                                item(
                                    &t.title,
                                    if Some(t.hwnd) == s.external {
                                        "✓"
                                    } else if t.minimized {
                                        "–"
                                    } else {
                                        ""
                                    },
                                    Act::Task(t.hwnd),
                                );
                            }
                            sep!();
                            if !active.minimized {
                                item(
                                    t("Свернуть окно", "Minimize window"),
                                    "",
                                    Act::Manage(active.hwnd, WindowCommand::Minimize),
                                );
                            }
                            item(
                                t("Закрыть окно", "Close window"),
                                "",
                                Act::Manage(active.hwnd, WindowCommand::Close),
                            );
                        }
                    }
                    if let Icon::Local(a) = icon {
                        if matches!(
                            a,
                            Browser
                                | Messages
                                | Mail
                                | Maps
                                | Camera
                                | Phone
                                | Photos
                                | Music
                                | Videos
                                | Slides
                                | Sheets
                                | Pages
                                | Store
                                | Games
                                | Devices
                        ) {
                            item(
                                t("Назначить программу…", "Assign Application…"),
                                "",
                                Act::Panel(Panel::Bind(a)),
                            );
                        }
                        if s.win(a).is_some() {
                            item(t("Закрыть окно", "Close Window"), "", Act::Close(a));
                        }
                        if a == Downloads {
                            item(
                                t("Открыть в Finder", "Open in Finder"),
                                "",
                                Act::File(F::RevealDownloads),
                            );
                        }
                    }
                    sep!();
                }
                item(
                    t(
                        system_text("Показывать окна Windows", "Показывать окна Linux"),
                        system_text("Show running Windows tasks", "Show running Linux tasks"),
                    ),
                    if s.pref.recent { "✓" } else { "" },
                    Act::Toggle(Toggle::Recent),
                );
                item(
                    t("Скрывать Dock", "Automatically Hide Dock"),
                    if s.pref.hide { "✓" } else { "" },
                    Act::Toggle(Toggle::Hide),
                );
                item(
                    t("Настройки Dock…", "Dock Settings…"),
                    "",
                    Act::Page(Page::Dock),
                );
            }
            Menu::FolderLink => {
                if let Some(path) = &s.menu_folder {
                    item(t("Открыть", "Open"), "", Act::File(F::Open));
                    if s.sync_folders() || !s.folders.contains(path) {
                        item(pin_label(path), "", Act::File(F::Pin));
                    }
                }
            }
            Menu::FileItem => {
                if s.shell {
                    let selected = s.file_source();
                    if let Some(path) = &s.menu_folder
                        && (s.sync_folders() || !s.folders.contains(path))
                    {
                        item(pin_label(path), "", Act::File(F::Pin));
                        sep!();
                    }
                    if let Some(f) = selected.picked() {
                        item(t("Открыть", "Open"), "Enter", Act::File(F::Open));
                        if f.kind == Kind::Dir {
                            item(
                                t("Открыть в новой вкладке", "Open in new tab"),
                                "",
                                Act::File(F::OpenTab),
                            );
                        } else {
                            item(
                                t("Открыть с помощью…", "Open with…"),
                                "",
                                Act::File(F::OpenWith),
                            );
                        }
                        item(
                            t("Быстрый просмотр", "Quick Look"),
                            "Space",
                            Act::File(F::Quick),
                        );
                        if crate::wallpaper::supported(&f.path) {
                            item(
                                t("Сделать обоями", "Set as wallpaper"),
                                "",
                                Act::File(F::SetWallpaper),
                            );
                        }
                        if s.on_desktop {
                            sep!();
                            item(
                                t("Скрыть с рабочего стола", "Hide from Desktop"),
                                "",
                                Act::File(F::HideDesktopItems),
                            );
                            item(
                                t("Скрыть все значки", "Hide all desktop icons"),
                                "",
                                Act::Toggle(Toggle::Desktop),
                            );
                        }
                        sep!();
                        item(t("Копировать", "Copy"), "Ctrl C", Act::File(F::CopyFiles));
                        item(t("Вырезать", "Cut"), "Ctrl X", Act::File(F::CutFiles));
                        item(
                            t("Скопировать путь", "Copy path"),
                            "Ctrl Shift C",
                            Act::File(F::Copy),
                        );
                        if selected.selected_set.len() <= 1 {
                            item(t("Переименовать…", "Rename…"), "F2", Act::File(F::Rename));
                        }
                        item(
                            t("В Корзину…", "Move to Trash…"),
                            "Del",
                            Act::File(F::Recycle),
                        );
                        sep!();
                    }
                    item(t("Вставить", "Paste"), "Ctrl V", Act::File(F::PasteFiles));
                    if !s.on_desktop {
                        item(
                            t("Новая папка…", "New folder…"),
                            "Ctrl Shift N",
                            Act::File(F::New),
                        );
                        item(
                            t("Новая вкладка", "New tab"),
                            "Ctrl T",
                            Act::File(F::AddTab),
                        );
                        item(t("Обновить", "Refresh"), "F5", Act::File(F::Refresh));
                        item(
                            t(
                                system_text("Открыть в Проводнике", "В файловом менеджере"),
                                system_text("Open in Explorer", "Open in file manager"),
                            ),
                            "",
                            Act::File(F::Explorer),
                        );
                    }
                    item(
                        t("Свойства…", "Properties…"),
                        "Alt Enter",
                        Act::File(F::Properties),
                    );
                    return opts;
                }
                if s.finder.picked().is_some() {
                    item(t("Открыть", "Open"), "Enter", Act::File(F::Open));
                    item(
                        t("Быстрый просмотр", "Quick Look"),
                        "Space",
                        Act::File(F::Quick),
                    );
                    item(
                        t("Скопировать путь", "Copy Path"),
                        "Ctrl C",
                        Act::File(F::Copy),
                    );
                    sep!();
                }
                item(t("Новая папка…", "New Folder…"), "", Act::File(F::New));
                item(
                    t(
                        system_text("Открыть в Проводнике", "В файловом менеджере"),
                        system_text("Open in Explorer", "Open in file manager"),
                    ),
                    "",
                    Act::File(F::Explorer),
                );
                if let Some(path) = &s.menu_folder {
                    item(pin_label(path), "", Act::File(F::Pin));
                }
            }
            Menu::Sort => {
                for (name, sort) in [
                    (t("Имя", "Name"), Sort::Name),
                    (t("Дата изменения", "Date Modified"), Sort::Modified),
                    (t("Размер", "Size"), Sort::Size),
                ] {
                    item(
                        name,
                        if sort == s.finder.sort { "✓" } else { "" },
                        Act::File(F::Sort(sort)),
                    );
                }
            }
        }
        opts
    }
}
impl Ui<'_> {
    pub(super) fn menu(&self, m: Menu) {
        let c = self.c;
        let s = self.s;
        let p = &self.p;
        let opts = s.menu_items(m);
        let w = opts
            .iter()
            .map(|(name, key, _)| c.width(name, 14.5, Normal) + c.width(key, 13., Normal) + 62.)
            .fold(210f32, f32::max)
            .min(352.);
        let h = opts
            .iter()
            .map(|o| if o.0.is_empty() { 11. } else { 29. })
            .sum::<f32>()
            + 12.;
        let (x, y) = match m {
            Menu::Dock if s.pref.side == 1 => (s.anchor.end() + 5., s.anchor.cy() - h * 0.5),
            Menu::Dock if s.pref.side == 2 => (s.anchor.x - w - 5., s.anchor.cy() - h * 0.5),
            Menu::Dock => (s.anchor.cx() - w / 2., s.anchor.y - h - 7.),
            Menu::Edit if s.anchor.h < 3. => (s.anchor.x, s.anchor.y),
            Menu::Desktop | Menu::FileItem | Menu::FolderLink | Menu::Launcher => {
                (s.pointer_anchor().x, s.pointer_anchor().y)
            }
            Menu::Sort => (s.anchor.x - w + 25., s.anchor.bot() + 6.),
            _ => (s.anchor.x + 1., 34.),
        };
        let b = r(x, y, w, h).keep_in(s.screen.inset(5.));
        self.panel(b, 16.);
        let mut y = b.y + 6.;
        for (idx, (name, key, act)) in opts.into_iter().enumerate() {
            if name.is_empty() {
                c.rect(r(b.x + 13., y + 5., w - 26., 0.9), p.line);
                y += 11.;
                continue;
            }
            let row = r(b.x + 6., y, w - 12., 29.);
            y += 29.;
            let active =
                s.nav.map_or_else(|| row.contains(s.pointer), |i| i == idx) && act != Act::None;
            if active {
                c.round(row, 8., p.tint);
            }
            let kw = if key.is_empty() {
                0.
            } else {
                c.width(&key, 13., Normal) + 12.
            };
            c.txt(
                &name,
                row.sub(12., 0., row.w - 23. - kw, row.h),
                14.5,
                if active {
                    WHITE
                } else if act == Act::None {
                    p.faint
                } else {
                    p.ink
                },
            );
            c.right(
                &key,
                row.pad(10., 0.),
                13.,
                if active { WHITE.a(0.9) } else { p.sub },
            );
            self.region(row, act);
        }
    }
    pub(super) fn quick_panel(&self) {
        let s = self.s;
        let c = self.c;
        let p = &self.p;
        let t = |a, b| self.t(a, b);
        let h = match s.panel {
            Panel::Center => 508.,
            Panel::Battery => 184.,
            Panel::Network => 175.,
            Panel::Sound => 132.,
            _ => 500.,
        };
        let b = r(s.screen.w - 371., 39., 356., h);
        self.panel(b, 28.);
        let card = |z: Rect| {
            if self.material(Surface::Menu).is_some() {
                let contrast = s.pref.style.contrast;
                let op = if contrast {
                    0.8
                } else if p.dark {
                    0.42
                } else {
                    0.36
                };
                c.round(z, 19., p.raised.a(op));
                self.glass_control(z, 19.);
            } else {
                c.round(z, 19., p.raised.a(if p.dark { 0.55 } else { 0.68 }));
            }
            c.rim(z, 19., WHITE.a(0.15), 1.);
        };
        let quick = |z: Rect, name: &str, sub: &str, ico: &str, col: Color, act: Act| {
            if self.over(z, act) {
                c.round(z.inset(2.), 14., p.hover)
            }
            let icon = z.sub(10., (z.h - 34.) / 2., 34., 34.);
            c.round(icon, 17., col);
            c.sym(ico, icon, 18., WHITE);
            c.strong(
                name,
                z.sub(
                    53.,
                    if sub.is_empty() { 0. } else { z.h * 0.5 - 20. },
                    z.w - 57.,
                    if sub.is_empty() { z.h } else { 21. },
                ),
                13.7,
                p.ink,
            );
            if !sub.is_empty() {
                c.txt(sub, z.sub(53., z.h * 0.5 - 1., z.w - 58., 19.), 12., p.sub);
            }
            self.region(z, act);
        };
        let meter =
            |z: Rect, name: &str, ico: &str, value: f32, slide: Slide, act: Act, link: Page| {
                card(z);
                let value = s
                    .slider_preview(slide, None)
                    .map(|x| slide.value(x))
                    .unwrap_or(value);
                let head = z.sub(15., 4., z.w - 31., 26.);
                c.strong(name, head, 13.7, p.ink);
                c.right(&format!("{:.0}%", value * 100.), head, 12.5, p.sub);
                self.region(head, Act::Page(link));
                let track = z.sub(13., 33., z.w - 26., 28.);
                c.round(track, 15., p.ink.a(0.17));
                c.mask(track, 14., 1.);
                c.rect(track.sub(0., 0., track.w * value, track.h), WHITE);
                c.unmask();
                c.rim(track, 14., BLACK.a(0.09), 0.9);
                self.region(track, Act::Slide(slide));
                let icon = track.sub(4., 0., 26., 28.);
                c.sym(
                    ico,
                    icon,
                    15.,
                    if value > 0.1 { rgb(0x686b70) } else { p.sub },
                );
                self.region(icon, act);
            };
        let st = &s.status;
        let net = if st.online {
            t("Подключено", "Connected")
        } else {
            t("Нет сети", "Offline")
        };
        let audio = if st.muted || st.sound == 0. {
            "\u{e74f}"
        } else {
            "\u{e767}"
        };
        let muted = if st.muted { 0. } else { st.sound };
        let blue = rgb(0x0084ff);
        let gray = rgb(0x898d9a);
        match s.panel {
            Panel::Center => {
                let big = b.sub(13., 13., 164., 161.);
                card(big);
                quick(
                    big.row(2., 52.),
                    "Wi-Fi",
                    net,
                    "\u{e701}",
                    if st.online { blue } else { gray },
                    Act::Panel(Panel::Network),
                );
                quick(
                    big.row(54., 52.),
                    "Bluetooth",
                    t("Устройства", "Devices"),
                    "\u{e702}",
                    blue,
                    Act::Page(Page::Bluetooth),
                );
                quick(
                    big.row(106., 52.),
                    t("Сеть", "Network"),
                    system_text("Windows", "Linux"),
                    "\u{e774}",
                    gray,
                    Act::Open("ms-settings:network-status"),
                );
                let focus = b.sub(186., 13., 157., 75.);
                card(focus);
                quick(
                    focus,
                    t("Фокус", "Focus"),
                    if s.pref.focus {
                        t("Включён", "On")
                    } else {
                        t("Выключен", "Off")
                    },
                    "\u{e708}",
                    if s.pref.focus { rgb(0x7852ed) } else { gray },
                    Act::Toggle(Toggle::Focus),
                );
                for (i, (ico, label, act, on)) in [
                    (
                        "\u{e790}",
                        t("Тема", "Theme"),
                        Act::Theme(if p.dark { 0 } else { 1 }),
                        p.dark,
                    ),
                    (
                        "\u{e706}",
                        t("Тепло", "Warm"),
                        Act::Toggle(Toggle::Warm),
                        s.pref.warm,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let z = b.sub(186. + 83. * i as f32, 98., 74., 76.);
                    card(z);
                    if self.over(z, act) {
                        c.round(z, 19., p.hover);
                    }
                    c.sym(ico, z.row(8., 34.), 22., if on { p.tint } else { p.ink });
                    c.ctr(label, z.row(42., 23.), 12., p.ink);
                    self.region(z, act);
                }
                let light = b.sub(13., 184., 330., 73.);
                if let Some(value) = s.brightness.average() {
                    meter(
                        light,
                        t("Яркость экрана", "Display Brightness"),
                        "\u{e706}",
                        value,
                        Slide::Brightness(None),
                        Act::Page(Page::Display),
                        Page::Display,
                    );
                } else {
                    card(light);
                    c.strong(
                        t("Яркость экрана", "Display Brightness"),
                        light.sub(15., 5., 300., 26.),
                        13.7,
                        p.ink,
                    );
                    c.txt(
                        if s.brightness.loading() {
                            t("Проверка мониторов…", "Checking displays…")
                        } else {
                            t(
                                "Недоступно · Настройки дисплеев",
                                "Unavailable · Display settings",
                            )
                        },
                        light.sub(15., 32., 300., 28.),
                        13.,
                        p.sub,
                    );
                    self.region(light, Act::Page(Page::Display));
                }
                meter(
                    b.sub(13., 267., 330., 73.),
                    t("Звук", "Sound"),
                    audio,
                    muted,
                    Slide::Volume,
                    Act::Mute,
                    Page::Sound,
                );
                let track = b.sub(13., 350., 330., 68.);
                card(track);
                self.player(track);
                for (i, a) in [Clock, Calculator, Notes, Settings].into_iter().enumerate() {
                    let z = b.sub(13. + i as f32 * 85., 428., 75., 66.);
                    card(z);
                    if self.over(z, Act::App(a)) {
                        c.round(z, 19., p.hover);
                    }
                    self.app_icon(Icon::Local(a), z.sq(35.));
                    self.region(z, Act::App(a));
                }
            }
            Panel::Network => {
                quick(
                    b.sub(9., 9., 338., 64.),
                    t("Подключение к сети", "Network"),
                    net,
                    "\u{e701}",
                    if st.online { blue } else { gray },
                    Act::Page(Page::Network),
                );
                self.button(
                    b.sub(18., 77., 320., 34.),
                    t("Доступные сети Wi-Fi…", "Available Wi-Fi networks…"),
                    Act::Open("ms-settings:network-wifi"),
                    false,
                );
                self.button(
                    b.sub(18., 122., 320., 34.),
                    t("Настройки сети…", "Network Settings…"),
                    Act::Page(Page::Network),
                    false,
                );
            }
            Panel::Sound => {
                meter(
                    b.sub(13., 13., 330., 73.),
                    t("Звук", "Sound"),
                    audio,
                    muted,
                    Slide::Volume,
                    Act::Mute,
                    Page::Sound,
                );
                self.button(
                    b.sub(13., 92., 330., 28.),
                    t("Настройки звука…", "Sound Settings…"),
                    Act::Page(Page::Sound),
                    false,
                );
            }
            Panel::Battery => {
                c.strong(
                    t("Аккумулятор", "Battery"),
                    b.sub(22., 12., 260., 34.),
                    17.,
                    p.ink,
                );
                let n = st.battery.unwrap_or(100);
                c.right(&format!("{n}%"), b.sub(226., 12., 106., 34.), 16., p.sub);
                c.round(b.sub(22., 57., 310., 13.), 7., p.inset);
                c.round(
                    b.sub(22., 57., 310. * n as f32 / 100., 13.),
                    7.,
                    rgb(0x34c759),
                );
                c.txt(
                    if st.ac {
                        t("Подключено питание", "Power adapter connected")
                    } else {
                        t("Питание от аккумулятора", "On battery power")
                    },
                    b.sub(22., 76., 310., 30.),
                    14.,
                    p.sub,
                );
                self.button(
                    b.sub(18., 125., 320., 36.),
                    t("Настройки аккумулятора…", "Battery Settings…"),
                    Act::Page(Page::Power),
                    false,
                );
            }
            _ => {
                let today = s.work.today;
                c.strong(
                    t("Сегодня", "Today"),
                    b.sub(22., 12., 168., 38.),
                    21.,
                    p.ink,
                );
                c.right(
                    &s.time.clock(s.pref.time24, false),
                    b.sub(180., 12., 150., 38.),
                    19.,
                    p.sub,
                );
                let cal = b.sub(13., 59., 330., 275.);
                card(cal);
                self.month_grid(cal.inset(12.), today, true);
                let reminders = b.sub(13., 345., 330., 141.);
                card(reminders);
                let head = reminders.sub(15., 6., 294., 32.);
                c.strong(t("Напоминания", "Reminders"), head, 15., p.ink);
                c.sym(
                    "\u{e710}",
                    head.sub(head.w - 19., 0., 24., 32.),
                    14.,
                    p.tint,
                );
                self.region(head, Act::App(Reminders));
                let mut n = 0;
                for (i, task) in s
                    .pref
                    .todos
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| !v.done && (v.date.is_empty() || v.date == today.key()))
                    .take(3)
                {
                    let row = reminders.sub(15., 39. + n as f32 * 30., 300., 30.);
                    c.rim(row.sub(0., 7., 16., 16.), 8., p.sub, 1.1);
                    c.txt(&task.text, row.sub(24., 0., 274., 30.), 14., p.ink);
                    self.region(row, Act::Todo(i));
                    n += 1;
                }
                if n == 0 {
                    c.ctr(
                        t("Нет напоминаний", "No reminders"),
                        reminders.row(50., 45.),
                        14.,
                        p.faint,
                    );
                }
            }
        }
    }
}
impl State {
    fn pointer_anchor(&self) -> Point {
        pt(self.anchor.x, self.anchor.y)
    }
}

impl Ui<'_> {
    pub(super) fn player(&self, b: Rect) {
        use crate::media::Transport;
        let s = self.s;
        let t = &s.track;
        let p = &self.p;
        let c = self.c;
        let art = b.sub(11., (b.h - 43.) / 2., 43., 43.);
        self.app_icon(Icon::Local(Music), art);
        let label = b.sub(65., 0., b.w - 191., b.h);
        let name = if t.title.is_empty() {
            self.t("Музыка", "Music")
        } else {
            &t.title
        };
        let sub = if !t.available {
            self.t("Нет активного трека", "Not playing")
        } else if t.artist.is_empty() {
            system_text("Windows", "Linux")
        } else {
            &t.artist
        };
        c.strong(name, label.row(b.h / 2. - 22., 23.), 14., p.ink);
        c.txt(sub, label.row(b.h / 2. + 1., 21.), 12.5, p.sub);
        self.region(b.sub(0., 0., b.w - 122., b.h), Act::App(Music));
        for (i, (ico, action)) in [
            ("\u{e892}", Transport::Prev),
            (
                if t.playing { "\u{e769}" } else { "\u{e768}" },
                Transport::Toggle,
            ),
            ("\u{e893}", Transport::Next),
        ]
        .into_iter()
        .enumerate()
        {
            let z = b.sub(b.w - 121. + i as f32 * 37., (b.h - 36.) / 2., 36., 36.);
            if t.supports(action) {
                let act = Act::Media(action);
                if self.over(z, act) {
                    c.round(z, 18., p.hover);
                }
                c.sym(ico, z, if i == 1 { 19. } else { 15. }, p.ink);
                self.region(z, act);
            } else {
                c.sym(ico, z, if i == 1 { 19. } else { 15. }, p.faint);
            }
        }
    }
}
