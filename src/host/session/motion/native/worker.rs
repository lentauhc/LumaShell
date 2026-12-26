//! Move and animate on a private message queue. WinEvents only mark the latest
//! HWND dirty. A burst of mouse moves never queues a backlog of rendered frames.
use super::*;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
};
use windows::Win32::System::Threading::GetCurrentThreadId;

#[derive(Clone, PartialEq)]
struct Config {
    enabled: bool,
    strength: u8,
    screens: Vec<Display>,
}
struct Running {
    tid: Arc<AtomicU32>,
    change: mpsc::Sender<Config>,
    thread: thread::JoinHandle<()>,
}
impl Running {
    fn start(
        owner: HWND,
        cfg: Config,
        input: impl Fn() -> (HWND, bool) + Send + 'static,
    ) -> Option<Self> {
        let (change, rx) = mpsc::channel();
        let id = Arc::new(AtomicU32::new(0));
        let tid = id.clone();
        let owner = owner.0 as usize;
        let thread = thread::Builder::new()
            .name("Luma Jelly".into())
            .spawn(move || {
                let mut msg = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    id.store(GetCurrentThreadId(), Ordering::Release);
                }
                let Some(plugins) = plugins::Plugins::for_jelly() else {
                    return;
                };
                let mut cfg = cfg;
                let mut follower = Follower::default();
                let _focus = Hook::listen(EVENT_SYSTEM_FOREGROUND, 0, 0, 0);
                loop {
                    unsafe {
                        for _ in 0..128 {
                            if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                                break;
                            }
                            if msg.message == WM_QUIT {
                                return;
                            }
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    loop {
                        match rx.try_recv() {
                            Ok(next) => {
                                follower.reset();
                                cfg = next;
                            }
                            Err(mpsc::TryRecvError::Disconnected) => return,
                            Err(mpsc::TryRecvError::Empty) => break,
                        }
                    }
                    let timeout = if cfg.enabled {
                        let env = Drag {
                            controller: HWND(owner as _),
                            plugins: &plugins,
                            strength: cfg.strength,
                            screens: &cfg.screens,
                        };
                        let (h, held) = input();
                        follower.tick(&env, h, held);
                        follower.delay().min(500)
                    } else {
                        1000
                    };
                    unsafe {
                        if MsgWaitForMultipleObjectsEx(
                            None,
                            timeout,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        ) == WAIT_FAILED
                        {
                            return;
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            tid,
            change,
            thread,
        })
    }
    fn wake(&self) {
        let id = self.tid.load(Ordering::Acquire);
        if id != 0 && !self.thread.is_finished() {
            unsafe {
                let _ = PostThreadMessageW(id, WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }
    fn stop(self) {
        let id = self.tid.load(Ordering::Acquire);
        drop(self.change);
        if id != 0 && !self.thread.is_finished() {
            unsafe {
                let _ = PostThreadMessageW(id, WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
        // A foreign window may be stuck handling a style change. Never let it
        // block the shell on shutdown. Its lease is also owned by the guard.
        let start = Instant::now();
        while !self.thread.is_finished() && start.elapsed() < Duration::from_millis(75) {
            thread::sleep(Duration::from_millis(1));
        }
        if self.thread.is_finished() {
            let _ = self.thread.join();
        }
    }
}

#[derive(Default)]
pub(in crate::host::session) struct Worker {
    current: Option<Config>,
    running: Option<Running>,
}
impl Worker {
    pub(in crate::host::session) fn reset(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop();
        }
        self.current = None;
    }
    pub(in crate::host::session) fn tick(
        &mut self,
        owner: HWND,
        s: &State,
        screens: &[Display],
        enabled: bool,
    ) {
        if TESTING.get() || !s.flexible() {
            self.reset();
            return;
        }
        let strength = s.pref.jelly_strength.min(2);
        if self
            .current
            .as_ref()
            .is_some_and(|v| v.enabled == enabled && v.strength == strength && v.screens == screens)
        {
            return;
        }
        let next = Config {
            enabled,
            strength,
            screens: screens.to_vec(),
        };
        if let Some(t) = &self.running
            && t.change.send(next.clone()).is_ok()
        {
            t.wake();
        } else {
            self.running = Running::start(owner, next.clone(), || {
                (unsafe { GetForegroundWindow() }, button_down())
            });
        }
        self.current = Some(next);
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.reset();
    }
}

#[cfg(test)]
pub(super) fn check(controller: HWND, source: HWND, child: u32, original: isize) -> TestResult {
    use std::sync::atomic::AtomicBool;
    let cfg = Config {
        enabled: true,
        strength: 1,
        screens: vec![],
    };
    let held = Arc::new(AtomicBool::new(true));
    let drag = held.clone();
    let raw = source.0 as usize;
    let running = Running::start(controller, cfg.clone(), move || {
        TESTING.set(true);
        let h = HWND(raw as _);
        if rescue::pid_of(h) != child {
            return (HWND::default(), false);
        }
        (h, drag.load(Ordering::Acquire))
    })
    .ok_or("worker missing")?;
    let wait = |moving: bool| -> TestResult {
        let began = Instant::now();
        loop {
            if rescue::pid_of(source) != child || began.elapsed() > Duration::from_secs(2) {
                return Err(format!("did not reach drag state {moving}").into());
            }
            let mut a = 0;
            if if moving {
                unsafe { GetLayeredWindowAttributes(source, None, Some(&mut a), None) }.is_ok()
                    && a == 1
            } else {
                (unsafe { GetWindowLongPtrW(source, GWL_EXSTYLE) }) == original
            } {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(2));
        }
    };
    wait(true)?;
    let mut changed = cfg.clone();
    changed.enabled = false;
    running.change.send(changed).map_err(|_| "no worker")?;
    running.wake();
    wait(false)?;
    running.change.send(cfg).map_err(|_| "no worker")?;
    running.wake();
    wait(true)?;
    held.store(false, Ordering::Release);
    running.wake();
    wait(false)?;
    running.stop();
    eprintln!("Private message queue: drag, disable, restore, resume and release passed");
    Ok(())
}
