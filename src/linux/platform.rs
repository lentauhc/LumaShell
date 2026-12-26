//! Linux desktop integration. No commands are evaluated by a shell.
//! App IDs and files remain distinct from user-entered strings and URLs.
use crate::{
    assets::Pixels,
    data::{Day, Link, Now},
    files::File,
};
use gio::prelude::*;
use std::{
    ffi::OsStr,
    fs,
    io::{self, Result},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};
#[path = "system.rs"]
mod system;
pub use system::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub title: String,
    pub app_id: String,
    pub hwnd: isize,
    pub file: String,
    pub pid: u32,
    pub minimized: bool,
}

pub fn now() -> Now {
    let t = glib::DateTime::now_local()
        .or_else(|_| glib::DateTime::now_utc())
        .expect("system clock");
    Now {
        day: Day {
            y: t.year(),
            m: t.month(),
            d: t.day_of_month(),
        },
        h: t.hour() as u16,
        m: t.minute() as u16,
        s: t.second() as u16,
    }
}

pub fn folders() -> Vec<PathBuf> {
    use glib::UserDirectory::*;
    let home = glib::home_dir();
    let mut v = vec![home.clone()];
    for (kind, sub) in [
        (Desktop, "Desktop"),
        (Documents, "Documents"),
        (Downloads, "Downloads"),
        (Pictures, "Pictures"),
        (Music, "Music"),
        (Videos, "Videos"),
    ] {
        let dir = glib::user_special_dir(kind)
            .filter(|d| *d != home)
            .unwrap_or_else(|| home.join(sub));
        v.push(if dir.exists() || kind == Desktop {
            dir
        } else {
            home.clone()
        });
    }
    v.push(PathBuf::from("/"));
    let user = glib::user_name();
    for root in [
        Path::new("/run/media").join(&user),
        Path::new("/media").join(&user),
        PathBuf::from("/mnt"),
    ] {
        if let Ok(list) = root.read_dir() {
            v.extend(
                list.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .take(16),
            );
        }
    }
    v
}
pub fn desktop_positions(files: &mut [File]) {
    for f in files {
        let item = gio::File::for_path(&f.path);
        let Ok(info) = item.query_info(
            "metadata::nemo-icon-position,metadata::nautilus-icon-position",
            gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
            gio::Cancellable::NONE,
        ) else {
            continue;
        };
        if let Some(pos) = info
            .attribute_string("metadata::nemo-icon-position")
            .or_else(|| info.attribute_string("metadata::nautilus-icon-position"))
            && let Some((x, y)) = pos.split_once(',')
            && let (Ok(x), Ok(y)) = (x.trim().parse(), y.trim().parse())
        {
            f.explorer = Some([x, y, 88, 96]);
        }
    }
}

pub fn pixels(pixbuf: &gdk_pixbuf::Pixbuf) -> Result<Pixels> {
    let (w, h) = (pixbuf.width() as u32, pixbuf.height() as u32);
    let step = pixbuf.n_channels() as usize;
    let stride = pixbuf.rowstride() as usize;
    if !(3..=4).contains(&step)
        || pixbuf.bits_per_sample() != 8
        || w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > 50_000_000
    {
        return Err(io::Error::other("unsupported image layout"));
    }
    let raw = pixbuf.read_pixel_bytes();
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for row in raw.chunks(stride).take(h as usize) {
        for p in row.chunks_exact(step).take(w as usize) {
            let a = if step == 4 { p[3] } else { 255 };
            let blend = |n: u8| ((n as u16 * a as u16 + 127) / 255) as u8;
            bgra.extend_from_slice(&[blend(p[2]), blend(p[1]), blend(p[0]), a]);
        }
    }
    if bgra.len() != (w * h * 4) as usize {
        return Err(io::Error::other("truncated image"));
    }
    Ok(Pixels { w, h, bgra })
}
pub fn load_photo(path: &Path, max_side: u32) -> Result<Pixels> {
    use gdk_pixbuf::Pixbuf;
    if !path.is_file() {
        return Err(io::Error::other("invalid image path"));
    }
    let (fmt, w, h) =
        Pixbuf::file_info(path).ok_or_else(|| io::Error::other("unsupported image"))?;
    if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 180_000_000 {
        return Err(io::Error::other("invalid size"));
    }
    let side = max_side.clamp(1, 8192) as i32;
    let p = if w.max(h) > side || fmt.name().is_some_and(|n| n == "svg") {
        Pixbuf::from_file_at_scale(path, side, side, true)
    } else {
        Pixbuf::from_file(path)
    }
    .map_err(io::Error::other)?;
    pixels(&p.apply_embedded_orientation().unwrap_or(p))
}

