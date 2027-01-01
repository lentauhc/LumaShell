//! Let Explorer present the notification overflow. Only fall back to actual
//! application notification buttons if the shell has no overflow control.
//! No process lists, registry history, mouse injection or cross-process reads.
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::Com::*,
        UI::{Accessibility::*, HiDpi::*, WindowsAndMessaging::*},
    },
    core::{Result, w},
};

fn process(h: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut id)) };
    id
}
fn class_name(h: HWND) -> String {
    let mut name = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}
unsafe extern "system" fn child(h: HWND, l: LPARAM) -> windows::core::BOOL {
    if matches!(
        class_name(h).as_str(),
        "Windows.UI.Composition.DesktopWindowContentBridge" | "TrayNotifyWnd"
    ) {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
    }
    true.into()
}
fn overflow(pid: u32) -> Option<HWND> {
    unsafe {
        [
            w!("TopLevelWindowForOverflowXamlIsland"),
            w!("NotifyIconOverflowWindow"),
        ]
        .into_iter()
        .find_map(|name| {
            FindWindowW(name, None)
                .ok()
                .filter(|&h| process(h) == pid && IsWindowVisible(h).as_bool())
        })
    }
}

fn position(anchor: POINT, work: RECT, width: i32, height: i32) -> (i32, i32) {
    let left = work.left.saturating_add(8);
    let top = work.top.saturating_add(4);
    let right = work.right.saturating_sub(width + 8).max(left);
    let bottom = work.bottom.saturating_sub(height + 8).max(top);
    (
        anchor.x.saturating_sub(width / 2).clamp(left, right),
        anchor.y.clamp(top, bottom),
    )
}
fn place(pid: u32, anchor: POINT) -> Option<HWND> {
    let mut screen = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut screen).as_bool() {
            return overflow(pid);
        }
    }
    let start = Instant::now();
    let mut moved = None;
    // Explorer may first report the previous size, then resize on a DPI change.
    while start.elapsed() < Duration::from_millis(950) {
        if let Some(h) = overflow(pid) {
            let mut rc = RECT::default();
            if unsafe { GetWindowRect(h, &mut rc) }.is_ok() {
                let (w, hgt) = (rc.right - rc.left, rc.bottom - rc.top);
                if w > 0 && hgt > 0 {
                    let (x, y) = position(anchor, screen.rcWork, w, hgt);
                    if (rc.left - x).abs() <= 2 && (rc.top - y).abs() <= 2 {
                        if moved
                            .is_none_or(|at: Instant| at.elapsed() >= Duration::from_millis(105))
                        {
                            return Some(h);
                        }
                    } else {
                        let result = unsafe {
                            SetWindowPos(
                                h,
                                None,
                                x,
                                y,
                                0,
                                0,
                                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                            )
                        };
                        if result.is_err() {
                            return Some(h);
                        }
                        moved.get_or_insert_with(Instant::now);
                    }
                }
            }
        } else if moved.is_some() {
            // User already dismissed it. Never try to reopen the flyout.
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    overflow(pid)
}

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
enum Item {
    Chevron,
    Application,
}

fn identify(
    class: &str,
    auto: &str,
    name: &str,
    legacy: bool,
    glyph: bool,
    image: bool,
) -> Option<Item> {
    let label = name.trim().trim_end_matches(['.', '…']).to_lowercase();
    let first = label.split(['\r', '\n']).next().unwrap_or("").trim();
    let arrow = matches!(
        first,
        "показать скрытые значки"
            | "показать скрытые значки скрыть"
            | "показать скрытые значки показать"
            | "отобразить скрытые значки"
            | "показать скрытые значки панели задач"
            | "show hidden icons"
            | "show hidden icons hide"
            | "show hidden icons show"
            | "show hidden notification icons"
            | "show hidden system tray icons"
            | "приховані піктограми"
            | "показати приховані піктограми"
            | "показати приховані значки"
    );
    if legacy {
        return match class {
            "Button" if arrow || auto == "1502" => Some(Item::Chevron),
            "ToolbarWindow32" if !label.is_empty() => Some(Item::Application),
            _ => None,
        };
    }
    match class {
        "SystemTray.ChevronIconView" | "SystemTray.ChevronButton" => Some(Item::Chevron),
        "SystemTray.NormalButton" | "SystemTray.IconView"
            if arrow || glyph || auto == "Chevron" =>
        {
            Some(Item::Chevron)
        }
        "SystemTray.NotifyIconView" | "SystemTray.NotifyItemIcon" if !label.is_empty() => {
            Some(Item::Application)
        }
        "SystemTray.NormalButton" | "SystemTray.IconView" if image && !label.is_empty() => {
            Some(Item::Application)
        }
        _ => None,
    }
}

fn content(walker: &IUIAutomationTreeWalker, e: &IUIAutomationElement) -> (bool, bool) {
    let (mut glyph, mut image) = (false, false);
    unsafe {
        let mut next = walker.GetFirstChildElement(e);
        for _ in 0..12 {
            let Ok(node) = next else { break };
            let id = node.CurrentAutomationId().unwrap_or_default();
            let class = node.CurrentClassName().unwrap_or_default();
            // The XAML button and AutomationId are shared with emoji and
            // language controls. Match the actual chevron in the raw tree.
            if class == "TextBlock" && id == "InnerTextBlock" {
                glyph |= matches!(
                    node.CurrentName().unwrap_or_default().to_string().as_str(),
                    "\u{e971}" | "\u{e70e}" | "\u{e972}" | "\u{e70d}"
                );
            }
            image |= class == "Image"
                && matches!(
                    id.to_string().as_str(),
                    "NotifyItemIcon" | "NotifyIcon" | "IconImage"
                );
            next = walker.GetNextSiblingElement(&node);
        }
    }
    (glyph, image)
}

struct Entry {
    element: IUIAutomationElement,
    name: String,
    kind: Item,
    id: u64,
}

fn find(ui: &IUIAutomation, bar: HWND, pid: u32) -> Result<Vec<Entry>> {
    let mut roots = Vec::<HWND>::new();
    let mut out = Vec::new();
    unsafe {
        let _ = EnumChildWindows(
            Some(bar),
            Some(child),
            LPARAM(std::ptr::from_mut(&mut roots) as isize),
        );
        let walker = ui.RawViewWalker()?;
        let condition = ui.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &UIA_ButtonControlTypeId.0.into(),
        )?;
        for hwnd in roots {
            if process(hwnd) != pid {
                continue;
            }
            let legacy = class_name(hwnd) == "TrayNotifyWnd";
            let Ok(root) = ui.ElementFromHandle(hwnd) else {
                continue;
            };
            let Ok(nodes) = root.FindAll(TreeScope_Descendants, &condition) else {
                continue;
            };
            for i in 0..nodes.Length()?.min(512) {
                let Ok(e) = nodes.GetElement(i) else { continue };
                if e.CurrentProcessId().ok() != Some(pid as i32)
                    || !e.CurrentIsEnabled().unwrap_or_default().as_bool()
                {
                    continue;
                }
                let class = e.CurrentClassName().unwrap_or_default().to_string();
                if !legacy && !class.starts_with("SystemTray.") {
                    continue;
                }
                let auto = e.CurrentAutomationId().unwrap_or_default().to_string();
                let label = e.CurrentName().unwrap_or_default().to_string();
                let (arrow, image) = if matches!(
                    class.as_str(),
                    "SystemTray.NormalButton" | "SystemTray.IconView"
                ) {
                    content(&walker, &e)
                } else {
                    (false, false)
                };
                let Some(kind) = identify(&class, &auto, &label, legacy, arrow, image) else {
                    continue;
                };
                let name: String = label
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(90)
                    .collect();
                let mut hash = DefaultHasher::new();
                (pid, hwnd.0 as usize, i, &class, &name).hash(&mut hash);
                out.push(Entry {
                    element: e,
                    name,
                    kind,
                    id: hash.finish(),
                });
            }
        }
    }
    Ok(out)
}

