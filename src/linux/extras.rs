use super::*;
use crate::addons::{CLIP, GRAVITY, physics::Body};
use std::rc::Rc;
use x11rb::protocol::xproto::{ConnectionExt, KeyButMask};

#[derive(Default)]
pub(super) struct Runtime {
    pub(super) grab: Option<u32>,
    pub(super) sway: super::sway_gravity::Sway,
    clipboard: Option<Clipboard>,
    pub(super) pointer: Option<(usize, Point)>,
}
struct Clipboard {
    cb: gtk::Clipboard,
    signal: Option<glib::SignalHandlerId>,
    pending: Rc<RefCell<VecDeque<String>>>,
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        if let Some(id) = self.signal.take() {
            self.cb.disconnect(id)
        }
    }
}
impl Clipboard {
    fn start() -> Self {
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        let pending = Rc::new(RefCell::new(VecDeque::new()));
        let sink = Rc::downgrade(&pending);
        let seq = Rc::new(Cell::new(0u64));
        let signal = cb.connect_local("owner-change", false, move |_| {
            let id = seq.get().wrapping_add(1);
            seq.set(id);
            let seq = seq.clone();
            let sink = sink.clone();
            let clip = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
            clip.request_contents(&gdk::Atom::intern("TARGETS"), move |clip, data| {
                if seq.get() != id || sink.upgrade().is_none() {
                    return;
                }
                let Some(formats) = data.targets() else {
                    return;
                };
                if !data.targets_include_text()
                    || formats.iter().any(|a| {
                        let name = a.name().to_lowercase();
                        name.contains("password")
                            || name.contains("secret")
                            || name.contains("sensitive")
                            || name == "x-special/gnome-copied-files"
                    })
                {
                    return;
                }
                clip.request_text(move |_, text| {
                    if seq.get() == id
                        && let Some(text) = text
                        && text.len() <= 8192
                        && let Some(items) = sink.upgrade()
                    {
                        let mut q = items.borrow_mut();
                        if q.len() >= 16 {
                            q.pop_front();
                        }
                        q.push_back(text.to_owned());
                    }
                });
            });
            None
        });
        Self {
            cb,
            signal: Some(signal),
            pending,
        }
    }
}

