use super::*;

impl State {
    pub fn dock_icon_size(&self, span: f32, count: f32) -> f32 {
        let spare = if self.pref.enlarge {
            (self.pref.zoom - 1.) * 3.35
        } else {
            0.
        };
        self.pref
            .dock_size
            .min((span - 18.).max(1.) / (self.pref.style.dock_units(count) + spare))
    }
    pub fn arrange_dock(&mut self) {
        let icons = self.dock();
        let count = icons.len() as f32;
        let vertical = self.pref.side != 0;
        let span = if vertical {
            self.screen.h - 44.
        } else {
            self.screen.w
        };
        let avail = span - 18.;
        let size = self.dock_icon_size(span, count);
        let style = &self.pref.style;
        let pitch = size * style.pitch();
        let base = size * style.dock_units(count);
        let resting = style.dock_start(span, base);
        let axis = if vertical {
            self.pointer.y - 38.
        } else {
            self.pointer.x
        };
        let cross = match self.pref.side {
            1 => self.pointer.x,
            2 => self.screen.w - self.pointer.x,
            _ => self.screen.h - self.pointer.y,
        };
        let hovering = (axis - resting - base * 0.5).abs() < base * 0.5 + 6.
            && cross >= 0.
            && cross < size * (1.75 + self.dock_amount * 0.58) + style.margin + 1.
            && matches!(self.panel, Panel::Closed | Panel::Launchpad)
            && self
                .pressed
                .as_ref()
                .is_none_or(|p| matches!(p.hit.act, Act::Dock(_)));
        let dt = self.tick.elapsed().as_secs_f32().min(0.075);
        self.tick = Instant::now();
        let on = hovering && self.pref.enlarge && self.pref.motion;
        let target = if on { 1. } else { 0. };
        let show = if !self.pref.hide
            || self.panel != Panel::Closed
            || (hovering && (self.dock_visible > 0.22 || cross < 5.))
        {
            1.
        } else {
            0.
        };
        let speed = if self.pref.motion {
            1. - (-19. * dt).exp()
        } else {
            1.
        };
        if hovering && count > 0. {
            let idx = ((axis - resting - size * 0.85) / pitch).clamp(0., count - 1.);
            if self.dock_amount < 0.03 {
                self.dock_hover = idx
            } else {
                self.dock_hover = lerp(self.dock_hover, idx, (speed * 1.65).min(1.));
            }
            if (self.dock_hover - idx).abs() > 0.01 {
                self.animating = true;
            }
        }
        for (value, dest) in [
            (&mut self.dock_amount, target),
            (&mut self.dock_visible, show),
        ] {
            *value = lerp(*value, dest, speed);
            if (*value - dest).abs() < 0.006 {
                *value = dest
            } else {
                self.animating = true;
            }
        }
        let zoom =
            ((self.pref.zoom - 1.) * self.dock_amount).min(((avail - base) / size / 3.35).max(0.));
        let scales: Vec<_> = (0..icons.len())
            .map(|i| 1. + zoom * (-0.5 * ((i as f32 - self.dock_hover) / 1.08).powi(2)).exp())
            .collect();
        let length = base + (scales.iter().sum::<f32>() - count) * size;
        let thickness = size * 1.715;
        let edge = style.margin - (1. - self.dock_visible) * (thickness + 6. + style.margin);
        let start = style.dock_start(span, length) + if vertical { 38. } else { 0. };
        let xy = |along: f32, depth: f32, w: f32, h: f32| match self.pref.side {
            1 => r(depth, along, h, w),
            2 => r(self.screen.w - depth - h, along, h, w),
            _ => r(along, self.screen.h - depth - h, w, h),
        };
        self.dock_area = xy(start, edge, length, thickness + size / 42.);
        self.dock_items.clear();
        let mut along = start + size * 0.36;
        for (i, item) in icons.into_iter().enumerate() {
            if i + style.tail() == count as usize {
                along += size * style.separator_gap();
            }
            let d = size * scales[i];
            let mut jump = 0.;
            if let Some((icon, at)) = self.bounce
                && icon == item
                && self.pref.motion
            {
                let progress = (at.elapsed().as_secs_f32() * 2.35).min(1.);
                jump = (progress * std::f32::consts::PI).sin().powi(2) * size * 0.35;
                if progress < 1. {
                    self.animating = true;
                } else {
                    self.bounce = None;
                }
            }
            let mut box_ = xy(along, edge + size * 0.38 + jump, d, d);
            if self.dock_amount == 0. && self.dock_visible == 1. && jump == 0. {
                let snap = |x: f32| (x * self.scale).round() / self.scale;
                box_.x = snap(box_.x);
                box_.y = snap(box_.y);
            }
            self.dock_items.push((item, box_));
            along += d + size * style.gap;
        }
        let margin = if self.pref.side == 0 { 44. } else { 100. };
        self.search.cols =
            (((self.screen.w - margin).min(1170.) / 141.).floor() as usize).clamp(4, 8);
        let rows = (((self.screen.h - 231.) / 120.).floor() as usize).clamp(2, 5);
        self.search.capacity = rows * self.search.cols;
        if self.panel.search() && self.search.page != 0 {
            self.search.page = self
                .search
                .page
                .min(self.apps().len().saturating_sub(1) / self.search.capacity);
        }
    }
}
impl Ui<'_> {
    pub(super) fn render(&self) {
        let s = self.s;
        let c = self.c;
        c.cover(&self.art.wall, s.screen, 0., 1.);
        self.region(s.screen, Act::Desktop);
        if s.pref.show_desktop {
            self.desktop_files()
        }
        self.widgets();
        if s.panel == Panel::Mission {
            self.mission();
        } else if matches!(s.panel, Panel::Launchpad | Panel::Menu(Menu::Launcher)) {
            let t = if s.demo || !s.pref.motion {
                1.
            } else {
                ease(s.panel_since.elapsed().as_secs_f32() / 0.23)
            };
            if t < 1. {
                c.transform(1.075 - 0.075 * t, s.screen.mid(), s.screen.mid());
            }
            self.launchpad();
            if t < 1. {
                c.reset();
            }
        } else {
            for w in &s.wins {
                if w.minimized {
                    continue;
                }
                self.window(w);
            }
            if let Some(exit) = &s.leaving {
                let t = (exit.at.elapsed().as_secs_f32() / if exit.fold { 0.285 } else { 0.14 })
                    .clamp(0., 1.);
                let base = exit.win.b;
                let to = base.mix(exit.target, t * t * (3. - 2. * t));
                let pivot = to.mid();
                let alpha = if exit.fold { 1. - t.powi(4) } else { 1. - t };
                let v = self.hits.borrow().len();
                let a = self.areas.borrow().len();
                let draw = self.drawing.get();
                c.transform(to.w / base.w, base.mid(), pivot);
                c.mask(base.inset(-34.), 0., alpha);
                self.window(&exit.win);
                c.unmask();
                c.reset();
                self.hits.borrow_mut().truncate(v);
                self.areas.borrow_mut().truncate(a);
                self.drawing.set(draw);
            }
        }
        self.owner.set(None);
        if !s.panel.full() && !s.panel.has_live_bar() {
            self.topbar();
        }
        if s.panel != Panel::Mission {
            self.dock();
        }
        self.popup();
        if s.addons.island_on() && s.panel == Panel::Closed {
            self.island()
        } else {
            self.toast();
        }
        if s.addons.on(crate::addons::LIGHT) && s.addons.sprites.cursor.is_some() {
            self.firefly();
        }
    }
    pub(super) fn popup(&self) {
        let s = self.s;
        match s.panel {
            Panel::Closed | Panel::Launchpad | Panel::Mission => (),
            panel => {
                self.region(s.screen, Act::Dismiss);
                if panel.has_live_bar() {
                    // A separate native menu bar is already visible underneath.
                    // Keep its click targets here without painting the text twice.
                    if s.shell {
                        self.c.clip(Rect::default());
                    }
                    self.topbar();
                    if s.shell {
                        self.c.unclip();
                    }
                }
                match panel {
                    Panel::Menu(m) => self.menu(m),
                    Panel::Center
                    | Panel::Network
                    | Panel::Battery
                    | Panel::Sound
                    | Panel::Today => self.quick_panel(),
                    Panel::Spotlight | Panel::Bind(_) => self.spotlight(),
                    Panel::Downloads => self.stack(),
                    _ => self.confirm(),
                }
            }
        }
    }
    pub(super) fn toast(&self) {
        let s = self.s;
        let c = self.c;
        if let Some(toast) = &s.toast {
            let b = r(s.screen.w - 360., 46., 344., 74.);
            self.panel(b, 22.);
            if s.restore.is_some() {
                self.badge(b.sub(15., 16., 42., 42.), "\u{e7a7}", self.p.tint);
            } else {
                self.app_icon(
                    Icon::Local(toast.app.unwrap_or(About)),
                    b.sub(15., 16., 42., 42.),
                );
            }
            c.strong(
                if s.restore.is_some() {
                    self.t("Вернуть удалённое", "Restore deleted item")
                } else {
                    toast.app.map(|a| a.title(s.en())).unwrap_or("Luma")
                },
                b.sub(70., 10., 250., 22.),
                14.,
                self.p.ink,
            );
            c.txt(&toast.text, b.sub(70., 30., 255., 28.), 13., self.p.sub);
            self.region(b, Act::Notice);
        }
        if !s.shell && s.pref.warm {
            c.rect(s.screen, rgb(0xff8b31).a(0.135));
        }
    }
    pub(super) fn topbar(&self) {
        let s = self.s;
        let c = self.c;
        let band = r(0., 0., s.screen.w, 35.);
        let hi = s.pref.wall != 0 || s.wins.iter().any(|w| !w.minimized);
        let st = &s.pref.style;
        let (surface, rad) = match st.bar {
            1 => (band.inset(1.5).pad(5., 0.), 16.),
            2 => (band, 0.),
            _ => (band, 0.),
        };
        if st.bar == 2 {
            c.rect(band, rgb(0x141621).a(0.88));
        } else if !self.liquid(Surface::Bar, s.screen, surface, rad, true) {
            if st.bar == 1 {
                c.round(surface, rad, rgb(0x1d1e2a).a(0.40));
                c.rim(surface, rad, WHITE.a(0.31), 0.9);
            } else if hi {
                c.gradient(band, 0., BLACK.a(0.18), BLACK.a(0.));
            }
        }
        if st.bar_shade > 0. {
            c.round(surface, rad, BLACK.a(st.bar_shade * 0.76));
        }
        self.region(band, Act::Block);
        let text = |label: &str, b: Rect, face: Face| {
            c.label(label, b.shift(0., 0.32), 14.85, face, BLACK.a(0.48), Center);
            c.label(label, b.shift(0., -0.78), 14.85, face, WHITE, Center);
        };
        let active = |b: Rect, act: Act, selected: bool| {
            if selected || self.over(b, act) {
                c.round(
                    b.inset(1.5),
                    8.,
                    WHITE.a(if selected { 0.25 } else { 0.13 }),
                );
            }
            self.region(b, act);
        };
        let clock = if s.pref.date {
            format!(
                "{}  {}",
                s.time.day.short(s.en()),
                s.time.clock(s.pref.time24, s.pref.seconds)
            )
        } else {
            s.time.clock(s.pref.time24, s.pref.seconds)
        };
        let w = c.width(&clock, 14.85, Medium).ceil() + 15.;
        let mut x = s.screen.w - w - 12.;
        let b = r(x, 1., w, 32.);
        active(b, Act::Panel(Panel::Today), s.panel == Panel::Today);
        text(&clock, b, Medium);
        let mut item = |on: bool, panel: Panel, span: f32, icon: &str| {
            if !on {
                return;
            }
            x -= span;
            let b = r(x, 1., span, 32.);
            active(b, Act::Panel(panel), s.panel == panel);
            let cx = b.cx();
            let cy = b.cy() + 0.5;
            match icon {
                "toggles" => {
                    for i in 0..2 {
                        let dy = cy - 6.75 + i as f32 * 7.6;
                        let u = r(cx - 7., dy, 14., 5.9);
                        c.rim(u.shift(0., 0.8), 4., BLACK.a(0.37), 1.5);
                        if i == 1 {
                            c.round(u, 3., WHITE);
                            c.dot(cx + 3.8, u.cy(), 1.8, BLACK.a(0.72));
                        } else {
                            c.rim(u, 3., WHITE, 1.2);
                            c.dot(cx - 3.8, u.cy(), 1.6, WHITE);
                        }
                    }
                }
                "orb" => {
                    c.rim(b.sq(13.7).shift(0., 1.), 7., BLACK.a(0.45), 1.4);
                    c.rim(b.sq(13.7), 7., WHITE, 1.45);
                    for i in 0..10 {
                        let t = i as f32 / 10.;
                        let y = cy + 1.2 - (t * std::f32::consts::TAU).sin() * 1.6;
                        let yy = cy + 1.2 - ((t + 0.1) * std::f32::consts::TAU).sin() * 1.6;
                        c.line(
                            pt(cx - 6. + 12. * t, y),
                            pt(cx - 6. + 12. * (t + 0.1), yy),
                            WHITE,
                            1.3,
                        );
                    }
                }
                "battery" => {
                    let n = s.status.battery.unwrap_or(100);
                    let z = r(b.end() - 35., cy - 6., 24., 12.);
                    c.round(z.inset(-1.), 4.7, BLACK.a(0.32));
                    c.rim(z, 3.5, WHITE.a(0.87), 1.);
                    c.round(z.sub(25.6, 3.5, 1.8, 5.), 1., WHITE.a(0.78));
                    let fill = if n < 20 { rgb(0xff5650) } else { WHITE };
                    if n >= 99 {
                        c.round(z, 3.5, WHITE);
                    } else {
                        c.round(z.sub(0.95, 0.95, 22.1 * n as f32 / 100., 10.1), 2.6, fill);
                    }
                    if s.status.ac && n < 100 {
                        c.sym("\u{e945}", z, 11., BLACK.a(0.8));
                    }
                    if s.pref.percent {
                        text(&format!("{n}%"), b.sub(1., 0., b.w - 38., b.h), Medium);
                    }
                }
                _ => {
                    c.sym(icon, b.shift(0., 0.9), 17., BLACK.a(0.5));
                    c.sym(icon, b, 17., WHITE);
                }
            }
        };
        item(true, Panel::Spotlight, 35., "orb");
        item(true, Panel::Center, 41., "toggles");
        item(s.pref.show_search, Panel::Spotlight, 34., "\u{e721}");
        item(
            s.pref.show_wifi,
            Panel::Network,
            44.,
            if s.status.online {
                "\u{e701}"
            } else {
                "\u{e839}"
            },
        );
        item(
            s.pref.sound_icon,
            Panel::Sound,
            36.,
            if s.status.muted {
                "\u{e74f}"
            } else {
                "\u{e767}"
            },
        );
        item(
            s.pref.show_battery && s.status.battery.is_some(),
            Panel::Battery,
            if s.pref.percent { 88. } else { 45. },
            "battery",
        );
        item(
            s.plugins.active(0),
            Panel::Menu(Menu::Tray),
            34.,
            "\u{e712}",
        );
        item(s.pref.focus, Panel::Center, 33., "\u{e708}");
        // Reserve the expanded capsule so menu labels never slide under it.
        let available = if s.addons.island_on() && !s.island_below_menu() {
            x.min(band.cx() - 192.)
        } else {
            x
        };
        let b = r(8., 1., 39., 32.);
        active(
            b,
            Act::Bar(Menu::Apple),
            s.panel == Panel::Menu(Menu::Apple),
        );
        c.bitmap(&self.art.logo, b.centered(18., 20.), None, 1.);
        let app = if s.shell && !s.front_name.is_empty() {
            &s.front_name
        } else {
            s.active()
                .map_or_else(|| s.title(Icon::Local(Finder)), |a| a.title(s.en()))
        };
        let mut pos = 45.8;
        for (m, label) in [
            (Menu::App, app),
            (Menu::File, self.t("Файл", "File")),
            (Menu::Edit, self.t("Правка", "Edit")),
            (Menu::View, self.t("Вид", "View")),
            (Menu::Go, self.t("Переход", "Go")),
            (Menu::Window, self.t("Окно", "Window")),
            (Menu::Help, self.t("Справка", "Help")),
        ] {
            if (m == Menu::App && !st.app_name) || (m != Menu::App && !st.menus) {
                continue;
            }
            let face = if m == Menu::App { Bold } else { Medium };
            let w = c.width(label, 14.85, face).ceil()
                + if s.en() && m == Menu::Window {
                    17.
                } else {
                    20.8
                };
            if pos + w > available - 1. {
                break;
            }
            let b = r(pos, 1., w, 32.);
            active(b, Act::Bar(m), s.panel == Panel::Menu(m));
            text(label, b, face);
            pos += w;
        }
    }
    pub(super) fn dock_glass(&self, screen: Rect, b: Rect, rad: f32) {
        let s = self.s;
        let c = self.c;
        let rad = rad.clamp(1., b.h.min(b.w).max(2.) * 0.5);
        let glass = s.pref.glass;
        let animated = s.wall_meta.is_some_and(|meta| meta.3);
        let st = &s.pref.style;
        let rim = 1. - st.dock_border_transparency;
        let shadow = st.dock_transparency.map_or(1., |t| (4. * (1. - t)).min(1.));
        // A fine shadow follows the outer edge only. Filling the interior with
        // the shadow made clear glass look grey, particularly over video.
        let px = 1. / s.scale.max(0.5);
        if shadow > 0. {
            for i in 0..9 {
                let d = 1. + i as f32 * 1.25;
                c.rim(
                    b.shift(0., d * 0.4).inset(-d * 0.5),
                    rad + d * 0.5,
                    BLACK.a(0.042 * (1. - i as f32 / 10.).powi(2) * shadow),
                    d,
                );
            }
        }
        if let Some(t) = st.dock_transparency {
            // A single translucent fill keeps the requested alpha independent
            // of tint, specular highlights and the wallpaper. Leave one alpha
            // step for hit testing on Windows layered windows.
            let alpha = (1. - t).max(if cfg!(windows) && s.shell {
                1. / 255.
            } else {
                0.
            });
            let material = self.material(Surface::Dock);
            let (sheet, shine) = if let Some(pack) = material {
                let fx = pack.optics(st);
                (
                    self.p
                        .choose(0xf7faff, 0x10131f)
                        .mix(self.p.tint, fx.tint * 0.45),
                    fx.shine,
                )
            } else {
                (self.p.choose(0xf5f8ff, 0x242636), 0.72)
            };
            let fill = sheet.mix(self.p.tint, st.dock_tint * 0.56);
            c.gradient(
                b,
                rad,
                fill.mix(WHITE, 0.23 * shine).a(alpha),
                fill.mix(BLACK, 0.09 * shine).a(alpha),
            );
            if let Some(pack) = material {
                let fx = pack.optics(st);
                self.lens_edge(pack, b, rad, fx.lens * rim);
                self.liquid_rim(pack, b, rad, shine * rim);
                return;
            }
        } else if self.liquid(Surface::Dock, screen, b, rad, self.p.dark) {
            c.round(b, rad, self.p.tint.a(st.dock_tint * 0.56));
            return;
        } else {
            let density = 1. - glass;
            let frost = if animated { 0. } else { 0.19 + 0.63 * density };
            let sheet = self.p.choose(0xf5f8ff, 0x242636);
            let tint = if self.p.dark { 0.13 } else { 0.092 };
            self.art
                .dock_frost(c, screen, b, rad, s.pref.wallpaper_fit, frost);
            if s.pref.side == 0 && s.pref.wall == 0 {
                let norm = 403. / screen.w;
                c.mask(b, rad, 1.);
                c.bitmap(
                    &self.art.silk,
                    b,
                    Some(r((b.x - screen.x) * norm, 0., b.w * norm, 17.)),
                    0.22 * glass,
                );
                c.unmask();
            }
            c.round(
                b,
                rad,
                sheet.a(tint + 0.36 * density * density + if animated { 0.09 } else { 0. }),
            );
            c.round(b, rad, self.p.tint.a(s.pref.style.dock_tint * 0.56));
            c.gradient(b, rad, WHITE.a(0.145), BLACK.a(0.054));
        }
        if rim <= 0. {
            return;
        }
        c.rim(b, rad, BLACK.a(0.24 * rim), 0.9 * px);
        c.rim(b.inset(px * 0.85), rad - px * 0.85, WHITE.a(0.42 * rim), px);
        c.rim(b.inset(2. * px), rad - 2. * px, WHITE.a(0.065 * rim), px);
        // A narrow specular highlight along the light-facing edge.
        c.clip(b.row(-px, rad * 0.56 + px));
        c.rim(b.inset(px * 0.85), rad - px * 0.85, WHITE.a(0.28 * rim), px);
        c.unclip();
    }
    pub(super) fn dock_indicator(&self, q: Point, unit: f32, vert: bool) {
        let c = self.c;
        let f = &self.s.pref;
        let col = if f.wall == 4 || (self.p.dark && self.s.glass().is_some()) {
            WHITE
        } else {
            BLACK
        };
        let thick = (unit * 0.085).clamp(1.25, 5.);
        match f.style.indicator {
            1 => {
                let (w, h) = if vert {
                    (thick, unit * 0.45)
                } else {
                    (unit * 0.45, thick)
                };
                let b = r(q.x - w * 0.5, q.y - h * 0.5, w, h);
                c.round(b.inset(-0.6), thick, WHITE.a(0.6));
                c.round(b, thick * 0.5, self.p.tint);
            }
            2 => {
                for n in (1..=3).rev() {
                    c.dot(
                        q.x,
                        q.y,
                        thick * (0.9 + n as f32 * 0.35),
                        self.p.tint.a(0.16),
                    );
                }
                c.dot(q.x, q.y, thick * 0.9, self.p.tint);
                c.dot(q.x, q.y, thick * 0.47, WHITE);
            }
            _ => {
                c.dot(q.x, q.y + 0.65, unit * 0.055, WHITE.a(0.35));
                c.dot(q.x, q.y, unit * 0.051, col);
            }
        }
    }
    pub(super) fn dock(&self) {
        let s = self.s;
        let c = self.c;
        let b = s.dock_area;
        let vert = s.pref.side != 0;
        if s.dock_visible < 0.01 {
            return;
        }
        let unit = b.h.min(b.w) / (1.715 + 1. / 42.);
        let rad = (b.h.min(b.w) * 0.5 * s.pref.style.rounding).max(1.);
        self.dock_glass(s.screen, b, rad);
        self.region(b, Act::Block);
        let mut tip = None;
        let dragging = s
            .pressed
            .as_ref()
            .filter(|p| p.dragged && matches!(p.hit.act, Act::Dock(_)));
        for (index, &(icon, box_)) in s.dock_items.iter().enumerate() {
            if index > 0
                && s.pref.style.separator
                && index + s.pref.style.tail() == s.dock_items.len()
            {
                let prev = s.dock_items[index - 1].1;
                let v = if vert {
                    r(b.x + 9., (prev.bot() + box_.y) / 2., b.w - 18., 1.)
                } else {
                    r((prev.end() + box_.x) / 2., b.y + 9., 1., b.h - 18.)
                };
                c.rect(v, BLACK.a(0.49));
                c.rect(
                    v.shift(if vert { 0. } else { 1. }, if vert { 1. } else { 0. }),
                    WHITE.a(0.22),
                );
            }
            let hit = if vert {
                r(
                    b.x.min(box_.x),
                    box_.y - unit * s.pref.style.gap / 2.,
                    b.w.max(box_.w + unit * 0.38),
                    box_.h + unit * s.pref.style.gap,
                )
            } else {
                r(
                    box_.x - unit * s.pref.style.gap / 2.,
                    b.y.min(box_.y),
                    box_.w + unit * s.pref.style.gap,
                    b.bot() - b.y.min(box_.y),
                )
            };
            let act = Act::Dock(icon);
            self.region(hit, act);
            if dragging.is_some_and(|p| p.hit.act == act) {
                c.round(box_, unit * 0.25, BLACK.a(0.13));
                continue;
            }
            self.draw_icon(icon, box_, Some(Surface::Dock));
            if s.pressed.as_ref().is_some_and(|p| p.hit.act == act) {
                c.round(box_, box_.w * 0.23, BLACK.a(0.21));
            }
            if s.pref.indicators && s.running(icon) {
                let q = match s.pref.side {
                    1 => pt(b.x + unit * 0.145, box_.cy()),
                    2 => pt(b.end() - unit * 0.145, box_.cy()),
                    _ => pt(box_.cx(), b.bot() - unit * 0.145),
                };
                self.dock_indicator(q, unit, vert);
            }
            if hit.contains(s.pointer)
                && matches!(s.panel, Panel::Closed | Panel::Launchpad)
                && s.pref.show_names
            {
                tip = Some((icon, box_));
            }
        }
        if let Some(press) = dragging
            && let Act::Dock(icon) = press.hit.act
        {
            self.app_icon(
                icon,
                r(
                    s.pointer.x - unit * 0.54,
                    s.pointer.y - unit * 0.54,
                    unit * 1.08,
                    unit * 1.08,
                ),
            );
        } else if let Some((icon, box_)) = tip {
            let title = s.title(icon);
            let w = (c.width(title, 14., Medium) + 24.).min(360.);
            let b = match s.pref.side {
                1 => r(box_.end().max(b.end()) + 9., box_.cy() - 15., w, 30.),
                2 => r(box_.x.min(b.x) - 9. - w, box_.cy() - 15., w, 30.),
                _ => r(box_.cx() - w / 2., box_.y.min(b.y) - 42., w, 30.),
            }
            .keep_in(s.screen.inset(6.));
            c.shadow(b, 10., 10., 3., 0.18);
            if !self.liquid(Surface::DockTip, s.screen, b, 10., self.p.dark) {
                c.round(b, 10., self.p.choose(0xf6f6f8, 0x35353a).a(0.94));
            } else {
                c.round(b, 10., self.p.base.a(0.55));
            }
            c.rim(b, 10., WHITE.a(0.26), 0.85);
            c.ctr(title, b.pad(8., 0.), 14., self.p.ink);
        }
    }
}
impl Panel {
    fn has_live_bar(self) -> bool {
        matches!(
            self,
            Self::Menu(
                Menu::Apple
                    | Menu::App
                    | Menu::File
                    | Menu::Edit
                    | Menu::View
                    | Menu::Go
                    | Menu::Window
                    | Menu::Help
            ) | Self::Network
                | Self::Battery
                | Self::Today
                | Self::Center
                | Self::Sound
        )
    }
}
