//! Lifetime of a shell session. Explorer is kept alive. A second copy of this
//! program only waits for the owner's process handle and releases the bars.
//! It never relaunches the shell or changes a Windows logon policy.
use super::*;
use std::{
    os::windows::process::CommandExt,
    process::{Child, Command},
};
use windows::{
    Win32::{
        System::{Com::*, Threading::*},
        UI::Shell::*,
    },
    core::{HSTRING, Interface},
};

pub(super) fn class_of(hwnd: HWND) -> String {
    let mut name = [0u16; 160];
    let n = unsafe { GetClassNameW(hwnd, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}
pub(super) fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}
pub(super) fn trays() -> Vec<HWND> {
    let pid = pid_of(unsafe { GetShellWindow() });
    let mut result = Vec::new();
    if pid == 0 {
        return result;
    }
    unsafe {
        for name in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut prev = None;
            while let Ok(h) = FindWindowExW(None, prev, name, None) {
                if Some(h) == prev {
                    break;
                }
                prev = Some(h);
                if pid_of(h) == pid {
                    result.push(h);
                }
            }
        }
    }
    result
}
fn snapshot_hidden() -> Vec<HWND> {
    trays()
        .into_iter()
        .filter(|h| !unsafe { IsWindowVisible(*h) }.as_bool())
        .collect()
}
pub(super) fn reveal(exclude: &[HWND]) {
    for h in trays() {
        if !exclude.contains(&h) && !unsafe { IsWindowVisible(h) }.as_bool() {
            unsafe {
                let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            }
        }
    }
}
pub(super) fn conceal() {
    for h in trays() {
        if unsafe { IsWindowVisible(h) }.as_bool() {
            unsafe {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn other_name(pid: u32) -> HSTRING {
    HSTRING::from(format!(r"Local\LumaOtherBars2-{pid}"))
}
fn ready_name(pid: u32) -> HSTRING {
    HSTRING::from(format!(r"Local\LumaShellReady2-{pid}"))
}
pub(super) struct Guard {
    child: Child,
    prior: Vec<HWND>,
    other: Vec<OtherBar>,
    hiding_other: bool,
    other_event: Owned,
}
impl Guard {
    pub(super) fn start(hwnd: HWND, probe: bool) -> TestResult<Self> {
        let pid = std::process::id();
        let ready = Owned(unsafe { CreateEventW(None, true, false, &ready_name(pid))? });
        let prior = if probe { Vec::new() } else { snapshot_hidden() };
        let other = if probe { vec![] } else { other_bars() };
        let other_event = Owned(unsafe { CreateEventW(None, true, false, &other_name(pid))? });
        let mut child = Command::new(std::env::current_exe()?)
            .creation_flags(CREATE_NO_WINDOW.0)
            .arg(if probe { "--guard-test" } else { "--guard" })
            .arg(pid.to_string())
            .arg((hwnd.0 as usize).to_string())
            .spawn()?;
        if unsafe { WaitForSingleObject(ready.0, 5000) } != WAIT_OBJECT_0
            || child.try_wait()?.is_some()
        {
            return Err(
                "Не удалось запустить восстановление Windows. Рабочий стол оставлен без изменений."
                    .into(),
            );
        }
        Ok(Self {
            child,
            prior,
            other,
            hiding_other: false,
            other_event,
        })
    }
    pub(super) fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    pub(super) fn restore(&self) {
        reveal(&self.prior);
        if self.hiding_other {
            restore_others(&self.other);
        }
    }
}
pub fn watch(args: &[std::ffi::OsString], test: bool) -> TestResult {
    let parse = |i: usize| {
        args.get(i)
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
    };
    let pid = parse(1) as u32;
    let hwnd = HWND(parse(2) as *mut _);
    if pid == 0 || pid_of(hwnd) != pid || class_of(hwnd) != "Luma.Shell.Owner.2" {
        return Err("Unknown controller".into());
    }
    unsafe {
        let owner = Owned(OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )?);
        let mut buf = vec![0u16; 32768];
        let mut n = buf.len() as u32;
        QueryFullProcessImageNameW(
            owner.0,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut n,
        )?;
        if !std::env::current_exe()?
            .to_string_lossy()
            .eq_ignore_ascii_case(&String::from_utf16_lossy(&buf[..n as usize]))
        {
            return Err("Unknown executable".into());
        }
        let prior = if test { Vec::new() } else { snapshot_hidden() };
        let other = if test { vec![] } else { other_bars() };
        let other_event = Owned(CreateEventW(None, true, false, &other_name(pid))?);
        let ready = Owned(OpenEventW(EVENT_MODIFY_STATE, false, &ready_name(pid))?);
        if !test {
            RegisterHotKey(
                None,
                202,
                MOD_NOREPEAT | MOD_ALT | MOD_CONTROL,
                VK_BACK.0 as u32,
            )?;
        }
        SetEvent(ready.0)?;
        let mut leave = false;
        while !leave {
            let wait = MsgWaitForMultipleObjectsEx(
                Some(&[owner.0]),
                1000,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if wait == WAIT_OBJECT_0 || wait == WAIT_FAILED || !IsWindow(Some(hwnd)).as_bool() {
                break;
            }
            if !test {
                motion::native::opacity::watchdog(hwnd, pid);
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_HOTKEY && msg.wParam.0 == 202 {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    leave = true;
                }
                if msg.message == WM_QUIT {
                    leave = true;
                }
            }
        }
        if !test {
            let _ = UnregisterHotKey(None, 202);
            reveal(&prior);
            if WaitForSingleObject(other_event.0, 0) == WAIT_OBJECT_0 {
                restore_others(&other);
            }
            motion::native::opacity::recover(pid);
            folder_handler::recover(pid);
        }
    }
    Ok(())
}
pub fn restore() {
    unsafe {
        if let Ok(h) = FindWindowW(OWNER_CLASS, OWNER_TITLE) {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    // The guard preserves bars already hidden by the user's previous shell.
}
fn login_path() -> Option<PathBuf> {
    let dir = platform::known(&FOLDERID_Startup);
    dir.is_absolute().then(|| dir.join("Luma Shell.lnk"))
}
pub(super) fn at_login() -> bool {
    login_path().is_some_and(|p| {
        p.is_file()
            && platform::shortcut_target(&p).is_ok_and(|v| {
                std::env::current_exe()
                    .is_ok_and(|exe| exe.to_string_lossy().eq_ignore_ascii_case(&v))
            })
    })
}
/// Called only by the explicit "Start at sign-in" control in the shell settings.
pub(super) fn set_login(enable: bool) -> TestResult {
    let path = login_path().ok_or("Startup not found")?;
    if path.exists() && !at_login() {
        return Err("A different shortcut already exists".into());
    }
    if enable {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let exe = std::env::current_exe()?;
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            link.SetDescription(w!("Luma Shell"))?;
            let file: IPersistFile = link.cast()?;
            file.Save(&HSTRING::from(path.as_os_str()), true)?;
        }
    } else if at_login() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// A previously installed DockTaskbar can reserve both edges on the main
/// display. The opt-in switch only hides its full-width horizontal tools.
/// Never terminate that process or touch its widgets or settings.
#[derive(Clone, Copy)]
struct OtherBar {
    hwnd: HWND,
    pid: u32,
}
impl OtherBar {
    fn valid(self) -> bool {
        let h = self.hwnd;
        unsafe {
            if !IsWindow(Some(h)).as_bool()
                || pid_of(h) != self.pid
                || !class_of(h).starts_with("Qt")
            {
                return false;
            }
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, self.pid) else {
                return false;
            };
            let process = Owned(handle);
            let mut buf = vec![0u16; 32768];
            let mut n = buf.len() as u32;
            if QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut n,
            )
            .is_err()
            {
                return false;
            }
            Path::new(&String::from_utf16_lossy(&buf[..n as usize]))
                .file_name()
                .is_some_and(|v| v.eq_ignore_ascii_case("DockTaskbar.exe"))
        }
    }
}
unsafe extern "system" fn list_other(hwnd: HWND, lp: LPARAM) -> BOOL {
    unsafe {
        if IsWindowVisible(hwnd).as_bool()
            && class_of(hwnd).starts_with("Qt")
            && let Some(rc) = rect_of(hwnd)
        {
            let screen = monitor(hwnd).rcMonitor;
            if width(rc) * 10 >= width(screen) * 9
                && height(rc) > 9
                && height(rc) <= 150
                && ((rc.top - screen.top).abs() <= 10 || (rc.bottom - screen.bottom).abs() <= 10)
            {
                let bar = OtherBar {
                    hwnd,
                    pid: pid_of(hwnd),
                };
                if bar.valid() {
                    (&mut *(lp.0 as *mut Vec<OtherBar>)).push(bar);
                }
            }
        }
        true.into()
    }
}
fn other_bars() -> Vec<OtherBar> {
    let mut result = Vec::<OtherBar>::new();
    unsafe {
        let _ = EnumWindows(Some(list_other), LPARAM((&mut result as *mut _) as isize));
    }
    result
}
fn restore_others(items: &[OtherBar]) {
    for &item in items {
        if !unsafe { IsWindowVisible(item.hwnd) }.as_bool() && item.valid() {
            unsafe {
                let _ = ShowWindowAsync(item.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }
}
impl Guard {
    pub(super) fn found_other(&self) -> bool {
        !self.other.is_empty()
    }
    pub(super) fn manage_other(&mut self, hide: bool) {
        if !hide {
            if self.hiding_other {
                restore_others(&self.other);
                self.hiding_other = false;
                unsafe {
                    let _ = ResetEvent(self.other_event.0);
                }
            }
            return;
        }
        if !self.hiding_other {
            unsafe {
                if SetEvent(self.other_event.0).is_err() {
                    return;
                }
            }
        }
        for &bar in &self.other {
            if unsafe { IsWindowVisible(bar.hwnd) }.as_bool() && bar.valid() {
                unsafe {
                    let _ = ShowWindowAsync(bar.hwnd, SW_HIDE);
                }
            }
        }
        self.hiding_other = true;
    }
}
