//! Small immutable snapshots cross from the media thread to the UI. No
//! player handles, paths or artwork are written to the profile.
use crate::assets::Pixels;
use std::{sync::Arc, time::Instant};

pub const MAX_COVER: u64 = 6 * 1024 * 1024;
pub const SIDE: u32 = 256;
pub const MUSIC_WIDGET: usize = 4;
pub const STYLES: [(&str, &str, f32, f32); 8] = [
    ("Стекло", "Glass", 348., 164.),
    ("Капсула", "Capsule", 342., 82.),
    ("Студия", "Studio", 348., 164.),
    ("Альбом", "Album", 390., 202.),
    ("Мини", "Mini", 244., 62.),
    ("Винил", "Vinyl", 340., 138.),
    ("Сияние", "Glow", 208., 208.),
    ("Бумага", "Paper", 320., 116.),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Read,
    Prev,
    Toggle,
    Next,
    Seek { item: u64, seconds: u64 },
}

#[derive(Clone)]
pub struct Cover(pub Arc<Pixels>);
impl PartialEq for Cover {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Cover {}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub available: bool,
    pub can_toggle: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub item: u64,
    pub elapsed: u64,
    pub duration: u64,
    pub seekable: bool,
    pub cover: Option<Cover>,
}
impl Track {
    pub fn supports(&self, action: Transport) -> bool {
        self.available
            && match action {
                Transport::Read => true,
                Transport::Prev => self.can_previous,
                Transport::Next => self.can_next,
                Transport::Toggle => self.can_toggle,
                Transport::Seek { item, .. } => self.seekable && item == self.item,
            }
    }
    pub fn identify(&mut self, player: &str, media: &str) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        (player, media, &self.title, &self.artist).hash(&mut hash);
        self.item = hash.finish();
        self.title = clean(&self.title);
        self.artist = clean(&self.artist);
    }
    pub fn timeline(&mut self, pos: i64, end: i64, units: i64, seekable: bool) {
        self.duration = (end.max(0) / units) as u64;
        self.elapsed = (pos.max(0) / units) as u64;
        if self.duration != 0 {
            self.elapsed = self.elapsed.min(self.duration);
        }
        self.seekable = seekable && self.duration > 0;
    }
    pub fn target(&self, item: u64, seconds: u64) -> Option<i64> {
        (self.seekable && self.item == item).then_some(seconds.min(self.duration) as i64)
    }
}
fn clean(s: &str) -> String {
    s.chars()
        .take(512)
        .map(|v| if v.is_control() { ' ' } else { v })
        .collect::<String>()
        .trim()
        .into()
}

#[derive(Default)]
pub struct Covers {
    last: Option<(u64, Instant, Option<Cover>)>,
}
impl Covers {
    pub fn get(&mut self, item: u64, decode: impl FnOnce() -> Option<Pixels>) -> Option<Cover> {
        if let Some((key, time, ref art)) = self.last
            && key == item
            && (art.is_some() || time.elapsed().as_secs() < 12)
        {
            return art.clone();
        }
        let art = decode().map(|p| Cover(Arc::new(p)));
        self.last = Some((item, Instant::now(), art.clone()));
        art
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_cover_and_safe_seeking() {
        let mut t = Track {
            title: "Test\nline".into(),
            ..Track::default()
        };
        t.identify("app", "album");
        assert_eq!(t.title, "Test line");
        t.timeline(120_000_000, 90_000_000, 1_000_000, true);
        assert_eq!(t.elapsed, 90);
        assert_eq!(t.target(t.item, 120), Some(90));
        assert_eq!(t.target(t.item.wrapping_add(1), 1), None);
        t.timeline(-10, 0, 1_000_000, true);
        assert_eq!(t.target(t.item, 1), None);
        assert_eq!(t.elapsed, 0);
        let mut cache = Covers::default();
        let start = cache.get(42, || Some(Pixels::generate(8, 8, |_, _| [255; 4])));
        assert!(cache.get(42, || panic!()) == start);
        assert!(cache.get(43, || None).is_none());
    }
}
