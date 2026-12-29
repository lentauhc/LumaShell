use super::*;
use crate::wallpaper::{Frame, Player};
#[derive(Default)]
pub(super) struct Background {
    player: Option<Player>,
    incoming: Option<Player>,
    pub serial: u64,
    pub cycle: u64,
    covered: Vec<bool>,
    check: Option<Instant>,
    last_preview: Option<Instant>,
    fresh: bool,
}
impl Background {
    pub fn clear(&mut self, s: &mut State) {
        *self = Self::default();
        s.wall_meta = None;
        s.wall_pending = false;
        s.paused_automatically = false;
    }
    pub fn select(&mut self, s: &mut State, path: PathBuf, restore: bool) {
        let file = if path.is_relative() {
            std::path::absolute(&path).unwrap_or(path)
        } else {
            path
        };
        self.incoming = None;
        match Player::start(file, s.pref.wallpaper_fps, true) {
            Ok(player) => {
                self.incoming = Some(player);
                self.fresh = !restore;
                s.wall_pending = true;
            }
            Err(_) => {
                s.wall_pending = false;
                s.notify(
                    s.t(
                        "Не удалось открыть файл обоев",
                        "Could not open wallpaper file",
                    ),
                    Some(Settings),
                );
            }
        }
    }
    fn visibility(&mut self, s: &State, screens: &[Display], views: &[View]) {
        if self.covered.len() == screens.len()
            && self.check.is_some_and(|a| a.elapsed().as_millis() < 360)
        {
            return;
        }
        self.check = Some(Instant::now());
        self.covered.clear();
        let test = TESTING.get();
        for (i, d) in screens.iter().enumerate() {
            let mut hidden = false;
            if !test && s.pref.pause_covered {
                let r = d.rect;
                let scale = d.scale(s);
                let border = (14. * scale) as i32;
                let dock = if s.pref.hide {
                    0
                } else {
                    ((s.pref.dock_size * 1.76 + 7. + s.pref.style.margin) * scale) as i32
                };
                let x1 = r.left + border + if s.pref.side == 1 { dock } else { 0 };
                let x2 = r.right - border - if s.pref.side == 2 { dock } else { 0 };
                let y1 = r.top + (36. * scale) as i32 + border;
                let y2 = r.bottom - border - if s.pref.side == 0 { dock } else { 0 };
                let covers =
                    |rc: RECT| rc.left <= x1 && rc.right >= x2 && rc.top <= y1 && rc.bottom >= y2;
                hidden =
                    s.tasks.iter().any(|t| {
                        !t.minimized && rect_of(HWND(t.hwnd as *mut _)).is_some_and(covers)
                    }) || views.iter().any(|v| {
                        v.display == i
                            && v.role.client().is_some()
                            && v.visible
                            && !v.minimized
                            && covers(v.rc)
                    });
            }
            self.covered.push(hidden);
        }
    }
    fn install(&mut self, frame: Frame, host: &mut Host) -> TestResult {
        let Some(player) = self.incoming.take() else {
            return Ok(());
        };
        let s = &mut host.state;
        let path = player.path.clone();
        s.wall_pending = false;
        let (w, h) = (frame.pixels.w, frame.pixels.h);
        let pixels = frame.pixels;
        if host
            .art
            .poster(&host.canvas, pixels, frame.backup, frame.animated)
            .is_err()
        {
            s.notify(
                s.t("Не удалось отобразить обои", "Cannot display wallpaper"),
                Some(Settings),
            );
            return Ok(());
        }
        s.pref.wall = 5;
        s.pref.picture = path.to_string_lossy().into_owned();
        s.pref.recent_wallpapers.retain(|p| p != &path);
        s.pref.recent_wallpapers.insert(0, path);
        s.pref.recent_wallpapers.truncate(6);
        s.wall_meta = Some((frame.backend, w, h, frame.animated));
        if self.fresh {
            s.pref.pause_wallpaper = false;
        }
        self.serial = frame.serial;
        self.cycle = frame.cycle;
        self.player = frame.animated.then_some(player);
        self.check = None;
        s.mark();
        host.render = true;
        Ok(())
    }
    pub fn tick(&mut self, host: &mut Host, screens: &[Display], views: &mut [View]) -> TestResult {
        if let Some(new) = self.incoming.as_ref() {
            if let Some(frame) = new.take() {
                self.install(frame, host)?;
            } else if new.error().is_some() {
                self.incoming = None;
                host.state.wall_pending = false;
                let s = &mut host.state;
                s.notify(
                    s.t(
                        "Файл или кодек не поддерживается",
                        "This file or codec is unsupported",
                    ),
                    Some(Settings),
                );
                host.render = true;
            }
        }
        if self.player.is_none() {
            return Ok(());
        }
        self.visibility(&host.state, screens, views);
        let Some(player) = self.player.as_ref() else {
            return Ok(());
        };
        let s = &mut host.state;
        let preview =
            s.win(Settings).is_some_and(|w| !w.minimized) && s.settings.page == Page::Wallpaper;
        let paused = s.pref.battery_saver && s.status.battery.is_some() && !s.status.ac
            || self.covered.iter().all(|n| *n) && !preview
            || s.panel.full() && screens.len() == 1;
        if s.paused_automatically != paused {
            s.paused_automatically = paused;
            for v in views.iter_mut().filter(|v| v.role == Client(Settings)) {
                v.render = true;
            }
        }
        player.control(paused || s.pref.pause_wallpaper, s.pref.wallpaper_fps);
        if let Some(frame) = player.take() {
            self.serial = frame.serial;
            self.cycle = frame.cycle;
            for v in views {
                if (v.role == Desktop && !self.covered.get(v.display).copied().unwrap_or(false))
                    || (v.role == Client(Settings)
                        && preview
                        && self
                            .last_preview
                            .is_none_or(|a| a.elapsed() >= Duration::from_millis(85)))
                {
                    if v.role == Client(Settings) {
                        self.last_preview = Some(Instant::now());
                    }
                    v.update_frame(&host.art, &frame.pixels)?;
                }
            }
            player.recycle(frame.pixels.bgra);
        }
        if player.error().is_some() {
            s.notify(
                s.t(
                    "Воспроизведение обоев остановлено",
                    "Wallpaper playback stopped",
                ),
                Some(Settings),
            );
            self.player = None;
            if let Some(info) = s.wall_meta.as_mut() {
                info.3 = false;
            }
            host.render = true;
        }
        Ok(())
    }
}
