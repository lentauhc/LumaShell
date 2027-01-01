//! Optional, independently built plugins. The shell pins the exact hash of each
//! artifact; never load a plugin by searching PATH or the working directory.
use super::*;
use std::{
    fs,
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    process::Command,
    thread::JoinHandle,
};
use windows::{
    Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    core::s,
};

mod audio;
pub(crate) fn glass_digest(bytes: &[u8], expected: &str) -> bool {
    updates::matches_sha256(bytes, expected)
}
const NAMES: [&str; PLUGIN_COUNT] = [
    "LumaTray.exe",
    "LumaAnimations.dll",
    "LumaWindows.dll",
    "LumaJelly.dll",
    "LumaClicks.dll",
];
fn tag(i: usize) -> &'static str {
    match i {
        0 => "v2.5.0",
        1 => "v2.2.0",
        _ => "v2.3.0",
    }
}
const LIMIT: usize = 4 * 1024 * 1024;
fn digest(i: usize) -> &'static str {
    include_str!("../../../plugins/sha256.txt")
        .lines()
        .nth(i)
        .unwrap_or("")
}
fn path(i: usize) -> PathBuf {
    if (cfg!(test) || TESTING.get())
        && let Some(dir) = std::env::var_os("LUMA_TEST_PLUGIN_DIR")
    {
        return PathBuf::from(dir).join(NAMES[i]);
    }
    Prefs::path()
        .with_file_name("plugins")
        .join(tag(i))
        .join(NAMES[i])
}
fn checked(i: usize) -> Option<fs::File> {
    let p = path(i);
    if !p.is_absolute() {
        return None;
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(p)
        .ok()?;
    if file.metadata().ok()?.len() > LIMIT as u64 {
        return None;
    }
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).ok()?;
    updates::matches_digest(&bytes, digest(i)).then_some(file)
}
fn local_tray(downloads: Option<&PathBuf>) -> Option<Vec<u8>> {
    if cfg!(test) || TESTING.get() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    read_tray_from(exe.parent()?, downloads)
}
fn read_tray_from(folder: &std::path::Path, downloads: Option<&PathBuf>) -> Option<Vec<u8>> {
    [folder.join("Plugins"), folder.to_owned()]
        .iter()
        .chain(downloads)
        .find_map(|dir| {
            let p = dir.join(NAMES[0]);
            if !p.is_absolute() || !p.symlink_metadata().ok()?.is_file() {
                return None;
            }
            let mut bytes = Vec::new();
            fs::File::open(p)
                .ok()?
                .take(LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            updates::matches_digest(&bytes, digest(0)).then_some(bytes)
        })
}
fn fetch(i: usize) -> Option<()> {
    let url = format!(
        "/lentauhc/LumaShell/releases/download/{}/{}",
        if i == 0 { "v2.5.1" } else { tag(i) },
        NAMES[i]
    );
    let bytes = updates::get("github.com", &url, LIMIT)?;
    save_plugin(i, &bytes)
}
fn save_plugin(i: usize, bytes: &[u8]) -> Option<()> {
    if !updates::matches_digest(bytes, digest(i)) {
        return None;
    }
    let p = path(i);
    if !p.is_absolute() {
        return None;
    }
    fs::create_dir_all(p.parent()?).ok()?;
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).ok()?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if result.and_then(|_| fs::rename(&tmp, &p)).is_err() {
        let _ = fs::remove_file(tmp);
        return None;
    }
    checked(i).map(|_| ())
}
type Curve = unsafe extern "C" fn(u32, f32) -> f32;
struct EffectLib(HMODULE, Curve);
impl Drop for EffectLib {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}
impl EffectLib {
    fn load(i: usize) -> Option<Self> {
        let _guard = checked(i)?;
        unsafe {
            let h = LoadLibraryExW(
                &HSTRING::from(path(i).as_os_str()),
                None,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
            .ok()?;
            let Some(addr) = GetProcAddress(h, s!("luma_curve_v1")) else {
                let _ = FreeLibrary(h);
                return None;
            };
            Some(Self(
                h,
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Curve>(addr),
            ))
        }
    }
}
type Buttons = Vec<(u64, String)>;
enum TrayReply {
    Native,
    Buttons(Buttons),
    Empty,
}

fn tray_request(wanted: Option<u64>, x: i32, y: i32) -> Option<TrayReply> {
    // UI Automation can block in an external provider. Isolate it from Luma
    // and bound the lifetime of this one helper, even if Explorer restarts.
    use std::process::Stdio;
    let _guard = checked(0)?;
    let mut cmd = Command::new(path(0));
    cmd.creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(id) = wanted {
        std::thread::sleep(Duration::from_millis(80));
        cmd.arg(id.to_string());
    } else if cfg!(test) {
        cmd.arg("--list");
    } else {
        cmd.arg("--open").arg(x.to_string()).arg(y.to_string());
    }
    let mut child = cmd.spawn().ok()?;
    let pipe = child.stdout.take()?;
    let reader = std::thread::Builder::new()
        .spawn(move || {
            let mut bytes = Vec::new();
            pipe.take(128 * 1024).read_to_end(&mut bytes).ok()?;
            String::from_utf8(bytes).ok()
        })
        .ok();
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                break;
            }
            Ok(None) if start.elapsed() < Duration::from_secs(4) && reader.is_some() => {
                std::thread::sleep(Duration::from_millis(18))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = reader?.join().ok()??;
    if wanted.is_some() || output.lines().any(|v| v == "overflow") {
        return Some(TrayReply::Native);
    }
    let buttons: Buttons = output
        .lines()
        .filter_map(|line| {
            let (id, label) = line.split_once('\t')?;
            if label.trim().is_empty() {
                return None;
            }
            Some((id.parse().ok()?, label.chars().take(65).collect()))
        })
        .collect();
    Some(if buttons.is_empty() {
        TrayReply::Empty
    } else {
        TrayReply::Buttons(buttons)
    })
}
#[derive(Default)]
pub(crate) struct Plugins {
    installed: [bool; PLUGIN_COUNT],
    enabled: [bool; PLUGIN_COUNT],
    jobs: [Option<JoinHandle<Option<()>>>; PLUGIN_COUNT],
    tray: Option<JoinHandle<Option<TrayReply>>>,
    pub buttons: Buttons,
    libs: [Option<EffectLib>; PLUGIN_COUNT],
    player: Option<audio::Player>,
    pub page: f32,
    pub swipe: bool,
    target: usize,
    start: Option<(Instant, f32)>,
    pub zoom: Option<(usize, f32)>,
    hover_time: Option<Instant>,
    hover_display: usize,
}
impl Plugins {
    // The movement thread owns its own library reference. Disabling the
    // plugin in Settings cannot unload code still running on that thread.
    pub(super) fn for_jelly() -> Option<Self> {
        let mut p = Self::default();
        p.apply(3, true);
        p.active(3).then_some(p)
    }
    pub fn busy(&self, i: usize) -> bool {
        self.jobs[i].is_some()
    }
    pub fn active(&self, i: usize) -> bool {
        self.enabled[i]
    }
    pub fn installed(&self, i: usize) -> bool {
        self.installed[i]
    }
    pub fn tray_pending(&self) -> bool {
        self.tray.is_some()
    }
    fn apply(&mut self, i: usize, enabled: bool) {
        if i == 0 {
            self.enabled[i] = enabled && checked(i).is_some();
            return;
        }
        self.libs[i] = if enabled { EffectLib::load(i) } else { None };
        self.enabled[i] = self.libs[i].is_some();
        if i == 1 {
            self.zoom = None;
            self.reset_page();
        } else if i == 4 {
            self.player = self.libs[i].as_ref().and_then(audio::Player::start);
            self.enabled[i] = self.player.is_some();
            // The mixer owns its waveforms. No DLL code runs on its worker.
            self.libs[i] = None;
        }
    }
    pub fn play_button(&self, act: Act, level: u8) {
        if !TESTING.get()
            && !cfg!(test)
            && let Some(player) = &self.player
        {
            player.play(act, level);
        }
    }
    pub(super) fn sample(&self, i: usize, kind: u32, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        self.libs[i]
            .as_ref()
            .map_or(t, |l| unsafe { (l.1)(kind, t) })
    }
    pub fn reset_page(&mut self) {
        self.page = 0.;
        self.target = 0;
        self.swipe = false;
        self.start = None;
    }
    fn curve(&self, kind: u32, t: f32) -> f32 {
        self.sample(1, kind, t)
    }
}
impl State {
    pub fn init_plugins(&mut self) {
        for i in 0..PLUGIN_COUNT {
            self.plugins.installed[i] = checked(i).is_some()
                || (i == 0
                    && local_tray(self.folders.get(3))
                        .and_then(|bytes| save_plugin(0, &bytes))
                        .is_some());
            self.plugins
                .apply(i, self.pref.plugins[i] && self.plugins.installed[i]);
        }
    }
    pub fn plugin_action(&mut self, i: usize) {
        if i >= PLUGIN_COUNT || TESTING.get() || self.plugins.busy(i) {
            return;
        }
        if i == 0
            && !self.plugins.installed(0)
            && local_tray(self.folders.get(3))
                .and_then(|bytes| save_plugin(0, &bytes))
                .is_some()
        {
            self.plugins.installed[0] = true;
        }
        if !self.plugins.installed(i) {
            self.plugins.jobs[i] = std::thread::Builder::new().spawn(move || fetch(i)).ok();
        } else {
            let enable = !self.plugins.active(i);
            self.plugins.apply(i, enable);
            self.pref.plugins[i] = self.plugins.active(i);
            if enable && !self.pref.plugins[i] {
                self.plugins.installed[i] = false;
                self.notify(
                    self.t("Не удалось загрузить плагин", "Cannot load plugin"),
                    None,
                );
            }
            self.mark();
        }
    }
    pub fn tray_action(&mut self, wanted: Option<u64>) {
        if !self.plugins.active(0) || self.plugins.tray_pending() || TESTING.get() {
            return;
        }
        let m = self
            .layout
            .monitors
            .get(self.layout.display)
            .copied()
            .unwrap_or_default();
        let (x, y) = (
            m.left + (self.anchor.cx() * self.scale) as i32,
            m.top + (40. * self.scale) as i32,
        );
        if wanted.is_none() {
            self.plugins.buttons.clear();
        }
        self.plugins.tray = std::thread::Builder::new()
            .name("luma-tray".into())
            .spawn(move || tray_request(wanted, x, y))
            .ok();
    }
    pub fn poll_plugins(&mut self) -> bool {
        let mut changed = false;
        for i in 0..PLUGIN_COUNT {
            if self.plugins.jobs[i]
                .as_ref()
                .is_some_and(|j| j.is_finished())
            {
                let ok = self.plugins.jobs[i]
                    .take()
                    .and_then(|j| j.join().ok())
                    .flatten()
                    .is_some();
                self.plugins.installed[i] = ok;
                if !ok {
                    self.notify(
                        self.t(
                            "Не удалось скачать или проверить плагин",
                            "Plugin download or verification failed",
                        ),
                        None,
                    );
                }
                changed = true;
            }
        }
        if self.plugins.tray.as_ref().is_some_and(|j| j.is_finished()) {
            let response = self
                .plugins
                .tray
                .take()
                .and_then(|j| j.join().ok())
                .flatten();
            if self.plugins.active(0) && self.panel == Panel::Closed {
                match response {
                    Some(TrayReply::Native) => {}
                    Some(TrayReply::Buttons(buttons)) => {
                        self.plugins.buttons = buttons;
                        self.panel = Panel::Menu(Menu::Tray);
                        self.panel_since = Instant::now();
                    }
                    Some(TrayReply::Empty) => self.notify(
                        self.t("В трее нет скрытых значков", "No hidden tray icons"),
                        None,
                    ),
                    None => self.notify(
                        self.t("Трей Windows недоступен", "Windows tray unavailable"),
                        None,
                    ),
                }
            }
            changed = true;
        }
        changed
    }
}
include!("../../animations.rs");
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_optional_plugins() {
        let p: Prefs =
            serde_json::from_str(r#"{"plugins":[true,false],"english":true,"scale":1.3}"#).unwrap();
        assert_eq!(p.plugins, [true, false, false, false, false]);
        assert!(p.english && p.scale == 1.3);
        let new: Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(new.plugins, p.plugins);
        assert_eq!(new.jelly_strength, 1);
        assert_eq!(new.click_level, 1);
    }
    #[test]
    fn separate_optional_features() {
        let mut s = crate::showcase::fixture();
        assert!(!s.fx(0) && !s.plugins.active(0));
        s.plugins.enabled[1] = true;
        s.pref.motion = true;
        s.search.capacity = 3;
        s.show_panel(Panel::Launchpad, Rect::default());
        s.swipe_grid(-230., false);
        assert!(s.plugins.page > 0. && s.plugins.page < 1.);
        s.swipe_grid(-230., true);
        assert_eq!(s.search.page, 1);
        s.swipe_grid(180., true);
        assert_eq!(s.search.page, 0);
        s.swipe_grid(180., true);
        assert_eq!(s.search.page, 0);
        s.hover = Act::File(FilesCmd::Desk(2));
        assert!(s.animate_icon());
        assert!(s.icon_zoom(2) > 1.);
        assert_eq!(s.icon_zoom(1), 1.);
        s.dispatch(Act::Toggle(Toggle::Fx(1)), Rect::default());
        assert!(!s.animate_icon() && s.fx(0));
    }
    #[test]
    #[ignore = "requires release plugin artifacts in LUMA_TEST_PLUGIN_DIR"]
    fn compiled_plugins() {
        let dir = PathBuf::from(std::env::var_os("LUMA_TEST_PLUGIN_DIR").unwrap());
        assert!(read_tray_from(&dir, None).is_some());
        assert!(read_tray_from(&dir.join("no-user-files"), Some(&dir)).is_some());
        assert!(read_tray_from(&dir.join("no-user-files"), None).is_none());
        let mut s = crate::showcase::fixture();
        s.pref.plugins = [false; PLUGIN_COUNT];
        s.init_plugins();
        for i in 0..PLUGIN_COUNT {
            assert!(s.plugins.installed(i) && !s.plugins.active(i));
            s.plugin_action(i);
            assert!(s.plugins.active(i));
        }
        assert!((s.plugins.curve(0, 0.5) - 0.9375).abs() < 0.001);
        assert!((s.plugins.sample(2, 0, 0.7) - 1.).abs() < 0.07);
        assert!(s.plugins.sample(3, 3, 0.15) < 0.);
        audio::test_waveforms(&EffectLib::load(4).unwrap());
        // Reading the provider must never open the user's flyout in a test.
        assert!(tray_request(None, 0, 0).is_some());
        s.dispatch(Act::Panel(Panel::Menu(Menu::Tray)), Rect::default());
        assert_eq!(s.panel, Panel::Closed);
        while s.plugins.tray_pending() {
            std::thread::sleep(Duration::from_millis(20));
            s.poll_plugins();
        }
        for i in 0..PLUGIN_COUNT {
            s.plugin_action(i);
            assert!(!s.plugins.active(i));
        }
    }
    #[test]
    #[ignore = "requires published release assets and an empty test directory"]
    fn public_plugin_downloads() {
        let dir = PathBuf::from(std::env::var_os("LUMA_TEST_PLUGIN_DIR").unwrap());
        assert!(dir.is_absolute() && dir.read_dir().unwrap().next().is_none());
        for i in 0..PLUGIN_COUNT {
            assert!(fetch(i).is_some());
        }
        compiled_plugins();
    }
}
