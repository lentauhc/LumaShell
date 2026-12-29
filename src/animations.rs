// Shared Launchpad and desktop motion for the optional Animations plugin.
impl State {
    pub fn transitions(&self) -> bool {
        self.pref.motion && self.pref.use_animations && self.plugins.active(2)
    }
    pub fn fx(&self, i: usize) -> bool {
        self.plugins.active(1) && self.pref.motion && self.pref.fx[i]
    }
    pub(super) fn duration(&self) -> f32 {
        [0.46, 0.30, 0.18][self.pref.speed.min(2) as usize]
    }
    pub fn entry_scale(&self) -> f32 {
        if !self.fx(2) || self.demo {
            return 1.;
        }
        0.86 + 0.14
            * self.plugins.curve(
                1,
                self.panel_since.elapsed().as_secs_f32() / self.duration(),
            )
    }
    pub fn animate_grid(&mut self) -> bool {
        let duration = self.duration();
        // The backdrop has its own fade, including when the optional icon
        // animation is off. Always deliver a final, fully opaque frame.
        let elapsed = self.panel_since.elapsed().as_secs_f32();
        let entry = self.pref.motion && !self.demo
            && (elapsed < 0.23 || self.fx(2) && elapsed < duration);
        if !self.fx(0) {
            self.plugins.page = self.search.page as f32;
            return entry;
        }
        let p = &mut self.plugins;
        if p.swipe {
            return entry;
        }
        if p.target != self.search.page {
            p.start = Some((Instant::now(), p.page));
            p.target = self.search.page;
        }
        if let Some((at, from)) = p.start {
            let t = at.elapsed().as_secs_f32() / duration;
            p.page = from + (p.target as f32 - from) * p.curve(0, t);
            if t >= 1. {
                p.page = p.target as f32;
                p.start = None;
            }
        }
        entry || p.start.is_some()
    }
    pub fn swipe_grid(&mut self, dx: f32, finish: bool) {
        let max = self.apps().len().saturating_sub(1) / self.search.capacity.max(1);
        let p = &mut self.plugins;
        if finish {
            let step = if dx.abs() >= (self.screen.w * 0.06).clamp(36., 110.) {
                -dx.signum() as isize
            } else {
                0
            };
            self.search.page = self.search.page.saturating_add_signed(step).min(max);
            self.search.sel = self.search.page * self.search.capacity;
            p.target = self.search.page;
            p.start = Some((Instant::now(), p.page));
            p.swipe = false;
            self.last_click = None;
        } else {
            p.swipe = true;
            p.start = None;
            p.page = (self.search.page as f32 - dx / self.screen.w.max(1.)).clamp(0., max as f32);
        }
    }
    pub fn animate_icon(&mut self) -> bool {
        if !self.fx(1) {
            self.plugins.zoom = None;
            return false;
        }
        if matches!(self.hover, Act::File(FilesCmd::Desk(_))) {
            self.plugins.hover_display = self.layout.display;
        } else if self.plugins.hover_display != self.layout.display {
            return false;
        }
        let dt = self
            .plugins
            .hover_time
            .replace(Instant::now())
            .map_or(0.016, |t| t.elapsed().as_secs_f32().clamp(0.001, 0.032));
        let delta = dt / (self.duration() * 0.68);
        let p = &mut self.plugins;
        if let Act::File(FilesCmd::Desk(i)) = self.hover {
            let prev = p.zoom.filter(|v| v.0 == i).map_or(0., |v| v.1);
            let next = (prev + delta).min(1.);
            p.zoom = Some((i, next));
            next < 1.
        } else if let Some((i, z)) = p.zoom {
            p.zoom = (z > delta).then_some((i, z - delta));
            p.zoom.is_some()
        } else {
            false
        }
    }
    pub fn icon_zoom(&self, i: usize) -> f32 {
        self.plugins
            .zoom
            .filter(|v| v.0 == i)
            .map_or(1., |v| 1. + 0.24 * self.plugins.curve(1, v.1))
    }
}
