//! Session shell. The controller stays hidden, native clients participate in
//! Alt+Tab and every display gets its own desktop and two AppBars.
//! Nothing here replaces Winlogon or terminates the Windows shell.
use super::*;
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows::core::{BOOL, HSTRING};
const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
mod background;
pub(crate) mod brightness;
mod folder_handler;
mod fullscreen;
mod keys;
mod motion;
pub(crate) mod plugins;
pub mod rescue;
mod routing;
mod surfaces;
pub(crate) mod updates;
use surfaces::*;

const OWNER_CLASS: PCWSTR = w!("Luma.Shell.Owner.2");
const OWNER_TITLE: PCWSTR = w!("Luma Shell");
const CLIENT_CLASS: PCWSTR = w!("Luma.Shell.Window.2");
const PANEL_CLASS: PCWSTR = w!("Luma.Shell.Strip.2");
const WALL_CLASS: PCWSTR = w!("Luma.Shell.Desktop.2");
const WM_COMMAND_SHELL: u32 = WM_APP + 41;
const APPBAR_MESSAGE: u32 = WM_APP + 42;
const START: usize = 1;
const FINDER: usize = 2;
const SETTINGS: usize = 3;
const SEARCH: usize = 4;
const TRAY_READY: usize = 5;
const REPOSITION: usize = 6;
const ENABLE_PIN_SYNC: usize = 7;
thread_local! {
    static SURFACE:Cell<isize>=const{Cell::new(0)};
    static DROPS:RefCell<Vec<(HWND,POINT,Vec<PathBuf>)>>=const{RefCell::new(Vec::new())};
    static SHELL_QUEUE:RefCell<Vec<(HWND,Event)>>=const{RefCell::new(Vec::new())};
    static SHELL_MESSAGE:Cell<u32>=const{Cell::new(0)};
    static ATTENTION:Cell<isize>=const{Cell::new(0)};
    static TASKBAR_CREATED:Cell<u32>=const{Cell::new(0)};
    static MIN_SIZE:RefCell<Vec<(HWND,POINT)>>=const{RefCell::new(Vec::new())};
}
pub(super) fn forward(e: Event) -> bool {
    let current = SURFACE.get();
    if current == 0 {
        return false;
    }
    enqueue(HWND(current as *mut _), e);
    true
}
fn enqueue(h: HWND, e: Event) {
    SHELL_QUEUE.with_borrow_mut(|q| {
        if let Some((prev, old)) = q.last_mut()
            && h == *prev
            && matches!(
                (*old, e),
                (Event::Motion(_), Event::Motion(_))
                    | (Event::Resize, Event::Resize)
                    | (Event::Paint, Event::Paint)
            )
        {
            *old = e;
            return;
        }
        q.push((h, e));
    });
}
unsafe extern "system" fn session_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY | WM_NCDESTROY => return DefWindowProcW(h, msg, wp, lp),
            WM_SYSKEYDOWN
                if wp.0 == VK_F4.0 as usize
                    && held(VK_MENU)
                    && rescue::class_of(h) == "Luma.Shell.Desktop.2" =>
            {
                if lp.0 & (1 << 30) == 0 {
                    enqueue(h, Event::Key(VK_F4, false, false, true));
                }
                return LRESULT(0);
            }
            // Resizable clients draw all the way to the window edge. Keep the
            // sizing style, but never let Windows paint a second frame over
            // the client on restore. -1 updates activation without repainting.
            WM_NCCALCSIZE | WM_NCHITTEST | WM_NCPAINT | WM_NCACTIVATE
                if GetWindowLongPtrW(h, GWL_STYLE) & WS_THICKFRAME.0 as isize != 0 =>
            {
                return match msg {
                    WM_NCHITTEST => LRESULT(HTCLIENT as isize),
                    WM_NCACTIVATE => DefWindowProcW(h, msg, wp, LPARAM(-1)),
                    _ => LRESULT(0),
                };
            }
            WM_ACTIVATE => {
                enqueue(h, Event::Active(wp.0 & 0xffff != WA_INACTIVE as usize));
                return DefWindowProcW(h, msg, wp, lp);
            }
            WM_ACTIVATEAPP => return DefWindowProcW(h, msg, wp, lp),
            WM_MOUSEACTIVATE
                if GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_NOACTIVATE.0 as isize != 0 =>
            {
                return LRESULT(MA_NOACTIVATE as isize);
            }
            WM_WINDOWPOSCHANGING if rescue::class_of(h) == "Luma.Shell.Desktop.2" && lp.0 != 0 => {
                let pos = &mut *(lp.0 as *mut WINDOWPOS);
                if !pos.flags.contains(SWP_NOZORDER) {
                    pos.hwndInsertAfter = HWND_BOTTOM;
                }
                pos.flags |= SWP_NOACTIVATE;
                return LRESULT(0);
            }
            WM_GETMINMAXINFO if lp.0 != 0 => {
                let ret = DefWindowProcW(h, msg, wp, lp);
                if let Some((_, p)) = MIN_SIZE.with_borrow(|v| v.iter().find(|v| v.0 == h).copied())
                {
                    (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = p;
                }
                return ret;
            }
            WM_DPICHANGED if rescue::class_of(h) != "Luma.Shell.Window.2" => {
                enqueue(h, Event::Display);
                return LRESULT(0);
            }
            WM_MOVE => {
                enqueue(h, Event::Resize);
                return LRESULT(0);
            }
            WM_COPYDATA if rescue::class_of(h) == "Luma.Shell.Owner.2" => {
                return LRESULT(routing::accept_folder(lp) as isize);
            }
            WM_DROPFILES => {
                if let Ok((p, files)) =
                    crate::fileops::receive(windows::Win32::UI::Shell::HDROP(wp.0 as *mut _))
                {
                    DROPS.with_borrow_mut(|q| q.push((h, p, files)));
                }
                return LRESULT(0);
            }
            WM_COMMAND_SHELL => {
                enqueue(h, Event::Hotkey(wp.0));
                return LRESULT(0);
            }
            APPBAR_MESSAGE => {
                if wp.0 == windows::Win32::UI::Shell::ABN_POSCHANGED as usize {
                    enqueue(h, Event::Hotkey(REPOSITION));
                } else if wp.0 == windows::Win32::UI::Shell::ABN_FULLSCREENAPP as usize {
                    routing::Router::appbar_change();
                }
                return LRESULT(0);
            }
            WM_QUERYENDSESSION => return LRESULT(1),
            WM_ENDSESSION if wp.0 != 0 => {
                enqueue(h, Event::Close);
                return LRESULT(0);
            }
            _ if msg != 0 && msg == SHELL_MESSAGE.get() => {
                const HSHELL_FLASH: usize = HSHELL_REDRAW as usize | 0x8000;
                if wp.0 == HSHELL_FLASH {
                    ATTENTION.set(lp.0)
                }
                return LRESULT(0);
            }
            _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
                enqueue(h, Event::Hotkey(TRAY_READY));
                return LRESULT(0);
            }
            _ => (),
        }
        let prev = SURFACE.replace(h.0 as isize);
        let ret = proc(h, msg, wp, lp);
        SURFACE.set(prev);
        ret
    }
}
fn controller(test: bool) -> Result<HWND> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadIconW(Some(inst), PCWSTR(std::ptr::without_provenance::<u16>(1)))
            .unwrap_or_default();
        for name in [OWNER_CLASS, CLIENT_CLASS, PANEL_CLASS, WALL_CLASS] {
            let cls = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                hInstance: inst,
                lpfnWndProc: Some(session_proc),
                hIcon: icon,
                hIconSm: icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: name,
                ..Default::default()
            };
            if RegisterClassExW(&cls) == 0 {
                return Err(Error::from_thread());
            }
        }
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            OWNER_CLASS,
            if test {
                w!("Luma Shell · hidden test")
            } else {
                OWNER_TITLE
            },
            WS_POPUP,
            0,
            0,
            640,
            480,
            None,
            None,
            Some(inst),
            None,
        )
    }
}

