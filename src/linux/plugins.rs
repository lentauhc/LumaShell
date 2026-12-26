//! Optional Linux plugins are versioned, authenticated data packs. The shell
//! consumes the bytes it verified. No external executable or library is loaded
//! from the download directory.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    process::{Command, Stdio},
    thread::JoinHandle,
};
#[path = "clicks.rs"]
mod clicks;
#[path = "kwin.rs"]
mod kwin;
#[path = "tray.rs"]
mod tray;

const RELEASE: &str = "linux-v2.3.2";
const LIMIT: usize = 128 * 1024;
fn manifest(i: usize) -> Option<(&'static str, &'static str)> {
    include_str!("../../plugins/linux/sha256.txt")
        .lines()
        .nth(i)?
        .split_once("  ")
}
fn destination(i: usize) -> Option<PathBuf> {
    let file = manifest(i)?.1;
    let root = glib::user_data_dir();
    root.is_absolute()
        .then(|| root.join("luma-shell/plugins").join(RELEASE).join(file))
}
fn authentic(i: usize, bytes: &[u8]) -> bool {
    bytes.len() <= LIMIT
        && manifest(i)
            .is_some_and(|(expected, _)| format!("{:x}", Sha256::digest(bytes)) == expected)
}
fn checked(i: usize) -> Option<Vec<u8>> {
    let f = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(destination(i)?)
        .ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    f.take((LIMIT + 1) as u64).read_to_end(&mut bytes).ok()?;
    authentic(i, &bytes).then_some(bytes)
}
fn download(i: usize) -> Option<()> {
    let name = manifest(i)?.1;
    let url = format!("https://github.com/lentauhc/LumaShell/releases/download/{RELEASE}/{name}");
    let mut curl = Command::new("/usr/bin/curl")
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "8",
            "--max-time",
            "40",
            "--max-filesize",
            &LIMIT.to_string(),
            &url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut bytes = Vec::new();
    let read = curl
        .stdout
        .take()?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes);
    if read.is_err() || !curl.wait().ok()?.success() || !authentic(i, &bytes) {
        return None;
    }
    let path = destination(i)?;
    fs::create_dir_all(path.parent()?).ok()?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .ok()?;
    let result = f.write_all(&bytes).and_then(|_| f.sync_all());
    drop(f);
    if result.and_then(|_| fs::rename(&tmp, path)).is_err() {
        let _ = fs::remove_file(tmp);
        return None;
    }
    checked(i).map(|_| ())
}

