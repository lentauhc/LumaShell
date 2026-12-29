use super::*;
impl Host {
    pub(super) fn effects(&mut self) -> Result {
        let s = &mut self.state;
        let clip = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        for effect in std::mem::take(&mut s.effects) {
            match effect {
                Effect::Close => self.done = true,
                Effect::DesktopChanged => {
                    self.desktop_dirty = true;
                    self.render = true;
                }
                Effect::Job(job) => {
                    let _ = self.workers.send.send(job);
                }
                Effect::Login(enable) => {
                    if control::set_login(enable).is_err() {
                        s.notify(
                            s.t("Ошибка автозапуска", "Could not change autostart"),
                            Some(Settings),
                        );
                    }
                    s.auto_start = control::at_login();
                }
                Effect::Input(k, value) => {
                    if !k.write(value) {
                        s.notify(
                            s.t(
                                "Система отклонила изменение",
                                "The system declined the change",
                            ),
                            Some(Settings),
                        );
                    }
                    s.input = crate::settings_db::InputValues::current();
                }
                Effect::InstallUpdate => {
                    if let Some(link) = &self.updates.link {
                        platform::open_uri(link);
                    }
                }
                Effect::Sound(n, m) => {
                    std::thread::spawn(move || {
                        platform::volume(n, m);
                    });
                    self.last_status = Instant::now() - Duration::from_secs(5);
                }
                Effect::Export => {
                    if export(s).is_ok() {
                        s.notify(
                            s.t(
                                "Рисунок сохранён в «Изображениях»",
                                "Drawing saved in Pictures",
                            ),
                            Some(Board),
                        );
                    } else {
                        s.notify(
                            s.t("Не удалось сохранить рисунок", "Could not save drawing"),
                            None,
                        );
                    }
                }
                Effect::Resize => {
                    self.resize = true;
                    self.render = true;
                    self.desktop_dirty = true;
                    s.layout.slots.clear();
                }
                Effect::Copy(text) => {
                    clip.set_text(&text);
                    clip.store();
                }
                Effect::Paste => {
                    if let Some(t) = clip.wait_for_text() {
                        s.insert(&t);
                        s.caret_visible(&self.canvas);
                    }
                }
                Effect::RunPinned(path) => {
                    if !platform::spawn(&path, &[]) {
                        s.notify(
                            s.t(
                                "Не удалось запустить программу",
                                "App could not be launched",
                            ),
                            None,
                        );
                    }
                }
                Effect::Launch(target) if target == "luma:power" => {
                    queue(0, Event::Command(Command::Power));
                }
                Effect::Launch(target) => {
                    if !platform::launch(&target) {
                        s.notify(
                            s.t(
                                "Программа или модуль настроек не установлены",
                                "App or settings module unavailable",
                            ),
                            None,
                        );
                    }
                }
                Effect::FileOp(req) => {
                    crate::fileops::perform(req, &self.workers.out, &self.views, self.source, s)
                }
                Effect::Focus(task) => {
                    if let Some(x) = &self.x {
                        x.focus(task.hwnd as u32);
                    } else if let Some(w) = &self.way {
                        w.focus(task.hwnd);
                    }
                }
                Effect::Manage(task, cmd) => {
                    if let Some(x) = &self.x {
                        x.manage(task.hwnd as u32, cmd);
                    } else if let Some(w) = &self.way {
                        w.manage(task.hwnd, cmd);
                    }
                }
                Effect::RefreshTasks => self.need_tasks = true,
                Effect::ShowDesktop => {
                    if let Some(x) = &self.x {
                        x.show_desktop();
                    } else if let Some(w) = &self.way {
                        w.show_desktop();
                    }
                }
                Effect::Fullscreen => {
                    if let Some(v) = self.views.iter().find(|v| {
                        v.role == Windowed || matches!(v.role,Client(a) if s.active()==Some(a))
                    }) {
                        if v.full {
                            v.win.unfullscreen();
                        } else {
                            v.win.fullscreen();
                        }
                    }
                }
                Effect::Minimize => {
                    if let Some(a) = s.active() {
                        s.dispatch(Act::Fold(a), Rect::default());
                    }
                }
                Effect::Wallpaper(i) => {
                    if self.art.select(&self.canvas, i, &s.pref.picture).is_ok() {
                        self.wallpaper = Default::default();
                        s.wall_meta = None;
                        s.wall_pending = false;
                        s.paused_automatically = false;
                        s.pref.wall = i;
                        s.mark();
                        self.desktop_dirty = true;
                        self.render = true;
                    }
                }
                Effect::ChoosePicture | Effect::ChooseGlass => {
                    let glass = matches!(effect, Effect::ChooseGlass);
                    let parent = self
                        .views
                        .iter()
                        .find(|v| v.role == Client(Settings))
                        .map(|v| &v.win);
                    let dlg = gtk::FileChooserNative::new(
                        Some(if glass {
                            "Liquid Glass · Luma"
                        } else {
                            s.t("Выберите обои", "Select wallpaper")
                        }),
                        parent,
                        gtk::FileChooserAction::Open,
                        None,
                        None,
                    );
                    let filter = gtk::FileFilter::new();
                    if glass {
                        filter.set_name(Some("LumaGlass.luma"));
                        filter.add_pattern("*.luma");
                    } else {
                        filter.set_name(Some(s.t("Изображения и видео", "Images and videos")));
                        filter.add_mime_type("image/*");
                        filter.add_mime_type("video/*");
                    }
                    dlg.add_filter(filter);
                    glib::MainContext::default().spawn_local(async move {
                        let d = dlg;
                        let result = d.run_future().await;
                        if result == gtk::ResponseType::Accept
                            && let Some(p) = d.filename()
                        {
                            queue(
                                0,
                                Event::Command(if glass {
                                    Command::ImportGlass(p)
                                } else {
                                    Command::SetWallpaper(p)
                                }),
                            );
                        }
                        d.destroy();
                    });
                }
                Effect::MediaWall(p) => {
                    self.wallpaper.select(s, p, true);
                }
            }
        }
        Ok(())
    }
}
fn export(s: &State) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let a = s.draw_area;
    let w = (a.w * 2.).round() as u32;
    let h = (a.h * 2.).round() as u32;
    let c = Canvas::new(None, w, h)?;
    c.begin(1.);
    let b = r(0., 0., w as f32, h as f32);
    c.rect(b, WHITE);
    ui::draw_strokes(&c, &s.pref.strokes, b, 2.);
    c.end()?;
    let dir = s.folders.get(4).ok_or("Pictures")?;
    if !dir.is_dir() {
        return Err("Missing Pictures directory".into());
    }
    let path = dir.join(format!(
        "Luma-{}-{}.png",
        s.time.day.key(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    ));
    c.save(&path)
}
