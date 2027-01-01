//! Win32 host. The window procedure only queues events. Rust processes the
//! queue outside Win32 callbacks, so shell dialogs cannot reborrow the UI.
mod integration;
pub mod session;
use crate::{
    assets::Art, data::*, files::*, geom::*, model::*, paint::Canvas, platform, tools::Field, ui,
};
use integration::{Edges, Hotkeys, Previews};
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{Error, PCWSTR, Result, w},
};
const CLASS: PCWSTR = w!("Luma.Desktop.Window.1");
const TITLE: PCWSTR = w!("Luma Desktop");
const MOUSE_LEAVE: u32 = 0x02a3;
#[derive(Clone, Copy)]
enum Event {
    Paint,
    Resize,
    Close,
    Hotkey(usize),
    Edge(POINT, bool),
    Active(bool),
    Motion(POINT),
    Down(POINT, bool, bool),
    Up(POINT),
    Context(POINT),
    Wheel(POINT, f32),
    Key(VIRTUAL_KEY, bool, bool, bool),
    Text(u16),
    Cancel,
    Display,
}
thread_local! {
    static QUEUE:RefCell<Vec<Event>>=const{RefCell::new(Vec::new())};
    static CURSOR:Cell<PCWSTR>=const{Cell::new(IDC_ARROW)};
    static TRACKING:Cell<isize>=const{Cell::new(0)};
    static TESTING:Cell<bool>=const{Cell::new(false)};
}
fn push(e: Event) {
    if !session::forward(e) {
        QUEUE.with_borrow_mut(|q| q.push(e));
    }
}
fn point(v: LPARAM) -> POINT {
    POINT {
        x: v.0 as i16 as i32,
        y: (v.0 >> 16) as i16 as i32,
    }
}
fn held(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY => PostQuitMessage(0),
            WM_CLOSE => push(Event::Close),
            WM_HOTKEY => push(Event::Hotkey(w.0)),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                if ps.rcPaint.right > ps.rcPaint.left && ps.rcPaint.bottom > ps.rcPaint.top {
                    push(Event::Paint);
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE | WM_EXITSIZEMOVE => push(Event::Resize),
            WM_DISPLAYCHANGE => push(Event::Display),
            WM_DPICHANGED => {
                if l.0 != 0 {
                    let z = *(l.0 as *const RECT);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        z.left,
                        z.top,
                        z.right - z.left,
                        z.bottom - z.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                push(Event::Display);
            }
            WM_GETMINMAXINFO => {
                if l.0 != 0 {
                    let info = &mut *(l.0 as *mut MINMAXINFO);
                    info.ptMinTrackSize = POINT { x: 760, y: 538 };
                }
            }
            WM_ACTIVATEAPP => {
                push(Event::Active(w.0 != 0));
                return DefWindowProcW(hwnd, msg, w, l);
            }
            WM_CANCELMODE => {
                push(Event::Cancel);
                return DefWindowProcW(hwnd, msg, w, l);
            }
            WM_CAPTURECHANGED => push(Event::Cancel),
            WM_MOUSEMOVE => {
                if TRACKING.replace(hwnd.0 as isize) != hwnd.0 as isize {
                    let mut opts = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut opts);
                }
                push(Event::Motion(point(l)));
            }
            MOUSE_LEAVE => {
                if TRACKING.get() == hwnd.0 as isize {
                    TRACKING.set(0);
                }
                if GetCapture() != hwnd {
                    push(Event::Motion(POINT { x: -999, y: -999 }));
                }
            }
            WM_LBUTTONDOWN => {
                if !TESTING.get() {
                    let _ = SetCapture(hwnd);
                }
                push(Event::Down(point(l), held(VK_SHIFT), held(VK_CONTROL)));
            }
            WM_LBUTTONUP => {
                push(Event::Up(point(l)));
                if !TESTING.get() {
                    let _ = ReleaseCapture();
                }
            }
            WM_RBUTTONUP => push(Event::Context(point(l))),
            WM_MOUSEWHEEL => {
                let mut p = point(l);
                let _ = ScreenToClient(hwnd, &mut p);
                push(Event::Wheel(p, (w.0 >> 16) as i16 as f32 / 120.));
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = VIRTUAL_KEY(w.0 as u16);
                if msg == WM_SYSKEYDOWN && !matches!(key, VK_F10 | VK_LEFT | VK_RIGHT | VK_UP) {
                    return DefWindowProcW(hwnd, msg, w, l);
                }
                let ctrl = held(VK_CONTROL);
                let shift = held(VK_SHIFT);
                let alt = held(VK_MENU);
                if l.0 & (1 << 30) == 0
                    || !matches!(key, VK_F3 | VK_F4 | VK_F10 | VK_F11 | VK_ESCAPE) && !ctrl
                {
                    push(Event::Key(key, ctrl, shift, alt));
                }
            }
            WM_CHAR => {
                if !held(VK_CONTROL) || held(VK_MENU) {
                    push(Event::Text(w.0 as u16))
                }
            }
            WM_SETCURSOR if l.0 as u16 == HTCLIENT as u16 => {
                if let Ok(icon) = LoadCursorW(None, CURSOR.get()) {
                    let _ = SetCursor(Some(icon));
                }
                return LRESULT(1);
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}
fn monitor(hwnd: HWND) -> MONITORINFO {
    unsafe {
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut m);
        m
    }
}
fn window_mode(h: HWND, full: bool) -> Result<()> {
    unsafe {
        if IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let mon = monitor(h);
        let b = if full { mon.rcMonitor } else { mon.rcWork };
        let w = b.right - b.left;
        let hh = b.bottom - b.top;
        let dw = if full { 0 } else { w / 12 };
        let dh = if full { 0 } else { hh / 14 };
        let style = if full { WS_POPUP } else { WS_OVERLAPPEDWINDOW };
        let visible = if IsWindowVisible(h).as_bool() {
            WS_VISIBLE
        } else {
            WINDOW_STYLE(0)
        };
        SetWindowLongPtrW(h, GWL_STYLE, (style | visible | WS_CLIPCHILDREN).0 as isize);
        let rounding = if full {
            DWMWCP_DONOTROUND
        } else {
            DWMWCP_DEFAULT
        };
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            std::ptr::addr_of!(rounding).cast(),
            size_of_val(&rounding) as u32,
        );
        SetWindowPos(
            h,
            None,
            b.left + dw,
            b.top + dh,
            w - 2 * dw,
            hh - 2 * dh,
            SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
}
fn create(full: bool, test: bool) -> Result<Option<HWND>> {
    unsafe {
        if !test && let Ok(h) = FindWindowW(CLASS, TITLE) {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
            return Ok(None);
        }
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let icon = LoadIconW(Some(inst), PCWSTR(std::ptr::without_provenance::<u16>(1)))
            .unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            hInstance: inst,
            lpfnWndProc: Some(proc),
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(Error::from_thread());
        }
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            CLASS,
            if test {
                w!("Luma · diagnostic")
            } else {
                TITLE
            },
            WS_POPUP,
            0,
            0,
            1024,
            700,
            None,
            None,
            Some(inst),
            None,
        )?;
        window_mode(hwnd, full)?;
        Ok(Some(hwnd))
    }
}
fn dimensions(hwnd: HWND) -> (u32, u32) {
    let mut b = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut b);
    }
    (b.right.max(1) as u32, b.bottom.max(1) as u32)
}
fn cursor(act: Act) {
    let id = match act {
        Act::Field(_) => IDC_IBEAM,
        Act::Board => IDC_CROSS,
        Act::Resize(_, 1 | 2) => IDC_SIZEWE,
        Act::Resize(_, 4 | 8) => IDC_SIZENS,
        Act::Resize(_, 5 | 10) => IDC_SIZENWSE,
        Act::Resize(_, _) => IDC_SIZENESW,
        _ => IDC_ARROW,
    };
    if CURSOR.replace(id) != id && !TESTING.get() {
        unsafe {
            if let Ok(cur) = LoadCursorW(None, id) {
                let _ = SetCursor(Some(cur));
            }
        }
    }
}
struct Host {
    preview_clip: Option<session::extras::Clipboard>,
    edges: Edges,
    hotkeys: Hotkeys,
    previews: Previews,
    hwnd: HWND,
    state: State,
    canvas: Canvas,
    art: Art,
    workers: Workers,
    active: bool,
    done: bool,
    render: bool,
    resize: bool,
    high: Option<u16>,
    last_status: Instant,
    last_tick: Instant,
    track_dirty: bool,
    last_blink: bool,
    pending_files: bool,
    pending_icons: bool,
    last_icons: Instant,
    last_frame: Instant,
    frames: usize,
    size: (u32, u32),
    file: PathBuf,
    started: Instant,
}
impl Host {
    fn init(hwnd: HWND, pref: Prefs, file: PathBuf, shell: bool) -> Result<Self> {
        let start = Instant::now();
        let size = dimensions(hwnd);
        let workers = Workers::new();
        let mut s = State::new(pref, platform::now(), false);
        s.status = platform::status();
        s.system = platform::Machine::detect();
        s.folders = platform::folders();
        s.load_glass();
        if !shell && !TESTING.get() {
            s.init_addons();
        }
        s.dpi = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.;
        s.resize(size.0, size.1);
        if s.pref.show_desktop
            && let Some(path) = s.folders.get(1).cloned()
        {
            s.read(Apps, path, false);
        }
        s.tasks = platform::tasks();
        // The controller owns source pixels and never presents an image.
        let canvas = if shell {
            Canvas::new(None, 1, 1)?
        } else {
            Canvas::new(Some(hwnd), size.0, size.1)?
        };
        let art = Art::create(&canvas, s.pref.wall, &s.pref.picture, shell)?;
        if art.wall_id != s.pref.wall {
            s.pref.wall = art.wall_id;
        }
        s.arrange_dock();
        Ok(Self {
            edges: Edges::default(),
            hotkeys: Hotkeys::new(hwnd),
            previews: Previews::default(),
            hwnd,
            state: s,
            canvas,
            art,
            workers,
            active: true,
            done: false,
            render: true,
            resize: false,
            high: None,
            last_status: start,
            last_tick: start,
            track_dirty: false,
            last_blink: false,
            pending_files: false,
            pending_icons: false,
            last_icons: start,
            last_frame: start,
            frames: 0,
            size,
            file,
            preview_clip: None,
            started: start,
        })
    }
    fn refresh(&mut self) -> Result<()> {
        self.edges.hide();
        let (w, h) = dimensions(self.hwnd);
        let dpi = unsafe { GetDpiForWindow(self.hwnd) } as f32 / 96.;
        if w < 50 || h < 50 {
            return Ok(());
        }
        if self.size != (w, h) {
            self.canvas.resize(w, h)?;
            self.size = (w, h);
        }
        self.state.dpi = dpi.max(0.75);
        self.state.resize(w, h);
        self.resize = false;
        self.render = true;
        Ok(())
    }
    fn events(&mut self) -> Result<()> {
        let events = QUEUE.with_borrow_mut(std::mem::take);
        for event in events {
            let s = &mut self.state;
            let scale = s.scale;
            let coord = |p: POINT| pt(p.x as f32 / scale, p.y as f32 / scale);
            match event {
                Event::Paint => (),
                Event::Hotkey(id) => {
                    self.edges.hide();
                    unsafe {
                        if IsIconic(self.hwnd).as_bool() {
                            let _ = ShowWindow(self.hwnd, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(self.hwnd);
                    }
                    if id == 901 {
                        s.show_panel(Panel::Spotlight, Rect::default());
                    } else {
                        s.dismiss();
                    }
                }
                Event::Edge(p, context) => {
                    if let Some(hit) = self.edges.hit(p, s.scale) {
                        self.edges.hide();
                        if !matches!(hit.act, Act::Dock(Icon::Task(_) | Icon::Link(_))) || context {
                            unsafe {
                                let _ = SetForegroundWindow(self.hwnd);
                            }
                        }
                        if context {
                            if let Act::Dock(icon) = hit.act {
                                s.menu_target = icon;
                                s.show_panel(Panel::Menu(Menu::Dock), hit.rect);
                            }
                        } else {
                            s.dispatch(hit.act, hit.rect);
                        }
                    }
                }
                Event::Close => {
                    self.done = true;
                    return Ok(());
                }
                Event::Resize => self.resize = true,
                Event::Display => {
                    if s.full {
                        window_mode(self.hwnd, true)?;
                    }
                    self.resize = true;
                }
                Event::Cancel => s.pressed = None,
                Event::Active(flag) => {
                    self.active = flag;
                    if flag {
                        self.edges.hide();
                        s.tasks = platform::tasks();
                        self.last_status = Instant::now() - Duration::from_secs(5);
                    } else {
                        s.pressed = None;
                        s.pointer = pt(-900., -900.);
                        s.hover = Act::None;
                        if !matches!(
                            s.panel,
                            Panel::FolderName | Panel::ConfirmReset | Panel::ConfirmClear
                        ) {
                            s.dismiss();
                        }
                    }
                }
                Event::Motion(p) => {
                    self.render |= s.move_pointer(coord(p), &self.canvas);
                    cursor(s.hover);
                    continue;
                }
                Event::Down(p, shift, _) => s.down(coord(p), &self.canvas, shift),
                Event::Up(p) => s.up(coord(p)),
                Event::Context(p) => s.context(coord(p)),
                Event::Wheel(p, amt) => s.wheel(coord(p), amt),
                Event::Key(key, ctrl, shift, alt) => {
                    s.key(key, ctrl, shift, alt, &self.canvas);
                    s.caret_visible(&self.canvas);
                }
                Event::Text(unit) => {
                    if (0xd800..=0xdbff).contains(&unit) {
                        self.high = Some(unit);
                        continue;
                    }
                    let u = if let Some(hi) = self.high.take()
                        && (0xdc00..=0xdfff).contains(&unit)
                    {
                        0x10000 + ((u32::from(hi) - 0xd800) << 10) + (u32::from(unit) - 0xdc00)
                    } else {
                        u32::from(unit)
                    };
                    if let Some(ch) = char::from_u32(u) {
                        s.type_char(ch);
                        s.caret_visible(&self.canvas);
                    }
                }
            }
            self.render = true;
        }
        if self.resize && !self.state.shell {
            self.refresh()?;
        }
        Ok(())
    }
    fn replies(&mut self) {
        let s = &mut self.state;
        for _ in 0..48 {
            let Ok(reply) = self.workers.inbox.try_recv() else {
                break;
            };
            match reply {
                Reply::FileResult(done) => {
                    s.refresh_files();
                    if !done {
                        s.notify(
                            s.t("Файловая операция прервана", "File operation cancelled"),
                            Some(Finder),
                        );
                    }
                    self.render = true;
                }
                Reply::Settings(catalog) => {
                    s.catalog = catalog;
                    self.render |= s.win(Settings).is_some();
                }
                Reply::Track(t) => {
                    if s.track != t {
                        self.track_dirty |= s.shell;
                        self.render |= !s.shell;
                        s.track = t;
                    }
                }
                Reply::Pins(answer) => {
                    self.render |= s.pins_reply(answer);
                }
                Reply::Catalog(links) => {
                    if links.is_empty() {
                        // A failed Explorer enumeration is not a request to clear the user's Dock.
                        s.loaded = true;
                        continue;
                    }
                    s.set_catalog(links);
                    self.render = true;
                }
                Reply::Icon(key, px) => {
                    if let Some(px) = px
                        && s.requests.contains(&key)
                    {
                        if s.shell {
                            self.pending_files |= key.starts_with("file:");
                            self.pending_icons |= !key.starts_with("file:");
                            self.art.extra_src.borrow_mut().insert(key, px);
                            continue;
                        }
                        self.render |= s.panel.search()
                            || s.panel == Panel::Mission
                            || s.panel == Panel::Downloads
                            || s.pref.show_desktop
                            || key.starts_with("file:")
                            || Path::new(&key).is_absolute()
                            || s.pref
                                .dock
                                .iter()
                                .any(|pin| matches!(pin,Pin::Windows(k) if k==&key));
                        if let Ok(im) = px.texture(&self.canvas) {
                            if !key.starts_with("file:") {
                                self.art.extra_src.borrow_mut().insert(key.clone(), px);
                            }
                            self.art.extra.get_mut().insert(key, im);
                        }
                    }
                }
                Reply::Entries(app, ticket, entries) => {
                    s.read_reply(app, ticket, entries);
                    self.render = true;
                }
                Reply::Photo(path, px) => {
                    if let Some(f) = s.work.quick.as_ref()
                        && path == f.path
                    {
                        if s.shell {
                            self.art.photo_src = px.map(|v| (f.id(), v));
                        } else {
                            self.art.photo = px
                                .and_then(|p| p.upload(&self.canvas).ok())
                                .map(|img| (f.id(), img));
                        }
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
    fn effects(&mut self) -> Result<()> {
        let s = &mut self.state;
        for e in std::mem::take(&mut s.effects) {
            match e {
                Effect::Login(_)
                | Effect::Input(_, _)
                | Effect::MediaWall(_)
                | Effect::FileOp(_)
                | Effect::Manage(_, _)
                | Effect::ShowDesktop => (),
                Effect::DesktopChanged => self.render = true,
                Effect::Close => self.done = true,
                Effect::Fullscreen => {
                    s.full = !s.full;
                    window_mode(self.hwnd, s.full)?;
                    self.resize = true;
                }
                Effect::Minimize => {
                    if !TESTING.get() {
                        unsafe {
                            let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                        }
                    }
                }
                Effect::Launch(target) => {
                    if !TESTING.get() && !platform::invoke(&target, &s.programs, self.hwnd) {
                        s.notify(
                            s.t(
                                "Программа недоступна. Назначьте другую в Dock.",
                                "App unavailable. Choose another in Dock.",
                            ),
                            None,
                        );
                    }
                }
                Effect::Focus(task) => {
                    if !TESTING.get() && !platform::focus_task(&task) {
                        s.notify(s.t("Окно больше недоступно", "Window unavailable"), None);
                    }
                }
                Effect::Sound(level, mute) => {
                    if !TESTING.get() && platform::volume(level, mute).is_err() {
                        s.notify(
                            s.t("Устройство звука недоступно", "Audio device unavailable"),
                            None,
                        );
                    }
                }
                Effect::Wallpaper(i) => {
                    if self.art.select(&self.canvas, i, &s.pref.picture).is_ok() {
                        s.pref.wall = i;
                        s.mark();
                    }
                }
                Effect::ChooseGlass => {
                    if !TESTING.get()
                        && let Ok(path) = platform::pick_glass(self.hwnd)
                    {
                        s.import_glass(&path);
                        self.render = true;
                    }
                }
                Effect::ChoosePicture => {
                    if !TESTING.get()
                        && let Ok(path) = platform::pick_image(self.hwnd)
                    {
                        if self.art.select(&self.canvas, 5, &path).is_ok() {
                            s.pref.wall = 5;
                            s.pref.picture = path;
                            s.mark();
                        } else {
                            s.notify(
                                s.t("Не удалось загрузить изображение", "Cannot load image"),
                                None,
                            );
                        }
                    }
                }
                Effect::Copy(text) => {
                    if !TESTING.get() {
                        let _ = platform::copy_text(self.hwnd, &text);
                    }
                }
                Effect::Paste => {
                    if !TESTING.get()
                        && let Ok(text) = platform::paste_text(self.hwnd)
                    {
                        s.insert(&text);
                        s.caret_visible(&self.canvas);
                    }
                }
                Effect::Job(Job::Media(_) | Job::Pins(_)) if TESTING.get() => (),
                Effect::Job(job) => {
                    let _ = self.workers.send.send(job);
                }
                Effect::Resize => self.resize = true,
                Effect::InstallUpdate => (), // Handled by the multi-display session.
                Effect::RefreshTasks => {
                    s.tasks = platform::tasks();
                    self.render = true;
                }
                Effect::Export => {
                    if !TESTING.get() {
                        if export(s).is_ok() {
                            s.notify(
                                s.t(
                                    "Рисунок сохранён в «Изображениях»",
                                    "Drawing saved to Pictures",
                                ),
                                Some(Board),
                            );
                        } else {
                            s.notify(
                                s.t("Не удалось сохранить рисунок", "Could not save drawing"),
                                None,
                            );
                        }
                    }
                }
            }
        }
        if self.resize && !self.state.shell {
            self.refresh()?;
        }
        Ok(())
    }
    fn save(&mut self) {
        let s = &mut self.state;
        if s.dirty.is_some() {
            if s.pref.save(&self.file).is_err() {
                s.notify(
                    s.t(
                        "Не удалось сохранить настройки",
                        "Could not save preferences",
                    ),
                    None,
                );
                self.render = true;
                s.dirty = Some(Instant::now() + Duration::from_secs(8));
            } else {
                s.dirty = None;
            }
        }
    }
    fn tick(&mut self) {
        if !self.state.shell && self.state.trim_thumbnails(std::iter::empty()) {
            self.art
                .extra
                .get_mut()
                .retain(|k, _| self.state.requests.contains(k));
        }
        if self
            .state
            .dirty
            .is_some_and(|v| v.elapsed().as_millis() >= 530)
        {
            self.save();
        }
        let s = &mut self.state;
        if self.last_tick.elapsed() >= Duration::from_millis(220) {
            let t = platform::now();
            let seconds = s.pref.seconds
                || s.pref.widgets[0]
                || s.win(Clock).is_some_and(|w| !w.minimized)
                || s.panel == Panel::Launchpad
                || s.win(Settings).is_some()
                    && matches!(s.settings.page, Page::Clock | Page::Widgets);
            self.render |= t.day != s.time.day
                || t.h != s.time.h
                || t.m != s.time.m
                || seconds && t.s != s.time.s;
            if t.s != s.time.s && s.win(Monitor).is_some_and(|w| !w.minimized) {
                s.system.sample();
                self.render = true;
            }
            if s.work.timer.since.is_some()
                && (s.work.timer.value() >= s.work.timer_length
                    || t.s != s.time.s && s.win(Clock).is_some())
            {
                self.render = true;
            }
            if (self.active || s.shell) && s.time.s != t.s && s.watch_music() {
                s.effects
                    .push(Effect::Job(Job::Media(crate::media::Transport::Read)));
            }
            s.time = t;
            self.last_tick = Instant::now();
        }
        if self.last_status.elapsed().as_secs()
            >= if self.active || s.pref.edge_bars {
                3
            } else {
                12
            }
        {
            let st = platform::status();
            self.render |= s.status != st;
            s.status = st;
            if !s.shell
                && (self.active || s.pref.edge_bars)
                && (s.pref.recent
                    || s.panel == Panel::Mission
                    || s.pref.dock.iter().any(|p| matches!(p, Pin::Windows(_))))
            {
                let current = platform::tasks();
                self.render |= s.tasks != current;
                s.tasks = current;
            }
            self.last_status = Instant::now();
        }
        if self.active && s.work.editor.focus.is_some() {
            let on = (s.blink.elapsed().as_millis() / 530).is_multiple_of(2);
            self.render |= on != self.last_blink;
            self.last_blink = on;
        }
        if s.toast.as_ref().is_some_and(|v| v.until <= Instant::now()) {
            self.render = true;
        }
        if s.work.watch.since.is_some()
            && s.work.clock_tab == 1
            && s.win(Clock).is_some_and(|w| !w.minimized)
            && self.active
        {
            self.render = true;
        }
    }
    fn paint(&mut self) -> Result<()> {
        self.last_frame = Instant::now();
        let s = &mut self.state;
        s.advance();
        self.canvas.begin(s.scale);
        ui::draw(s, &self.canvas, &self.art);
        if let Err(e) = self.canvas.end() {
            if e.code() != D2DERR_RECREATE_TARGET {
                return Err(e);
            }
            self.canvas = Canvas::new(Some(self.hwnd), self.size.0, self.size.1)?;
            self.art = Art::new(&self.canvas, s.pref.wall, &s.pref.picture)?;
            s.requests.clear();
            s.effects.push(Effect::Job(Job::ReloadPrograms));
            self.render = true;
            return Ok(());
        }
        self.previews.sync(self.hwnd, s);
        self.frames += 1;
        self.render = s.animating;
        let new = s.hit(s.pointer).act;
        if s.hover != new {
            s.hover = new;
            self.render = true;
        }
        s.prepare_icons();
        self.effects()
    }
    fn pump(&mut self) -> Result<()> {
        let mut msg = MSG::default();
        unsafe {
            for _ in 0..256 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                if msg.message == WM_QUIT {
                    self.done = true;
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }
        self.events()?;
        self.replies();
        self.effects()?;
        self.tick();
        if !TESTING.get() && self.state.addons.on(crate::addons::CLIP) {
            if let Some(text) = self
                .preview_clip
                .get_or_insert_with(|| session::extras::Clipboard::start(self.hwnd))
                .poll()
            {
                self.state.record_clip(text)
            }
        } else {
            self.preview_clip = None
        }
        self.render |= self.state.tick_addons();
        self.render |= std::mem::take(&mut self.state.addons.island.dirty);
        let cursor = (0, self.state.pointer, self.state.screen.w);
        self.render |= self.state.animate_addons(Some(cursor), self.active);
        self.render |= self.state.preview_physics();
        self.render |= self.state.brightness_update();
        if !TESTING.get() && self.hotkeys.set(self.state.pref.hotkeys).is_err() {
            self.state.pref.hotkeys = false;
            self.state.mark();
            self.state.notify(
                self.state.t(
                    "Сочетание занято другой программой",
                    "Shortcut is already in use",
                ),
                None,
            );
            self.render = true;
        }
        let minimized = unsafe { IsIconic(self.hwnd) }.as_bool();
        if !TESTING.get()
            && self.state.pref.edge_bars
            && !self.active
            && self.state.full
            && !minimized
            && self.state.panel == Panel::Closed
        {
            if self
                .edges
                .tick(self.hwnd, &mut self.state, &self.art, self.render)
                .is_err()
            {
                self.edges.hide();
            }
        } else {
            self.edges.hide();
        }
        if self.render && !self.done && !minimized {
            if self.edges.visible() {
                self.render = false;
            } else {
                self.paint()?;
            }
        }
        Ok(())
    }
    fn wait(&self) {
        let s = &self.state;
        let minimized = unsafe { IsIconic(self.hwnd) }.as_bool();
        let watch = s.work.watch.since.is_some()
            && s.work.clock_tab == 1
            && s.win(Clock).is_some_and(|w| !w.minimized);
        let seconds = s.pref.seconds
            || s.pref.widgets[0]
            || s.win(Clock).is_some_and(|w| !w.minimized)
            || s.work.timer.since.is_some()
            || s.watch_music()
            || s.active() == Some(Monitor);
        let status_ms: u32 = if self.active { 3000 } else { 12000 };
        let status_due =
            status_ms.saturating_sub(self.last_status.elapsed().as_millis().min(12000) as u32);
        let minute_due = u32::from(60 - s.time.s.min(59)) * 1000;
        let next = minute_due.min(status_due).clamp(50, 3000);
        let wait_ms = if QUEUE.with_borrow(|q| !q.is_empty()) {
            0
        } else if minimized {
            600
        } else if self.edges.visible() {
            if s.animating { 14 } else { 45 }
        } else if s.pref.edge_bars && !self.active && s.full {
            105
        } else if self.render || s.addons.frame || watch && self.active {
            // Count the time spent presenting the previous frame.
            16u32.saturating_sub(self.last_frame.elapsed().as_millis().min(16) as u32)
        } else if self.active && s.work.editor.focus.is_some() {
            110
        } else if seconds || s.dirty.is_some() || s.toast.is_some() || s.active() == Some(Settings)
        {
            255
        } else {
            next
        };
        unsafe {
            let _ = MsgWaitForMultipleObjectsEx(None, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}
fn export(s: &State) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let a = s.draw_area;
    let w = (a.w * 2.).round() as u32;
    let h = (a.h * 2.).round() as u32;
    let c = Canvas::new(None, w, h)?;
    c.begin(1.);
    let b = r(0., 0., w as f32, h as f32);
    c.rect(b, WHITE);
    ui::draw_strokes(&c, &s.pref.strokes, b, 2.);
    c.end()?;
    let dir = s.folders.get(4).ok_or("Pictures")?;
    if !dir.is_dir() {
        return Err("Missing Pictures directory".into());
    }
    let path = dir.join(format!(
        "Luma-{}-{}.png",
        s.time.day.key(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    ));
    c.save(&path)
}
pub fn run(
    windowed: bool,
    test_dir: Option<PathBuf>,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let test = test_dir.is_some();
    TESTING.set(test);
    let (pref, file) = if let Some(dir) = test_dir.as_ref() {
        (Prefs::default(), dir.join("test.json"))
    } else {
        Prefs::open_profile(&Prefs::path())?
    };
    let recovered = !test && file != Prefs::path();
    let full = pref.open_fullscreen && (!windowed || test);
    let Some(hwnd) = create(full, test)? else {
        return Ok(());
    };
    let mut host = Host::init(hwnd, pref, file, false)?;
    host.state.full = full;
    if recovered {
        host.state.notify(
            host.state.t(
                "Ошибка чтения. Открыт резервный профиль.",
                "Profile unreadable. Using recovery file.",
            ),
            None,
        );
    }
    if let Some(dir) = test_dir {
        std::fs::create_dir_all(&dir)?;
        diagnose(&mut host, &dir)?;
    } else {
        host.paint()?;
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        while !host.done {
            host.pump()?;
            if !host.done {
                host.wait();
            }
        }
        host.save();
    }
    unsafe {
        DestroyWindow(hwnd)?;
    }
    Ok(())
}

fn process_seconds() -> f64 {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut a, mut b, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u);
    }
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) + t.dwLowDateTime as u64;
    (ticks(k) + ticks(u)) as f64 / 1e7
}
type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
impl Host {
    fn send(&mut self, msg: u32, wp: usize, lp: isize) -> TestResult {
        unsafe {
            PostMessageW(Some(self.hwnd), msg, WPARAM(wp), LPARAM(lp))?;
        }
        self.pump()?;
        Ok(())
    }
    fn position(&self, act: Act) -> TestResult<Point> {
        self.state
            .hits
            .iter()
            .rev()
            .filter(|hit| hit.act == act)
            .find(|hit| self.state.hit(hit.rect.mid()).act == act)
            .map(|hit| hit.rect.mid())
            .ok_or_else(|| {
                format!(
                    "missing control {act:?} in {:?}, {:?}",
                    self.state.active(),
                    self.state.panel
                )
                .into()
            })
    }
    fn test_mouse(&mut self, msg: u32, p: Point) -> TestResult {
        let x = (p.x * self.state.scale).round() as u16;
        let y = (p.y * self.state.scale).round() as u16;
        self.send(msg, 0, (x as isize) | ((y as isize) << 16))
    }
    fn click(&mut self, act: Act) -> TestResult {
        let p = self.position(act)?;
        self.test_mouse(WM_MOUSEMOVE, p)?;
        self.test_mouse(WM_LBUTTONDOWN, p)?;
        self.test_mouse(WM_LBUTTONUP, p)
    }
    fn test_key(&mut self, k: VIRTUAL_KEY) -> TestResult {
        self.send(WM_KEYDOWN, k.0 as usize, 0)?;
        self.send(WM_KEYUP, k.0 as usize, 0)
    }
    fn write_input(&mut self, text: &str) -> TestResult {
        for u in text.encode_utf16() {
            self.send(WM_CHAR, u as usize, 0)?;
        }
        Ok(())
    }
    fn frames_for(&mut self, n: usize) -> TestResult<f64> {
        let at = Instant::now();
        for _ in 0..n {
            self.paint()?;
        }
        Ok(at.elapsed().as_secs_f64() * 1000. / n as f64)
    }
}
fn diagnose(h: &mut Host, dir: &Path) -> TestResult {
    use std::io::Write;
    let mut log = std::fs::File::create(dir.join("hwnd.txt"))?;
    h.state.pref.motion = false;
    h.pump()?;
    writeln!(
        log,
        "First frame {:.2} ms  {:?}, dpi {:.2}",
        h.started.elapsed().as_secs_f64() * 1000.,
        h.size,
        h.state.dpi
    )?;
    macro_rules! verify {
        ($ok:expr,$what:literal) => {{
            let passed: bool = $ok;
            if !passed {
                return Err(format!("Diagnostic failed at {}", $what).into());
            }
            writeln!(log, "OK {}", $what)?;
        }};
    }
    verify!(h.frames > 0, "Win32 Direct2D render target");
    Edges::check_surface(h.hwnd, &mut h.state, &h.art)?;
    verify!(true, "transparent top and Dock overlay surfaces");
    h.click(Act::Bar(Menu::Apple))?;
    verify!(h.state.panel == Panel::Menu(Menu::Apple), "menu bar");
    h.click(Act::App(Settings))?;
    verify!(h.state.active() == Some(Settings), "settings window");
    h.click(Act::Theme(1))?;
    h.click(Act::Accent(2))?;
    verify!(
        h.state.dark() && h.state.pref.accent == 2,
        "dark mode and accent"
    );
    h.click(Act::Page(Page::Dock))?;
    h.click(Act::Side(1))?;
    verify!(h.state.dock_area.h > h.state.dock_area.w, "vertical Dock");
    h.click(Act::Side(0))?;
    verify!(h.state.dock_area.w > h.state.dock_area.h, "bottom Dock");
    h.click(Act::Fold(Settings))?;
    verify!(
        h.state.win(Settings).is_some_and(|w| w.minimized),
        "minimize"
    );
    h.click(Act::Dock(Icon::Local(Settings)))?;
    verify!(h.state.active() == Some(Settings), "restore from Dock");
    h.click(Act::Max(Settings))?;
    verify!(
        h.state.win(Settings).is_some_and(|w| w.previous.is_some()),
        "maximize"
    );
    h.click(Act::Max(Settings))?;
    h.click(Act::Close(Settings))?;
    let dock_apps = Act::Dock(Icon::Local(Apps));
    h.click(dock_apps)?;
    verify!(h.state.panel == Panel::Launchpad, "applications launcher");
    h.write_input("заметки")?;
    verify!(
        h.state.apps().first() == Some(&Icon::Local(Notes)),
        "live Cyrillic app search"
    );
    h.test_key(VK_RETURN)?;
    verify!(h.state.active() == Some(Notes), "Enter launch");
    let sample = "Тест • Rust 🌊";
    h.write_input(sample)?;
    verify!(
        h.state.text(Field::Note) == sample,
        "UTF-16 and supplementary text"
    );
    h.test_key(VK_BACK)?;
    verify!(
        h.state.text(Field::Note) == "Тест • Rust ",
        "Unicode Backspace"
    );
    h.click(Act::Edit(crate::model::Edit::Undo))?;
    verify!(h.state.text(Field::Note) == sample, "undo");
    h.click(Act::Close(Notes))?;
    h.click(Act::Panel(Panel::Center))?;
    h.click(Act::Toggle(Toggle::Focus))?;
    verify!(h.state.pref.focus, "control center");
    h.test_key(VK_ESCAPE)?;
    h.click(Act::Panel(Panel::Today))?;
    h.click(Act::Month(1))?;
    verify!(
        h.state.work.today == h.state.time.day.shift(1),
        "next month"
    );
    h.test_key(VK_ESCAPE)?;
    h.test_key(VK_F11)?;
    h.pump()?;
    verify!(!h.state.full, "windowed mode");
    h.test_key(VK_F11)?;
    h.pump()?;
    verify!(h.state.full, "fullscreen");
    let sample_dir = dir.canonicalize()?;
    h.state.finder.path = sample_dir.clone();
    h.click(Act::Dock(Icon::Local(Finder)))?;
    h.state.read(Finder, sample_dir.clone(), false);
    let start = Instant::now();
    while (h.state.finder.loading || !h.state.loaded) && start.elapsed().as_secs() < 10 {
        h.pump()?;
        h.wait();
    }
    verify!(
        !h.state.finder.error && h.state.finder.entries.iter().any(|e| e.name == "hwnd.txt"),
        "asynchronous folder view"
    );
    writeln!(
        log,
        "AppsFolder items {} ; native textures {}",
        h.state.programs.len(),
        h.art.extra.borrow().len()
    )?;
    let valid = h
        .state
        .programs
        .iter()
        .filter(|p| platform::resolves_program(p))
        .count();
    writeln!(
        log,
        "Windows shell targets resolved without launching {}/{}",
        valid,
        h.state.programs.len()
    )?;
    h.click(Act::File(FilesCmd::Grid(false)))?;
    verify!(h.state.pref.list_view, "Finder list mode");
    h.click(Act::Close(Finder))?;
    h.test_key(VK_F3)?;
    verify!(h.state.panel == Panel::Mission, "Mission Control");
    h.test_key(VK_ESCAPE)?;
    h.save();
    let loaded = Prefs::load(&h.file)?;
    verify!(
        loaded.theme == 1 && loaded.notes.first().is_some_and(|v| v.text == sample),
        "atomic save and load"
    );
    h.state.pointer = pt(-500., -500.);
    h.state.pref.motion = true;
    h.state.pref.enlarge = true;
    h.state.bounce = None;
    h.paint()?;
    writeln!(
        log,
        "Hidden HWND, mean draw over 40 frames. Desktop {:.3} ms",
        h.frames_for(40)?
    )?;
    h.state.open_win(Settings);
    h.state.pref.use_animations = false;
    writeln!(log, "Settings {:.3} ms", h.frames_for(40)?)?;
    h.state.show_panel(Panel::Launchpad, Rect::default());
    writeln!(log, "Launchpad {:.3} ms", h.frames_for(40)?)?;
    h.state.dismiss();
    h.state.pref.motion = false;
    h.paint()?;
    for _ in 0..3 {
        h.pump()?;
    }
    let base = h.frames;
    for _ in 0..30 {
        h.pump()?;
    }
    writeln!(
        log,
        "Idle renders over 30 empty pumps {}, total frames {}",
        h.frames - base,
        h.frames
    )?;
    if std::env::args_os().any(|v| v == "--stress") {
        h.state.wins.clear();
        h.state.on_desktop = true;
        h.state.pref.motion = true;
        let at = Instant::now();
        let mut times = Vec::with_capacity(900);
        for frame in 0..900 {
            let side = (frame / 300) as u8;
            h.state.pref.side = side;
            h.state.pref.zoom = 1.8;
            let base = h.state.screen;
            let position = (frame as f32 * 0.058).cos() * 0.41;
            let p = match side {
                1 => pt(10., base.h * (0.5 + position)),
                2 => pt(base.w - 10., base.h * (0.5 + position)),
                _ => pt(base.w * (0.5 + position), base.h - 10.),
            };
            h.state.move_pointer(p, &h.canvas);
            h.state.tick = Instant::now() - Duration::from_millis(16);
            let t = Instant::now();
            h.paint()?;
            times.push(t.elapsed().as_secs_f64() * 1000.);
            if frame % 100 == 99 {
                let (formats, layouts, gradients) = h.canvas.cache_slots();
                writeln!(
                    log,
                    "Zoom frame {}. Text formats {formats}, layouts {layouts}, gradients {gradients}",
                    frame + 1
                )?;
                if formats > 256 || layouts > 1350 || gradients > 96 {
                    return Err("Unbounded canvas cache".into());
                }
            }
        }
        times.sort_by(f64::total_cmp);
        writeln!(
            log,
            "Zoom sweep 900 frames, three positions. Median {:.3} ms, p95 {:.3} ms, total {:.2} s",
            times[450],
            times[855],
            at.elapsed().as_secs_f64()
        )?;
        h.state.pref.motion = false;
        h.state.pref.side = 0;
        h.state.pointer = pt(-999., -999.);
        h.paint()?;
    }
    if std::env::args_os().any(|v| v == "--measure-idle") {
        h.state.wins.clear();
        h.state.on_desktop = true;
        h.state.panel = Panel::Closed;
        h.state.pref.seconds = false;
        h.state.pref.widgets = [false; 4];
        h.state.work.editor = Default::default();
        h.render = true;
        h.pump()?;
        let at = Instant::now();
        let frames = h.frames;
        let cpu = process_seconds();
        let mut loops = 0;
        while at.elapsed() < Duration::from_secs(10) {
            h.wait();
            h.pump()?;
            loops += 1;
        }
        let used = process_seconds() - cpu;
        writeln!(
            log,
            "Quiet interval {:.3} s, {:.4} CPU s, {} pumps, {} paints",
            at.elapsed().as_secs_f64(),
            used,
            loops,
            h.frames - frames
        )?;
    }
    h.send(WM_CLOSE, 0, 0)?;
    verify!(h.done, "normal close");
    Ok(())
}
