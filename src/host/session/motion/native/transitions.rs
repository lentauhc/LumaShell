//! Ordinary top-level application windows. Windows owns the live image and
//! the source application still handles all input, minimize and close requests.
//! No desktop capture, process injection, per-application patches or polling
//! of background window contents.
use super::*;
use crate::{platform::Task, transition::Dust};
use flight::PathSpec;

#[derive(Clone, Copy)]
struct Notice {
    h: HWND,
    pid: u32,
    kind: Kind,
    at: Instant,
    bounds: Option<RECT>,
}
thread_local! {
    static EVENTS:RefCell<VecDeque<Notice>>=const {RefCell::new(VecDeque::new())};
}
pub(in crate::host::session) fn notice(h: HWND, event: u32) {
    let kind = match event {
        EVENT_OBJECT_SHOW => Open,
        EVENT_SYSTEM_MINIMIZESTART => Fold,
        EVENT_SYSTEM_MINIMIZEEND => Restore,
        _ => return,
    };
    if h.is_invalid() || unsafe { GetAncestor(h, GA_ROOT) } != h {
        return;
    }
    if kind == Open
        && unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }
            & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize
            != 0
    {
        return;
    }
    let pid = rescue::pid_of(h);
    if pid == 0 || pid == std::process::id() {
        return;
    }
    let bounds = if kind == Fold && !unsafe { IsIconic(h) }.as_bool() {
        rect_of(h)
    } else {
        None
    };
    EVENTS.with_borrow_mut(|events| {
        if events.len() == 32 {
            events.pop_front();
        }
        events.retain(|e| e.h != h || e.kind != kind);
        events.push_back(Notice {
            h,
            pid,
            kind,
            at: Instant::now(),
            bounds,
        });
    });
}

fn supported(h: HWND, b: RECT, screens: &[Display], allow_minimized: bool) -> bool {
    unsafe {
        if h.is_invalid()
            || !IsWindowVisible(h).as_bool()
            || !allow_minimized && IsIconic(h).as_bool()
            || !(72..=8192).contains(&width(b))
            || !(64..=8192).contains(&height(b))
            || IsHungAppWindow(h).as_bool()
            || GetAncestor(h, GA_ROOT) != h
        {
            return false;
        }
        let pid = rescue::pid_of(h);
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let style = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        if style.contains(WS_CHILD)
            || ex.contains(WS_EX_TOOLWINDOW)
            || ex.contains(WS_EX_TOPMOST)
            || !opacity::supported(h, ex)
            || screens.iter().any(|&d| fullscreen::covers(b, d, style))
        {
            return false;
        }
        let mut affinity = 0;
        if GetWindowDisplayAffinity(h, &mut affinity).is_ok() && affinity != WDA_NONE.0 {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4).is_ok()
            && cloaked != 0
        {
            return false;
        }
        !matches!(
            rescue::class_of(h).as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "#32768"
                | "#32770"
                | "tooltips_class32"
                | "TaskManagerWindow"
        )
    }
}

fn anchor(s: &State, views: &[View], display: usize, d: Display, task: &Task) -> Point {
    let icon = views
        .iter()
        .find(|v| v.role == Dock && v.display == display)
        .and_then(|v| {
            v.dock_items().iter().find(|(icon, _)| match icon {
                Icon::Task(h) => *h == task.hwnd,
                Icon::Link(i) => s
                    .programs
                    .get(*i)
                    .is_some_and(|link| matches_task(link, task)),
                _ => false,
            })
        });
    if let Some((_, area)) = icon {
        let scale = d.scale(s);
        return pt(
            d.rect.left as f32 + area.cx() * scale,
            d.rect.top as f32 + area.cy() * scale,
        );
    }
    let b = d.rect;
    let (cx, cy) = (
        (b.left + b.right) as f32 * 0.5,
        (b.top + b.bottom) as f32 * 0.5,
    );
    match s.pref.side {
        1 => pt(b.left as f32 + 22., cy),
        2 => pt(b.right as f32 - 22., cy),
        _ => pt(cx, b.bottom as f32 - 22.),
    }
}

