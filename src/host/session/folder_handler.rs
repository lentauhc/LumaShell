//! Direct ShellExecute routing for this session. Register a separate verb for
//! filesystem folders only. Never overwrite another file manager's choice.
use super::*;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::{
    System::Registry::*,
    UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify},
};

const CLASSES: [&str; 2] = [
    r"Software\Classes\Directory\shell",
    r"Software\Classes\Drive\shell",
];
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}
impl Key {
    fn open(root: HKEY, name: &str) -> Option<Self> {
        let mut key = HKEY::default();
        unsafe {
            RegOpenKeyExW(
                root,
                &HSTRING::from(name),
                None,
                KEY_READ | KEY_WRITE,
                &mut key,
            )
        }
        .ok()
        .ok()?;
        Some(Self(key))
    }
    fn create(root: HKEY, name: &str) -> Option<(Self, bool)> {
        let mut key = HKEY::default();
        let mut disposition = REG_CREATE_KEY_DISPOSITION::default();
        unsafe {
            RegCreateKeyExW(
                root,
                &HSTRING::from(name),
                None,
                None,
                REG_OPTION_VOLATILE,
                KEY_READ | KEY_WRITE,
                None,
                &mut key,
                Some(&mut disposition),
            )
        }
        .ok()
        .ok()?;
        Some((Self(key), disposition == REG_CREATED_NEW_KEY))
    }
    fn vacant(&self) -> bool {
        unsafe { RegQueryValueExW(self.0, None, None, None, None, None) == ERROR_FILE_NOT_FOUND }
    }
    fn put(&self, value: &str) -> bool {
        let bytes: Vec<u8> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        unsafe { RegSetValueExW(self.0, None, None, REG_SZ, Some(&bytes)).is_ok() }
    }
    fn matches(&self, value: &str) -> bool {
        let mut bytes: Vec<u8> = vec![0; (value.encode_utf16().count() + 1) * 2];
        let mut len = bytes.len() as u32;
        let mut kind = REG_VALUE_TYPE::default();
        (unsafe {
            RegQueryValueExW(
                self.0,
                None,
                None,
                Some(&mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&mut len),
            )
            .is_ok()
        }) && kind == REG_SZ
            && len as usize == bytes.len()
            && bytes
                .into_iter()
                .eq(value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes))
    }
    fn erase(&self, value: &str) -> bool {
        self.matches(value) && unsafe { RegDeleteValueW(self.0, None).is_ok() }
    }
    fn remove_empty(self, parent: HKEY, name: &str) {
        let (mut sub, mut values) = (0, 0);
        let ok = unsafe {
            RegQueryInfoKeyW(
                self.0,
                None,
                None,
                None,
                Some(&mut sub),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            )
            .is_ok()
        };
        if ok && sub == 0 && values == 0 {
            drop(self);
            unsafe {
                let _ = RegDeleteKeyW(parent, &HSTRING::from(name));
            }
        }
    }
}
fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    // A suffix after %1 keeps a drive root's trailing backslash from
    // escaping the closing quote in Windows argument parsing.
    let name = exe.to_str()?;
    if name.contains('%') || name.contains('"') {
        return None;
    }
    Some(format!(r#""{name}" --open-directory "%1\.""#))
}
fn install(name: &str, owner: u32, command: &str) -> bool {
    let Some((base, new)) = Key::create(HKEY_CURRENT_USER, name) else {
        return false;
    };
    if !base.vacant() {
        return false;
    }
    let verb = format!("LumaFinder{owner}");
    let Some((action, true)) = Key::create(base.0, &verb) else {
        return false;
    };
    let Some((cmd, true)) = Key::create(action.0, "command") else {
        action.remove_empty(base.0, &verb);
        return false;
    };
    let label = if new { "Finder" } else { "Open in Finder" };
    if action.put(label) && cmd.put(command) && base.vacant() && base.put(&verb) {
        return true;
    }
    cmd.erase(command);
    cmd.remove_empty(action.0, "command");
    action.erase(label);
    action.remove_empty(base.0, &verb);
    if new {
        base.remove_empty(HKEY_CURRENT_USER, name)
    }
    false
}
fn release(name: &str, owner: u32, command: &str) -> bool {
    let Some(base) = Key::open(HKEY_CURRENT_USER, name) else {
        return false;
    };
    let verb = format!("LumaFinder{owner}");
    let Some(action) = Key::open(base.0, &verb) else {
        return false;
    };
    let Some(cmd) = Key::open(action.0, "command") else {
        return false;
    };
    if !cmd.matches(command) {
        return false;
    }
    let changed = base.erase(&verb);
    if base.matches(&verb) {
        return false;
    }
    cmd.erase(command);
    cmd.remove_empty(action.0, "command");
    let new = action.erase("Finder");
    if !new {
        action.erase("Open in Finder");
    }
    action.remove_empty(base.0, &verb);
    if new {
        base.remove_empty(HKEY_CURRENT_USER, name)
    }
    changed
}
fn notify() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}
pub(super) fn recover(owner: u32) {
    if let Some(cmd) = command() {
        let mut changed = false;
        for name in CLASSES {
            changed |= release(name, owner, &cmd);
        }
        if changed {
            notify()
        }
    }
}

