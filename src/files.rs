use crate::{
    assets::{self, Pixels},
    data::{App, App::*, Link, tr},
    platform,
};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::UNIX_EPOCH,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    Image,
    Audio,
    Movie,
    Text,
    Pdf,
    Archive,
    AppFile,
    Other,
}
#[derive(Clone, Debug)]
pub struct File {
    pub explorer: Option<[i32; 4]>,
    #[cfg(target_os = "linux")]
    desktop_title: Option<String>,
    pub path: PathBuf,
    pub name: String,
    pub lower: String,
    pub kind: Kind,
    pub size: u64,
    pub modified: u64,
}
impl File {
    pub fn new(path: PathBuf, is_dir: bool, size: u64, modified: u64) -> Self {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let lower = name.to_lowercase();
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let kind = if is_dir {
            Kind::Dir
        } else {
            match ext.as_str() {
                "jpeg" | "jpg" | "png" | "bmp" | "gif" | "webp" | "tif" | "tiff" | "ico"
                | "heic" | "avif" => Kind::Image,
                "mp3" | "aac" | "flac" | "wav" | "ogg" | "wma" | "m4a" | "opus" => Kind::Audio,
                "mp4" | "mov" | "mkv" | "avi" | "wmv" | "mpeg" | "webm" | "m4v" => Kind::Movie,
                "md" | "txt" | "rs" | "toml" | "css" | "xml" | "ini" | "json" | "csv" | "html"
                | "py" | "js" | "log" | "lua" | "c" | "cpp" => Kind::Text,
                "pdf" => Kind::Pdf,
                "zip" | "7z" | "rar" | "gz" | "tar" => Kind::Archive,
                "exe" | "lnk" | "url" | "msi" => Kind::AppFile,
                #[cfg(target_os = "linux")]
                "desktop" | "appimage" => Kind::AppFile,
                _ => Kind::Other,
            }
        };
        Self {
            explorer: None,
            #[cfg(target_os = "linux")]
            desktop_title: None,
            path,
            name,
            lower,
            kind,
            size,
            modified,
        }
    }
    /// Keep the on-disk name intact for Finder, launching, rename and file operations.
    pub fn desktop_label(&self) -> &str {
        #[cfg(target_os = "linux")]
        if let Some(title) = &self.desktop_title {
            return title;
        }
        if self.kind == Kind::Dir {
            return &self.name;
        }
        let stem = Path::new(&self.name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.name);
        // Shortcuts sometimes include the executable suffix in their title.
        // Do not trim dots from application names such as Paint.NET.
        if let Some((base, ext)) = stem.rsplit_once('.')
            && !base.is_empty()
            && [
                "exe",
                "com",
                "bat",
                "cmd",
                "msi",
                "ps1",
                "appref-ms",
                "pdf",
                "docx",
                "xlsx",
                "txt",
                "zip",
                "png",
                "jpg",
                "mp4",
            ]
            .iter()
            .any(|v| v.eq_ignore_ascii_case(ext))
            && self.name.rsplit_once('.').is_some_and(|(_, suffix)| {
                suffix.eq_ignore_ascii_case("lnk") || suffix.eq_ignore_ascii_case("ink")
            })
        {
            return base;
        }
        // Drop a second suffix only for a recognized compound archive.
        if let Some((base, suffix)) = stem.rsplit_once('.')
            && !base.is_empty()
            && suffix.eq_ignore_ascii_case("tar")
            && self.name.rsplit_once('.').is_some_and(|(_, ext)| {
                ["gz", "bz2", "xz", "zst", "lz", "lzma", "br"]
                    .iter()
                    .any(|v| ext.eq_ignore_ascii_case(v))
            })
        {
            return base;
        }
        stem
    }
    pub fn id(&self) -> String {
        #[cfg(target_os = "linux")]
        if self.path.to_str().is_none() {
            use gio::prelude::FileExt;
            return gio::File::for_path(&self.path).uri().to_string();
        }
        format!("file:{}", self.path.display())
    }
    pub fn ext(&self) -> String {
        self.path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase()
    }
    pub fn desc(&self, en: bool) -> String {
        if self.kind == Kind::Dir {
            tr(en, "Папка", "Folder").to_string()
        } else {
            format!("{}   {}", self.ext(), bytes(self.size, en))
        }
    }
}
pub fn bytes(n: u64, en: bool) -> String {
    let units = if en {
        ["B", "KB", "MB", "GB", "TB", "PB"]
    } else {
        ["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ"]
    };
    let mut x = n as f64;
    let mut i = 0;
    while x >= 1024. && i < units.len() - 1 {
        x /= 1024.;
        i += 1;
    }
    if i == 0 || x >= 100. {
        format!("{x:.0} {}", units[i])
    } else {
        format!("{x:.1} {}", units[i])
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Name,
    Modified,
    Size,
}
#[derive(Default, Debug)]
pub struct Folder {
    pub path: PathBuf,
    pub entries: Vec<File>,
    pub selected: Option<usize>,
    pub selected_set: std::collections::BTreeSet<usize>,
    pub anchor: Option<usize>,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    pub sort: Sort,
    pub loading: bool,
    pub error: bool,
    pub ticket: u64,
    pub filter: String,
    pub scroll: f32,
}
impl Folder {
    pub fn navigate(&mut self, path: PathBuf, remember: bool) {
        if self.path != path && remember && !self.path.as_os_str().is_empty() {
            self.back.push(self.path.clone());
            self.forward.clear();
        }
        self.deselect();
        self.entries.clear();
        self.filter.clear();
        self.path = path;
        self.scroll = 0.;
        self.loading = true;
        self.error = false;
        self.ticket += 1;
    }
    pub fn sorted(&mut self) {
        self.entries.sort_by(|a, b| {
            (b.kind == Kind::Dir)
                .cmp(&(a.kind == Kind::Dir))
                .then_with(|| match self.sort {
                    Sort::Name => std::cmp::Ordering::Equal,
                    Sort::Modified => b.modified.cmp(&a.modified),
                    Sort::Size => b.size.cmp(&a.size),
                })
                .then_with(|| a.lower.cmp(&b.lower))
        });
        self.deselect();
        self.scroll = 0.;
    }
    pub fn visible(&self) -> Vec<usize> {
        let f = self.filter.trim().to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (f.is_empty() || e.lower.contains(&f)).then_some(i))
            .collect()
    }
    pub fn deselect(&mut self) {
        self.selected = None;
        self.selected_set.clear();
        self.anchor = None;
    }
    pub fn select(&mut self, i: usize, ctrl: bool, shift: bool) {
        if i >= self.entries.len() {
            return;
        }
        if shift && let Some(anchor) = self.anchor.or(self.selected) {
            if !ctrl {
                self.selected_set.clear();
            }
            self.selected_set.extend(
                self.visible()
                    .into_iter()
                    .filter(|v| *v >= anchor.min(i) && *v <= anchor.max(i)),
            );
            self.selected = Some(i);
        } else if ctrl {
            if self.selected_set.is_empty()
                && let Some(previous) = self.selected
            {
                self.selected_set.insert(previous);
            }
            if !self.selected_set.insert(i) {
                self.selected_set.remove(&i);
                self.selected = self.selected_set.last().copied();
            } else {
                self.selected = Some(i);
            }
            self.anchor = self.selected;
        } else {
            self.selected_set.clear();
            self.selected_set.insert(i);
            self.selected = Some(i);
            self.anchor = Some(i);
        }
    }
    pub fn selected_at(&self, i: usize) -> bool {
        self.selected == Some(i) || self.selected_set.contains(&i)
    }
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        if self.selected_set.is_empty() {
            return self
                .picked()
                .map(|v| vec![v.path.clone()])
                .unwrap_or_default();
        }
        self.selected_set
            .iter()
            .filter_map(|i| self.entries.get(*i).map(|v| v.path.clone()))
            .collect()
    }
    pub fn picked(&self) -> Option<&File> {
        self.selected.and_then(|i| self.entries.get(i))
    }
}

