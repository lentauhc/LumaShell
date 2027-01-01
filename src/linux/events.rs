//! Keep native callbacks short. GTK can reenter while mapping a toplevel,
//! running a chooser or delivering selection data, so input is queued.
use super::*;
use gdk::{EventMask as Mask, ModifierType as Mods, ScrollDirection as Direction};
use glib::Propagation::{Proceed, Stop};
use std::rc::Rc;

pub enum Event {
    Down(f64, f64, u32, bool, bool, (f64, f64), u32),
    Up(f64, f64),
    Motion(f64, f64),
    Wheel(f64, f64, f32),
    Key(u32, Mods),
    Text(String),
    Focus(bool),
    Closed,
    Geometry(Bounds),
    State(gdk::WindowState),
    Drop(f64, f64, Vec<PathBuf>),
    Returned,
    FilesChanged,
    ProgramsChanged,
    DisplaysChanged,
    Command(Command),
}
fn normalized(key: gdk::keys::Key) -> u32 {
    use gdk::keys::constants as k;
    match key {
        k::KP_Enter => *k::Return,
        k::ISO_Left_Tab => *k::Tab,
        k::KP_Delete => *k::Delete,
        _ => *key.to_upper(),
    }
}
pub fn targets() -> [gtk::TargetEntry; 1] {
    [gtk::TargetEntry::new(
        "text/uri-list",
        gtk::TargetFlags::empty(),
        0,
    )]
}
pub fn connect(id: usize, role: Role, w: &gtk::Window, drag: Rc<RefCell<Vec<String>>>) {
    w.add_events(
        Mask::BUTTON_PRESS_MASK
            | Mask::BUTTON_RELEASE_MASK
            | Mask::POINTER_MOTION_MASK
            | Mask::ENTER_NOTIFY_MASK
            | Mask::LEAVE_NOTIFY_MASK
            | Mask::SCROLL_MASK
            | Mask::SMOOTH_SCROLL_MASK
            | Mask::KEY_PRESS_MASK
            | Mask::KEY_RELEASE_MASK
            | Mask::FOCUS_CHANGE_MASK
            | Mask::STRUCTURE_MASK,
    );
    w.connect_delete_event(move |_, _| {
        queue(id, Event::Closed);
        Stop
    });
    w.connect_button_press_event(move |_, e| {
        if e.event_type() != gdk::EventType::ButtonPress {
            return Stop;
        }
        let (x, y) = e.position();
        let m = e.state();
        queue(
            id,
            Event::Down(
                x,
                y,
                e.button(),
                m.contains(Mods::SHIFT_MASK),
                m.contains(Mods::CONTROL_MASK),
                e.root(),
                e.time(),
            ),
        );
        Stop
    });
    w.connect_button_release_event(move |_, e| {
        if e.button() == 1 {
            let (x, y) = e.position();
            queue(id, Event::Up(x, y));
        }
        Stop
    });
    w.connect_motion_notify_event(move |_, e| {
        let (x, y) = e.position();
        queue(id, Event::Motion(x, y));
        Stop
    });
    if role.client().is_some() {
        w.connect_enter_notify_event(move |_, e| {
            if !e.state().contains(Mods::BUTTON1_MASK) {
                queue(id, Event::Returned)
            }
            Proceed
        });
    }
    w.connect_leave_notify_event(move |_, e| {
        if !e.state().contains(Mods::BUTTON1_MASK) {
            queue(id, Event::Motion(-2000., -2000.));
        }
        Proceed
    });
    w.connect_scroll_event(move |_, e| {
        let n = match e.direction() {
            Direction::Up | Direction::Left => 1.,
            Direction::Down | Direction::Right => -1.,
            _ => {
                let (dx, dy) = e.delta();
                -if dy.abs() > dx.abs() {
                    dy as f32
                } else {
                    dx as f32
                }
            }
        };
        let (x, y) = e.position();
        if n.abs() > 0.005 {
            queue(id, Event::Wheel(x, y, n));
        }
        Stop
    });
    if matches!(
        role,
        Role::Client(_) | Role::Desktop | Role::Overlay | Role::Windowed
    ) {
        let im = gtk::IMMulticontext::new();
        im.set_use_preedit(false);
        im.connect_commit(move |_, s| queue(id, Event::Text(s.into())));
        let ic = im.clone();
        w.connect_realize(move |win| ic.set_client_window(win.window().as_ref()));
        let ic = im.clone();
        w.connect_focus_in_event(move |_, _| {
            ic.focus_in();
            queue(id, Event::Focus(true));
            Proceed
        });
        let ic = im.clone();
        w.connect_focus_out_event(move |_, _| {
            ic.focus_out();
            queue(id, Event::Focus(false));
            Proceed
        });
        let ic = im.clone();
        w.connect_key_release_event(move |_, e| {
            ic.filter_keypress(e);
            Proceed
        });
        w.connect_key_press_event(move |_, e| {
            let m = e.state();
            let key = e.keyval();
            if !m.intersects(
                Mods::CONTROL_MASK | Mods::MOD1_MASK | Mods::SUPER_MASK | Mods::MOD4_MASK,
            ) && key.to_unicode().is_none_or(|c| !c.is_control())
                && im.filter_keypress(e)
            {
                return Stop;
            }
            queue(id, Event::Key(normalized(key), m));
            Stop
        });
    }
    if matches!(role, Role::Client(_) | Role::Windowed) {
        w.connect_configure_event(move |_, e| {
            let (x, y) = e.position();
            let (width, height) = e.size();
            queue(
                id,
                Event::Geometry(surfaces::at(x, y, width as i32, height as i32)),
            );
            false
        });
        w.connect_window_state_event(move |_, e| {
            queue(id, Event::State(e.new_window_state()));
            Proceed
        });
    }
    if matches!(
        role,
        Role::Client(Finder | Settings | Preview | Photos) | Role::Desktop | Role::Windowed
    ) {
        w.drag_dest_set(gtk::DestDefaults::ALL, &targets(), gdk::DragAction::COPY);
        w.connect_drag_data_received(move |_, _, x, y, data, _, _| {
            let files = data
                .uris()
                .into_iter()
                .filter_map(|u| gio::File::for_uri(&u).path())
                .collect::<Vec<_>>();
            if !files.is_empty() {
                queue(id, Event::Drop(x as f64, y as f64, files));
            }
        });
        w.connect_drag_data_get(move |_, _, selection, _, _| {
            let paths = drag.borrow();
            let names: Vec<_> = paths.iter().map(String::as_str).collect();
            selection.set_uris(&names);
        });
    }
}
pub fn cursor(win: &gtk::Window, act: Act) {
    if let Some(g) = win.window() {
        let name = match act {
            Act::Field(_) => "text",
            Act::Resize(_, 1 | 2) => "ew-resize",
            Act::Resize(_, 4 | 8) => "ns-resize",
            Act::Resize(_, 5 | 10) => "nwse-resize",
            Act::Resize(..) => "nesw-resize",
            Act::None
            | Act::Block
            | Act::Dismiss
            | Act::Desktop
            | Act::Move(_)
            | Act::Focus(_)
            | Act::Scroll(_) => "default",
            _ => "pointer",
        };
        g.set_cursor(gdk::Cursor::from_name(&g.display(), name).as_ref());
    }
}
pub fn edge(bits: u8) -> gdk::WindowEdge {
    use gdk::WindowEdge::*;
    match bits {
        1 => West,
        2 => East,
        4 => North,
        8 => South,
        5 => NorthWest,
        6 => NorthEast,
        9 => SouthWest,
        _ => SouthEast,
    }
}