struct Tile {
    strip: Strip,
    alpha: u8,
    set: bool,
}
impl Tile {
    fn update(&mut self, dst: RECT, opacity: u8) -> Result<()> {
        if (self.set && self.strip.dst == dst && self.alpha == opacity)
            || (!self.set && opacity == 0)
        {
            return Ok(());
        }
        let mut flags = DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY;
        if !self.set {
            flags |= DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE;
        }
        unsafe {
            DwmUpdateThumbnailProperties(
                self.strip.handle,
                &DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: flags,
                    rcSource: self.strip.src,
                    rcDestination: dst,
                    opacity,
                    fVisible: true.into(),
                    ..Default::default()
                },
            )?;
        }
        self.set = true;
        self.strip.dst = dst;
        self.alpha = opacity;
        Ok(())
    }
}
struct Live {
    source: HWND,
    pid: u32,
    kind: Kind,
    lease: Option<opacity::Lease>,
    tiles: Vec<Tile>,
    target: Target,
    dust: Option<Dust>,
    path: PathSpec,
    original: RECT,
    interval: Duration,
    start: Instant,
    next: Instant,
    duration: f32,
    close: Option<Task>,
    iconic: bool,
    closing: Option<Instant>,
}
impl Live {
    fn new(owner: HWND, s: &State, h: HWND, b: RECT, kind: Kind, point: Point) -> Result<Self> {
        Self::start(owner, s, h, b, kind, point, None)
    }
    fn start(
        owner: HWND,
        s: &State,
        h: HWND,
        b: RECT,
        kind: Kind,
        point: Point,
        lease: Option<opacity::Lease>,
    ) -> Result<Self> {
        let target = Target(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )?
        });
        let register = || -> Result<Tile> {
            let handle = unsafe { DwmRegisterThumbnail(target.0, h)? };
            Ok(Tile {
                strip: Strip {
                    handle,
                    src: RECT::default(),
                    dst: RECT::default(),
                },
                alpha: 0,
                set: false,
            })
        };
        let mut first = register()?;
        let size = unsafe { DwmQueryThumbnailSourceSize(first.strip.handle)? };
        if size.cx < 32
            || size.cy < 32
            || width(b).abs_diff(size.cx) > 100
            || height(b).abs_diff(size.cy) > 100
        {
            return Err(E_INVALIDARG.into());
        }
        let frame = thumbnail_frame(h, b, size);
        let (w, hgt) = (size.cx, size.cy);
        let offset = (frame.left - b.left, frame.top - b.top);
        first.strip.src = at(offset.0, offset.1, w, hgt);
        let style = s.pref.window_motion;
        let path = PathSpec::new(frame, point, kind, style);
        let (cw, ch) = (width(path.screen), height(path.screen));
        if cw as i64 * ch as i64 > 13_000_000 {
            return Err(E_INVALIDARG.into());
        }
        let mut blank = Dib::new(cw, ch)?;
        blank.pixels().fill(1);
        blank.present(target.0, path.screen)?;
        drop(blank);
        let interval = refresh_interval(frame);
        let mut tiles = vec![first];
        let dust = if style == MotionStyle::Dust {
            // A bounded number of compositor-owned regions, each sampling
            // the original window directly. Allocate once, never per frame.
            let dust = Dust::live(w as u32, hgt as u32, 1. / interval.as_secs_f32());
            for (i, f) in dust.pieces.iter().enumerate() {
                if i > 0 {
                    tiles.push(register()?);
                }
                tiles[i].strip.src = at(
                    offset.0 + f.x as i32,
                    offset.1 + f.y as i32,
                    f.w as i32,
                    f.h as i32,
                );
            }
            Some(dust)
        } else {
            None
        };
        let now = Instant::now();
        let mut this = Self {
            source: h,
            pid: rescue::pid_of(h),
            kind,
            lease,
            tiles,
            target,
            dust,
            path,
            original: b,
            interval,
            start: now,
            next: now,
            duration: style.seconds(
                s.duration(),
                matches!(kind, Fold | Restore),
                matches!(kind, Open | Restore),
            ),
            close: None,
            iconic: unsafe { IsIconic(h) }.as_bool(),
            closing: None,
        };
        this.paint(s, 0.)?;
        let live = !unsafe { IsIconic(h) }.as_bool();
        if live {
            if rect_of(h) != Some(b) {
                return Err(E_FAIL.into());
            }
            if this.lease.is_none() {
                this.lease = Some(opacity::Lease::prepare(h, owner)?);
            }
        } else if kind != Fold {
            return Err(E_FAIL.into());
        }
        unsafe {
            SetWindowPos(
                this.target.0,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            )?;
        }
        if let Some(lease) = &this.lease {
            lease.fade()?;
        }
        this.start = Instant::now();
        this.next = this.start + this.interval;
        Ok(this)
    }
    fn paint(&mut self, s: &State, t: f32) -> Result<()> {
        if let Some(dust) = &self.dust {
            let phase = if matches!(self.kind, Open | Restore) {
                1. - t
            } else {
                t
            };
            let pad = self.path.pad;
            for (piece, tile) in dust.pieces.iter().zip(&mut self.tiles) {
                if let Some((r, a)) = piece.at(phase) {
                    let rect = at(
                        r.x.round() as i32 + pad,
                        r.y.round() as i32 + pad,
                        (r.w.round() as i32).max(1),
                        (r.h.round() as i32).max(1),
                    );
                    tile.update(rect, (a * 255.).round() as u8)?;
                } else if !tile.set || tile.alpha != 0 {
                    tile.update(at(0, 0, 1, 1), 0)?;
                }
            }
        } else {
            let (r, alpha) = self.path.sample(s, self.kind, t);
            self.tiles[0].update(
                at(
                    r.x.round() as i32,
                    r.y.round() as i32,
                    (r.w.round() as i32).max(1),
                    (r.h.round() as i32).max(1),
                ),
                (255. * alpha).round() as u8,
            )?;
        }
        Ok(())
    }
    fn advance(&mut self, s: &State) -> Result<bool> {
        let now = Instant::now();
        if now < self.next {
            return Ok(true);
        }
        if rescue::pid_of(self.source) != self.pid
            || !unsafe { IsWindowVisible(self.source) }.as_bool()
        {
            return Ok(false);
        }
        let minimized = unsafe { IsIconic(self.source) }.as_bool();
        if minimized {
            if self.kind != Fold {
                return Ok(false);
            }
            // Once Windows has accepted the command, the live thumbnail
            // survives independently. No reason to hold an opacity lease.
            self.lease.take();
            self.iconic = true;
        } else if self.iconic {
            return Ok(false);
        } else if let Some(lease) = &mut self.lease {
            lease.maintain(now)?;
            if rect_of(self.source) != Some(self.original) {
                return Ok(false);
            }
        }
        if matches!(self.kind, Open | Restore) && unsafe { GetForegroundWindow() } != self.source {
            return Ok(false);
        }
        let t = now.duration_since(self.start).as_secs_f32() / self.duration;
        if t >= 1. {
            if let Some(task) = self.close.take() {
                if !platform::manage_task(&task, WindowCommand::Close) {
                    return Ok(false);
                }
                self.closing = Some(now);
            }
            // Avoid a one-frame flash while the application processes WM_CLOSE.
            // A save prompt or a veto always gets the original window back.
            self.next = now + self.interval;
            return Ok(self
                .closing
                .is_some_and(|at| now.duration_since(at) < Duration::from_millis(70))
                && unsafe { GetForegroundWindow() } == self.source);
        }
        self.paint(s, t)?;
        self.next = next_tick(self.start, now, self.interval);
        Ok(true)
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        if let Some(task) = self.close.take() {
            let _ = platform::manage_task(&task, WindowCommand::Close);
        }
        if let Some(lease) = self.lease.take() {
            lease.reveal();
            unsafe {
                let _ = ShowWindow(self.target.0, SW_HIDE);
            }
            drop(lease);
        }
    }
}
#[derive(Default)]
pub(in crate::host::session) struct External {
    active: Option<Live>,
    pending: VecDeque<Notice>,
    recent: Option<Notice>,
    foreground: Option<(HWND, u32, RECT)>,
}
#[cfg(test)]
#[path = "transition_checks.rs"]
pub(super) mod checks;
fn placement(h: HWND) -> Option<RECT> {
    let mut info = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(h, &mut info).ok()? }
    Some(info.rcNormalPosition)
}