fn invoke(entry: &Entry, pid: u32) -> Result<()> {
    unsafe {
        if process(GetShellWindow()) != pid || entry.element.CurrentProcessId()? != pid as i32 {
            return Err(E_FAIL.into());
        }
        if let Ok(pattern) = entry
            .element
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        {
            pattern.Invoke()
        } else {
            entry
                .element
                .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                )?
                .DoDefaultAction()
        }
    }
}
fn run() -> Result<bool> {
    let mut args = std::env::args().skip(1);
    let action = args.next();
    let anchor = POINT {
        x: args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
        y: args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
    };
    let ui: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    let bar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None)? };
    let pid = process(unsafe { GetShellWindow() });
    if pid == 0 || process(bar) != pid {
        return Ok(false);
    }
    let entries = find(&ui, bar, pid)?;
    let chevron = entries.iter().find(|e| e.kind == Item::Chevron);
    match action.as_deref() {
        Some("--open") if chevron.is_some() => {
            if overflow(pid).is_none()
                && let Some(button) = chevron
            {
                invoke(button, pid)?;
            }
            if place(pid, anchor).is_some() {
                println!("overflow");
                return Ok(true);
            }
            Ok(false)
        }
        Some("--open") | None | Some("--list") => {
            for entry in entries.iter().filter(|e| e.kind == Item::Application) {
                println!("{}\t{}", entry.id, entry.name);
            }
            if action.as_deref() != Some("--open") && chevron.is_some() {
                println!("overflow");
            }
            Ok(true)
        }
        Some(id) => {
            let Ok(id) = id.parse::<u64>() else {
                return Ok(false);
            };
            let Some(entry) = entries
                .iter()
                .find(|e| e.id == id && e.kind == Item::Application)
            else {
                return Ok(false);
            };
            invoke(entry, pid)?;
            Ok(true)
        }
    }
}
fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_non_notification_shell_controls() {
        for (class, label) in [
            ("SystemTray.ShowDesktopButton", "Show desktop"),
            ("SystemTray.AccentButton", "Power"),
            ("SystemTray.AccentButton", "Network"),
            ("SystemTray.OmniButtonCenter", "Volume"),
            ("SystemTray.OmniButtonLeft", "Часы"),
            ("SystemTray.AccentText", "Privacy"),
            ("SystemTray.NormalButton", "Индикатор ввода"),
            ("SystemTray.NormalButton", "Добавить эмодзи"),
            ("Taskbar.TaskListButton", "Show hidden icons"),
        ] {
            assert_eq!(
                identify(class, "SystemTrayIcon", label, false, false, false),
                None
            );
        }
    }

    #[test]
    fn native_chevron_in_modern_and_classic_trays() {
        for name in [
            "Show hidden icons",
            "Показать скрытые значки Скрыть",
            "Показать скрытые значки\nПоказать",
        ] {
            assert_eq!(
                identify(
                    "SystemTray.NormalButton",
                    "SystemTrayIcon",
                    name,
                    false,
                    false,
                    false
                ),
                Some(Item::Chevron)
            );
        }
        assert_eq!(
            identify(
                "SystemTray.NormalButton",
                "SystemTrayIcon",
                "Andere",
                false,
                true,
                false
            ),
            Some(Item::Chevron)
        );
        assert_eq!(
            identify("Button", "1502", "", true, false, false),
            Some(Item::Chevron)
        );
        assert_eq!(
            identify(
                "SystemTray.NormalButton",
                "SystemTrayIcon",
                "Messenger",
                false,
                false,
                true
            ),
            Some(Item::Application)
        );
        assert_eq!(
            identify(
                "SystemTray.NormalButton",
                "SystemTrayIcon",
                "",
                false,
                false,
                true
            ),
            None
        );
    }

    #[test]
    fn menu_position_clamps_to_the_clicked_monitor() {
        let work = RECT {
            left: -1440,
            top: -500,
            right: 0,
            bottom: 400,
        };
        assert_eq!(
            position(POINT { x: -1250, y: -480 }, work, 250, 135),
            (-1375, -480)
        );
        assert_eq!(
            position(POINT { x: -2, y: 400 }, work, 250, 135),
            (-258, 257)
        );
        assert_eq!(
            position(POINT { x: -1440, y: -540 }, work, 250, 135),
            (-1432, -496)
        );
    }
}
