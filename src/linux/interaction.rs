use super::*;
use gdk::{ModifierType as Mods, WindowState};
impl Host {
    pub(super) fn command(&mut self, cmd: Command) {
        let s = &mut self.state;
        self.displays[self.selected].apply(s);
        match cmd {
            Command::Quit => {
                self.done = true;
                return;
            }
            Command::Start => return,
            Command::Power => power(s.en()),
            // Sway's built-in close shortcut cannot distinguish an empty
            // desktop from a focused client. Dismiss Luma menus first.
            Command::SessionClose => {
                if !dedicated() || !self.layer {
                    return;
                }
                if s.panel != Panel::Closed {
                    s.dismiss();
                } else if !self
                    .way
                    .as_ref()
                    .is_some_and(wayland::Wayland::close_active)
                {
                    power(s.en());
                }
            }
            Command::App(a) => s.launch_app(a),
            Command::Terminal => {
                if !platform::run_first(&[
                    "x-terminal-emulator",
                    "kgx",
                    "gnome-terminal",
                    "konsole",
                    "xfce4-terminal",
                    "mate-terminal",
                    "kitty",
                    "alacritty",
                    "foot",
                    "xterm",
                ]) {
                    s.notify(s.t("Терминал не найден", "No terminal installed"), None);
                }
            }
            Command::Directory(p) if p.is_dir() => {
                if s.pref.route_folders || !crate::fileops::external_manager(&p) {
                    s.route_folder(p);
                }
            }
            Command::Folder(p) if p.is_dir() => s.route_folder(p),
            Command::Open(p) if p.is_dir() => s.route_folder(p),
            Command::Open(p) if p.is_file() => {
                let f = File::new(p, false, 0, 0);
                if matches!(f.kind, Kind::Image | Kind::Text) {
                    s.quick(f);
                } else {
                    s.open(f.path.to_string_lossy().to_string());
                }
            }
            Command::ImportGlass(p) => s.import_glass(&p),
            Command::SetWallpaper(p) if p.is_file() => s.effects.push(Effect::MediaWall(p)),
            Command::Launcher => s.dispatch(Act::Panel(Panel::Launchpad), Rect::default()),
            Command::Center => {
                s.dispatch(Act::Panel(Panel::Center), r(s.screen.w - 48., 0., 32., 34.))
            }
            Command::Search => s.dispatch(Act::Panel(Panel::Spotlight), Rect::default()),
            Command::Mission => s.dispatch(Act::Panel(Panel::Mission), Rect::default()),
            Command::Desktop => s.dispatch(Act::HideAll, Rect::default()),
            _ => s.notify(
                s.t("Файл или папка недоступны", "File or folder unavailable"),
                None,
            ),
        }
        self.render = true;
    }
    pub(super) fn handle(&mut self, id: usize, event: Event) -> Result {
        match event {
            Event::Command(cmd) => {
                self.command(cmd);
                return Ok(());
            }
            Event::ProgramsChanged => {
                self.state.effects.push(Effect::Job(Job::ReloadPrograms));
                return Ok(());
            }
            Event::Returned => {
                self.extras.sway.returned(id);
                return Ok(());
            }
            Event::FilesChanged => {
                self.files_at = Some(Instant::now());
                return Ok(());
            }
            Event::DisplaysChanged => {
                let next = Display::enumerate();
                if !next.is_empty() {
                    self.primary = next.iter().position(|d| d.primary).unwrap_or(0);
                    self.selected = self.primary;
                    self.displays = next;
                    self.build()?;
                }
                return Ok(());
            }
            _ => (),
        }
        let Some(v) = self.views.iter_mut().find(|v| v.id == id) else {
            return Ok(());
        };
        let s = &mut self.state;
        match event {
            Event::Geometry(rect) => {
                let old = v.rect;
                if old == rect {
                    return Ok(());
                }
                if self.x.is_some()
                    && let Some(i) = self.displays.iter().position(|d| {
                        let x = (rect.left + rect.right) / 2;
                        let y = (rect.top + rect.bottom) / 2;
                        (d.rect.left..d.rect.right).contains(&x)
                            && (d.rect.top..d.rect.bottom).contains(&y)
                    })
                {
                    v.display = i;
                }
                let d = &self.displays[v.display];
                d.apply(s);
                if let Client(a) = v.role
                    && !v.full
                    && !v.zoomed
                    && let Some(w) = s.wins.iter_mut().find(|w| w.app == a)
                {
                    let p = d.local(rect.left, rect.top, s.scale);
                    w.b = r(
                        p.x,
                        p.y,
                        rect.width() as f32 / s.scale,
                        rect.height() as f32 / s.scale,
                    );
                }
                v.rect = rect;
                if old.width() != rect.width()
                    || old.height() != rect.height()
                    || v.device != d.device
                {
                    v.dirty = true;
                } else if s.plugins.local_jelly() && s.pref.motion && !v.full && !v.zoomed {
                    let gain = [0.38, 0.63, 0.92][s.pref.jelly_strength.min(2) as usize];
                    let dx = (old.left - rect.left) as f64;
                    let dy = (old.top - rect.top) as f64;
                    v.sway = (
                        (v.sway.0 * 0.45 + dx * gain).clamp(-45., 45.),
                        (v.sway.1 * 0.45 + dy * gain).clamp(-36., 36.),
                    );
                    v.last_move = Instant::now();
                }
                return Ok(());
            }
            Event::State(value) => {
                if self.layer && matches!(v.role, Client(_)) && !v.visible && v.minimized {
                    return Ok(());
                }
                v.full = value.contains(WindowState::FULLSCREEN);
                v.minimized = value.contains(WindowState::ICONIFIED);
                v.zoomed = value.contains(WindowState::MAXIMIZED);
                if let Client(a) = v.role
                    && let Some(win) = s.window_mut(a)
                {
                    win.minimized = v.minimized;
                    if v.zoomed {
                        win.previous.get_or_insert(win.b);
                    } else if win.tile.is_none() {
                        win.previous = None;
                    }
                }
                v.dirty = true;
                self.render = true;
                return Ok(());
            }
            Event::Closed => {
                match v.role {
                    Client(a) => s.dispatch(Act::Close(a), Rect::default()),
                    Desktop => power(s.en()),
                    Overlay => s.dismiss(),
                    Windowed => self.done = true,
                    _ => (),
                }
                self.render = true;
                return Ok(());
            }
            Event::Focus(on) => {
                if on {
                    self.selected = v.display;
                    if s.panel == Panel::Closed {
                        match v.role {
                            Client(a) => {
                                if s.active() != Some(a) {
                                    s.focus_win(a);
                                    s.request_focus = None;
                                }
                                s.on_desktop = false;
                                s.external = None;
                            }
                            Desktop => {
                                s.on_desktop = true;
                                s.external = None;
                            }
                            _ => (),
                        }
                    }
                    self.render = true;
                } else if v.role == Overlay && s.panel != Panel::Closed {
                    s.dismiss();
                    self.render = true;
                }
                return Ok(());
            }
            _ => (),
        }
        let display = &self.displays[v.display];
        let active_event = !matches!(event, Event::Motion(..));
        if active_event {
            self.selected = v.display;
            self.source = Some(v.id);
        }
        v.context(s, display);
        let panel = s.panel;
        let anchor = s.anchor;
        let old_hover = s.hover;
        let flags = (
            s.pref.show_desktop,
            s.pref.warm,
            s.pref.widgets,
            s.pref.motion,
            s.pref.glass,
        );
        match event {
            Event::Down(x, y, button, shift, ctrl, (rx, ry), time) => {
                let p = v.local(s, display, x, y);
                if let Client(a) = v.role
                    && s.active() != Some(a)
                {
                    s.focus_win(a);
                }
                if v.role == Desktop {
                    s.on_desktop = true;
                    if !self.layer {
                        v.win.present_with_time(time);
                    }
                }
                s.browser.modifiers = (ctrl, shift);
                if button == 3 {
                    s.context(p);
                } else if button == 1 {
                    s.down(p, &v.canvas, shift);
                    if let Client(a) = v.role
                        && let Some(press) = &s.pressed
                    {
                        let (root_x, root_y) = (rx.round() as i32, ry.round() as i32);
                        match press.hit.act {
                            Act::Move(_) => {
                                let double = s.last_click.is_some_and(|(last, act, where_)| {
                                    act == Act::Move(a)
                                        && where_.distance(p) < 6.
                                        && last.elapsed().as_millis() < 410
                                });
                                s.pressed = None;
                                if double {
                                    s.last_click = None;
                                    s.dispatch(Act::Max(a), Rect::default());
                                } else {
                                    s.last_click = Some((Instant::now(), Act::Move(a), p));
                                    if s.addons.on(crate::addons::GRAVITY) {
                                        self.extras.grab = v.xid();
                                        if self.layer {
                                            self.extras.sway.grab(v.id, s, &self.displays)
                                        }
                                    }
                                    v.win.begin_move_drag(1, root_x, root_y, time);
                                }
                            }
                            Act::Resize(_, bits) => {
                                s.pressed = None;
                                v.win.begin_resize_drag(
                                    events::edge(bits),
                                    1,
                                    root_x,
                                    root_y,
                                    time,
                                );
                            }
                            _ => (),
                        }
                    }
                } else if button == 8 || button == 9 {
                    s.file_cmd(
                        if button == 8 {
                            FilesCmd::Back
                        } else {
                            FilesCmd::Forward
                        },
                        None,
                    );
                }
            }
            Event::Motion(x, y) => {
                let p = v.local(s, display, x, y);
                if self.layer && s.addons.on(LIGHT) {
                    let screen = if v.role.client().is_some() {
                        let pos = display.local(v.rect.left, v.rect.top, s.scale);
                        pt(pos.x + p.x, pos.y + p.y)
                    } else {
                        p
                    };
                    self.extras.pointer = (x > -1000. && y > -1000.).then_some((v.display, screen));
                }
                if s.pressed.is_none() || self.source == Some(v.id) {
                    v.dirty |= s.move_pointer(p, &v.canvas);
                    if old_hover != s.hover {
                        events::cursor(&v.win, s.hover);
                    }
                    if v.role == Dock {
                        v.dirty = true;
                    }
                    if s.layout.dragging.is_some() {
                        self.desktop_dirty = true;
                    }
                }
            }
            Event::Up(x, y) => {
                self.extras.sway.returned(id);
                let p = v.local(s, display, x, y);
                s.up(p);
                if v.role == Desktop {
                    self.desktop_dirty = true;
                }
            }
            Event::Wheel(x, y, n) => {
                let p = v.local(s, display, x, y);
                s.wheel(p, n);
            }
            Event::Text(value) => {
                for ch in value.chars() {
                    s.type_char(ch);
                }
                s.caret_visible(&v.canvas);
            }
            Event::Key(key, m) => {
                let ctrl = m.contains(Mods::CONTROL_MASK);
                let shift = m.contains(Mods::SHIFT_MASK);
                let alt = m.contains(Mods::MOD1_MASK);
                if alt && key == crate::keys::VK_F4 {
                    match v.role {
                        Desktop => power(s.en()),
                        Windowed => self.done = true,
                        Client(a) => s.dispatch(Act::Close(a), Rect::default()),
                        _ => s.dismiss(),
                    }
                } else if key == crate::keys::VK_ESCAPE && ctrl && alt && shift {
                    self.done = true;
                } else if s.pref.start_keys && ctrl && key == crate::keys::VK_ESCAPE {
                    s.dispatch(Act::Panel(Panel::Launchpad), Rect::default());
                } else {
                    s.key(key, ctrl, shift, alt, &v.canvas);
                }
            }
            Event::Drop(x, y, files) => {
                let p = v.local(s, display, x, y);
                if let Some(f) = files.first() {
                    match v.role {
                        Client(Settings) if crate::wallpaper::supported(f) => {
                            s.effects.push(Effect::MediaWall(f.clone()))
                        }
                        Client(Preview | Photos) => s.quick(File::new(f.clone(), f.is_dir(), 0, 0)),
                        _ => {
                            let mut to = if v.role == Desktop {
                                s.folders[1].clone()
                            } else {
                                s.finder.path.clone()
                            };
                            let dir = match s.hit(p).act {
                                Act::File(FilesCmd::Desk(i)) => s.desktop.entries.get(i),
                                Act::File(FilesCmd::Item(i)) => s.finder.entries.get(i),
                                _ => None,
                            };
                            if let Some(f) = dir
                                && f.kind == Kind::Dir
                            {
                                to = f.path.clone();
                            }
                            if to.is_dir() {
                                use crate::fileops::*;
                                s.effects.push(Effect::FileOp(Request::Transfer(Transfer {
                                    action: Operation::CopyTo(to),
                                    files,
                                })));
                            }
                        }
                    }
                }
            }
            _ => (),
        }
        if panel != s.panel || anchor != s.anchor {
            if v.role.client().is_some() && s.panel != Panel::Closed {
                let p = display.local(v.rect.left, v.rect.top, s.scale);
                s.anchor = s.anchor.shift(p.x, p.y);
            }
            self.render = true;
        }
        if flags
            != (
                s.pref.show_desktop,
                s.pref.warm,
                s.pref.widgets,
                s.pref.motion,
                s.pref.glass,
            )
        {
            self.desktop_dirty = true;
        }
        if active_event {
            v.dirty = true;
            // A page turn or a keystroke does not invalidate the other monitors.
            self.render |= v.role != Overlay || panel != Panel::Launchpad || panel != s.panel;
        }
        v.finish(s);
        Ok(())
    }
}