/// IconTheme must only be used on GTK's main thread. Returning the path keeps
/// decoding, scaling and app-icon normalization on the thumbnail workers.
pub fn themed(names: Vec<String>, side: i32) -> Option<PathBuf> {
    if names.is_empty() {
        return None;
    }
    let (send, recv) = mpsc::sync_channel(1);
    let resolve = move || {
        let icon = gtk::IconTheme::default()
            .and_then(|theme| {
                use gtk::prelude::IconThemeExt;
                let list = names.iter().map(String::as_str).collect::<Vec<_>>();
                list.into_iter().find_map(|name| {
                    theme.lookup_icon(name, side, gtk::IconLookupFlags::FORCE_SIZE)
                })
            })
            .and_then(|v| v.filename());
        let _ = send.send(icon);
    };
    if gtk::is_initialized_main_thread() {
        resolve()
    } else if gtk::is_initialized() {
        glib::idle_add_once(resolve);
    } else {
        return None;
    }
    recv.recv_timeout(Duration::from_millis(1500))
        .ok()
        .flatten()
}
#[derive(Default, Clone)]
pub struct AppIcon {
    path: Option<PathBuf>,
    names: Vec<String>,
}
impl AppIcon {
    fn from_gio(icon: Option<gio::Icon>) -> Self {
        let Some(icon) = icon else {
            return Self::default();
        };
        let path = icon
            .downcast_ref::<gio::FileIcon>()
            .and_then(|i| i.file().path());
        let names = icon
            .downcast_ref::<gio::ThemedIcon>()
            .map(|ic| ic.names().iter().map(|v| v.to_string()).collect())
            .unwrap_or_default();
        Self { path, names }
    }
}
pub fn shell_icon(icon: &AppIcon, side: i32, _: bool) -> Result<Pixels> {
    let file = icon
        .path
        .clone()
        .or_else(|| themed(icon.names.clone(), side))
        .ok_or_else(|| io::Error::other("icon missing"))?;
    load_photo(&file, side as u32)
}
pub fn file_icon(path: &Path, side: i32, icon_only: bool) -> Result<Pixels> {
    if !icon_only && let Ok(p) = load_photo(path, side as u32) {
        return Ok(p);
    }
    if path.extension() == Some(OsStr::new("desktop"))
        && let Some(app) = gio::DesktopAppInfo::from_filename(path)
        && let Ok(px) = shell_icon(&AppIcon::from_gio(app.icon()), side, true)
    {
        return Ok(px);
    }
    let f = gio::File::for_path(path);
    let info = f
        .query_info(
            "standard::icon",
            gio::FileQueryInfoFlags::NONE,
            gio::Cancellable::NONE,
        )
        .map_err(io::Error::other)?;
    let mut ic = AppIcon::from_gio(info.icon());
    if let Some(n) = path.file_stem().and_then(|s| s.to_str()) {
        ic.names.insert(0, n.to_lowercase());
    }
    shell_icon(&ic, side, true)
}

pub fn schema(name: &str, key: &str) -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?.lookup(name, true)?;
    if !schema.has_key(key) || schema.path().is_none() {
        return None;
    }
    Some(gio::Settings::new_full(
        &schema,
        gio::SettingsBackend::NONE,
        None,
    ))
}
/// Read advertised favorites without writing to the desktop's panel config.
fn favorites() -> Vec<String> {
    let mut keys = Vec::new();
    let mut add = |v: &str| {
        let key = v
            .trim()
            .trim_start_matches("applications:")
            .trim_start_matches("file://")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_lowercase();
        if key.ends_with(".desktop") && !keys.contains(&key) {
            keys.push(key);
        }
    };
    let config = glib::user_config_dir();
    let cinnamon = glib::home_dir().join(".cinnamon/configs/grouped-window-list@cinnamon.org");
    let xdg = config.join("cinnamon/spices/grouped-window-list@cinnamon.org");
    for folder in [xdg, cinnamon] {
        if let Ok(list) = folder.read_dir() {
            for e in list.flatten().take(32) {
                if let Ok(raw) = fs::read(e.path())
                    && let Ok(data) = serde_json::from_slice::<serde_json::Value>(&raw)
                    && let Some(pins) = data["pinned-apps"]["value"].as_array()
                {
                    for a in pins.iter().filter_map(|v| v.as_str()) {
                        add(a);
                    }
                }
            }
        }
    }
    if let Ok(ini) = fs::read_to_string(config.join("plasma-org.kde.plasma.desktop-appletsrc")) {
        for l in ini.lines().filter_map(|l| l.strip_prefix("launchers=")) {
            for v in l.split(',') {
                add(v);
            }
        }
    }
    for (name, key) in [
        ("org.cinnamon", "favorite-apps"),
        ("org.gnome.shell", "favorite-apps"),
    ] {
        if let Some(s) = schema(name, key)
            && let Some(pins) = s.value(key).get::<Vec<String>>()
        {
            for id in pins {
                add(&id);
            }
        }
    }
    keys
}

