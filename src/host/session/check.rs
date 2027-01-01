//! End-to-end diagnostics on real, hidden HWNDs. No taskbar or appbar
//! mutations, keyboard hooks, shell invocations or user profile writes.
use super::*;
#[path = "style.rs"]
mod style;
fn ensure(value: bool, why: &str) -> TestResult {
    if !value {
        return Err(why.to_owned().into());
    }
    Ok(())
}
impl Session {
    fn test_command(&mut self, cmd: usize) -> TestResult {
        unsafe {
            PostMessageW(
                Some(self.host.hwnd),
                WM_COMMAND_SHELL,
                WPARAM(cmd),
                LPARAM(0),
            )?;
        }
        self.pump()
    }
    fn test_view(&self, role: Role, d: usize) -> TestResult<usize> {
        self.which(role, d)
            .ok_or_else(|| format!("view {role:?} not found on {d}").into())
    }
    fn click(&mut self, idx: usize, act: Act) -> TestResult {
        let v = &self.views[idx];
        let d = self.screens[v.display];
        let mid = v
            .hits()
            .iter()
            .rev()
            .find(|hit| hit.act == act && hit.rect.w > 0. && hit.rect.h > 0.)
            .ok_or_else(|| format!("missing {act:?} on {:?}", v.role))?
            .rect
            .mid();
        let off = if v.role.client().is_some() {
            Point::default()
        } else {
            d.local(v.rc.left, v.rc.top, v.scale)
        };
        let x = ((mid.x - off.x) * v.scale).round() as i32;
        let y = ((mid.y - off.y) * v.scale).round() as i32;
        let l = LPARAM((y << 16 | x & 0xffff) as isize);
        for m in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
            unsafe {
                PostMessageW(Some(v.hwnd), m, WPARAM(0), l)?;
            }
        }
        self.pump()
    }
    fn save_view(&mut self, idx: usize, path: &Path) -> TestResult {
        let v = &mut self.views[idx];
        let d = self.screens[v.display];
        let c = Canvas::new(None, width(v.rc) as u32, height(v.rc) as u32)?;
        let art = self
            .host
            .art
            .for_window(&c, true, v.role == Client(Settings))?;
        let s = &mut self.host.state;
        v.context(s, d);
        c.begin(s.scale);
        if let Client(a) = v.role {
            ui::scene(s, &c, &art, ui::Scene::Client(a));
        }
        c.end()?;
        c.save(path)?;
        v.finish(s);
        Ok(())
    }
}
pub(super) fn run(shell: &mut Session, dir: &Path) -> TestResult {
    let now = Instant::now();
    let before = rescue::trays()
        .into_iter()
        .map(|h| (h, unsafe { IsWindowVisible(h) }.as_bool()))
        .collect::<Vec<_>>();
    while (!shell.host.state.loaded || !shell.host.state.catalog.loaded)
        && now.elapsed().as_secs() < 20
    {
        shell.pump()?;
        std::thread::sleep(Duration::from_millis(15));
    }
    if std::env::args_os().any(|s| s == "--desktop-plugins-test") {
        return desktop_plugins(shell, dir);
    }
    if std::env::args_os().any(|s| s == "--fx-test") {
        return window_effects(shell, dir);
    }
    if std::env::args_os().any(|s| s == "--launcher-test") {
        return launcher_benchmark(shell, dir);
    }
    if std::env::args_os().any(|s| s == "--perf-test") {
        return benchmark(shell, dir);
    }
    if std::env::args_os().any(|s| s == "--brightness-test") {
        let readings = brightness::probe(&mut shell.host.state);
        std::fs::write(dir.join("brightness.txt"), &readings)?;
        ensure(!readings.is_empty(), "missing display readings")?;
    }
    let mut report = format!(
        "Luma Shell v{}\nDetected {} displays\n",
        env!("CARGO_PKG_VERSION"),
        shell.screens.len()
    );
    ensure(shell.host.state.loaded, "catalog timeout")?;
    ensure(
        shell.guard.as_mut().is_some_and(|g| g.alive()),
        "recovery agent not running",
    )?;
    let s = &shell.host.state;
    let shown = shell
        .views
        .iter()
        .filter(|v| v.role == Desktop)
        .flat_map(|v| v.hits())
        .filter(|h| matches!(h.act, Act::File(FilesCmd::Desk(_))))
        .count();
    if !s.desktop.loading && s.pref.show_desktop {
        ensure(
            shown == s.desktop.entries.len(),
            "desktop icon count across all displays",
        )?;
        report += &format!(
            "PASS desktop icons {shown} / {}, with Explorer positions {}\n",
            s.desktop.entries.len(),
            s.desktop
                .entries
                .iter()
                .filter(|f| f.explorer.is_some())
                .count()
        );
    }
    let indexed = s.catalog.items.len();
    report += &format!(
        "Settings {} destinations / {} localized Windows search entries\n",
        s.catalog.pages.len(),
        indexed
    );
    ensure(
        s.catalog.loaded && s.catalog.pages.len() >= 150,
        "settings catalog not loaded",
    )?;
    ensure(!s.catalog.search("указател").is_empty(), "settings query")?;
    let pins = s.programs.iter().filter(|p| p.pin_rank.is_some()).count();
    report += &format!(
        "Windows catalog {} / pinned {} / Dock {}\n",
        s.programs.len(),
        pins,
        s.dock().len()
    );
    ensure(
        s.pref
            .dock
            .iter()
            .all(|p| matches!(p, Pin::Local(Finder | Settings | Apps) | Pin::Windows(_))),
        "demo icons in taskbar",
    )?;
    for i in 0..shell.screens.len() {
        let d = shell.screens[i];
        report += &format!(
            "{} x {} at ({},{}) @ {}dpi\n",
            width(d.rect),
            height(d.rect),
            d.rect.left,
            d.rect.top,
            d.dpi
        );
        for role in [Desktop, Top, Dock] {
            let idx = shell.test_view(role, i)?;
            let v = &shell.views[idx];
            ensure(!v.hits().is_empty(), "empty hit map")?;
            ensure(
                rect_of(v.hwnd) == Some(v.rc),
                "incorrect monitor coordinates",
            )?;
        }
        let dock = shell.test_view(Dock, i)?;
        shell.click(dock, Act::Dock(Icon::Local(Apps)))?;
        ensure(
            shell.host.state.panel == Panel::Launchpad,
            "Dock launcher failed",
        )?;
        let launcher = shell.test_view(Overlay, i)?;
        ensure(
            shell.views[launcher].rc == d.rect,
            "launcher positioned on wrong display",
        )?;
        shell.handle(
            shell.views[launcher].hwnd,
            Event::Key(VK_ESCAPE, false, false, false),
        )?;
        shell.pump()?;
        ensure(
            shell.host.state.panel == Panel::Closed,
            "Escape did not dismiss launcher",
        )?;
        let top = shell.test_view(Top, i)?;
        shell.click(top, Act::Bar(Menu::Apple))?;
        ensure(
            shell.host.state.panel == Panel::Menu(Menu::Apple),
            "Apple menu did not open",
        )?;
        let menu = shell.test_view(Overlay, i)?;
        shell.click(menu, Act::App(Settings))?;
        let settings = shell.test_view(Client(Settings), i)?;
        if i == 0 {
            shell.save_view(settings, &dir.join("settings.png"))?;
        }
        shell.click(settings, Act::Close(Settings))?;
        ensure(shell.host.state.win(Settings).is_none(), "close client")?;
        let dock = shell.test_view(Dock, i)?;
        shell.click(dock, Act::Dock(Icon::Local(Finder)))?;
        let finder = shell.test_view(Client(Finder), i)?;
        let h = shell.views[finder].hwnd;
        ensure(
            h != shell.host.hwnd && !unsafe { IsWindowVisible(h) }.as_bool(),
            "Finder must be an independent, hidden client",
        )?;
        shell.click(finder, Act::Fold(Finder))?;
        ensure(
            shell.host.state.win(Finder).is_some_and(|v| v.minimized),
            "minimize Finder",
        )?;
        shell.click(dock, Act::Dock(Icon::Local(Finder)))?;
        ensure(
            shell.host.state.win(Finder).is_some_and(|v| !v.minimized),
            "restore Finder",
        )?;
        let finder = shell.test_view(Client(Finder), i)?;
        let initial = shell.views[finder].rc;
        shell.click(finder, Act::Max(Finder))?;
        ensure(initial != shell.views[finder].rc, "maximize Finder")?;
        shell.click(finder, Act::Max(Finder))?;
        ensure(
            initial == shell.views[finder].rc,
            "restore Finder dimensions",
        )?;
        shell.click(finder, Act::Close(Finder))?;
    }
    if std::env::args_os().any(|a| a == "--style-test") {
        report += &style::verify(shell, dir)?;
    }
    for i in 0..shell.screens.len() {
        // Use a real hidden borderless HWND for each screen's client bounds.
        let desktop = shell.test_view(Desktop, i)?;
        let client = fullscreen::client_rect(shell.views[desktop].hwnd)
            .ok_or("cannot read fullscreen client")?;
        shell.fullscreen = shell
            .screens
            .iter()
            .map(|&d| fullscreen::covers(client, d, WS_POPUP))
            .collect();
        shell.render()?;
        for v in shell.views.iter().filter(|v| v.role.bar()) {
            ensure(
                v.visible == (v.display != i),
                "fullscreen affected wrong monitor",
            )?;
        }
        let mut maximized = client;
        maximized.bottom -= 48;
        shell.fullscreen = shell
            .screens
            .iter()
            .map(|&d| fullscreen::covers(maximized, d, WS_POPUP | WS_MAXIMIZE))
            .collect();
        shell.render()?;
        ensure(
            shell
                .views
                .iter()
                .filter(|v| v.role.bar())
                .all(|v| v.visible),
            "bar restore",
        )?;
    }
    report += "PASS per-monitor fullscreen hides both bars, maximized windows restore both\n";
    ensure(shell.which(Update, 0).is_none(), "update without a release")?;
    shell.updates.diagnostic_offer();
    shell.sync()?;
    shell.render()?;
    let update = shell.test_view(Update, 0)?;
    let badge = &shell.views[update];
    ensure(
        shell.views.iter().filter(|v| v.role == Update).count() == 1,
        "duplicate update",
    )?;
    ensure(
        badge.visible && badge.hits().iter().any(|h| h.act == Act::InstallUpdate),
        "missing update button",
    )?;
    badge.canvas.save(&dir.join("update.png"))?;
    shell.click(update, Act::InstallUpdate)?;
    shell.fullscreen[0] = true;
    shell.sync()?;
    ensure(shell.which(Update, 0).is_none(), "update over fullscreen")?;
    shell.fullscreen.clear();
    shell.updates = Default::default();
    shell.sync()?;
    report += "PASS update offer on primary display only, hidden in fullscreen, no network during diagnostics\n";
    for (cmd, panel) in [
        (START, Panel::Launchpad),
        (START, Panel::Closed),
        (SEARCH, Panel::Spotlight),
        (SEARCH, Panel::Closed),
    ] {
        shell.test_command(cmd)?;
        ensure(shell.host.state.panel == panel, "command routing")?;
    }
    shell.test_command(FINDER)?;
    shell.test_command(SETTINGS)?;
    let target = shell.target;
    let f = shell.test_view(Client(Finder), target)?;
    let p = shell.test_view(Client(Settings), target)?;
    let folder = std::path::absolute(dir)?;
    ensure(
        routing::send_folder(shell.host.hwnd, &folder) && routing::take_folders() == [folder],
        "direct folder IPC",
    )?;
    shell.host.state.page(Page::Shell);
    shell.repaint(true);
    shell.pump()?;
    shell.save_view(p, &dir.join("FileManager.png"))?;
    shell.click(p, Act::FileManager(false))?;
    ensure(shell.host.state.windows_folders(), "Explorer selected")?;
    shell.click(p, Act::FileManager(true))?;
    ensure(shell.host.state.pref.route_folders, "Finder selected")?;
    report += "PASS direct folder IPC and Finder / Explorer settings switch in both directions\n";
    ensure(
        shell.views[f].hwnd != shell.views[p].hwnd,
        "clients must have distinct HWNDs",
    )?;
    if shell.host.state.material.is_some() {
        // Exercise the actual windows with sample data and a temporary profile.
        // Do not install a pack in the user's directory from a diagnostic.
        shell.host.state.pref.style.enabled = true;
        shell.host.state.page(Page::Plugins);
        shell.repaint(true);
        shell.pump()?;
        ensure(
            shell.views[p]
                .hits()
                .iter()
                .any(|h| h.act == Act::GlassPlugin),
            "glass plugin is unreachable",
        )?;
        shell.save_view(p, &dir.join("liquid-config.png"))?;
        shell.save_view(f, &dir.join("liquid-finder.png"))?;
        shell.click(p, Act::Finish(2))?;
        ensure(
            shell.host.state.pref.style.finish == 2,
            "glass finish click",
        )?;
        shell.click(p, Act::GlassPlugin)?;
        ensure(shell.host.state.glass().is_none(), "glass did not disable")?;
        shell.host.state.pref.style = Style::default();
    }
    for &page in &PAGES {
        shell.host.state.page(page);
        shell.views[p].render = true;
        shell.pump()?;
        ensure(
            shell.views[p].hits().iter().any(|hit| hit.act == Act::Quit),
            "missing settings exit button",
        )?;
    }
    for (page, label) in [
        (Page::System, "system"),
        (Page::Section(0), "category"),
        (Page::Input, "input"),
        (Page::Display, "display"),
        (Page::Plugins, "plugins"),
        (Page::Shell, "shell"),
    ] {
        shell.host.state.page(page);
        shell.views[p].render = true;
        shell.pump()?;
        shell.save_view(p, &dir.join(format!("{label}.png")))?;
    }
    shell.host.state.focus_field(Field::Prefs, true);
    shell.host.state.insert("микрофон");
    shell.views[p].render = true;
    shell.pump()?;
    shell.save_view(p, &dir.join("search.png"))?;
    let detail = shell.views[p]
        .hits()
        .iter()
        .find_map(|h| {
            if let Act::Page(Page::Detail(i)) = h.act {
                Some(i)
            } else {
                None
            }
        })
        .ok_or("system search click missing")?;
    shell.click(p, Act::Page(Page::Detail(detail)))?;
    shell.save_view(p, &dir.join("detail.png"))?;
    if shell.screens.len() >= 2 {
        let dest = (target + 1) % shell.screens.len();
        let d = shell.screens[dest];
        let mut drag = Drag {
            hwnd: shell.views[f].hwnd,
            app: Finder,
            from: POINT {
                x: shell.views[f].rc.left + 190,
                y: shell.views[f].rc.top + 28,
            },
            initial: shell.views[f].rc,
            edges: 0,
            dragged: false,
        };
        shell.move_client(
            f,
            &mut drag,
            POINT {
                x: d.rect.left + 360,
                y: d.rect.top + 210,
            },
            true,
        )?;
        shell.pump()?;
        shell.pump()?;
        ensure(
            shell.views[f].display == dest && shell.views[p].display == target,
            "independent cross-monitor drag",
        )?;
    }
    if std::env::args_os().any(|v| v == "--style-test") {
        report += &style::controls(shell, dir, p)?;
    }
    if std::env::args_os().any(|v| v == "--file-test") {
        report += &scratch_ops(shell, dir)?;
    }
    if let Some(path) = std::env::args_os()
        .skip_while(|a| a != "--media-test")
        .nth(1)
    {
        report += &media_test(shell, dir, &PathBuf::from(path))?;
    }
    for side in [1, 2, 0] {
        shell.host.state.pref.side = side;
        shell.repaint(true);
        shell.pump()?;
        for v in &shell.views {
            if v.role == Dock {
                ensure(
                    (width(v.rc) > height(v.rc)) == (side == 0),
                    "Dock orientation",
                )?;
            }
        }
    }
    // Old profiles could have disabled synchronization on a simple Dock
    // drag. Verify that opting in again keeps local pins and never invokes
    // Explorer's write commands during diagnostics.
    let original = shell.host.state.pref.dock.clone();
    shell.host.state.pref.sync_pins = false;
    shell.host.state.pref.sync_quick_access = false;
    shell.test_command(ENABLE_PIN_SYNC)?;
    let state = &shell.host.state;
    ensure(
        state.pref.sync_pins
            && state.sync_folders()
            && original.iter().all(|pin| state.pref.dock.contains(pin)),
        "older dock migration",
    )?;
    report += "PASS opt-in for older profiles preserves existing Dock entries\n";
    let settings = shell.test_view(Client(Settings), target)?;
    shell.click(settings, Act::Quit)?;
    ensure(
        shell.host.done,
        "exit from settings did not request clean shutdown",
    )?;
    report += "PASS settings exit via normal shutdown path\n";
    for v in &shell.views {
        ensure(
            !unsafe { IsWindowVisible(v.hwnd) }.as_bool(),
            "diagnostic surfaced UI",
        )?;
    }
    for (h, visible) in before {
        ensure(
            visible == unsafe { IsWindowVisible(h) }.as_bool(),
            "taskbar changed during diagnostic",
        )?;
    }
    report += &format!(
        "{} pages / {} view paints / {:.3}s\nPASS: recovery handshake, monitor placement, Dock, launcher, menu, independent Finder/Settings, minimize/restore/resize, multi-screen drag, command routing, taskbar preserved.\n",
        PAGES.len(),
        shell.redraws,
        now.elapsed().as_secs_f32()
    );
    std::fs::write(dir.join("shell-report.txt"), &report)?;
    println!("{report}");
    Ok(())
}

