//! Classify the foremost ordinary application independently on each display.
use super::*;

pub(super) fn client_rect(h: HWND) -> Option<RECT> {
    let mut client = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        GetClientRect(h, &mut client).ok()?;
        if !ClientToScreen(h, &mut origin).as_bool() {
            return None;
        }
    }
    Some(at(origin.x, origin.y, width(client), height(client)))
}

pub(super) fn covers(r: RECT, d: Display, style: WINDOW_STYLE) -> bool {
    // Maximizing targets the work area. Invisible resize borders can extend
    // past it, so only count a borderless client covering the physical display.
    let m = d.rect;
    !style.contains(WS_CAPTION)
        && !style.contains(WS_THICKFRAME)
        && r.left <= m.left
        && r.top <= m.top
        && r.right >= m.right
        && r.bottom >= m.bottom
}

pub(super) fn monitors(
    screens: &[Display],
    tasks: &[platform::Task],
    fg: HWND,
    views: &[View],
) -> Vec<bool> {
    let mut hidden = vec![false; screens.len()];
    let mut seen = vec![false; screens.len()];
    if let Some(v) = views
        .iter()
        .find(|v| v.hwnd == fg && matches!(v.role, Client(_) | Desktop))
    {
        seen[v.display] = true;
    }
    // Foreground may be a borderless player without a taskbar entry.
    let actual = (!fg.is_invalid() && !views.iter().any(|v| v.hwnd == fg)).then_some(fg);
    let windows = actual.into_iter().chain(
        tasks
            .iter()
            .map(|t| HWND(t.hwnd as *mut _))
            .filter(|h| *h != fg),
    );
    for h in windows {
        if seen.iter().all(|v| *v) {
            break;
        }
        if !unsafe { IsWindowVisible(h) }.as_bool() || unsafe { IsIconic(h) }.as_bool() {
            continue;
        }
        if unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } & WS_EX_NOACTIVATE.0 as isize != 0 {
            continue;
        }
        let Some(rc) = client_rect(h) else { continue };
        if width(rc) < 64 || height(rc) < 64 {
            continue;
        }
        let mut cloak = 0u32;
        if unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloak as *mut u32).cast(), 4) }
            .is_ok()
            && cloak != 0
        {
            continue;
        }
        if matches!(
            rescue::class_of(h).as_str(),
            "WorkerW"
                | "Progman"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Luma.Desktop.Window.1"
        ) {
            continue;
        }
        let style = WINDOW_STYLE(unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32);
        for (i, d) in screens.iter().copied().enumerate() {
            if seen[i] {
                continue;
            }
            let m = d.rect;
            let fills = covers(rc, d, style);
            let x = (m.left + m.right) / 2;
            let y = (m.top + m.bottom) / 2;
            if fills || rc.left <= x && rc.right > x && rc.top <= y && rc.bottom > y {
                seen[i] = true;
                hidden[i] = fills;
            }
        }
    }
    hidden
}
#[cfg(test)]
mod tests {
    use super::*;
    const MAIN: Display = Display {
        rect: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96,
        primary: true,
    };

    #[test]
    fn maximized_and_near_fullscreen_keep_bars() {
        assert!(!covers(at(0, 0, 1920, 1032), MAIN, WS_POPUP | WS_MAXIMIZE));
        assert!(!covers(
            at(-8, 20, 1936, 1008),
            MAIN,
            WS_OVERLAPPEDWINDOW | WS_MAXIMIZE
        ));
        assert!(!covers(at(0, 0, 1914, 1074), MAIN, WS_POPUP));
        assert!(!covers(at(0, 1, 1920, 1079), MAIN, WS_POPUP));
        assert!(!covers(at(0, 28, 1920, 966), MAIN, WS_POPUP));
    }

    #[test]
    fn decorated_windows_keep_bars_even_if_oversized() {
        assert!(!covers(MAIN.rect, MAIN, WS_CAPTION));
        assert!(!covers(
            at(-8, -8, 1936, 1096),
            MAIN,
            WS_THICKFRAME | WS_MAXIMIZE
        ));
    }

    #[test]
    fn fullscreen_only_affects_covered_displays() {
        let main = Display { dpi: 144, ..MAIN };
        let left = Display {
            rect: at(-1920, 0, 1920, 1080),
            primary: false,
            ..main
        };
        assert!(covers(main.rect, main, WS_POPUP));
        assert!(covers(left.rect, left, WS_POPUP));
        assert!(!covers(left.rect, main, WS_POPUP));
        assert!(!covers(main.rect, left, WS_POPUP));
        assert!(covers(at(-1920, 0, 3840, 1080), main, WS_POPUP));
        assert!(covers(at(-1920, 0, 3840, 1080), left, WS_POPUP));
    }
}
