//! Short developer smoke test of a real, reversible shell session. This file
//! isn't included in the release executable. It never installs autostart.
use super::*;
use std::fmt::Write;
use windows::Win32::System::SystemInformation::GetTickCount;
fn areas(list: &[Display]) -> Vec<RECT> {
    list.iter()
        .map(|d| unsafe {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let m = MonitorFromRect(&d.rect, MONITOR_DEFAULTTONEAREST);
            let _ = GetMonitorInfoW(m, &mut info);
            info.rcWork
        })
        .collect()
}
fn visible() -> Vec<(isize, bool)> {
    rescue::trays()
        .into_iter()
        .map(|h| (h.0 as isize, unsafe { IsWindowVisible(h) }.as_bool()))
        .collect()
}
fn idle() -> u32 {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetLastInputInfo(&mut info);
        GetTickCount().wrapping_sub(info.dwTime)
    }
}
fn pump_for(v: &mut Session, ms: u64) -> TestResult {
    let start = Instant::now();
    while start.elapsed().as_millis() < ms as u128 && !v.host.done {
        v.pump()?;
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}
fn focus_test_window(session: &mut Session) -> TestResult {
    let Some(v) = session.views.iter().find(|v| v.role == Client(Finder)) else {
        return Ok(());
    };
    let hwnd = v.hwnd;
    if unsafe { GetForegroundWindow() } == hwnd || idle() < 45000 {
        return Ok(());
    }
    let x = v.rc.left + ((v.rc.right - v.rc.left) * 3 / 4);
    let y = v.rc.bottom - 16;
    let target = POINT { x, y };
    let prior = pointer();
    if unsafe { WindowFromPoint(target) } != hwnd {
        return Ok(());
    }
    let click = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    unsafe {
        SetCursorPos(x, y)?;
        if pointer() == target && WindowFromPoint(target) == hwnd {
            SendInput(
                &[click(MOUSEEVENTF_LEFTDOWN), click(MOUSEEVENTF_LEFTUP)],
                size_of::<INPUT>() as i32,
            );
        }
        if pointer() == target {
            let _ = SetCursorPos(prior.x, prior.y);
        }
    }
    pump_for(session, 200)
}
fn actual_shortcut(v: &mut Session, keys: &[VIRTUAL_KEY], output: &mut String) -> TestResult {
    let fg = unsafe { GetForegroundWindow() };
    if !v.views.iter().any(|w| w.hwnd == fg)
        || [
            VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_SHIFT, VK_LBUTTON, VK_RBUTTON,
        ]
        .iter()
        .any(|&k| unsafe { GetAsyncKeyState(k.0 as i32) < 0 })
    {
        writeln!(output, "SKIP: shell not foreground or user holding key")?;
        return Ok(());
    }
    let event = |key: VIRTUAL_KEY, up: bool| {
        let mut flags = if up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        if matches!(key, VK_LWIN | VK_RWIN) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    };
    let events: Vec<_> = keys
        .iter()
        .map(|&k| event(k, false))
        .chain(keys.iter().rev().map(|&k| event(k, true)))
        .collect();
    let n = unsafe { SendInput(&events, size_of::<INPUT>() as i32) };
    pump_for(v, 385)?;
    let fg = unsafe { GetForegroundWindow() };
    let own = v.views.iter().find(|w| w.hwnd == fg).map(|w| w.role);
    writeln!(
        output,
        "Keys {keys:?} sent={n}, panel={:?}, front={own:?}, class={}, taskbars={:?}",
        v.host.state.panel,
        rescue::class_of(fg),
        visible()
    )?;
    Ok(())
}
pub(super) fn run(dir: &Path) -> TestResult {
    if unsafe { FindWindowW(OWNER_CLASS, OWNER_TITLE) }.is_ok() {
        return Err("already running".into());
    }
    std::fs::create_dir_all(dir)?;
    TESTING.set(false);
    let keys = std::env::args_os().any(|v| v == "--check-keys") && idle() > 45000;
    let screens = enumerate()?;
    let prior = visible();
    let areas_before = areas(&screens);
    let original = unsafe { GetForegroundWindow() };
    let mut output = format!("Before {prior:?} {areas_before:?}\n");
    let mut session = Session::new(Some(dir))?;
    session.host.state.pref.route_folders = false;
    session.start()?;
    let check = (|| -> TestResult {
        pump_for(&mut session, 950)?;
        writeln!(output, "Active {:?} {:?}", visible(), areas(&screens))?;
        for v in &session.views {
            let p = POINT {
                x: (v.rc.left + v.rc.right) / 2,
                y: if v.role == Dock {
                    v.rc.bottom - 40
                } else {
                    (v.rc.top + v.rc.bottom) / 2
                },
            };
            let h = unsafe { WindowFromPoint(p) };
            writeln!(
                output,
                "{:?} #{} at {:?} visible={} top-at-center={}",
                v.role,
                v.display,
                v.rc,
                unsafe { IsWindowVisible(v.hwnd) }.as_bool(),
                rescue::class_of(h)
            )?;
        }
        let mut z = unsafe { GetTopWindow(None) }.ok();
        let mut order = vec![];
        while let Some(h) = z {
            let class = rescue::class_of(h);
            if matches!(
                class.as_str(),
                "Progman" | "WorkerW" | "Luma.Shell.Desktop.2"
            ) && unsafe { IsWindowVisible(h) }.as_bool()
            {
                order.push((class, rect_of(h)));
            }
            z = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok();
        }
        writeln!(output, "bottom order {order:?}")?;
        if keys && idle() > 45000 && !session.host.done {
            session.command(FINDER);
            pump_for(&mut session, 250)?;
            focus_test_window(&mut session)?;
            actual_shortcut(&mut session, &[VK_LWIN], &mut output)?;
            actual_shortcut(&mut session, &[VK_LWIN], &mut output)?;
            actual_shortcut(&mut session, &[VK_LWIN, VK_I], &mut output)?;
            actual_shortcut(&mut session, &[VK_LWIN, VK_E], &mut output)?;
            actual_shortcut(&mut session, &[VK_LWIN, VK_S], &mut output)?;
            actual_shortcut(&mut session, &[VK_ESCAPE], &mut output)?;
            actual_shortcut(&mut session, &[VK_CONTROL, VK_ESCAPE], &mut output)?;
            if session.host.state.panel != Panel::Closed {
                session.host.state.dismiss();
                pump_for(&mut session, 125)?;
            }
            writeln!(output, "Win key left down = {}", unsafe {
                GetAsyncKeyState(VK_LWIN.0 as i32) < 0
            })?;
        }
        if std::env::args_os().any(|v| v == "--check-route") && !session.host.done && idle() > 45000
        {
            let fixture =
                std::path::absolute(dir)?.join(format!("Finder-route-{}", std::process::id()));
            std::fs::create_dir(&fixture)?;
            session.host.state.pref.route_folders = true;
            let invoked = platform::invoke(
                &fixture.to_string_lossy(),
                &session.host.state.programs,
                session.host.hwnd,
            );
            pump_for(&mut session, 2400)?;
            writeln!(
                output,
                "Directory redirect invoked={invoked} path-match={} active={:?} class={}",
                session.host.state.finder.path == fixture,
                session.host.state.active(),
                rescue::class_of(unsafe { GetForegroundWindow() })
            )?;
        }
        if std::env::args_os().any(|v| v == "--settle") {
            pump_for(&mut session, 6000)?;
        }
        let frames = session.redraws;
        let start = Instant::now();
        let before = process_seconds();
        pump_for(&mut session, 1400)?;
        writeln!(
            output,
            "Idle {} paints / {:.2}s, cpu {:.2}%, ready={}",
            session.redraws - frames,
            start.elapsed().as_secs_f32(),
            (process_seconds() - before) * 100. / start.elapsed().as_secs_f64(),
            session.host.state.loaded
        )?;
        Ok(())
    })();
    let ours = session
        .views
        .iter()
        .any(|v| v.hwnd == unsafe { GetForegroundWindow() });
    drop(session);
    if ours && !original.is_invalid() {
        unsafe {
            let _ = SetForegroundWindow(original);
        }
    }
    std::thread::sleep(Duration::from_millis(500));
    let restored = visible();
    let after = areas(&screens);
    writeln!(
        output,
        "After {restored:?} {after:?}\nRestored bars={} area={}",
        prior == restored,
        areas_before == after
    )?;
    std::fs::write(dir.join("live-check.txt"), &output)?;
    println!("{output}");
    check
}