struct Curves {
    samples: usize,
    values: Vec<f32>,
}
impl Curves {
    fn decode(i: usize, bytes: &[u8]) -> Option<Self> {
        let header = bytes.get(..9)?;
        let tracks = header[6] as usize;
        let samples = u16::from_le_bytes([header[7], header[8]]) as usize;
        if header[..5] != *b"LUMA\x01"
            || header[5] as usize != i
            || !(1..=4).contains(&i)
            || (tracks, samples) != [(3, 513), (4, 513), (5, 1025), (3, 1536)][i - 1]
            || bytes.len() != 9 + 4 * tracks * samples
        {
            return None;
        }
        let values: Vec<_> = bytes[9..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&v| f32::from_le_bytes(v))
            .collect();
        values
            .iter()
            .all(|v| v.abs() < 2.)
            .then_some(Self { samples, values })
    }
    fn sample(&self, kind: u32, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        let row = (kind as usize).min(self.values.len() / self.samples - 1) * self.samples;
        let idx = t * (self.samples - 1) as f32;
        let lo = (idx as usize).min(self.samples - 2);
        let frac = idx - lo as f32;
        self.values[row + lo] * (1. - frac) + self.values[row + lo + 1] * frac
    }
}
#[derive(Default)]
pub(crate) struct Plugins {
    installed: [bool; PLUGIN_COUNT],
    enabled: [bool; PLUGIN_COUNT],
    kwin: kwin::Jelly,
    jobs: [Option<JoinHandle<Option<()>>>; PLUGIN_COUNT],
    curves: [Option<Curves>; PLUGIN_COUNT],
    watcher: Option<tray::Watcher>,
    tray: Option<JoinHandle<Option<Vec<tray::Entry>>>>,
    entries: Vec<tray::Entry>,
    player: Option<clicks::Player>,
    pub buttons: Vec<(u64, String)>,
    pub page: f32,
    pub swipe: bool,
    target: usize,
    start: Option<(Instant, f32)>,
    pub zoom: Option<(usize, f32)>,
    hover_time: Option<Instant>,
    hover_display: usize,
}
impl Plugins {
    pub fn active(&self, i: usize) -> bool {
        self.enabled[i]
    }
    pub(super) fn local_jelly(&self) -> bool {
        self.active(3) && !self.kwin.active()
    }
    pub fn busy(&self, i: usize) -> bool {
        self.jobs[i].is_some()
    }
    pub fn installed(&self, i: usize) -> bool {
        self.installed[i]
    }
    pub fn tray_pending(&self) -> bool {
        self.tray.is_some()
    }
    pub fn reset_page(&mut self) {
        self.page = 0.;
        self.target = 0;
        self.swipe = false;
        self.start = None;
    }
    fn apply(&mut self, i: usize, bytes: Option<Vec<u8>>) {
        self.curves[i] = bytes.as_deref().and_then(|b| Curves::decode(i, b));
        self.enabled[i] = match i {
            0 => {
                self.tray = None;
                self.buttons.clear();
                self.entries.clear();
                self.watcher =
                    bytes.and_then(|b| tray::Watcher::start(std::str::from_utf8(&b).ok()?));
                self.watcher.is_some()
            }
            4 => {
                self.player = self.curves[i].take().and_then(clicks::Player::new);
                self.player.is_some()
            }
            _ => self.curves[i].is_some(),
        };
        if i == 1 {
            self.zoom = None;
            self.reset_page();
        }
    }
    pub fn play_button(&self, act: Act, level: u8) {
        if let Some(player) = &self.player {
            player.play(act, level);
        }
    }
    pub(super) fn sample(&self, i: usize, kind: u32, t: f32) -> f32 {
        self.curves[i]
            .as_ref()
            .map_or_else(|| t.clamp(0., 1.), |c| c.sample(kind, t))
    }
    fn curve(&self, kind: u32, t: f32) -> f32 {
        self.sample(1, kind, t)
    }
    fn rows(&mut self, start: usize, height: f32, en: bool) {
        let limit = ((height - 164.) / 29.).floor().clamp(3., 30.) as usize;
        self.buttons.clear();
        if start > 0 {
            self.buttons.push((
                u64::MAX - (start.saturating_sub(limit) as u64),
                tr(en, "‹ Назад", "‹ Previous").into(),
            ));
        }
        self.buttons.extend(
            self.entries
                .iter()
                .enumerate()
                .skip(start)
                .take(limit)
                .map(|(n, e)| (n as u64, e.label.clone())),
        );
        if start + limit < self.entries.len() {
            self.buttons.push((
                u64::MAX - (start + limit) as u64,
                tr(en, "Далее ›", "Next ›").into(),
            ));
        }
    }
}

