//! Only remap standalone Start, Ctrl+Esc and three Windows shortcuts.
//! No keystroke buffers, text conversion or logging. All other combinations
//! (including Win+L, Win+R, Win+Tab and Win+Shift+S) pass through unchanged.
use super::*;
use std::{sync::mpsc, thread};
use windows::Win32::System::Threading::GetCurrentThreadId;
#[derive(Clone, Copy, Debug, Default)]
struct Modifiers {
    win: Option<VIRTUAL_KEY>,
    used: bool,
    consume: Option<VIRTUAL_KEY>,
    mask: bool,
    native_start: bool,
    native_folders: bool,
}
#[derive(Default, Clone, Copy, Debug)]
struct Route {
    action: usize,
    swallow: bool,
    mask_up: bool,
}
impl Modifiers {
    fn route(&mut self, key: VIRTUAL_KEY, down: bool, ctrl: bool, alt: bool, shift: bool) -> Route {
        let mut route = Route::default();
        if matches!(key, VK_LWIN | VK_RWIN) {
            if down {
                if let Some(held) = self.win {
                    if held != key {
                        self.used = true
                    }
                } else {
                    self.win = Some(key);
                    self.used = ctrl || alt || shift;
                    self.mask = false;
                }
            } else if self.win == Some(key) {
                if !self.used && !self.native_start {
                    route.action = START;
                }
                route.mask_up = (!self.used && !self.native_start) || self.mask;
                self.win = None;
                self.used = false;
                self.mask = false;
            }
            return route;
        }
        if self.consume == Some(key) {
            if !down {
                self.consume = None;
            }
            route.swallow = true;
            return route;
        }
        if !down {
            return route;
        }
        if self.win.is_some() {
            self.used = true;
            if !ctrl && !shift && !alt {
                route.action = match key {
                    VK_E if !self.native_folders => FINDER,
                    VK_I if !self.native_start => SETTINGS,
                    VK_S if !self.native_start => SEARCH,
                    _ => 0,
                };
                self.mask |= route.action != 0;
            }
        } else if key == VK_ESCAPE && ctrl && !alt && !shift && !self.native_start {
            route.action = START;
        }
        if route.action != 0 {
            route.swallow = true;
            self.consume = Some(key);
        }
        route
    }
}
const OUR_EVENT: usize = 0x4c55_4d41;
thread_local! {
    static MODS:Cell<Modifiers>=Cell::new(Modifiers::default());
    static DEST:Cell<isize>=const{Cell::new(0)};
}
fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}
fn release_win(key: VIRTUAL_KEY) -> bool {
    // Windows opens Start when it sees a bare Windows modifier released.
    // Release it as part of a neutral, non-text chord instead.
    let event = |vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                dwExtraInfo: OUR_EVENT,
                ..Default::default()
            },
        },
    };
    let neutral = VIRTUAL_KEY(0xe8);
    let events = [
        event(neutral, KEYBD_EVENT_FLAGS(0)),
        event(neutral, KEYEVENTF_KEYUP),
        event(key, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ];
    unsafe { SendInput(&events, size_of::<INPUT>() as i32) == 3 }
}
unsafe extern "system" fn filter(code: i32, msg: WPARAM, param: LPARAM) -> LRESULT {
    unsafe {
        if code == 0 && param.0 != 0 {
            let input = &*(param.0 as *const KBDLLHOOKSTRUCT);
            if input.dwExtraInfo != OUR_EVENT {
                let key = VIRTUAL_KEY(input.vkCode as u16);
                let mut state = MODS.get();
                if state.win.is_some()
                    || state.consume == Some(key)
                    || matches!(key, VK_LWIN | VK_RWIN | VK_ESCAPE)
                {
                    let down = matches!(msg.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                    let result = state.route(
                        key,
                        down,
                        is_down(VK_CONTROL),
                        is_down(VK_MENU),
                        is_down(VK_SHIFT),
                    );
                    MODS.set(state);
                    if result.action != 0 {
                        let hwnd = HWND(DEST.get() as *mut _);
                        let _ = PostMessageW(
                            Some(hwnd),
                            WM_COMMAND_SHELL,
                            WPARAM(result.action),
                            LPARAM(0),
                        );
                    }
                    if result.swallow || result.mask_up && release_win(key) {
                        return LRESULT(1);
                    }
                }
            }
        }
        CallNextHookEx(None, code, msg, param)
    }
}

pub(super) struct Keys {
    pub(super) mode: (bool, bool),
    tid: u32,
    thread: Option<thread::JoinHandle<()>>,
}
impl Keys {
    pub(super) fn install(owner: HWND, mode: (bool, bool)) -> TestResult<Self> {
        let hwnd = owner.0 as isize;
        let (tx, rx) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("Luma Start shortcuts".into())
            .spawn(move || unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                DEST.set(hwnd);
                MODS.set(Modifiers {
                    native_start: !mode.0,
                    native_folders: !mode.1,
                    ..Default::default()
                });
                let Ok(hook) = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(filter),
                    GetModuleHandleW(None).ok().map(Into::into),
                    0,
                ) else {
                    return;
                };
                if tx.send(GetCurrentThreadId()).is_ok() {
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&msg);
                        let _ = DispatchMessageW(&msg);
                    }
                }
                let _ = UnhookWindowsHookEx(hook);
            })?;
        let tid = rx.recv_timeout(Duration::from_secs(3))?;
        Ok(Self {
            mode,
            tid,
            thread: Some(thread),
        })
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = self.thread.take() {
            let _ = join.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_manager_and_start_can_be_chosen_independently() {
        for native_start in [false, true] {
            for native_folders in [false, true] {
                for (key, action) in [
                    (VK_E, if native_folders { 0 } else { FINDER }),
                    (VK_I, if native_start { 0 } else { SETTINGS }),
                ] {
                    let mut m = Modifiers {
                        native_folders,
                        native_start,
                        ..Default::default()
                    };
                    m.route(VK_LWIN, true, false, false, false);
                    let pressed = m.route(key, true, false, false, false);
                    assert_eq!(pressed.action, action);
                    assert_eq!(pressed.swallow, action != 0);
                    assert_eq!(
                        m.route(key, false, false, false, false).swallow,
                        action != 0
                    );
                    let up = m.route(VK_LWIN, false, false, false, false);
                    assert_eq!(up.action, 0);
                    assert_eq!(up.mask_up, action != 0);
                }
            }
        }
    }
    #[test]
    fn windows_key_only_remaps_intended_shortcuts() {
        let mut state = Modifiers::default();
        for win in [VK_LWIN, VK_RWIN] {
            assert!(!state.route(win, true, false, false, false).swallow);
            let a = state.route(win, false, false, false, false);
            assert!(a.mask_up && a.action == START);
            for (key, action) in [
                (VK_E, FINDER),
                (VK_I, SETTINGS),
                (VK_S, SEARCH),
                (VK_R, 0),
                (VK_L, 0),
                (VK_TAB, 0),
                (VK_D, 0),
            ] {
                state.route(win, true, false, false, false);
                let a = state.route(key, true, false, false, false);
                assert_eq!(a.action, action);
                assert_eq!(a.swallow, action != 0);
                assert_eq!(state.route(key, true, false, false, false).action, 0);
                assert_eq!(
                    state.route(key, false, false, false, false).swallow,
                    action != 0
                );
                let up = state.route(win, false, false, false, false);
                assert_eq!(up.action, 0);
                assert_eq!(up.mask_up, action != 0);
            }
            state.route(win, true, false, false, false);
            assert!(!state.route(VK_S, true, false, false, true).swallow);
            assert!(!state.route(win, false, false, false, false).mask_up);
        }
        assert_eq!(
            state.route(VK_ESCAPE, true, true, false, false).action,
            START
        );
        assert!(state.route(VK_ESCAPE, false, false, false, false).swallow);
        assert!(!state.route(VK_ESCAPE, true, true, false, true).swallow);
        assert!(state.win.is_none() && state.consume.is_none());
    }
}
