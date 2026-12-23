//! Query Explorer's actual notification buttons, even when Luma hides the taskbar.
//! Use the accessibility provider instead of reading another process's memory.
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

unsafe extern "system" fn child(h: HWND, l: LPARAM) -> windows::core::BOOL {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    let class = String::from_utf16_lossy(&b[..n as usize]);
    if matches!(
        class.as_str(),
        "Windows.UI.Composition.DesktopWindowContentBridge" | "TrayNotifyWnd"
    ) {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
    }
    true.into()
}
fn overflow() -> Option<HWND> {
    unsafe {
        [
            w!("TopLevelWindowForOverflowXamlIsland"),
            w!("NotifyIconOverflowWindow"),
        ]
        .into_iter()
        .find_map(|name| {
            FindWindowW(name, None)
                .ok()
                .filter(|&h| IsWindowVisible(h).as_bool())
        })
    }
}
fn place(x: i32, y: i32) {
    for _ in 0..14 {
        std::thread::sleep(Duration::from_millis(25));
        if let Some(h) = overflow() {
            let mut r = RECT::default();
            unsafe {
                let mut screen = RECT::default();
                let _ = SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    Some(std::ptr::addr_of_mut!(screen).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                );
                if GetWindowRect(h, &mut r).is_ok() {
                    let width = r.right - r.left;
                    let px = if x >= screen.left && x < screen.right {
                        (x - width / 2)
                            .min(screen.right - width - 8)
                            .max(screen.left + 8)
                    } else {
                        x - width / 2
                    };
                    let _ = SetWindowPos(
                        h,
                        None,
                        px,
                        y,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                    );
                }
            }
            return;
        }
    }
}
fn run() -> Result<bool> {
    let mut args = std::env::args().skip(1);
    let wanted = args.next().map(|s| s.parse::<u64>().unwrap_or_default());
    let x = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let y = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let bar = FindWindowW(w!("Shell_TrayWnd"), None)?;
        let mut all = Vec::<HWND>::new();
        let _ = EnumChildWindows(
            Some(bar),
            Some(child),
            LPARAM((&mut all as *mut Vec<HWND>) as isize),
        );
        let mut count = 0;
        for h in all {
            let Ok(root) = ui.ElementFromHandle(h) else {
                continue;
            };
            let Ok(items) = root.FindAll(TreeScope_Descendants, &ui.CreateTrueCondition()?) else {
                continue;
            };
            for i in 0..items.Length()? {
                let Ok(e) = items.GetElement(i) else { continue };
                let class = e.CurrentClassName().unwrap_or_default().to_string();
                let legacy = root.CurrentClassName().unwrap_or_default() == "TrayNotifyWnd";
                if !class.starts_with("SystemTray.")
                    && !(legacy && e.CurrentControlType().ok() == Some(UIA_ButtonControlTypeId))
                {
                    continue;
                }
                if class == "SystemTray.ShowDesktopButton" {
                    continue;
                }
                let Ok(label) = e.CurrentName() else { continue };
                let name = label
                    .to_string()
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .replace('\t', " ");
                if name.is_empty() {
                    continue;
                }
                let mut hash = DefaultHasher::new();
                (i, &class, &name).hash(&mut hash);
                let id = hash.finish();
                if wanted == Some(id) {
                    if let Ok(p) =
                        e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    {
                        p.Invoke()?;
                    } else {
                        e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                            UIA_LegacyIAccessiblePatternId,
                        )?
                        .DoDefaultAction()?;
                    }
                    place(x, y);
                    return Ok(true);
                }
                if wanted.is_none() {
                    println!("{id}\t{name}");
                }
                count += 1;
            }
            if count > 0 {
                break;
            }
        }
        Ok(wanted.is_none() && count > 0)
    }
}
fn main() {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            std::process::exit(2);
        }
        let ok = run().unwrap_or(false);
        CoUninitialize();
        if !ok {
            std::process::exit(1);
        }
    }
}