#[cfg(target_os = "linux")]
fn scan(path: &Path, hidden: bool, app: App) -> std::io::Result<Vec<File>> {
    let mut out = scan_dir(path, hidden, app)?;
    if app == Apps {
        use gio::prelude::AppInfoExt;
        use std::os::unix::fs::PermissionsExt;
        for file in &mut out {
            if file.path.extension().is_some_and(|e| e == "desktop")
                && file
                    .path
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                && let Some(info) = gio::DesktopAppInfo::from_filename(&file.path)
            {
                file.desktop_title = Some(info.display_name().to_string());
            }
        }
        platform::desktop_positions(&mut out);
    }
    Ok(out)
}
#[cfg(windows)]
fn scan(path: &Path, hidden: bool, app: App) -> std::io::Result<Vec<File>> {
    if app != Apps || path != platform::known(&windows::Win32::UI::Shell::FOLDERID_Desktop) {
        return scan_dir(path, hidden, app);
    }
    let mut out = scan_dir(path, hidden, app).unwrap_or_default();
    {
        let public = platform::known(&windows::Win32::UI::Shell::FOLDERID_PublicDesktop);
        if public.is_absolute() && public != path {
            out.extend(scan_dir(&public, hidden, Apps).unwrap_or_default());
        }
    }
    crate::desktop::explorer(&mut out);
    Ok(out)
}
fn scan_dir(path: &Path, hidden: bool, app: App) -> std::io::Result<Vec<File>> {
    let mut out = Vec::new();
    for e in fs::read_dir(path)?.flatten() {
        #[cfg(target_os = "linux")]
        let Ok(m) = fs::metadata(e.path()).or_else(|_| e.metadata()) else {
            continue;
        };
        #[cfg(target_os = "linux")]
        if !hidden && e.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        #[cfg(windows)]
        let Ok(m) = e.metadata() else { continue };
        #[cfg(windows)]
        if !hidden
            && (m.file_attributes() & 6 != 0
                || app != Apps && e.file_name().to_string_lossy().starts_with('.'))
        {
            continue;
        }
        let modified = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|t| t.as_secs())
            .unwrap_or(0);
        let f = File::new(e.path(), m.is_dir(), m.len(), modified);
        if f.kind == Kind::Dir
            || match app {
                Photos => f.kind == Kind::Image,
                Videos => f.kind == Kind::Movie,
                Music => f.kind == Kind::Audio,
                _ => true,
            }
        {
            out.push(f);
        }
    }

    Ok(out)
}
pub enum Job {
    #[cfg(windows)]
    Pins(platform::pins::Request),
    Settings,
    Media(crate::media::Transport),
    Read(App, u64, PathBuf, bool),
    ProgramIcon(String),
    Thumbnail(String, PathBuf, bool),
    Quick(File),
    ReloadPrograms,
}
pub enum Reply {
    #[cfg(windows)]
    Pins(platform::pins::Answer),
    FileResult(bool),
    Settings(crate::settings_db::Catalog),
    Track(crate::media::Track),
    Catalog(Vec<Link>),
    Icon(String, Option<Pixels>),
    Entries(App, u64, Option<Vec<File>>),
    Photo(PathBuf, Option<Pixels>),
    Text(PathBuf, String),
}
/// Keep decoded thumbnails bounded. A posted thread message wakes the Win32
/// pump, including when no input is arriving. The payload stays in Rust.
#[derive(Clone)]
pub struct Outbox {
    tx: mpsc::SyncSender<Reply>,
    #[cfg(windows)]
    ui: u32,
}
impl Outbox {
    pub fn send(&self, value: Reply) -> Result<(), ()> {
        #[cfg(windows)]
        use windows::Win32::{
            Foundation::{LPARAM, WPARAM},
            UI::WindowsAndMessaging::{PostThreadMessageW, WM_NULL},
        };
        self.tx.send(value).map_err(|_| ())?;
        #[cfg(target_os = "linux")]
        crate::host::wake();
        #[cfg(windows)]
        unsafe {
            let _ = PostThreadMessageW(self.ui, WM_NULL, WPARAM(0), LPARAM(0));
        }
        Ok(())
    }
}
pub struct Workers {
    pub out: Outbox,
    pub send: Sender<Job>,
    pub inbox: Receiver<Reply>,
}
impl Workers {
    pub fn new() -> Self {
        let (raw, inbox) = mpsc::sync_channel(32);
        let tx = Outbox {
            tx: raw,
            #[cfg(windows)]
            ui: unsafe { windows::Win32::System::Threading::GetCurrentThreadId() },
        };
        let (send, recv) = mpsc::channel();
        let (music, stream) = mpsc::sync_channel(4);
        let out = tx.clone();
        let updates = tx.clone();
        thread::spawn(move || crate::media::run(stream, updates));
        let (tiles, thumb_rx) = mpsc::channel::<(String, PathBuf, bool)>();
        let images = tx.clone();
        thread::spawn(move || {
            #[cfg(windows)]
            let Ok(_com) = platform::Apartment::new() else {
                return;
            };
            for (key, path, icon) in thumb_rx {
                let px = if key.starts_with("file:") {
                    platform::file_icon(&path, if icon { 72 } else { 180 }, icon).ok()
                } else {
                    platform::file_icon(&path, 112, true)
                        .ok()
                        .and_then(Pixels::app_icon)
                };
                if images.send(Reply::Icon(key, px)).is_err() {
                    break;
                }
            }
        });
        // Explorer verbs may load extensions. Keep them off both the event
        // loop and the file / application icon workers. Preserve click order.
        #[cfg(windows)]
        let pins = {
            let (pins, pin_jobs) = mpsc::channel();
            let output = tx.clone();
            thread::spawn(move || {
                let _com = platform::Apartment::new();
                for request in pin_jobs {
                    if output
                        .send(Reply::Pins(platform::pins::execute(request)))
                        .is_err()
                    {
                        break;
                    }
                }
            });
            pins
        };
        let (refresh, list_rx) = mpsc::channel::<Option<String>>();
        let apps = tx.clone();
        let _ = refresh.send(None);
        thread::spawn(move || {
            #[cfg(windows)]
            let Ok(_com) = platform::Apartment::new() else {
                return;
            };
            let mut list = Vec::new();
            for request in list_rx {
                if let Some(key) = request {
                    let px = list
                        .iter()
                        .find(|(p, _): &&(Link, _)| p.key == key)
                        .and_then(|(link, item)| {
                            platform::shell_icon(item, 112, true)
                                .ok()
                                .and_then(Pixels::app_icon)
                                .or_else(|| {
                                    let exe = Path::new(&link.executable);
                                    if !exe.is_absolute() || !exe.is_file() {
                                        return None;
                                    }
                                    platform::file_icon(exe, 112, true)
                                        .ok()
                                        .and_then(Pixels::app_icon)
                                })
                        });
                    if apps.send(Reply::Icon(key, px)).is_err() {
                        return;
                    }
                } else {
                    list = platform::programs().unwrap_or_default();
                    if apps
                        .send(Reply::Catalog(list.iter().map(|v| v.0.clone()).collect()))
                        .is_err()
                    {
                        return;
                    }
                }
            }
        });
        thread::spawn(move || {
            #[cfg(windows)]
            let Ok(_com) = platform::Apartment::new() else {
                return;
            };
            for job in recv {
                let r = match job {
                    Job::Media(verb @ crate::media::Transport::Read) => {
                        // A stalled player must not build up a backlog of polling requests.
                        let _ = music.try_send(verb);
                        continue;
                    }
                    Job::Media(verb) => {
                        let _ = music.send(verb);
                        continue;
                    }
                    Job::Read(a, id, p, h) => Reply::Entries(a, id, scan(&p, h, a).ok()),
                    Job::Thumbnail(k, p, i) => {
                        let _ = tiles.send((k, p, i));
                        continue;
                    }
                    Job::ProgramIcon(key) => {
                        let _ = refresh.send(Some(key));
                        continue;
                    }
                    Job::Settings => {
                        let output = tx.clone();
                        thread::spawn(move || {
                            #[cfg(windows)]
                            let _com = platform::Apartment::new();
                            let _ =
                                output.send(Reply::Settings(crate::settings_db::Catalog::read()));
                        });
                        continue;
                    }
                    #[cfg(windows)]
                    Job::Pins(cmd) => {
                        let _ = pins.send(cmd);
                        continue;
                    }
                    Job::ReloadPrograms => {
                        let _ = refresh.send(None);
                        continue;
                    }
                    Job::Quick(f) => match f.kind {
                        Kind::Image => {
                            Reply::Photo(f.path.clone(), assets::load_photo(&f.path, 2800).ok())
                        }
                        Kind::Text => {
                            let mut buf = Vec::new();
                            let _ = fs::File::open(&f.path)
                                .and_then(|fp| fp.take(48 * 1024).read_to_end(&mut buf));
                            Reply::Text(f.path, String::from_utf8_lossy(&buf).replace('\0', ""))
                        }
                        _ => continue,
                    },
                };
                if tx.send(r).is_err() {
                    break;
                }
            }
        });
        Self { out, send, inbox }
    }
}