#[derive(Clone, Debug)]
pub struct ShellId(pub String);
pub fn programs() -> Result<Vec<(Link, AppIcon)>> {
    let pins = favorites();
    let mut list = Vec::new();
    for entry in gio::AppInfo::all() {
        let Some(id) = entry.id() else { continue };
        if !entry.should_show()
            || id.starts_with("luma-shell")
            || id == "luma-settings.desktop"
            || id == "luma-finder.desktop"
            || id.starts_with("io.github.lentauhc.LumaShell")
        {
            continue;
        }
        let key = id.to_lowercase();
        let executable = entry.executable().to_string_lossy().to_string();
        let name = entry.display_name().to_string();
        let startup = entry
            .downcast_ref::<gio::DesktopAppInfo>()
            .and_then(|app| app.startup_wm_class())
            .unwrap_or_default();
        let search = format!("{name} {id} {executable} {startup}").to_lowercase();
        let icon = AppIcon::from_gio(entry.icon());
        let pin_rank = pins.iter().position(|v| v == &key);
        list.push((
            Link {
                pin_rank,
                executable,
                id: Some(ShellId(startup.to_lowercase())),
                name,
                key,
                target: format!("desktop:{id}"),
                search,
            },
            icon,
        ));
    }
    list.sort_by_cached_key(|(item, _)| item.name.to_lowercase());
    Ok(list)
}
pub fn open_app(id: &str) -> bool {
    gio::DesktopAppInfo::new(id).is_some_and(|a| a.launch(&[], gio::AppLaunchContext::NONE).is_ok())
}
pub fn open_uri(uri: &str) -> bool {
    gio::AppInfo::launch_default_for_uri(uri, gio::AppLaunchContext::NONE).is_ok()
}
pub fn executable(name: &str) -> Option<PathBuf> {
    glib::find_program_in_path(name)
}
pub fn spawn(program: &str, args: &[&OsStr]) -> bool {
    let Some(bin) = executable(program) else {
        return false;
    };
    match Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}
pub fn run_first(choices: &[&str]) -> bool {
    choices.iter().any(|p| {
        let mut words = p.split_whitespace();
        let Some(name) = words.next() else {
            return false;
        };
        spawn(name, &words.map(OsStr::new).collect::<Vec<_>>())
    })
}
pub fn launch(value: &str) -> bool {
    if let Some(id) = value.strip_prefix("desktop:") {
        return open_app(id);
    }
    if let Some(id) = value.strip_prefix("kcm:") {
        return crate::settings_db::valid_kcm(id) && spawn("kcmshell6", &[OsStr::new(id)]);
    }
    if let Some(route) = value.strip_prefix("ms-settings:") {
        return crate::settings_db::launch(route);
    }
    match value {
        "shell:RecycleBinFolder" | "trash:///" => open_uri("trash:///"),
        "notepad.exe" => run_first(&[
            "xed",
            "kate",
            "mousepad",
            "gnome-text-editor",
            "pluma",
            "gedit",
            "kwrite",
        ]),
        "microsoft.windows.camera:" => run_first(&["snapshot", "cheese", "kamoso", "guvcview"]),
        "ms-windows-store://home" => run_first(&[
            "mintinstall",
            "plasma-discover",
            "pamac-manager",
            "gnome-software",
            "octopi",
        ]),
        "taskmgr.exe" => run_first(&[
            "gnome-system-monitor",
            "plasma-systemmonitor",
            "xfce4-taskmanager",
            "mate-system-monitor",
            "ksysguard",
        ]),
        "windowsdefender:" => crate::settings_db::launch("security"),
        "control.exe" => crate::settings_db::launch(""),
        _ if value.starts_with('/') => {
            let file = Path::new(value);
            if file.extension() == Some(OsStr::new("desktop"))
                && fs::metadata(file).is_ok_and(|m| {
                    use std::os::unix::fs::PermissionsExt;
                    m.permissions().mode() & 0o111 != 0
                })
                && let Some(info) = gio::DesktopAppInfo::from_filename(file)
            {
                return info.launch(&[], gio::AppLaunchContext::NONE).is_ok();
            }
            open_uri(&gio::File::for_path(file).uri())
        }
        _ if [
            "http://", "https://", "mailto:", "file:///", "tel:", "ftp://", "smb://",
        ]
        .iter()
        .any(|prefix| value.starts_with(prefix)) =>
        {
            open_uri(value)
        }
        _ => false,
    }
}