#[derive(Default)]
pub(super) struct Registration(bool);
impl Registration {
    pub(super) fn set(&mut self, on: bool) {
        if on == self.0 {
            return;
        }
        self.0 = on;
        let pid = std::process::id();
        if !on {
            recover(pid);
            return;
        }
        if let Some(cmd) = command() {
            let mut changed = false;
            for name in CLASSES {
                changed |= install(name, pid, &cmd);
            }
            if changed {
                notify()
            }
        }
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.set(false)
    }
}
pub(super) fn open_native(path: &Path) -> bool {
    if !path.as_os_str().is_empty()
        && (!path.is_absolute() || path.as_os_str().encode_wide().any(|c| c == 0))
    {
        return false;
    }
    let exe = platform::known(&windows::Win32::UI::Shell::FOLDERID_Windows).join("explorer.exe");
    if !exe.is_absolute() {
        return false;
    }
    let mut launch = std::process::Command::new(exe);
    if !path.as_os_str().is_empty() {
        launch.arg(path);
    }
    launch.spawn().is_ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_resolves_the_temporary_default_command() {
        use windows::{
            Win32::UI::Shell::{ASSOCF_INIT_FIXED_PROGID, ASSOCSTR_COMMAND, AssocQueryStringW},
            core::PWSTR,
        };
        let pid = std::process::id();
        let class = format!("Luma.Test.Folder.{pid}");
        let root = format!(r"Software\Classes\{class}");
        let name = format!(r"{root}\shell");
        let expected = command().unwrap();
        let (base, true) = Key::create(HKEY_CURRENT_USER, &root).unwrap() else {
            panic!()
        };
        assert!(install(&name, pid, &expected));
        let mut buffer = vec![0u16; 32768];
        let mut len = buffer.len() as u32;
        let result = unsafe {
            AssocQueryStringW(
                ASSOCF_INIT_FIXED_PROGID,
                ASSOCSTR_COMMAND,
                &HSTRING::from(class),
                None,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut len,
            )
        };
        assert!(release(&name, pid, &expected));
        base.remove_empty(HKEY_CURRENT_USER, &root);
        result.ok().unwrap();
        let end = buffer.iter().position(|&c| c == 0).unwrap();
        assert_eq!(String::from_utf16(&buffer[..end]).unwrap(), expected);
    }
    #[test]
    fn temporary_verb_is_reversible_and_respects_other_managers() {
        let pid = std::process::id();
        let name = format!(r"Software\Luma-Test-Folders-{pid}");
        let command = command().unwrap();
        assert!(install(&name, pid, &command));
        assert!(!release(&name, pid + 1, &command));
        assert!(!release(&name, pid, "wrong"));
        assert!(release(&name, pid, &command));
        assert!(Key::open(HKEY_CURRENT_USER, &name).is_none());
        let (base, true) = Key::create(HKEY_CURRENT_USER, &name).unwrap() else {
            panic!()
        };
        assert!(base.put("ThirdParty"));
        assert!(!install(&name, pid, &command));
        assert!(base.erase("ThirdParty"));
        assert!(install(&name, pid, &command));
        assert!(base.put("Changed"));
        assert!(!release(&name, pid, &command));
        assert!(base.erase("Changed"));
        base.remove_empty(HKEY_CURRENT_USER, &name);
    }
}