pub(super) fn scale(d: &Display, s: &State) -> f32 {
    s.pref.scale.min(
        (d.rect.width() as f32 / 812.)
            .min(d.rect.height() as f32 / 612.)
            .max(0.35),
    )
}
impl Host {
    fn body(&self, id: isize) -> Option<Body> {
        let x = self.x.as_ref()?;
        let device = self.displays[self.primary].device as f32;
        let (b, pid) = if let Some(v) = self
            .views
            .iter()
            .find(|v| v.role.client().is_some() && v.xid() == Some(id as u32))
        {
            if v.full || v.zoomed || !v.visible || v.minimized || v.tile.is_some() {
                return None;
            }
            (
                r(
                    v.rect.left as f32,
                    v.rect.top as f32,
                    v.rect.width() as f32,
                    v.rect.height() as f32,
                ),
                std::process::id(),
            )
        } else {
            let task = self
                .state
                .tasks
                .iter()
                .find(|t| t.hwnd == id && !t.minimized)?;
            let b = x.gravity_rect(id as u32, task.pid)?;
            (
                r(
                    b.left as f32 / device,
                    b.top as f32 / device,
                    b.width() as f32 / device,
                    b.height() as f32 / device,
                ),
                task.pid,
            )
        };
        let d = self.displays.iter().find(|d| {
            let z = d.rect;
            b.cx() >= z.left as f32
                && b.cx() < z.right as f32
                && b.cy() >= z.top as f32
                && b.cy() < z.bottom as f32
        })?;
        let k = scale(d, &self.state);
        let a = self
            .state
            .work_area_for(d.rect.width() as f32 / k, d.rect.height() as f32 / k);
        let area = r(
            d.rect.left as f32 + a.x * k,
            d.rect.top as f32 + a.y * k,
            a.w * k,
            a.h * k,
        );
        Some(Body {
            id,
            pid,
            area,
            scale: k,
            rect: b,
        })
    }
    fn gravity(&mut self, down: bool) {
        let all = std::mem::take(&mut self.state.addons.drop_all);
        if self.layer {
            self.extras.sway.step(&self.displays, &mut self.state, all);
            return;
        }
        let Some(pack) = self.state.addons.packs[GRAVITY] else {
            return;
        };
        let Some(x) = self.x.as_ref() else { return };
        let active = self
            .extras
            .grab
            .map_or(self.platform.active, |v| v as isize);
        let held = if down || self.state.addons.gravity.tracking() {
            self.body(active)
        } else {
            None
        };
        if !down {
            self.extras.grab = None
        }
        let released = self.state.addons.gravity.observe(down, held);
        if released.is_some() || all {
            let clients = self
                .views
                .iter()
                .filter(|v| v.role.client().is_some())
                .filter_map(|v| self.body(v.xid()? as isize))
                .collect::<Vec<_>>();
            let tasks = self
                .state
                .tasks
                .iter()
                .filter_map(|t| self.body(t.hwnd))
                .collect::<Vec<_>>();
            let g = &mut self.state.addons.gravity;
            if all {
                for &b in &clients {
                    g.start(b)
                }
            }
            if let Some(b) = released {
                g.start(b)
            }
            g.set_walls(clients.into_iter().chain(tasks).collect());
        }
        let g = &mut self.state.addons.gravity;
        let device = self.displays[self.primary].device as f32;
        g.tick(pack, |b| {
            let id = b.id as u32;
            if b.pid == std::process::id() {
                let Some(v) = self
                    .views
                    .iter()
                    .find(|v| v.role.client().is_some() && v.xid() == Some(id))
                else {
                    return false;
                };
                if v.minimized || v.full || v.zoomed || v.tile.is_some() {
                    return false;
                }
                let y = b.rect.y.round() as i32;
                if y != v.rect.top {
                    v.win.move_(v.rect.left, y)
                }
            } else {
                let Some(geo) = x.gravity_rect(id, b.pid) else {
                    return false;
                };
                if (geo.left as f32 / device - b.rect.x).abs() > 2.
                    || (geo.height() as f32 / device - b.rect.h).abs() > 2.
                {
                    return false;
                }
                let y = (b.rect.y * device).round() as i32;
                if geo.top != y {
                    x.drop_y(id, y)
                }
            }
            true
        });
        self.state.addons.frame |= g.running() || g.tracking() && held.is_some();
    }
    pub(super) fn process_addons(&mut self) {
        let s = &mut self.state;
        if s.addons.on(CLIP) {
            let cb = self.extras.clipboard.get_or_insert_with(Clipboard::start);
            for text in cb.pending.borrow_mut().drain(..) {
                s.record_clip(text)
            }
        } else {
            self.extras.clipboard = None
        }
        let weather = s.tick_addons();
        let dirty = std::mem::take(&mut s.addons.island.dirty);
        let mut down = false;
        if !s.shell {
            let sprite = s.animate_addons(Some((0, s.pointer, s.screen.w)), true);
            self.render |= weather || dirty || sprite;
            self.render |= s.preview_physics();
            return;
        }
        let mut cursor = self.extras.pointer;
        if (s.addons.on(LIGHT) || s.addons.on(GRAVITY))
            && let Some(x) = &self.x
            && let Some(p) = x
                .conn
                .query_pointer(x.root)
                .ok()
                .and_then(|c| c.reply().ok())
        {
            down = p.mask.contains(KeyButMask::BUTTON1);
            let device = self.displays[self.primary].device;
            let (x, y) = (p.root_x as i32 / device, p.root_y as i32 / device);
            cursor = self.displays.iter().enumerate().find_map(|(i, d)| {
                let z = d.rect;
                ((z.left..z.right).contains(&x) && (z.top..z.bottom).contains(&y))
                    .then(|| (i, d.local(x, y, scale(d, s))))
            });
        }
        let visible = cursor.is_some_and(|(i, _)| {
            !self.platform.fullscreen.contains(&i)
                && !self
                    .views
                    .iter()
                    .any(|v| v.display == i && v.full && !v.minimized)
        });
        let sprite = s.animate_addons(
            cursor.and_then(|(i, p)| {
                let d = self.displays.get(i)?;
                Some((i, p, d.rect.width() as f32 / scale(d, s)))
            }),
            visible,
        );
        for v in &mut self.views {
            v.dirty |= match v.role {
                Island => dirty,
                Firefly => sprite,
                Desktop | Client(Settings) => weather,
                Windowed => weather || dirty || sprite,
                _ => false,
            }
        }
        self.gravity(down);
    }
}