fn profile(test: Option<&Path>) -> TestResult<(Prefs, PathBuf)> {
    let file = if let Some(dir) = test {
        std::fs::create_dir_all(dir)?;
        dir.join("check-shell.json")
    } else {
        Prefs::path().with_file_name("shell.json")
    };
    if test.is_none() && file.exists() {
        return Ok(Prefs::open_profile(&file)?);
    }
    let mut p = if test.is_some() {
        Prefs::default()
    } else {
        Prefs::load(&Prefs::path()).unwrap_or_default()
    };
    p.dock = vec![Pin::Local(Finder), Pin::Local(Apps), Pin::Local(Settings)];
    p.edge_bars = false;
    p.hotkeys = false;
    p.recent = true;
    p.show_desktop = true;
    p.sync_pins = true;
    p.overrides
        .retain(|(app, _)| !matches!(app, Finder | Settings | Apps));
    Ok((p, file))
}

use crate::addons::LIGHT;
use Role::{Client, Desktop, Dock, Firefly, Island, Notice, Overlay, Top, Update};
pub(super) mod extras;
#[derive(Clone, Copy)]
struct Drag {
    hwnd: HWND,
    app: App,
    from: POINT,
    initial: RECT,
    edges: u8,
    dragged: bool,
}
struct Session {
    extras: extras::Runtime,
    graphics: crate::paint::LauncherDevice,
    host: Host,
    screens: Vec<Display>,
    views: Vec<View>,
    target: usize,
    drag: Option<Drag>,
    motion: Option<motion::Effect>,
    external_motion: motion::native::External,
    jelly: motion::native::Worker,
    keys: Option<keys::Keys>,
    guard: Option<rescue::Guard>,
    router: routing::Router,
    folder_handler: folder_handler::Registration,
    background: background::Background,
    updates: updates::Updater,
    started: bool,
    applied: bool,
    bar_refresh: bool,
    layout_pending: bool,
    panel: Panel,
    last_fg: HWND,
    fullscreen: Vec<bool>,
    bounds_recheck: Option<Instant>,
    poll: Instant,
    last_devices: Instant,
    last_tasks: Instant,
    last_frame: Instant,
    trim_after: Option<Instant>,
    frame_timer: Option<HANDLE>,
    redraws: usize,
    last_notice: bool,
    back_to: HWND,
    allow_explorer: Option<(PathBuf, Instant)>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(timer) = self.frame_timer.take() {
            unsafe {
                let _ = CloseHandle(timer);
            }
        }
        routing::Router::protect(false);
        self.folder_handler.set(false);
        self.keys.take();
        self.extras = Default::default();
        self.motion.take();
        self.external_motion.reset();
        self.jelly.reset();
        self.views.clear();
        if self.applied
            && let Some(g) = &self.guard
        {
            g.restore();
        }
        self.host.save();
        let _ = self.host.hotkeys.set(false);
        unsafe {
            let _ = DestroyWindow(self.host.hwnd);
        }
    }
}
impl Session {
    fn new(test: Option<&Path>) -> TestResult<Self> {
        let (mut prefs, path) = profile(test)?;
        if test.is_none() && std::env::args_os().any(|s| s == "--sync-pins") {
            // Explicit opt-in for profiles where an old Dock edit silently
            // disabled imports. Merge the current list without exporting it.
            if !prefs.sync_pins {
                prefs.sync_pins = true;
                prefs.last_windows_pins.clear();
            }
            prefs.sync_quick_access = true;
        }
        let saved = (prefs.wall == 5).then(|| PathBuf::from(&prefs.picture));
        if saved.is_some() {
            prefs.wall = 0;
        }
        let screens = enumerate()?;
        let hwnd = controller(TESTING.get())?;
        let mut host = Host::init(hwnd, prefs, path, true)?;
        host.state.shell = true;
        if !TESTING.get() {
            host.state.init_plugins();
            host.state.init_addons();
        }
        host.state.settings.page = Page::Shell;
        host.state.input = crate::settings_db::InputValues::current();
        host.state.effects.push(Effect::Job(Job::Settings));
        host.state.full = true;
        host.state.auto_start = rescue::at_login();
        host.state.mark();
        let early = Instant::now() - Duration::from_secs(20);
        let mut v = Self {
            host,
            screens,
            target: 0,
            views: Vec::new(),
            extras: Default::default(),
            drag: None,
            motion: None,
            external_motion: Default::default(),
            jelly: Default::default(),
            keys: None,
            guard: None,
            router: Default::default(),
            folder_handler: Default::default(),
            background: Default::default(),
            updates: Default::default(),
            started: false,
            applied: false,
            bar_refresh: false,
            layout_pending: false,
            panel: Panel::Closed,
            last_fg: HWND::default(),
            fullscreen: Vec::new(),
            bounds_recheck: None,
            poll: early,
            last_devices: early,
            last_tasks: early,
            graphics: Default::default(),
            last_frame: early,
            trim_after: None,
            // One-shot timer. Do not change timer resolution for the entire desktop.
            frame_timer: unsafe {
                CreateWaitableTimerExW(
                    None,
                    None,
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS.0,
                )
                .ok()
            },
            redraws: 0,
            last_notice: false,
            back_to: HWND::default(),
            allow_explorer: None,
        };
        v.build_desktops()?;
        v.prepare(0);
        if let Some(file) = saved {
            v.background.select(&mut v.host.state, file, true);
        }
        Ok(v)
    }
    fn add(&mut self, role: Role, d: usize) -> Result<usize> {
        let i = self.views.len();
        let view = View::create(
            role,
            d,
            self.screens[d],
            &self.host.state,
            &self.host.art,
            &mut self.graphics,
        )?;
        if role == Desktop && self.screens[d].primary {
            view.canvas.share_device(&mut self.graphics);
        }
        self.views.push(view);
        Ok(i)
    }
    fn which(&self, role: Role, d: usize) -> Option<usize> {
        self.views
            .iter()
            .position(|v| v.role == role && v.display == d)
    }
    fn prepare(&mut self, target: usize) {
        let d = target.min(self.screens.len() - 1);
        self.target = d;
        let s = &mut self.host.state;
        self.screens[d].apply(s);
        if let Some(v) = self.views.iter().find(|v| v.role == Dock && v.display == d) {
            v.dock_context(s);
        }
        if s.dock_items.is_empty() {
            s.arrange_dock();
        }
    }
    fn repaint(&mut self, wall: bool) {
        for v in &mut self.views {
            if wall || v.role != Desktop {
                v.render = true;
            }
        }
    }
    fn build_desktops(&mut self) -> TestResult {
        self.host.art.reset_displays();
        self.host.state.addons.gravity = Default::default();
        self.motion.take();
        self.external_motion.reset();
        self.jelly.reset();
        self.host.state.brightness.reset();
        self.host.state.layout.monitors = self.screens.iter().map(|d| d.rect).collect();
        self.host.state.layout.slots.clear();
        self.drag = None;
        self.target = self.target.min(self.screens.len() - 1);
        self.views.retain(|v| v.role.client().is_some());
        self.host.state.displays = self
            .screens
            .iter()
            .enumerate()
            .map(|(i, d)| {
                format!(
                    "{}  ·  {} × {}  ·  {}%",
                    i + 1,
                    width(d.rect),
                    height(d.rect),
                    d.dpi * 100 / 96
                )
            })
            .collect();
        for i in 0..self.screens.len() {
            self.prepare(i);
            self.add(Desktop, i)?;
            self.add(Top, i)?;
            self.add(Dock, i)?;
        }
        for v in &mut self.views {
            if let Client(a) = v.role {
                let (x, y) = ((v.rc.left + v.rc.right) / 2, (v.rc.top + v.rc.bottom) / 2);
                v.display = display_for(&self.screens, POINT { x, y });
                let d = self.screens[v.display];
                let s = &mut self.host.state;
                d.apply(s);
                s.arrange_dock();
                let bounds = s.work_area();
                let b = d.logical(v.rc, s.scale).keep_in(bounds);
                if let Some(w) = s.window_mut(a) {
                    w.b = b;
                }
                v.render = true;
            }
        }
        self.host.state.dismiss();
        self.panel = Panel::Closed;
        self.bar_refresh = true;
        Ok(())
    }
    fn start(&mut self) -> TestResult {
        self.guard = Some(rescue::Guard::start(self.host.hwnd, TESTING.get())?);
        self.host.state.competing_bars = self.guard.as_ref().is_some_and(|g| g.found_other());
        self.started = true;
        if !TESTING.get() {
            self.router.start();
        }
        self.integrate()?;
        self.process_addons();
        self.sync()?;
        self.render()?;
        Ok(())
    }
    fn integrate(&mut self) -> TestResult {
        if TESTING.get() || !self.started {
            return Ok(());
        }
        let s = &mut self.host.state;
        let mode = (s.pref.start_keys, s.pref.route_folders);
        if self.keys.as_ref().is_some_and(|k| k.mode != mode) {
            self.keys = None;
        }
        if (mode.0 || mode.1) && self.keys.is_none() {
            self.keys = Some(keys::Keys::install(self.host.hwnd, mode)?);
        }
        if self.router.enable(s.pref.route_folders) {
            self.allow_explorer = None;
        }
        self.folder_handler.set(s.pref.route_folders);
        if self.host.hotkeys.set(s.pref.hotkeys).is_err() {
            s.pref.hotkeys = false;
            s.mark();
            s.notify(s.t("Сочетание занято", "Shortcut in use"), None);
        }
        if self.applied != s.pref.bars {
            self.applied = s.pref.bars;
            routing::Router::protect(self.applied);
            for v in &mut self.views {
                if v.role.bar() {
                    v.release();
                    v.render = true;
                }
            }
            if self.applied {
                rescue::conceal();
            } else if let Some(g) = &self.guard {
                g.restore();
            }
            self.bar_refresh = true;
        }
        Ok(())
    }
    fn command(&mut self, id: usize) {
        match id {
            TRAY_READY => {
                for v in &mut self.views {
                    v.reset_claim();
                }
                self.bar_refresh = true;
                if self.applied {
                    rescue::conceal();
                }
                return;
            }
            REPOSITION => {
                self.bar_refresh = true;
                return;
            }
            _ => (),
        }
        self.prepare(display_for(&self.screens, pointer()));
        let s = &mut self.host.state;
        let toggle = |s: &mut State, p: Panel| {
            if s.panel == p {
                s.dismiss()
            } else {
                s.show_panel(p, Rect::default())
            }
        };
        match id {
            ENABLE_PIN_SYNC => {
                if !s.pref.sync_pins {
                    s.toggle(Toggle::SyncPins);
                }
                if !s.pref.sync_quick_access {
                    s.toggle(Toggle::QuickAccess);
                }
                s.page(Page::Dock);
            }
            START => toggle(s, Panel::Launchpad),
            FINDER => s.launch_app(Finder),
            SETTINGS => s.open_win(Settings),
            SEARCH | 901 => toggle(s, Panel::Spotlight),
            902 => s.dispatch(Act::HideAll, Rect::default()),
            _ => return,
        }
        self.repaint(false);
    }
    fn handle(&mut self, h: HWND, e: Event) -> TestResult {
        if let Event::Hotkey(cmd) = e {
            if h == self.host.hwnd || cmd == REPOSITION {
                self.command(cmd);
            }
            return Ok(());
        }
        if let Event::Display = e {
            self.layout_pending = true;
            return Ok(());
        }
        if h == self.host.hwnd {
            if matches!(e, Event::Close) {
                self.host.done = true;
            }
            return Ok(());
        }
        let Some(idx) = self.views.iter().position(|v| v.hwnd == h) else {
            return Ok(());
        };
        let role = self.views[idx].role;
        if role == Desktop && matches!(e, Event::Key(VK_F4, _, _, true)) {
            if !TESTING.get()
                && unsafe { GetForegroundWindow() } == h
                && platform::shutdown_dialog().is_err()
            {
                self.host
                    .state
                    .notify("Не удалось открыть диалог Windows", None);
            }
            return Ok(());
        }
        let display = self.views[idx].display;
        let d = self.screens[display];
        match e {
            Event::Close => {
                if let Client(a) = role {
                    self.host.state.dispatch(Act::Close(a), Rect::default());
                }
                if role == Overlay {
                    self.host.state.dismiss();
                }
                self.repaint(false);
                return Ok(());
            }
            Event::Paint => {
                if !role.bar() {
                    self.views[idx].render = true;
                }
                return Ok(());
            }
            Event::Active(on) => {
                if role == Overlay && !on && self.host.state.panel != Panel::Closed {
                    self.host.state.dismiss();
                    self.host.state.pressed = None;
                    self.back_to = HWND::default();
                    self.repaint(false);
                }
                if let Client(a) = role
                    && on
                    && self.host.state.panel == Panel::Closed
                    && self.host.state.active() != Some(a)
                {
                    self.host.state.focus_win(a);
                    self.host.state.request_focus = None;
                    self.repaint(false);
                }
                return Ok(());
            }
            Event::Resize => {
                if let Client(a) = role {
                    let v = &mut self.views[idx];
                    let minimized = unsafe { IsIconic(h) }.as_bool();
                    if v.minimized != minimized
                        && let Some(w) = self.host.state.window_mut(a)
                    {
                        w.minimized = minimized;
                    }
                    if !minimized
                        && let Some(rc) = rect_of(h)
                        && rc != v.rc
                        && width(rc) > 0
                        && height(rc) > 0
                    {
                        v.display = display_for(
                            &self.screens,
                            POINT {
                                x: (rc.left + rc.right) / 2,
                                y: (rc.top + rc.bottom) / 2,
                            },
                        );
                        let d = self.screens[v.display];
                        let scale = d.scale(&self.host.state);
                        v.change_rect(rc, d, &self.host.state, &self.host.art)?;
                        if let Some(w) = self.host.state.window_mut(a) {
                            w.b = d.logical(rc, scale);
                        }
                    }
                }
                return Ok(());
            }
            Event::Cancel => {
                if self.host.state.plugins.swipe {
                    self.host.state.swipe_grid(0., true);
                }
                self.drag = None;
                if self.host.state.layout.dragging.take().is_some() {
                    self.repaint(true);
                }
                if self.host.state.pressed.take().is_some() {
                    self.views[idx].render = true;
                }
                return Ok(());
            }
            Event::Motion(p) | Event::Up(p) if self.drag.is_some_and(|drag| drag.hwnd == h) => {
                let mut drag = self.drag.take().unwrap();
                let actual = if TESTING.get() {
                    POINT {
                        x: p.x + self.views[idx].rc.left,
                        y: p.y + self.views[idx].rc.top,
                    }
                } else {
                    pointer()
                };
                let up = matches!(e, Event::Up(_));
                self.move_client(idx, &mut drag, actual, up)?;
                if up && drag.dragged && drag.edges == 0 {
                    self.extras.release = Some(h.0 as isize);
                }
                if !up {
                    self.drag = Some(drag);
                }
                return Ok(());
            }
            _ => (),
        }
        if !matches!(e, Event::Motion(_)) || matches!(role, Overlay) {
            self.prepare(display);
        }
        // A fast second click can arrive before the task poll. The Dock is
        // non-activating, so the foreground HWND still identifies the app.
        if role == Dock && matches!(e, Event::Up(_)) && !TESTING.get() {
            let fg = unsafe { GetForegroundWindow() };
            let own = self.views.iter().find(|v| v.hwnd == fg);
            let s = &mut self.host.state;
            s.external = if own.is_none() && !fg.is_invalid() {
                Some(fg.0 as isize)
            } else {
                None
            };
            if let Some(app) = own.and_then(|v| v.role.client()) {
                if s.active() != Some(app) && s.panel == Panel::Closed {
                    s.focus_win(app);
                    s.request_focus = None;
                }
            } else if own.is_some_and(|v| v.role == Desktop) {
                s.on_desktop = true;
            }
            for t in &mut s.tasks {
                t.minimized = unsafe { IsIconic(HWND(t.hwnd as _)) }.as_bool();
            }
        }
        let v = &mut self.views[idx];
        let s = &mut self.host.state;
        let old_panel = s.panel;
        v.context(s, d);
        let at = |p| v.client_point(p, d);
        let mut local = false;
        match e {
            Event::Down(p, shift, ctrl) => {
                s.browser.modifiers = (ctrl, shift);
                if role == Desktop {
                    v.front();
                    s.on_desktop = true;
                }
                let p = at(p);
                let hit = s.hit(p);
                if role.client().is_some() {
                    s.addons.gravity.cancel(h.0 as isize);
                }
                if let Act::Move(app) | Act::Resize(app, _) = hit.act
                    && let Client(_) = role
                {
                    if s.active() != Some(app) {
                        s.focus_win(app);
                    }
                    let edges = if let Act::Resize(_, edges) = hit.act {
                        edges
                    } else {
                        0
                    };
                    let from = POINT {
                        x: v.rc.left + (p.x * v.scale) as i32,
                        y: v.rc.top + (p.y * v.scale) as i32,
                    };
                    self.drag = Some(Drag {
                        hwnd: h,
                        app,
                        edges,
                        from,
                        initial: v.rc,
                        dragged: false,
                    });
                    s.pressed = None;
                } else {
                    s.down(p, &v.canvas, shift);
                    if matches!(hit.act, Act::Slide(_)) {
                        v.render = true;
                        local = true;
                    }
                }
            }
            Event::Motion(p) => {
                let p = at(p);
                v.render |= s.move_pointer(p, &v.canvas) || matches!(role, Dock) && p.y >= 0.;
                cursor(s.hover);
                // Only this surface has a moving thumb. The model is unchanged until Up.
                local = true;
            }
            Event::Up(p) => s.up(at(p)),
            Event::Context(p) => s.context(at(p)),
            Event::Wheel(p, lines) => s.wheel(at(p), lines),
            Event::Key(k, ctrl, shift, alt) => {
                s.key(k, ctrl, shift, alt, &v.canvas);
                s.caret_visible(&v.canvas);
            }
            Event::Text(unit) => {
                if (0xd800..=0xdbff).contains(&unit) {
                    self.host.high = Some(unit);
                } else {
                    let ch = if let Some(hi) = self.host.high.take()
                        && (0xdc00..=0xdfff).contains(&unit)
                    {
                        0x10000 + ((u32::from(hi) - 0xd800) << 10) + u32::from(unit) - 0xdc00
                    } else {
                        u32::from(unit)
                    };
                    if let Some(ch) = char::from_u32(ch) {
                        s.type_char(ch);
                        s.caret_visible(&v.canvas);
                    }
                }
            }
            _ => (),
        }
        if role.client().is_some() && old_panel != s.panel && s.panel != Panel::Closed {
            let pos = d.local(v.rc.left, v.rc.top, v.scale);
            s.anchor = s.anchor.shift(pos.x, pos.y);
        }
        v.finish(s);
        if role == Desktop && s.layout.dragging.is_some() {
            for desk in self.views.iter_mut().filter(|d| d.role == Desktop) {
                desk.render = true;
            }
            return Ok(());
        }
        // Text input, a swipe or a page turn is confined to this launcher.
        if role == Overlay
            && old_panel == Panel::Launchpad
            && s.panel == old_panel
            && matches!(
                e,
                Event::Wheel(..) | Event::Text(_) | Event::Down(..) | Event::Up(_) | Event::Key(..)
            )
        {
            v.render = true;
            return Ok(());
        }
        if !local {
            v.render = true;
            self.repaint(matches!(role, Desktop | Client(Settings)));
        }
        Ok(())
    }

