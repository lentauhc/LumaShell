//! Linux session. A single GTK thread owns UI state, layouts and GLib
//! callbacks. File scans, desktop integration and decoders run independently.
use crate::{
    assets::Art,
    data::*,
    files::*,
    geom::*,
    model::*,
    paint::Canvas,
    platform::{self, Bounds},
    ui,
};
use gtk::prelude::*;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
#[path = "../host/session/brightness.rs"]
pub(crate) mod brightness;
#[path = "plugins.rs"]
pub(crate) mod plugins;
pub(crate) mod session {
    pub(crate) use super::{brightness, plugins};
}
#[path = "control.rs"]
mod control;
#[path = "effects.rs"]
mod effects;
#[path = "events.rs"]
mod events;
#[path = "interaction.rs"]
mod interaction;
#[path = "surfaces.rs"]
mod surfaces;
#[path = "updates.rs"]
mod updates;
#[path = "wayland.rs"]
mod wayland;
#[path = "x11.rs"]
mod x11;
use control::{Command, Control};
use events::Event;
pub(crate) use surfaces::View;
use surfaces::{Display, Role, Role::*};

#[derive(Default)]
struct PlatformState {
    tasks: Vec<platform::Task>,
    active: isize,
    attention: HashSet<isize>,
    name: String,
    fullscreen: HashSet<usize>,
    covered: HashSet<usize>,
    rects: HashMap<isize, Bounds>,
}

thread_local! {
    static HOST:RefCell<Option<Host>>=const{RefCell::new(None)};
    static INPUT:RefCell<VecDeque<(usize,Event)>>=const{RefCell::new(VecDeque::new())};
    static FRAME_QUEUED:Cell<bool>=const{Cell::new(false)};
}
static QUEUED: AtomicBool = AtomicBool::new(false);
pub fn wake() {
    if !QUEUED.swap(true, Ordering::AcqRel) {
        glib::idle_add_once(|| {
            QUEUED.store(false, Ordering::Release);
            step()
        });
    }
}
fn queue(id: usize, e: Event) {
    INPUT.with_borrow_mut(|q| {
        if let Some((last, ev)) = q.back_mut()
            && id == *last
            && matches!(
                (&*ev, &e),
                (Event::Motion(..), Event::Motion(..))
                    | (Event::Geometry(_), Event::Geometry(_))
                    | (Event::FilesChanged, Event::FilesChanged)
            )
        {
            *ev = e;
        } else {
            q.push_back((id, e));
        }
    });
    wake();
}
fn step() {
    HOST.with(|h| {
        let Ok(mut owned) = h.try_borrow_mut() else {
            return;
        };
        let Some(host) = owned.as_mut() else {
            return;
        };
        let frame_start = Instant::now();
        if let Err(e) = host.step() {
            eprintln!("Luma: {e}");
            host.done = true;
        }
        if host.done {
            gtk::main_quit();
            return;
        }
        if host.needs_frame() && !FRAME_QUEUED.replace(true) {
            // Follow the display containing the animated client. Other
            // surfaces keep the existing idle and video scheduling.
            let interval = host
                .views
                .iter()
                .find(|v| v.transition && v.visible && !v.minimized)
                .and_then(|v| host.displays.get(v.display))
                .map(|d| d.monitor.refresh_rate())
                .filter(|&rate| rate >= 30_000)
                .map_or(Duration::from_micros(16_667), |rate| {
                    Duration::from_secs_f64(1000. / rate.min(240_000) as f64)
                });
            let delay = interval
                .saturating_sub(frame_start.elapsed())
                .max(Duration::from_millis(1));
            glib::timeout_add_local_once(delay, || {
                FRAME_QUEUED.set(false);
                step();
            });
        }
    });
}
fn dedicated() -> bool {
    std::env::var_os("LUMA_SESSION").is_some_and(|v| v == "1")
}

