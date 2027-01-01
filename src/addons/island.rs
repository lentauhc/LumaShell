use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Toggle,
    History,
    Clear,
    Copy(u64),
    Remove(u64),
    Prev,
    Next,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Snapshot {
    battery: Option<u8>,
    ac: bool,
    online: bool,
    level: Option<u8>,
    song: u64,
    playing: bool,
    available: bool,
    minute: (u16, u16),
    toast: Option<Instant>,
}
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Power,
    Network,
    Volume,
    Song,
    Attention(isize, u32),
}
pub const PER_PAGE: usize = 4;
pub struct Island {
    pub open: bool,
    pub history: bool,
    pub entries: Vec<(u64, String)>,
    pub page: usize,
    serial: u64,
    snapshot: Option<Snapshot>,
    pub event: Option<Event>,
    until: Option<Instant>,
    pub size: Point,
    pub moving: bool,
    pub dirty: bool,
    last: Instant,
    pub phase: f32,
    wave: Instant,
    close_at: Option<Instant>,
}
impl Default for Island {
    fn default() -> Self {
        Self {
            open: false,
            history: false,
            entries: Vec::new(),
            page: 0,
            serial: 0,
            snapshot: None,
            event: None,
            until: None,
            size: pt(106., 28.),
            moving: false,
            dirty: true,
            last: Instant::now(),
            phase: 0.,
            wave: Instant::now(),
            close_at: None,
        }
    }
}
impl Island {
    pub fn forget(&mut self) {
        self.entries.clear();
        self.history = false;
        self.page = 0;
        self.dirty = true;
    }
    pub fn close(&mut self) {
        self.open = false;
        self.history = false;
        self.close_at = None;
        self.dirty = true;
    }
    fn update(&mut self, snapshot: Snapshot, focus: bool) {
        let now = Instant::now();
        if self.close_at.is_some_and(|t| now >= t) {
            self.close()
        }
        if self.until.is_some_and(|t| now >= t) || focus {
            self.until = None;
            self.dirty |= self.event.take().is_some();
        }
        if let Some(old) = self.snapshot.replace(snapshot)
            && old != snapshot
        {
            self.dirty = true;
            let event = if old.ac != snapshot.ac
                || old.battery.is_some_and(|a| a > 15) && snapshot.battery.is_some_and(|a| a <= 15)
            {
                Some(Event::Power)
            } else if old.online != snapshot.online {
                Some(Event::Network)
            } else if old.level != snapshot.level {
                Some(Event::Volume)
            } else if old.song != snapshot.song && snapshot.song != 0 {
                Some(Event::Song)
            } else {
                None
            };
            if event.is_some() && !focus {
                self.event = event;
                self.until = Some(now + Duration::from_millis(2450));
            }
        }
    }
}
impl State {
    pub fn island_below_menu(&self) -> bool {
        self.screen.w < if self.pref.style.menus { 1600. } else { 1250. }
    }
    /// Only announce a task already known to the shell. Do not read the
    /// message body or the contents of any third-party notification.
    pub fn island_attention(&mut self, id: isize) {
        if !self.addons.island_on() || self.pref.focus || self.external == Some(id) {
            return;
        }
        let Some(t) = self.tasks.iter().find(|t| t.hwnd == id) else {
            return;
        };
        let i = &mut self.addons.island;
        if matches!(i.event,Some(Event::Attention(other,_)) if id==other) {
            return;
        }
        i.event = Some(Event::Attention(id, t.pid));
        i.until = Some(Instant::now() + Duration::from_secs(4));
        i.dirty = true;
    }
    pub fn record_clip(&mut self, text: String) {
        let Some(Pack::ClipboardIsland { limit, bytes, .. }) = self.addons.packs[CLIP] else {
            return;
        };
        if text.len() > bytes || text.trim().is_empty() || text.contains('\0') {
            return;
        }
        let island = &mut self.addons.island;
        if island.entries.first().is_some_and(|(_, s)| s == &text) {
            return;
        }
        island.entries.retain(|(_, s)| s != &text);
        island.serial = island.serial.wrapping_add(1);
        island.entries.insert(0, (island.serial, text));
        island.entries.truncate(limit);
        island.page = 0;
        island.dirty |= island.history;
    }
    pub fn island_command(&mut self, command: Command) {
        use Command::*;
        if !self.addons.island_on() || command != Toggle && !self.addons.on(CLIP) {
            return;
        }
        let i = &mut self.addons.island;
        i.dirty = true;
        i.close_at = Some(Instant::now() + Duration::from_secs(24));
        match command {
            Toggle => {
                if i.open {
                    i.close()
                } else {
                    i.open = true;
                    i.history = false;
                }
            }
            History => {
                i.open = true;
                i.page = 0;
                i.history = !i.history;
            }
            Clear => {
                i.entries.clear();
                i.page = 0;
            }
            Remove(id) => {
                i.entries.retain(|(k, _)| *k != id);
            }
            Copy(id) => {
                if let Some((_, text)) = i.entries.iter().find(|(k, _)| *k == id) {
                    self.effects.push(Effect::Copy(text.clone()));
                    i.close();
                    self.notify(self.t("Текст скопирован", "Text copied"), None);
                }
                return;
            }
            Prev => i.page = i.page.saturating_sub(1),
            Next => i.page += 1,
        }
        i.page = i.page.min(i.entries.len().saturating_sub(1) / PER_PAGE);
    }
    pub(super) fn tick_island(&mut self) {
        let Some(Pack::DynamicIsland { spring, .. }) = self.addons.packs[DYNAMIC] else {
            return;
        };
        let snap = Snapshot {
            ac: self.status.ac,
            battery: self.status.battery,
            online: self.status.online,
            level: self.status.audio.then(|| {
                if self.status.muted {
                    0
                } else {
                    (self.status.sound * 100.).round() as u8
                }
            }),
            song: self.track.item,
            playing: self.track.playing,
            available: self.track.available,
            minute: (self.time.h, self.time.m),
            toast: self.toast.as_ref().map(|v| v.until),
        };
        let clips = self.addons.on(CLIP);
        let i = &mut self.addons.island;
        if self.panel != Panel::Closed && i.open {
            i.close()
        }
        i.update(snap, self.pref.focus);
        let target = if i.history {
            let rows = (i.entries.len().saturating_sub(i.page * PER_PAGE)).clamp(2, PER_PAGE);
            pt(376., 95. + rows as f32 * 42.)
        } else if self.toast.is_some() {
            pt(365., 76.)
        } else if i.open {
            pt(360., 166.)
        } else if i.event.is_some() {
            pt(310., 56.)
        } else {
            let layout = self.pref.island_look.layout;
            let width = match (layout, self.track.available, clips) {
                (0, true, true) => 108.,
                (0, true, false) => 78.,
                (0, false, true) => 101.,
                (0, false, false) => 65.,
                (2, true, _) => 282.,
                (2, false, true) => 218.,
                (2, false, false) => 195.,
                (_, true, _) => 192.,
                (_, false, true) => 132.,
                _ => 110.,
            };
            pt(width, 29.)
        };
        let dt = i.last.elapsed().as_secs_f32().clamp(0.001, 0.035);
        i.last = Instant::now();
        i.moving = self.pref.motion && target.distance(i.size) > 0.55;
        if i.moving {
            let k = 1. - (-dt * spring).exp();
            i.size.x += (target.x - i.size.x) * k;
            i.size.y += (target.y - i.size.y) * k;
            i.dirty = true;
        } else if i.size != target {
            i.size = target;
            i.dirty = true;
        }
        if self.pref.motion && snap.playing && !i.open && i.wave.elapsed().as_millis() >= 60 {
            i.phase =
                (i.phase + i.wave.elapsed().as_secs_f32().min(0.1) * 9.) % std::f32::consts::TAU;
            i.wave = Instant::now();
            i.dirty = true;
        }
    }
}
