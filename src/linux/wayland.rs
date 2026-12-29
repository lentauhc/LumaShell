//! Window lists and actions on wlroots and Plasma. This is a separate,
//! nonblocking connection. Never borrow GTK's Wayland queue or dispatch it.
//! The compositor decides which management protocols the shell can bind.
use super::{Bounds, Display, PlatformState};
use crate::{model::WindowCommand, platform::Task};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    io::ErrorKind,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::WaylandError,
    protocol::{wl_output, wl_registry, wl_seat},
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1 as OutputManager,
    zxdg_output_v1::{self, ZxdgOutputV1 as LogicalOutput},
};
use wayland_protocols_plasma::{
    plasma_virtual_desktop::client::{
        org_kde_plasma_virtual_desktop::{
            self as desktop, OrgKdePlasmaVirtualDesktop as KdeDesktop,
        },
        org_kde_plasma_virtual_desktop_management::{
            self as desktops, OrgKdePlasmaVirtualDesktopManagement as KdeDesktops,
        },
    },
    plasma_window_management::client::{
        org_kde_plasma_window::{self as kde, OrgKdePlasmaWindow as KdeWindow},
        org_kde_plasma_window_management::{
            self as kwm, OrgKdePlasmaWindowManagement as KdeManager,
        },
    },
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self as wlr, ZwlrForeignToplevelHandleV1 as WlrWindow},
    zwlr_foreign_toplevel_manager_v1::{
        self as manager, ZwlrForeignToplevelManagerV1 as WlrManager,
    },
};

type Registry = wl_registry::WlRegistry;
type Output = wl_output::WlOutput;
type Seat = wl_seat::WlSeat;
type Q = QueueHandle<Tracker>;

