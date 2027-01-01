use crate::{data::*, files::*, geom::*, model::*, tools::*};
#[cfg(windows)]
use std::path::Path;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
impl State {
    pub fn show_panel(&mut self, panel: Panel, anchor: Rect) {
        if self.panel == Panel::Downloads {
            self.schedule_thumbnail_sweep();
        }
        self.nav = None;
        self.anchor = anchor;
        self.panel = panel;
        if panel == Panel::Menu(Menu::Tray) {
            // Explorer's own flyout must receive hover and context clicks.
            // A full-screen Luma menu would cover it and steal focus.
            #[cfg(windows)]
            {
                self.panel = Panel::Closed;
            }
            self.tray_action(None);
        }
        if panel == Panel::Launchpad {
            self.plugins.reset_page();
        }
        if panel != Panel::Menu(Menu::Launcher) {
            self.panel_since = Instant::now();
        }
        if matches!(panel, Panel::Spotlight | Panel::Mission) {
            self.effects.push(Effect::RefreshTasks);
        }
        if panel == Panel::Center {
            self.effects
                .push(Effect::Job(Job::Media(crate::media::Transport::Read)));
        }
        if panel.search() {
            self.search = Search {
                cols: self.search.cols,
                capacity: self.search.capacity.max(1),
                ..Default::default()
            };
            self.set_offset(Scroll::Apps, 0.);
            self.focus_field(Field::Query, false);
        } else if !matches!(panel, Panel::Menu(_)) {
            if matches!(
                self.work.editor.focus,
                Some(Field::Query | Field::NewFolder)
            ) {
                self.work.editor = Editor::default();
            }
            if panel == Panel::Today {
                self.work.today = self.time.day;
            }
            if panel == Panel::Mission {
                self.set_offset(Scroll::Tasks, 0.);
            }
            if panel == Panel::Downloads {
                self.set_offset(Scroll::Stack, 0.);
                if let Some(path) = self.folders.get(3).cloned() {
                    self.read(Downloads, path, false);
                }
            }
        }
    }
    pub fn dismiss(&mut self) {
        self.nav = None;
        if self.panel == Panel::Downloads {
            self.schedule_thumbnail_sweep();
        }
        self.panel = Panel::Closed;
        if matches!(
            self.work.editor.focus,
            Some(Field::Query | Field::NewFolder)
        ) {
            self.work.editor = Editor::default();
        }
    }
    pub fn focus_win(&mut self, a: App) {
        if self.shell {
            self.request_focus = Some(a);
        }
        if self.leaving.as_ref().is_some_and(|v| v.win.app == a) {
            self.leaving = None;
        }
        let prev = self.active();
        self.dismiss();
        if prev != Some(a) {
            self.work.editor = Editor::default();
        }
        if let Some(idx) = self.wins.iter().position(|w| w.app == a) {
            let mut w = self.wins.remove(idx);
            if w.minimized {
                w.start = Instant::now();
                w.minimized = false;
            }
            self.wins.push(w);
            self.on_desktop = false;
        }
    }
    pub fn open_win(&mut self, a: App) {
        if self.shell {
            self.request_focus = Some(a);
        }
        self.dismiss();
        self.on_desktop = false;
        self.leaving = None;
        if self.win(a).is_some() {
            self.focus_win(a);
            return;
        }
        self.work.editor = Editor::default();
        let bounds = self.work_area();
        let (w, h) = a.size();
        let off = self.wins.iter().filter(|w| !w.minimized).count() % 6;
        let amount = [0., 33., -32., 62., -67., 96.][off];
        let b = bounds
            .centered(w, h)
            .shift(amount, amount * 0.72)
            .keep_in(bounds);
        let origin = self
            .dock_items
            .iter()
            .find(|(i, _)| *i == Icon::Local(a))
            .map(|(_, v)| v.mid())
            .unwrap_or(b.mid());
        self.wins.push(Window {
            app: a,
            b,
            previous: None,
            tile: None,
            minimized: false,
            start: Instant::now(),
            origin,
        });
        self.order.retain(|x| *x != a);
        self.order.push(a);
        match a {
            Finder if self.finder.path.as_os_str().is_empty() => {
                if let Some(p) = self.folders.first().cloned() {
                    self.read(Finder, p, false);
                }
            }
            Notes => {
                if self.pref.notes.is_empty() {
                    self.add_note();
                } else {
                    self.focus_field(Field::Note, false);
                }
            }
            Browser => self.focus_field(Field::Web, true),
            Reminders => self.focus_field(Field::Todo, false),
            Photos | Music | Videos => {
                if a == Music {
                    self.effects
                        .push(Effect::Job(Job::Media(crate::media::Transport::Read)));
                }
                self.library = Folder {
                    ticket: self.library.ticket,
                    ..Default::default()
                };
                let idx = match a {
                    Photos => 4,
                    Music => 5,
                    _ => 6,
                };
                if let Some(p) = self.folders.get(idx).cloned() {
                    self.read(a, p, true);
                }
            }
            _ => (),
        }
    }
    fn close_win(&mut self, a: App, fold: bool) {
        if self.request_focus == Some(a) {
            self.request_focus = None;
        }
        if matches!(a, Finder | Photos | Music | Videos | Preview) && !fold {
            self.schedule_thumbnail_sweep();
        }
        if !self.demo
            && (!self.shell || self.plugins.active(2))
            && self.pref.motion
            && self.pref.use_animations
            && let Some(w) = self.win(a).filter(|w| !w.minimized)
        {
            let mut win = w.clone();
            let target = if fold {
                self.dock_items
                    .iter()
                    .find(|v| v.0 == Icon::Local(a))
                    .map(|v| v.1)
                    .unwrap_or_else(|| self.dock_area.sq(34.))
            } else {
                win.b.centered(win.b.w * 0.94, win.b.h * 0.94)
            };
            win.start = Instant::now() - Duration::from_secs(1);
            self.leaving = Some(Leaving {
                win,
                fold,
                target,
                at: Instant::now(),
            });
        }
        if self.active() == Some(a) {
            self.work.editor = Editor::default();
        }
        if fold {
            if let Some(w) = self.window_mut(a) {
                w.minimized = true;
            }
        } else {
            self.wins.retain(|w| w.app != a);
            self.order.retain(|x| *x != a);
            if a == Preview {
                self.work.quick = None;
                self.work.preview.clear();
            }
            if a == Settings {
                self.settings.filter.clear();
            }
        }
        if self.wins.iter().all(|w| w.minimized) {
            self.on_desktop = true;
        }
    }
    fn launch_local(&mut self, a: App) {
        if a == Finder && self.windows_folders() {
            self.launch_app(Finder);
        } else {
            self.open_win(a);
        }
    }
    pub fn launch_app(&mut self, a: App) {
        self.dismiss();
        if a == Finder && self.windows_folders() {
            self.effects
                .push(Effect::FileOp(crate::fileops::Request::Explorer(
                    PathBuf::new(),
                )));
            return;
        }
        if let Some((_, k)) = self.pref.overrides.iter().find(|(app, _)| *app == a)
            && let Some(l) = self.programs.iter().find(|l| &l.key == k)
        {
            if self.shell
                && let Some(a) = l.local_app()
            {
                self.launch_local(a);
            } else {
                self.open(l.target.clone());
            }
            return;
        }
        match a {
            Apps => self.show_panel(Panel::Launchpad, self.anchor),
            Downloads => self.show_panel(Panel::Downloads, self.anchor),
            Trash => self.open("shell:RecycleBinFolder"),
            Messages | Slides | Sheets | Pages | Mail | Phone | Camera | Games => {
                let options: &[&str] = match a {
                    Messages => &[
                        "telegram desktop",
                        "whatsapp",
                        "microsoft teams",
                        "discord",
                        "сообщения",
                    ],
                    Slides => &["powerpoint", "libreoffice impress", "презентации"],
                    Sheets => &["excel", "libreoffice calc", "таблицы"],
                    Pages => &[
                        "word",
                        "libreoffice writer",
                        "текстовый редактор",
                        "блокнот",
                        "notepad",
                    ],
                    Mail => &["outlook", "thunderbird", "почта", "mail"],
                    Phone => &["связь с телефоном", "phone link", "your phone"],
                    Camera => &["камера", "camera"],
                    _ => &["xbox", "игры"],
                };
                let link = options.iter().find_map(|needle| {
                    self.programs.iter().find(|l| {
                        l.name.to_lowercase() == *needle
                            || l.name.to_lowercase().starts_with(&format!("{needle} ("))
                    })
                });
                if let Some(l) = link {
                    if self.shell
                        && let Some(a) = l.local_app()
                    {
                        self.launch_local(a);
                    } else {
                        self.open(l.target.clone());
                    }
                } else {
                    match a {
                        Pages => self.open("notepad.exe"),
                        Mail => self.open("mailto:"),
                        Camera => self.open("microsoft.windows.camera:"),
                        Phone => self.open("ms-settings:mobile-devices"),
                        Games => self.open("ms-settings:gaming-gamemode"),
                        _ => self.show_panel(Panel::Bind(a), self.anchor),
                    }
                }
            }
            Maps => self.open("https://www.google.com/maps/"),
            Store => self.open("ms-windows-store://home"),
            Devices => self.page(Page::Bluetooth),
            _ => {
                if a.library() {
                    self.wins.retain(|w| !w.app.library() || w.app == a);
                }
                self.open_win(a);
            }
        }
    }
    pub fn launch(&mut self, icon: Icon) {
        self.dismiss();
        self.bounce = self.pref.style.bounce.then(|| (icon, Instant::now()));
        match icon {
            Icon::Local(a) => self.launch_app(a),
            Icon::Task(h) => {
                if let Some(t) = self.tasks.iter().find(|t| t.hwnd == h) {
                    self.effects.push(Effect::Focus(t.clone()));
                }
            }
            Icon::Link(i) => {
                if let Some(l) = self.programs.get(i) {
                    #[cfg(target_os = "linux")]
                    if l.direct() {
                        self.effects.push(Effect::RunPinned(l.executable.clone()));
                        return;
                    }
                    if self.shell
                        && let Some(a) = l.local_app()
                    {
                        self.launch_local(a);
                    } else {
                        self.open(l.target.clone());
                    }
                }
            }
            Icon::Empty => (),
        }
    }
    // Only a Dock click toggles the foreground window. Launchpad, shortcuts,
    // search and the window list must always activate or restore it.
    fn toggle_dock_window(&mut self, icon: Icon) -> bool {
        let link = match icon {
            Icon::Link(i) => self.programs.get(i),
            Icon::Local(app) => self
                .pref
                .overrides
                .iter()
                .find(|(a, _)| *a == app)
                .and_then(|(_, key)| self.programs.iter().find(|p| p.key == *key)),
            _ => None,
        };
        let local = match (icon, link) {
            (Icon::Local(a), None) => Some(a),
            (_, Some(l)) if self.shell => l.local_app(),
            _ => None,
        };
        if local == Some(Finder) && self.windows_folders() {
            if let Some(t) = self
                .tasks
                .iter()
                .filter(|t| explorer_task(t))
                .min_by_key(|t| (Some(t.hwnd) != self.external, t.minimized))
            {
                self.effects
                    .push(if Some(t.hwnd) == self.external && !t.minimized {
                        Effect::Manage(t.clone(), WindowCommand::Minimize)
                    } else {
                        Effect::Focus(t.clone())
                    });
                return true;
            }
            return false;
        }
        if let Some(app) = local {
            if self.panel == Panel::Closed && self.external.is_none() && self.active() == Some(app)
            {
                self.bounce = None;
                self.close_win(app, true);
                return true;
            }
            if self.win(app).is_some() {
                self.focus_win(app);
                return true;
            }
        }
        let task = match icon {
            Icon::Task(h) => self.tasks.iter().find(|t| t.hwnd == h).and_then(|app| {
                self.tasks
                    .iter()
                    .filter(|t| same_program(t, app))
                    .min_by_key(|t| (Some(t.hwnd) != self.external, t.minimized, t.hwnd != h))
            }),
            _ => link.and_then(|l| {
                self.tasks
                    .iter()
                    .filter(|t| matches_task(l, t))
                    .min_by_key(|t| (Some(t.hwnd) != self.external, t.minimized))
            }),
        };
        let Some(task) = task.cloned() else {
            return false;
        };
        let fold =
            self.panel == Panel::Closed && !task.minimized && Some(task.hwnd) == self.external;
        self.dismiss();
        self.bounce = None;
        self.effects.push(if fold {
            Effect::Manage(task, WindowCommand::Minimize)
        } else {
            Effect::Focus(task)
        });
        true
    }
    fn pin(&mut self, icon: Icon) {
        if matches!(icon, Icon::Local(Apps | Finder | Downloads | Trash)) {
            return;
        }
        let icon = if let Icon::Task(h) = icon {
            if let Some(i) = self.task_link(h) {
                Icon::Link(i)
            } else if let Some(link) = self
                .tasks
                .iter()
                .find(|t| t.hwnd == h)
                .and_then(|t| Link::from_executable(&t.file))
            {
                // Persist the launch target, never the window title, PID,
                // transient HWND or command-line arguments.
                let i = self.programs.len();
                self.programs.push(link);
                Icon::Link(i)
            } else {
                self.notify(
                    self.t(
                        "Не удалось определить файл приложения",
                        "Cannot locate the application file",
                    ),
                    None,
                );
                return;
            }
        } else {
            icon
        };
        if let Some(pin) = self.pin_of(icon) {
            #[cfg(target_os = "linux")]
            if self.shell {
                self.pref.sync_pins = false;
            }
            let removing = self.pref.dock.contains(&pin);
            if removing {
                self.pref.dock.retain(|p| *p != pin);
            } else if self.pref.dock.len() < 64 {
                self.pref.dock.push(pin);
            } else {
                self.notify(
                    self.t("В Dock уже 64 значка", "The Dock already has 64 icons"),
                    None,
                );
                return;
            }
            #[cfg(windows)]
            if self.shell
                && self.pref.sync_pins
                && let Icon::Link(i) = icon
                && let Some(link) = self.programs.get(i)
            {
                self.effects.push(Effect::Job(Job::Pins(
                    crate::platform::pins::Request::Taskbar {
                        target: link.target.clone(),
                        pin: !removing,
                    },
                )));
            }
            self.mark();
        }
    }
    pub fn page(&mut self, pg: Page) {
        if matches!(pg, Page::PluginLook(_)) {
            self.addons.island.close();
        }
        self.open_win(Settings);
        if !self.settings.filter.is_empty() {
            self.settings.filter.clear();
            self.set_offset(Scroll::Side, 0.);
            self.work.editor = Editor::default();
        }
        if self.shell && matches!(pg, Page::Input | Page::Section(1)) {
            self.input = crate::settings_db::InputValues::current();
        }
        if pg != self.settings.page {
            self.settings.back.push(self.settings.page);
            if self.settings.forward.last() == Some(&pg) {
                self.settings.forward.pop();
            } else {
                self.settings.forward.clear();
            }
            self.settings.page = pg;
        }
        self.set_offset(Scroll::Prefs, 0.);
    }
    pub fn toggle(&mut self, v: Toggle) {
        let f = &mut self.pref;
        let value = match v {
            Toggle::Login => {
                self.effects.push(Effect::Login(!self.auto_start));
                return;
            }
            #[cfg(windows)]
            Toggle::QuickAccess => {
                f.sync_quick_access = !f.sync_quick_access;
                if f.sync_quick_access && !self.quick.reading {
                    self.quick.reading = true;
                    self.effects.push(Effect::Job(Job::Pins(
                        crate::platform::pins::Request::ReadFolders,
                    )));
                }
                self.mark();
                return;
            }
            Toggle::SyncPins => {
                self.pref.sync_pins = !self.pref.sync_pins;
                if self.pref.sync_pins {
                    // Preserve the user's Dock order when re-enabling sync.
                    #[cfg(windows)]
                    self.pref.last_windows_pins.clear();
                    self.import_pins(cfg!(target_os = "linux"));
                    self.effects.push(Effect::Job(Job::ReloadPrograms));
                }
                self.mark();
                return;
            }
            Toggle::Contrast => &mut f.style.contrast,
            Toggle::GlassDock => &mut f.style.glass_dock,
            Toggle::GlassBar => &mut f.style.glass_bar,
            Toggle::GlassWindows => &mut f.style.glass_windows,
            Toggle::GlassMenus => &mut f.style.glass_menus,
            Toggle::GlassWidgets => &mut f.style.glass_widgets,
            Toggle::GlassIcons => &mut f.style.glass_icons,
            Toggle::Separator => &mut f.style.separator,
            Toggle::Bounce => &mut f.style.bounce,
            Toggle::Downloads => &mut f.style.downloads,
            Toggle::Trash => &mut f.style.trash,
            Toggle::MenuLabels => &mut f.style.menus,
            Toggle::AppName => &mut f.style.app_name,
            Toggle::Labels => &mut f.style.labels,
            Toggle::LabelPlate => &mut f.style.label_plate,
            Toggle::FolderRouting => &mut f.route_folders,
            Toggle::StartKeys => &mut f.start_keys,
            Toggle::WallpaperPause => &mut f.pause_wallpaper,
            Toggle::WallpaperPower => &mut f.battery_saver,
            Toggle::WallpaperCovered => &mut f.pause_covered,
            Toggle::OtherBars => &mut f.hide_other_bars,
            Toggle::Bars => &mut f.bars,
            Toggle::Enlarge => &mut f.enlarge,
            Toggle::Hide => &mut f.hide,
            Toggle::Indicators => &mut f.indicators,
            Toggle::Recent => &mut f.recent,
            Toggle::Fx(i) => &mut f.fx[i],
            Toggle::Desktop => &mut f.show_desktop,
            Toggle::Motion => &mut f.motion,
            Toggle::Names => &mut f.show_names,
            Toggle::Battery => &mut f.show_battery,
            Toggle::Percent => &mut f.percent,
            Toggle::Wifi => &mut f.show_wifi,
            Toggle::Search => &mut f.show_search,
            Toggle::Date => &mut f.date,
            Toggle::Time24 => &mut f.time24,
            Toggle::Seconds => &mut f.seconds,
            Toggle::Sound => &mut f.sound_icon,
            Toggle::Warm => &mut f.warm,
            Toggle::Focus => &mut f.focus,
            Toggle::Hints => &mut f.hints,
            Toggle::Hidden => &mut f.hidden_files,
            Toggle::Full => &mut f.open_fullscreen,
            Toggle::Language => &mut f.english,
            Toggle::Animate => &mut f.use_animations,
            #[cfg(windows)]
            Toggle::AnimateApps => &mut f.animate_apps,
            Toggle::Edge => &mut f.edge_bars,
            Toggle::Global => &mut f.hotkeys,
            Toggle::MusicWidget => &mut f.music_widget,
            Toggle::LockWidgets => &mut f.widgets_locked,
            Toggle::Widget(i) => &mut f.widgets[i],
        };
        *value = !*value;
        if v == Toggle::MusicWidget && self.pref.music_widget {
            self.effects
                .push(Effect::Job(Job::Media(crate::media::Transport::Read)));
        }
        if matches!(
            v,
            Toggle::Labels
                | Toggle::MusicWidget
                | Toggle::Widget(_)
                | Toggle::LabelPlate
                | Toggle::GlassWidgets
                | Toggle::GlassIcons
                | Toggle::Contrast
        ) {
            self.effects.push(Effect::DesktopChanged);
        }
        if v == Toggle::Bounce && !self.pref.style.bounce {
            self.bounce = None;
        }
        if self.shell
            && matches!(
                v,
                Toggle::Hide
                    | Toggle::Enlarge
                    | Toggle::Downloads
                    | Toggle::Trash
                    | Toggle::Separator
            )
        {
            self.effects.push(Effect::Resize);
        }
        if v == Toggle::Recent && self.pref.recent {
            self.effects.push(Effect::RefreshTasks);
        }
        if v == Toggle::Hidden && !self.finder.path.as_os_str().is_empty() {
            self.read(Finder, self.finder.path.clone(), false);
        }
        if v == Toggle::Desktop {
            self.schedule_thumbnail_sweep();
            self.desktop.deselect();
            if !self.pref.show_desktop {
                self.desktop.entries.clear();
            }
            self.last_click = None;
            self.effects.push(Effect::DesktopChanged);
        }
        if matches!(v, Toggle::Desktop | Toggle::Hidden)
            && self.pref.show_desktop
            && let Some(dir) = self.folders.get(1).cloned()
        {
            self.read(Apps, dir, false);
        }
        self.mark();
    }
    pub fn slider_preview(&self, sl: Slide, owner: Option<App>) -> Option<f32> {
        self.pressed
            .as_ref()
            .filter(|p| p.hit.act == Act::Slide(sl) && p.hit.owner == owner)
            .map(|p| p.slider)
    }
    pub fn commit_slider(&mut self, sl: Slide, position: f32) {
        let v = sl.value(position);
        let setting = match sl {
            Slide::Input(k) => {
                let value = self.input.set(k, position);
                self.effects.push(Effect::Input(k, value));
                return;
            }
            Slide::Look(which, slot) => {
                let look = self.pref.look_mut(which);
                match slot {
                    LookSlider::Transparency => &mut look.transparency,
                    LookSlider::Outline => &mut look.outline,
                    LookSlider::Rounding => &mut look.rounding,
                }
            }
            Slide::Size => &mut self.pref.dock_size,
            Slide::Zoom => &mut self.pref.zoom,
            Slide::Glass => &mut self.pref.glass,
            Slide::Refraction => &mut self.pref.style.refraction,
            Slide::Shine => &mut self.pref.style.shine,
            Slide::DockGap => &mut self.pref.style.gap,
            Slide::DockMargin => &mut self.pref.style.margin,
            Slide::DockTint => &mut self.pref.style.dock_tint,
            Slide::DockTransparency => {
                if self.pref.style.dock_transparency != Some(v) {
                    self.pref.style.dock_transparency = Some(v);
                    self.mark();
                }
                return;
            }
            Slide::DockBorderTransparency => &mut self.pref.style.dock_border_transparency,
            Slide::Rounding => &mut self.pref.style.rounding,
            Slide::BarShade => &mut self.pref.style.bar_shade,
            Slide::IconScale => &mut self.pref.style.icon_scale,
            Slide::Brightness(target) => {
                self.brightness.request(target, v);
                return;
            }
            Slide::Volume => {
                self.status.muted = false;
                self.status.sound = v;
                self.effects.push(Effect::Sound(Some(v), false));
                return;
            }
            Slide::Seek(item) => {
                let seconds = (v as f64 * self.track.duration as f64).round() as u64;
                if self.track.target(item, seconds).is_some() {
                    self.effects
                        .push(Effect::Job(Job::Media(crate::media::Transport::Seek {
                            item,
                            seconds,
                        })));
                }
                return;
            }
            Slide::Scale => &mut self.pref.scale,
        };
        if *setting == v {
            return;
        }
        *setting = v;
        if let Slide::Look(which, _) = sl {
            self.look_changed(which);
            return;
        }
        if matches!(
            sl,
            Slide::Refraction | Slide::Shine | Slide::IconScale | Slide::Glass
        ) {
            self.effects.push(Effect::DesktopChanged);
        }
        if sl == Slide::Scale
            || self.shell
                && matches!(
                    sl,
                    Slide::Size | Slide::Zoom | Slide::DockGap | Slide::DockMargin
                )
        {
            self.effects.push(Effect::Resize);
        }
        self.mark();
    }
    fn look_changed(&mut self, which: Accessory) {
        match which {
            Accessory::Island => self.addons.island.dirty = true,
            Accessory::Weather => self.effects.push(Effect::DesktopChanged),
        }
        self.mark();
    }
    pub fn dispatch(&mut self, act: Act, rect: Rect) {
        let menu = match self.panel {
            Panel::Menu(m) => Some(m),
            _ => None,
        };
        if menu.is_some() && !matches!(act, Act::Bar(_) | Act::None | Act::Block) {
            self.dismiss();
        }
        match act {
            Act::Addon(i) => self.toggle_addon(i),
            Act::Look(which, option) => {
                let look = self.pref.look_mut(which);
                match option {
                    LookChoice::Layout(n) => look.layout = n.min(2),
                    LookChoice::Palette(n) => look.palette = n.min(3),
                    LookChoice::Material(n) => look.material = n.min(2),
                    LookChoice::Reset => *look = AccessoryLook::default(),
                }
                self.look_changed(which);
            }
            Act::Island(cmd) => self.island_command(cmd),
            Act::SetCity => self.set_city(),
            Act::DropWindows => self.addons.drop_all = true,
            Act::GlassPlugin => self.toggle_glass(),
            Act::Finish(v) => {
                self.pref.style.finish = v.min(2);
                self.effects.push(Effect::DesktopChanged);
                self.mark();
            }
            Act::DockAlign(v) => {
                self.pref.style.align = v.min(2);
                if self.shell {
                    self.effects.push(Effect::Resize);
                }
                self.mark();
            }
            Act::Indicator(v) => {
                self.pref.style.indicator = v.min(2);
                self.mark();
            }
            Act::BarLook(v) => {
                self.pref.style.bar = v.min(2);
                self.mark();
            }
            Act::ResetDockTransparency => {
                self.pref.style.dock_transparency = None;
                self.pref.style.dock_border_transparency = 0.;
                self.mark();
            }
            Act::ResetStyle => {
                self.pref.style = Style::default();
                self.effects
                    .extend([Effect::DesktopChanged, Effect::Resize]);
                self.mark();
            }
            Act::Plugin(i) => self.plugin_action(i),
            Act::JellyStrength(i) => {
                self.pref.jelly_strength = i.min(2);
                self.mark();
            }
            Act::WindowMotion(style) => {
                self.pref.window_motion = style;
                self.mark();
            }
            Act::ClickLevel(i) => {
                self.pref.click_level = i.min(2);
                self.mark();
            }
            Act::Speed(i) => {
                self.pref.speed = i.min(2);
                self.mark();
            }
            Act::TrayItem(id) => self.tray_action(Some(id)),
            Act::InstallUpdate => self.effects.push(Effect::InstallUpdate),
            Act::WindowsPage(i) => {
                if let Some(p) = self.catalog.pages.get(i) {
                    self.open(p.url());
                }
            }
            Act::ImportDesktop => {
                self.pref.desktop_positions.clear();
                self.pref.show_desktop = true;
                self.layout.slots.clear();
                if let Some(dir) = self.folders.get(1).cloned() {
                    self.read(Apps, dir, false);
                }
                self.mark();
            }
            Act::ImportPins => {
                self.pref.sync_pins = true;
                self.import_pins(true);
                self.dispatch(Act::RefreshApps, rect);
            }
            Act::None
            | Act::Block
            | Act::Move(_)
            | Act::Resize(_, _)
            | Act::Board
            | Act::Slide(_)
            | Act::Scroll(_) => (),
            Act::Desktop => {
                self.desktop.deselect();
                self.on_desktop = true;
                self.work.editor = Editor::default();
                self.dismiss();
            }
            Act::Dismiss => {
                if menu == Some(Menu::Launcher) {
                    self.panel = Panel::Launchpad;
                    self.focus_field(Field::Query, false);
                } else {
                    self.dismiss();
                }
            }
            Act::Bar(m) => {
                if menu == Some(m) {
                    self.dismiss();
                } else {
                    self.show_panel(Panel::Menu(m), rect);
                }
            }
            Act::Panel(panel) => {
                if self.panel == panel {
                    self.dismiss();
                } else {
                    self.show_panel(panel, rect);
                }
            }
            Act::Launch(i) | Act::Dock(i) => {
                if matches!(act, Act::Dock(_)) && self.toggle_dock_window(i) {
                    return;
                }
                if i == Icon::Local(Apps) && self.panel == Panel::Launchpad {
                    self.dismiss();
                    return;
                }
                self.anchor = rect;
                self.launch(i);
            }
            Act::Widget(i) => match i {
                0 => self.launch_app(Clock),
                1 => self.launch_app(Calendar),
                2 => self.launch_app(Reminders),
                crate::now_playing::MUSIC_WIDGET => self.launch_app(Music),
                crate::addons::WEATHER_WIDGET => self.page(Page::PluginLook(Accessory::Weather)),
                _ => self.page(Page::Power),
            },
            Act::MusicStyle(i) => {
                if i < crate::now_playing::STYLES.len() {
                    self.pref.music_style = i;
                    self.effects.push(Effect::DesktopChanged);
                    self.mark();
                }
            }
            Act::ResetWidgets => {
                if self.pref.widgets_locked {
                    return;
                }
                self.pref.widget_pos = [None; 4];
                self.pref.music_pos = None;
                self.pref.weather_pos = None;
                self.effects.push(Effect::DesktopChanged);
                self.mark();
            }
            Act::App(a) => {
                self.anchor = rect;
                self.launch(Icon::Local(a));
            }
            Act::Open(url) => {
                self.dismiss();
                self.open(url);
            }
            Act::Pin(i) => {
                self.pin(i);
                if menu == Some(Menu::Launcher) {
                    self.panel = Panel::Launchpad;
                    self.focus_field(Field::Query, false);
                }
            }

            Act::ClearBinding(a) => {
                self.pref.overrides.retain(|(k, _)| *k != a);
                self.mark();
                self.dismiss();
            }
            Act::Manage(h, cmd) => {
                if let Some(task) = self.tasks.iter().find(|t| t.hwnd == h) {
                    self.effects.push(Effect::Manage(task.clone(), cmd));
                }
                self.dismiss();
            }
            Act::Task(h) => self.launch(Icon::Task(h)),
            Act::Quit => self.effects.push(Effect::Close),
            Act::Fullscreen => self.effects.push(Effect::Fullscreen),
            Act::Minimize => self.effects.push(Effect::Minimize),
            Act::Close(a) => self.close_win(a, false),
            Act::Fold(a) => self.close_win(a, true),
            Act::Focus(a) => self.focus_win(a),
            Act::Max(a) => {
                let bounds = self.work_area();
                if let Some(w) = self.window_mut(a)
                    && !a.fixed()
                {
                    if let Some(old) = w.previous.take() {
                        w.b = old.keep_in(bounds);
                    } else {
                        w.previous = Some(w.b);
                        w.b = bounds;
                    }
                    w.tile = None;
                }
            }
            Act::Tile(a, left) => {
                let bounds = self.work_area();
                if let Some(w) = self.window_mut(a)
                    && !a.fixed()
                {
                    w.previous.get_or_insert(w.b);
                    w.tile = Some(left);
                    w.b = placed_bounds(bounds, a, w.tile);
                }
            }
            Act::HideAll => {
                if self.shell {
                    self.effects.push(Effect::ShowDesktop);
                    self.dismiss();
                    return;
                }
                let restore = self.wins.iter().all(|w| w.minimized);
                for w in &mut self.wins {
                    w.minimized = !restore;
                }
                self.work.editor = Editor::default();
                self.on_desktop = !restore;
                self.dismiss();
            }
            Act::NextWindow => {
                if let Some(i) = self.wins.iter().position(|w| !w.minimized) {
                    self.focus_win(self.wins[i].app);
                }
            }
            Act::Field(f) => self.focus_field(f, false),
            Act::Edit(e) => self.edit(e),
            Act::Clear(f) => {
                self.focus_field(f, true);
                self.insert("");
            }
            Act::Accept => self.accept(),
            Act::GoBack => {
                if let Some(pg) = self.settings.back.pop() {
                    self.settings.forward.push(self.settings.page);
                    self.settings.page = pg;
                    self.set_offset(Scroll::Prefs, 0.);
                }
            }
            Act::Page(pg) => self.page(pg),
            #[cfg(windows)]
            Act::FileManager(finder) => {
                if self.pref.route_folders != finder {
                    self.toggle(Toggle::FolderRouting);
                    self.effects.push(Effect::Resize);
                }
            }
            Act::Toggle(v) => self.toggle(v),
            Act::Media(verb) => self.effects.push(Effect::Job(Job::Media(verb))),
            Act::Theme(v) => {
                self.pref.theme = v;
                self.mark();
            }
            Act::Accent(i) => {
                self.pref.accent = i;
                self.mark();
            }
            Act::Side(v) => {
                self.pref.side = v;
                if self.shell {
                    self.effects.push(Effect::Resize);
                }
                self.mark();
            }
            Act::Fit(mode) => {
                self.pref.wallpaper_fit = mode.min(2);
                self.mark();
                self.effects.push(Effect::DesktopChanged);
            }
            Act::FrameRate(fps) => {
                self.pref.wallpaper_fps = fps.clamp(10, 60);
                self.mark();
            }
            Act::RecentWall(i) => {
                if let Some(p) = self.pref.recent_wallpapers.get(i) {
                    self.effects.push(Effect::MediaWall(p.clone()));
                }
            }
            Act::Wall(i) => self.effects.push(Effect::Wallpaper(i)),
            Act::Picture => self.effects.push(Effect::ChoosePicture),
            Act::Reset => {
                self.pref.reset_look();
                if self.shell {
                    self.pref.sync_pins = true;
                    self.pref.show_desktop = true;
                    self.pref.recent = true;
                    self.import_pins(true);
                }
                self.dismiss();
                self.mark();
                self.effects.extend([Effect::Resize, Effect::Wallpaper(0)]);
            }
            Act::RefreshApps => {
                self.loaded = false;
                self.effects.push(Effect::Job(Job::ReloadPrograms));
                self.notify(
                    self.t("Обновляю список приложений…", "Refreshing applications…"),
                    Some(Apps),
                );
            }
            Act::Mute => {
                self.status.muted = !self.status.muted;
                self.effects.push(Effect::Sound(None, self.status.muted));
            }
            Act::Category(cat) => {
                self.search.category = cat;
                self.search.sel = 0;
                self.search.page = 0;
            }
            Act::GridPage(i) => {
                self.search.page = i;
                self.search.sel = i * self.search.capacity;
            }
            Act::Spot(i) => self.spot(i),
            Act::RunWeb => {
                if !self.work.web.trim().is_empty() {
                    self.open(web_target(&self.work.web));
                } else {
                    self.focus_field(Field::Web, false);
                }
            }

            Act::File(f) => self.file_cmd(f, menu),
            Act::Note(i) => {
                self.work.note = i;
                self.work.editor = Editor::default();
                self.focus_field(Field::Note, false);
            }
            Act::AddNote => {
                let empty = self.pref.notes.is_empty();
                self.open_win(Notes);
                if !empty || self.pref.notes.is_empty() {
                    self.add_note();
                }
            }
            Act::RemoveNote => {
                if self.work.note < self.pref.notes.len() {
                    let i = self.work.note;
                    let v = self.pref.notes.remove(i);
                    self.deleted(Removed::Note(i, v));
                    self.work.note = self.work.note.min(self.pref.notes.len().saturating_sub(1));
                    self.work.editor = Editor::default();
                    self.mark();
                }
            }
            Act::Todo(i) => {
                if let Some(v) = self.pref.todos.get_mut(i) {
                    v.done = !v.done;
                    self.mark();
                }
            }
            Act::RemoveTodo(i) => {
                if i < self.pref.todos.len() {
                    let v = self.pref.todos.remove(i);
                    self.deleted(Removed::Todo(i, v));
                }
            }
            Act::AddTodo => self.add_todo(),
            Act::TodoFilter(f) => {
                self.work.todo_filter = f;
                self.set_offset(Scroll::Todos, 0.);
            }
            Act::Date(d) => {
                if self.panel == Panel::Today {
                    self.work.today = d;
                    self.open_win(Calendar);
                }
                self.work.day = d;
                self.set_offset(Scroll::Events, 0.);
            }
            Act::Month(i) => {
                let date = if self.panel == Panel::Today {
                    &mut self.work.today
                } else {
                    &mut self.work.day
                };
                *date = date.shift(i);
                self.set_offset(Scroll::Events, 0.);
            }
            Act::Now => {
                self.work.today = self.time.day;
                self.work.day = self.time.day;
                self.set_offset(Scroll::Events, 0.);
            }
            Act::Event => {
                self.open_win(Reminders);
                self.work.todo_filter = 2;
                self.focus_field(Field::Todo, true);
            }
            Act::Contact(i) => {
                self.work.contact = i;
                self.work.editor = Editor::default();
            }
            Act::AddContact => {
                self.pref.contacts.insert(
                    0,
                    Contact {
                        name: String::new(),
                        detail: String::new(),
                    },
                );
                self.work.contact = 0;
                self.set_offset(Scroll::Contacts, 0.);
                self.work.editor = Editor::default();
                self.focus_field(Field::ContactName, false);
                self.mark();
            }
            Act::RemoveContact => {
                if self.work.contact < self.pref.contacts.len() {
                    let i = self.work.contact;
                    let v = self.pref.contacts.remove(i);
                    self.deleted(Removed::Contact(i, v));
                    self.work.contact = self
                        .work
                        .contact
                        .min(self.pref.contacts.len().saturating_sub(1));
                    self.work.editor = Editor::default();
                    self.mark();
                }
            }
            Act::ContactMail => {
                let data = self.text(Field::ContactInfo).trim();
                if data.contains('@') && !data.contains(['?', '&', '%', ' ', '\n']) {
                    self.open(format!("mailto:{data}"));
                } else if !data.is_empty()
                    && data
                        .chars()
                        .all(|c| c.is_ascii_digit() || "+() -".contains(c))
                {
                    self.open(format!("tel:{data}"));
                } else {
                    self.focus_field(Field::ContactInfo, true);
                }
            }
            Act::Calc(k) => self.work.calc.key(k),
            Act::ClockTab(tab) => {
                self.work.clock_tab = tab;
                self.work.editor = Editor::default();
            }
            Act::Watch => self.work.watch.toggle(),
            Act::WatchLap => self.work.watch.lap(),
            Act::Countdown => self.countdown(),
            Act::ResetTime => {
                self.work.timer = Watch::default();
                self.set_minutes();
            }
            Act::Pen(i) => self.work.pen = i,
            Act::Thickness => {
                self.work.thick = if self.work.thick == 4. {
                    9.
                } else if self.work.thick == 9. {
                    17.
                } else if self.work.thick == 17. {
                    1.8
                } else {
                    4.
                }
            }
            Act::UndoStroke => {
                self.pref.strokes.pop();
                self.mark();
            }
            Act::Erase => {
                self.pref.strokes.clear();
                self.mark();
                self.dismiss();
            }
            Act::DownloadBoard => self.effects.push(Effect::Export),
            Act::CopyPreview => {
                if let Some(f) = &self.work.quick {
                    self.open(f.path.to_string_lossy().to_string());
                }
            }
            Act::Notice => {
                if self.restore.is_some() {
                    self.recover();
                } else if let Some(n) = self.toast.take()
                    && let Some(a) = n.app
                {
                    self.launch_app(a);
                }
            }
        }
    }
    fn deleted(&mut self, value: Removed) {
        self.notify(self.t("Можно отменить удаление", "Undo deletion"), None);
        self.restore = Some(value);
        self.mark();
        if let Some(t) = self.toast.as_mut() {
            t.until = Instant::now() + Duration::from_secs(9);
        }
    }
    fn recover(&mut self) {
        match self.restore.take() {
            Some(Removed::Note(i, v)) => {
                let i = i.min(self.pref.notes.len());
                self.pref.notes.insert(i, v);
                self.work.note = i;
            }
            Some(Removed::Todo(i, v)) => self.pref.todos.insert(i.min(self.pref.todos.len()), v),
            Some(Removed::Contact(i, v)) => {
                let i = i.min(self.pref.contacts.len());
                self.pref.contacts.insert(i, v);
                self.work.contact = i;
            }
            None => return,
        }
        self.work.editor = Editor::default();
        self.toast = None;
        self.mark();
    }
    fn add_note(&mut self) {
        self.pref.notes.insert(
            0,
            Note {
                text: String::new(),
                stamp: self.time.stamp(),
            },
        );
        self.work.note = 0;
        self.work.note_filter.clear();
        self.set_offset(Scroll::Notes, 0.);
        self.work.editor = Editor::default();
        self.focus_field(Field::Note, false);
        self.mark();
    }
    fn add_todo(&mut self) {
        let text = self.work.todo.trim().to_string();
        if !text.is_empty() {
            let date = match self.work.todo_filter {
                1 => self.time.day.key(),
                2 => self.work.day.key(),
                _ => String::new(),
            };
            self.pref.todos.insert(
                0,
                Todo {
                    text,
                    done: false,
                    date,
                },
            );
            self.work.todo.clear();
            self.set_offset(Scroll::Todos, 0.);
            if self.work.todo_filter == 3 {
                self.work.todo_filter = 0;
            }
            self.mark();
        }
        self.focus_field(Field::Todo, false);
    }
    fn set_minutes(&mut self) {
        if let Ok(n) = self.work.time_str.replace(',', ".").parse::<f32>()
            && n.is_finite()
        {
            self.work.timer_length = Duration::from_secs_f32((60. * n).clamp(1., 86400.));
        }
    }
    fn countdown(&mut self) {
        if self.work.timer.value().is_zero() {
            self.set_minutes();
        }
        self.work.timer.toggle();
        self.work.editor = Editor::default();
    }
    pub fn spot(&mut self, i: usize) {
        if let Panel::Bind(a) = self.panel {
            if let Some(Icon::Link(id)) = self.apps().get(i)
                && let Some(link) = self.programs.get(*id)
            {
                self.pref.overrides.retain(|(k, _)| *k != a);
                self.pref.overrides.push((a, link.key.clone()));
                self.mark();
                self.dismiss();
                self.notify(self.t("Программа назначена", "Application assigned"), None);
            }
            return;
        }
        if self.panel == Panel::Launchpad {
            if let Some(icon) = self.apps().get(i).copied() {
                self.launch(icon);
            }
            return;
        }
        if let Some(result) = self.results().get(i) {
            match result {
                Match::Launch(i) => self.launch(*i),
                Match::Prefs(p) => self.page(*p),
                Match::Folder(i) => self.file_cmd(FilesCmd::Sidebar(*i), None),
                Match::File(i) => {
                    if let Some(f) = self.finder.entries.get(*i).cloned() {
                        self.open_file(Finder, f);
                    }
                }
                Match::Note(i) => {
                    self.open_win(Notes);
                    self.dispatch(Act::Note(*i), Rect::default());
                }
                Match::Math(text) => {
                    self.effects.push(Effect::Copy(text.clone()));
                    self.dismiss();
                    self.notify(self.t("Результат скопирован", "Result copied"), None);
                }
                Match::Web => {
                    self.dismiss();
                    self.open(web_target(&self.search.text));
                }
            }
        }
    }
}

