#[cfg(target_os = "linux")]
use crate::keys::*;
use crate::{
    assets::Art, data::*, files::*, geom::*, model::*, paint::Canvas, platform, showcase::fixture,
    tools::*, ui,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[test]
fn launch_grid_cache_tracks_search_pins_and_same_size_catalog_replacements() {
    let mut s = fixture();
    s.shell = true;
    s.show_panel(Panel::Launchpad, Rect::default());
    s.pref.sync_pins = false;
    let link = |name: &str| Link {
        name: name.into(),
        search: name.to_lowercase(),
        key: name.into(),
        target: String::new(),
        executable: String::new(),
        pin_rank: None,
        id: None,
    };
    s.set_catalog(vec![link("Nebula Viewer"), link("Mock Suite")]);
    s.search.category = 2;
    assert_eq!(s.apps(), vec![Icon::Link(0), Icon::Link(1)]);
    s.search.text = "mock".into();
    assert_eq!(s.apps(), vec![Icon::Link(1)]);
    s.set_catalog(vec![link("Mock Suite"), link("Nebula Viewer")]);
    assert_eq!(s.apps(), vec![Icon::Link(0)]);
    s.search.category = 3;
    assert!(s.apps().is_empty());
    s.dispatch(Act::Pin(Icon::Link(0)), Rect::default());
    assert_eq!(s.apps(), vec![Icon::Link(0)]);
}
#[test]
fn launcher_background_finishes_even_without_animation_pack() {
    let mut s = fixture();
    s.demo = false;
    s.pref.motion = true;
    s.show_panel(Panel::Launchpad, Rect::default());
    assert!(s.animate_grid());
    s.panel_since = Instant::now() - Duration::from_secs(1);
    assert!(!s.animate_grid());
    s.pref.motion = false;
    s.show_panel(Panel::Launchpad, Rect::default());
    assert!(!s.animate_grid());
}

#[cfg(windows)]
mod shell_sync {
    use super::*;
    use crate::platform::pins::{Answer, Request};
    fn taskbar() -> State {
        let mut s = fixture();
        s.shell = true;
        s.pref.sync_pins = true;
        s.pref.dock = vec![Pin::Local(Finder), Pin::Local(Apps), Pin::Local(Settings)];
        s.programs = ["One", "Two", "Three"]
            .into_iter()
            .map(|n| Link {
                pin_rank: None,
                executable: String::new(),
                id: None,
                name: n.into(),
                key: n.into(),
                target: format!("shell:AppsFolder\\{n}"),
                search: n.into(),
            })
            .collect();
        s
    }
    #[test]
    fn taskbar_import_never_exports_and_dragged_order_survives_changes() {
        let mut s = taskbar();
        s.programs[0].pin_rank = Some(0);
        s.programs[1].pin_rank = Some(1);
        s.import_pins(false);
        assert_eq!(s.pref.dock[2], Pin::Windows("One".into()));
        s.programs[0].pin_rank = Some(1);
        s.programs[1].pin_rank = Some(0);
        s.import_pins(false);
        assert_eq!(s.pref.dock[2], Pin::Windows("Two".into()));
        s.pref.dock.swap(2, 3);
        s.pref.dock.push(Pin::Local(Calendar));
        s.programs[2].pin_rank = Some(2);
        s.import_pins(false);
        assert_eq!(
            &s.pref.dock[2..5],
            &[
                Pin::Windows("One".into()),
                Pin::Windows("Two".into()),
                Pin::Windows("Three".into())
            ]
        );
        s.programs[0].pin_rank = None;
        s.import_pins(false);
        assert!(!s.pinned(Icon::Link(0)));
        assert!(s.pinned(Icon::Local(Calendar)) && s.pref.sync_pins);
        assert!(
            !s.effects
                .iter()
                .any(|e| matches!(e, Effect::Job(Job::Pins(_))))
        );
    }
    #[test]
    fn explicit_pin_and_unpin_enqueue_only_the_selected_application() {
        let mut s = taskbar();
        for pin in [true, false] {
            s.effects.clear();
            s.dispatch(Act::Pin(Icon::Link(1)), Rect::default());
            assert!(s.pref.sync_pins);
            assert_eq!(s.pinned(Icon::Link(1)), pin);
            assert!(
                matches!(s.effects.as_slice(),[Effect::Job(Job::Pins(Request::Taskbar{target,pin:p}))] if *p==pin && target==r"shell:AppsFolder\Two")
            );
            s.programs[1].pin_rank = pin.then_some(0);
            s.import_pins(false);
            assert_eq!(
                s.pref
                    .dock
                    .iter()
                    .filter(|k| **k == Pin::Windows("Two".into()))
                    .count(),
                pin as usize
            );
        }
        s.effects.clear();
        s.dispatch(Act::Pin(Icon::Local(Clock)), Rect::default());
        s.toggle(Toggle::SyncPins);
        s.dispatch(Act::Pin(Icon::Link(0)), Rect::default());
        assert!(!s.pref.sync_pins && s.pinned(Icon::Link(0)));
        assert!(
            !s.effects
                .iter()
                .any(|e| matches!(e, Effect::Job(Job::Pins(_))))
        );
        s.programs[2].pin_rank = Some(0);
        s.toggle(Toggle::SyncPins);
        assert!(s.pinned(Icon::Link(2)) && s.pinned(Icon::Link(0)) && s.pinned(Icon::Local(Clock)));
    }
    #[test]
    fn quick_access_context_targets_the_right_folder_even_after_reordering() {
        let mut s = taskbar();
        s.open_win(Finder);
        let folder = PathBuf::from(r"D:\Pinned");
        let another = PathBuf::from(r"D:\Other");
        s.pref.pinned_dirs.clear();
        s.update_folders(vec![folder.clone(), another.clone()]);
        let b = r(25., 100., 120., 25.);
        s.hits = vec![Hit {
            rect: b,
            act: Act::File(FilesCmd::Sidebar(s.folders.len())),
            owner: Some(Finder),
        }];
        s.context(b.mid());
        assert_eq!(s.panel, Panel::Menu(Menu::FolderLink));
        let pin = Act::File(FilesCmd::Pin);
        assert!(
            s.menu_items(Menu::FolderLink)
                .iter()
                .any(|entry| entry.2 == pin)
        );
        s.update_folders(vec![another.clone(), folder.clone()]);
        s.effects.clear();
        s.dispatch(pin, b);
        assert!(
            matches!(s.effects.as_slice(),[Effect::Job(Job::Pins(Request::Folder{path,pin:false}))] if path==&folder)
        );
        s.finder.entries = vec![File::new(r"D:\Selected".into(), true, 0, 0)];
        s.hits[0].act = Act::File(FilesCmd::Item(0));
        s.context(b.mid());
        assert_eq!(s.panel, Panel::Menu(Menu::FileItem));
        assert!(
            s.menu_items(Menu::FileItem)
                .iter()
                .any(|entry| entry.2 == pin)
        );
        s.effects.clear();
        s.dispatch(pin, b);
        assert!(
            matches!(s.effects.as_slice(),[Effect::Job(Job::Pins(Request::Folder{path,pin:true}))] if path==&PathBuf::from(r"D:\Selected"))
        );
    }
    #[test]
    fn favorites_are_deduplicated_and_do_not_replace_local_pins() {
        let mut s = taskbar();
        let root = PathBuf::from(r"C:\Root");
        let local = PathBuf::from(r"C:\Документы\Папка");
        let favorite = PathBuf::from(r"D:\Work\Files");
        s.folders = vec![root.clone()];
        s.pref.pinned_dirs = vec![local.clone()];
        s.pins_reply(Answer::Folders(Some(vec![
            root,
            local.clone(),
            favorite.clone(),
            PathBuf::from(r"d:\work\files"),
        ])));
        assert_eq!(s.folder_count(), 3);
        assert_eq!(s.folder_at(2), Some(&favorite));
        s.pins_reply(Answer::Folders(None));
        assert_eq!(s.folder_count(), 3);
        s.toggle(Toggle::QuickAccess);
        assert_eq!(s.folder_count(), 2);
        assert_eq!(s.folder_at(2), None);
        s.toggle(Toggle::QuickAccess);
        assert_eq!(s.folder_count(), 3);
        s.effects.clear();
        s.finder.path = favorite.clone();
        s.file_cmd(FilesCmd::Pin, None);
        assert!(
            matches!(s.effects.as_slice(),[Effect::Job(Job::Pins(Request::Folder{path,pin:false}))] if path==&favorite)
        );
        s.pins_reply(Answer::Folder {
            path: favorite.clone(),
            pin: false,
            ok: true,
        });
        assert_eq!(s.folder_count(), 2);
        s.effects.clear();
        s.file_cmd(FilesCmd::Pin, None);
        assert!(
            matches!(s.effects.as_slice(),[Effect::Job(Job::Pins(Request::Folder{path,pin:true}))] if path==&favorite)
        );
        s.pins_reply(Answer::Folder {
            path: favorite.clone(),
            pin: true,
            ok: false,
        });
        assert_eq!(s.folder_count(), 2);
        assert_eq!(s.pref.pinned_dirs, vec![local]);
    }
}

#[test]
fn leap_year_and_month_navigation() {
    let leap = Day {
        y: 2024,
        m: 2,
        d: 29,
    };
    assert_eq!(leap.month_length(), 29);
    assert_eq!(
        leap.shift(12),
        Day {
            y: 2025,
            m: 2,
            d: 28
        }
    );
    assert_eq!(Day { y: 1900, ..leap }.month_length(), 28);
    assert_eq!(Day { y: 2000, ..leap }.month_length(), 29);
    let jan = Day {
        y: 2026,
        m: 1,
        d: 1,
    };
    assert_eq!(jan.wd(true), "Thu");
    assert_eq!(jan.wd(false), "Чт");
    assert_eq!(jan.grid(0).key(), "2025-12-29");
    assert_eq!(jan.shift(-1).key(), "2025-12-01");
    for month in 0..1200 {
        let day = jan.shift(month);
        for i in 0..42 {
            let d = day.grid(i);
            assert!(d.d > 0 && d.d <= d.month_length());
            assert_eq!(d.weekday(), i as usize % 7);
        }
    }
}
#[test]
fn clocks_in_both_languages() {
    let mut n = fixture().time;
    assert_eq!(n.day.short(true), "Wed Apr 1");
    assert_eq!(n.clock(false, false), "9:41 AM");
    n.h = 12;
    assert_eq!(n.clock(false, true), "12:41:00 PM");
    n.h = 0;
    assert_eq!(n.clock(false, false), "12:41 AM");
    assert_eq!(n.clock(true, false), "00:41");
    assert_eq!(duration(Duration::from_secs(3672), false), "01:01:12");
}
#[test]
fn calc_precedence_operators_and_invalid_input() {
    for (expr, expected) in [
        ("2 + 3 * 5", 17.),
        ("2×(4+6)", 20.),
        ("-2÷(-4)", 0.5),
        ("-20%*60", -12.),
        ("3.25+2,75", 6.),
        ("10 - 7 - 2", 1.),
    ] {
        assert_eq!(calculate(expr), Some(expected), "{expr}");
    }
    for expr in [
        "", "3 / 0", "1..8", "1=2", "word", "9*(2+3", "((()))", "1-", "1)", "()5",
    ] {
        assert!(calculate(expr).is_none(), "{expr}");
    }
    let mut calc = Calc::default();
    for key in ["1", "2", "×", "8", "="] {
        calc.key(key);
    }
    assert_eq!(calc.display(), "96");
    calc.key("±");
    assert_eq!(calc.display(), "-96");
    calc.key("AC");
    assert_eq!(calc.display(), "0");
}
#[test]
fn editor_handles_surrogate_pairs_and_undo() {
    let input = "Один🌤два";
    assert_eq!(previous(input, "Один🌤".len()), "Один".len());
    assert_eq!(next(input, "Один".len()), "Один🌤".len());
    assert_eq!(utf8pos(input, 6), "Один🌤".len());
    let mut e = Editor::default();
    e.focus(Field::Note, input, false);
    e.jump("Один".len(), false);
    e.jump("Один🌤".len(), true);
    let new = e.replace(input, " и ");
    assert_eq!(new, "Один и два");
    let old = e.restore(&new, true).unwrap();
    assert_eq!(old, input);
    assert_eq!(e.restore(input, false).unwrap(), new);
    let mut s = fixture();
    s.open_win(Notes);
    s.focus_field(Field::Note, true);
    s.insert("a\nб\n🙂");
    assert_eq!(s.text(Field::Note), "a\nб\n🙂");
    s.edit(Edit::Undo);
    assert!(s.text(Field::Note).starts_with("Маршрут"));
}
#[test]
fn browser_builds_https_queries() {
    assert_eq!(web_target("example.org"), "https://example.org");
    assert_eq!(web_target("https://example.com/x"), "https://example.com/x");
    assert_eq!(
        web_target("а б&"),
        "https://www.google.com/search?q=%D0%B0%20%D0%B1%26"
    );
    assert!(web_target("file:///C:/doc.txt").starts_with("https://www.google.com/"));
}
#[test]
fn preferences_round_trip_and_look_reset() {
    let root = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target"));
    let file = root
        .join("luma-tests")
        .join(format!("profile-{}.json", std::process::id()));
    let mut f = fixture().pref;
    f.theme = 1;
    f.english = true;
    f.hotkeys = true;
    f.animate_apps = false;
    f.window_motion = crate::transition::Style::Dust;
    f.pinned_dirs.push(PathBuf::from(r"C:\Пример"));
    f.save(&file).unwrap();
    let mut other = Prefs::load(&file).unwrap();
    assert_eq!(other.theme, 1);
    assert!(!other.animate_apps);
    assert_eq!(other.window_motion, crate::transition::Style::Dust);
    assert_eq!(f.notes[0].text, other.notes[0].text);
    other.side = 230;
    other.accent = 999;
    other.scale = 999.;
    other.weather_look.transparency = -1.;
    other.island_look.layout = 55;
    other.island_look.outline = 999.;
    other.dock.clear();
    other.save(&file).unwrap();
    let mut restored = Prefs::load(&file).unwrap();
    assert_eq!(restored.weather_look.transparency, 0.);
    assert_eq!(restored.island_look.layout, 2);
    assert_eq!(restored.island_look.outline, 1.);
    assert!(restored.scale <= 1.5 && restored.side <= 2 && restored.accent < ACCENTS.len());
    assert!(restored.dock.contains(&Pin::Local(Finder)));
    assert!(restored.dock.contains(&Pin::Local(Apps)));
    restored.reset_look();
    assert_eq!(f.notes[0].text, restored.notes[0].text);
    assert_eq!(restored.theme, 0);
    assert_eq!(f.contacts.len(), restored.contacts.len());
    assert_eq!(f.todos.len(), restored.todos.len());
    assert_eq!(f.pinned_dirs, restored.pinned_dirs);
    std::fs::remove_file(file).unwrap();
}
#[test]
fn docking_fits_all_monitor_shapes_and_never_overlaps() {
    let mut s = fixture();
    s.demo = false;
    for (w, h) in [
        (800, 600),
        (1366, 768),
        (1920, 1080),
        (3840, 2160),
        (2560, 1600),
        (1080, 1920),
        (3440, 1440),
    ] {
        for dpi in [1., 1.25, 1.5, 2.] {
            for side in 0..=2 {
                s.pref.side = side;
                s.dpi = dpi;
                s.resize(w, h);
                for (size, zoom) in [(28., 1.2), (42., 1.52), (78., 2.1)] {
                    s.pref.dock_size = size;
                    s.pref.zoom = zoom;
                    s.advance();
                    let hovering = s.dock_items[12].1.mid();
                    s.pointer = hovering;
                    s.dock_amount = 1.;
                    s.dock_hover = 12.;
                    s.tick = Instant::now() - Duration::from_millis(100);
                    s.advance();
                    let b = s.dock_area;
                    assert!(
                        b.x >= 0. && b.y >= 34. && b.end() <= s.screen.w && b.bot() <= s.screen.h,
                        "{w}x{h} dpi {dpi} side {side} {b:?}"
                    );
                    for pair in s.dock_items.windows(2) {
                        let (a, z) = (pair[0].1, pair[1].1);
                        assert!(a.intersect(z).w * a.intersect(z).h <= 0.);
                        assert!(s.screen.contains(a.mid()));
                    }
                    assert!(s.work_area().w >= 620. && s.work_area().h >= 400.);
                }
            }
        }
    }
}
#[test]
fn search_and_pin_windows_apps_by_key() {
    let mut s = fixture();
    s.programs = vec![Link {
        pin_rank: None,
        executable: String::new(),
        id: None,
        name: "Тест".into(),
        key: "app.identifier".into(),
        target: "app".into(),
        search: "тест".into(),
    }];
    s.show_panel(Panel::Launchpad, Rect::default());
    s.insert("ТЕСТ");
    assert_eq!(s.apps(), vec![Icon::Link(0)]);
    s.dispatch(Act::Pin(Icon::Link(0)), Rect::default());
    assert!(s.dock().contains(&Icon::Link(0)));
    s.show_panel(Panel::Spotlight, Rect::default());
    s.insert("2*7");
    assert_eq!(s.results()[0], Match::Math("14".into()));
    s.dispatch(Act::Pin(Icon::Link(0)), Rect::default());
    assert!(!s.dock().contains(&Icon::Link(0)));
    s.dispatch(Act::Pin(Icon::Local(Finder)), Rect::default());
    assert!(s.pinned(Icon::Local(Finder)));
}
#[test]
fn stale_folder_result_cannot_replace_current_folder() {
    let mut s = fixture();
    s.read(Finder, PathBuf::from("first"), true);
    let ticket = s.finder.ticket;
    s.read(Finder, PathBuf::from("second"), true);
    s.read_reply(Finder, ticket, None);
    assert!(s.finder.loading);
    assert!(!s.finder.error);
    s.read_reply(
        Finder,
        s.finder.ticket,
        Some(vec![
            File::new(PathBuf::from("x.txt"), false, 10, 3),
            File::new(PathBuf::from("A.txt"), false, 20, 2),
            File::new(PathBuf::from("z"), true, 0, 1),
        ]),
    );
    assert!(!s.finder.loading);
    assert_eq!(s.finder.entries[0].name, "z");
    assert_eq!(s.finder.entries[1].name, "A.txt");
    s.finder.filter = "X.TXT".into();
    assert_eq!(s.finder.visible(), vec![2]);
    s.file_cmd(FilesCmd::Back, None);
    assert_eq!(s.finder.path, PathBuf::from("first"));
    s.file_cmd(FilesCmd::Forward, None);
    assert_eq!(s.finder.path, PathBuf::from("second"));
}
#[test]
fn windows_minimize_maximize_and_recover_after_scale_change() {
    let mut s = fixture();
    let z = Rect::default();
    s.open_win(Finder);
    s.open_win(Notes);
    assert_eq!(s.active(), Some(Notes));
    s.dispatch(Act::Fold(Notes), z);
    assert_eq!(s.active(), Some(Finder));
    s.dispatch(Act::Max(Finder), z);
    assert!(s.win(Finder).unwrap().previous.is_some());
    s.resize(1024, 700);
    s.dispatch(Act::Max(Finder), z);
    let b = s.win(Finder).unwrap().b;
    assert!(b.bot() <= s.screen.h && b.end() <= s.screen.w);
    s.dispatch(Act::App(Notes), z);
    assert_eq!(s.active(), Some(Notes));
    assert_eq!(s.wins.len(), 2);
    s.dispatch(Act::Close(Notes), z);
    assert_eq!(s.active(), Some(Finder));
    s.dispatch(Act::HideAll, z);
    assert!(s.active().is_none());
    s.dispatch(Act::HideAll, z);
    assert_eq!(s.active(), Some(Finder));
}
#[test]
fn calendar_event_and_timer() {
    let mut s = fixture();
    s.launch_app(Calendar);
    s.dispatch(
        Act::Date(Day {
            y: 2028,
            m: 2,
            d: 29,
        }),
        Rect::default(),
    );
    s.dispatch(Act::Event, Rect::default());
    s.insert("Тест");
    s.accept();
    assert_eq!(s.pref.todos[0].date, "2028-02-29");
    s.dispatch(Act::Todo(0), Rect::default());
    assert!(s.pref.todos[0].done);
    s.work.timer_length = Duration::from_secs(1);
    s.work.timer.since = Some(Instant::now() - Duration::from_secs(2));
    s.advance();
    assert!(s.work.timer.since.is_none());
    assert_eq!(s.toast.as_ref().unwrap().app, Some(Clock));
}

struct Surface {
    c: Canvas,
    art: Art,
    #[cfg(windows)]
    _apartment: platform::Apartment,
}
impl Surface {
    fn new(w: u32, h: u32) -> Self {
        #[cfg(windows)]
        let apt = platform::Apartment::new().unwrap();
        let c = Canvas::new(None, w, h).unwrap();
        let art = Art::new(&c, 0, "").unwrap();
        Self {
            c,
            art,
            #[cfg(windows)]
            _apartment: apt,
        }
    }
    fn render(&self, s: &mut State) {
        s.advance();
        self.c.begin(s.scale);
        ui::draw(s, &self.c, &self.art);
        self.c.end().unwrap();
        for h in &s.hits {
            assert!(
                h.rect.w > 0.
                    && h.rect.h > 0.
                    && h.rect.x >= 0.
                    && h.rect.y >= 0.
                    && h.rect.bot() <= s.screen.h + 0.1
                    && h.rect.end() <= s.screen.w + 0.1,
                "bad hit {h:?}"
            );
        }
    }
    fn click(&self, s: &mut State, a: Act) {
        let p = s
            .hits
            .iter()
            .rev()
            .find(|h| h.act == a && s.hit(h.rect.mid()).act == a)
            .unwrap_or_else(|| panic!("unreachable {a:?}"))
            .rect
            .mid();
        s.move_pointer(p, &self.c);
        s.down(p, &self.c, false);
        s.up(p);
        self.render(s);
    }
}
#[test]
fn thumbnail_sweep_keeps_all_monitors_and_allows_reload() {
    let mut s = fixture();
    let file = |name: &str| File::new(PathBuf::from(name), false, 123, 0);
    s.finder.entries = vec![file("visible.png"), file("scrolled.png")];
    s.desktop.entries = vec![file("other-screen.png")];
    s.work.quick = Some(file("preview.png"));
    let hit = |cmd| Hit {
        act: Act::File(cmd),
        ..Hit::default()
    };
    s.hits = vec![hit(FilesCmd::Item(0))];
    let other = [hit(FilesCmd::Desk(0))];
    let past = Instant::now() - Duration::from_secs(3);
    s.requests = [
        "file:visible.png",
        "file:scrolled.png",
        "file:other-screen.png",
        "file:preview.png",
        "app",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    s.thumbnail_sweep = Some(Instant::now());
    assert!(!s.trim_thumbnails(other.iter()));
    s.thumbnail_sweep = Some(past);
    assert!(s.trim_thumbnails(other.iter()));
    assert_eq!(s.requests.len(), 4);
    assert!(!s.requests.contains("file:scrolled.png"));
    s.hits.push(hit(FilesCmd::Item(1)));
    s.prepare_icons();
    assert!(s.requests.contains("file:scrolled.png"));
    assert!(s.thumbnail_sweep.is_some());
}

#[test]
fn dock_transparency_round_trips_and_resets_only_the_dock() {
    let mut s = fixture();
    s.pref = serde_json::from_str(r#"{"glass":0.43,"style":{"dock_tint":0.32}}"#).unwrap();
    assert_eq!(s.pref.style.dock_transparency, None);
    assert_eq!(s.pref.style.dock_border_transparency, 0.);
    s.pref.style.dock_transparency = Some(0.25);
    s.pref.style.dock_border_transparency = 0.87;
    s.pref = serde_json::from_slice(&serde_json::to_vec(&s.pref).unwrap()).unwrap();
    assert_eq!(s.pref.style.dock_transparency, Some(0.25));
    assert_eq!(s.pref.style.dock_border_transparency, 0.87);
    s.dispatch(Act::ResetDockTransparency, Rect::default());
    assert_eq!(s.pref.style.dock_transparency, None);
    assert_eq!(s.pref.style.dock_border_transparency, 0.);
    assert_eq!(s.pref.glass, 0.43);
    assert_eq!(s.pref.style.dock_tint, 0.32);
}

#[test]
fn dock_background_outline_and_icon_have_independent_alpha() {
    let mut q = Surface::new(240, 88);
    let mut s = fixture();
    s.screen = r(0., 0., 240., 88.);
    s.shell = true;
    s.demo = false;
    s.scale = 1.;
    s.pointer = pt(-1., -1.);
    s.dock_visible = 1.;
    s.dock_area = r(8., 8., 224., 72.);
    s.dock_items = vec![(Icon::Link(0), r(32., 20., 48., 48.))];
    s.set_catalog(vec![Link {
        name: "Test".into(),
        key: "glyph".into(),
        search: "test".into(),
        target: String::new(),
        executable: String::new(),
        pin_rank: None,
        id: None,
    }]);
    s.material = Some(crate::glass::Pack::fixture());
    s.pref.style.glass_dock = true;
    s.pref.style.dock_tint = 0.85;
    let glyph = crate::assets::Pixels::generate(48, 48, |x, y| {
        if (18..30).contains(&x) || (18..30).contains(&y) {
            [32, 64, 90, 255]
        } else {
            [0; 4]
        }
    })
    .app_icon()
    .unwrap()
    .texture(&q.c)
    .unwrap();
    q.art.extra.get_mut().insert("glyph".into(), glyph);
    let render = |s: &State| {
        let hits = ui::edge_scaled(s, &q.c, &q.art, false, pt(0., 0.), 1.);
        q.c.end().unwrap();
        assert!(hits.iter().any(|h| h.act == Act::Dock(Icon::Link(0))));
        let mut out = vec![0; 240 * 88 * 4];
        q.c.copy_bgra(&mut out).unwrap();
        move |x: usize, y: usize| out[(y * 240 + x) * 4 + 3]
    };
    for glass in [false, true] {
        s.pref.style.enabled = glass;
        s.pref.style.dock_border_transparency = 1.;
        for (t, alpha) in [(0., 255), (0.5, 128), (1., 0)] {
            s.pref.style.dock_transparency = Some(t);
            let px = render(&s);
            assert!(px(140, 44).abs_diff(alpha) <= 1);
            assert!(px(40, 28).abs_diff(alpha) <= 1, "backplate behind icon");
            assert_eq!(px(56, 44), 255);
        }
        let clear = render(&s);
        assert!((6..14).all(|y| clear(140, y) <= 1));
        s.pref.style.dock_border_transparency = 0.;
        let rim = render(&s);
        assert!((6..14).any(|y| rim(140, y) > 10));
        assert!(rim(140, 44) <= 1);
    }
}

#[test]
fn reference_render_stays_aligned() {
    let q = Surface::new(1610, 1046);
    let mut s = fixture();
    s.pref.english = true;
    s.pref.time24 = false;
    q.render(&mut s);
    let mut bytes = vec![0; 1610 * 1046 * 4];
    q.c.copy_bgra(&mut bytes).unwrap();
    let reference = image::load_from_memory(include_bytes!("../assets/reference.png"))
        .unwrap()
        .to_rgb8();
    let mut total = 0u64;
    let mut dock = 0u64;
    let mut bar = 0u64;
    for (i, px) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let x = i % 1610;
        let y = i / 1610;
        let rgb = reference.get_pixel(x as u32, y as u32).0;
        let diff = (0..3)
            .map(|ch| rgb[ch].abs_diff(px[2 - ch]) as u64)
            .sum::<u64>();
        total += diff;
        if y >= 968 {
            dock += diff;
        }
        if y < 35 {
            bar += diff;
        }
    }
    let mean = |sum: u64, height: usize| sum as f64 / (1610 * height * 3) as f64;
    println!(
        "Reference mean absolute channel error in 8-bit units. All {:.3}, bar {:.2}, dock {:.2}",
        mean(total, 1046),
        mean(bar, 35),
        mean(dock, 78)
    );
    assert!(mean(total, 1046) < 6.);
    assert!(mean(dock, 78) < 35.);
    assert!((s.dock_area.x - 92.).abs() < 3.);
    assert!((s.dock_items[0].1.x - 107.).abs() < 2.);
    assert!((s.dock_items[22].1.x - 1325.).abs() < 2.);
    assert_eq!(s.dock_items.len(), 25);
}
#[test]
fn responsive_ui_and_search_input() {
    let q = Surface::new(1280, 720);
    let mut s = fixture();
    s.dpi = 1.5;
    s.resize(1280, 720);
    s.pref.motion = false;
    q.render(&mut s);
    q.click(&mut s, Act::Dock(Icon::Local(Settings)));
    q.click(&mut s, Act::Page(Page::Dock));
    q.click(&mut s, Act::Toggle(Toggle::Enlarge));
    assert!(!s.pref.enlarge);
    q.click(&mut s, Act::Close(Settings));
    q.click(&mut s, Act::Dock(Icon::Local(Apps)));
    for ch in "кальк".chars() {
        s.type_char(ch);
    }
    s.key(VK_RETURN, false, false, false, &q.c);
    q.render(&mut s);
    assert_eq!(s.active(), Some(Calculator));
    q.click(&mut s, Act::Calc("3"));
    q.click(&mut s, Act::Calc("×"));
    q.click(&mut s, Act::Calc("5"));
    q.click(&mut s, Act::Calc("="));
    assert_eq!(s.work.calc.display(), "15");
    s.key(VK_SPACE, true, false, false, &q.c);
    q.render(&mut s);
    assert_eq!(s.panel, Panel::Spotlight);
    for ch in "finder".chars() {
        s.type_char(ch);
    }
    s.key(VK_RETURN, false, false, false, &q.c);
    q.render(&mut s);
    assert_eq!(s.active(), Some(Finder));
}
#[test]
fn render_all_settings_and_overlay_panels_at_minimum_size() {
    let q = Surface::new(812, 580);
    let mut s = fixture();
    s.resize(812, 580);
    for (i, page) in PAGES.iter().enumerate() {
        s.pref.english = i % 2 == 1;
        s.pref.theme = (i % 2) as u8;
        s.page(*page);
        q.render(&mut s);
        let last = s
            .areas
            .iter()
            .find(|a| a.zone == Scroll::Prefs)
            .unwrap()
            .max;
        s.set_offset(Scroll::Prefs, last);
        q.render(&mut s);
    }
    for a in [
        Finder, Calculator, Notes, Clock, Reminders, Browser, Help, Monitor, Board, About,
        Calendar, Contacts, Videos, Photos, Music,
    ] {
        s.wins.clear();
        s.open_win(a);
        q.render(&mut s);
        assert!(
            s.hits.iter().any(|h| h.act == Act::Close(a)),
            "no close for {a:?}"
        );
    }
    for panel in [
        Panel::Center,
        Panel::Sound,
        Panel::Today,
        Panel::Network,
        Panel::Battery,
        Panel::Mission,
        Panel::Launchpad,
        Panel::Downloads,
        Panel::Spotlight,
        Panel::Menu(Menu::Apple),
        Panel::Menu(Menu::Go),
        Panel::Bind(Browser),
        Panel::FolderName,
        Panel::ConfirmClear,
        Panel::ConfirmReset,
    ] {
        s.show_panel(panel, r(0., 0., 80., 30.));
        q.render(&mut s);
    }
}

#[test]
fn desktop_music_styles_controls_and_positions() {
    use crate::now_playing::{Cover, MUSIC_WIDGET, STYLES, Transport};
    let q = Surface::new(1200, 820);
    let mut s = fixture();
    s.resize(1200, 820);
    let body = Act::Widget(MUSIC_WIDGET);
    s.page(Page::Widgets);
    q.render(&mut s);
    assert!(!s.pref.music_widget);
    assert!(!s.hits.iter().any(|h| matches!(h.act, Act::Media(_))));
    q.click(&mut s, Act::Toggle(Toggle::MusicWidget));
    q.click(&mut s, Act::MusicStyle(1));
    assert!(s.pref.music_widget && s.pref.music_style == 1);
    q.click(&mut s, Act::Close(Settings));
    assert!(!s.hits.iter().any(|h| matches!(h.act, Act::Media(_))));
    s.track.available = true;
    s.track.can_previous = true;
    s.track.can_next = true;
    s.track.can_toggle = true;
    s.track.title = "A long song title ".repeat(25);
    s.track.artist = "Длинное имя исполнителя ".repeat(10);
    s.track.timeline(60, 240, 1, true);
    s.track.item = 75;
    s.track.cover = Some(Cover(std::sync::Arc::new(crate::assets::Pixels::generate(
        80,
        96,
        |_, _| [52, 132, 42, 255],
    ))));
    let widget = |s: &State| s.hits.iter().find(|h| h.act == body).unwrap().rect;
    for i in 0..STYLES.len() {
        s.dispatch(Act::MusicStyle(i), Rect::default());
        q.render(&mut s);
        let b = widget(&s);
        assert_eq!(b.intersect(s.work_area()), b);
        let toggle = Act::Media(Transport::Toggle);
        s.effects.clear();
        q.click(&mut s, toggle);
        assert!(
            s.effects
                .iter()
                .any(|a| matches!(a, Effect::Job(Job::Media(Transport::Toggle))))
        );
        let controls = |act| {
            s.hits
                .iter()
                .any(|h| h.act == act && s.hit(h.rect.mid()).act == act)
        };
        assert_eq!(controls(Act::Media(Transport::Next)), !matches!(i, 1 | 4));
        assert_eq!(controls(Act::Slide(Slide::Seek(75))), !matches!(i, 1 | 4));
        assert_eq!(controls(Act::Slide(Slide::Volume)), i == 3);
    }
    q.click(&mut s, Act::Slide(Slide::Seek(75)));
    assert!(s.effects.iter().any(|a| matches!(
        a,
        Effect::Job(Job::Media(Transport::Seek { seconds: 120, .. }))
    )));
    s.track.can_next = false;
    q.render(&mut s);
    assert!(!s.hits.iter().any(|h| h.act == Act::Media(Transport::Next)));
    let p = widget(&s).sub(10., 10., 34., 34.).mid();
    s.down(p, &q.c, false);
    s.move_pointer(pt(1400., 900.), &q.c);
    s.up(pt(1400., 900.));
    assert_eq!(s.pref.music_pos, Some([1., 1.]));
    let data = serde_json::to_string(&s.pref).unwrap();
    assert!(!data.contains("song title"));
    s.pref = serde_json::from_str(&data).unwrap();
    assert_eq!(s.pref.music_style, STYLES.len() - 1);
    assert!(s.pref.music_widget);
    s.track = Default::default();
    q.render(&mut s);
    assert!(q.art.cover.borrow().is_none());
    assert!(
        !s.hits
            .iter()
            .any(|h| matches!(h.act, Act::Slide(Slide::Seek(_))))
    );
    s.dispatch(Act::ResetWidgets, Rect::default());
    assert_eq!(s.pref.music_pos, None);
    s.toggle(Toggle::MusicWidget);
    q.render(&mut s);
    assert!(!s.hits.iter().any(|h| h.act == body));
}
#[test]
fn widgets_drag_relative_to_work_area_and_restore() {
    let q = Surface::new(1610, 1046);
    let mut s = fixture();
    for index in 0..4 {
        s.toggle(Toggle::Widget(index));
    }
    q.render(&mut s);
    let widget = |s: &State, i| {
        s.hits
            .iter()
            .find(|h| h.act == Act::Widget(i))
            .unwrap()
            .rect
    };
    let orig = widget(&s, 0);
    let start = orig.mid();
    s.down(start, &q.c, false);
    let dst = pt(1800., 1200.);
    s.move_pointer(dst, &q.c);
    s.up(dst);
    q.render(&mut s);
    assert_eq!(s.pref.widget_pos[0], Some([1., 1.]));
    assert!(s.active().is_none());
    let profile = serde_json::to_vec(&s.pref).unwrap();
    s.pref = serde_json::from_slice(&profile).unwrap();
    for side in 0..3 {
        s.pref.side = side;
        s.resize(1080, 680);
        q.render(&mut s);
        let b = widget(&s, 0);
        assert!((b.end() - s.work_area().end() + 12.).abs() < 0.1);
        assert!((b.bot() - s.work_area().bot() + 12.).abs() < 0.1);
    }
    s.dispatch(Act::ResetWidgets, Rect::default());
    assert_eq!(s.pref.widget_pos, [None; 4]);
    q.render(&mut s);
    q.click(&mut s, Act::Widget(1));
    assert_eq!(s.active(), Some(Calendar));
    q.click(&mut s, Act::Close(Calendar));
    let p = widget(&s, 0).mid();
    assert_eq!(s.hit(p).act, Act::Widget(0));
    s.context(p);
    assert_eq!(s.settings.page, Page::Widgets);
    assert_eq!(s.active(), Some(Settings));
    s.status.battery = None;
    q.render(&mut s);
}

#[test]
fn dock_reordering_hiding_and_reopening() {
    let mut s = fixture();
    let q = Surface::new(1610, 1046);
    s.pref.motion = false;
    q.render(&mut s);
    let a = s.dock_items[3];
    let b = s.dock_items[6];
    s.down(a.1.mid(), &q.c, false);
    s.move_pointer(b.1.mid(), &q.c);
    s.up(b.1.mid());
    q.render(&mut s);
    assert_eq!(s.dock_items[6].0, a.0);
    assert!(s.active().is_none());
    s.toggle(Toggle::Hide);
    for side in 0..=2 {
        s.pref.side = side;
        s.move_pointer(s.screen.mid(), &q.c);
        q.render(&mut s);
        assert!(!s.hits.iter().any(|h| matches!(h.act, Act::Dock(_))));
        let edge = match side {
            1 => pt(0., s.screen.cy()),
            2 => pt(s.screen.w - 1., s.screen.cy()),
            _ => pt(s.screen.cx(), s.screen.h - 1.),
        };
        s.move_pointer(edge, &q.c);
        q.render(&mut s);
        assert_eq!(s.dock_visible, 1.);
        assert!(
            s.hits
                .iter()
                .any(|h| h.act == Act::Dock(Icon::Local(Finder)))
        );
    }
    let p = s.dock_items[0].1.mid();
    s.context(p);
    q.render(&mut s);
    q.click(&mut s, Act::Toggle(Toggle::Recent));
    assert!(s.pref.recent);
}

#[test]
fn board_strokes_and_recoverable_local_edits() {
    let q = Surface::new(1280, 800);
    let mut s = fixture();
    s.resize(1280, 800);
    s.open_win(Board);
    q.render(&mut s);
    let a = s.draw_area;
    let p = a.mid();
    assert_eq!(s.hit(p).act, Act::Board);
    s.down(p, &q.c, false);
    for i in 1..18 {
        s.move_pointer(pt(p.x + i as f32 * 2., p.y + i as f32), &q.c);
    }
    s.up(p);
    assert_eq!(s.pref.strokes.len(), 1);
    let stroke = &s.pref.strokes[0];
    assert_eq!(stroke.pts.len(), 18);
    assert!(stroke.pts.iter().flatten().all(|n| (0.0..=1.0).contains(n)));
    s.edit(Edit::Undo);
    assert!(s.pref.strokes.is_empty());
    for (app, cmd) in [
        (Notes, Act::RemoveNote),
        (Contacts, Act::RemoveContact),
        (Reminders, Act::RemoveTodo(0)),
    ] {
        s.launch_app(app);
        let before = serde_json::to_vec(&s.pref).unwrap();
        s.dispatch(cmd, Rect::default());
        assert!(s.restore.is_some());
        assert_ne!(serde_json::to_vec(&s.pref).unwrap(), before);
        s.dispatch(Act::Notice, Rect::default());
        assert_eq!(serde_json::to_vec(&s.pref).unwrap(), before);
    }
}

#[test]
fn keyboard_navigation_respects_frontmost_panel() {
    let q = Surface::new(1366, 768);
    let mut s = fixture();
    s.resize(1366, 768);
    s.open_win(Finder);
    s.open_win(Notes);
    q.render(&mut s);
    let content = s.text(Field::Note).to_owned();
    s.key(VK_F2, true, false, false, &q.c);
    q.render(&mut s);
    assert_eq!(s.panel, Panel::Menu(Menu::Apple));
    s.key(VK_RIGHT, false, false, false, &q.c);
    q.render(&mut s);
    assert_eq!(s.panel, Panel::Menu(Menu::App));
    s.key(VK_LEFT, false, false, false, &q.c);
    q.render(&mut s);
    s.key(VK_DOWN, false, false, false, &q.c);
    assert_eq!(s.nav, Some(2)); // separator skipped
    s.key(VK_RETURN, false, false, false, &q.c);
    q.render(&mut s);
    assert_eq!(s.active(), Some(Settings));
    assert_eq!(s.panel, Panel::Closed);
    assert_eq!(s.pref.notes[0].text, content);
    s.key(VK_F3, false, false, false, &q.c);
    q.render(&mut s);
    s.key(VK_HOME, false, false, false, &q.c);
    s.key(VK_RIGHT, false, false, false, &q.c);
    s.key(VK_RETURN, false, false, false, &q.c);
    q.render(&mut s);
    assert_eq!(s.active(), Some(Notes));
    assert_eq!(s.panel, Panel::Closed);
    s.focus_field(Field::Note, true);
    s.show_panel(Panel::Center, Rect::default());
    s.key(VK_RETURN, false, false, false, &q.c);
    assert_eq!(s.text(Field::Note), content);
}

#[test]
fn portable_task_context_menu_pin_survives_restart_and_catalog_reload() {
    let mut s = fixture();
    s.resize(1024, 768);
    s.shell = true;
    s.demo = false;
    s.pref.motion = false;
    s.pref.dock = vec![Pin::Local(Finder), Pin::Local(Apps), Pin::Local(Settings)];
    s.pref.sync_pins = true;
    s.pref.recent = true;
    s.pref.english = true;
    let file = if cfg!(windows) {
        r"C:\Portable Apps\Чат\PortableChat.exe"
    } else {
        "/opt/Portable Apps/Чат/PortableChat"
    };
    let t = platform::Task {
        title: "PortableChat (2049)".into(),
        app_id: String::new(),
        file: file.into(),
        hwnd: 56789,
        pid: 4433,
        minimized: false,
    };
    s.tasks = vec![t.clone()];
    s.external = Some(t.hwnd);
    let icon = Icon::Task(t.hwnd);
    let surface = Surface::new(1024, 768);
    surface.render(&mut s);
    let p = s
        .dock_items
        .iter()
        .find(|p| p.0 == icon)
        .expect("unlisted task")
        .1
        .mid();
    s.context(p);
    surface.render(&mut s);
    assert_eq!(s.panel, Panel::Menu(Menu::Dock));
    assert!(s.hits.iter().any(|hit| hit.act == Act::Pin(icon)));
    surface.click(&mut s, Act::Pin(icon));
    let pin = Pin::Windows(file.into());
    let link = s.icon_for(&pin).expect("missing direct link");
    assert!(s.pinned(link));
    assert_eq!(s.title(link), "PortableChat");
    assert!(s.dock().contains(&link) && !s.dock().contains(&icon));
    #[cfg(windows)]
    assert!(s.effects.iter().any(|e|matches!(e,Effect::Job(Job::Pins(platform::pins::Request::Taskbar{target,pin:true})) if target==file)));
    let profile = serde_json::to_string(&s.pref).unwrap();
    assert!(!profile.contains(&t.title));
    let mut loaded = State::new(serde_json::from_str(&profile).unwrap(), s.time, false);
    loaded.shell = true;
    for _ in 0..2 {
        loaded.set_catalog(Vec::new());
        let link = loaded.icon_for(&pin).unwrap();
        assert!(loaded.dock().contains(&link));
        loaded.dispatch(Act::Dock(link), Rect::default());
        #[cfg(windows)]
        assert!(matches!(loaded.effects.pop(),Some(Effect::Launch(target)) if target==file));
        #[cfg(target_os = "linux")]
        assert!(matches!(loaded.effects.pop(),Some(Effect::RunPinned(target)) if target==file));
    }
    let mut shortcut = Link::from_executable(file).unwrap();
    shortcut.key = "pinned:chat".into();
    shortcut.pin_rank = Some(0);
    loaded.pref.sync_pins = true;
    loaded.set_catalog(vec![shortcut]);
    assert_eq!(
        loaded
            .pref
            .dock
            .iter()
            .filter(|p| matches!(p, Pin::Windows(_)))
            .count(),
        1
    );
    assert!(loaded.pinned(Icon::Link(0)));
    loaded.dispatch(Act::Pin(Icon::Link(0)), Rect::default());
    assert!(!loaded.pinned(Icon::Link(0)));
    assert!(!loaded.dock().contains(&Icon::Link(0)));
}

#[test]
fn stale_window_id_and_command_text_cannot_create_a_pin() {
    let mut s = fixture();
    let before = s.pref.dock.clone();
    let action = Act::Pin(Icon::Task(321));
    s.dispatch(action, Rect::default());
    assert_eq!(s.pref.dock, before);
    s.tasks = vec![platform::Task {
        title: "A document".into(),
        app_id: String::new(),
        file: "something --unsafe".into(),
        hwnd: 321,
        pid: 80,
        minimized: false,
    }];
    s.dispatch(action, Rect::default());
    assert_eq!(s.pref.dock, before);
}

#[test]
fn dock_click_only_minimizes_the_foreground_window() {
    let mut s = fixture();
    s.shell = true;
    let z = Rect::default();
    let settings = Act::Dock(Icon::Local(Settings));
    s.dispatch(settings, z);
    assert_eq!(s.active(), Some(Settings));
    s.dispatch(settings, z);
    assert!(s.win(Settings).unwrap().minimized);
    assert_ne!(s.request_focus, Some(Settings));
    s.dispatch(settings, z);
    assert!(!s.win(Settings).unwrap().minimized);
    s.dispatch(Act::Launch(Icon::Local(Settings)), z);
    assert_eq!(s.active(), Some(Settings));
    s.open_win(Finder);
    s.dispatch(settings, z);
    assert_eq!(s.active(), Some(Settings));
    s.external = Some(321);
    s.dispatch(settings, z);
    assert!(!s.win(Settings).unwrap().minimized);
    assert_eq!(s.request_focus, Some(Settings));
}

#[test]
fn pinned_windows_program_activates_existing_task() {
    let mut s = fixture();
    s.programs.push(Link {
        pin_rank: None,
        executable: String::new(),
        id: None,
        name: "Editor".into(),
        target: "shell:Editor".into(),
        key: "editor".into(),
        search: "editor".into(),
    });
    let icon = Icon::Link(0);
    let z = Rect::default();
    s.dispatch(Act::Pin(icon), z);
    s.tasks.push(platform::Task {
        title: "Example".into(),
        app_id: String::new(),
        hwnd: 123,
        file: if cfg!(windows) {
            r"C:\Apps\Editor.exe"
        } else {
            "/usr/bin/editor"
        }
        .into(),
        pid: 999,
        minimized: true,
    });
    assert!(s.running(icon));
    s.dispatch(Act::Dock(icon), z);
    assert!(matches!(s.effects.pop(),Some(Effect::Focus(task)) if task.hwnd==123));
    s.external = Some(456);
    s.tasks[0].minimized = false;
    let mut second = s.tasks[0].clone();
    second.hwnd = 456;
    s.tasks.push(second);
    s.dispatch(Act::Dock(icon), z);
    assert!(
        matches!(s.effects.pop(),Some(Effect::Manage(task, WindowCommand::Minimize)) if task.hwnd==456)
    );
    s.dispatch(Act::Dock(Icon::Task(123)), z);
    assert!(
        matches!(s.effects.pop(),Some(Effect::Manage(task, WindowCommand::Minimize)) if task.hwnd==456)
    );
    s.dispatch(Act::Dock(Icon::Task(456)), z);
    assert!(
        matches!(s.effects.pop(),Some(Effect::Manage(task, WindowCommand::Minimize)) if task.hwnd==456)
    );
    s.external = None;
    s.dispatch(Act::Dock(Icon::Task(456)), z);
    assert!(matches!(s.effects.pop(),Some(Effect::Focus(task)) if task.hwnd==456));
    s.tasks.clear();
    s.dispatch(Act::Dock(icon), z);
    assert!(matches!(s.effects.pop(),Some(Effect::Launch(t)) if t=="shell:Editor"));
}

#[test]
fn invalid_workspace_does_not_overwrite_personal_data() {
    let root = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target"))
        .join("luma-tests");
    let path = root.join(format!("unreadable-{}.json", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let original = r#"{"notes":[{"text":"бережно сохранённый текст"}"#;
    std::fs::write(&path, original).unwrap();
    let (mut pref, rescue) = Prefs::open_profile(&path).unwrap();
    assert_ne!(path, rescue);
    pref.notes.push(Note {
        text: "другая запись".into(),
        stamp: String::new(),
    });
    pref.save(&rescue).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(
        Prefs::open_profile(&path)
            .unwrap()
            .0
            .notes
            .last()
            .unwrap()
            .text,
        "другая запись"
    );
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(rescue).unwrap();
}

#[test]
#[cfg(windows)]
fn pin_blob_is_not_a_source_of_executable_paths() {
    let mut blob = vec![0, 6, 0, 0, 0, b'A', 0, b'B', 0, b'C', 0, 255];
    let res = platform::pin_records(&blob);
    assert_eq!(res.len(), 1);
    assert!(res[0].starts_with("abc"));
    for end in 0..11 {
        assert!(platform::pin_records(&blob[..end]).is_empty());
    }
    blob[2] = 255;
    assert!(platform::pin_records(&blob).is_empty());
}
#[test]
#[cfg(windows)]
fn import_actual_pins_from_windows() {
    #[cfg(windows)]
    let _apt = platform::Apartment::new().unwrap();
    let mut s = fixture();
    s.shell = true;
    s.programs = platform::programs()
        .unwrap()
        .into_iter()
        .map(|v| v.0)
        .collect();
    let records = platform::pin_records(&platform::pin_blob());
    s.import_pins(true);
    let pins = s
        .programs
        .iter()
        .filter(|l| l.pin_rank.is_some())
        .collect::<Vec<_>>();
    for i in 0..records.len() {
        if !pins.iter().any(|p| p.pin_rank == Some(i)) {
            println!("Unmatched pin #{}", i + 1);
        }
    }
    let usable = pins
        .iter()
        .filter(|l| platform::resolves_program(l))
        .count();
    println!(
        "Installed {}, taskbar hints {}, matched {}, valid {}, ordered Dock items {}",
        s.programs.len(),
        records.len(),
        pins.len(),
        usable,
        s.dock().len()
    );
    assert!(
        s.pref
            .dock
            .starts_with(&[Pin::Local(Finder), Pin::Local(Apps)])
    );
    assert!(!s.pref.dock.contains(&Pin::Local(Browser)));
    assert!(s.pref.dock.contains(&Pin::Local(Settings)));
}

#[test]
fn desktop_captions_hide_extensions_only_on_files() {
    for (path, folder, caption) in [
        ("Steam.exe.lnk", false, "Steam"),
        ("Paint.NET.lnk", false, "Paint.NET"),
        ("Telegram.LNK", false, "Telegram"),
        ("Карта.URL", false, "Карта"),
        ("Программа.ink", false, "Программа"),
        ("Снимок.JPG", false, "Снимок"),
        ("кино.2026.04.mp4", false, "кино.2026.04"),
        ("Архив.tar.gz", false, "Архив"),
        ("Сайт.webloc", false, "Сайт"),
        ("README", false, "README"),
        (".gitignore", false, ".gitignore"),
        ("Фото.лето", true, "Фото.лето"),
        ("Каталог.1.2", true, "Каталог.1.2"),
    ] {
        let file = File::new(PathBuf::from(path), folder, 0, 0);
        assert_eq!(file.desktop_label(), caption);
        assert_eq!(file.name, path);
        assert_eq!(file.path, PathBuf::from(path));
    }
}
#[test]
fn hidden_icons_survive_rereads_and_never_affect_finder() {
    let mut s = fixture();
    s.shell = true;
    s.pref.show_desktop = true;
    s.on_desktop = true;
    let dir = PathBuf::from(r"C:\Demo\Desktop");
    s.folders[1] = dir.clone();
    let entries = vec![
        File::new(dir.join("A.url"), false, 1, 0),
        File::new(dir.join("A.lnk"), false, 1, 0),
        File::new(dir.join("B"), true, 0, 0),
    ];
    s.read(Apps, dir.clone(), false);
    s.read_reply(Apps, s.desktop.ticket, Some(entries.clone()));
    s.desktop.select(0, false, false);
    s.desktop.select(2, true, false);
    s.reread(Apps);
    s.file_cmd(FilesCmd::HideDesktopItems, Some(Menu::FileItem));
    assert_eq!(s.desktop.entries.len(), 1);
    assert_eq!(s.desktop.entries[0].name, "A.lnk");
    assert!(s.desktop.selected_paths().is_empty());
    s.read_reply(Apps, s.desktop.ticket, Some(entries.clone()));
    assert_eq!(s.desktop.entries.len(), 1);
    let saved = serde_json::to_vec(&s.pref).unwrap();
    s.pref = serde_json::from_slice(&saved).unwrap();
    assert_eq!(s.pref.hidden_desktop_items.len(), 2);
    s.read(Finder, dir, false);
    s.read_reply(Finder, s.finder.ticket, Some(entries.clone()));
    assert_eq!(s.finder.entries.len(), 3);
    s.toggle(Toggle::Desktop);
    assert!(!s.pref.show_desktop);
    s.file_cmd(FilesCmd::RestoreDesktopItems(Some(0)), None);
    assert!(s.pref.show_desktop);
    s.read_reply(Apps, s.desktop.ticket, Some(entries.clone()));
    assert_eq!(s.desktop.entries.len(), 2);
    s.file_cmd(FilesCmd::RestoreDesktopItems(None), None);
    s.read_reply(Apps, s.desktop.ticket, Some(entries));
    assert!(s.pref.hidden_desktop_items.is_empty());
    assert_eq!(s.desktop.entries.len(), 3);
    assert!(!s.effects.iter().any(|e| matches!(e, Effect::FileOp(_))));
    let old: Prefs = serde_json::from_str(r#"{"show_desktop":false}"#).unwrap();
    assert!(!old.show_desktop && old.hidden_desktop_items.is_empty());
}
#[test]
fn every_slider_commits_only_on_release_and_escape_discards_preview() {
    #[cfg(windows)]
    let _apt = platform::Apartment::new().unwrap();
    let c = Canvas::new(None, 300, 60).unwrap();
    for sl in [
        Slide::Scale,
        Slide::Size,
        Slide::Glass,
        Slide::Shine,
        Slide::Refraction,
        Slide::DockGap,
        Slide::DockMargin,
        Slide::Rounding,
        Slide::DockTint,
        Slide::DockTransparency,
        Slide::DockBorderTransparency,
        Slide::Look(Accessory::Island, LookSlider::Transparency),
        Slide::Look(Accessory::Island, LookSlider::Outline),
        Slide::Look(Accessory::Island, LookSlider::Rounding),
        Slide::Look(Accessory::Weather, LookSlider::Transparency),
        Slide::Look(Accessory::Weather, LookSlider::Outline),
        Slide::Look(Accessory::Weather, LookSlider::Rounding),
        Slide::BarShade,
        Slide::IconScale,
        Slide::Zoom,
        Slide::Brightness(None),
        Slide::Volume,
        Slide::Seek(123),
        Slide::Input(crate::settings_db::InputSetting::Pointer),
    ] {
        let mut s = fixture();
        s.shell = true;
        s.open_win(Settings);
        s.track.item = 123;
        s.track.duration = 186;
        s.track.seekable = true;
        s.hits = vec![Hit {
            rect: r(10., 10., 200., 32.),
            act: Act::Slide(sl),
            owner: Some(Settings),
        }];
        s.effects.clear();
        s.dirty = None;
        let before = serde_json::to_vec(&s.pref).unwrap();
        let volume = s.status.sound;
        let input = s.input.0;
        s.down(pt(20., 20.), &c, false);
        for n in 0..200 {
            s.move_pointer(pt(10. + n as f32, 25.), &c);
            assert_eq!(s.slider_preview(sl, Some(Settings)), Some(n as f32 / 200.));
            assert!(s.slider_preview(sl, None).is_none());
        }
        assert!(s.dirty.is_none() && s.effects.is_empty());
        assert_eq!(s.input.0, input);
        assert_eq!(s.status.sound, volume);
        assert_eq!(serde_json::to_vec(&s.pref).unwrap(), before);
        s.key(VK_ESCAPE, false, false, false, &c);
        s.up(pt(210., 20.));
        assert!(s.dirty.is_none() && s.effects.is_empty());
        assert_eq!(serde_json::to_vec(&s.pref).unwrap(), before);
        s.down(pt(20., 20.), &c, false);
        s.move_pointer(pt(74., 22.), &c);
        s.up(pt(245., 90.));
        assert!(s.slider_preview(sl, Some(Settings)).is_none());
        match sl {
            Slide::Scale => {
                assert_eq!(s.pref.scale, 1.5);
                assert!(matches!(&s.effects[..], [Effect::Resize]));
                s.commit_slider(sl, 1.);
                assert!(matches!(&s.effects[..], [Effect::Resize]));
            }
            Slide::Size => assert_eq!(s.pref.dock_size, 78.),
            Slide::Glass => assert_eq!(s.pref.glass, 1.),
            Slide::Look(which, slot) => {
                let look = *s.pref.look_mut(which);
                assert_eq!(
                    match slot {
                        LookSlider::Rounding => look.rounding,
                        LookSlider::Transparency => look.transparency,
                        LookSlider::Outline => look.outline,
                    },
                    1.
                );
            }
            Slide::Shine => assert_eq!(s.pref.style.shine, 1.),
            Slide::Refraction => assert_eq!(s.pref.style.refraction, 1.),
            Slide::DockGap => assert_eq!(s.pref.style.gap, 0.70),
            Slide::DockMargin => assert_eq!(s.pref.style.margin, 28.),
            Slide::Rounding => assert_eq!(s.pref.style.rounding, 1.),
            Slide::DockTint => assert_eq!(s.pref.style.dock_tint, 1.),
            Slide::DockTransparency => assert_eq!(s.pref.style.dock_transparency, Some(1.)),
            Slide::DockBorderTransparency => assert_eq!(s.pref.style.dock_border_transparency, 1.),
            Slide::BarShade => assert_eq!(s.pref.style.bar_shade, 1.),
            Slide::IconScale => assert_eq!(s.pref.style.icon_scale, 1.15),
            Slide::Zoom => assert_eq!(s.pref.zoom, 2.1),
            Slide::Brightness(_) => {
                assert!(s.brightness.average().is_none() && s.effects.is_empty())
            }
            Slide::Volume => assert!(matches!(&s.effects[..], [Effect::Sound(Some(1.), false)])),
            Slide::Seek(_) => assert!(matches!(
                &s.effects[..],
                [Effect::Job(Job::Media(crate::media::Transport::Seek {
                    item: 123,
                    seconds: 186
                }))]
            )),
            Slide::Input(k) => assert_eq!(s.input.get(k), Some(k.range().1)),
        }
    }
}

#[test]
fn layer_copy_obeys_displayed_region_and_stride() {
    #[cfg(windows)]
    let _apt = platform::Apartment::new().unwrap();
    let c = Canvas::new(None, 128, 64).unwrap();
    c.begin_frame(1.);
    c.clear_alpha();
    c.rect(r(0., 0., 46., 18.), rgb(0x0080ff).a(0.5));
    c.end().unwrap();
    let mut buffer = vec![13; 128 * 64 * 4];
    c.copy_region(&mut buffer, 46, 18, 128).unwrap();
    for row in buffer.as_chunks::<512>().0.iter().take(18) {
        assert!(row[3].abs_diff(128) <= 1 && row[0] == row[3]);
        assert!(row[(46 * 4)..].iter().all(|b| *b == 13));
    }
    assert!(buffer[128 * 4 * 18..].iter().all(|b| *b == 13));
    assert!(c.copy_region(&mut buffer, 60, 30, 46).is_err());
    assert!(c.copy_region(&mut buffer[..10], 46, 18, 128).is_err());
}

#[test]
fn glass_is_optional_reversible_and_independent() {
    let mut s = fixture();
    let legacy: Prefs =
        serde_json::from_str(r#"{"glass":0.52,"plugins":[true,true,false,false,true]}"#).unwrap();
    assert!(!legacy.style.enabled);
    assert_eq!(legacy.window_motion, crate::transition::Style::Glide);
    assert!(legacy.animate_apps);
    assert_eq!(legacy.plugins, [true, true, false, false, true]);
    assert_eq!(legacy.glass, 0.52);
    s.pref.style.enabled = true;
    assert!(s.glass().is_none());
    s.pref.style.enabled = false;
    s.material = Some(crate::glass::Pack::fixture());
    s.dispatch(Act::GlassPlugin, Rect::default());
    assert!(s.glass().is_some());
    s.dispatch(Act::Finish(2), Rect::default());
    s.toggle(Toggle::GlassWidgets);
    s.toggle(Toggle::GlassIcons);
    s.dispatch(Act::DockAlign(2), Rect::default());
    s.dispatch(Act::Indicator(1), Rect::default());
    s.dispatch(Act::BarLook(1), Rect::default());
    s.commit_slider(Slide::Shine, 0.3);
    let encoded = serde_json::to_vec(&s.pref).unwrap();
    let decoded: Prefs = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(s.pref.style, decoded.style);
    assert_eq!(decoded.style.finish, 2);
    assert!(!decoded.style.glass_widgets && !decoded.style.glass_icons);
    s.dispatch(Act::GlassPlugin, Rect::default());
    assert!(s.glass().is_none());
    assert_eq!(s.pref.style.shine, 0.3);
    let pins = s.pref.dock.clone();
    s.dispatch(Act::ResetStyle, Rect::default());
    assert_eq!(s.pref.style, Style::default());
    assert_eq!(s.pref.dock, pins);
}
#[test]
fn dock_custom_layout_and_fixed_icon_combinations() {
    let mut s = fixture();
    for dims in [(800, 600), (1600, 900), (1080, 1920), (3840, 2160)] {
        for side in 0..=2 {
            s.pref.side = side;
            s.resize(dims.0, dims.1);
            for align in 0..=2 {
                s.pref.style.align = align;
                for k in 0..8 {
                    s.pref.style.downloads = k & 1 != 0;
                    s.pref.style.trash = k & 2 != 0;
                    s.pref.style.separator = k & 4 != 0;
                    for extreme in [false, true] {
                        s.pref.style.margin = if extreme { 28. } else { 0. };
                        s.pref.style.gap = if extreme { 0.70 } else { 0.06 };
                        s.pref.dock_size = if extreme { 78. } else { 28. };
                        s.pref.zoom = 2.1;
                        s.dock_visible = 1.;
                        s.dock_amount = 1.;
                        s.tick = Instant::now();
                        s.arrange_dock();
                        let b = s.dock_area;
                        assert!(
                            b.x >= -0.01
                                && b.y >= 34.
                                && b.end() <= s.screen.w + 0.01
                                && b.bot() <= s.screen.h + 0.01,
                            "{b:?}"
                        );
                        let present = |a| s.dock_items.iter().any(|(i, _)| *i == Icon::Local(a));
                        assert_eq!(present(Downloads), s.pref.style.downloads);
                        assert_eq!(present(Trash), s.pref.style.trash);
                        for entry in &s.dock_items {
                            assert!(s.screen.contains(entry.1.mid()));
                        }
                        for pair in s.dock_items.windows(2) {
                            let (p, q) = (pair[0].1, pair[1].1);
                            assert!(if side == 0 {
                                p.end() <= q.x + 0.01
                            } else {
                                p.bot() <= q.y + 0.01
                            });
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn native_glass_uses_alpha_and_respects_window_toggle() {
    #[cfg(windows)]
    let _apt = platform::Apartment::new().unwrap();
    let mut c = Canvas::new(None, 900, 600).unwrap();
    let art = Art::new(&c, 0, "").unwrap();
    let mut s = fixture();
    s.resize(900, 600);
    s.shell = true;
    s.demo = false;
    s.material = Some(crate::glass::Pack::fixture());
    s.pref.style.enabled = true;
    s.open_win(Finder);
    let paint = |s: &mut State, c: &Canvas| {
        c.begin(s.scale);
        ui::scene(s, c, &art, ui::Scene::Client(Finder));
        c.end().unwrap();
        let mut pixels = vec![0; 900 * 600 * 4];
        c.copy_bgra(&mut pixels).unwrap();
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] < 245)
            .count()
    };
    c.live_backdrop = false;
    assert_eq!(paint(&mut s, &c), 0);
    c.live_backdrop = true;
    for finish in 0..=2 {
        s.pref.style.finish = finish;
        assert!(paint(&mut s, &c) > 900 * 600 / 2);
    }
    s.pref.style.glass_windows = false;
    assert_eq!(paint(&mut s, &c), 0);
    s.pref.style.glass_windows = true;
    s.pref.glass = 0.;
    assert!(paint(&mut s, &c) < 100);
}

#[test]
fn glass_surfaces_render_and_use_correct_hit_targets() {
    #[cfg(windows)]
    let _apt = platform::Apartment::new().unwrap();
    let c = Canvas::new(None, 1080, 740).unwrap();
    let art = Art::new(&c, 0, "").unwrap();
    let mut s = fixture();
    s.resize(1080, 740);
    s.material = Some(crate::glass::Pack::fixture());
    s.open_win(Settings);
    s.page(Page::Plugins);
    let paint = |s: &mut State| {
        s.advance();
        c.begin(s.scale);
        ui::draw(s, &c, &art);
        c.end().unwrap();
        let mut out = vec![0u8; 1080 * 740 * 4];
        c.copy_region(&mut out, 1080, 740, 1080).unwrap();
        out
    };
    let old = paint(&mut s);
    assert!(s.hits.iter().any(|h| h.act == Act::GlassPlugin));
    s.dispatch(Act::GlassPlugin, Rect::default());
    let clear = paint(&mut s);
    assert!(old != clear);
    assert!(s.hits.iter().any(|h| h.act == Act::Slide(Slide::Shine)));
    s.pref.style.finish = 2;
    let prism = paint(&mut s);
    assert!(prism != clear);
    s.pref.style.finish = 1;
    s.pref.theme = 1;
    s.pref.style.contrast = true;
    s.pref.style.bar = 1;
    s.pref.style.align = 0;
    s.pref.style.indicator = 1;
    s.pref.style.rounding = 0.;
    for page in [Page::Appearance, Page::Dock, Page::MenuBar, Page::Plugins] {
        s.page(page);
        let _ = paint(&mut s);
        assert!(!s.hits.is_empty());
    }
    assert!(art.lens.get().is_some());
    s.pref.style = Style::default();
    s.pref.theme = 0;
    assert!(paint(&mut s) == old);
}

#[test]
fn widget_lock_keeps_positions_and_player_controls() {
    use crate::now_playing::{MUSIC_WIDGET, Transport};
    let q = Surface::new(1400, 900);
    let mut s = fixture();
    s.resize(1400, 900);
    s.pref.widgets = [true; 4];
    s.pref.music_widget = true;
    s.pref.music_pos = Some([0.65, 0.72]);
    s.pref.widget_pos[0] = Some([0.05, 0.]);
    s.pref.music_style = 3;
    s.track.available = true;
    s.track.can_toggle = true;
    s.track.item = 4;
    s.track.timeline(25, 90, 1, true);
    let original = s.pref.widget_pos;
    let player = s.pref.music_pos;
    s.page(Page::Widgets);
    q.render(&mut s);
    q.click(&mut s, Act::Toggle(Toggle::LockWidgets));
    assert!(s.pref.widgets_locked);
    q.click(&mut s, Act::Close(Settings));
    s.pref = serde_json::from_slice(&serde_json::to_vec(&s.pref).unwrap()).unwrap();
    assert!(s.pref.widgets_locked);
    let handle = |s: &State, i| {
        let rect = s
            .hits
            .iter()
            .find(|h| h.act == Act::Widget(i))
            .unwrap()
            .rect;
        pt(rect.x + 35., rect.y + 35.)
    };
    s.effects.clear();
    s.dirty = None;
    for i in 0..=MUSIC_WIDGET {
        let p = handle(&s, i);
        let end = pt(p.x + 29., p.y + 17.);
        assert_eq!(s.hit(p).act, Act::Widget(i));
        s.down(p, &q.c, false);
        s.move_pointer(end, &q.c);
        s.up(end);
        assert!(s.active().is_none());
    }
    s.dispatch(Act::ResetWidgets, Rect::default());
    assert_eq!(s.pref.widget_pos, original);
    assert_eq!(s.pref.music_pos, player);
    assert!(s.dirty.is_none());
    q.click(&mut s, Act::Media(Transport::Toggle));
    q.click(&mut s, Act::Slide(Slide::Seek(4)));
    q.click(&mut s, Act::Slide(Slide::Volume));
    assert!(
        s.effects
            .iter()
            .any(|v| matches!(v, Effect::Job(Job::Media(Transport::Toggle))))
    );
    assert!(s.effects.iter().any(|v| matches!(
        v,
        Effect::Job(Job::Media(Transport::Seek { seconds: 45, .. }))
    )));
    assert!(s.effects.iter().any(|v| matches!(v, Effect::Sound(..))));
    q.click(&mut s, Act::Widget(1));
    assert_eq!(s.active(), Some(Calendar));
    q.click(&mut s, Act::Close(Calendar));
    s.context(handle(&s, MUSIC_WIDGET));
    assert_eq!(s.settings.page, Page::Widgets);
    q.render(&mut s);
    q.click(&mut s, Act::Toggle(Toggle::LockWidgets));
    q.click(&mut s, Act::Close(Settings));
    assert!(!s.pref.widgets_locked);
    let p = handle(&s, MUSIC_WIDGET);
    let end = pt(p.x - 50., p.y - 60.);
    s.down(p, &q.c, false);
    s.move_pointer(end, &q.c);
    s.up(end);
    assert_ne!(s.pref.music_pos, player);
}

#[test]
fn desktop_packs_island_and_ephemeral_history() {
    use crate::addons::{CLIP, Command as Cmd, DYNAMIC, FILES};
    let q = Surface::new(1600, 900);
    let mut s = fixture();
    s.resize(1600, 900);
    s.pref.motion = false;
    for i in 0..FILES.len() {
        assert!(!s.addons.on(i));
    }
    s.record_clip("ignored".into());
    assert!(s.addons.island.entries.is_empty());
    s.toggle_addon(CLIP);
    assert!(s.addons.on(CLIP) && s.addons.on(DYNAMIC));
    assert!(s.watch_music());
    for k in 0..22 {
        s.record_clip(format!("volatile-{k}"));
    }
    s.record_clip("volatile-15".into());
    s.record_clip(" \t".into());
    s.record_clip("s".repeat(8193));
    assert_eq!(s.addons.island.entries.len(), 16);
    let (first, text) = s.addons.island.entries[0].clone();
    assert_eq!(text, "volatile-15");
    assert!(!serde_json::to_string(&s.pref).unwrap().contains("volatile"));
    s.tick_addons();
    q.render(&mut s);
    q.click(&mut s, Act::Island(Cmd::History));
    s.tick_addons();
    q.render(&mut s);
    q.click(&mut s, Act::Island(Cmd::Next));
    assert_eq!(s.addons.island.page, 1);
    q.click(&mut s, Act::Island(Cmd::Prev));
    q.click(&mut s, Act::Island(Cmd::Remove(first)));
    assert_eq!(s.addons.island.entries.len(), 15);
    s.effects.clear();
    s.island_command(Cmd::Copy(first));
    assert!(s.effects.is_empty());
    let (k, want) = s.addons.island.entries[1].clone();
    q.click(&mut s, Act::Island(Cmd::Copy(k)));
    assert!(
        s.effects
            .iter()
            .any(|e| matches!(e,Effect::Copy(t) if t==&want))
    );
    assert!(!s.addons.island.open);
    s.island_command(Cmd::Clear);
    assert!(s.addons.island.entries.is_empty());
    s.record_clip("only ram".into());
    s.toggle_addon(DYNAMIC);
    assert!(!s.addons.on(CLIP) && !s.pref.addons[CLIP]);
    assert!(s.addons.island.entries.is_empty());
}

#[test]
fn island_audio_power_and_notifications() {
    use crate::addons::{Command as Cmd, DYNAMIC, IslandEvent as Event};
    use crate::now_playing::Transport;
    let q = Surface::new(1600, 900);
    let mut s = fixture();
    s.resize(1600, 900);
    s.pref.motion = false;
    s.toggle_addon(DYNAMIC);
    s.tick_addons();
    s.status.ac = !s.status.ac;
    s.tick_addons();
    assert!(matches!(s.addons.island.event, Some(Event::Power)));
    s.status.online = !s.status.online;
    s.tick_addons();
    assert!(matches!(s.addons.island.event, Some(Event::Network)));
    s.status.sound = 0.1;
    s.tick_addons();
    assert!(matches!(s.addons.island.event, Some(Event::Volume)));
    s.track.item = 9;
    s.track.available = true;
    s.track.can_toggle = true;
    s.track.can_previous = true;
    s.track.can_next = true;
    s.track.timeline(30, 120, 1, true);
    s.tick_addons();
    assert!(matches!(s.addons.island.event, Some(Event::Song)));
    q.render(&mut s);
    q.click(&mut s, Act::Island(Cmd::Toggle));
    s.tick_addons();
    q.render(&mut s);
    for verb in [Transport::Toggle, Transport::Prev, Transport::Next] {
        q.click(&mut s, Act::Media(verb));
        assert!(
            s.effects
                .iter()
                .any(|e| matches!(e,Effect::Job(Job::Media(v)) if *v==verb))
        );
    }
    q.click(&mut s, Act::Slide(Slide::Seek(9)));
    assert!(s.effects.iter().any(|e| matches!(
        e,
        Effect::Job(Job::Media(Transport::Seek {
            item: 9,
            seconds: 60
        }))
    )));
    s.notify("Timer", Some(Clock));
    s.tick_addons();
    q.render(&mut s);
    q.click(&mut s, Act::Notice);
    assert!(s.win(Clock).is_some());
}

#[test]
fn weather_uses_widget_lock_and_only_requests_submitted_cities() {
    use crate::addons::{WEATHER, WEATHER_WIDGET};
    let q = Surface::new(1400, 900);
    let mut s = fixture();
    s.resize(1400, 900);
    s.toggle_addon(WEATHER);
    q.render(&mut s);
    let rect = s
        .hits
        .iter()
        .find(|h| h.act == Act::Widget(WEATHER_WIDGET))
        .unwrap()
        .rect;
    for locked in [true, false] {
        s.pref.widgets_locked = locked;
        s.down(rect.mid(), &q.c, false);
        let end = rect.shift(395., 225.).mid();
        s.move_pointer(end, &q.c);
        s.up(end);
        assert_eq!(s.pref.weather_pos.is_none(), locked);
    }
    s.dispatch(Act::ResetWidgets, Rect::default());
    assert!(s.pref.weather_pos.is_none());
    s.focus_field(Field::City, true);
    s.insert("Москва");
    assert!(s.pref.weather_city.is_empty());
    s.accept();
    assert_eq!(s.pref.weather_city, "Москва");
    s.addons.city.clear();
    s.set_city();
    assert!(s.pref.weather_city.is_empty());
    s.toggle_addon(WEATHER);
    assert!(!s.tick_addons());
}

#[test]
fn all_desktop_plugins_render_in_settings_and_keep_press_targets() {
    use crate::addons::*;
    let q = Surface::new(1366, 900);
    for en in [true, false] {
        let mut s = fixture();
        s.resize(1366, 900);
        s.pref.english = en;
        s.page(Page::Plugins);
        let mut found = std::collections::HashSet::new();
        for page in 0..30 {
            s.set_offset(Scroll::Prefs, 140. * page as f32);
            q.render(&mut s);
            let Some(i) = s.hits.iter().find_map(|h| match h.act {
                Act::Addon(i) if h.rect.h > 24. && !found.contains(&i) => Some(i),
                _ => None,
            }) else {
                continue;
            };
            q.click(&mut s, Act::Addon(i));
            assert!(s.addons.on(i));
            found.insert(i);
        }
        assert_eq!(found.len(), FILES.len());
        assert!(s.pref.addons.iter().all(|v| *v));
        s.animate_addons(Some((0, pt(800., 421.), 1366.)), true);
        q.render(&mut s);
        assert!(s.addons.sprites.trail[0].x > 800.);
    }
}

#[test]
fn island_and_weather_look_are_independent_and_restorable() {
    let mut s = fixture();
    let island = Accessory::Island;
    let weather = Accessory::Weather;
    s.effects.clear();
    s.addons.island.dirty = false;
    s.dispatch(Act::Look(island, LookChoice::Layout(2)), Rect::default());
    s.dispatch(Act::Look(island, LookChoice::Palette(2)), Rect::default());
    s.commit_slider(Slide::Look(island, LookSlider::Transparency), 0.632);
    assert!(s.addons.island.dirty);
    assert_eq!(s.pref.island_look.transparency, 0.63);
    assert_eq!(s.pref.weather_look, AccessoryLook::default());
    assert!(s.effects.is_empty());
    s.addons.island.dirty = false;
    s.dispatch(Act::Look(weather, LookChoice::Layout(0)), Rect::default());
    s.dispatch(Act::Look(weather, LookChoice::Material(2)), Rect::default());
    s.commit_slider(Slide::Look(weather, LookSlider::Outline), 0.82);
    assert!(!s.addons.island.dirty);
    assert!(
        s.effects
            .iter()
            .any(|e| matches!(e, Effect::DesktopChanged))
    );
    let saved = serde_json::to_vec(&s.pref).unwrap();
    let restored: Prefs = serde_json::from_slice(&saved).unwrap();
    assert_eq!(restored.weather_look, s.pref.weather_look);
    assert_eq!(restored.island_look, s.pref.island_look);
    s.dispatch(Act::Look(island, LookChoice::Reset), Rect::default());
    assert_eq!(s.pref.island_look, AccessoryLook::default());
    assert_eq!(s.pref.weather_look, restored.weather_look);
    let old: Prefs = serde_json::from_str("{}").unwrap();
    assert_eq!(old.weather_look, AccessoryLook::default());
    assert_eq!(old.island_look, AccessoryLook::default());
    assert!(!old.addons.contains(&true));
    let previous: Prefs =
        serde_json::from_str(r#"{"addons":[true,false,true,true,true,false]}"#).unwrap();
    assert_eq!(previous.addons, [true, false, true, true, false]);
}

#[test]
fn island_alpha_changes_only_the_material_and_keeps_input() {
    let q = Surface::new(820, 330);
    let mut s = fixture();
    s.screen = r(0., 0., 820., 330.);
    s.pref.motion = false;
    s.toggle_addon(crate::addons::DYNAMIC);
    s.tick_addons();
    let mut pixels = vec![0u8; 820 * 330 * 4];
    for material in 0..3 {
        for (t, expected_alpha) in [(0., 255u8), (0.5, 128), (1., 0)] {
            s.pref.island_look = AccessoryLook {
                transparency: t,
                material,
                outline: 0.,
                ..Default::default()
            };
            q.c.begin(1.);
            q.c.clear_alpha();
            ui::scene(&mut s, &q.c, &q.art, ui::Scene::Island);
            q.c.end().unwrap();
            q.c.copy_bgra(&mut pixels).unwrap();
            let pill = s
                .hits
                .iter()
                .find(|h| matches!(h.act, Act::Island(crate::addons::Command::Toggle)))
                .unwrap()
                .rect;
            let sample = (pill.cy() as usize * 820 + pill.x as usize + 5) * 4;
            assert!(
                pixels[sample + 3].abs_diff(expected_alpha) <= 2,
                "material {material} t={t}, alpha={}",
                pixels[sample + 3]
            );
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 235 && p[0] > 220)
            );
            assert_eq!(q.c.text_shadow.get(), 0.);
        }
    }
}

#[test]
fn layouts_change_widget_geometry_not_the_clipboard_hit_target() {
    use crate::addons::{CLIP, Command as Cmd, WEATHER, WEATHER_WIDGET};
    let q = Surface::new(1340, 800);
    let mut s = fixture();
    s.resize(1340, 800);
    s.pref.motion = false;
    s.toggle_addon(CLIP);
    s.toggle_addon(WEATHER);
    let mut last = (0., 0.);
    for layout in 0..3 {
        s.pref.island_look.layout = layout;
        s.pref.weather_look.layout = layout;
        s.tick_addons();
        q.render(&mut s);
        let w = s
            .hits
            .iter()
            .find(|h| h.act == Act::Widget(WEATHER_WIDGET))
            .unwrap()
            .rect
            .w;
        let pill = s.addons.island.size.x;
        assert!(w > last.0 && pill > last.1);
        last = (w, pill);
        q.click(&mut s, Act::Island(Cmd::History));
        assert!(s.addons.island.history);
        s.island_command(Cmd::Toggle);
    }
}

#[test]
fn companion_follows_monitor_changes_and_sleeps_when_hidden() {
    let mut s = fixture();
    let cursor = |i| Some((i, pt(420., 380.), 1200.));
    assert!(!s.animate_addons(cursor(0), true));
    assert!(!s.addons.frame);
    s.toggle_addon(crate::addons::LIGHT);
    for i in [1, 0, 1] {
        assert!(s.animate_addons(cursor(i), true));
        assert_eq!(s.addons.sprites.cursor, Some(i));
        assert!(s.addons.frame);
    }
    assert!(!s.animate_addons(cursor(1), false));
    assert!(!s.addons.frame && s.addons.sprites.cursor.is_none());
    assert!(s.animate_addons(cursor(0), true));
    assert!(!s.animate_addons(None, true));
    assert!(!s.addons.frame && s.addons.sprites.cursor.is_none());
}

#[test]
fn accessories_open_their_own_controls_from_the_desktop() {
    use crate::addons::{Command as Cmd, DYNAMIC, WEATHER, WEATHER_WIDGET};
    let q = Surface::new(1400, 900);
    for which in [Accessory::Weather, Accessory::Island] {
        let mut s = fixture();
        s.resize(1400, 900);
        s.pref.motion = false;
        s.toggle_addon(DYNAMIC);
        s.toggle_addon(WEATHER);
        s.tick_addons();
        q.render(&mut s);
        let page = Page::PluginLook(which);
        match which {
            Accessory::Weather => q.click(&mut s, Act::Widget(WEATHER_WIDGET)),
            Accessory::Island => {
                q.click(&mut s, Act::Island(Cmd::Toggle));
                s.tick_addons();
                q.render(&mut s);
                q.click(&mut s, Act::Page(page));
            }
        }
        assert_eq!(s.settings.page, page);
        assert!(!s.addons.island.open);
        assert_eq!(
            s.hits
                .iter()
                .filter(|h| matches!(h.act, Act::Addon(_)))
                .count(),
            1
        );
        q.click(&mut s, Act::Look(which, LookChoice::Palette(2)));
        assert_eq!(s.pref.island_look.palette == 2, which == Accessory::Island);
        assert_eq!(
            s.pref.weather_look.palette == 2,
            which == Accessory::Weather
        );
    }
}

#[cfg(windows)]
#[test]
fn file_manager_controls_dock_and_folders_in_both_directions() {
    use crate::fileops::Request::Explorer;
    let mut s = fixture();
    s.shell = true;
    s.tasks.clear();
    let downloads = PathBuf::from(r"C:\Test\Downloads");
    s.folders = vec![PathBuf::from(r"C:\Test"); 4];
    s.folders[3] = downloads.clone();
    let slot = Icon::Local(Finder);
    let choose = |s: &mut State, finder| s.dispatch(Act::FileManager(finder), Rect::default());
    choose(&mut s, false);
    choose(&mut s, false);
    assert!(s.windows_folders());
    assert!(
        !serde_json::from_str::<Prefs>(&serde_json::to_string(&s.pref).unwrap())
            .unwrap()
            .route_folders
    );
    s.effects.clear();
    s.dispatch(Act::Dock(slot), Rect::default());
    assert!(
        s.effects
            .iter()
            .any(|e| matches!(e,Effect::FileOp(Explorer(path)) if path.as_os_str().is_empty()))
    );
    s.file_cmd(FilesCmd::Sidebar(3), None);
    assert!(
        s.effects
            .iter()
            .any(|e| matches!(e,Effect::FileOp(Explorer(path)) if *path==downloads))
    );
    assert!(s.win(Finder).is_none());
    choose(&mut s, true);
    assert!(!s.windows_folders());
    s.effects.clear();
    s.dispatch(Act::Dock(slot), Rect::default());
    assert!(s.win(Finder).is_some());
    s.file_cmd(FilesCmd::Sidebar(3), None);
    assert_eq!(s.finder.path, downloads);
    assert!(
        !s.effects
            .iter()
            .any(|e| matches!(e, Effect::FileOp(Explorer(_))))
    );
}

#[cfg(windows)]
#[test]
fn native_explorer_shares_one_dock_slot_and_toggles() {
    let mut s = fixture();
    s.shell = true;
    s.demo = false;
    s.pref.route_folders = false;
    s.pref.recent = true;
    s.pref.dock = vec![Pin::Local(Finder)];
    s.tasks = vec![platform::Task {
        title: "Documents".into(),
        app_id: String::new(),
        file: r"C:\Windows\EXPLORER.EXE".into(),
        hwnd: 321,
        pid: 80,
        minimized: false,
    }];
    let slot = Icon::Local(Finder);
    assert!(s.running(slot));
    assert!(s.dock().contains(&slot));
    assert!(!s.dock().contains(&Icon::Task(321)));
    s.external = Some(321);
    s.dispatch(Act::Dock(slot), Rect::default());
    assert!(
        matches!(s.effects.last(),Some(Effect::Manage(t,WindowCommand::Minimize)) if t.hwnd==321)
    );
    s.tasks[0].minimized = true;
    s.dispatch(Act::Dock(slot), Rect::default());
    assert!(matches!(s.effects.last(),Some(Effect::Focus(t)) if t.hwnd==321));
}
