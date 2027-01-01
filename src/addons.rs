//! Optional, data-only desktop plugins. Only switches, looks, city and
//! placement are serialized. Clipboard history and sensor data live in RAM.
use crate::{geom::*, model::*};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
mod island;
pub mod physics;
pub mod sprites;
pub mod weather;
pub use island::{Command, Event as IslandEvent, Island, PER_PAGE};
pub const DYNAMIC: usize = 0;
pub const CLIP: usize = 1;
pub const WEATHER: usize = 2;
pub const LIGHT: usize = 3;
pub const GRAVITY: usize = 4;
pub const WEATHER_WIDGET: usize = 5;
pub const FILES: [&str; 5] = [
    "DynamicIsland.luma",
    "ClipboardIsland.luma",
    "WeatherDesktop.luma",
    "CursorCompanion.luma",
    "GravityMode.luma",
];

#[derive(serde::Deserialize, Clone, Copy)]
#[serde(tag = "plugin", deny_unknown_fields)]
pub enum Pack {
    DynamicIsland {
        spring: f32,
        accent: u32,
        bars: [f32; 7],
    },
    ClipboardIsland {
        limit: usize,
        bytes: usize,
        accent: u32,
    },
    WeatherDesktop {
        minutes: u64,
        sky: [[u32; 2]; 4],
    },
    CursorCompanion {
        hue: u32,
        halo: u32,
        follow: f32,
        tail: [f32; 6],
    },
    GravityMode {
        acceleration: f32,
        restitution: f32,
        friction: f32,
    },
}
fn directory() -> PathBuf {
    #[cfg(windows)]
    let root = crate::data::Prefs::path().with_file_name("plugins");
    #[cfg(target_os = "linux")]
    let root = glib::user_data_dir().join("luma-shell/plugins");
    root.join("desktop-v1")
}
fn read(dir: &Path, i: usize) -> Option<(Pack, Vec<u8>)> {
    use std::io::Read;
    let name = *FILES.get(i)?;
    let path = dir.join(name);
    if !path.is_absolute() || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let hash = include_str!("../plugins/desktop/sha256.txt")
        .lines()
        .filter_map(|x| x.split_once("  "))
        .find(|(_, f)| *f == name)?
        .0;
    let mut data = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(4097)
        .read_to_end(&mut data)
        .ok()?;
    #[cfg(windows)]
    let valid = crate::host::session::plugins::glass_digest(&data, hash);
    #[cfg(target_os = "linux")]
    let valid = {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(&data)) == hash
    };
    if !valid {
        return None;
    }
    Some((serde_json::from_slice(&data).ok()?, data))
}
fn locate(i: usize, downloads: Option<&PathBuf>) -> Option<(Pack, Vec<u8>)> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    read(&directory(), i)
        .or_else(|| read(&dir.join("Plugins"), i))
        .or_else(|| read(dir, i))
        .or_else(|| read(&dir.parent()?.join("share/luma-shell/plugins"), i))
        .or_else(|| read(downloads?, i))
        .or_else(|| {
            #[cfg(any(debug_assertions, test))]
            {
                read(
                    &Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/desktop"),
                    i,
                )
            }
            #[cfg(not(any(debug_assertions, test)))]
            {
                None
            }
        })
}
fn install(i: usize, data: &[u8]) -> std::io::Result<()> {
    use std::{fs, io::Write};
    let dir = directory();
    if read(&dir, i).is_some() {
        return Ok(());
    }
    if !dir.is_absolute() {
        return Err(std::io::Error::other("invalid profile"));
    }
    fs::create_dir_all(&dir)?;
    let dest = dir.join(FILES[i]);
    let temp = dest.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, dest));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[derive(Default)]
pub struct Addons {
    pub packs: [Option<Pack>; 5],
    pub city: String,
    pub weather: weather::Forecast,
    pub island: Island,
    pub sprites: sprites::Sprites,
    pub gravity: physics::World,
    pub drop_all: bool,
    pub frame: bool,
}
impl Addons {
    pub fn on(&self, i: usize) -> bool {
        self.packs.get(i).is_some_and(Option::is_some)
    }
    pub fn island_on(&self) -> bool {
        self.on(DYNAMIC)
    }
}
impl State {
    pub fn init_addons(&mut self) {
        self.addons.city = self.pref.weather_city.chars().take(90).collect();
        for i in 0..FILES.len() {
            if self.pref.addons[i] && (i != CLIP || self.addons.island_on()) {
                self.addons.packs[i] = locate(i, self.folders.get(3)).map(|(p, _)| p);
            }
        }
    }
    fn enable_pack(&mut self, i: usize) -> bool {
        let Some((pack, data)) = locate(i, self.folders.get(3)) else {
            self.notify(
                format!(
                    "{} · {}",
                    FILES[i],
                    self.t(
                        "Положите файл в Загрузки или Plugins рядом с Luma.",
                        "Place the file in Downloads or Plugins beside Luma."
                    )
                ),
                None,
            );
            return false;
        };
        if !self.demo && !cfg!(test) && install(i, &data).is_err() {
            self.notify(
                self.t("Не удалось установить плагин", "Could not install plugin"),
                None,
            );
            return false;
        }
        self.addons.packs[i] = Some(pack);
        self.pref.addons[i] = true;
        self.mark();
        true
    }
    pub fn toggle_addon(&mut self, i: usize) {
        if i >= FILES.len() {
            return;
        }
        if self.addons.on(i) {
            self.addons.packs[i] = None;
            self.pref.addons[i] = false;
            match i {
                DYNAMIC => {
                    self.pref.addons[CLIP] = false;
                    self.addons.packs[CLIP] = None;
                    self.addons.island = Island::default();
                }
                CLIP => self.addons.island.forget(),
                WEATHER => self.addons.weather = Default::default(),
                GRAVITY => {
                    self.addons.gravity = Default::default();
                    self.addons.drop_all = false;
                }
                _ => {}
            }
        } else {
            if i == CLIP && !self.addons.island_on() && !self.enable_pack(DYNAMIC) {
                return;
            }
            if !self.enable_pack(i) {
                return;
            }
            if i == DYNAMIC || i == CLIP {
                self.effects.push(Effect::Job(crate::files::Job::Media(
                    crate::media::Transport::Read,
                )));
            }
        }
        self.mark();
        self.effects.push(Effect::DesktopChanged);
    }
    pub fn animate_addons(&mut self, pointer: Option<(usize, Point, f32)>, visible: bool) -> bool {
        let a = &mut self.addons;
        let moving = visible && a.on(LIGHT) && pointer.is_some();
        a.frame = moving || a.island.moving;
        if !moving {
            a.sprites.cursor = None;
            return false;
        }
        a.sprites.step(a.packs[LIGHT], pointer)
    }
    pub fn tick_addons(&mut self) -> bool {
        let mut weather_change = false;
        if !self.demo
            && let Some(Pack::WeatherDesktop { minutes, .. }) = self.addons.packs[WEATHER]
        {
            weather_change = self
                .addons
                .weather
                .tick(&self.pref.weather_city, self.en(), minutes);
        }
        self.tick_island();
        weather_change
    }
}