#[path = "extras.rs"]
mod extras;
mod sway_gravity;
use crate::addons::LIGHT;
struct Host {
    extras: extras::Runtime,
    state: State,
    art: Art,
    canvas: Canvas,
    workers: Workers,
    file: PathBuf,
    displays: Vec<Display>,
    views: Vec<View>,
    next: usize,
    selected: usize,
    source: Option<usize>,
    primary: usize,
    control: Option<Control>,
    x: Option<x11::X11>,
    way: Option<wayland::Wayland>,
    layer: bool,
    platform: PlatformState,
    need_tasks: bool,
    snapshot: Instant,
    last_tick: Instant,
    last_status: Instant,
    last_blink: bool,
    status_job: Option<std::thread::JoinHandle<platform::Status>>,
    system_dirty: bool,
    render: bool,
    desktop_dirty: bool,
    resize: bool,
    done: bool,
    monitors: Vec<(PathBuf, gio::FileMonitor)>,
    files_at: Option<Instant>,
    _app_monitor: gio::AppInfoMonitor,
    updates: updates::Updates,
    update_available: bool,
    wallpaper: crate::wallpaper::Player,
}
impl Host {
    fn new(control: Option<Control>, windowed: bool, layer: bool, cmd: Command) -> Result<Self> {
        let displays = Display::enumerate();
        if displays.is_empty() {
            return Err("no displays".into());
        }
        let primary = displays.iter().position(|d| d.primary).unwrap_or(0);
        let path = if windowed {
            Prefs::path().with_file_name("windowed.json")
        } else {
            Prefs::path()
        };
        let (mut pref, file) = Prefs::open_profile(&path)?;
        if !path.exists() {
            pref.recent = true;
            pref.show_desktop = true;
            pref.dock = vec![
                Pin::Local(Finder),
                Pin::Local(Apps),
                Pin::Local(Browser),
                Pin::Local(Photos),
                Pin::Local(Notes),
                Pin::Local(Calendar),
                Pin::Local(Settings),
            ];
            pref.open_fullscreen = false;
            pref.route_folders = true;
            pref.bars = true;
        }
        let mut state = State::new(pref, platform::now(), false);
        state.shell = !windowed;
        state.auto_start = control::at_login();
        state.init_plugins();
        state.system = platform::Machine::detect();
        state.folders = platform::folders();
        state.init_addons();
        state.load_glass();
        state.input = crate::settings_db::InputValues::current();
        state.effects.push(Effect::Job(Job::Settings));
        if state.pref.show_desktop {
            state.read(Apps, state.folders[1].clone(), false);
        }
        displays[primary].apply(&mut state);
        state.arrange_dock();
        let canvas = Canvas::new(None, 1, 1)?;
        let art = Art::new(
            &canvas,
            if state.pref.wall == 5 {
                0
            } else {
                state.pref.wall
            },
            "",
        )?;
        let x = (!layer && !windowed).then(x11::X11::connect).flatten();
        let now = Instant::now();
        let app_monitor = gio::AppInfoMonitor::get();
        app_monitor.connect_changed(|_| queue(0, Event::ProgramsChanged));
        let mut host = Self {
            state,
            art,
            canvas,
            file,
            workers: Workers::new(),
            displays,
            views: vec![],
            next: 1,
            primary,
            selected: primary,
            source: None,
            x,
            way: if layer { wayland::Wayland::new() } else { None },
            control,
            layer,
            platform: PlatformState::default(),
            need_tasks: true,
            snapshot: now,
            last_tick: now,
            last_status: now - Duration::from_secs(15),
            last_blink: false,
            status_job: None,
            system_dirty: false,
            render: true,
            desktop_dirty: true,
            resize: false,
            done: false,
            monitors: Vec::new(),
            files_at: None,
            _app_monitor: app_monitor,
            extras: Default::default(),
            updates: Default::default(),
            update_available: false,
            wallpaper: Default::default(),
        };
        host.build()?;
        if host.state.pref.wall == 5 {
            let p = PathBuf::from(&host.state.pref.picture);
            host.wallpaper.select(&mut host.state, p, false);
        }
        host.command(cmd);
        Ok(host)
    }
    fn add(&mut self, role: Role, index: usize) -> Result<usize> {
        let display = &self.displays[index];
        display.apply(&mut self.state);
        let id = self.next;
        self.next += 1;
        let view = View::new(id, role, index, display, &self.state, self.layer)?;
        self.views.push(view);
        Ok(self.views.len() - 1)
    }
    fn build(&mut self) -> Result {
        self.views.clear();
        self.state.addons.gravity = Default::default();
        self.state.pressed = None;
        self.state.layout.monitors = self.displays.iter().map(|d| d.rect).collect();
        self.state.layout.slots.clear();
        self.state.layout.dragging = None;
        self.state.brightness.reset();
        self.state.displays = self
            .displays
            .iter()
            .enumerate()
            .map(|(i, d)| {
                format!(
                    "{}  ·  {} × {}",
                    d.monitor
                        .model()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("Display {}", i + 1)),
                    d.rect.width() * d.device,
                    d.rect.height() * d.device
                )
            })
            .collect();
        if self.state.shell {
            for i in 0..self.displays.len() {
                for role in [Desktop, Top, Dock] {
                    self.add(role, i)?;
                }
            }
        } else {
            self.add(Windowed, self.primary)?;
        }
        self.displays[self.selected].apply(&mut self.state);
        self.need_tasks = true;
        self.desktop_dirty = true;
        self.render = true;
        Ok(())
    }
    fn monitor_files(&mut self) {
        let s = &self.state;
        let mut paths = Vec::new();
        if s.pref.show_desktop {
            paths.push(s.folders[1].clone());
        }
        if s.win(Finder).is_some() {
            paths.push(s.finder.path.clone());
        }
        if s.panel == Panel::Downloads {
            paths.push(s.downloads.path.clone());
        }
        if s.wins.iter().any(|w| w.app.library()) {
            paths.push(s.library.path.clone());
        }
        self.monitors.retain(|(path, _)| paths.contains(path));
        for p in paths {
            if p.as_os_str().is_empty() || self.monitors.iter().any(|(a, _)| a == &p) {
                continue;
            }
            if let Ok(m) = gio::File::for_path(&p)
                .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
            {
                m.connect_changed(|_, _, _, _| queue(0, Event::FilesChanged));
                self.monitors.push((p, m));
            }
        }
    }
    fn replies(&mut self) {
        let s = &mut self.state;
        for _ in 0..64 {
            let Ok(reply) = self.workers.inbox.try_recv() else {
                break;
            };
            match reply {
                Reply::Catalog(list) => {
                    s.set_catalog(list);
                    self.render = true;
                }
                Reply::Icon(key, Some(px)) => {
                    if !s.requests.contains(&key) {
                        continue;
                    }
                    let file = key.starts_with("file:");
                    if let Ok(bmp) = px.into_texture(&self.canvas) {
                        self.art.extra.get_mut().insert(key, bmp);
                    }
                    for v in &mut self.views {
                        v.dirty |= match v.role {
                            Desktop => file && s.pref.show_desktop,
                            Client(Finder | Photos | Videos | Music) => file,
                            Overlay | Windowed => true,
                            Dock => !file,
                            _ => false,
                        };
                    }
                }
                Reply::Icon(_, None) => (),
                Reply::Entries(app, ticket, entries) => {
                    s.read_reply(app, ticket, entries);
                    if app == Apps {
                        self.desktop_dirty = true;
                    }
                    self.render = true;
                }
                Reply::Settings(catalog) => {
                    s.catalog = catalog;
                    self.render |= s.win(Settings).is_some();
                }
                Reply::Track(track) => {
                    if s.track != track {
                        s.track = track;
                        for v in &mut self.views {
                            v.dirty |= match v.role {
                                Desktop => s.pref.music_widget,
                                Island => true,
                                Client(Music) | Windowed => true,
                                Client(Settings) => s.settings.page == Page::Widgets,
                                Overlay => s.panel == Panel::Center,
                                _ => false,
                            };
                        }
                    }
                }
                Reply::FileResult(ok) => {
                    s.refresh_files();
                    if !ok {
                        s.notify(
                            s.t(
                                "Не удалось завершить файловую операцию",
                                "File operation failed",
                            ),
                            Some(Finder),
                        );
                    }
                    self.render = true;
                }
                Reply::Photo(path, px) => {
                    if let Some(f) = s.work.quick.as_ref()
                        && path == f.path
                    {
                        self.art.photo = px
                            .and_then(|p| self.canvas.owned_bitmap(p).ok())
                            .map(|v| (f.id(), v));
                        s.work.quick_ready = true;
                        self.render = true;
                    }
                }
                Reply::Text(path, txt) => {
                    if s.work.quick.as_ref().is_some_and(|f| f.path == path) {
                        s.work.preview = txt;
                        s.work.quick_ready = true;
                        self.render = true;
                    }
                }
            }
        }
    }
    fn save(&mut self) {
        if self.state.dirty.is_some() {
            if let Err(err) = self.state.pref.save(&self.file) {
                eprintln!("Saving Luma preferences: {err}");
                self.state.notify(
                    self.state
                        .t("Ошибка сохранения профиля", "Could not save preferences"),
                    None,
                );
                self.state.dirty = Some(Instant::now() + Duration::from_secs(10));
            } else {
                self.state.dirty = None;
            }
        }
    }
    fn poll_platform(&mut self) {
        let mut commands = Vec::new();
        if let Some(ctl) = &self.control {
            ctl.drain(&mut commands);
        }
        if let Some(x) = &mut self.x {
            x.shortcuts(self.state.pref.start_keys);
            self.need_tasks |= x.poll(&mut commands);
            if self.need_tasks || self.snapshot.elapsed().as_secs() >= 4 {
                let mut p = x.snapshot(
                    &self.state.layout.monitors,
                    self.displays[self.primary].device,
                );
                let s = &mut self.state;
                let redraw = s.tasks != p.tasks
                    || self.platform.active != p.active
                    || self.platform.fullscreen != p.fullscreen;
                if redraw {
                    s.tasks = std::mem::take(&mut p.tasks);
                    s.external = (!p.name.is_empty()).then_some(p.active);
                    s.front_name = p.name.clone();
                    for v in &mut self.views {
                        v.dirty |= v.role.bar() || v.role == Overlay;
                    }
                }
                if let Some(&id) = p.attention.difference(&self.platform.attention).next() {
                    s.island_attention(id);
                }
                self.platform = p;
                self.snapshot = Instant::now();
                self.need_tasks = false;
            }
        }
        if let Some(w) = &mut self.way
            && let Some(mut p) = w.poll(&self.displays)
        {
            let s = &mut self.state;
            s.tasks = std::mem::take(&mut p.tasks);
            s.external = (!p.name.is_empty()).then_some(p.active);
            s.front_name = p.name.clone();
            for v in &mut self.views {
                v.dirty |= v.role.bar() || v.role == Overlay;
            }
            self.platform = p;
        }
        for c in commands {
            self.command(c);
        }
    }
    fn tick(&mut self) {
        if self.state.work.quick.is_none() {
            self.art.photo = None;
        }
        if self
            .state
            .dirty
            .is_some_and(|i| i.elapsed().as_millis() >= 500)
        {
            self.save();
        }
        let s = &mut self.state;
        if self.files_at.is_some_and(|t| t.elapsed().as_millis() > 160) {
            s.refresh_files();
            self.files_at = None;
        }
        if self.last_tick.elapsed().as_millis() >= 160 {
            let t = platform::now();
            if s.time.s != t.s {
                let minute = t.day != s.time.day || t.h != s.time.h || t.m != s.time.m;
                for v in &mut self.views {
                    v.dirty |= match v.role {
                        Island => minute,
                        Top => s.pref.seconds || minute,
                        Desktop => s.pref.widgets[0] || minute && s.pref.widgets.iter().any(|v| *v),
                        Client(Clock | Monitor) | Windowed => true,
                        Client(Settings) => matches!(
                            s.settings.page,
                            Page::Clock | Page::Widgets | Page::Power | Page::Storage
                        ),
                        Dock => minute,
                        Overlay => true,
                        _ => false,
                    }
                }
                if s.win(Monitor).is_some_and(|w| !w.minimized) {
                    s.system.sample();
                }
                if s.watch_music() {
                    s.effects
                        .push(Effect::Job(Job::Media(crate::media::Transport::Read)));
                }
            }
            s.time = t;
            self.last_tick = Instant::now();
        }
        if self.status_job.as_ref().is_some_and(|h| h.is_finished())
            && let Some(status) = self.status_job.take().and_then(|h| h.join().ok())
            && status != s.status
        {
            if s.status.dark != status.dark {
                self.desktop_dirty = true;
            }
            self.desktop_dirty |= s.pref.music_widget
                && (s.status.sound != status.sound || s.status.muted != status.muted);
            s.status = status;
            self.render = true;
        }
        if (self.system_dirty || self.last_status.elapsed().as_secs() >= 6)
            && self.status_job.is_none()
        {
            self.last_status = Instant::now();
            self.system_dirty = false;
            self.status_job = Some(std::thread::spawn(platform::status));
        }
        if s.work.editor.focus.is_some() {
            let on = (s.blink.elapsed().as_millis() / 530).is_multiple_of(2);
            if self.last_blink != on {
                self.last_blink = on;
                for v in &mut self.views {
                    v.dirty |= v.role == Windowed
                        || v.role == Overlay
                        || matches!(v.role,Client(a) if s.active()==Some(a));
                }
            }
        }
        if s.work.watch.since.is_some() && s.work.clock_tab == 1 && s.active() == Some(Clock) {
            for v in &mut self.views {
                v.dirty |= matches!(v.role, Client(Clock) | Windowed);
            }
        }
        if s.toast.as_ref().is_some_and(|v| v.until <= Instant::now()) {
            s.toast = None;
            s.restore = None;
            self.render = true;
        }
        if s.work.timer.since.is_some() && s.work.timer.value() >= s.work.timer_length {
            s.work.timer = Default::default();
            s.notify(s.t("Время вышло", "Time’s up"), Some(Clock));
            self.render = true;
        }
        self.update_available = self.updates.poll();
        self.render |= s.brightness_update();
        self.render |= s.poll_plugins();
        let covered = (0..self.displays.len()).all(|i| {
            self.platform.covered.contains(&i)
                || self.views.iter().any(|v| {
                    v.display == i
                        && (v.full || v.zoomed)
                        && !v.minimized
                        && v.role != Client(Settings)
                })
        });
        let (wall, settings) = self.wallpaper.poll(s, &mut self.art, &self.canvas, covered);
        self.desktop_dirty |= wall;
        if settings {
            self.render = true;
        }
        if wall && !s.shell {
            self.render = true;
        }
    }

    fn sync(&mut self) -> Result {
        if !self.state.shell {
            return Ok(());
        }
        let s = &mut self.state;
        let selected = self.selected;
        let island = s.addons.island_on() && s.panel == Panel::Closed;
        let cursor = s.addons.sprites.cursor.filter(|_| s.addons.on(LIGHT));
        self.views.retain(|v| match v.role {
            Client(a) => s.win(a).is_some() || s.leaving.as_ref().is_some_and(|l| l.win.app == a),
            Overlay => s.panel != Panel::Closed && v.display == selected,
            Island => island && v.display == self.primary,
            Firefly => s.addons.on(LIGHT),
            Notice => !island && s.toast.is_some() && v.display == selected,
            Update => self.update_available && v.display == self.primary,
            _ => true,
        });
        let mut needed: Vec<Role> = s.wins.iter().map(|w| Client(w.app)).collect();
        if s.panel != Panel::Closed {
            needed.push(Overlay);
        }
        if island {
            needed.push(Island)
        } else if s.toast.is_some() {
            needed.push(Notice);
        }
        if self.update_available {
            needed.push(Update);
        }
        for role in needed {
            if self.views.iter().all(|v| v.role != role) {
                self.add(
                    role,
                    if matches!(role, Island | Update) {
                        self.primary
                    } else {
                        selected
                    },
                )?;
            }
        }
        if let Some(d) = cursor
            && d < self.displays.len()
            && !self
                .views
                .iter()
                .any(|v| v.role == Firefly && v.display == d)
        {
            self.add(Firefly, d)?;
        }
        let s = &mut self.state;
        let focus = s.request_focus.take();
        let mut full = self.platform.fullscreen.clone();
        for v in &self.views {
            if v.full && !v.minimized {
                full.insert(v.display);
            }
        }
        for v in &mut self.views {
            let d = &self.displays[v.display];
            d.apply(s);
            let hidden = full.contains(&v.display);
            let show = match v.role {
                Firefly => !hidden && s.addons.sprites.cursor == Some(v.display),
                Dock | Top | Update | Notice | Island => !hidden,
                _ => true,
            };
            if let Client(a) = v.role {
                if let Some(win) = s.win(a) {
                    let wants = focus == Some(a) && s.panel == Panel::Closed;
                    if v.desired.is_none() || self.resize {
                        let min = a.minimum();
                        let (width, height) = (
                            (win.b.w * s.scale).round() as i32,
                            (win.b.h * s.scale).round() as i32,
                        );
                        v.win.set_size_request(
                            ((min.0 * s.scale) as i32).min(width),
                            ((min.1 * s.scale) as i32).min(height),
                        );
                        if self.resize && !v.full && !v.zoomed {
                            v.win.resize(width, height);
                        }
                        v.desired = Some(win.b);
                    }
                    let maximize = win.previous.is_some() && win.tile.is_none();
                    if maximize != v.zoomed && !v.full {
                        if maximize {
                            v.win.maximize();
                        } else {
                            v.win.unmaximize();
                        }
                        v.zoomed = maximize;
                    }
                    if win.tile != v.tile {
                        v.tile = win.tile;
                        let rect = v.role.bounds(d, s);
                        v.win.move_(rect.left, rect.top);
                        v.win.resize(rect.width(), rect.height());
                    }
                    if v.minimized != win.minimized
                        && !s.leaving.as_ref().is_some_and(|l| l.win.app == a)
                    {
                        if !self.layer {
                            if win.minimized {
                                v.win.iconify();
                            } else {
                                v.win.deiconify();
                            }
                        }
                        v.minimized = win.minimized;
                    }
                    // Sway may ignore xdg_toplevel.set_minimized. Withdrawing
                    // our own surface guarantees that Fold actually hides it.
                    v.show(!self.layer || !v.minimized);
                    if wants {
                        v.win.present();
                        if let (Some(x), Some(id)) = (&self.x, v.xid()) {
                            x.focus(id);
                        }
                    }
                    if self.render {
                        let title = v.role.label(s);
                        if v.win.title().as_deref() != Some(&title) {
                            v.win.set_title(&title);
                        }
                    }
                }
            } else {
                let rect = v.role.bounds(d, s);
                if v.rect != rect || self.resize {
                    v.place(rect, d, s, self.layer);
                }
                v.show(show);
                v.reserve(d, s, self.x.as_ref(), show && s.pref.bars);
            }
        }
        self.resize = false;
        Ok(())
    }
    fn needs_frame(&self) -> bool {
        self.views
            .iter()
            .any(|v| v.visible && !v.minimized && (v.animating || v.dirty || v.transition))
            || self.state.addons.frame
            || self.wallpaper.running(&self.state)
            || self.state.leaving.is_some()
            || self.state.work.watch.since.is_some() && self.state.active() == Some(Clock)
    }
    fn step(&mut self) -> Result {
        self.poll_platform();
        while let Some((id, e)) = INPUT.with_borrow_mut(|q| q.pop_front()) {
            self.handle(id, e)?;
            if self.done {
                break;
            }
        }
        self.replies();
        self.tick();
        self.process_addons();
        self.effects()?;
        if self.done {
            return Ok(());
        }
        if self.state.leaving.as_ref().is_some_and(|l| {
            !self.state.transitions()
                || l.at.elapsed().as_secs_f32()
                    >= self
                        .state
                        .pref
                        .window_motion
                        .seconds(self.state.duration(), l.fold, false)
        }) {
            self.state.leaving = None;
        }
        if self.render || self.desktop_dirty {
            self.monitor_files();
        }
        self.sync()?;
        for v in &mut self.views {
            if v.role == Windowed {
                v.show(true);
            }
            v.dirty |= if v.role == Desktop {
                self.desktop_dirty
            } else {
                self.render
            };
            if v.visible && !v.minimized && (v.dirty || v.animating) {
                v.paint(&mut self.state, &self.displays[v.display], &self.art)?;
            }
            if v.visible && !v.minimized {
                v.animate(&self.state);
            } else if v.transition {
                v.stop_transition();
            }
        }
        if self
            .state
            .trim_thumbnails(self.views.iter().flat_map(View::hits))
        {
            self.art
                .extra
                .get_mut()
                .retain(|k, _| self.state.requests.contains(k));
        }
        self.displays[self.selected].apply(&mut self.state);
        self.render = false;
        self.desktop_dirty = false;
        if !self.state.effects.is_empty() {
            self.effects()?;
        }
        Ok(())
    }
}
fn help() {
    println!(
        "Luma Shell {} (Linux)\n\
        luma-shell [--session | --windowed]\n\
        --finder | --folder PATH | --open FILE | --settings | --launcher\n\
        --search | --control-center | --mission | --desktop | --power\n\
        --wallpaper FILE | --terminal | --quit | --restore | --version | --help\n\
        --preview DIR | --gallery DIR",
        env!("CARGO_PKG_VERSION")
    );
}
pub fn run() -> Result {
    glib::set_prgname(Some("luma-shell"));
    glib::set_application_name("Luma Shell");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let arg = args.first().and_then(|a| a.to_str()).unwrap_or("");
    match arg {
        "--help" | "-h" => {
            help();
            return Ok(());
        }
        "--brightness-info" => {
            let mut s = State::new(Prefs::default(), platform::now(), true);
            print!("{}", brightness::probe(&mut s));
            return Ok(());
        }
        "--version" | "-V" => {
            println!("Luma Shell {} (Linux)", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "--gallery" | "--preview" => {
            return crate::showcase::render(
                Path::new(args.get(1).ok_or("output path required")?),
                arg == "--gallery",
            );
        }
        _ => (),
    }
    let cmd = Command::parse(arg, args.get(1).map(|s| s.as_os_str()))?;
    let control = if arg == "--windowed" {
        None
    } else {
        let Some(c) = Control::open(arg, &cmd)? else {
            return Ok(());
        };
        Some(c)
    };
    gtk::init().map_err(|_| "cannot open the graphical session")?;
    let display = gdk::Display::default().ok_or("no GDK display")?;
    let is_x = display.is::<gdkx11::X11Display>();
    let layer = !is_x && gtk_layer_shell::is_supported();
    let windowed = arg == "--windowed" || !is_x && !layer;
    if windowed && arg != "--windowed" {
        eprintln!(
            "Compositor lacks wlr-layer-shell. Running inside a window. Choose the Luma session at login for the full desktop."
        );
    }
    let host = Host::new(control, windowed, layer, cmd)?;
    // Wake immediately for window state changes on our own connections.
    // The slower timer below remains a fallback for other periodic tasks.
    use std::os::fd::AsRawFd;
    let watch = host
        .x
        .as_ref()
        .map(|x| x.conn.stream().as_raw_fd())
        .or_else(|| host.way.as_ref().map(wayland::Wayland::fd))
        .map(|fd| {
            let closed = glib::IOCondition::ERR | glib::IOCondition::HUP | glib::IOCondition::NVAL;
            let active = std::rc::Rc::new(Cell::new(true));
            let flag = active.clone();
            let source = glib::source::unix_fd_add_local(
                fd,
                glib::IOCondition::IN | closed,
                move |_, event| {
                    if event.intersects(closed) {
                        flag.set(false);
                        return glib::ControlFlow::Break;
                    }
                    step();
                    glib::ControlFlow::Continue
                },
            );
            (source, active)
        });
    if let Some(screen) = gdk::Screen::default() {
        screen.connect_monitors_changed(|_| queue(0, Event::DisplaysChanged));
    }
    HOST.with_borrow_mut(|h| *h = Some(host));
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        glib::unix_signal_add_local_once(signal, || queue(0, Event::Command(Command::Quit)));
    }
    glib::timeout_add_local(Duration::from_millis(100), || {
        step();
        glib::ControlFlow::Continue
    });
    wake();
    gtk::main();
    if let Some((source, active)) = watch
        && active.get()
    {
        source.remove();
    }
    HOST.with_borrow_mut(|h| {
        if let Some(mut host) = h.take() {
            host.save();
        }
    });
    Ok(())
}