fn scratch_ops(shell: &mut Session, dir: &Path) -> TestResult<String> {
    use crate::fileops::{Operation, Transfer};
    // Create a unique private test tree. All data in these operations is
    // generated here. No existing file is replaced, moved or removed.
    let dir = std::path::absolute(dir)?;
    let test = dir.join(format!(
        "scratch-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    ));
    std::fs::create_dir(&test)?;
    let src = test.join("Документы");
    let dest = test.join("Рабочие файлы");
    let moved = test.join("Корреспонденция");
    for path in [&src, &dest, &moved] {
        std::fs::create_dir(path)?;
    }
    let file = src.join("Пример 01.txt");
    let copy = dest.join("Пример 01.txt");
    let renamed = dest.join("Заметка.txt");
    let after = moved.join("Заметка.txt");
    std::fs::write(&file, b"generated fixture")?;
    for name in ["Проект", "Архив", "Медиа", "Музыка", "Избранное", "Работа"]
    {
        std::fs::create_dir(src.join(name))?;
    }
    for name in [
        "Идеи.md",
        "Замечания.txt",
        "Письмо.txt",
        "Список.csv",
        "Данные.json",
        "Пример 02.txt",
    ] {
        std::fs::write(src.join(name), "Sample")?;
    }
    let op = |action, from: &Path| {
        Transfer {
            action,
            files: vec![from.to_owned()],
        }
        .perform(HWND::default())
    };
    ensure(
        op(Operation::CopyTo(dest.clone()), &file)? && file.exists() && copy.exists(),
        "IFileOperation copy",
    )?;
    ensure(
        op(Operation::Rename("Заметка.txt".into()), &copy)? && !copy.exists() && renamed.exists(),
        "IFileOperation rename",
    )?;
    ensure(
        op(Operation::MoveTo(moved), &renamed)?
            && !renamed.exists()
            && std::fs::read(after)? == b"generated fixture",
        "IFileOperation move",
    )?;
    shell.host.state.route_folder(src);
    let start = Instant::now();
    while shell.host.state.finder.loading && start.elapsed().as_secs() < 5 {
        shell.pump()?;
        std::thread::sleep(Duration::from_millis(10));
    }
    ensure(shell.host.state.finder.entries.len() == 13, "folder scan")?;
    let index = shell
        .views
        .iter()
        .position(|v| v.role == Client(Finder))
        .ok_or("Finder missing")?;
    let h = shell.views[index].hwnd;
    shell.views[index].render = true;
    shell.pump()?;
    shell.click(index, Act::File(FilesCmd::Item(0)))?;
    shell.handle(h, Event::Key(VK_A, true, false, false))?;
    shell.pump()?;
    ensure(
        shell.host.state.finder.selected_paths().len() == 13,
        "Ctrl+A did not select files",
    )?;
    shell.handle(h, Event::Key(VK_DELETE, false, false, false))?;
    shell.pump()?;
    ensure(
        shell.host.state.panel == Panel::ConfirmRecycle,
        "missing recycle prompt",
    )?;
    let menu = shell.test_view(Overlay, shell.target)?;
    shell.handle(
        shell.views[menu].hwnd,
        Event::Key(VK_ESCAPE, false, false, false),
    )?;
    shell.pump()?;
    ensure(
        shell.host.state.panel == Panel::Closed && file.exists(),
        "cancel recycle",
    )?;
    shell.click(index, Act::File(FilesCmd::Item(1)))?;
    shell.handle(h, Event::Key(VK_F2, false, false, false))?;
    shell.pump()?;
    ensure(
        shell.host.state.panel == Panel::FolderName && shell.host.state.browser.rename.is_some(),
        "rename prompt",
    )?;
    let menu = shell.test_view(Overlay, shell.target)?;
    shell.handle(
        shell.views[menu].hwnd,
        Event::Key(VK_ESCAPE, false, false, false),
    )?;
    shell.pump()?;
    shell.save_view(index, &dir.join("finder.png"))?;
    let n = shell.host.state.tab_count();
    shell.handle(h, Event::Key(VK_T, true, false, false))?;
    shell.pump()?;
    ensure(shell.host.state.tab_count() == n + 1, "Ctrl+T")?;
    shell.handle(h, Event::Key(VK_W, true, false, false))?;
    shell.pump()?;
    ensure(shell.host.state.tab_count() == n, "Ctrl+W")?;
    Ok("PASS: generated files only, real Windows copy, rename, move, cancel recycle, multi-select, new/close tab.\n".into())
}

fn media_test(shell: &mut Session, dir: &Path, fixtures: &Path) -> TestResult<String> {
    let mut report = String::new();
    let mut files: Vec<_> = std::fs::read_dir(fixtures)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && crate::wallpaper::supported(p))
        .collect();
    files.sort();
    ensure(!files.is_empty(), "missing test files")?;
    let p = shell
        .views
        .iter()
        .position(|v| v.role == Client(Settings))
        .ok_or("settings window missing")?;
    shell.host.state.page(Page::Wallpaper);
    shell.host.state.pref.battery_saver = false;
    for path in files {
        let abs = std::path::absolute(&path)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        shell
            .host
            .state
            .effects
            .push(Effect::MediaWall(abs.clone()));
        shell.pump()?;
        let began = Instant::now();
        while shell.host.state.wall_pending && began.elapsed().as_secs() < 10 {
            shell.pump()?;
            std::thread::sleep(Duration::from_millis(15));
        }
        let loaded = Path::new(&shell.host.state.pref.picture) == abs;
        if !loaded {
            return Err(format!("media {name} failed").into());
        }
        let (engine, width, height, animated) =
            shell.host.state.wall_meta.ok_or("missing metadata")?;
        let id = shell.background.serial;
        if animated {
            shell.save_view(p, &dir.join(format!("wall-{name}.png")))?;
            let test = Instant::now();
            while shell.background.serial < id + 4 && test.elapsed().as_secs() < 5 {
                shell.pump()?;
                std::thread::sleep(Duration::from_millis(12));
            }
            ensure(
                shell.background.serial >= id + 4,
                "media frames did not advance",
            )?;
            shell.host.state.toggle(Toggle::WallpaperPause);
            shell.pump()?;
            std::thread::sleep(Duration::from_millis(110));
            shell.pump()?;
            let stopped = shell.background.serial;
            std::thread::sleep(Duration::from_millis(330));
            shell.pump()?;
            ensure(shell.background.serial == stopped, "paused media advanced")?;
            shell.host.state.toggle(Toggle::WallpaperPause);
            shell.pump()?;
            let test = Instant::now();
            while shell.background.serial <= stopped + 4 && test.elapsed().as_secs() < 5 {
                shell.pump()?;
                std::thread::sleep(Duration::from_millis(12));
            }
            ensure(
                shell.background.serial > stopped + 4,
                "media did not resume",
            )?;
            if engine != "FFmpeg" {
                let start = Instant::now();
                while shell.background.cycle == 0 && start.elapsed().as_secs() < 6 {
                    shell.pump()?;
                    std::thread::sleep(Duration::from_millis(14));
                }
                ensure(shell.background.cycle >= 1, "loop did not restart")?;
            }
        }
        for mode in [0, 1, 2] {
            shell.host.state.dispatch(Act::Fit(mode), Rect::default());
            shell.pump()?;
        }
        let row = format!(
            "PASS {name} {engine} {width}x{height} motion={animated} serial={} cycle={}\n",
            shell.background.serial, shell.background.cycle
        );
        print!("{row}");
        report += &row;
        shell.host.state.dispatch(Act::Wall(0), Rect::default());
        shell.pump()?;
        ensure(
            shell.host.state.pref.wall == 0 && shell.host.state.wall_meta.is_none(),
            "failed to restore original",
        )?;
    }
    shell
        .host
        .state
        .effects
        .push(Effect::MediaWall(fixtures.join("not-a-real-file.mp4")));
    shell.pump()?;
    ensure(
        shell.host.state.pref.wall == 0 && !shell.host.state.wall_pending,
        "missing file clobbered wallpaper",
    )?;
    Ok(report)
}

/// Measure real hidden overlay frames, including presentation and the message-loop wait.
/// Keep the report free of application names and desktop data.
fn launcher_benchmark(shell: &mut Session, dir: &Path) -> TestResult {
    let primary = shell.screens.iter().position(|d| d.primary).unwrap_or(0);
    shell.prepare(primary);
    let s = &mut shell.host.state;
    s.pref.motion = true;
    s.pref.speed = 1;
    s.pref.fx.fill(true);
    s.pref.plugins.fill(false);
    s.pref.plugins[1] = true;
    s.init_plugins();
    ensure(
        s.fx(0),
        "provide LumaAnimations.dll in LUMA_TEST_PLUGIN_DIR",
    )?;
    s.pref.scale = 0.8;
    s.demo = false;
    shell.repaint(false);
    shell.pump()?;
    let mut report = String::new();
    let d = shell.screens[primary];
    for glass in [false, true] {
        if glass && shell.host.state.material.is_none() {
            continue;
        }
        shell.host.state.pref.style.enabled = glass;
        shell.prepare(primary);
        let start = Instant::now();
        shell
            .host
            .state
            .show_panel(Panel::Launchpad, Rect::default());
        shell.pump()?;
        let first = start.elapsed().as_secs_f64() * 1000.;
        let i = shell.test_view(Overlay, primary)?;
        let h = shell.views[i].hwnd;
        let cap = shell.host.state.search.capacity;
        let total = shell.host.state.apps().len();
        ensure(total > cap, "need two pages of applications")?;
        report += &format!(
            "{}x{} glass={glass} apps={total} capacity={cap} first={first:.2} ms gpu={}\n",
            width(d.rect),
            height(d.rect),
            shell.views[i].canvas.composed()
        );
        for step in 0..=6 {
            let started = Instant::now();
            if step > 0 {
                shell.handle(
                    h,
                    Event::Wheel(POINT { x: 4, y: 4 }, if step % 2 == 1 { -1. } else { 1. }),
                )?;
            }
            let mut samples = Vec::new();
            let mut times = Vec::new();
            loop {
                let now = Instant::now();
                shell.pump()?;
                samples.push(now.elapsed().as_secs_f64() * 1000.);
                times.push(now);
                if !shell.views[i].moving {
                    break;
                }
                ensure(
                    now.duration_since(started) < Duration::from_secs(3),
                    "launcher did not settle",
                )?;
                shell.wait();
            }
            let n = samples.len();
            samples.sort_by(f64::total_cmp);
            let end = started.elapsed().as_secs_f64() * 1000.;
            let mut gaps = times
                .windows(2)
                .map(|t| (t[1] - t[0]).as_secs_f64() * 1000.)
                .collect::<Vec<_>>();
            gaps.sort_by(f64::total_cmp);
            let p95 = gaps.get(gaps.len() * 95 / 100).copied().unwrap_or_default();
            report += &format!(
                "{step} frames={n} elapsed={end:.1}ms paint50={:.2} paint95={:.2} gap95={p95:.2}ms\n",
                samples[n / 2],
                samples[n * 95 / 100]
            );
            if step > 0 {
                ensure(
                    shell.host.state.plugins.page == (step % 2) as f32,
                    "incorrect target page",
                )?;
            }
        }
        let count = shell.views[i]
            .hits()
            .iter()
            .filter(|hit| matches!(hit.act, Act::Launch(_)))
            .count();
        ensure(count == cap, "settled launch grid count")?;
        // Released drags turn a single page without launching the pressed app.
        let down = POINT {
            x: width(d.rect) / 2,
            y: height(d.rect) / 2,
        };
        shell.handle(h, Event::Down(down, false, false))?;
        let moved = POINT {
            x: down.x - width(d.rect) / 3,
            y: down.y,
        };
        shell.handle(h, Event::Motion(moved))?;
        shell.pump()?;
        ensure(
            shell.host.state.plugins.swipe && shell.host.state.plugins.page > 0.,
            "missing swipe",
        )?;
        shell.handle(h, Event::Up(moved))?;
        shell.pump()?;
        ensure(
            shell.host.state.search.page == 1
                && !shell.host.state.plugins.swipe
                && shell.host.state.panel == Panel::Launchpad,
            "swipe target",
        )?;
        shell.host.state.dismiss();
        shell.pump()?;
        std::fs::write(dir.join("launcher.txt"), &report)?;
    }
    Ok(())
}
fn benchmark(shell: &mut Session, dir: &Path) -> TestResult {
    use windows::Win32::System::{ProcessStatus::*, Threading::*};
    fn sample() -> (u64, usize, usize) {
        unsafe {
            let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
            let h = GetCurrentProcess();
            let _ = K32GetProcessMemoryInfo(
                h,
                std::ptr::addr_of_mut!(mem).cast(),
                size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            );
            let (mut k, mut u) = (FILETIME::default(), FILETIME::default());
            let _ = GetProcessTimes(
                h,
                &mut FILETIME::default(),
                &mut FILETIME::default(),
                &mut k,
                &mut u,
            );
            let time = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) + f.dwLowDateTime as u64;
            (time(k) + time(u), mem.PrivateUsage, mem.WorkingSetSize)
        }
    }
    let mut report = format!(
        "{} displays, {} icons\n",
        shell.screens.len(),
        shell.host.state.desktop.entries.len()
    );
    for stage in [
        "Desktop",
        "Finder + Settings",
        "Launchpad",
        "Desktop after closing",
    ] {
        match stage {
            "Finder + Settings" => {
                shell.test_command(FINDER)?;
                shell.test_command(SETTINGS)?;
            }
            "Launchpad" => shell.test_command(START)?,
            "Desktop after closing" => {
                shell.test_command(START)?;
                for app in [Finder, Settings] {
                    shell.host.state.dispatch(Act::Close(app), Rect::default());
                }
            }
            _ => (),
        }
        let warm = Instant::now();
        while warm.elapsed().as_millis() < 1250 {
            shell.pump()?;
            std::thread::sleep(Duration::from_millis(18));
        }
        let start = Instant::now();
        let before = sample().0;
        let paints = shell.redraws;
        while start.elapsed().as_millis() < 4000 {
            shell.pump()?;
            shell.wait();
        }
        let (cpu, private, ws) = sample();
        report += &format!(
            "{stage}: private={:.1}MiB ws={:.1}MiB cpu={:.1}ms elapsed={:.2}s paints={}\n",
            private as f64 / 1048576.,
            ws as f64 / 1048576.,
            (cpu - before) as f64 / 10000.,
            start.elapsed().as_secs_f32(),
            shell.redraws - paints
        );
        std::fs::write(dir.join("perf.txt"), &report)?;
    }
    Ok(())
}