impl State {
    pub fn folder_for(&mut self, a: App) -> &mut Folder {
        match a {
            Downloads => &mut self.downloads,
            Apps => &mut self.desktop,
            Photos | Videos | Music => &mut self.library,
            _ => &mut self.finder,
        }
    }
    pub fn read(&mut self, a: App, path: PathBuf, save: bool) {
        if path.as_os_str().is_empty() {
            return;
        }
        self.browser.ticket = self.browser.ticket.wrapping_add(1);
        let global_ticket = self.browser.ticket;
        let folder = self.folder_for(a);
        folder.navigate(path.clone(), save);
        folder.ticket = global_ticket;
        let ticket = folder.ticket;
        if a == Finder {
            self.work.addr = path.to_string_lossy().into_owned();
        }
        self.effects.push(Effect::Job(Job::Read(
            a,
            ticket,
            path,
            self.pref.hidden_files,
        )));
    }
    pub fn read_reply(&mut self, a: App, ticket: u64, mut entries: Option<Vec<File>>) {
        self.schedule_thumbnail_sweep();
        if a == Apps && self.desktop.ticket == ticket {
            self.layout.slots.clear();
        }
        // Apply the *current* exclusions even to scans started before hiding an icon.
        if a == Apps
            && let Some(files) = entries.as_mut()
        {
            if !self.pref.show_desktop {
                files.clear();
            } else if !self.pref.hidden_desktop_items.is_empty() {
                files.retain(|f| !self.pref.hidden_desktop_items.contains(&f.path));
            }
        }
        let f = if a == Finder && self.finder.ticket != ticket {
            if let Some(tab) = self
                .browser
                .tabs
                .iter_mut()
                .find(|tab| tab.ticket == ticket && tab.loading)
            {
                tab
            } else {
                return;
            }
        } else {
            self.folder_for(a)
        };
        if ticket != f.ticket {
            return;
        }
        let keep = if f.loading {
            None
        } else {
            Some((
                f.scroll,
                f.selected_paths()
                    .into_iter()
                    .collect::<std::collections::HashSet<_>>(),
            ))
        };
        f.loading = false;
        f.error = entries.is_none();
        f.entries = entries.unwrap_or_default();
        if a == Downloads {
            f.sort = Sort::Modified;
        }
        f.sorted();
        if let Some((scroll, sel)) = keep {
            f.scroll = scroll;
            if !sel.is_empty() {
                f.selected_set = f
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, it)| sel.contains(&it.path))
                    .map(|(i, _)| i)
                    .collect();
                f.selected = f.selected_set.first().copied();
                f.anchor = f.selected;
            }
        }
    }
    fn hit_file(&self, cmd: FilesCmd) -> Option<&File> {
        match cmd {
            FilesCmd::Item(i) => self.finder.entries.get(i),
            FilesCmd::Desk(i) => self.desktop.entries.get(i),
            FilesCmd::Stack(i) => self.downloads.entries.get(i),
            FilesCmd::Library(i) => self.library.entries.get(i),
            _ => None,
        }
    }
    fn schedule_thumbnail_sweep(&mut self) {
        self.thumbnail_sweep.get_or_insert_with(Instant::now);
    }
    // Prune after a short grace period for scrolling back. A single view's
    // hit list isn't sufficient: another monitor may still need the image.
    pub fn trim_thumbnails<'a>(&mut self, views: impl Iterator<Item = &'a Hit>) -> bool {
        if self
            .thumbnail_sweep
            .is_none_or(|t| t.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        self.thumbnail_sweep = None;
        let keep: std::collections::HashSet<_> = self
            .hits
            .iter()
            .map(|h| h.act)
            .chain(views.map(|h| h.act))
            .filter_map(|act| match act {
                Act::File(cmd) => self.hit_file(cmd).map(File::id),
                _ => None,
            })
            .chain(self.work.quick.iter().map(File::id))
            .collect();
        let before = self.requests.len();
        self.requests
            .retain(|key| !key.starts_with("file:") || keep.contains(key));
        before != self.requests.len()
    }
    pub fn prepare_icons(&mut self) {
        let mut needed = Vec::new();
        let mut native = Vec::new();
        let results = if self.panel == Panel::Spotlight {
            self.results()
        } else if matches!(self.panel, Panel::Bind(_)) {
            self.apps().into_iter().map(Match::Launch).collect()
        } else {
            Vec::new()
        };
        for hit in &self.hits {
            match hit.act {
                Act::File(cmd) => {
                    if let Some(f) = self.hit_file(cmd)
                        && (matches!(cmd, FilesCmd::Desk(_))
                            || matches!(
                                f.kind,
                                Kind::Image | Kind::AppFile | Kind::Other | Kind::Pdf
                            ))
                    {
                        let key = f.id();
                        if !self.requests.contains(&key) {
                            needed.push((key, f.path.clone(), f.kind != Kind::Image));
                        }
                    }
                }
                Act::Dock(Icon::Link(i)) | Act::Launch(Icon::Link(i)) => native.push(i),
                Act::Spot(i) => {
                    if let Some(Match::Launch(Icon::Link(j))) = results.get(i) {
                        native.push(*j);
                    }
                }
                Act::Dock(Icon::Task(h)) | Act::Task(h) => {
                    if let Some(t) = self.tasks.iter().find(|t| t.hwnd == h)
                        && !t.file.is_empty()
                        && !self.requests.contains(&t.file)
                    {
                        needed.push((t.file.clone(), PathBuf::from(&t.file), true));
                    }
                }
                _ => (),
            }
        }
        // The page entering the viewport can be clipped down to one cell.
        // Request the remaining icons once when the transition starts.
        if self.panel == Panel::Launchpad
            && self.fx(0)
            && self.plugins.page != self.search.page as f32
            && self.hits.iter().any(|h| matches!(h.act, Act::Launch(_)))
        {
            let page = if self.plugins.swipe {
                if self.plugins.page > self.search.page as f32 {
                    self.search.page + 1
                } else {
                    self.search.page.saturating_sub(1)
                }
            } else {
                self.search.page
            };
            native.extend(
                self.apps()
                    .into_iter()
                    .skip(page * self.search.capacity)
                    .take(self.search.capacity)
                    .filter_map(|icon| {
                        if let Icon::Link(i) = icon {
                            Some(i)
                        } else {
                            None
                        }
                    }),
            );
        }
        for i in native {
            if let Some(l) = self.programs.get(i)
                && !self.requests.contains(&l.key)
            {
                if l.direct() {
                    needed.push((l.key.clone(), PathBuf::from(&l.executable), true));
                    continue;
                }
                self.requests.insert(l.key.clone());
                self.effects
                    .push(Effect::Job(Job::ProgramIcon(l.key.clone())));
            }
        }
        for (key, path, icon) in needed {
            if self.requests.insert(key.clone()) {
                if key.starts_with("file:") {
                    self.schedule_thumbnail_sweep();
                }
                self.effects
                    .push(Effect::Job(Job::Thumbnail(key, path, icon)));
            }
        }
    }
    pub fn quick(&mut self, file: File) {
        self.open_win(Preview);
        self.work.quick = Some(file.clone());
        self.work.preview.clear();
        self.work.quick_ready = !matches!(file.kind, Kind::Image | Kind::Text);
        self.set_offset(Scroll::Preview, 0.);
        self.effects.push(Effect::Job(Job::Quick(file)));
    }
    fn open_directory(&mut self, path: PathBuf) {
        self.dismiss();
        self.work.editor = Editor::default();
        if self.windows_folders() {
            self.effects
                .push(Effect::FileOp(crate::fileops::Request::Explorer(path)));
        } else {
            self.open_win(Finder);
            self.read(Finder, path, true);
        }
    }
    fn open_file(&mut self, a: App, file: File) {
        if file.kind == Kind::Dir && a == Finder {
            self.open_directory(file.path);
        } else if file.kind == Kind::Dir {
            self.open_win(a);
            self.read(a, file.path, true);
        } else if a == Photos && file.kind == Kind::Image {
            self.quick(file);
        } else {
            self.dismiss();
            #[cfg(target_os = "linux")]
            if file.path.to_str().is_none() {
                use gio::prelude::FileExt;
                self.open(gio::File::for_path(&file.path).uri().to_string());
                return;
            }
            self.open(file.path.to_string_lossy().into_owned());
        }
    }
    pub fn file_cmd(&mut self, cmd: FilesCmd, menu: Option<Menu>) {
        use FilesCmd as F;
        let app = self.active().filter(|a| a.library()).unwrap_or(Finder);
        match cmd {
            F::HideDesktopItems => {
                if !self.on_desktop || !self.pref.show_desktop {
                    return;
                }
                let paths = self.desktop.selected_paths();
                if paths.is_empty() {
                    return;
                }
                self.pref.hidden_desktop_items.extend(paths);
                self.desktop
                    .entries
                    .retain(|f| !self.pref.hidden_desktop_items.contains(&f.path));
                self.desktop.deselect();
                self.last_click = None;
                self.mark();
                self.effects.push(Effect::DesktopChanged);
            }
            F::RestoreDesktopItems(index) => {
                if let Some(i) = index {
                    let Some(path) = self.pref.hidden_desktop_items.iter().nth(i).cloned() else {
                        return;
                    };
                    self.pref.hidden_desktop_items.remove(&path);
                } else {
                    self.pref.hidden_desktop_items.clear();
                }
                self.pref.show_desktop = true;
                self.last_click = None;
                if let Some(dir) = self.folders.get(1).cloned() {
                    self.read(Apps, dir, false);
                }
                self.mark();
                self.effects.push(Effect::DesktopChanged);
            }
            F::SetWallpaper => {
                if let Some(file) = self.file_source().picked()
                    && crate::wallpaper::supported(&file.path)
                {
                    self.effects.push(Effect::MediaWall(file.path.clone()));
                }
            }
            F::AddTab
            | F::CloseTab(_)
            | F::SwitchTab(_)
            | F::NextTab(_)
            | F::OpenTab
            | F::SelectAll
            | F::ClearSelection
            | F::CopyFiles
            | F::CutFiles
            | F::PasteFiles
            | F::Rename
            | F::Recycle
            | F::RecycleNow
            | F::Properties
            | F::OpenWith => self.finder_cmd(cmd),
            F::Back | F::Forward | F::Up | F::Refresh => {
                if self.panel == Panel::Downloads {
                    if let Some(p) = self.folders.get(3).cloned() {
                        self.read(Downloads, p, false);
                    }
                    return;
                }
                let f = self.folder_for(app);
                let dest = match cmd {
                    F::Back => {
                        let path = f.back.pop();
                        if path.is_some() {
                            f.forward.push(f.path.clone());
                        }
                        path
                    }
                    F::Forward => {
                        let path = f.forward.pop();
                        if path.is_some() {
                            f.back.push(f.path.clone());
                        }
                        path
                    }
                    F::Up => f.path.parent().map(|q| q.to_path_buf()),
                    _ => Some(f.path.clone()),
                };
                if let Some(path) = dest {
                    self.work.editor = Editor::default();
                    self.read(app, path, cmd == F::Up);
                }
            }
            F::Open if menu == Some(Menu::FolderLink) => {
                if let Some(path) = self.menu_folder.take() {
                    self.open_directory(path);
                }
            }
            F::Sidebar(i) => {
                if let Some(path) = self.folder_at(i).cloned() {
                    self.open_directory(path);
                }
            }

            F::RevealDownloads => self.file_cmd(F::Sidebar(3), None),
            F::Address => {
                self.open_win(Finder);
                self.work.addr = self.finder.path.to_string_lossy().into_owned();
                self.focus_field(Field::Address, true);
            }
            F::Sort(order) => {
                self.finder.sort = order;
                self.finder.sorted();
            }
            F::Grid(grid) => {
                self.open_win(Finder);
                self.pref.list_view = !grid;
                self.finder.scroll = 0.;
                self.mark();
            }
            F::Item(i) => {
                self.finder.select(i, false, false);
                self.work.editor = Editor::default();
            }
            F::Desk(i) => {
                self.desktop.select(i, false, false);
                self.on_desktop = true;
                self.work.editor = Editor::default();
            }
            F::Library(i) => {
                if let Some(f) = self.library.entries.get(i).cloned() {
                    self.library.selected = Some(i);
                    self.open_file(app, f);
                }
            }
            F::Stack(i) => {
                if let Some(f) = self.downloads.entries.get(i).cloned() {
                    self.open_file(Finder, f);
                }
            }
            F::Open | F::Quick | F::Copy => {
                let source = if self.on_desktop {
                    &self.desktop
                } else if app.library() {
                    &self.library
                } else {
                    &self.finder
                };
                if let Some(f) = source.picked().cloned() {
                    if cmd == F::Quick {
                        self.quick(f);
                    } else if cmd == F::Copy {
                        self.effects
                            .push(Effect::Copy(f.path.to_string_lossy().into_owned()));
                    } else {
                        self.open_file(app, f);
                    }
                }
            }
            F::New => {
                self.work.new_on_desktop = menu == Some(Menu::Desktop);
                if !self.work.new_on_desktop {
                    self.open_win(Finder);
                }
                self.browser.rename = None;
                self.work.folder_name = self.t("Новая папка", "New Folder").to_string();
                self.show_panel(Panel::FolderName, Rect::default());
                self.focus_field(Field::NewFolder, true);
            }
            F::Create => {
                let name = self.work.folder_name.trim();
                if !valid_folder(name) {
                    self.notify(
                        self.t("Укажите допустимое имя папки", "Enter a valid folder name"),
                        None,
                    );
                    return;
                }
                if let Some(src) = self.browser.rename.take() {
                    let name = name.to_owned();
                    self.dismiss();
                    self.effects
                        .push(Effect::FileOp(crate::fileops::Request::Transfer(
                            crate::fileops::Transfer {
                                files: vec![src],
                                action: crate::fileops::Operation::Rename(name),
                            },
                        )));
                    return;
                }
                let base = if self.work.new_on_desktop {
                    &self.desktop.path
                } else {
                    &self.finder.path
                };
                if !base.is_absolute() || self.demo {
                    return;
                }
                if std::fs::create_dir(base.join(name)).is_ok() {
                    self.dismiss();
                    if !self.work.new_on_desktop {
                        self.file_cmd(F::Refresh, None);
                    }
                    if self.pref.show_desktop
                        && let Some(p) = self.folders.get(1).cloned()
                    {
                        self.read(Apps, p, false);
                    }
                } else {
                    self.notify(
                        self.t(
                            "Имя занято или папка недоступна",
                            "Folder exists or is unavailable",
                        ),
                        None,
                    );
                }
            }
            F::Pin => {
                let context = self.menu_folder.take();
                let path = if matches!(menu, Some(Menu::FolderLink | Menu::FileItem)) {
                    let Some(path) = context.as_ref() else {
                        return;
                    };
                    path
                } else {
                    &self.finder.path
                };
                #[cfg(windows)]
                if self.sync_folders() && path.is_absolute() {
                    let native = self.quick.paths.iter().any(|p| same_folder(p, path));
                    let local = self.pref.pinned_dirs.iter().any(|p| same_folder(p, path));
                    if native || !local {
                        self.effects.push(Effect::Job(Job::Pins(
                            crate::platform::pins::Request::Folder {
                                path: path.clone(),
                                pin: !native,
                            },
                        )));
                        return;
                    }
                }
                if self.pref.pinned_dirs.iter().any(|p| same_folder(p, path)) {
                    self.pref.pinned_dirs.retain(|p| !same_folder(p, path));
                } else if !self.folders.contains(path) {
                    self.pref.pinned_dirs.push(path.clone());
                } else {
                    self.notify(
                        self.t(
                            "Эта папка уже есть на боковой панели",
                            "Already in the sidebar",
                        ),
                        None,
                    );
                }
                #[cfg(windows)]
                if !self.quick.paths.is_empty() {
                    let paths = std::mem::take(&mut self.quick.paths);
                    self.update_folders(paths);
                }
                self.mark();
            }
            F::Explorer => {
                let path = if self.on_desktop {
                    self.desktop.path.clone()
                } else {
                    self.folder_for(app).path.clone()
                };
                if path.is_absolute() {
                    if self.shell {
                        self.effects
                            .push(Effect::FileOp(crate::fileops::Request::Explorer(path)))
                    } else {
                        self.open(path.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
    pub fn edit(&mut self, cmd: Edit) {
        if cmd == Edit::Undo && self.restore.is_some() {
            self.recover();
            return;
        }
        let Some(f) = self.work.editor.focus else {
            if self.shell && (self.active() == Some(Finder) || self.on_desktop) {
                let cmd = match cmd {
                    Edit::Copy => FilesCmd::CopyFiles,
                    Edit::Cut => FilesCmd::CutFiles,
                    Edit::Paste => FilesCmd::PasteFiles,
                    Edit::All => FilesCmd::SelectAll,
                    _ => return,
                };
                self.finder_cmd(cmd);
            } else if cmd == Edit::Copy {
                self.file_cmd(FilesCmd::Copy, None);
            } else if cmd == Edit::Undo && self.active() == Some(Board) {
                self.pref.strokes.pop();
                self.mark();
            }
            return;
        };
        let text = self.text(f).to_owned();
        match cmd {
            Edit::Copy | Edit::Cut => {
                let range = self.work.editor.range();
                if let Some(sel) = text.get(range)
                    && !sel.is_empty()
                {
                    self.effects.push(Effect::Copy(sel.to_string()));
                    if cmd == Edit::Cut {
                        self.insert("");
                    }
                } else if f == Field::Note && cmd == Edit::Copy {
                    self.effects.push(Effect::Copy(text));
                }
            }
            Edit::Paste => self.effects.push(Effect::Paste),
            Edit::All => self.focus_field(f, true),
            Edit::Undo | Edit::Redo => {
                if let Some(s) = self.work.editor.restore(&text, cmd == Edit::Undo) {
                    self.update_text(f, s);
                }
            }
        }
    }
    pub fn insert(&mut self, s: &str) {
        let Some(f) = self.work.editor.focus else {
            return;
        };
        let before = self.text(f).to_owned();
        let txt = s
            .chars()
            .filter(|ch| !ch.is_control() || f == Field::Note && matches!(ch, '\n' | '\t'))
            .collect::<String>();
        if !s.is_empty() && txt.is_empty() {
            return;
        }
        let out = self.work.editor.replace(&before, &txt);
        self.update_text(f, out);
    }
    fn update_text(&mut self, f: Field, out: String) {
        self.blink = Instant::now();
        match f {
            Field::Query => {
                self.search.text = out;
                self.search.sel = 0;
                self.search.page = 0;
                self.set_offset(Scroll::Apps, 0.);
            }
            Field::Prefs => {
                self.settings.filter = out;
                self.set_offset(Scroll::Prefs, 0.);
                self.set_offset(Scroll::Side, 0.);
            }
            Field::Finder => {
                self.finder.filter = out;
                self.finder.scroll = 0.;
                self.finder.deselect();
            }
            Field::Library => {
                self.library.filter = out;
                self.library.scroll = 0.;
                self.library.selected = None;
            }
            Field::Note => {
                if let Some(n) = self.pref.notes.get_mut(self.work.note) {
                    n.text = out;
                    n.stamp = self.time.stamp();
                    self.mark();
                }
            }
            Field::NoteFilter => {
                self.work.note_filter = out;
                self.set_offset(Scroll::Notes, 0.);
            }
            Field::ContactName => {
                if let Some(contact) = self.pref.contacts.get_mut(self.work.contact) {
                    contact.name = out;
                    self.mark();
                }
            }
            Field::ContactInfo => {
                if let Some(contact) = self.pref.contacts.get_mut(self.work.contact) {
                    contact.detail = out;
                    self.mark();
                }
            }
            Field::Todo => self.work.todo = out,
            Field::NewFolder => self.work.folder_name = out,
            Field::City => {
                let city: String = out.chars().take(90).collect();
                if city.len() < out.len() {
                    self.work.editor.jump(city.len(), false);
                }
                self.addons.city = city;
            }
            Field::Address => self.work.addr = out,
            Field::Web => self.work.web = out,
            Field::Timer => {
                self.work.time_str = out;
                if self.work.timer.value().is_zero() {
                    self.set_minutes();
                }
            }
        }
    }
    pub fn accept(&mut self) {
        if self.panel.search() {
            self.spot(self.search.sel);
            return;
        }
        if matches!(
            self.panel,
            Panel::ConfirmReset | Panel::ConfirmClear | Panel::ConfirmRecycle
        ) {
            return;
        }
        if self.panel == Panel::FolderName {
            self.file_cmd(FilesCmd::Create, None);
            return;
        }
        match self.work.editor.focus {
            Some(Field::City) => self.set_city(),
            Some(Field::Address) => {
                #[cfg(windows)]
                let path = PathBuf::from(self.work.addr.trim().trim_matches('"'));
                #[cfg(target_os = "linux")]
                let path = crate::finder::resolve_location(&self.finder.path, &self.work.addr)
                    .unwrap_or_default();
                if path.is_absolute() {
                    self.work.editor = Editor::default();
                    self.read(Finder, path, true);
                } else {
                    self.notify(self.t("Введите полный путь", "Enter the full path"), None);
                }
            }
            Some(Field::Note) => self.insert("\n"),
            Some(Field::ContactName) => self.focus_field(Field::ContactInfo, true),
            Some(Field::ContactInfo) => self.work.editor = Editor::default(),
            Some(Field::Timer) => self.countdown(),
            Some(Field::Web) => self.dispatch(Act::RunWeb, Rect::default()),
            Some(Field::NewFolder) => self.file_cmd(FilesCmd::Create, None),
            Some(Field::Todo) => self.add_todo(),
            Some(Field::Prefs) => {
                let q = self.settings.filter.to_lowercase();
                if let Some(pg) = PAGES.iter().find(|pg| {
                    pg.info(false).0.to_lowercase().contains(&q)
                        || pg.info(true).0.to_lowercase().contains(&q)
                }) {
                    self.page(*pg);
                    self.work.editor = Editor::default();
                } else if let Some(item) = self.catalog.search(&q).first() {
                    self.page(Page::Detail(item.page));
                }
            }
            Some(Field::NoteFilter) => {
                let q = self.work.note_filter.to_lowercase();
                if let Some(i) = self
                    .pref
                    .notes
                    .iter()
                    .position(|n| n.text.to_lowercase().contains(&q))
                {
                    self.dispatch(Act::Note(i), Rect::default());
                }
            }
            Some(Field::Finder | Field::Library) => {
                let app = self.active().unwrap_or(Finder);
                let f = self.folder_for(app);
                if let Some(i) = f.visible().first().copied() {
                    f.selected = Some(i);
                    self.work.editor = Editor::default();
                    self.file_cmd(FilesCmd::Open, None);
                }
            }
            _ if self.active() == Some(Calculator) => self.work.calc.key("="),
            _ if self.active() == Some(Finder) || self.on_desktop => {
                self.file_cmd(FilesCmd::Open, None)
            }
            _ => (),
        }
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn valid_folder(value: &str) -> bool {
    !matches!(value.trim(), "" | "." | "..")
        && value.len() <= 255
        && !value.contains('/')
        && !value.chars().any(char::is_control)
}

#[cfg(windows)]
pub(crate) fn valid_folder(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.encode_utf16().count() <= 255
        && !matches!(
            trimmed
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase()
                .as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "CONIN$"
                | "CONOUT$"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
        && !trimmed.ends_with('.')
        && !trimmed.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        && !trimmed.chars().any(char::is_control)
        && Path::new(trimmed).components().count() == 1
}