    fn move_client(&mut self, i: usize, drag: &mut Drag, p: POINT, up: bool) -> TestResult {
        let d = display_for(&self.screens, p);
        self.prepare(d);
        let s = &mut self.host.state;
        let v = &mut self.views[i];
        let delta = (p.x - drag.from.x, p.y - drag.from.y);
        let b = drag.initial;
        drag.dragged |= delta.0.abs() >= 4 || delta.1.abs() >= 4;
        if drag.dragged {
            let mut next = b;
            if drag.edges == 0 {
                next = at(b.left + delta.0, b.top + delta.1, width(b), height(b));
                if let Some(old) = s.win(drag.app).and_then(|w| w.previous) {
                    let ratio = (drag.from.x - b.left) as f32 / width(b).max(1) as f32;
                    let new_w = (old.w * s.scale) as i32;
                    next = at(
                        p.x - (ratio * new_w as f32) as i32,
                        p.y - (drag.from.y - b.top).min(40),
                        new_w,
                        (old.h * s.scale) as i32,
                    );
                    drag.initial = next;
                    drag.from = p;
                }
            } else {
                let mins = drag.app.minimum();
                let (w, h) = ((mins.0 * v.scale) as i32, (mins.1 * v.scale) as i32);
                if drag.edges & 1 != 0 {
                    next.left = (b.left + delta.0).min(b.right - w);
                }
                if drag.edges & 2 != 0 {
                    next.right = (b.right + delta.0).max(b.left + w);
                }
                if drag.edges & 4 != 0 {
                    next.top = (b.top + delta.1).min(b.bottom - h);
                }
                if drag.edges & 8 != 0 {
                    next.bottom = (b.bottom + delta.1).max(b.top + h);
                }
            }
            let screen = self.screens[d];
            let mut logical = screen.logical(next, s.scale);
            if up {
                logical.y = logical.y.clamp(35., (s.screen.h - 50.).max(35.));
                logical.x = logical.x.clamp(65. - logical.w, (s.screen.w - 65.).max(0.));
            }
            if let Some(w) = s.window_mut(drag.app) {
                w.b = logical;
                w.previous = None;
                w.tile = None;
            }
            if up && drag.edges == 0 {
                let x = p.x - screen.rect.left;
                if p.y - screen.rect.top <= 3 {
                    s.dispatch(Act::Max(drag.app), Rect::default());
                } else if x <= 3 || x >= width(screen.rect) - 4 {
                    s.dispatch(Act::Tile(drag.app, x <= 3), Rect::default());
                }
            }
            v.display = d;
        } else if drag.edges == 0 && up {
            let point = pt(p.x as f32, p.y as f32);
            let double = s.last_click.is_some_and(|(when, act, old)| {
                act == Act::Move(drag.app)
                    && old.distance(point) < 7.
                    && when.elapsed() < Duration::from_millis(440)
            });
            if double {
                s.dispatch(Act::Max(drag.app), Rect::default());
                s.last_click = None;
            } else {
                s.last_click = Some((Instant::now(), Act::Move(drag.app), point));
            }
        }
        Ok(())
    }
    // Reflow once per committed scale or Dock change. Keep each window's
    // physical centre on its own monitor, including the eventual restore rect.
    fn reflow(&mut self) {
        let target = self.target;
        for i in 0..self.screens.len() {
            self.prepare(i);
            let s = &mut self.host.state;
            let area = s.work_area();
            for v in self.views.iter_mut().filter(|v| v.display == i) {
                let Client(app) = v.role else { continue };
                let ratio = v.scale / s.scale;
                v.set_scale(s.scale);
                let Some(w) = s.window_mut(app) else { continue };
                let fit = |b: Rect| {
                    b.shift(b.cx() * (ratio - 1.), b.cy() * (ratio - 1.))
                        .keep_in(area)
                };
                if let Some(previous) = w.previous {
                    w.previous = Some(fit(previous));
                    w.b = placed_bounds(area, app, w.tile);
                } else {
                    w.b = fit(w.b);
                }
            }
        }
        self.prepare(target);
    }
    fn sync(&mut self) -> TestResult {
        self.integrate()?;
        self.animate_clients();
        let s = &self.host.state;
        let old = self.panel;
        let panel = s.panel;
        let previous = old != Panel::Closed;
        let opened = panel != Panel::Closed;
        let island = s.addons.island_on() && !opened;
        let notice = s.toast.is_some() && !island;
        let offer = self.updates.available()
            && !opened
            && !self.fullscreen.first().copied().unwrap_or_default();
        let target = self.target;
        let restore_focus = previous
            && !opened
            && s.request_focus.is_none()
            && !s
                .effects
                .iter()
                .any(|e| matches!(e, Effect::Launch(_) | Effect::Focus(_)));
        let count = self.views.len();
        self.views.retain(|v| match v.role {
            Client(a) => s.win(a).is_some(),
            Overlay => opened && v.display == target,
            Island => island && v.display == 0,
            Firefly => s.addons.on(LIGHT),
            Notice => notice && v.display == target,
            Update => offer && v.display == 0,
            _ => true,
        });
        if self.views.len() < count {
            self.trim_after = Some(Instant::now() + Duration::from_secs(2));
        }
        if previous && !opened {
            self.host.previews = Previews::default();
            if restore_focus && !TESTING.get() && !self.back_to.is_invalid() {
                unsafe {
                    if IsWindow(Some(self.back_to)).as_bool() && GetForegroundWindow().is_invalid()
                    {
                        let _ = SetForegroundWindow(self.back_to);
                    }
                }
            }
            self.back_to = HWND::default();
        }
        if old != panel {
            self.repaint(false);
            self.panel = panel;
        }
        for i in 0..self.host.state.wins.len() {
            let app = self.host.state.wins[i].app;
            if !self.views.iter().any(|v| v.role == Client(app)) {
                let idx = self.add(Client(app), target)?;
                self.views[idx].render = true;
                if self.host.state.transitions() && !self.host.state.wins[i].minimized {
                    self.begin_motion(idx, motion::Kind::Open);
                }
            }
        }
        if opened && self.which(Overlay, target).is_none() {
            if !previous {
                self.back_to = unsafe { GetForegroundWindow() };
            }
            self.add(Overlay, target)?;
        }
        if notice && self.which(Notice, target).is_none() {
            self.add(Notice, target)?;
        }
        if island && self.which(Island, 0).is_none() {
            self.add(Island, 0)?;
        }
        if let Some(d) = self.host.state.addons.sprites.cursor
            && self.host.state.addons.on(LIGHT)
            && d < self.screens.len()
            && self.which(Firefly, d).is_none()
        {
            self.add(Firefly, d)?;
        }
        self.last_notice = notice;
        if offer && self.which(Update, 0).is_none() {
            self.add(Update, 0)?;
        }
        let state = &self.host.state;
        for v in &mut self.views {
            let d = self.screens[v.display];
            let scale = d.scale(state);
            match v.role {
                Client(a) => {
                    let Some(w) = state.win(a) else { continue };
                    v.set_transitions(state.transitions());
                    if v.minimized != w.minimized {
                        v.minimized = w.minimized;
                        // Restore can discard the HWND backing pixels without
                        // changing the client size or sending another WM_PAINT.
                        v.render |= !w.minimized;
                        if !TESTING.get() && unsafe { IsIconic(v.hwnd) }.as_bool() != w.minimized {
                            unsafe {
                                let _ = ShowWindow(
                                    v.hwnd,
                                    if w.minimized { SW_MINIMIZE } else { SW_RESTORE },
                                );
                            }
                        }
                    }
                    if w.minimized {
                        continue;
                    }
                    let rc = d.device(w.b, scale);
                    if rc != v.rc && !unsafe { IsZoomed(v.hwnd) }.as_bool() {
                        v.place_client(rc);
                    }
                    v.change_rect(rc, d, state, &self.host.art)?;
                }
                _ => {
                    let rc = v.role.bounds(d, state);
                    v.change_rect(rc, d, state, &self.host.art)?;
                }
            }
        }
        Ok(())
    }
    fn render(&mut self) -> TestResult {
        let frame_start = Instant::now();
        let focus = self.host.state.request_focus.take();
        let mut reinstate = false;
        let mut front = None;
        let bars = self.host.state.pref.bars;
        let mut drew = false;
        for (idx, v) in self.views.iter_mut().enumerate() {
            if v.minimized {
                continue;
            }
            let d = self.screens[v.display];
            let mut show = true;
            if matches!(v.role, Island | Firefly)
                && (self.fullscreen.get(v.display).copied().unwrap_or(false)
                    || v.role == Firefly
                        && self.host.state.addons.sprites.cursor != Some(v.display))
            {
                if v.visible {
                    v.show(false)
                }
                continue;
            }
            if v.role.bar() {
                let covered = self.fullscreen.get(v.display).copied().unwrap_or(false);
                show = !covered && (bars || v.role == Top);
                if !show {
                    v.show(false);
                    // Keep the work area stable across F11 so maximized
                    // windows underneath never expand into the bars.
                    if v.role == Dock && (!bars || self.host.state.pref.hide) {
                        v.release();
                    }
                    continue;
                }
            }
            if v.render || v.moving || !v.visible {
                v.paint(&mut self.host.state, d, &self.host.art)?;
                self.redraws += 1;
                drew = true;
                if v.role == Overlay {
                    v.context(&mut self.host.state, d);
                    self.host.previews.sync(v.hwnd, &self.host.state);
                    v.finish(&mut self.host.state);
                }
            }
            if v.role.bar() {
                v.reserve(d, &self.host.state, self.bar_refresh);
            }
            if !v.visible {
                v.show(show);
                if v.role == Overlay {
                    front = Some(idx);
                }
                if v.role == Desktop {
                    reinstate = true;
                }
            }
            if v.role.client().is_some() && v.role.client() == focus {
                front = Some(idx);
            }
        }
        if reinstate && !TESTING.get() {
            for v in &mut self.views {
                if v.role == Desktop {
                    unsafe {
                        let _ = SetWindowPos(
                            v.hwnd,
                            Some(HWND_BOTTOM),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                    v.render = true;
                }
            }
        }
        if let Some(i) = front {
            self.views[i].front();
        }
        drew |= self.motion_frame();
        let allow_external = self.guard.is_some()
            && self.motion.is_none()
            && self.drag.is_none()
            && !TESTING.get()
            && !self.host.done;
        self.external_motion.tick(
            self.host.hwnd,
            &self.host.state,
            &self.screens,
            &self.views,
            allow_external,
        );
        self.jelly.tick(
            self.host.hwnd,
            &self.host.state,
            &self.screens,
            self.panel == Panel::Closed
                && self.drag.is_none()
                && self.motion.is_none()
                && self.external_motion.delay().is_none()
                && self.guard.is_some()
                && !self.host.done,
        );
        if drew || self.host.state.addons.frame {
            self.last_frame = frame_start;
        }
        self.bar_refresh = false;
        Ok(())
    }
    fn effects(&mut self) -> TestResult {
        let s = &mut self.host.state;
        let prefs_window = self
            .views
            .iter()
            .find(|v| v.role == Client(Settings))
            .map(|v| v.hwnd)
            .unwrap_or(self.host.hwnd);
        let mut requests = vec![];
        let mut reflow = false;
        for effect in std::mem::take(&mut s.effects) {
            if let Effect::FileOp(request) = effect {
                requests.push(request);
                continue;
            }
            match effect {
                Effect::InstallUpdate => self.updates.request(s),
                Effect::DesktopChanged => {
                    for view in &mut self.views {
                        if matches!(view.role, Desktop | Client(Settings)) {
                            view.render = true;
                        }
                    }
                }
                Effect::Wallpaper(i) => {
                    self.background.clear(s);
                    s.effects.push(Effect::Wallpaper(i));
                    self.host.render = true;
                }
                Effect::MediaWall(path) => {
                    self.background.select(s, path, false);
                    self.host.render = true;
                }
                Effect::ChooseGlass => {
                    if !TESTING.get()
                        && let Ok(path) = platform::pick_glass(prefs_window)
                    {
                        s.import_glass(&path);
                        self.host.render = true;
                    }
                }
                Effect::ChoosePicture => {
                    if !TESTING.get()
                        && let Ok(path) = platform::pick_wallpaper(prefs_window)
                    {
                        self.background.select(s, path, false);
                        self.host.render = true;
                    }
                }
                Effect::Manage(task, cmd) => {
                    if !TESTING.get()
                        && !(self.guard.is_some()
                            && self.external_motion.exit(
                                self.host.hwnd,
                                s,
                                &self.screens,
                                &self.views,
                                &task,
                                cmd,
                            ))
                        && !platform::manage_task(&task, cmd)
                    {
                        s.notify(s.t("Окно недоступно", "Window unavailable"), None);
                    }
                }
                Effect::Focus(task) => {
                    if !TESTING.get()
                        && !self.external_motion.focus(
                            self.guard.as_ref().map(|_| self.host.hwnd),
                            s,
                            &self.screens,
                            &self.views,
                            &task,
                            platform::focus_task,
                        )
                    {
                        s.notify(s.t("Окно больше недоступно", "Window unavailable"), None);
                    }
                }
                Effect::ShowDesktop => {
                    if !TESTING.get() {
                        let _ = platform::show_desktop();
                    }
                }
                Effect::Login(on) => {
                    if !TESTING.get() {
                        if rescue::set_login(on).is_err() {
                            s.notify(
                                s.t(
                                    "Не удалось обновить автозапуск",
                                    "Could not change sign-in launch",
                                ),
                                Some(Settings),
                            );
                        }
                        s.auto_start = rescue::at_login();
                    }
                }
                Effect::Input(k, v) => {
                    if !TESTING.get() {
                        if !k.write(v) {
                            s.notify(
                                s.t("Windows отклонила изменение", "Windows declined the change"),
                                Some(Settings),
                            );
                        }
                        s.input = crate::settings_db::InputValues::current();
                    }
                }
                Effect::Minimize => {
                    if let Some(a) = s.active() {
                        s.dispatch(Act::Fold(a), Rect::default())
                    }
                }
                Effect::Fullscreen => {
                    if let Some(a) = s.active() {
                        s.dispatch(Act::Max(a), Rect::default())
                    }
                }
                Effect::Resize => {
                    reflow = true;
                    self.bar_refresh = true;
                    self.host.render = true;
                }
                Effect::Launch(path) if s.pref.route_folders => {
                    if let Some(folder) = routing::launch_folder(&path) {
                        s.route_folder(folder);
                    } else {
                        s.effects.push(Effect::Launch(path));
                    }
                }
                e => s.effects.push(e),
            }
        }
        self.host.effects()?;
        if reflow {
            self.reflow();
        }
        if !TESTING.get() {
            for req in requests {
                self.process_request(req);
            }
        }
        Ok(())
    }

    fn update_bars(&mut self, fg: HWND) {
        let new = fullscreen::monitors(&self.screens, &self.host.state.tasks, fg, &self.views);
        if self.fullscreen == new {
            return;
        }
        for v in &mut self.views {
            if !v.role.bar() {
                continue;
            }
            let old = self.fullscreen.get(v.display).copied().unwrap_or(false);
            let covered = new.get(v.display).copied().unwrap_or(false);
            if old == covered {
                continue;
            }
            // A layered bar retains its image while hidden. Display it now
            // and let render refresh dirty icons and labels afterwards.
            if covered {
                v.show(false)
            } else if (v.role == Top || self.host.state.pref.bars) && !v.render {
                v.show(true);
            }
        }
        self.fullscreen = new;
    }
    fn status(&mut self) -> TestResult {
        if self.layout_pending || self.last_devices.elapsed().as_secs() >= 4 {
            self.last_devices = Instant::now();
            self.layout_pending = false;
            if let Ok(current) = enumerate()
                && self.screens != current
            {
                self.screens = current;
                self.build_desktops()?;
            }
        }
        let changed = routing::Router::task_change();
        let geometry = routing::Router::bounds_change();
        // Process F11 and borderless transitions before the slower checks
        // for app names, taskbar pins, updates and device status.
        if !TESTING.get() && (geometry || self.bounds_recheck.is_some_and(|t| Instant::now() >= t))
        {
            self.update_bars(unsafe { GetForegroundWindow() });
            // Some applications change WS_CAPTION separately from the size.
            // Verify once after the final event, without polling at idle.
            self.bounds_recheck = geometry.then(|| Instant::now() + Duration::from_millis(16));
        }
        if self.poll.elapsed() < Duration::from_millis(225) && !changed {
            return Ok(());
        }
        self.poll = Instant::now();
        if !TESTING.get() {
            self.updates.tick(&mut self.host.state, self.host.hwnd);
            if self.updates.installed.is_some() {
                self.host.done = true;
                return Ok(());
            }
        }
        if let Some(guard) = &mut self.guard
            && !guard.alive()
        {
            self.host.done = true;
            return Ok(());
        }
        if self.applied {
            rescue::conceal();
        }
        if let Some(guard) = &mut self.guard {
            guard.manage_other(self.applied && self.host.state.pref.hide_other_bars);
        }
        self.route();
        let fg = unsafe { GetForegroundWindow() };
        let changed = fg != self.last_fg;
        let ours = self.views.iter().any(|v| v.hwnd == fg);
        if changed || self.last_tasks.elapsed().as_millis() >= 2000 {
            self.last_tasks = Instant::now();
            let tasks = platform::tasks();
            let s = &mut self.host.state;
            let mut external = String::new();
            if !ours && let Some(t) = tasks.iter().find(|t| t.hwnd == fg.0 as isize) {
                if s.windows_folders() && explorer_task(t) {
                    external = s.title(Icon::Local(Finder)).to_owned();
                } else if let Some(p) = s.programs.iter().find(|p| matches_task(p, t)) {
                    external = p.name.clone();
                } else if let Some(exe) = Path::new(&t.file).file_stem() {
                    external = if exe.eq_ignore_ascii_case("ApplicationFrameHost") {
                        t.title.rsplit(" - ").next().unwrap_or("Windows").to_owned()
                    } else {
                        exe.to_string_lossy().into_owned()
                    };
                    if let Some(first) = external.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                }
                if external.chars().count() > 28 {
                    external = external.chars().take(26).collect();
                    external.push('…');
                }
            }
            if self.panel == Panel::Closed && (changed || s.front_name != external) {
                s.external = (!external.is_empty()).then_some(fg.0 as isize);
                s.front_name = external;
                for v in &mut self.views {
                    if v.role == Top {
                        v.render = true;
                    }
                }
            }
            if tasks != s.tasks {
                s.tasks = tasks;
                for v in &mut self.views {
                    if matches!(v.role, Dock | Overlay) {
                        v.render = true;
                    }
                }
            }
            self.last_fg = fg;
        }
        if !TESTING.get() {
            self.update_bars(fg);
        }
        if self.host.state.pref.hide && !TESTING.get() {
            let p = pointer();
            let side = self.host.state.pref.side;
            for v in &mut self.views {
                if v.role == Dock {
                    let d = self.screens[v.display];
                    if display_for(&self.screens, p) == v.display {
                        let at = d.local(p.x, p.y, v.scale);
                        let near = match side {
                            1 => at.x < 5.,
                            2 => d.rect.right - p.x <= 5,
                            _ => d.rect.bottom - p.y <= 5,
                        };
                        if near && at != v.pointer {
                            v.pointer = at;
                            v.render = true;
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn tick_views(&mut self) {
        let h = &mut self.host;
        let t = h.state.time;
        let blink = h.last_blink;
        let status = h.state.status.clone();
        let toast = h.state.toast.is_some();
        let global = std::mem::take(&mut h.render);
        h.tick();
        let timed = std::mem::replace(&mut h.render, global);
        let icons =
            (h.pending_files || h.pending_icons) && h.last_icons.elapsed().as_millis() >= 45;
        let media = std::mem::take(&mut h.track_dirty);
        if !timed && !icons && !media {
            return;
        }
        let s = &h.state;
        let sec = s.time.s != t.s;
        let min = s.time.h != t.h || s.time.m != t.m;
        let changed = status != s.status;
        let cursor = blink != h.last_blink;
        let search = s.panel.search() || s.panel == Panel::FolderName;
        // Date and system theme can affect every surface. Expired notices are
        // removed by sync, without repainting the content underneath.
        if t.day != s.time.day || status.dark != s.status.dark || (!toast && s.toast.is_some()) {
            h.render = true;
        }
        for v in &mut self.views {
            if media {
                v.render |= match v.role {
                    Desktop => s.pref.music_widget,
                    Island => true,
                    Client(Music) => true,
                    Client(Settings) => s.settings.page == Page::Widgets,
                    Overlay => s.panel == Panel::Center,
                    _ => false,
                };
            }
            v.render |= match v.role {
                Island => min || changed,
                Top => min || sec && s.pref.seconds || changed,
                Desktop => {
                    sec && s.pref.widgets[0]
                        || changed && (s.pref.widgets.iter().any(|&b| b) || s.pref.music_widget)
                        || icons && h.pending_files && s.pref.show_desktop
                }
                Dock => icons && h.pending_icons,
                Overlay => {
                    let clock = s.panel == Panel::Launchpad
                        && sec
                        && v.hits().iter().any(|h| {
                            matches!(
                                h.act,
                                Act::Launch(Icon::Local(Clock)) | Act::Dock(Icon::Local(Clock))
                            )
                        });
                    icons
                        || changed
                        || min
                        || clock
                        || cursor
                            && search
                            && (s.panel != Panel::Launchpad
                                || v.render
                                || v.moving
                                || !v.blink_search(h.last_blink))
                }
                Client(a) => {
                    cursor && !search && s.active() == Some(a)
                        || match a {
                            Settings => {
                                changed
                                    || sec && matches!(s.settings.page, Page::Clock | Page::Widgets)
                                    || icons && h.pending_icons && s.settings.page == Page::Dock
                            }
                            Monitor => sec,
                            Clock => sec || s.work.watch.since.is_some(),
                            Finder | Photos | Videos | Music => icons && h.pending_files,
                            _ => false,
                        }
                }
                _ => false,
            };
        }
        if icons {
            h.pending_files = false;
            h.pending_icons = false;
            h.last_icons = Instant::now();
        }
    }
    fn pump(&mut self) -> TestResult {
        let mut msg = MSG::default();
        unsafe {
            for _ in 0..512 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                if msg.message == WM_QUIT {
                    self.host.done = true;
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }
        for (h, p, paths) in DROPS.with_borrow_mut(std::mem::take) {
            self.process_drop(h, p, paths);
        }
        let events = SHELL_QUEUE.with_borrow_mut(std::mem::take);
        for (h, e) in events {
            self.handle(h, e)?;
            if self.host.done {
                return Ok(());
            }
        }
        self.status()?;
        if self.host.done {
            return Ok(());
        }
        self.host.replies();
        if self.host.state.poll_plugins() {
            self.repaint(true);
        }
        self.tick_views();
        if self.host.state.brightness_update() {
            for v in &mut self.views {
                v.render |= matches!(v.role, Overlay | Client(Settings));
            }
        }
        if self
            .host
            .state
            .toast
            .as_ref()
            .is_some_and(|v| v.until <= Instant::now())
        {
            self.host.state.toast = None;
            self.host.state.restore = None;
        }
        let s = &mut self.host.state;
        if s.work.timer.since.is_some() && s.work.timer.value() >= s.work.timer_length {
            s.work.timer = Default::default();
            s.notify(s.t("Время вышло", "Time’s up"), Some(Clock));
        }
        if s.work.quick.is_none() {
            self.host.art.photo_src = None;
            self.host.art.photo = None;
        }
        self.effects()?;
        if self.host.done {
            return Ok(());
        }
        self.background
            .tick(&mut self.host, &self.screens, &mut self.views)?;
        if self.host.render {
            self.repaint(true);
            self.host.render = false;
        }
        self.process_addons();
        self.sync()?;
        self.render()?;
        self.host.art.release_staging();
        self.reclaim_resources();
        self.effects()?;
        Ok(())
    }
    fn reclaim_resources(&mut self) {
        let s = &mut self.host.state;
        if s.trim_thumbnails(self.views.iter().flat_map(View::hits)) {
            self.host
                .art
                .extra_src
                .borrow_mut()
                .retain(|k, _| s.requests.contains(k));
            for view in &mut self.views {
                view.art
                    .extra
                    .get_mut()
                    .retain(|k, _| s.requests.contains(k));
            }
        }
        // Let rapid reopenings reuse the graphics cache. Only trim unused
        // resources once after closing a view and finishing its transition.
        if self.trim_after.is_some_and(|t| Instant::now() >= t)
            && self.motion.is_none()
            && self.drag.is_none()
            && !self.views.iter().any(|v| v.moving && v.visible)
        {
            self.trim_after = None;
            if let Some(desktop) = self.views.iter().find(|v| v.role == Desktop) {
                desktop.canvas.trim_device();
            }
            self.graphics.trim();
        }
    }
    fn wait(&self) {
        let s = &self.host.state;
        let painting = self
            .views
            .iter()
            .any(|v| v.visible && !v.minimized && (v.moving || v.render))
            || s.work.watch.since.is_some() && s.active() == Some(Clock);
        let busy = painting
            || s.addons.frame
            || self.motion.as_ref().is_some_and(|m| m.moving())
            || self.external_motion.delay().is_some()
            || self.bounds_recheck.is_some();
        let timeout = if busy {
            // Budget from frame start, including draw / present. A regular 16 ms
            // timeout often wakes two Windows timer ticks later (about 31 ms).
            let mut left = self.motion.as_ref().filter(|fx| fx.moving()).map_or_else(
                || {
                    self.external_motion.delay().unwrap_or_else(|| {
                        if painting || s.addons.frame {
                            FRAME_INTERVAL.saturating_sub(self.last_frame.elapsed())
                        } else {
                            FRAME_INTERVAL
                        }
                    })
                },
                motion::Effect::delay,
            );
            if let Some(when) = self.bounds_recheck {
                left = left.min(when.saturating_duration_since(Instant::now()));
            }
            if !left.is_zero()
                && let Some(timer) = self.frame_timer
            {
                let due = -(left.as_nanos().div_ceil(100) as i64);
                unsafe {
                    if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() {
                        MsgWaitForMultipleObjectsEx(
                            Some(&[timer]),
                            40,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        );
                        return;
                    }
                }
            }
            left.as_micros().div_ceil(1000) as u32
        } else if self.router.pending() {
            12
        } else if s.addons.island_on()
            && s.track.playing
            && s.pref.motion
            && !s.addons.island.open
            && !self.fullscreen.first().copied().unwrap_or(false)
        {
            60
        } else if self.host.pending_files || self.host.pending_icons {
            45
        } else if s.pref.hide {
            55
        } else {
            225
        };
        unsafe {
            MsgWaitForMultipleObjectsEx(None, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}
mod check;
#[cfg(debug_assertions)]
mod live;
mod operations;
#[cfg(debug_assertions)]
pub fn live_test(dir: &Path) -> TestResult {
    live::run(dir)
}
pub fn open_directory(path: &Path) -> TestResult {
    let parsed = path.components().collect::<PathBuf>();
    if !parsed.is_absolute() {
        return Err("Invalid directory".into());
    }
    if let Ok(h) = unsafe { FindWindowW(OWNER_CLASS, OWNER_TITLE) }
        && routing::send_folder(h, &parsed)
    {
        return Ok(());
    }
    if folder_handler::open_native(&parsed) {
        Ok(())
    } else {
        Err("Directory unavailable".into())
    }
}
pub fn run(test: Option<PathBuf>, folder: Option<PathBuf>) -> TestResult {
    TESTING.set(test.is_some());
    if test.is_none()
        && let Ok(h) = unsafe { FindWindowW(OWNER_CLASS, OWNER_TITLE) }
    {
        if let Some(path) = folder {
            let path = std::path::absolute(path)?;
            if routing::send_folder(h, &path)
                || (path.is_dir() && folder_handler::open_native(&path))
            {
                return Ok(());
            }
            return Err("Directory unavailable".into());
        }
        let cmd = if std::env::args_os().any(|s| s == "--sync-pins") {
            ENABLE_PIN_SYNC
        } else {
            START
        };
        unsafe {
            let _ = PostMessageW(Some(h), WM_COMMAND_SHELL, WPARAM(cmd), LPARAM(0));
        }
        return Ok(());
    }
    let mut shell = Session::new(test.as_deref())?;
    shell.start()?;
    if let Some(dir) = test {
        return check::run(&mut shell, &dir);
    }
    if let Some(path) = folder.filter(|v| v.is_dir()) {
        if shell.host.state.pref.route_folders {
            shell.host.state.route_folder(path);
        } else {
            folder_handler::open_native(&path);
        }
    }
    // Keep the original standalone desktop installed and running if present.
    // A fullscreen copy would otherwise cover the new desktop.
    if let Ok(h) = unsafe { FindWindowW(CLASS, TITLE) }
        && rescue::class_of(h) == "Luma.Desktop.Window.1"
    {
        unsafe {
            let _ = ShowWindowAsync(h, SW_MINIMIZE);
        }
    }
    while !shell.host.done {
        shell.pump()?;
        if !shell.host.done {
            shell.wait();
        }
    }
    if let Some(update) = shell.updates.installed.take() {
        let mut guard = shell.guard.take();
        drop(shell);
        // The old guard must release the global recovery shortcut first.
        if let Some(g) = guard.as_mut() {
            for _ in 0..100 {
                if !g.alive() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        update.restart()?;
    }
    Ok(())
}
