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
const NAMES: [&str; PLUGIN_COUNT] = [
    "LumaTray.exe",
    "LumaAnimations.dll",
    "LumaWindows.dll",
    "LumaJelly.dll",
    "LumaClicks.dll",
];
fn tag(i: usize) -> &'static str {
    if i < 2 { "v2.2.0" } else { "v2.3.0" }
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
fn fetch(i: usize) -> Option<()> {
    let url = format!(
        "/lentauhc/LumaShell/releases/download/{}/{}",
        tag(i),
        NAMES[i]
    );
    let bytes = updates::get("github.com", &url, LIMIT)?;
    if !updates::matches_digest(&bytes, digest(i)) {
        return None;
    }
    let p = path(i);
    if !p.is_absolute() {
        return None;
    }
    fs::create_dir_all(p.parent()?).ok()?;
    let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).ok()?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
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
#[derive(Default)]
pub(crate) struct Plugins {
    installed: [bool; PLUGIN_COUNT],
    enabled: [bool; PLUGIN_COUNT],
    jobs: [Option<JoinHandle<Option<()>>>; PLUGIN_COUNT],
    tray: Option<JoinHandle<Option<Buttons>>>,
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
            self.plugins.installed[i] = checked(i).is_some();
            self.plugins
                .apply(i, self.pref.plugins[i] && self.plugins.installed[i]);
        }
    }
    pub fn plugin_action(&mut self, i: usize) {
        if i >= PLUGIN_COUNT || TESTING.get() || self.plugins.busy(i) {
            return;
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
            .spawn(move || {
                let _guard = checked(0)?;
                let mut cmd = Command::new(path(0));
                cmd.creation_flags(0x08000000);
                if let Some(id) = wanted {
                    // Allow the launch overlay to close before invoking Explorer.
                    std::thread::sleep(Duration::from_millis(100));
                    cmd.arg(id.to_string())
                        .arg(x.to_string())
                        .arg(y.to_string());
                }
                let out = cmd.output().ok()?;
                if !out.status.success() {
                    return None;
                }
                Some(
                    String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .filter_map(|line| {
                            let (id, label) = line.split_once('\t')?;
                            Some((id.parse().ok()?, label.chars().take(65).collect()))
                        })
                        .collect(),
                )
            })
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
            if let Some(buttons) = self
                .plugins
                .tray
                .take()
                .and_then(|j| j.join().ok())
                .flatten()
            {
                self.plugins.buttons = buttons;
            } else {
                self.notify(
                    self.t("Трей Windows недоступен", "Windows tray unavailable"),
                    None,
                );
            }
            changed = true;
        }
        changed
    }
    pub fn fx(&self, i: usize) -> bool {
        self.plugins.active(1) && self.pref.motion && self.pref.fx[i]
    }
    pub(super) fn duration(&self) -> f32 {
        [0.46, 0.30, 0.18][self.pref.speed.min(2) as usize]
    }
    pub fn entry_scale(&self) -> f32 {
        if !self.fx(2) || self.demo {
            return 1.;
        }
        0.86 + 0.14
            * self.plugins.curve(
                1,
                self.panel_since.elapsed().as_secs_f32() / self.duration(),
            )
    }
    pub fn animate_grid(&mut self) -> bool {
        let duration = self.duration();
        let entry = self.fx(2) && self.panel_since.elapsed().as_secs_f32() < duration;
        if !self.fx(0) {
            self.plugins.page = self.search.page as f32;
            return entry;
        }
        let p = &mut self.plugins;
        if p.swipe {
            return entry;
        }
        if p.target != self.search.page {
            p.start = Some((Instant::now(), p.page));
            p.target = self.search.page;
        }
        if let Some((at, from)) = p.start {
            let t = at.elapsed().as_secs_f32() / duration;
            p.page = from + (p.target as f32 - from) * p.curve(0, t);
            if t >= 1. {
                p.page = p.target as f32;
                p.start = None;
            }
        }
        entry || p.start.is_some()
    }
    pub fn swipe_grid(&mut self, dx: f32, finish: bool) {
        let max = self.apps().len().saturating_sub(1) / self.search.capacity.max(1);
        let p = &mut self.plugins;
        if finish {
            let step = if dx.abs() >= (self.screen.w * 0.06).clamp(36., 110.) {
                -dx.signum() as isize
            } else {
                0
            };
            self.search.page = self.search.page.saturating_add_signed(step).min(max);
            self.search.sel = self.search.page * self.search.capacity;
            p.target = self.search.page;
            p.start = Some((Instant::now(), p.page));
            p.swipe = false;
            self.last_click = None;
        } else {
            p.swipe = true;
            p.start = None;
            p.page = (self.search.page as f32 - dx / self.screen.w.max(1.)).clamp(0., max as f32);
        }
    }
    pub fn animate_icon(&mut self) -> bool {
        if !self.fx(1) {
            self.plugins.zoom = None;
            return false;
        }
        if matches!(self.hover, Act::File(FilesCmd::Desk(_))) {
            self.plugins.hover_display = self.layout.display;
        } else if self.plugins.hover_display != self.layout.display {
            return false;
        }
        let dt = self
            .plugins
            .hover_time
            .replace(Instant::now())
            .map_or(0.016, |t| t.elapsed().as_secs_f32().clamp(0.001, 0.032));
        let delta = dt / (self.duration() * 0.68);
        let p = &mut self.plugins;
        if let Act::File(FilesCmd::Desk(i)) = self.hover {
            let prev = p.zoom.filter(|v| v.0 == i).map_or(0., |v| v.1);
            let next = (prev + delta).min(1.);
            p.zoom = Some((i, next));
            next < 1.
        } else if let Some((i, z)) = p.zoom {
            p.zoom = (z > delta).then_some((i, z - delta));
            p.zoom.is_some()
        } else {
            false
        }
    }
    pub fn icon_zoom(&self, i: usize) -> f32 {
        self.plugins
            .zoom
            .filter(|v| v.0 == i)
            .map_or(1., |v| 1. + 0.24 * self.plugins.curve(1, v.1))
    }
}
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
        assert!(std::env::var_os("LUMA_TEST_PLUGIN_DIR").is_some());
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
        s.tray_action(None);
        let start = Instant::now();
        while s.plugins.tray_pending() && start.elapsed().as_secs() < 10 {
            std::thread::sleep(Duration::from_millis(25));
            s.poll_plugins();
        }
        assert!(!s.plugins.buttons.is_empty());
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