impl State {
    pub fn init_plugins(&mut self) {
        for i in 0..PLUGIN_COUNT {
            let data = checked(i);
            self.plugins.installed[i] = data.is_some();
            if self.pref.plugins[i] && data.is_some() {
                self.plugins.apply(i, data);
            }
        }
    }
    pub fn plugin_action(&mut self, i: usize) {
        if i >= PLUGIN_COUNT || self.plugins.busy(i) || self.demo {
            return;
        }
        if !self.plugins.installed(i) {
            self.plugins.jobs[i] = std::thread::Builder::new()
                .name("luma-plugin-download".into())
                .spawn(move || download(i))
                .ok();
            return;
        }
        let enable = !self.plugins.active(i);
        let data = if enable { checked(i) } else { None };
        if enable && data.is_none() {
            self.plugins.installed[i] = false;
        }
        self.plugins.apply(i, data);
        self.pref.plugins[i] = self.plugins.active(i);
        if enable && !self.pref.plugins[i] {
            self.notify(
                self.t(
                    "Плагин или его системная зависимость недоступны",
                    "Plugin or system dependency unavailable",
                ),
                None,
            );
        }
        self.mark();
    }
    pub fn tray_action(&mut self, wanted: Option<u64>) {
        if self.demo || !self.plugins.active(0) || self.plugins.tray_pending() {
            return;
        }
        let en = self.en();
        if let Some(id) = wanted
            && id > u64::MAX / 2
        {
            self.plugins
                .rows((u64::MAX - id) as usize, self.screen.h, en);
            self.panel = Panel::Menu(Menu::Tray);
            self.nav = None;
            return;
        }
        let request = if let Some(id) = wanted {
            let Some(entry) = self.plugins.entries.get(id as usize) else {
                return;
            };
            entry.action.clone()
        } else {
            tray::Action::List
        };
        if request.opens_menu() {
            self.panel = Panel::Menu(Menu::Tray);
            self.nav = None;
            self.plugins.buttons.clear();
        }
        let m = self
            .layout
            .monitors
            .get(self.layout.display)
            .copied()
            .unwrap_or_default();
        let x = m.left + (self.anchor.cx() * self.scale) as i32;
        let y = m.top + (40. * self.scale) as i32;
        self.plugins.tray = std::thread::Builder::new()
            .name("luma-tray".into())
            .spawn(move || request.perform(en, x, y))
            .ok();
    }
    pub fn poll_plugins(&mut self) -> bool {
        self.plugins
            .kwin
            .set(self.shell && !self.demo && self.pref.motion && self.plugins.active(3));
        let mut changed = false;
        for i in 0..PLUGIN_COUNT {
            let job = &mut self.plugins.jobs[i];
            if job.as_ref().is_some_and(|j| j.is_finished()) {
                let ok = job.take().and_then(|j| j.join().ok()).flatten().is_some();
                self.plugins.installed[i] = ok;
                if !ok {
                    self.notify(self.t("Не удалось скачать или проверить плагин. Проверьте подключение и curl.","Could not download or verify plugin. Check connectivity and curl."),None);
                }
                changed = true;
            }
        }
        if self.plugins.tray.as_ref().is_some_and(|j| j.is_finished()) {
            if let Some(list) = self
                .plugins
                .tray
                .take()
                .and_then(|j| j.join().ok())
                .flatten()
            {
                self.plugins.entries = list;
                self.plugins.rows(0, self.screen.h, self.en());
            } else {
                self.notify(
                    self.t("Системный трей недоступен", "Tray unavailable"),
                    None,
                );
            }
            changed = true;
        }
        changed
    }
}
include!("../animations.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_have_independent_hashes_and_strict_lengths() {
        for i in 0..PLUGIN_COUNT {
            let (digest, name) = manifest(i).unwrap();
            assert_eq!(digest.len(), 64);
            assert!(name.starts_with("Luma") && name.ends_with(".luma"));
            for j in 0..i {
                let other = manifest(j).unwrap();
                assert_ne!(digest, other.0);
                assert_ne!(name, other.1);
            }
            assert!(!authentic(i, b""));
            assert!(Curves::decode(i, b"LUMA\x01").is_none());
        }
        let xml = include_str!("../../plugins/linux/Tray.xml").replace('\r', "");
        assert!(authentic(0, xml.as_bytes()));
        assert!(!authentic(1, xml.as_bytes()));
        assert!(
            gio::DBusNodeInfo::for_xml(&xml)
                .unwrap()
                .lookup_interface("org.kde.StatusNotifierWatcher")
                .is_some()
        );
    }

    #[test]
    fn malformed_curves_and_nan_are_rejected() {
        let mut pack = b"LUMA\x01\x01\x03\x01\x02".to_vec();
        pack.resize(9 + 3 * 513 * 4, 0);
        pack[9..13].copy_from_slice(&1f32.to_le_bytes());
        let c = Curves::decode(1, &pack).unwrap();
        assert_eq!(c.sample(0, -1.), 1.);
        assert_eq!(c.sample(0, 1. / 1024.), 0.5);
        assert_eq!(c.sample(0, 1.), 0.);
        assert_eq!(c.sample(9, 3.), 0.);
        assert!(Curves::decode(2, &pack).is_none());
        assert!(Curves::decode(1, &pack[1..]).is_none());
        pack[9..13].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Curves::decode(1, &pack).is_none());
    }

    #[test]
    #[ignore = "Run with LUMA_PACK_DIR pointing to the generated Linux plugin release directory"]
    fn linux_release_packs() {
        let dir = PathBuf::from(std::env::var_os("LUMA_PACK_DIR").unwrap());
        for i in 0..PLUGIN_COUNT {
            let mut data = std::fs::read(dir.join(manifest(i).unwrap().1)).unwrap();
            assert!(authentic(i, &data));
            if i != 0 {
                let c = Curves::decode(i, &data).unwrap();
                match i {
                    1 | 2 => {
                        assert_eq!(c.sample(0, 1.), 1.);
                        assert!(c.sample(0, 0.5) > 0.8);
                        assert!(c.sample(0, 0.).abs() < 1e-6);
                    }
                    3 => {
                        assert_eq!(c.sample(2, 0.), 1.);
                        assert!(c.sample(2, 0.15) < 0.);
                        assert!(c.sample(4, 1.).abs() < 0.001);
                    }
                    _ => {
                        for row in c.values.chunks_exact(c.samples) {
                            assert_eq!(row[0], 0.);
                            assert_eq!(row[c.samples - 1], 0.);
                            assert!(row.iter().any(|v| v.abs() > 0.3));
                        }
                    }
                }
            }
            data[1] ^= 1;
            assert!(!authentic(i, &data));
        }
    }
}
