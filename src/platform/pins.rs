//! Use only named, visible actions in Explorer's own menus. The registry
//! and shortcut directory are read-only hints, never a source of commands.
use super::*;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Variant::VARIANT};
use windows::core::BSTR;

const QUICK: &str = "shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}";

#[derive(Debug)]
pub enum Request {
    Taskbar { target: String, pin: bool },
    ReadFolders,
    Folder { path: PathBuf, pin: bool },
}
pub enum Answer {
    Taskbar(bool),
    Folders(Option<Vec<PathBuf>>),
    Folder { path: PathBuf, pin: bool, ok: bool },
}

#[derive(PartialEq, Debug, Clone, Copy)]
enum Verb {
    PinApp,
    UnpinApp,
    PinFolder,
    UnpinFolder,
}

fn normalized(label: &str) -> String {
    label.trim().replace('&', "").to_lowercase()
}
fn localized(id: u32) -> Option<String> {
    let mut buf = [0u16; 128];
    unsafe {
        let module = GetModuleHandleW(w!("shell32.dll")).ok()?;
        let n = LoadStringW(
            Some(module.into()),
            id,
            PWSTR(buf.as_mut_ptr()),
            buf.len() as i32,
        );
        (n > 0 && n < buf.len() as i32 - 1)
            .then(|| normalized(&String::from_utf16_lossy(&buf[..n as usize])))
    }
}
struct Labels([(Verb, Option<String>, &'static str, &'static str); 4]);
impl Labels {
    fn new() -> Self {
        use Verb::*;
        Self([
            (
                PinApp,
                localized(5386),
                "pin to taskbar",
                "закрепить на панели задач",
            ),
            (
                UnpinApp,
                localized(5387),
                "unpin from taskbar",
                "открепить от панели задач",
            ),
            (
                PinFolder,
                localized(51601),
                "pin to quick access",
                "закрепить на панели быстрого доступа",
            ),
            (
                UnpinFolder,
                localized(51605),
                "unpin from quick access",
                "открепить от панели быстрого доступа",
            ),
        ])
    }
    fn identify(&self, label: &str) -> Option<Verb> {
        let name = normalized(label);
        if name.is_empty() {
            return None;
        }
        self.0
            .iter()
            .find(|(_, local, en, ru)| local.as_ref() == Some(&name) || name == *en || name == *ru)
            .map(|a| a.0)
    }
    fn offered(&self, item: &FolderItem, folder: bool) -> Option<(Verb, FolderItemVerb)> {
        unsafe {
            let verbs = item.Verbs().ok()?;
            for i in 0..verbs.Count().ok()?.clamp(0, 256) {
                let Ok(v) = verbs.Item(&VARIANT::from(i)) else {
                    continue;
                };
                let Ok(label) = v.Name() else { continue };
                if let Some(action) = self.identify(&label.to_string())
                    && matches!(action, Verb::PinFolder | Verb::UnpinFolder) == folder
                {
                    return Some((action, v));
                }
            }
        }
        None
    }
}

// Obtain the menu from the desktop Shell view. A standalone FolderItem
// often doesn't have the same taskbar options as the user's desktop.
fn desktop() -> Result<IShellDispatch> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(
            &ShellWindows,
            None,
            CLSCTX_LOCAL_SERVER | CLSCTX_INPROC_SERVER,
        )?;
        let zero = VARIANT::from(0i32);
        let web: IWebBrowser2 = windows
            .FindWindowSW(&zero, &zero, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?
            .cast()?;
        let view: IShellFolderViewDual = web.Document()?.cast()?;
        view.Application()?.cast()
    }
}
fn item(shell: &IShellDispatch, target: &str) -> Option<FolderItem> {
    let (folder, name) = if let Some(key) = target.strip_prefix("shell:AppsFolder\\") {
        ("shell:AppsFolder", key)
    } else {
        let p = Path::new(target);
        if !p.is_absolute() {
            return None;
        }
        (p.parent()?.to_str()?, p.file_name()?.to_str()?)
    };
    if name.is_empty() {
        return None;
    }
    unsafe {
        shell
            .NameSpace(&VARIANT::from(folder))
            .ok()?
            .ParseName(&BSTR::from(name))
            .ok()
    }
}
fn folders(shell: &IShellDispatch) -> Option<Vec<(PathBuf, FolderItem)>> {
    unsafe {
        let all = shell.NameSpace(&VARIANT::from(QUICK)).ok()?.Items().ok()?;
        let mut entries = Vec::new();
        for i in 0..all.Count().ok()?.clamp(0, 512) {
            let it = all.Item(&VARIANT::from(i)).ok()?;
            if it.IsFolder().ok()?.0 == 0 {
                continue;
            }
            let path = PathBuf::from(it.Path().ok()?.to_string());
            if path.is_absolute() {
                entries.push((path, it));
            }
        }
        Some(entries)
    }
}
fn home_pin(item: &FolderItem) -> Option<bool> {
    // Newer Explorer versions expose this flag directly. Reading it avoids
    // loading a separate context menu and all its shell extensions per row.
    unsafe {
        let property = item
            .cast::<FolderItem2>()
            .ok()?
            .ExtendedProperty(&BSTR::from("System.Home.IsPinned"))
            .ok()?;
        if property.Anonymous.Anonymous.vt != windows::Win32::System::Variant::VT_BOOL {
            return None;
        }
        bool::try_from(&property).ok()
    }
}
fn read_folders() -> Option<Vec<PathBuf>> {
    let shell: IShellDispatch =
        unsafe { CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER).ok()? };
    let labels = Labels::new();
    let mut out = Vec::new();
    let mut recognized = false;
    let entries = folders(&shell)?;
    if entries.is_empty() {
        return Some(out);
    }
    for (path, it) in entries {
        if let Some(pin) = home_pin(&it).or_else(|| {
            labels
                .offered(&it, true)
                .map(|(v, _)| v == Verb::UnpinFolder)
        }) {
            recognized = true;
            if pin {
                out.push(path);
            }
        }
    }
    recognized.then_some(out)
}