fn point_for(s: &State, screens: &[Display], views: &[View], task: &Task, b: RECT) -> Point {
    let i = display_for(
        screens,
        POINT {
            x: (b.left + b.right) / 2,
            y: (b.top + b.bottom) / 2,
        },
    );
    anchor(s, views, i, screens[i], task)
}

impl External {
    pub(in crate::host::session) fn reset(&mut self) {
        self.active.take();
        self.pending.clear();
        self.foreground = None;
        self.recent = None;
        EVENTS.with_borrow_mut(|events| events.clear());
    }
    pub(in crate::host::session) fn delay(&self) -> Option<Duration> {
        self.active
            .as_ref()
            .map(|a| a.next.saturating_duration_since(Instant::now()))
            .or_else(|| {
                self.pending
                    .iter()
                    .any(|n| n.kind != Open)
                    .then_some(Duration::from_millis(9))
            })
    }
    fn cancel(&mut self, h: HWND) {
        if self.active.as_ref().is_some_and(|a| a.source == h) {
            self.active.take();
        }
        self.pending.retain(|e| e.h != h);
        EVENTS.with_borrow_mut(|events| events.retain(|e| e.h != h));
    }
    pub(in crate::host::session) fn focus(
        &mut self,
        owner: Option<HWND>,
        s: &State,
        screens: &[Display],
        views: &[View],
        task: &Task,
        activate: impl FnOnce(&Task) -> bool,
    ) -> bool {
        let h = HWND(task.hwnd as _);
        if task.pid == 0 || rescue::pid_of(h) != task.pid {
            return false;
        }
        self.cancel(h);
        let Some(owner) = owner else {
            return activate(task);
        };
        if !s.transitions()
            || !s.pref.animate_apps
            || screens.is_empty()
            || !unsafe { IsIconic(h) }.as_bool()
            || !placement(h).is_some_and(|b| supported(h, b, screens, true))
        {
            return activate(task);
        }
        self.active.take();
        // Prepare the source before SW_RESTORE, so the application cannot
        // flash fully opaque for one compositor frame before the incoming fade.
        let lease = opacity::Lease::prepare(h, owner)
            .and_then(|v| {
                v.fade()?;
                Ok(v)
            })
            .ok();
        let focused = activate(task);
        if focused
            && let Some(b) = rect_of(h)
            && !unsafe { IsIconic(h) }.as_bool()
            && rescue::pid_of(h) == task.pid
            && !screens.iter().any(|&d| {
                fullscreen::covers(
                    b,
                    d,
                    WINDOW_STYLE(unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32),
                )
            })
        {
            self.active = Live::start(
                owner,
                s,
                h,
                b,
                Restore,
                point_for(s, screens, views, task, b),
                lease,
            )
            .ok();
        }
        focused
    }
    pub(in crate::host::session) fn exit(
        &mut self,
        owner: HWND,
        s: &State,
        screens: &[Display],
        views: &[View],
        task: &Task,
        cmd: WindowCommand,
    ) -> bool {
        if !s.transitions() || !s.pref.animate_apps || cmd == WindowCommand::Zoom {
            return false;
        }
        let h = HWND(task.hwnd as _);
        if task.pid == 0 || rescue::pid_of(h) != task.pid || screens.is_empty() {
            return false;
        }
        let kind = if cmd == WindowCommand::Minimize {
            Fold
        } else {
            Close
        };
        if self
            .active
            .as_ref()
            .is_some_and(|fx| fx.source == h && fx.kind == kind)
        {
            return true;
        }
        self.cancel(h);
        let Some(b) = rect_of(h) else { return false };
        if !supported(h, b, screens, false) {
            return false;
        }
        self.active.take();
        if let Ok(mut fx) = Live::new(owner, s, h, b, kind, point_for(s, screens, views, task, b)) {
            if kind == Fold {
                // Dispatch immediately: another Dock click can restore the
                // same window even if its previous animation hasn't finished.
                if !platform::manage_task(task, cmd) {
                    return false;
                }
            } else {
                fx.close = Some(task.clone());
            }
            self.active = Some(fx);
            return true;
        }
        false
    }
    fn collect(&mut self, now: Instant) {
        // SHOW can be delivered before FOREGROUND or the task list refresh.
        // Keep several short-lived candidates, never replay old activations.
        self.pending
            .retain(|n| now.saturating_duration_since(n.at) < Duration::from_millis(225));
        let events = EVENTS.with_borrow_mut(std::mem::take);
        for mut n in events {
            if now.saturating_duration_since(n.at) > Duration::from_millis(225)
                || self
                    .active
                    .as_ref()
                    .is_some_and(|fx| fx.source == n.h && (n.kind == Open || n.kind == fx.kind))
                || self.recent.is_some_and(|r| {
                    r.h == n.h
                        && r.pid == n.pid
                        && now.saturating_duration_since(r.at) < Duration::from_millis(320)
                        && (n.kind == Open || r.kind == n.kind)
                })
            {
                continue;
            }
            if n.kind == Open && self.pending.iter().any(|p| p.h == n.h && p.kind == Restore) {
                continue;
            }
            if n.kind == Fold
                && n.bounds.is_none()
                && let Some((_, _, b)) = self
                    .foreground
                    .filter(|(h, pid, _)| *h == n.h && *pid == n.pid)
            {
                n.bounds = Some(b);
            }
            self.pending.retain(|p| p.h != n.h);
            if self.pending.len() == 24 {
                self.pending.pop_front();
            }
            self.pending.push_back(n);
        }
    }
    pub(in crate::host::session) fn tick(
        &mut self,
        owner: HWND,
        s: &State,
        screens: &[Display],
        views: &[View],
        enabled: bool,
    ) {
        if !enabled || !s.transitions() || !s.pref.animate_apps || screens.is_empty() {
            self.reset();
            return;
        }
        if let Some(active) = &mut self.active
            && !active.advance(s).unwrap_or(false)
        {
            self.recent = Some(Notice {
                h: active.source,
                pid: active.pid,
                kind: active.kind,
                at: Instant::now(),
                bounds: None,
            });
            self.active.take();
        }
        self.collect(Instant::now());
        let fg = unsafe { GetForegroundWindow() };
        let ready = self.pending.iter().enumerate().rev().find_map(|(idx, n)| {
            let minimized = unsafe { IsIconic(n.h) }.as_bool();
            if (n.kind == Fold && minimized) || (n.kind != Fold && !minimized && n.h == fg) {
                s.tasks
                    .iter()
                    .find(|t| t.hwnd == n.h.0 as isize && t.pid == n.pid)
                    .map(|task| (idx, task))
            } else {
                None
            }
        });
        if let Some((idx, task)) = ready
            && let Some(n) = self.pending.remove(idx)
        {
            let b = if n.kind == Fold {
                n.bounds.or_else(|| placement(n.h))
            } else {
                rect_of(n.h)
            };
            if let Some(b) = b
                && rescue::pid_of(n.h) == n.pid
                && supported(n.h, b, screens, n.kind == Fold)
            {
                self.active.take();
                self.active = Live::new(
                    owner,
                    s,
                    n.h,
                    b,
                    n.kind,
                    point_for(s, screens, views, task, b),
                )
                .ok();
            }
        }
        if !fg.is_invalid()
            && let Some(t) = s.tasks.iter().find(|t| t.hwnd == fg.0 as isize)
            && !unsafe { IsIconic(fg) }.as_bool()
            && let Some(b) = rect_of(fg)
        {
            self.foreground = Some((fg, t.pid, b));
        }
    }
}
