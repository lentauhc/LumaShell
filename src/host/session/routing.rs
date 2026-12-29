//! Session-only Explorer integration. Never changes file associations, the
//! logon shell or the ms-settings protocol. Ignore existing Explorer windows,
//! shell namespace views, tab sets and foreground changes during an edit.
use super::*;
use std::{
    collections::HashSet,
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
};
use windows::{
    Win32::{
        Storage::FileSystem::*,
        System::{
            Com::*, DataExchange::COPYDATASTRUCT, Threading::WaitForSingleObject, Variant::VARIANT,
        },
        UI::{
            Accessibility::*,
            Shell::{
                IShellFolderViewDual, IShellWindows, IWebBrowser2, PathCreateFromUrlW, ShellWindows,
            },
        },
    },
    core::{Interface, PWSTR},
};
const FOLDER_REQUEST: usize = 0x4c554d46;
thread_local! {
    static FOLDERS:RefCell<Vec<PathBuf>>=const{RefCell::new(Vec::new())};
    static PROTECT_TASKBAR:Cell<bool>=const{Cell::new(false)};
    static TASK_CHANGED:Cell<bool>=const{Cell::new(false)};
    static BOUNDS_CHANGED:Cell<bool>=const{Cell::new(false)};
}
pub(super) fn send_folder(target: HWND, path: &Path) -> bool {
    if !path.is_absolute() || !path.is_dir() {
        return false;
    }
    let data = path.as_os_str().encode_wide().collect::<Vec<_>>();
    if data.len() > 32767 {
        return false;
    }
    let msg = COPYDATASTRUCT {
        dwData: FOLDER_REQUEST,
        cbData: (data.len() * 2) as u32,
        lpData: data.as_ptr().cast_mut().cast(),
    };
    let mut result = 0;
    unsafe {
        SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM((&msg as *const _) as isize),
            SMTO_ABORTIFHUNG,
            1200,
            Some(&mut result),
        );
    }
    result == 1
}
pub(super) unsafe fn accept_folder(data: LPARAM) -> bool {
    if data.0 == 0 {
        return false;
    }
    // WM_COPYDATA buffers belong to Windows during this callback.
    let m = unsafe { &*(data.0 as *const COPYDATASTRUCT) };
    if m.dwData != FOLDER_REQUEST
        || m.lpData.is_null()
        || m.cbData < 6
        || m.cbData > 65534
        || m.cbData % 2 != 0
    {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(m.lpData.cast::<u8>(), m.cbData as usize) };
    let words = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_ne_bytes)
        .collect::<Vec<_>>();
    if words.contains(&0) {
        return false;
    }
    let path = PathBuf::from(OsString::from_wide(&words));
    if !local(&path) {
        return false;
    }
    FOLDERS.with_borrow_mut(|v| {
        if v.len() >= 8 {
            return false;
        }
        v.push(path);
        true
    })
}
fn local(path: &Path) -> bool {
    let name = path.as_os_str().as_encoded_bytes();
    path.is_absolute()
        && name.len() >= 3
        && name[0].is_ascii_alphabetic()
        && name[1] == b':'
        && matches!(name[2], b'/' | b'\\')
}
unsafe extern "system" fn shown(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        TASK_CHANGED.set(true);
        BOUNDS_CHANGED.set(true);
        return;
    }
    if matches!(
        event,
        EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_SYSTEM_MOVESIZEEND
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_UNCLOAKED
            | EVENT_OBJECT_CLOAKED
    ) {
        // Location changes for carets, accessibility children and scrolling
        // controls must never start a full task enumeration.
        if !BOUNDS_CHANGED.get()
            && unsafe { GetAncestor(h, GA_ROOT) } == h
            && unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } & WS_EX_NOACTIVATE.0 as isize == 0
        {
            BOUNDS_CHANGED.set(true);
        }
        return;
    }
    motion::native::notice(h, event);
    if event != EVENT_OBJECT_SHOW {
        TASK_CHANGED.set(true);
        BOUNDS_CHANGED.set(true);
        return;
    }
    if unsafe { GetForegroundWindow() } == h {
        BOUNDS_CHANGED.set(true);
    }
    if !PROTECT_TASKBAR.get() {
        return;
    }
    if matches!(
        rescue::class_of(h).as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    ) {
        let owner = unsafe { GetShellWindow() };
        if !owner.is_invalid() && rescue::pid_of(h) == rescue::pid_of(owner) {
            unsafe {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}
#[derive(Default)]
struct Hooks(Vec<HWINEVENTHOOK>);
impl Hooks {
    fn start() -> Self {
        let mut v = vec![];
        for e in [
            EVENT_SYSTEM_FOREGROUND,
            EVENT_OBJECT_SHOW,
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_SYSTEM_MOVESIZEEND,
            EVENT_OBJECT_HIDE,
            EVENT_OBJECT_CLOAKED,
            EVENT_OBJECT_UNCLOAKED,
        ] {
            let hook = unsafe {
                SetWinEventHook(
                    e,
                    e,
                    None,
                    Some(shown),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if !hook.is_invalid() {
                v.push(hook);
            }
        }
        Self(v)
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        PROTECT_TASKBAR.set(false);
        for h in self.0.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}

struct Watch {
    path: PathBuf,
    handle: HANDLE,
    at: Instant,
    dirty: Option<Instant>,
}
impl Watch {
    fn new(path: &Path) -> Self {
        let h = if local(path) {
            unsafe {
                FindFirstChangeNotificationW(
                    &HSTRING::from(path.as_os_str()),
                    false,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_DIR_NAME
                        | FILE_NOTIFY_CHANGE_LAST_WRITE,
                )
                .unwrap_or_default()
            }
        } else {
            HANDLE::default()
        };
        Self {
            path: path.to_owned(),
            handle: h,
            at: Instant::now(),
            dirty: None,
        }
    }
    fn changed(slot: &mut Option<Self>, path: &Path) -> bool {
        if path.as_os_str().is_empty() {
            *slot = None;
            return false;
        }
        if slot.as_ref().is_none_or(|w| {
            w.path != path || w.handle.is_invalid() && w.at.elapsed().as_secs() > 20
        }) {
            *slot = Some(Self::new(path));
            return false;
        }
        let Some(w) = slot.as_mut() else { return false };
        if w.handle.is_invalid() {
            return false;
        }
        if unsafe { WaitForSingleObject(w.handle, 0) } == WAIT_OBJECT_0 {
            if unsafe { FindNextChangeNotification(w.handle) }.is_err() {
                *slot = None;
                return true;
            }
            w.dirty.get_or_insert_with(Instant::now);
        }
        if w.dirty
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(180))
        {
            w.dirty = None;
            return true;
        }
        false
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = FindCloseChangeNotification(self.handle);
            }
        }
    }
}

fn explorer_windows() -> HashSet<isize> {
    let mut out = HashSet::new();
    let mut prev = None;
    while let Ok(h) = unsafe { FindWindowExW(None, prev, w!("CabinetWClass"), None) } {
        if !out.insert(h.0 as isize) {
            break;
        }
        prev = Some(h);
    }
    out
}
fn eligible(h: HWND) -> bool {
    unsafe {
        if h.is_invalid()
            || rescue::class_of(h) != "CabinetWClass"
            || !IsWindowVisible(h).as_bool()
            || IsIconic(h).as_bool()
            || GetWindow(h, GW_OWNER).is_ok()
            || !IsWindowEnabled(h).as_bool()
            || rescue::pid_of(h) != rescue::pid_of(GetShellWindow())
        {
            return false;
        }
        if let Ok(tab) = FindWindowExW(Some(h), None, w!("ShellTabWindowClass"), None)
            && FindWindowExW(Some(h), Some(tab), w!("ShellTabWindowClass"), None).is_ok()
        {
            return false;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(GetWindowThreadProcessId(h, None), &mut info).is_ok()
            && (rescue::class_of(info.hwndFocus)
                .to_lowercase()
                .contains("edit")
                || !info.hwndCapture.is_invalid())
        {
            return false;
        }
    }
    true
}
fn directory(url: &str) -> Option<PathBuf> {
    if !url.to_ascii_lowercase().starts_with("file:///") {
        return None;
    }
    let mut buf = vec![0u16; 32768];
    let mut n = buf.len() as u32;
    unsafe {
        PathCreateFromUrlW(&HSTRING::from(url), PWSTR(buf.as_mut_ptr()), &mut n, 0).ok()?;
    }
    let len = buf.iter().position(|c| *c == 0)?;
    let p = PathBuf::from(OsString::from_wide(&buf[..len]));
    local(&p).then_some(p)
}
fn read_location(h: HWND) -> Option<(PathBuf, Option<PathBuf>)> {
    unsafe {
        let shell: IShellWindows = CoCreateInstance(
            &ShellWindows,
            None,
            CLSCTX_LOCAL_SERVER | CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        let mut found = None;
        for i in 0..shell.Count().ok()?.clamp(0, 120) {
            let Ok(web) = shell
                .Item(&VARIANT::from(i))
                .and_then(|item| item.cast::<IWebBrowser2>())
            else {
                continue;
            };
            if !web.HWND().is_ok_and(|id| id.0 == h.0 as isize) {
                continue;
            }
            if found.is_some() || web.Busy().ok()?.0 != 0 {
                return None;
            }
            let location = directory(&web.LocationURL().ok()?.to_string())?;
            let mut selected = None;
            if let Ok(view) = web
                .Document()
                .and_then(|v| v.cast::<IShellFolderViewDual>())
                && let Ok(items) = view.SelectedItems()
            {
                if items.Count().ok()? > 1 {
                    return None;
                }
                if let Ok(p) = items.Item(&VARIANT::from(0)).and_then(|o| o.Path()) {
                    let path = PathBuf::from(p.to_string());
                    if path.parent() == Some(&location) {
                        selected = Some(path);
                    }
                }
            }
            found = Some((location, selected));
        }
        found
    }
}
#[derive(Debug)]
struct Candidate {
    hwnd: HWND,
    path: PathBuf,
    file: Option<PathBuf>,
    requested: Instant,
}
#[derive(Default)]
pub(super) struct Router {
    known: HashSet<isize>,
    candidate: Option<Candidate>,
    first: Option<(HWND, Instant)>,
    hooks: Hooks,
    finder: Option<Watch>,
    desktop: Option<Watch>,
    public_desktop: Option<Watch>,
    public_path: Option<PathBuf>,
    pins: Vec<u8>,
    pin_poll: Option<Instant>,
    quick: Option<Watch>,
    recent_path: Option<PathBuf>,
    quick_poll: Option<Instant>,
    quick_dirty: bool,
    poll: Option<Instant>,
}
impl Router {
    pub fn start(&mut self) {
        self.known = explorer_windows();
        self.hooks = Hooks::start();
        self.pins = platform::pin_blob();
    }
    pub fn protect(on: bool) {
        PROTECT_TASKBAR.set(on);
    }
    pub fn task_change() -> bool {
        TASK_CHANGED.replace(false)
    }
    pub fn bounds_change() -> bool {
        BOUNDS_CHANGED.replace(false)
    }
    pub fn appbar_change() {
        BOUNDS_CHANGED.set(true);
    }
}
impl Session {
    pub(super) fn route(&mut self) {
        if TESTING.get() {
            return;
        }
        for path in FOLDERS.with_borrow_mut(std::mem::take) {
            if path.is_dir() {
                self.prepare(display_for(&self.screens, pointer()));
                self.host.state.route_folder(path);
                self.repaint(false);
            }
        }
        let r = &mut self.router;
        let s = &mut self.host.state;
        if s.win(Finder).is_none() {
            r.finder = None;
        } else if Watch::changed(&mut r.finder, &s.finder.path) && !s.finder.loading {
            s.reread(Finder);
        }
        if s.pref.show_desktop
            && (Watch::changed(&mut r.desktop, &s.desktop.path)
                || Watch::changed(
                    &mut r.public_desktop,
                    r.public_path.get_or_insert_with(|| {
                        platform::known(&windows::Win32::UI::Shell::FOLDERID_PublicDesktop)
                    }),
                ))
            && !s.desktop.loading
        {
            s.reread(Apps);
        }
        if s.pref.sync_pins && r.pin_poll.is_none_or(|t| t.elapsed().as_millis() >= 750) {
            r.pin_poll = Some(Instant::now());
            let pins = platform::pin_blob();
            if !pins.is_empty() && pins != r.pins {
                r.pins = pins;
                s.effects.push(Effect::Job(Job::ReloadPrograms));
            }
        }
        if s.sync_folders() {
            let path = r.recent_path.get_or_insert_with(|| {
                let root = platform::known(&windows::Win32::UI::Shell::FOLDERID_Recent);
                if root.is_absolute() {
                    root.join("AutomaticDestinations")
                } else {
                    PathBuf::new()
                }
            });
            r.quick_dirty |= !path.as_os_str().is_empty() && Watch::changed(&mut r.quick, path);
            let visible =
                s.win(Finder).is_some_and(|w| !w.minimized) || s.panel == Panel::Spotlight;
            if !s.quick.reading
                && (r.quick_poll.is_none()
                    || visible
                        && r.quick_poll.is_some_and(|at| {
                            at.elapsed().as_secs() >= if r.quick_dirty { 2 } else { 120 }
                        }))
            {
                r.quick_dirty = false;
                r.quick_poll = Some(Instant::now());
                s.quick.reading = true;
                s.effects
                    .push(Effect::Job(Job::Pins(platform::pins::Request::ReadFolders)));
            }
        } else {
            r.quick = None;
            r.quick_poll = None;
        }
        if r.poll.is_none_or(|clock| clock.elapsed().as_secs() >= 4) {
            r.poll = Some(Instant::now());
            let open = explorer_windows();
            r.known.retain(|id| open.contains(id));
            if !s.pref.route_folders {
                r.known = open;
            }
        }
        if !s.pref.route_folders {
            r.first = None;
            r.candidate = None;
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        if let Some(req) = &r.candidate {
            let handled = s.finder.path == req.path && !s.finder.loading && !s.finder.error;
            if handled {
                let finder = self
                    .views
                    .iter()
                    .find(|v| v.role == Client(Finder) && v.visible && !v.minimized)
                    .map(|v| v.hwnd);
                if finder.is_some()
                    && (fg == req.hwnd || Some(fg) == finder)
                    && eligible(req.hwnd)
                    && req.requested.elapsed().as_millis() < 1800
                    && read_location(req.hwnd).is_some_and(|p| p.0 == req.path)
                {
                    if let Some(path) = &req.file
                        && let Some(i) = s.finder.entries.iter().position(|e| e.path == *path)
                    {
                        s.finder.select(i, false, false);
                    }
                    // Only a newly created, single-tab, unmodified filesystem
                    // view is closed, after Finder has read the exact path.
                    unsafe {
                        let _ = PostMessageW(Some(req.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    self.host.render = true;
                }
                r.candidate = None;
            } else if req.requested.elapsed().as_secs() >= 2
                || s.finder.error
                || s.finder.path != req.path
            {
                r.candidate = None;
            }
            return;
        }
        if r.known.contains(&(fg.0 as isize))
            || rescue::class_of(fg) != "CabinetWClass"
            || s.panel != Panel::Closed
        {
            return;
        }
        if r.first.is_none_or(|(h, _)| h != fg) {
            r.first = Some((fg, Instant::now()));
        }
        let age = r.first.unwrap().1.elapsed();
        if age.as_millis() > 1600 {
            r.known.insert(fg.0 as isize);
            return;
        }
        if !eligible(fg) {
            return;
        }
        let Some((path, file)) = read_location(fg) else {
            return;
        };
        r.known.insert(fg.0 as isize);
        if let Some((allowed, at)) = &self.allow_explorer
            && at.elapsed().as_secs() < 6
            && *allowed == path
        {
            self.allow_explorer = None;
            return;
        }
        if !path.is_dir() || s.tab_count() >= 24 {
            return;
        }
        r.candidate = Some(Candidate {
            hwnd: fg,
            path: path.clone(),
            file,
            requested: Instant::now(),
        });
        self.prepare(display_for(&self.screens, pointer()));
        self.host.state.route_folder(path);
        self.repaint(false);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_explorer_locations() {
        assert_eq!(
            directory("file:///C:/Users/Some%20Folder"),
            Some(PathBuf::from(r"C:\Users\Some Folder"))
        );
        assert!(directory("https://example.com").is_none());
        assert!(directory("file://server/share").is_none());
        assert!(directory("shell:AppsFolder").is_none());
        assert!(!local(Path::new(r"\\.\pipe\thing")));
    }
}