/// The power dialog never performs an action on opening or on Escape.
/// logind remains responsible for inhibitors and authorization.
fn power(en: bool) {
    let dialog = gtk::Dialog::with_buttons(
        Some(tr(en, "Завершение сеанса", "End session")),
        None::<&gtk::Window>,
        gtk::DialogFlags::MODAL,
        &[
            (tr(en, "Отмена", "Cancel"), gtk::ResponseType::Cancel),
            (tr(en, "Продолжить", "Continue"), gtk::ResponseType::Accept),
        ],
    );
    dialog.set_default_response(gtk::ResponseType::Cancel);
    dialog.set_keep_above(true);
    dialog.set_position(gtk::WindowPosition::Center);
    let content = dialog.content_area();
    content.set_border_width(24);
    content.set_spacing(15);
    let title = gtk::Label::new(None);
    title.set_markup(&format!(
        "<big><b>{}</b></big>",
        tr(
            en,
            "Что должен сделать компьютер?",
            "What should the computer do?"
        )
    ));
    content.pack_start(&title, false, false, 0);
    let choice = gtk::ComboBoxText::new();
    for (ru, eng) in [
        ("Выключить", "Shut Down"),
        ("Перезагрузить", "Restart"),
        ("Сон", "Suspend"),
        ("Выйти из Luma", "Quit Luma"),
    ] {
        choice.append_text(tr(en, ru, eng));
    }
    choice.set_active(Some(0));
    content.pack_start(&choice, false, false, 0);
    dialog.connect_key_press_event(|dlg, event| {
        if event.keyval() == gdk::keys::constants::Escape {
            dlg.response(gtk::ResponseType::Cancel);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    dialog.connect_response(move |dlg, response| {
        if response == gtk::ResponseType::Accept {
            let verb = match choice.active() {
                Some(0) => "poweroff",
                Some(1) => "reboot",
                Some(2) => "suspend",
                _ => "",
            };
            if verb.is_empty() {
                queue(0, Event::Command(Command::Quit));
            } else {
                platform::spawn("systemctl", &[verb.as_ref()]);
            }
        }
        dlg.hide();
        dlg.close();
    });
    dialog.show_all();
    dialog.present();
}