fn perform(item: Option<FolderItem>, wanted: Verb) -> bool {
    let Some(item) = item else {
        return false;
    };
    let folders = matches!(wanted, Verb::PinFolder | Verb::UnpinFolder);
    let Some((offered, command)) = Labels::new().offered(&item, folders) else {
        return false;
    };
    // The inverse command is offered when the requested state already exists.
    offered != wanted || (!cfg!(test) && unsafe { command.DoIt().is_ok() })
}

// Some verbs return before Explorer has updated its model, or return success
// after a cancelled confirmation. Re-check on the worker, never on the UI thread.
// Only read state here. Retrying a verb could undo a successful pin.
fn confirmed(mut check: impl FnMut() -> bool) -> bool {
    for delay in [0, 90, 240, 600] {
        if delay > 0 {
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }
        if check() {
            return true;
        }
    }
    false
}

fn set_taskbar(target: &str, pin: bool) -> bool {
    let Ok(shell) = desktop() else {
        return false;
    };
    let wanted = if pin { Verb::PinApp } else { Verb::UnpinApp };
    if !perform(item(&shell, target), wanted) {
        return false;
    }
    let labels = Labels::new();
    confirmed(|| {
        if let Some(it) = item(&shell, target) {
            return labels.offered(&it, false).is_some_and(|(v, _)| v != wanted);
        }
        // For an unpinned .lnk the old menu no longer exists.
        let p = Path::new(target);
        !pin && p.is_absolute()
            && p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            && matches!(p.try_exists(), Ok(false))
    })
}
pub fn execute(request: Request) -> Answer {
    match request {
        Request::ReadFolders => Answer::Folders(read_folders()),
        Request::Taskbar { target, pin } => Answer::Taskbar(set_taskbar(&target, pin)),
        Request::Folder { path, pin } => {
            let it = desktop().ok().and_then(|shell| {
                if pin {
                    item(&shell, path.to_str()?)
                } else {
                    folders(&shell)?
                        .into_iter()
                        .find(|(p, _)| crate::model::same_folder(p, &path))
                        .map(|v| v.1)
                }
            });
            let ok = perform(
                it,
                if pin {
                    Verb::PinFolder
                } else {
                    Verb::UnpinFolder
                },
            );
            let ok = ok
                && confirmed(|| {
                    read_folders().is_some_and(|paths| {
                        paths.iter().any(|p| crate::model::same_folder(p, &path)) == pin
                    })
                });
            Answer::Folder { path, pin, ok }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pins_only_match_the_corresponding_shell_commands() {
        let names = Labels::new();
        assert_eq!(
            names.identify("&Закрепить на панели задач"),
            Some(Verb::PinApp)
        );
        assert_eq!(names.identify("Unpin from &taskbar"), Some(Verb::UnpinApp));
        assert_eq!(
            names.identify("Открепить от панели &быстрого доступа"),
            Some(Verb::UnpinFolder)
        );
        for other in [
            "",
            "Удалить",
            "Pin to Start",
            "Remove from Quick access",
            "Unpin from Start",
        ] {
            assert_eq!(names.identify(other), None);
        }
    }
    #[test]
    #[ignore = "read-only inspection of the interactive user's Explorer menus"]
    fn explorer_pin_menus_read_only() {
        let _apt = Apartment::new().unwrap();
        let shell = desktop().unwrap();
        let labels = Labels::new();
        let at = std::time::Instant::now();
        let pins = read_folders().expect("unknown Quick Access namespace");
        println!("Folder scan {}ms", at.elapsed().as_millis());
        for (path, it) in folders(&shell).unwrap() {
            if let Some((verb, _)) = labels.offered(&it, true) {
                assert_eq!(
                    pins.contains(&path),
                    verb == Verb::UnpinFolder,
                    "Quick access mismatch"
                );
            }
        }
        assert!(pins.iter().all(|p| p.is_absolute()));
        let mut available = [0; 2];
        let apps = programs().unwrap();
        for (link, _) in &apps {
            let idx = link.pin_rank.is_some() as usize;
            if available[idx] >= 2 {
                continue;
            }
            if let Some(it) = item(&shell, &link.target)
                && let Some((v, _)) = labels.offered(&it, false)
                && v == [Verb::PinApp, Verb::UnpinApp][idx]
            {
                available[idx] += 1;
            }
            if available == [2, 2] {
                break;
            }
        }
        println!(
            "Available commands {available:?}, pinned folders {}",
            pins.len()
        );
        assert_ne!(available[0], 0);
        if apps.iter().any(|(l, _)| l.pin_rank.is_some()) {
            assert_ne!(available[1], 0);
        }
    }
}
