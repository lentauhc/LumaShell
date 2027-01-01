//! Sway owns the pointer grab. Never simulate input. Snapshot floating frames
//! before the native move and after the pointer returns to our surface.
//! Keep one IPC connection for the short bounce, without per-frame processes.
use super::*;
use crate::addons::physics::Body;
use serde::Deserialize;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
};

#[derive(Deserialize)]
struct Node {
    id: isize,
    #[serde(default)]
    pid: Option<u32>,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    visible: Option<bool>,
    #[serde(default)]
    fullscreen_mode: u32,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    floating_nodes: Vec<Node>,
    rect: Geometry,
}
#[derive(Deserialize)]
struct Geometry {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}
impl Node {
    fn bodies(&self, displays: &[Display], s: &State, out: &mut Vec<(Body, bool)>) {
        for node in self.nodes.iter().take(256) {
            node.bodies(displays, s, out)
        }
        for win in self.floating_nodes.iter().take(256) {
            let Some(pid) = win.pid else { continue };
            if win.visible == Some(false) || win.fullscreen_mode != 0 || win.id <= 0 {
                continue;
            }
            let f = &win.rect;
            let rect = r(f.x as _, f.y as _, f.width as _, f.height as _);
            let Some(d) = displays.iter().find(|d| {
                let m = d.rect;
                (m.left..m.right).contains(&(rect.cx() as i32))
                    && (m.top..m.bottom).contains(&(rect.cy() as i32))
            }) else {
                continue;
            };
            let scale = extras::scale(d, s);
            let a = s.work_area_for(
                d.rect.width() as f32 / scale,
                d.rect.height() as f32 / scale,
            );
            let area = r(
                d.rect.left as f32 + a.x * scale,
                d.rect.top as f32 + a.y * scale,
                a.w * scale,
                a.h * scale,
            );
            out.push((
                Body {
                    id: win.id,
                    pid,
                    rect,
                    area,
                    scale,
                },
                win.focused,
            ));
        }
    }
}
struct Link(UnixStream);
impl Link {
    fn open() -> Option<Self> {
        let socket = PathBuf::from(std::env::var_os("SWAYSOCK")?);
        if !socket.is_absolute() {
            return None;
        }
        let stream = UnixStream::connect(socket).ok()?;
        let delay = Some(Duration::from_millis(35));
        stream.set_read_timeout(delay).ok()?;
        stream.set_write_timeout(delay).ok()?;
        Some(Self(stream))
    }
    fn send(&mut self, kind: u32, cmd: &str) -> Option<Vec<u8>> {
        let mut header = [0u8; 14];
        header[..6].copy_from_slice(b"i3-ipc");
        header[6..10].copy_from_slice(&(cmd.len() as u32).to_ne_bytes());
        header[10..].copy_from_slice(&kind.to_ne_bytes());
        self.0.write_all(&header).ok()?;
        self.0.write_all(cmd.as_bytes()).ok()?;
        self.0.read_exact(&mut header).ok()?;
        if &header[..6] != b"i3-ipc" || header[10..] != kind.to_ne_bytes() {
            return None;
        }
        let len = u32::from_ne_bytes(header[6..10].try_into().ok()?) as usize;
        if len > 4 * 1024 * 1024 {
            return None;
        }
        let mut bytes = vec![0; len];
        self.0.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }
    fn frames(&mut self, d: &[Display], s: &State) -> Option<Vec<(Body, bool)>> {
        let root: Node = serde_json::from_slice(&self.send(4, "")?).ok()?;
        let mut result = Vec::new();
        root.bodies(d, s, &mut result);
        Some(result)
    }
}
#[derive(Default)]
pub(super) struct Sway {
    drag: Option<(usize, Body, Instant)>,
    released: bool,
    link: Option<Link>,
}
impl Sway {
    pub(super) fn grab(&mut self, id: usize, s: &mut State, d: &[Display]) {
        self.drag = None;
        self.released = false;
        let Some(mut link) = Link::open() else { return };
        let Some(frames) = link.frames(d, s) else {
            return;
        };
        if let Some((b, _)) = frames
            .into_iter()
            .find(|(b, focus)| *focus && b.pid == std::process::id())
        {
            s.addons.gravity.cancel(b.id);
            self.drag = Some((id, b, Instant::now()));
        }
    }
    pub(super) fn returned(&mut self, id: usize) {
        if self.drag.is_some_and(|(view, _, _)| view == id) {
            self.released = true
        }
    }
    pub(super) fn step(&mut self, displays: &[Display], s: &mut State, all: bool) {
        let Some(pack) = s.addons.packs[crate::addons::GRAVITY] else {
            *self = Self::default();
            return;
        };
        if self
            .drag
            .is_some_and(|(_, _, t)| t.elapsed().as_secs() > 60)
        {
            self.drag = None
        }
        if all || std::mem::take(&mut self.released) {
            let old = self.drag.take().map(|(_, b, _)| b);
            let Some(mut link) = Link::open() else { return };
            let Some(frames) = link.frames(displays, s) else {
                return;
            };
            for (b, _) in &frames {
                if b.pid == std::process::id()
                    && (all
                        || old.is_some_and(|o| {
                            o.id == b.id && o.rect.mid().distance(b.rect.mid()) > 3.
                        }))
                {
                    s.addons.gravity.start(*b);
                }
            }
            s.addons
                .gravity
                .set_walls(frames.into_iter().map(|(b, _)| b).collect());
            self.link = Some(link);
        }
        let Some(link) = self.link.as_mut() else {
            return;
        };
        let mut commands = String::new();
        s.addons.gravity.tick(pack, |b| {
            use std::fmt::Write;
            if b.pid != std::process::id() {
                return false;
            }
            if !commands.is_empty() {
                commands.push(';')
            }
            write!(
                commands,
                "[con_id={} pid={}] move absolute position {} {}",
                b.id,
                b.pid,
                b.rect.x.round() as i32,
                b.rect.y.round() as i32
            )
            .is_ok()
        });
        if !commands.is_empty() && link.send(0, &commands).is_none() {
            s.addons.gravity = Default::default()
        }
        if !s.addons.gravity.running() {
            self.link = None
        }
        s.addons.frame |= s.addons.gravity.running();
    }
}
