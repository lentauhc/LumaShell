//! A separate XCB-compatible connection for EWMH and shortcuts. No foreign
//! client memory is read and we never replace the user's window manager.
use super::{Bounds, Command as Action, PlatformState};
use crate::{data::*, model::WindowCommand, platform::Task};
use std::collections::{HashMap, HashSet};
use x11rb::{
    CURRENT_TIME,
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

x11rb::atom_manager! {
    pub Atoms: Cookies {
        _NET_CLIENT_LIST_STACKING, _NET_CLIENT_LIST, _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN, _NET_WM_STATE_HIDDEN, _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_SKIP_TASKBAR, _NET_WM_STATE_MAXIMIZED_VERT, _NET_WM_STATE_DEMANDS_ATTENTION,
        _NET_WM_STATE_MAXIMIZED_HORZ, _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DOCK, _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_NORMAL, _NET_WM_WINDOW_TYPE_DIALOG,
        _NET_WM_PID, _NET_WM_NAME, _NET_WM_DESKTOP, _NET_CURRENT_DESKTOP,
        _NET_WM_STRUT, _NET_WM_STRUT_PARTIAL, _NET_SHOWING_DESKTOP,
        _NET_ACTIVE_WINDOW, _NET_CLOSE_WINDOW, _GTK_APPLICATION_ID, _NET_MOVERESIZE_WINDOW, _NET_FRAME_EXTENTS,
        WM_CHANGE_STATE, UTF8_STRING,
    }
}
pub struct X11 {
    pub conn: RustConnection,
    pub root: u32,
    pub atoms: Atoms,
    watched: HashSet<u32>,
    codes: HashMap<u8, u32>,
    grabbed: Vec<(u8, ModMask)>,
    super_tap: Option<u8>,
    hotkeys: Option<bool>,
    pending: bool,
}
impl X11 {
    pub fn connect() -> Option<Self> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
        conn.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::SUBSTRUCTURE_NOTIFY),
        )
        .ok()?
        .check()
        .ok()?;
        let mut x = Self {
            conn,
            root,
            atoms,
            watched: HashSet::new(),
            codes: HashMap::new(),
            grabbed: Vec::new(),
            hotkeys: None,
            super_tap: None,
            pending: true,
        };
        x.map_keys();
        Some(x)
    }
    fn map_keys(&mut self) {
        self.codes.clear();
        let setup = self.conn.setup();
        let first = setup.min_keycode;
        let count = setup.max_keycode - first + 1;
        if let Some(mapping) = self
            .conn
            .get_keyboard_mapping(first, count)
            .ok()
            .and_then(|c| c.reply().ok())
        {
            for (i, keys) in mapping
                .keysyms
                .chunks(mapping.keysyms_per_keycode.max(1) as usize)
                .enumerate()
            {
                self.codes.insert(first + i as u8, keys[0]);
            }
        }
    }
    pub fn shortcuts(&mut self, enabled: bool) {
        if self.hotkeys == Some(enabled) {
            return;
        }
        self.hotkeys = Some(enabled);
        for (key, mods) in self.grabbed.drain(..) {
            let _ = self.conn.ungrab_key(key, self.root, mods);
        }
        use gdk::ffi::*;
        let mut bindings = vec![(
            GDK_KEY_Escape,
            ModMask::CONTROL | ModMask::M1 | ModMask::SHIFT,
        )];
        if enabled {
            bindings.extend([
                (GDK_KEY_Escape, ModMask::CONTROL),
                (GDK_KEY_space, ModMask::M4),
                (GDK_KEY_e, ModMask::M4),
                (GDK_KEY_i, ModMask::M4),
                (GDK_KEY_s, ModMask::M4),
                (GDK_KEY_d, ModMask::M4),
                (GDK_KEY_Tab, ModMask::M4),
            ]);
            if super::dedicated() {
                bindings.extend([
                    (GDK_KEY_Super_L, ModMask::default()),
                    (GDK_KEY_Super_R, ModMask::default()),
                ]);
            }
        }
        for (sym, mods) in bindings {
            for (&code, &value) in &self.codes {
                if value != sym as u32 {
                    continue;
                }
                for lock in [
                    ModMask::default(),
                    ModMask::LOCK,
                    ModMask::M2,
                    ModMask::LOCK | ModMask::M2,
                ] {
                    let flags = mods | lock;
                    // Leave conflicting bindings with the current desktop.
                    if self
                        .conn
                        .grab_key(
                            false,
                            self.root,
                            flags,
                            code,
                            GrabMode::ASYNC,
                            GrabMode::ASYNC,
                        )
                        .ok()
                        .is_some_and(|v| v.check().is_ok())
                    {
                        self.grabbed.push((code, flags));
                    }
                }
            }
        }
        let _ = self.conn.flush();
    }
    #[allow(non_upper_case_globals)]
    fn key(&mut self, code: u8, state: KeyButMask, down: bool) -> Option<Action> {
        use gdk::ffi::*;
        let sym = *self.codes.get(&code)? as i32;
        if matches!(sym, GDK_KEY_Super_L | GDK_KEY_Super_R) {
            if down {
                self.super_tap = Some(code);
            } else if self.super_tap.take() == Some(code) {
                return Some(Action::Launcher);
            }
            return None;
        }
        if !down {
            return None;
        }
        let held = self.super_tap.take().is_some() || state.contains(KeyButMask::MOD4);
        match sym {
            GDK_KEY_Escape
                if state.contains(KeyButMask::MOD1 | KeyButMask::SHIFT | KeyButMask::CONTROL) =>
            {
                Some(Action::Quit)
            }
            GDK_KEY_Escape | GDK_KEY_space => Some(Action::Launcher),
            GDK_KEY_e if held => Some(Action::App(Finder)),
            GDK_KEY_i if held => Some(Action::App(Settings)),
            GDK_KEY_s if held => Some(Action::Search),
            GDK_KEY_Tab if held => Some(Action::Mission),
            GDK_KEY_d if held => Some(Action::Desktop),
            _ => None,
        }
    }
    pub fn poll(&mut self, commands: &mut Vec<Action>) -> bool {
        let a = &self.atoms;
        let props = [
            a._NET_CLIENT_LIST_STACKING,
            a._NET_CLIENT_LIST,
            a._NET_WM_STATE,
            a._NET_ACTIVE_WINDOW,
            a._NET_WM_NAME,
            a._NET_WM_DESKTOP,
            a._NET_CURRENT_DESKTOP,
            a._NET_SHOWING_DESKTOP,
        ];
        for _ in 0..2048 {
            let Ok(Some(e)) = self.conn.poll_for_event() else {
                break;
            };
            match e {
                Event::PropertyNotify(ev) if props.contains(&ev.atom) => self.pending = true,
                Event::ConfigureNotify(ev) if self.watched.contains(&ev.window) => {
                    self.pending = true
                }
                Event::MapNotify(_) | Event::UnmapNotify(_) | Event::DestroyNotify(_) => {
                    self.pending = true
                }
                Event::MappingNotify(_) => {
                    self.map_keys();
                    self.hotkeys = None;
                }
                Event::KeyPress(ev) => commands.extend(self.key(ev.detail, ev.state, true)),
                Event::KeyRelease(ev) => commands.extend(self.key(ev.detail, ev.state, false)),
                _ => (),
            }
        }
        std::mem::take(&mut self.pending)
    }
    fn prop(&self, w: Window, k: Atom, max: u32) -> Option<GetPropertyReply> {
        self.conn
            .get_property(false, w, k, AtomEnum::ANY, 0, max)
            .ok()?
            .reply()
            .ok()
    }
    fn nums(&self, w: Window, k: Atom) -> Vec<u32> {
        self.prop(w, k, 4096)
            .and_then(|p| Some(p.value32()?.collect()))
            .unwrap_or_default()
    }
    fn num(&self, w: Window, k: Atom) -> u32 {
        self.prop(w, k, 1)
            .and_then(|p| p.value32()?.next())
            .unwrap_or_default()
    }
    fn string(&self, w: Window, k: Atom) -> String {
        self.prop(w, k, 1024)
            .map(|p| {
                String::from_utf8_lossy(&p.value)
                    .trim_matches('\0')
                    .to_owned()
            })
            .unwrap_or_default()
    }
    fn rect(&self, w: Window) -> Option<Bounds> {
        let geo = self.conn.get_geometry(w).ok()?.reply().ok()?;
        let pos = self
            .conn
            .translate_coordinates(w, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let (x, y) = (i32::from(pos.dst_x), i32::from(pos.dst_y));
        Some(Bounds {
            left: x,
            top: y,
            right: x + geo.width as i32,
            bottom: y + geo.height as i32,
        })
    }
    pub(super) fn snapshot(&mut self, displays: &[Bounds], device: i32) -> PlatformState {
        let a = &self.atoms;
        let active = self.num(self.root, a._NET_ACTIVE_WINDOW);
        let desk = self.num(self.root, a._NET_CURRENT_DESKTOP);
        let mut windows = self.nums(self.root, a._NET_CLIENT_LIST_STACKING);
        if windows.is_empty() {
            windows = self.nums(self.root, a._NET_CLIENT_LIST);
        }
        let mut out = PlatformState {
            active: active as isize,
            ..Default::default()
        };
        let mut watched = HashSet::new();
        let mut obscured = vec![false; displays.len()];
        let scale = device.max(1);
        for w in windows.into_iter().rev() {
            let pid = self.num(w, a._NET_WM_PID);
            if pid == std::process::id() {
                continue;
            }
            let kind = self.num(w, a._NET_WM_WINDOW_TYPE);
            if kind != 0
                && kind != a._NET_WM_WINDOW_TYPE_NORMAL
                && kind != a._NET_WM_WINDOW_TYPE_DIALOG
            {
                continue;
            }
            if watched.insert(w) && !self.watched.contains(&w) {
                let _ = self.conn.change_window_attributes(
                    w,
                    &ChangeWindowAttributesAux::new()
                        .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
                );
            }
            let state = self.nums(w, a._NET_WM_STATE);
            if state.contains(&a._NET_WM_STATE_SKIP_TASKBAR) {
                continue;
            }
            let space = self
                .prop(w, a._NET_WM_DESKTOP, 1)
                .and_then(|p| p.value32()?.next())
                .unwrap_or(desk);
            if space != desk && space != u32::MAX {
                continue;
            }
            let minimized = state.contains(&a._NET_WM_STATE_HIDDEN);
            let mut title = self.string(w, a._NET_WM_NAME);
            if title.is_empty() {
                title = self.string(w, AtomEnum::WM_NAME.into());
            }
            let class = self.string(w, AtomEnum::WM_CLASS.into());
            let mut app_id = self.string(w, a._GTK_APPLICATION_ID);
            if app_id.is_empty() {
                app_id = class.rsplit('\0').next().unwrap_or_default().to_string();
            }
            if class
                .split('\0')
                .any(|n| n.eq_ignore_ascii_case("luma-shell"))
            {
                continue;
            }
            if title.is_empty() {
                title = app_id.clone();
            }
            if title.is_empty() {
                continue;
            }
            let file = if pid != 0 {
                std::fs::read_link(format!("/proc/{pid}/exe"))
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            } else {
                String::new()
            };
            if !minimized && let Some(rect) = self.rect(w) {
                let full = state.contains(&a._NET_WM_STATE_FULLSCREEN);
                let zoom = state.contains(&a._NET_WM_STATE_MAXIMIZED_HORZ)
                    && state.contains(&a._NET_WM_STATE_MAXIMIZED_VERT);
                for (index, m) in displays.iter().enumerate() {
                    let dx = rect.right.min(m.right * scale) - rect.left.max(m.left * scale);
                    let dy = rect.bottom.min(m.bottom * scale) - rect.top.max(m.top * scale);
                    if dx <= 0 || dy <= 0 {
                        continue;
                    }
                    let cover = dx >= (m.right - m.left) * scale - 3
                        && dy >= (m.bottom - m.top) * scale - 3;
                    // Never infer fullscreen from size or maximization alone.
                    if full && cover && !obscured[index] {
                        out.fullscreen.insert(index);
                    }
                    if cover || zoom {
                        out.covered.insert(index);
                    }
                    if zoom || cover || w == active {
                        obscured[index] = true;
                    }
                }
                out.rects.insert(w as isize, rect);
            }
            if active != w && state.contains(&a._NET_WM_STATE_DEMANDS_ATTENTION) {
                out.attention.insert(w as isize);
            }
            if active == w {
                out.name = if !app_id.is_empty() {
                    app_id.clone()
                } else {
                    title.clone()
                };
            }
            out.tasks.push(Task {
                title,
                app_id,
                hwnd: w as isize,
                file,
                pid,
                minimized,
            });
        }
        self.watched = watched;
        let _ = self.conn.flush();
        out
    }
    fn send(&self, w: u32, atom: u32, data: [u32; 5]) {
        let event = ClientMessageEvent::new(32, w, atom, data);
        let _ = self.conn.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
            event,
        );
        let _ = self.conn.flush();
    }
    pub(super) fn gravity_rect(&self, w: u32, pid: u32) -> Option<Bounds> {
        let a = &self.atoms;
        if pid == 0 || self.num(w, a._NET_WM_PID) != pid {
            return None;
        }
        let state = self.nums(w, a._NET_WM_STATE);
        if [
            a._NET_WM_STATE_FULLSCREEN,
            a._NET_WM_STATE_HIDDEN,
            a._NET_WM_STATE_MAXIMIZED_VERT,
            a._NET_WM_STATE_MAXIMIZED_HORZ,
            a._NET_WM_STATE_ABOVE,
        ]
        .iter()
        .any(|v| state.contains(v))
        {
            return None;
        }
        let mut b = self.rect(w)?;
        let frame = self.nums(w, a._NET_FRAME_EXTENTS);
        if let [l, r, t, d] = frame[..] {
            b.left -= l.min(120) as i32;
            b.top -= t.min(120) as i32;
            b.right += r.min(120) as i32;
            b.bottom += d.min(120) as i32;
        }
        Some(b)
    }
    pub(super) fn drop_y(&self, w: u32, y: i32) {
        // EWMH NorthWest gravity, Y only, application as source.
        self.send(
            w,
            self.atoms._NET_MOVERESIZE_WINDOW,
            [1 | (1 << 9) | (1 << 12), 0, y as u32, 0, 0],
        )
    }
    pub fn focus(&self, w: u32) {
        self.send(w, self.atoms._NET_ACTIVE_WINDOW, [2, CURRENT_TIME, 0, 0, 0]);
    }
    pub fn manage(&self, w: u32, cmd: WindowCommand) {
        let a = &self.atoms;
        match cmd {
            WindowCommand::Minimize => self.send(w, a.WM_CHANGE_STATE, [3, 0, 0, 0, 0]),
            WindowCommand::Zoom => self.send(
                w,
                a._NET_WM_STATE,
                [
                    2,
                    a._NET_WM_STATE_MAXIMIZED_VERT,
                    a._NET_WM_STATE_MAXIMIZED_HORZ,
                    2,
                    0,
                ],
            ),
            WindowCommand::Close => self.send(w, a._NET_CLOSE_WINDOW, [CURRENT_TIME, 2, 0, 0, 0]),
        }
    }
    pub fn show_desktop(&self) {
        let atom = self.atoms._NET_SHOWING_DESKTOP;
        self.send(
            self.root,
            atom,
            [u32::from(self.num(self.root, atom) == 0), 0, 0, 0, 0],
        );
    }
    pub fn strut(&self, id: u32, monitor: Bounds, side: usize, amount: i32, scale: i32) {
        let geo = self
            .conn
            .get_geometry(self.root)
            .ok()
            .and_then(|c| c.reply().ok());
        let Some(geo) = geo else {
            return;
        };
        let [x, y, x2, y2] =
            [monitor.left, monitor.top, monitor.right, monitor.bottom].map(|i| i * scale);
        let mut p = [0u32; 12];
        if amount > 0
            && [
                x == 0,
                x2 == i32::from(geo.width),
                y == 0,
                y2 == i32::from(geo.height),
            ][side]
        {
            p[side] = (amount * scale) as u32;
            let (a, b) = if side < 2 { (y, y2) } else { (x, x2) };
            p[4 + side * 2] = a.max(0) as u32;
            p[5 + side * 2] = (b - 1).max(0) as u32;
        }
        for (atom, values) in [
            (self.atoms._NET_WM_STRUT, &p[..4]),
            (self.atoms._NET_WM_STRUT_PARTIAL, &p[..]),
        ] {
            let _ = self.conn.change_property32(
                PropMode::REPLACE,
                id,
                atom,
                AtomEnum::CARDINAL,
                values,
            );
        }
        let _ = self.conn.flush();
    }
}