fn window_effects(shell: &mut Session, dir: &Path) -> TestResult {
    use motion::Kind::*;
    let s = &mut shell.host.state;
    s.pref.plugins = [true; PLUGIN_COUNT];
    s.pref.motion = true;
    s.pref.use_animations = true;
    s.init_plugins();
    ensure(
        (0..PLUGIN_COUNT).all(|i| s.plugins.active(i)),
        "missing pinned plugin",
    )?;
    let mut report = motion::native::exercise(shell.host.hwnd, s)?;
    s.pref.window_motion = crate::transition::Style::Glide;
    std::fs::write(dir.join("fx.txt"), &report)?;
    let mut check = |session: &mut Session, wanted: motion::Kind| -> TestResult {
        let start = Instant::now();
        let mut frames = 0;
        let mut stamps = Vec::new();
        let mut gpu = false;
        let mut budget = 0.;
        while let Some(fx) = session.motion.as_mut() {
            ensure(fx.kind() == wanted, "unexpected effect")?;
            if frames != fx.frames() {
                frames = fx.frames();
                stamps.push(Instant::now());
                gpu = fx.accelerated();
                budget = fx.frame_ms();
                if frames == 3 && !gpu && std::env::args().any(|x| x == "--save-motion-frames") {
                    fx.save_frame(&dir.join(format!(
                        "{:?}-{wanted:?}.png",
                        session.host.state.pref.window_motion
                    )))?;
                }
            }
            ensure(
                start.elapsed().as_secs_f32() < 2.,
                "animation never stopped",
            )?;
            session.wait();
            session.pump()?;
        }
        let mut gaps: Vec<_> = stamps
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).as_secs_f32() * 1000.)
            .collect();
        if gaps.is_empty() {
            return Err(format!("missing frames for {wanted:?}").into());
        }
        gaps.sort_by(f32::total_cmp);
        let missed = gaps.iter().filter(|&&ms| ms > budget * 1.5).count();
        report += &format!(
            "{:?} {wanted:?} {frames} frames {}ms gpu={gpu} budget={budget:.2} p50={:.2} p95={:.2} max={:.2} missed={missed}\n",
            session.host.state.pref.window_motion,
            start.elapsed().as_millis(),
            gaps[gaps.len() / 2],
            gaps[gaps.len() * 95 / 100],
            gaps[gaps.len() - 1]
        );
        std::fs::write(dir.join("fx.txt"), &report)?;
        session.pump()?;
        Ok(())
    };
    shell.test_command(SETTINGS)?;
    check(shell, Open)?;
    let idx = shell.test_view(Client(Settings), shell.target)?;
    shell
        .host
        .state
        .dispatch(Act::Page(Page::Plugins), Rect::default());
    shell.views[idx].render = true;
    shell.pump()?;
    shell.save_view(idx, &dir.join("plugins.png"))?;
    // Walk through overlapping viewports: the amount of content both
    // above and below these controls varies with the installed plugins.
    let bottom = shell.views[idx].scroll_limit(Scroll::Prefs);
    let mut offset = 0.;
    loop {
        let visible = |act| {
            shell.views[idx]
                .hits()
                .iter()
                .any(|hit| hit.act == act && hit.rect.h >= 21.)
        };
        if visible(Act::WindowMotion(crate::transition::Style::Dust))
            && visible(Act::Toggle(Toggle::AnimateApps))
        {
            break;
        }
        ensure(offset < bottom, "motion controls are unreachable")?;
        offset = (offset + 150.).min(bottom);
        shell.host.state.set_offset(Scroll::Prefs, offset);
        shell.views[idx].render = true;
        shell.pump()?;
    }
    for style in [
        crate::transition::Style::Dust,
        crate::transition::Style::Fade,
        crate::transition::Style::Glide,
    ] {
        shell.click(idx, Act::WindowMotion(style))?;
        ensure(
            shell.host.state.pref.window_motion == style,
            "window effect selector failed",
        )?;
        if style == crate::transition::Style::Dust {
            shell.save_view(idx, &dir.join("motion.png"))?;
        }
    }
    let initial_apps = shell.host.state.pref.animate_apps;
    for value in [!initial_apps, initial_apps] {
        shell.click(idx, Act::Toggle(Toggle::AnimateApps))?;
        ensure(
            shell.host.state.pref.animate_apps == value,
            "external apps toggle failed",
        )?;
    }
    let hwnd = shell.views[idx].hwnd;
    let initial = shell.views[idx].rc;
    let from = POINT {
        x: initial.left + 214,
        y: initial.top + 30,
    };
    let mut drag = Drag {
        app: Settings,
        hwnd,
        from,
        initial,
        edges: 0,
        dragged: false,
    };
    let to = POINT {
        x: from.x + 120,
        y: from.y + 64,
    };
    shell.move_client(idx, &mut drag, to, false)?;
    shell.drag = Some(drag);
    shell.pump()?;
    let layer = shell
        .motion
        .as_ref()
        .ok_or("missing first jelly frame")?
        .drag_layer();
    for (dx, dy) in [(50, -52), (-97, 37), (100, -18), (-40, 55), (0, 0)] {
        let point = POINT {
            x: to.x + dx,
            y: to.y + dy,
        };
        shell.move_client(idx, &mut drag, point, false)?;
        std::thread::sleep(Duration::from_millis(16));
        shell.pump()?;
        ensure(
            shell
                .motion
                .as_ref()
                .is_some_and(|fx| fx.drag_layer() == layer),
            "replaced drag layer",
        )?;
    }
    std::thread::sleep(Duration::from_millis(715));
    shell.pump()?;
    ensure(
        shell
            .motion
            .as_ref()
            .is_some_and(|fx| !fx.moving() && fx.drag_layer() == layer),
        "did not park while held",
    )?;
    let to = POINT {
        x: to.x - 80,
        y: to.y - 36,
    };
    shell.move_client(idx, &mut drag, to, false)?;
    shell.pump()?;
    ensure(
        shell
            .motion
            .as_ref()
            .is_some_and(|fx| fx.moving() && fx.drag_layer() == layer),
        "blink on resume",
    )?;
    std::thread::sleep(Duration::from_millis(16));
    shell.move_client(idx, &mut drag, to, true)?;
    shell.drag = None;
    shell.pump()?;
    check(shell, Jelly)?;
    ensure(
        !unsafe { IsWindow(Some(layer.0)) }.as_bool(),
        "drag layer survived mouse-up",
    )?;
    ensure(
        shell.views[idx].rc.left != initial.left,
        "motion changed drag result",
    )?;
    shell
        .host
        .state
        .dispatch(Act::Fold(Settings), Rect::default());
    shell.pump()?;
    check(shell, Fold)?;
    ensure(shell.views[idx].minimized, "not minimized")?;
    shell.test_command(SETTINGS)?;
    check(shell, Restore)?;
    ensure(!shell.views[idx].minimized, "not restored")?;
    shell
        .host
        .state
        .dispatch(Act::Close(Settings), Rect::default());
    shell.pump()?;
    check(shell, Close)?;
    ensure(
        !shell.views.iter().any(|v| v.hwnd == hwnd),
        "closed window retained",
    )?;
    for style in [
        crate::transition::Style::Fade,
        crate::transition::Style::Dust,
    ] {
        shell
            .host
            .state
            .dispatch(Act::WindowMotion(style), Rect::default());
        shell.test_command(SETTINGS)?;
        check(shell, Open)?;
        let dock = Act::Dock(Icon::Local(Settings));
        // A hidden diagnostic HWND cannot actually own the foreground.
        // Model the same focus update as a real Dock mouse-up.
        shell.host.state.external = None;
        ensure(
            shell.host.state.active() == Some(Settings),
            "wrong foreground client",
        )?;
        shell.host.state.dispatch(dock, Rect::default());
        shell.pump()?;
        check(shell, Fold)?;
        ensure(
            shell.host.state.win(Settings).is_some_and(|w| w.minimized),
            "Dock did not minimize Settings",
        )?;
        shell.host.state.dispatch(dock, Rect::default());
        shell.pump()?;
        check(shell, Restore)?;
        shell
            .host
            .state
            .dispatch(Act::Close(Settings), Rect::default());
        shell.pump()?;
        check(shell, Close)?;
    }
    shell.test_command(FINDER)?;
    ensure(shell.motion.is_some(), "cancellation precondition")?;
    shell.host.state.pref.motion = false;
    shell.pump()?;
    ensure(shell.motion.is_none(), "effects survived disable")?;
    let i = shell.test_view(Client(Finder), shell.target)?;
    shell
        .host
        .state
        .dispatch(Act::Fold(Finder), Rect::default());
    shell.pump()?;
    ensure(
        shell.motion.is_none() && shell.views[i].minimized,
        "disabled effect started",
    )?;
    report += "One fixed layer through 5 direction changes, pause, resume and release.\nNo live motion after cancellation or disable.\n";
    std::fs::write(dir.join("fx.txt"), report)?;
    Ok(())
}