enum Handle {
    Wlr(WlrWindow),
    Kde(KdeWindow),
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Flags {
    active: bool,
    minimized: bool,
    maximized: bool,
    fullscreen: bool,
    skip: bool,
}
impl Flags {
    fn wlr(bytes: &[u8]) -> Self {
        let mut result = Self::default();
        for &chunk in bytes.as_chunks::<4>().0 {
            let code = u32::from_ne_bytes(chunk);
            match wlr::State::try_from(code) {
                Ok(wlr::State::Activated) => result.active = true,
                Ok(wlr::State::Minimized) => result.minimized = true,
                Ok(wlr::State::Maximized) => result.maximized = true,
                Ok(wlr::State::Fullscreen) => result.fullscreen = true,
                _ => (),
            }
        }
        result
    }
    fn kde(flags: u32) -> Self {
        use kwm::State::*;
        Self {
            active: flags & Active as u32 != 0,
            minimized: flags & Minimized as u32 != 0,
            maximized: flags & Maximized as u32 != 0,
            fullscreen: flags & Fullscreen as u32 != 0,
            skip: flags & Skiptaskbar as u32 != 0,
        }
    }
}

#[derive(Default)]
struct Info {
    title: String,
    app_id: String,
    pid: u32,
    file: String,
    desktops: HashSet<String>,
    outputs: HashSet<u32>,
    flags: Flags,
    geometry: Option<Bounds>,
    ready: bool,
}
impl Info {
    fn own(&self) -> bool {
        self.pid == std::process::id()
            || ["luma-shell", "io.github.lentauhc.LumaShell"]
                .iter()
                .any(|id| {
                    self.app_id
                        .trim_end_matches(".desktop")
                        .eq_ignore_ascii_case(id)
                })
    }
    fn on_desktop(&self, active: Option<&str>) -> bool {
        self.desktops.is_empty() || active.is_none_or(|id| self.desktops.contains(id))
    }
    fn active_name(&self) -> String {
        if self.app_id.is_empty() {
            self.title.clone()
        } else {
            self.app_id
                .trim_end_matches(".desktop")
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_string()
        }
    }
}

struct Screen {
    proxy: Output,
    logical: Option<LogicalOutput>,
    physical_position: Option<(i32, i32)>,
    logical_position: Option<(i32, i32)>,
}
impl Screen {
    fn index(&self, layout: &[Bounds]) -> Option<usize> {
        let (x, y) = self.logical_position.or(self.physical_position)?;
        layout.iter().position(|r| r.left == x && r.top == y)
    }
}

#[derive(Default)]
struct Tracker {
    // Client-side ids are monotonic even when the compositor recycles object ids.
    next: isize,
    windows: BTreeMap<isize, (Handle, Info)>,
    wlr: Option<WlrManager>,
    kde: Option<KdeManager>,
    seats: BTreeMap<u32, Seat>,
    xdg_output: Option<OutputManager>,
    outputs: BTreeMap<u32, Screen>,
    desktop: Option<String>,
    showing_desktop: bool,
    changed: bool,
}

impl Tracker {
    fn insert(&mut self, handle: Handle) {
        self.next += 1;
        self.windows.insert(self.next, (handle, Info::default()));
    }
    fn touched(&self, info: &Info, layout: &[Bounds]) -> Vec<usize> {
        if let Some(g) = info.geometry {
            // KWin supplies frame geometry in the logical coordinate space.
            // A border crossing the next output must not hide its panel.
            let cx = g.left.saturating_add(g.right) / 2;
            let cy = g.top.saturating_add(g.bottom) / 2;
            return layout
                .iter()
                .enumerate()
                .filter_map(|(i, r)| {
                    let centered =
                        (r.left..r.right).contains(&cx) && (r.top..r.bottom).contains(&cy);
                    let spanned = g.left <= r.left
                        && g.top <= r.top
                        && g.right >= r.right
                        && g.bottom >= r.bottom;
                    (centered || spanned).then_some(i)
                })
                .collect();
        }
        let mut outputs = info
            .outputs
            .iter()
            .filter_map(|n| self.outputs.get(n)?.index(layout))
            .collect::<Vec<_>>();
        if outputs.is_empty() && layout.len() == 1 && info.flags.active {
            outputs.push(0);
        }
        outputs
    }
    fn snapshot(&self, layout: &[Bounds]) -> PlatformState {
        let mut out = PlatformState::default();
        let mut foreground = HashSet::new();
        for (&id, (_, w)) in self.windows.iter().rev() {
            if !w.ready || w.flags.skip || !w.on_desktop(self.desktop.as_deref()) {
                continue;
            }
            if !w.flags.minimized && !self.showing_desktop {
                let on = self.touched(w, layout);
                if w.flags.active && !w.flags.fullscreen {
                    foreground.extend(on.iter().copied());
                }
                if w.flags.fullscreen {
                    out.fullscreen.extend(on.iter().copied());
                }
                if w.flags.fullscreen || w.flags.maximized {
                    out.covered.extend(on);
                }
                if let Some(g) = w.geometry {
                    out.rects.insert(id, g);
                }
            }
            if w.own() || (w.title.is_empty() && w.app_id.is_empty()) {
                continue;
            }
            if w.flags.active {
                out.active = id;
                out.name = w.active_name();
            }
            out.tasks.push(Task {
                hwnd: id,
                title: if w.title.is_empty() {
                    w.active_name()
                } else {
                    w.title.clone()
                },
                file: w.file.clone(),
                app_id: w.app_id.clone(),
                pid: w.pid,
                minimized: w.flags.minimized,
            });
        }
        out.fullscreen.retain(|i| !foreground.contains(i));
        out
    }
}

pub(super) struct Wayland {
    queue: EventQueue<Tracker>,
    tracker: Tracker,
    monitors: Vec<Bounds>,
    hidden: RefCell<Vec<isize>>,
    dead: bool,
}

impl Wayland {
    pub(super) fn fd(&self) -> std::os::fd::RawFd {
        use std::os::fd::{AsFd, AsRawFd};
        self.queue.as_fd().as_raw_fd()
    }
    pub(super) fn new() -> Option<Self> {
        let conn = Connection::connect_to_env().ok()?;
        let mut queue = conn.new_event_queue();
        let mut tracker = Tracker::default();
        let _registry = conn.display().get_registry(&queue.handle(), ());
        // This is the only synchronous barrier, before creating any surfaces.
        queue.roundtrip(&mut tracker).ok()?;
        if tracker.wlr.is_none() && tracker.kde.is_none() {
            eprintln!("Luma: this Wayland compositor does not expose external window management");
            return None;
        }
        queue.flush().ok()?;
        Some(Self {
            queue,
            tracker,
            monitors: Vec::new(),
            hidden: RefCell::default(),
            dead: false,
        })
    }
    fn pump(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let q = &mut self.queue;
        q.dispatch_pending(&mut self.tracker)?;
        // Limit work per frame under a sustained stream of configure events.
        for _ in 0..8 {
            if let Some(read) = q.prepare_read() {
                match read.read() {
                    Ok(0) => break,
                    Ok(_) => (),
                    Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => return Err(e.into()),
                }
            }
            q.dispatch_pending(&mut self.tracker)?;
        }
        match q.flush() {
            Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => (),
            Err(e) => return Err(e.into()),
            _ => (),
        }
        Ok(())
    }
    pub(super) fn poll(&mut self, displays: &[Display]) -> Option<PlatformState> {
        if self.dead {
            return None;
        }
        if let Err(e) = self.pump() {
            eprintln!("Luma: window tracking ended: {e}");
            self.dead = true;
            return Some(PlatformState::default());
        }
        if !std::mem::take(&mut self.tracker.changed)
            && self
                .monitors
                .iter()
                .copied()
                .eq(displays.iter().map(|d| d.rect))
        {
            return None;
        }
        self.monitors.clear();
        self.monitors.extend(displays.iter().map(|d| d.rect));
        self.hidden
            .borrow_mut()
            .retain(|id| self.tracker.windows.contains_key(id));
        Some(self.tracker.snapshot(&self.monitors))
    }
    pub(super) fn focus(&self, id: isize) {
        let Some((handle, info)) = self.tracker.windows.get(&id) else {
            return;
        };
        match handle {
            Handle::Kde(w) => {
                use kwm::State::*;
                w.set_state(Active as u32 | Minimized as u32, Active as u32);
            }
            Handle::Wlr(w) => {
                if info.flags.minimized {
                    w.unset_minimized();
                }
                if let Some(s) = self.tracker.seats.values().next() {
                    w.activate(s);
                }
            }
        }
        let _ = self.queue.flush();
    }
    pub(super) fn close_active(&self) -> bool {
        if self.dead {
            return false;
        }
        if let Some((&id, _)) = self
            .tracker
            .windows
            .iter()
            .find(|(_, (_, info))| info.ready && info.flags.active && !info.flags.minimized)
        {
            self.manage(id, WindowCommand::Close);
            return true;
        }
        false
    }
    pub(super) fn manage(&self, id: isize, cmd: WindowCommand) {
        let Some((handle, info)) = self.tracker.windows.get(&id) else {
            return;
        };
        use WindowCommand::*;
        match handle {
            Handle::Kde(w) => match cmd {
                Minimize => {
                    let bit = kwm::State::Minimized as u32;
                    w.set_state(bit, bit);
                }
                Zoom => {
                    let bit = kwm::State::Maximized as u32;
                    w.set_state(bit, if info.flags.maximized { 0 } else { bit });
                }
                Close => w.close(),
            },
            Handle::Wlr(w) => match cmd {
                Minimize => w.set_minimized(),
                Zoom if info.flags.maximized => w.unset_maximized(),
                Zoom => w.set_maximized(),
                Close => w.close(),
            },
        }
        let _ = self.queue.flush();
    }
    pub(super) fn show_desktop(&self) {
        if let Some(manager) = &self.tracker.kde {
            manager.show_desktop(u32::from(!self.tracker.showing_desktop));
        } else {
            // wlroots has no global "show desktop". Only restore the windows
            // minimized by this action and leave existing minimized apps alone.
            let mut hidden = self.hidden.borrow_mut();
            if hidden.is_empty() {
                for (&id, (handle, info)) in &self.tracker.windows {
                    if let Handle::Wlr(w) = handle
                        && !info.flags.minimized
                        && info.ready
                    {
                        w.set_minimized();
                        hidden.push(id);
                    }
                }
            } else {
                for id in hidden.drain(..) {
                    if let Some((Handle::Wlr(w), info)) = self.tracker.windows.get(&id)
                        && info.flags.minimized
                    {
                        w.unset_minimized();
                    }
                }
            }
        }
        let _ = self.queue.flush();
    }
}

impl Dispatch<Registry, ()> for Tracker {
    fn event(s: &mut Self, r: &Registry, event: wl_registry::Event, _: &(), _: &Connection, q: &Q) {
        use wl_registry::Event::*;
        match event {
            Global {
                name,
                interface,
                version,
            } => match interface.as_str() {
                "wl_output" => {
                    let proxy = r.bind(name, version.min(4), q, name);
                    let logical = s
                        .xdg_output
                        .as_ref()
                        .map(|m| m.get_xdg_output(&proxy, q, name));
                    s.outputs.insert(
                        name,
                        Screen {
                            proxy,
                            logical,
                            logical_position: None,
                            physical_position: None,
                        },
                    );
                    s.changed = true;
                }
                "zxdg_output_manager_v1" => {
                    let manager: OutputManager = r.bind(name, version.min(3), q, ());
                    for (&key, output) in &mut s.outputs {
                        output.logical = Some(manager.get_xdg_output(&output.proxy, q, key));
                    }
                    s.xdg_output = Some(manager);
                }
                "wl_seat" => {
                    s.seats.insert(name, r.bind(name, version.min(7), q, ()));
                }
                "zwlr_foreign_toplevel_manager_v1" if s.kde.is_none() => {
                    s.wlr = Some(r.bind(name, version.min(3), q, ()));
                }
                "org_kde_plasma_window_management" if s.wlr.is_none() && version >= 4 => {
                    s.kde = Some(r.bind(name, version.min(18), q, ()));
                }
                "org_kde_plasma_virtual_desktop_management" => {
                    let _: KdeDesktops = r.bind(name, version.min(2), q, ());
                }
                _ => (),
            },
            GlobalRemove { name } => {
                if let Some(o) = s.outputs.remove(&name) {
                    if let Some(logical) = o.logical {
                        logical.destroy();
                    }
                    if o.proxy.version() >= 3 {
                        o.proxy.release();
                    }
                    for (_, info) in s.windows.values_mut() {
                        info.outputs.remove(&name);
                    }
                    s.changed = true;
                }
                if let Some(seat) = s.seats.remove(&name)
                    && seat.version() >= 5
                {
                    seat.release();
                }
            }
            _ => (),
        }
    }
}
wayland_client::delegate_noop!(Tracker: ignore Seat);
wayland_client::delegate_noop!(Tracker: ignore OutputManager);

impl Dispatch<Output, u32> for Tracker {
    fn event(s: &mut Self, _: &Output, event: wl_output::Event, key: &u32, _: &Connection, _: &Q) {
        if let wl_output::Event::Geometry { x, y, .. } = event
            && let Some(o) = s.outputs.get_mut(key)
        {
            o.physical_position = Some((x, y));
            s.changed = true;
        }
    }
}
impl Dispatch<LogicalOutput, u32> for Tracker {
    fn event(
        s: &mut Self,
        _: &LogicalOutput,
        event: zxdg_output_v1::Event,
        key: &u32,
        _: &Connection,
        _: &Q,
    ) {
        if let zxdg_output_v1::Event::LogicalPosition { x, y } = event
            && let Some(o) = s.outputs.get_mut(key)
        {
            o.logical_position = Some((x, y));
            s.changed = true;
        }
    }
}
impl Dispatch<WlrManager, ()> for Tracker {
    wayland_client::event_created_child!(Tracker,WlrManager,[
        manager::EVT_TOPLEVEL_OPCODE=>(WlrWindow,())
    ]);
    fn event(s: &mut Self, _: &WlrManager, event: manager::Event, _: &(), _: &Connection, _: &Q) {
        match event {
            manager::Event::Toplevel { toplevel } => s.insert(Handle::Wlr(toplevel)),
            manager::Event::Finished => {
                s.windows.clear();
                s.changed = true;
                s.wlr = None;
            }
            _ => (),
        }
    }
}
impl Dispatch<WlrWindow, ()> for Tracker {
    fn event(s: &mut Self, w: &WlrWindow, event: wlr::Event, _: &(), _: &Connection, _: &Q) {
        use wlr::Event::*;
        let Some((&id, (_, info))) = s
            .windows
            .iter_mut()
            .find(|(_, pair)| matches!(&pair.0,Handle::Wlr(proxy) if proxy==w))
        else {
            return;
        };
        match event {
            Title { title } => info.title = title,
            AppId { app_id } => info.app_id = app_id,
            OutputEnter { output } => {
                if let Some(id) = output.data::<u32>() {
                    info.outputs.insert(*id);
                }
            }
            OutputLeave { output } => {
                if let Some(id) = output.data::<u32>() {
                    info.outputs.remove(id);
                }
            }
            State { state } => info.flags = Flags::wlr(&state),
            Done => {
                info.ready = true;
                s.changed = true;
            }
            Closed => {
                s.windows.remove(&id);
                w.destroy();
                s.changed = true;
            }
            _ => (),
        }
    }
}

impl Dispatch<KdeManager, ()> for Tracker {
    fn event(s: &mut Self, m: &KdeManager, event: kwm::Event, _: &(), _: &Connection, q: &Q) {
        match event {
            kwm::Event::WindowWithUuid { uuid, .. } => {
                s.insert(Handle::Kde(m.get_window_by_uuid(uuid, q, ())))
            }
            kwm::Event::Window { id } if m.version() < 13 => {
                s.insert(Handle::Kde(m.get_window(id, q, ())))
            }
            kwm::Event::ShowDesktopChanged { state } => {
                s.showing_desktop = state != 0;
                s.changed = true;
            }
            _ => (),
        }
    }
}
impl Dispatch<KdeWindow, ()> for Tracker {
    fn event(s: &mut Self, w: &KdeWindow, event: kde::Event, _: &(), _: &Connection, _: &Q) {
        use kde::Event::*;
        let Some((&id, (_, info))) = s
            .windows
            .iter_mut()
            .find(|(_, pair)| matches!(&pair.0,Handle::Kde(proxy) if proxy==w))
        else {
            return;
        };
        match event {
            Unmapped => {
                s.windows.remove(&id);
                w.destroy();
                s.changed = true;
                return;
            }
            TitleChanged { title } => info.title = title,
            AppIdChanged { app_id } => info.app_id = app_id,
            ResourceNameChanged { resource_name } if info.app_id.is_empty() => {
                info.app_id = resource_name
            }
            PidChanged { pid } => {
                info.pid = pid;
                info.file = std::fs::read_link(format!("/proc/{pid}/exe"))
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
            }
            Geometry {
                x,
                y,
                width,
                height,
            } => {
                info.geometry = Some(Bounds {
                    left: x,
                    top: y,
                    right: x.saturating_add_unsigned(width),
                    bottom: y.saturating_add_unsigned(height),
                });
            }
            StateChanged { flags } => info.flags = Flags::kde(flags),
            VirtualDesktopEntered { id } => {
                info.desktops.insert(id);
            }
            VirtualDesktopLeft { is } => {
                info.desktops.remove(&is);
            }
            InitialState => info.ready = true,
            _ => return,
        }
        s.changed |= info.ready;
    }
}
impl Dispatch<KdeDesktops, ()> for Tracker {
    fn event(_: &mut Self, m: &KdeDesktops, event: desktops::Event, _: &(), _: &Connection, q: &Q) {
        if let desktops::Event::DesktopCreated { desktop_id, .. } = event {
            let _ = m.get_virtual_desktop(desktop_id.clone(), q, desktop_id);
        }
    }
}
impl Dispatch<KdeDesktop, String> for Tracker {
    fn event(
        s: &mut Self,
        _: &KdeDesktop,
        event: desktop::Event,
        key: &String,
        _: &Connection,
        _: &Q,
    ) {
        match event {
            desktop::Event::Activated => {
                s.desktop = Some(key.clone());
                s.changed = true;
            }
            desktop::Event::Deactivated | desktop::Event::Removed
                if s.desktop.as_ref() == Some(key) =>
            {
                s.desktop = None;
                s.changed = true;
            }
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_is_not_maximized() {
        let maximized = (wlr::State::Maximized as u32).to_ne_bytes();
        let full = (wlr::State::Fullscreen as u32).to_ne_bytes();
        assert_eq!(
            Flags::wlr(&maximized),
            Flags::kde(kwm::State::Maximized as u32)
        );
        assert!(!Flags::wlr(&maximized).fullscreen);
        assert!(Flags::wlr(&full).fullscreen);
        let bytes = [maximized, full, u32::MAX.to_ne_bytes()].concat();
        assert_eq!(
            Flags::wlr(&bytes),
            Flags::kde((kwm::State::Maximized as u32) | (kwm::State::Fullscreen as u32))
        );
    }

    #[test]
    fn plasma_fullscreen_matches_only_its_output() {
        let layout = [
            Bounds {
                left: -1920,
                top: -200,
                right: 0,
                bottom: 880,
            },
            Bounds {
                left: 0,
                top: 0,
                right: 1366,
                bottom: 768,
            },
        ];
        let t = Tracker::default();
        let mut w = Info {
            geometry: Some(layout[0]),
            ..Default::default()
        };
        assert_eq!(t.touched(&w, &layout), vec![0]);
        w.geometry = Some(Bounds {
            left: -1,
            ..layout[1]
        });
        assert_eq!(t.touched(&w, &layout), vec![1]);
        w.geometry = Some(Bounds {
            right: 1366,
            ..layout[0]
        });
        assert_eq!(t.touched(&w, &layout), vec![0, 1]);
    }

    #[test]
    fn never_hide_unrelated_workspaces() {
        let mut w = Info::default();
        assert!(w.on_desktop(Some("one")));
        w.desktops.insert("two".into());
        assert!(!w.on_desktop(Some("one")));
        assert!(w.on_desktop(Some("two")));
        assert!(w.on_desktop(None));
        let t = Tracker::default();
        let layout = [Bounds {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        }];
        assert!(t.touched(&w, &layout).is_empty());
        w.flags.active = true;
        assert_eq!(t.touched(&w, &layout), vec![0]);
        assert!(t.touched(&w, &[layout[0], layout[0]]).is_empty());
    }
}
