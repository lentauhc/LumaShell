#[cfg(target_os = "linux")]
use crate::keys::*;
use crate::{data::*, geom::*, model::*, paint::*, tools::*};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::*;
impl State {
    pub fn advance(&mut self) {
        self.animating = false;
        self.arrange_dock();
        if self.panel == Panel::Launchpad {
            self.animating |= self.animate_grid();
        }
        let bounds = self.work_area();
        for w in &mut self.wins {
            if w.previous.is_some() {
                w.b = placed_bounds(bounds, w.app, w.tile);
            } else if !self.pressed.as_ref().is_some_and(|q| {
                q.hit.owner == Some(w.app) && matches!(q.hit.act, Act::Move(_) | Act::Resize(_, _))
            }) {
                w.b = w.b.keep_in(bounds);
            }
        }
        if let Some(leaving) = &self.leaving {
            if leaving.at.elapsed().as_secs_f32() >= if leaving.fold { 0.285 } else { 0.14 } {
                self.leaving = None;
            } else {
                self.animating = true;
            }
        }
        if self.pref.motion
            && !self.demo
            && (self.pref.use_animations
                && self
                    .wins
                    .iter()
                    .any(|w| !w.minimized && w.start.elapsed().as_secs_f32() < 0.23)
                || self.panel.full() && self.panel_since.elapsed().as_secs_f32() < 0.24)
        {
            self.animating = true;
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|q| q.until <= Instant::now())
        {
            self.toast = None;
            self.restore = None;
        }
        if self.work.timer.since.is_some() && self.work.timer.value() >= self.work.timer_length {
            self.work.timer = Watch::default();
            self.notify(self.t("Время вышло", "Time’s up"), Some(Clock));
        }
        for area in self.areas.clone() {
            if self.offset(area.zone) > area.max {
                self.set_offset(area.zone, area.max);
            }
        }
    }
    pub fn move_pointer(&mut self, p: Point, c: &Canvas) -> bool {
        let prev = self.pointer;
        let old = self.hover;
        let keyboard = prev != p && self.nav.take().is_some();
        self.pointer = p;
        let under = self.hit(p);
        self.hover = under.act;
        let edge = match self.pref.side {
            1 => p.x,
            2 => self.screen.w - p.x,
            _ => self.screen.h - p.y,
        };
        if self.panel == Panel::Launchpad
            && self.fx(0)
            && let Some(press) = &self.pressed
            && matches!(press.hit.act, Act::Dismiss | Act::Launch(_))
        {
            let dx = p.x - press.p.x;
            if self.plugins.swipe || dx.abs() > 8. && dx.abs() > (p.y - press.p.y).abs() {
                self.swipe_grid(dx, false);
                return true;
            }
        }
        if let Some(press) = &mut self.pressed {
            let delta = p.distance(press.p);
            if delta >= 4. {
                press.dragged = true;
            }
            let dragged = press.dragged;
            let hit = press.hit;
            let (dx, dy) = (p.x - press.p.x, p.y - press.p.y);
            let b = press.original;
            match hit.act {
                Act::Slide(_) => {
                    let position = ((p.x - hit.rect.x) / hit.rect.w).clamp(0., 1.);
                    let moved = press.slider != position;
                    press.slider = position;
                    return moved;
                }
                Act::File(FilesCmd::Desk(idx)) if self.shell && dragged => {
                    let center = hit.rect.mid();
                    self.move_icon(idx, pt(center.x + dx, center.y + dy), false);
                }
                Act::File(FilesCmd::Item(idx))
                    if self.shell && dragged && delta > 7. && p.x >= 0. =>
                {
                    self.drag_selection(idx, false);
                }
                Act::Widget(i) if dragged => {
                    // Still count the gesture as a drag so mouse-up cannot
                    // launch an application when the layout is locked.
                    if self.pref.widgets_locked {
                        return false;
                    }
                    let area = self.work_area().inset(12.);
                    let pos = if i == crate::addons::WEATHER_WIDGET {
                        &mut self.pref.weather_pos
                    } else if i == crate::now_playing::MUSIC_WIDGET {
                        &mut self.pref.music_pos
                    } else {
                        &mut self.pref.widget_pos[i]
                    };
                    *pos = Some([
                        ((hit.rect.x + dx - area.x) / (area.w - hit.rect.w).max(1.)).clamp(0., 1.),
                        ((hit.rect.y + dy - area.y) / (area.h - hit.rect.h).max(1.)).clamp(0., 1.),
                    ]);
                    self.mark();
                }
                Act::Scroll(zone) => {
                    if let Some(area) = self.areas.iter().find(|z| z.zone == zone).copied() {
                        let h = area.rect.h;
                        let handle = (h * h / (area.max + h)).max(20.);
                        let target =
                            (b.x + dy * area.max / (h - handle - 6.).max(1.)).clamp(0., area.max);
                        self.set_offset(zone, target);
                    }
                }
                Act::Move(a) if dragged => {
                    let z = b.shift(dx, dy);
                    let area = self.screen.sub(0., 35., self.screen.w, self.screen.h - 36.);
                    if let Some(w) = self.window_mut(a) {
                        w.previous = None;
                        w.tile = None;
                        w.b = z.keep_in(area);
                    }
                }
                Act::Resize(a, bits) if dragged => {
                    let min = a.minimum();
                    let screen = self.screen;
                    let left = if bits & 1 != 0 {
                        (b.x + dx).clamp(0., (b.end() - min.0).max(0.))
                    } else {
                        b.x
                    };
                    let right = if bits & 2 != 0 {
                        (b.end() + dx).clamp((b.x + min.0).min(screen.w), screen.w)
                    } else {
                        b.end()
                    };
                    let top = if bits & 4 != 0 {
                        (b.y + dy).clamp(34., (b.bot() - min.1).max(34.))
                    } else {
                        b.y
                    };
                    let bottom = if bits & 8 != 0 {
                        (b.bot() + dy).clamp((b.y + min.1).min(screen.h), screen.h)
                    } else {
                        b.bot()
                    };
                    if let Some(w) = self.window_mut(a) {
                        w.previous = None;
                        w.tile = None;
                        w.b = r(left, top, right - left, bottom - top);
                    }
                }
                Act::Field(f) if dragged => self.click_text(c, f, hit.rect, p, true),
                Act::Board => self.stroke(p),
                _ => (),
            }
            return true;
        }
        if let Panel::Menu(m) = self.panel
            && matches!(
                m,
                Menu::Apple
                    | Menu::App
                    | Menu::File
                    | Menu::Edit
                    | Menu::View
                    | Menu::Go
                    | Menu::Window
                    | Menu::Help
            )
            && let Act::Bar(next) = under.act
            && m != next
        {
            self.show_panel(Panel::Menu(next), under.rect);
            return true;
        }
        let dock = self.dock_area.inset(-35.);
        keyboard
            || old != self.hover
            || dock.contains(p)
            || dock.contains(prev)
            || edge < 6.
            || matches!(self.panel, Panel::Menu(_))
            || self
                .areas
                .iter()
                .any(|z| z.rect.contains(p) != z.rect.contains(prev))
    }
    fn stroke(&mut self, p: Point) {
        let b = self.draw_area;
        if !b.contains(p) || b.w < 1. || b.h < 1. {
            return;
        }
        if let Some(stroke) = self.pref.strokes.last_mut() {
            let normalized = [(p.x - b.x) / b.w, (p.y - b.y) / b.h];
            if stroke.pts.last().is_some_and(|v| {
                ((v[0] - normalized[0]) * b.w).hypot((v[1] - normalized[1]) * b.h) < 1.0
            }) {
                return;
            }
            stroke.pts.push(normalized);
            self.mark();
        }
    }
    fn click_text(&mut self, c: &Canvas, f: Field, b: Rect, p: Point, extend: bool) {
        if self.work.editor.focus != Some(f) {
            self.focus_field(f, false);
        }
        let s = self.text(f);
        let wrap = f == Field::Note;
        let (size, dx) = match f {
            Field::Note => (17., 0.),
            Field::Query if self.panel == Panel::Launchpad => (16., 45.),
            Field::Query => (25., 50.),
            Field::Finder | Field::Prefs | Field::Web | Field::NoteFilter | Field::Library => {
                (13.5, 32.)
            }
            _ => (13.5, 12.),
        };
        let run = c.run(s, size, Normal, if wrap { b.w } else { 100000. }, wrap);

        let mut x = p.x - b.x - dx;
        let y = if wrap {
            p.y - b.y + self.work.editor.scroll
        } else {
            (p.y - b.cy()) + run.height / 2.
        };
        if !wrap && run.width > b.w - dx - 10. {
            let caret = run.caret(s, self.work.editor.caret);
            x += (caret.x - b.w + dx + 13.).max(0.);
        }
        if let Some(pos) = run.index_at(s, x, y) {
            self.work.editor.jump(pos, extend);
            self.blink = Instant::now();
        }
    }
    pub fn down(&mut self, p: Point, c: &Canvas, shift: bool) {
        self.pointer = p;
        let hit = self.hit(p);
        self.hover = hit.act;
        if !self.shell
            && let Some(a) = hit.owner
        {
            self.addons.gravity.cancel(a as isize);
        }
        let mut original = Rect::default();
        if let Some(a) = hit.owner {
            if self.active() != Some(a) {
                self.focus_win(a);
            }
            original = self.win(a).map(|w| w.b).unwrap_or_default();
        }
        match hit.act {
            Act::Field(f) => self.click_text(c, f, hit.rect, p, shift),
            Act::Scroll(zone) => original.x = self.offset(zone),
            Act::Board => {
                self.pref.strokes.push(Stroke {
                    color: COLORS[self.work.pen],
                    thickness: self.work.thick,
                    pts: Vec::new(),
                });
                self.stroke(p);
            }
            Act::Focus(_) => self.work.editor = Editor::default(),
            _ => (),
        }
        self.pressed = Some(Press {
            hit,
            slider: if matches!(hit.act, Act::Slide(_)) {
                ((p.x - hit.rect.x) / hit.rect.w).clamp(0., 1.)
            } else {
                0.
            },
            p,
            original,
            dragged: false,
        });
    }
    pub fn up(&mut self, p: Point) {
        self.pointer = p;
        let Some(press) = self.pressed.take() else {
            return;
        };
        if self.panel == Panel::Launchpad
            && self.fx(0)
            && (self.plugins.swipe
                || matches!(press.hit.act, Act::Dismiss | Act::Launch(_))
                    && (p.x - press.p.x).abs() > 24.
                    && (p.x - press.p.x).abs() > (p.y - press.p.y).abs())
        {
            self.swipe_grid(p.x - press.p.x, true);
            return;
        }
        let Hit { act, rect, .. } = press.hit;
        let current = self.hit(p);
        let double = self.last_click.is_some_and(|(time, prev, old)| {
            prev == act && old.distance(p) < 6. && time.elapsed() < Duration::from_millis(450)
        });
        self.last_click = if double {
            None
        } else {
            Some((Instant::now(), act, p))
        };
        match act {
            Act::Slide(v) => {
                self.commit_slider(v, (p.x - rect.x) / rect.w);
                return;
            }
            Act::Field(f) => {
                if double {
                    self.focus_field(f, true);
                }
                return;
            }
            Act::Move(a) => {
                if (!press.dragged && double) || (press.dragged && p.y < 40.) {
                    self.dispatch(Act::Max(a), rect);
                } else if press.dragged && (p.x < 5. || p.x > self.screen.w - 5.) {
                    self.dispatch(Act::Tile(a, p.x < 5.), rect);
                } else if press.dragged && !self.shell {
                    self.preview_drop(Some(a));
                }
                return;
            }
            Act::Resize(_, _) | Act::Board | Act::Scroll(_) => return,
            Act::Widget(_) if press.dragged || press.p.distance(p) >= 4. => return,
            Act::File(FilesCmd::Desk(i))
                if self.shell && (press.dragged || press.p.distance(p) >= 4.) =>
            {
                let center = rect.mid();
                self.move_icon(
                    i,
                    pt(center.x + p.x - press.p.x, center.y + p.y - press.p.y),
                    true,
                );
                return;
            }
            Act::Dock(icon) if press.dragged => {
                if let Some(from) = self.pin_of(icon)
                    && let Some(i) = self.pref.dock.iter().position(|k| k == &from)
                    && let Act::Dock(dest) = current.act
                    && let Some(to) = self.pin_of(dest)
                    && let Some(j) = self.pref.dock.iter().position(|k| k == &to)
                {
                    self.pref.dock.remove(i);
                    self.pref.dock.insert(j, from);
                    #[cfg(target_os = "linux")]
                    if self.shell {
                        self.pref.sync_pins = false;
                    }
                    self.mark();
                }
                return;
            }
            _ => (),
        }
        if current.act != act && !rect.inset(-2.).contains(p) {
            return;
        }
        if self.shell
            && let Act::File(FilesCmd::Item(i) | FilesCmd::Desk(i)) = act
        {
            let (ctrl, shift) = self.browser.modifiers;
            self.on_desktop = matches!(act, Act::File(FilesCmd::Desk(_)));
            self.work.editor = Editor::default();
            if ctrl || shift {
                self.file_source_mut().select(i, ctrl, shift);
                self.last_click = None;
                return;
            }
        }
        if double && matches!(act, Act::File(FilesCmd::Item(_) | FilesCmd::Desk(_))) {
            self.file_cmd(FilesCmd::Open, None);
            return;
        }
        self.dispatch(act, rect);
        if !press.dragged {
            self.plugins.play_button(act, self.pref.click_level);
        }
    }
    pub fn context(&mut self, p: Point) {
        self.pressed = None;
        self.pointer = p;
        let hit = self.hit(p);
        self.menu_target = Icon::Empty;
        self.menu_folder = None;
        let anchor = r(p.x, p.y, 1., 1.);
        match hit.act {
            Act::Dock(i) => {
                self.menu_target = i;
                self.show_panel(Panel::Menu(Menu::Dock), hit.rect);
            }
            Act::Launch(i) => {
                self.menu_target = i;
                self.show_panel(Panel::Menu(Menu::Launcher), anchor);
            }
            Act::Widget(_) => self.page(Page::Widgets),
            Act::Desktop => {
                self.on_desktop = true;
                self.desktop.deselect();
                self.show_panel(Panel::Menu(Menu::Desktop), anchor);
            }
            Act::File(FilesCmd::Desk(i)) => {
                self.on_desktop = true;
                if !self.desktop.selected_at(i) {
                    self.desktop.select(i, false, false);
                }
                self.show_panel(Panel::Menu(Menu::FileItem), anchor);
            }
            Act::File(FilesCmd::Sidebar(i)) => {
                // Keep the path rather than an index: Explorer may reorder
                // Quick access in the background while the menu is visible.
                self.menu_folder = self.folder_at(i).cloned();
                self.focus_win(Finder);
                self.show_panel(Panel::Menu(Menu::FolderLink), anchor);
            }
            Act::File(FilesCmd::Item(i)) => {
                self.focus_win(Finder);
                if !self.finder.selected_at(i) {
                    self.finder.select(i, false, false);
                }
                self.show_panel(Panel::Menu(Menu::FileItem), anchor);
            }
            Act::Field(_) => self.show_panel(Panel::Menu(Menu::Edit), anchor),
            _ if self.dock_area.contains(p) => self.show_panel(Panel::Menu(Menu::Dock), anchor),
            _ if hit.owner == Some(Finder) => {
                self.focus_win(Finder);
                self.finder.deselect();
                self.show_panel(Panel::Menu(Menu::FileItem), anchor);
            }
            _ => self.dismiss(),
        }
        if self.panel == Panel::Menu(Menu::FileItem) {
            let selected = self.file_source();
            self.menu_folder = match selected.picked() {
                Some(f)
                    if f.kind == crate::files::Kind::Dir && selected.selected_set.len() <= 1 =>
                {
                    Some(f.path.clone())
                }
                None if !self.on_desktop => Some(self.finder.path.clone()),
                _ => None,
            };
        }
    }
    pub fn wheel(&mut self, p: Point, amount: f32) {
        self.pointer = p;
        if self.panel == Panel::Launchpad {
            let n = self.apps().len().saturating_sub(1) / self.search.capacity.max(1);
            let index = if amount > 0. {
                self.search.page.saturating_sub(1)
            } else {
                (self.search.page + 1).min(n)
            };
            self.search.page = index;
            self.search.sel = index * self.search.capacity;
        } else if let Some(a) = self
            .areas
            .iter()
            .rev()
            .find(|z| z.owner == self.hit(p).owner && z.rect.contains(p) && z.max > 0.)
            .copied()
        {
            self.set_offset(
                a.zone,
                (self.offset(a.zone) - amount * 56.).clamp(0., a.max),
            );
        }
    }
    pub fn type_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        if self.work.editor.focus.is_some()
            && (self.panel.search()
                || self.panel == Panel::Closed
                || self.panel == Panel::FolderName)
        {
            self.insert(&ch.to_string());
            return;
        }
        if self.panel != Panel::Closed {
            return;
        }
        if self.active() == Some(Calculator) {
            if "0123456789+-*/.,%=".contains(ch) {
                let ch = match ch {
                    '*' => '×',
                    '/' => '÷',
                    '-' => '−',
                    v => v,
                };
                self.work.calc.key(&ch.to_string());
            }
        } else if self.active() == Some(Notes) && !self.pref.notes.is_empty() {
            self.focus_field(Field::Note, false);
            self.insert(&ch.to_string());
        } else if self.active() == Some(Finder) && ch != ' ' {
            self.focus_field(Field::Finder, true);
            self.insert(&ch.to_string());
        } else if self.on_desktop && !ch.is_whitespace() {
            self.show_panel(Panel::Spotlight, Rect::default());
            self.insert(&ch.to_string());
        }
    }
    fn menu_key(&mut self, m: Menu, key: VIRTUAL_KEY, shift: bool) {
        if matches!(key, VK_LEFT | VK_RIGHT) {
            let bars: Vec<_> = self
                .hits
                .iter()
                .filter(|hit| matches!(hit.act, Act::Bar(_)))
                .copied()
                .collect();
            if let Some(i) = bars.iter().position(|hit| hit.act == Act::Bar(m)) {
                let n = bars.len();
                let step = if key == VK_LEFT { n - 1 } else { 1 };
                let hit = bars[(i + step) % n];
                if let Act::Bar(next) = hit.act {
                    self.show_panel(Panel::Menu(next), hit.rect);
                    self.nav = self.menu_items(next).iter().position(|i| i.2 != Act::None);
                }
            }
            return;
        }
        let opts = self.menu_items(m);
        let enabled: Vec<_> = opts
            .iter()
            .enumerate()
            .filter_map(|(i, opt)| (opt.2 != Act::None).then_some(i))
            .collect();
        let n = enabled.len();
        if n == 0 {
            return;
        }
        if key == VK_RETURN {
            if let Some((_, _, act)) = self.nav.and_then(|i| opts.get(i)) {
                self.dispatch(*act, self.anchor);
            }
            return;
        }
        let backward = key == VK_UP || key == VK_TAB && shift;
        let at = self.nav.and_then(|j| enabled.iter().position(|&i| i == j));
        let i = match key {
            VK_HOME => 0,
            VK_END => n - 1,
            _ if backward => at.map_or(n - 1, |i| (i + n - 1) % n),
            _ => at.map_or(0, |i| (i + 1) % n),
        };
        self.nav = Some(enabled[i]);
    }
    fn mission_key(&mut self, key: VIRTUAL_KEY, shift: bool) {
        let n = self.wins.len() + self.tasks.len();
        if n == 0 {
            return;
        }
        let (area, cols, h) = self.mission_grid();
        let idx = self.nav.unwrap_or(0).min(n - 1);
        if key == VK_RETURN {
            let cmd = if idx < self.wins.len() {
                Act::Focus(self.wins[idx].app)
            } else {
                Act::Task(self.tasks[idx - self.wins.len()].hwnd)
            };
            self.dispatch(cmd, Rect::default());
            return;
        }
        let i = match key {
            VK_END => n - 1,
            VK_HOME => 0,
            _ if self.nav.is_none() => 0,
            VK_UP => idx.saturating_sub(cols),
            VK_DOWN => (idx + cols).min(n - 1),
            VK_LEFT => (idx + n - 1) % n,
            VK_TAB if shift => (idx + n - 1) % n,
            _ => (idx + 1) % n,
        };
        self.nav = Some(i);
        let top = (i / cols) as f32 * h;
        let offset = self
            .offset(Scroll::Tasks)
            .clamp((top + h - area.h).max(0.), top);
        self.set_offset(Scroll::Tasks, offset);
    }
    pub fn key(&mut self, key: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool, c: &Canvas) {
        if key == VK_ESCAPE
            && self
                .pressed
                .as_ref()
                .is_some_and(|p| matches!(p.hit.act, Act::Slide(_)))
        {
            self.pressed = None;
            return;
        }
        if self.shell && self.panel == Panel::Closed {
            use FilesCmd as F;
            if key == VK_F2 && ctrl {
                self.show_panel(Panel::Menu(Menu::Apple), r(8., 1., 39., 32.));
                self.nav = Some(0);
                return;
            }
            if self.active() == Some(Finder) {
                let tab = match key {
                    VK_T if ctrl => Some(F::AddTab),
                    VK_W if ctrl => Some(F::CloseTab(self.browser.active)),
                    VK_TAB if ctrl => Some(F::NextTab(shift)),
                    VK_F if ctrl => {
                        self.focus_field(Field::Finder, true);
                        return;
                    }
                    _ => None,
                };
                if let Some(tab) = tab {
                    self.finder_cmd(tab);
                    return;
                }
            }
            if (self.active() == Some(Finder) || self.on_desktop)
                && self.work.editor.focus.is_none()
            {
                let cmd = match key {
                    VK_F2 => Some(F::Rename),
                    VK_DELETE if !shift => Some(F::Recycle),
                    VK_RETURN if alt => Some(F::Properties),
                    VK_ESCAPE => Some(F::ClearSelection),
                    VK_C if ctrl && shift => Some(F::Copy),
                    _ => None,
                };
                if let Some(cmd) = cmd {
                    self.file_cmd(cmd, None);
                    return;
                }
            }
        }
        if key == VK_F2 && ctrl {
            if let Some(hit) = self
                .hits
                .iter()
                .rev()
                .find(|h| h.act == Act::Bar(Menu::Apple))
            {
                self.show_panel(Panel::Menu(Menu::Apple), hit.rect);
                self.nav = Some(0);
            }
            return;
        }
        if !alt
            && !ctrl
            && matches!(
                key,
                VK_RETURN | VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT | VK_HOME | VK_END | VK_TAB
            )
        {
            match self.panel {
                Panel::Menu(menu) => {
                    self.menu_key(menu, key, shift);
                    return;
                }
                Panel::Mission => {
                    self.mission_key(key, shift);
                    return;
                }
                Panel::Closed
                | Panel::Launchpad
                | Panel::Bind(_)
                | Panel::Spotlight
                | Panel::FolderName => (),
                _ => return,
            }
        }
        let act = match key {
            VK_ESCAPE => {
                if self.panel != Panel::Closed {
                    self.dismiss();
                } else if self.work.editor.focus.is_some() {
                    self.work.editor = Editor::default();
                } else if self.active() == Some(Preview) {
                    self.dispatch(Act::Close(Preview), Rect::default());
                } else if self.full && !self.shell {
                    self.effects.push(Effect::Fullscreen);
                }
                return;
            }
            VK_F11 => Some(Act::Fullscreen),
            VK_F1 => Some(Act::App(Help)),
            VK_F3 => Some(Act::Panel(Panel::Mission)),
            VK_F4 if !alt => Some(Act::Panel(Panel::Launchpad)),
            VK_F10 => Some(Act::HideAll),
            VK_F5 if self.active() == Some(Finder) => Some(Act::File(FilesCmd::Refresh)),
            VK_SPACE if ctrl => Some(Act::Panel(Panel::Spotlight)),
            VK_J if ctrl => Some(Act::Panel(Panel::Center)),
            VK_OEM_COMMA if ctrl => Some(Act::App(Settings)),
            VK_W if ctrl => self.active().map(Act::Close),
            VK_M if ctrl => self.active().map(Act::Fold),
            VK_TAB if ctrl => Some(Act::NextWindow),
            VK_N if ctrl && shift => Some(Act::File(FilesCmd::New)),
            VK_N if ctrl => Some(if self.active() == Some(Notes) {
                Act::AddNote
            } else {
                Act::App(Finder)
            }),
            VK_L if ctrl && self.active() == Some(Browser) => {
                self.focus_field(Field::Web, true);
                return;
            }
            VK_L if ctrl => Some(Act::File(FilesCmd::Address)),
            VK_LEFT if alt => Some(Act::File(FilesCmd::Back)),
            VK_RIGHT if alt => Some(Act::File(FilesCmd::Forward)),
            VK_UP if alt => Some(Act::File(FilesCmd::Up)),
            VK_1 if ctrl => Some(Act::File(FilesCmd::Grid(true))),
            VK_2 if ctrl => Some(Act::File(FilesCmd::Grid(false))),
            VK_F if ctrl => {
                let f = match self.active() {
                    Some(Settings) => Field::Prefs,
                    Some(Finder) => Field::Finder,
                    Some(Notes) => Field::NoteFilter,
                    Some(Photos | Videos | Music) => Field::Library,
                    _ => {
                        self.show_panel(Panel::Spotlight, Rect::default());
                        return;
                    }
                };
                self.focus_field(f, true);
                return;
            }
            VK_C if ctrl => Some(Act::Edit(Edit::Copy)),
            VK_X if ctrl => Some(Act::Edit(Edit::Cut)),
            VK_Z if ctrl && shift => Some(Act::Edit(Edit::Redo)),
            VK_Z if ctrl => Some(Act::Edit(Edit::Undo)),
            VK_Y if ctrl => Some(Act::Edit(Edit::Redo)),
            VK_V if ctrl => Some(Act::Edit(Edit::Paste)),
            VK_A if ctrl => Some(Act::Edit(Edit::All)),
            VK_RETURN => Some(Act::Accept),
            _ => None,
        };
        if let Some(act) = act {
            self.dispatch(act, Rect::default());
            return;
        }
        if self.panel.search()
            && matches!(
                key,
                VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_TAB | VK_LEFT | VK_RIGHT
            )
            && (!matches!(key, VK_LEFT | VK_RIGHT)
                || self.panel == Panel::Launchpad && self.search.text.is_empty())
        {
            let grid = self.panel == Panel::Launchpad;
            let n = if self.panel == Panel::Spotlight {
                self.results().len()
            } else {
                self.apps().len()
            };
            let stride = if grid { self.search.cols as i32 } else { 1 };
            let page = if grid { self.search.capacity as i32 } else { 8 };
            let step = match key {
                VK_UP => -stride,
                VK_DOWN => stride,
                VK_PRIOR => -page,
                VK_NEXT => page,
                VK_LEFT => -1,
                _ => 1,
            };
            let i = (self.search.sel as i32 + step).clamp(0, n.saturating_sub(1) as i32) as usize;
            self.search.sel = i;
            if grid {
                self.search.page = i / self.search.capacity.max(1);
            } else {
                self.set_offset(
                    Scroll::Apps,
                    self.offset(Scroll::Apps)
                        .clamp((i as f32 * 47. - 7. * 47.).max(0.), i as f32 * 47.),
                );
            }
            return;
        }
        if let Some(f) = self.work.editor.focus {
            let e = &self.work.editor;
            let s = self.text(f);
            let idx = e.caret.min(s.len());
            let range = e.range();
            let to = match key {
                VK_LEFT => {
                    if !shift && !range.is_empty() {
                        range.start
                    } else {
                        previous(s, idx)
                    }
                }
                VK_RIGHT => {
                    if !shift && !range.is_empty() {
                        range.end
                    } else {
                        next(s, idx)
                    }
                }
                VK_HOME => {
                    if ctrl {
                        0
                    } else {
                        s[..idx].rfind('\n').map(|j| j + 1).unwrap_or(0)
                    }
                }
                VK_END => {
                    if ctrl {
                        s.len()
                    } else {
                        s[idx..].find('\n').map(|j| idx + j).unwrap_or(s.len())
                    }
                }
                VK_BACK | VK_DELETE => {
                    if range.is_empty() {
                        let bound = if key == VK_BACK {
                            previous(s, idx)
                        } else {
                            next(s, idx)
                        };
                        self.work.editor.anchor = bound;
                    }
                    self.insert("");
                    return;
                }
                VK_UP | VK_DOWN if f == Field::Note => {
                    if let Some(b) = self
                        .hits
                        .iter()
                        .find(|h| h.act == Act::Field(f))
                        .map(|h| h.rect)
                    {
                        let run = c.run(s, 17., Normal, b.w, true);
                        let p = run.caret(s, idx);
                        let dest = pt(
                            b.x + p.x,
                            b.y + p.y + p.h * if key == VK_UP { -0.5 } else { 1.5 } - e.scroll,
                        );
                        self.click_text(c, f, b, dest, shift);
                    }
                    return;
                }
                VK_TAB if f == Field::ContactName || f == Field::ContactInfo => {
                    self.focus_field(
                        if f == Field::ContactName {
                            Field::ContactInfo
                        } else {
                            Field::ContactName
                        },
                        true,
                    );
                    return;
                }
                _ => return,
            };
            self.work.editor.jump(to, shift);
            self.blink = Instant::now();
            return;
        }
        if self.panel != Panel::Closed {
            return;
        }
        match (self.active(), key) {
            (Some(Preview), VK_SPACE) => self.dispatch(Act::Close(Preview), Rect::default()),
            (Some(Finder) | None, VK_SPACE) => self.file_cmd(FilesCmd::Quick, None),
            (Some(Finder), VK_BACK) => self.file_cmd(FilesCmd::Back, None),
            (Some(Finder), VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => {
                let items = self.finder.visible();
                if items.is_empty() {
                    return;
                }
                let w = self.win(Finder).map(|w| w.b.w).unwrap_or(900.);
                let cols = if self.pref.list_view {
                    1
                } else {
                    ((w - 202.) / 116.).floor().max(1.) as i32
                };
                let step = match key {
                    VK_LEFT => -1,
                    VK_RIGHT => 1,
                    VK_UP => -cols,
                    _ => cols,
                };
                let pos = self
                    .finder
                    .selected
                    .and_then(|i| items.iter().position(|j| *j == i))
                    .map(|i| (i as i32 + step).clamp(0, items.len() as i32 - 1) as usize)
                    .unwrap_or(0);
                self.finder.select(items[pos], ctrl, shift);
                let rh = if self.pref.list_view { 34. } else { 112. };
                let y = (pos / cols as usize) as f32 * rh;
                if let Some(area) = self.areas.iter().find(|a| a.zone == Scroll::Finder) {
                    self.finder.scroll = self
                        .finder
                        .scroll
                        .clamp((y + rh + 10. - area.rect.h).max(0.), y)
                        .min(area.max);
                }
            }
            (Some(Calculator), VK_BACK) => self.work.calc.key("⌫"),
            (Some(Calculator), VK_DELETE) => self.work.calc.key("AC"),
            (Some(Calendar), VK_LEFT | VK_RIGHT) => {
                self.work.day = self.work.day.shift(if key == VK_LEFT { -1 } else { 1 })
            }
            _ => (),
        }
    }
    pub fn caret_visible(&mut self, c: &Canvas) {
        if self.work.editor.focus != Some(Field::Note) {
            return;
        }
        let Some(b) = self
            .hits
            .iter()
            .find(|h| h.act == Act::Field(Field::Note))
            .map(|h| h.rect)
        else {
            return;
        };
        let text = self.text(Field::Note);
        let e = &self.work.editor;
        let run = c.run(text, 17., Normal, b.w, true);
        let p = run.caret(text, e.caret);
        self.work.editor.scroll = e.scroll.min(p.y).max(p.y + p.h - b.h + 8.).max(0.);
    }
}