// Use the actual native backing stores but only synthetic history. TESTING
// suppresses clipboard watching, AppBars and changes to third-party windows.
fn desktop_plugins(shell: &mut Session, dir: &Path) -> TestResult {
    use crate::addons::{CLIP, Command as Cmd, FILES};
    let s = &mut shell.host.state;
    s.pref.addons.fill(true);
    s.pref.motion = false;
    s.init_addons();
    for (i, name) in FILES.iter().enumerate() {
        ensure(s.addons.on(i), name)?;
    }
    s.record_clip("First test entry".into());
    s.record_clip("Second test entry".into());
    s.toast = None;
    shell.pump()?;
    let island = shell.test_view(Island, 0)?;
    ensure(shell.views[island].visible, "island not visible")?;
    let d = shell
        .host
        .state
        .addons
        .sprites
        .cursor
        .ok_or("missing cursor")?;
    let i = shell.test_view(Firefly, d)?;
    let v = &shell.views[i];
    let style = unsafe { GetWindowLongPtrW(v.hwnd, GWL_EXSTYLE) };
    ensure(
        style & WS_EX_TRANSPARENT.0 as isize != 0 && v.hits().is_empty(),
        "companion accepts input",
    )?;
    v.canvas.save(&dir.join("Companion.png"))?;
    shell.click(island, Act::Island(Cmd::History))?;
    ensure(
        shell.host.state.addons.island.history,
        "clipboard did not expand",
    )?;
    shell.views[island].canvas.save(&dir.join("History.png"))?;
    shell.click(island, Act::Island(Cmd::Clear))?;
    ensure(
        shell.host.state.addons.island.entries.is_empty(),
        "could not clear clipboard history",
    )?;
    shell.click(island, Act::Island(Cmd::History))?;
    ensure(
        shell.views[island]
            .hits()
            .iter()
            .any(|h| h.act == Act::App(Music)),
        "no player controls",
    )?;
    let look = Page::PluginLook(Accessory::Island);
    shell.click(island, Act::Page(look))?;
    ensure(
        shell.host.state.settings.page == look && !shell.host.state.addons.island.open,
        "island settings shortcut",
    )?;
    let settings = shell.test_view(Client(Settings), 0)?;
    ensure(
        shell.views[settings]
            .hits()
            .iter()
            .any(|hit| hit.act == Act::Look(Accessory::Island, LookChoice::Palette(0))),
        "missing island styles",
    )?;
    shell.host.state.status.ac = !shell.host.state.status.ac;
    shell.process_addons();
    ensure(
        shell.host.state.addons.island.event.is_some(),
        "missing power event",
    )?;
    shell.fullscreen = vec![true; shell.screens.len()];
    shell.render()?;
    ensure(
        !shell
            .views
            .iter()
            .any(|v| matches!(v.role, Island | Firefly) && v.visible),
        "fullscreen leaked overlays",
    )?;
    shell.fullscreen.fill(false);
    shell.prepare(0);
    shell.host.state.open_win(Settings);
    let w = shell.host.state.window_mut(Settings).unwrap();
    w.b = r(100., 60., 650., 375.);
    w.previous = None;
    w.tile = None;
    shell.sync()?;
    shell.render()?;
    let idx = shell.test_view(Client(Settings), 0)?;
    let initial = shell.views[idx].rc;
    shell.extras.release = Some(shell.views[idx].hwnd.0 as isize);
    let start = Instant::now();
    let mut last = initial.top;
    let mut bounced = false;
    let mut frames = 0;
    loop {
        shell.process_addons();
        shell.sync()?;
        shell.render()?;
        let y = shell.views[idx].rc.top;
        bounced |= y < last;
        frames += 1;
        last = y;
        if !shell.host.state.addons.gravity.running() || start.elapsed().as_secs() > 4 {
            break;
        }
        std::thread::sleep(Duration::from_millis(14));
    }
    ensure(last > initial.top && bounced, "gravity did not bounce")?;
    ensure(
        !shell.host.state.addons.gravity.running(),
        "gravity did not settle",
    )?;
    let s = &mut shell.host.state;
    s.toggle_addon(CLIP);
    for i in 0..FILES.len() {
        if s.addons.on(i) {
            s.toggle_addon(i)
        }
    }
    shell.process_addons();
    shell.sync()?;
    ensure(
        !shell
            .views
            .iter()
            .any(|v| matches!(v.role, Island | Firefly)),
        "retained addon surface",
    )?;
    std::fs::write(
        dir.join("desktop-plugins.txt"),
        format!(
            "PASS {} screens / 5 packs / history, player, styles, power, fullscreen, click-through / gravity {frames} frames from {} to {last} / teardown",
            shell.screens.len(),
            initial.top
        ),
    )?;
    Ok(())
}
