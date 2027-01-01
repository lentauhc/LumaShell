//! Repeatable screenshots of the real renderer, with a deterministic clock
//! and sample content. No filenames or account details are read from the PC.
use crate::{
    assets::Art, data::*, files::*, geom::*, model::*, paint::Canvas, platform::Machine, ui,
};
use std::path::{Path, PathBuf};
type Output = Result<(), Box<dyn std::error::Error>>;
pub fn fixture() -> State {
    let now = Now {
        day: Day {
            y: 2026,
            m: 4,
            d: 1,
        },
        h: 9,
        m: 41,
        s: 0,
    };
    let mut s = State::new(Prefs::default(), now, true);
    s.status.battery = Some(100);
    s.status.online = true;
    s.status.sound = 0.54;
    s.status.audio = true;
    let gb = 1u64 << 30;
    s.system = Machine {
        user: "Алексей".into(),
        cpu: "AMD Ryzen 7".into(),
        gpu: "AMD Radeon Graphics".into(),
        os: "Windows 11".into(),
        ram: 32 * gb,
        free: 21 * gb,
        disk: 512 * gb,
        space: 290 * gb,
        cpu_load: 0.27,
        uptime: 10890,
        history: (0..80)
            .map(|i| {
                (0.3 + (i as f32 * 1.925).cos() * 0.07 + (i as f32 * 0.185).sin() * 0.16).abs()
            })
            .collect(),
        ..Default::default()
    };
    s.pref.todos = vec![
        Todo {
            text: "Забрать фотографии".into(),
            done: false,
            date: "2026-04-01".into(),
        },
        Todo {
            text: "Репетиция в 18:00".into(),
            done: false,
            date: "2026-04-06".into(),
        },
        Todo {
            text: "Поездка".into(),
            done: false,
            date: "2026-04-18".into(),
        },
    ];
    s.pref.notes=vec![Note{text:"Маршрут на выходные\n\nВстретиться у станции в 10:30. Пройти пешком до набережной, затем зайти на выставку.\n\nВзять с собой\n• фотоаппарат\n• запасной аккумулятор\n• блокнот".to_string(),stamp:now.stamp()},
        Note{text:"Планы на апрель\nРазобрать фотографии".to_string(),stamp:now.stamp()}];
    s.pref.contacts = vec![Contact {
        name: "Алексей".into(),
        detail: "alex@example.com".into(),
    }];
    s.folders = [
        "C:\\Users\\Alex",
        "Desktop",
        "Documents",
        "Downloads",
        "Pictures",
        "Music",
        "Videos",
        "C:\\",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    s.finder.path = s.folders[0].clone();
    for (i, name) in [
        "Видео",
        "Документы",
        "Загрузки",
        "Избранное",
        "Изображения",
        "Музыка",
        "Объекты 3D",
        "Проекты",
        "Рабочий стол",
        "Снимки экрана",
        "Ссылки",
        "Фото",
        "Черновик.txt",
        "Архив.zip",
        "Расписание.pdf",
    ]
    .iter()
    .enumerate()
    {
        s.finder.entries.push(File::new(
            s.finder.path.join(name),
            i < 12,
            (i + 1) as u64 * 7061,
            0,
        ));
    }
    s.finder.selected = Some(1);
    s.loaded = true;
    s.downloads.entries = s.finder.entries.iter().skip(12).cloned().collect();
    s.advance();
    s
}
fn snapshot(name: &str, dir: &Path, s: &mut State, c: &Canvas, art: &Art) -> Output {
    s.advance();
    c.begin(s.scale);
    ui::draw(s, c, art);
    c.end()?;
    c.save(&dir.join(format!("{name}.png")))?;
    Ok(())
}
pub fn render(dir: &Path, all: bool) -> Output {
    std::fs::create_dir_all(dir)?;
    let c = Canvas::new(None, 1610, 1046)?;
    let art = Art::new(&c, 0, "")?;
    let mut s = fixture();
    s.pref.english = true;
    s.pref.time24 = false;
    snapshot("Desktop", dir, &mut s, &c, &art)?;
    s.pref.english = false;
    s.pref.time24 = true;
    s.open_win(Settings);
    s.settings.page = Page::Appearance;
    snapshot("Settings", dir, &mut s, &c, &art)?;
    s.wins.clear();
    s.show_panel(Panel::Launchpad, Rect::default());
    s.work.editor.focus = None;
    snapshot("Applications", dir, &mut s, &c, &art)?;
    s.dismiss();
    s.open_win(Finder);
    s.show_panel(Panel::Center, Rect::default());
    snapshot("Finder", dir, &mut s, &c, &art)?;
    s.dismiss();
    s.wins.clear();
    s.pref.theme = 1;
    s.open_win(Notes);
    s.work.editor.focus = None;
    s.wins[0].b = s.wins[0].b.shift(-181., -42.);
    s.open_win(Calculator);
    s.wins[1].b = s.wins[1].b.shift(396., 50.);
    for key in ["1", "2", "×", "8", "="] {
        s.work.calc.key(key);
    }
    snapshot("Night", dir, &mut s, &c, &art)?;
    s.pref.theme = 0;
    s.wins.clear();
    s.on_desktop = true;
    s.pref.widgets = [true; 4];
    s.work.editor.focus = None;
    s.show_panel(Panel::Center, Rect::default());
    snapshot("Widgets", dir, &mut s, &c, &art)?;
    music_preview(dir, &c, &art)?;
    s.pref.widgets = [false; 4];
    s.dismiss();
    s.pointer = pt(720., 1000.);
    s.dock_hover = 10.7;
    s.dock_amount = 1.;
    s.show_panel(Panel::Menu(Menu::Apple), r(8., 1., 39., 32.));
    s.dock_amount = 0.;
    snapshot("Menu", dir, &mut s, &c, &art)?;
    let mut glass = fixture();
    glass.material = crate::glass::Pack::find(None);
    if glass.material.is_some() {
        glass.pref.style.enabled = true;
        glass.pref.style.bar = 1;
        glass.pref.style.indicator = 2;
        glass.pref.style.rounding = 0.96;
        glass.pref.widgets = [true; 4];
        glass.pref.english = false;
        glass.pref.time24 = true;
        glass.open_win(Settings);
        glass.page(Page::Plugins);
        glass.wins[0].b = glass.wins[0].b.shift(-104., -32.);
        glass.show_panel(Panel::Center, Rect::default());
        snapshot("LiquidGlass", dir, &mut glass, &c, &art)?;
        glass.dismiss();
        glass.pref.style.finish = 2;
        glass.pref.theme = 1;
        glass.page(Page::Dock);
        snapshot("LiquidDock", dir, &mut glass, &c, &art)?;
        glass.pref.style.finish = 1;
        glass.pref.theme = 0;
        glass.wins.clear();
        glass.open_win(Finder);
        snapshot("LiquidFinder", dir, &mut glass, &c, &art)?;
        #[cfg(windows)]
        {
            glass.shell = true;
            glass.update_folders(vec![
                r"C:\Users\Alex\Проекты".into(),
                r"C:\Users\Alex\Фото".into(),
                r"C:\Users\Alex\Снимки экрана".into(),
            ]);
            snapshot("LiquidQuickAccess", dir, &mut glass, &c, &art)?;
            glass.shell = false;
        }
        glass.wins.clear();
        glass.show_panel(Panel::Launchpad, Rect::default());
        snapshot("LiquidLauncher", dir, &mut glass, &c, &art)?;
    }
    if !all {
        return Ok(());
    }
    let c = Canvas::new(None, 1080, 740)?;
    let mut art = Art::new(&c, 0, "")?;
    let mut s = fixture();
    s.resize(1080, 740);
    for pg in PAGES {
        s.page(pg);
        s.pref.theme = if matches!(
            pg,
            Page::Power | Page::Wallpaper | Page::Sound | Page::Bluetooth | Page::Notifications
        ) {
            1
        } else {
            0
        };
        snapshot(&format!("pg-{pg:?}"), dir, &mut s, &c, &art)?;
    }
    s.pref.theme = 0;
    for a in [
        Finder, Calculator, Calendar, Clock, Notes, Contacts, Reminders, Board, Browser, Monitor,
        Help, About, Preview, Photos,
    ] {
        s.wins.clear();
        s.open_win(a);
        s.work.quick = s.finder.entries.first().cloned();
        snapshot(&format!("app-{a:?}"), dir, &mut s, &c, &art)?;
    }
    s.wins.clear();
    s.on_desktop = true;
    for (i, pan) in [
        Panel::Launchpad,
        Panel::Spotlight,
        Panel::Menu(Menu::Apple),
        Panel::Center,
        Panel::Battery,
        Panel::Today,
        Panel::Network,
        Panel::FolderName,
        Panel::Downloads,
        Panel::ConfirmReset,
    ]
    .into_iter()
    .enumerate()
    {
        s.show_panel(pan, r(10., 5., 32., 32.));
        snapshot(&format!("panel-{i}"), dir, &mut s, &c, &art)?;
    }
    s.dismiss();
    s.open_win(Finder);
    s.open_win(Settings);
    s.open_win(Calculator);
    s.open_win(Calendar);
    s.panel = Panel::Mission;
    snapshot("mission", dir, &mut s, &c, &art)?;
    s.wins.clear();
    s.panel = Panel::Closed;
    s.pref.side = 1;
    s.pref.wall = 2;
    art.select(&c, 2, "")?;
    s.page(Page::Dock);
    snapshot("left", dir, &mut s, &c, &art)?;
    let c = Canvas::new(None, 1920, 1080)?;
    let art = Art::new(&c, 0, "")?;
    let mut s = fixture();
    s.resize(1920, 1080);
    snapshot("wide", dir, &mut s, &c, &art)?;
    let c = Canvas::new(None, 1280, 720)?;
    let art = Art::new(&c, 0, "")?;
    let mut s = fixture();
    s.dpi = 1.5;
    s.resize(1280, 720);
    s.page(Page::Dock);
    snapshot("small", dir, &mut s, &c, &art)?;
    s.show_panel(Panel::Launchpad, Rect::default());
    snapshot("small-apps", dir, &mut s, &c, &art)?;
    Ok(())
}
fn music_preview(dir: &Path, c: &Canvas, art: &Art) -> Output {
    use crate::{
        assets::Pixels,
        now_playing::{Cover, Track},
    };
    let mut s = fixture();
    // Original landscape for the offline UI sample. No system media access.
    let cover = Pixels::generate(256, 256, |x, y| {
        let x = x as f32 / 255.;
        let y = y as f32 / 255.;
        let mut color = rgb(0x5030a3).mix(rgb(0xff796c), (y * 2.).min(1.));
        if (x - 0.64).hypot(y - 0.4) < 0.2 {
            color = rgb(0xffdf9d);
        }
        for (j, pigment) in [0xc85270, 0x843365, 0x41235b, 0x231740]
            .into_iter()
            .enumerate()
        {
            let v = j as f32;
            if y > 0.49
                + v * 0.105
                + 0.074 * (x * 6. + v * 2.).sin()
                + 0.04 * (x * 13. - v * 2.).cos()
            {
                color = rgb(pigment);
            }
        }
        let [b, g, r, _] = color.0.to_le_bytes();
        [b, g, r, 255]
    });
    s.track = Track {
        title: "Afterglow".into(),
        can_toggle: true,
        can_previous: true,
        can_next: true,
        artist: "Luma Studio".into(),
        available: true,
        playing: true,
        elapsed: 83,
        duration: 256,
        seekable: true,
        cover: Some(Cover(std::sync::Arc::new(cover))),
        ..Default::default()
    };
    c.begin(1.);
    ui::music_gallery(&s, c, art);
    c.end()?;
    c.save(&dir.join("MusicWidgets.png"))?;
    s.page(Page::Widgets);
    snapshot("MusicSettings", dir, &mut s, c, art)?;
    desktop_preview(dir, &mut s, c, art)
}

// Only render these optional samples when the separate plugin files are available.
fn desktop_preview(dir: &Path, s: &mut State, c: &Canvas, art: &Art) -> Output {
    use crate::addons::{
        Command as Cmd, DYNAMIC, WEATHER,
        weather::{Current, Report},
    };
    s.pref.addons.fill(true);
    s.init_addons();
    if !s.addons.on(DYNAMIC) || !s.addons.on(WEATHER) {
        return Ok(());
    }
    s.pref.motion = false;
    s.pref.theme = 1;
    s.pref.island_look = AccessoryLook {
        layout: 2,
        palette: 1,
        material: 2,
        transparency: 0.24,
        outline: 0.52,
        rounding: 0.90,
    };
    s.pref.weather_look = AccessoryLook {
        layout: 2,
        palette: 2,
        material: 1,
        transparency: 0.22,
        outline: 0.48,
        rounding: 0.89,
    };
    s.pref.weather_city = "Сочи".into();
    s.addons.city.clone_from(&s.pref.weather_city);
    s.addons.weather.report = Some(Report {
        place: "Сочи, RU".into(),
        now: Current {
            temperature_2m: 21.,
            apparent_temperature: 22.,
            weather_code: 2,
            wind_speed_10m: 2.6,
            relative_humidity_2m: 65,
            wind_gusts_10m: 4.7,
            is_day: 1,
        },
    });
    s.pref.widgets.fill(false);
    s.pref.music_widget = false;
    s.page(Page::Plugins);
    s.toast = None;
    s.tick_addons();
    s.animate_addons(Some((0, pt(1296., 473.), s.screen.w)), true);
    s.areas.clear();
    s.set_offset(Scroll::Side, 2000.);
    // Locate the card from actual hit regions. Text metrics differ by platform.
    for (target, name) in [(DYNAMIC, "IslandSettings"), (WEATHER, "WeatherSettings")] {
        for page in 0..24 {
            let offset = 120. * page as f32;
            s.set_offset(Scroll::Prefs, offset);
            s.advance();
            c.begin(s.scale);
            ui::draw(s, c, art);
            c.end()?;
            if let Some(h) = s
                .hits
                .iter()
                .find(|h| h.act == Act::Addon(target) && h.rect.h > 25.)
            {
                let top = s.win(Settings).unwrap().b.y;
                s.set_offset(Scroll::Prefs, (offset + h.rect.cy() - top - 106.).max(0.));
                break;
            }
        }
        snapshot(name, dir, s, c, art)?;
    }
    s.wins.clear();
    s.on_desktop = true;
    s.island_command(Cmd::Toggle);
    s.tick_addons();
    snapshot("DynamicIsland", dir, s, c, art)
}
