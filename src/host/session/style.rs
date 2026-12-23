//! Validate the actual premultiplied surfaces used by UpdateLayeredWindow.
//! Render against the test wallpaper without reading any pixels from the screen.
use super::*;
fn strips(shell: &mut Session, dir: &Path, label: &str) -> TestResult<String> {
    let d = shell.screens[0];
    let (w, h) = (width(d.rect) as usize, height(d.rect) as usize);
    let c = Canvas::new(None, w as u32, h as u32)?;
    let art = shell.host.art.for_window(&c, true, false)?;
    c.begin(1.);
    c.cover(&art.wall, r(0., 0., w as f32, h as f32), 0., 1.);
    c.end()?;
    let mut bytes = vec![0u8; w * h * 4];
    c.copy_bgra(&mut bytes)?;
    let mut report = String::new();
    for role in [Top, Dock] {
        let idx = shell.test_view(role, 0)?;
        let v = &shell.views[idx];
        let (sw, sh) = (width(v.rc) as usize, height(v.rc) as usize);
        let mut layer = vec![0u8; sw * sh * 4];
        v.canvas
            .copy_region(&mut layer, sw as i32, sh as i32, sw as i32)?;
        let x = (v.rc.left - d.rect.left) as usize;
        let y = (v.rc.top - d.rect.top) as usize;
        let alpha = if role == Top {
            layer[4 * sw * (sh / 2)..4 * sw * (sh / 2 + 1)]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3])
                .min()
                .unwrap_or(255)
        } else {
            let unit = v
                .hits()
                .iter()
                .find_map(|hit| {
                    if let Act::Dock(_) = hit.act {
                        Some(hit.rect.w / 1.318)
                    } else {
                        None
                    }
                })
                .unwrap_or(shell.host.state.pref.dock_size);
            let row = sh
                .saturating_sub(((5. + unit * 0.24) * v.scale).round() as usize)
                .min(sh - 1);
            let mut samples = (sw / 3..sw * 2 / 3)
                .map(|i| layer[(sw * row + i) * 4 + 3])
                .collect::<Vec<_>>();
            samples.sort_unstable();
            samples[samples.len() / 2]
        };
        if role == Top {
            ensure(
                (1..48).contains(&alpha),
                "top lost transparency or hit testing",
            )?;
        } else {
            ensure(
                (25..194).contains(&alpha),
                "Dock glass opacity outside range",
            )?;
        }
        report += &format!("{label} {role:?} alpha={alpha}/255  ");
        for j in 0..sh {
            let base = 4 * ((j + y) * w + x);
            let out = &mut bytes[base..base + 4 * sw];
            for (dst, src) in out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(layer[4 * j * sw..].as_chunks::<4>().0)
            {
                for k in 0..3 {
                    dst[k] = src[k].saturating_add(
                        ((dst[k] as u32 * (255 - src[3] as u32) + 127) / 255) as u8,
                    );
                }
            }
        }
    }
    for p in bytes.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let mut png = image::RgbaImage::from_raw(w as u32, h as u32, bytes).ok_or("surface size")?;
    png.save(dir.join(format!("{label}-desktop.png")))?;
    let rows = (64. * d.scale(&shell.host.state)).ceil() as u32;
    let bottom = rows * 2;
    let condensed = image::imageops::crop_imm(&png, 0, 0, w as u32, rows).to_image();
    image::imageops::replace(&mut png, &condensed, 0, (h as u32 - rows - bottom) as i64);
    image::imageops::crop_imm(&png, 0, h as u32 - rows - bottom, w as u32, rows + bottom)
        .to_image()
        .save(dir.join(format!("{label}.png")))?;
    Ok(report + "\n")
}
pub(super) fn verify(shell: &mut Session, dir: &Path) -> TestResult<String> {
    let original = shell.host.state.pref.clone();
    let mut report = String::new();
    for (wall, scale, glass, size, label) in
        [(0, 1., 0.78, 42., "silk"), (1, 0.8, 1., 38., "violet")]
    {
        let p = &mut shell.host.state.pref;
        p.scale = scale;
        p.glass = glass;
        p.dock_size = size;
        p.show_desktop = false;
        shell.host.state.bounce = None;
        shell.host.state.effects.push(Effect::Wallpaper(wall));
        shell.repaint(true);
        for _ in 0..6 {
            shell.pump()?;
            std::thread::sleep(Duration::from_millis(20));
        }
        shell.host.state.front_name.clear();
        let top = shell.test_view(Top, 0)?;
        shell.views[top].render = true;
        shell.render()?;
        report += &strips(shell, dir, label)?;
    }
    shell.host.state.pref = original;
    shell.host.state.effects.push(Effect::Wallpaper(0));
    shell.repaint(true);
    shell.pump()?;
    Ok(report)
}
fn wait_desktop(shell: &mut Session) -> TestResult {
    let now = Instant::now();
    while shell.host.state.desktop.loading && now.elapsed().as_secs() < 5 {
        shell.pump()?;
        std::thread::sleep(Duration::from_millis(10));
    }
    ensure(
        !shell.host.state.desktop.loading && !shell.host.state.desktop.error,
        "desktop read",
    )
}

fn context_item(shell: &mut Session, idx: usize, act: Act, cmd: Act) -> TestResult {
    let v = &shell.views[idx];
    let point = v
        .hits()
        .iter()
        .find(|item| item.act == act)
        .ok_or("desktop hit missing")?
        .rect
        .mid();
    let p = POINT {
        x: (point.x * v.scale).round() as i32,
        y: (point.y * v.scale).round() as i32,
    };
    shell.handle(v.hwnd, Event::Context(p))?;
    shell.pump()?;
    let menu = shell.test_view(Overlay, shell.target)?;
    shell.click(menu, cmd)
}
pub(super) fn controls(shell: &mut Session, dir: &Path, p: usize) -> TestResult<String> {
    use FilesCmd as F;
    let mut report = String::new();
    shell.host.state.page(Page::Display);
    shell.views[p].render = true;
    shell.pump()?;
    shell.pump()?;
    let hwnd = shell.views[p].hwnd;
    for (n, dest) in [1.4f32, 0.8, 1.0].into_iter().enumerate() {
        let slide = Slide::Scale;
        let v = &shell.views[p];
        let track = v
            .hits()
            .iter()
            .find(|h| h.act == Act::Slide(slide))
            .ok_or("no slide in visible region")?
            .rect;
        let scale = v.scale;
        let pos = |t: f32| POINT {
            x: ((track.x + t * track.w) * scale).round() as i32,
            y: (track.cy() * scale).round() as i32,
        };
        let initial = shell.host.state.pref.scale;
        let layout = shell
            .views
            .iter()
            .map(|v| (v.rc, v.scale))
            .collect::<Vec<_>>();
        let point = pos((dest - 0.8) / 0.7);
        shell.handle(hwnd, Event::Down(pos(0.2), false, false))?;
        let first = shell.redraws;
        for j in 0..12 {
            shell.handle(hwnd, Event::Motion(pos((1. + j as f32) / 14.)))?;
            shell.pump()?;
            ensure(
                shell.host.state.pref.scale == initial
                    && shell
                        .views
                        .iter()
                        .map(|v| (v.rc, v.scale))
                        .eq(layout.iter().copied()),
                "scale changed before release",
            )?;
        }
        let redraws = shell.redraws - first;
        ensure(
            shell
                .host
                .state
                .slider_preview(slide, Some(Settings))
                .is_some(),
            "no preview",
        )?;
        if n == 0 {
            shell.save_view(p, &dir.join("scale-preview.png"))?;
            shell.handle(hwnd, Event::Cancel)?;
            shell.pump()?;
            ensure(
                shell
                    .host
                    .state
                    .slider_preview(slide, Some(Settings))
                    .is_none()
                    && shell.host.state.pref.scale == initial,
                "capture cancellation",
            )?;
            shell.handle(hwnd, Event::Down(pos(0.2), false, false))?;
        }
        let at = Instant::now();
        shell.handle(hwnd, Event::Up(point))?;
        shell.pump()?;
        let cost = at.elapsed().as_secs_f64() * 1000.;
        ensure(
            shell.host.state.pref.scale == dest,
            "release did not commit scale",
        )?;
        for v in &shell.views {
            let d = shell.screens[v.display];
            ensure(v.scale == d.scale(&shell.host.state), "stale monitor scale")?;
            if v.role.client().is_some() {
                ensure(
                    v.rc.left >= d.rect.left
                        && v.rc.top >= d.rect.top
                        && v.rc.right <= d.rect.right + 1
                        && v.rc.bottom <= d.rect.bottom + 1,
                    "client escaped display",
                )?;
            }
        }
        report += &format!(
            "PASS {:.0}% scale applied on release in {cost:.1} ms, 12 drag updates, {redraws} surface paints, no resize during drag\n",
            dest * 100.
        );
        shell.pump()?;
    }
    // Use a private fake desktop to test the same menu and hit maps as the shell.
    let folder = std::path::absolute(dir)?.join(format!(
        "icons-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    ));
    std::fs::create_dir(&folder)?;
    let doc = folder.join("План.2026.txt");
    std::fs::write(&doc, b"untouched")?;
    std::fs::create_dir(folder.join("Проект.1"))?;
    let desk = shell.test_view(Desktop, 0)?;
    let previous = std::mem::replace(&mut shell.host.state.folders[1], folder.clone());
    shell.host.state.pref.show_desktop = true;
    shell.host.state.read(Apps, folder, false);
    wait_desktop(shell)?;
    let visible = |v: &View| {
        v.hits()
            .iter()
            .filter(|h| matches!(h.act, Act::File(F::Desk(_))))
            .count()
    };
    ensure(
        visible(&shell.views[desk]) == 2
            && shell.host.state.desktop.entries[1].desktop_label() == "План.2026",
        "desktop captions",
    )?;
    let icon = shell.views[desk]
        .hits()
        .iter()
        .find(|h| h.act == Act::File(F::Desk(1)))
        .ok_or("desktop drag source")?
        .rect
        .mid();
    let hwnd = shell.views[desk].hwnd;
    let scale = shell.views[desk].scale;
    let source = POINT {
        x: (icon.x * scale).round() as i32,
        y: (icon.y * scale).round() as i32,
    };
    let end = POINT {
        x: width(shell.screens[0].rect) / 2 + 137,
        y: height(shell.screens[0].rect) / 2 + 74,
    };
    shell.handle(hwnd, Event::Down(source, false, false))?;
    shell.handle(hwnd, Event::Motion(end))?;
    shell.pump()?;
    ensure(
        shell.host.state.layout.dragging.is_some(),
        "desktop drag preview",
    )?;
    shell.handle(hwnd, Event::Up(end))?;
    shell.pump()?;
    ensure(
        shell.host.state.pref.desktop_positions.contains_key(&doc)
            && std::fs::read(&doc)? == b"untouched",
        "desktop drag persistence",
    )?;
    report += "PASS desktop drag and original file preserved\n";
    context_item(
        shell,
        desk,
        Act::File(F::Desk(1)),
        Act::File(F::HideDesktopItems),
    )?;
    ensure(
        visible(&shell.views[desk]) == 1
            && shell.host.state.pref.hidden_desktop_items.contains(&doc),
        "individual hide did not repaint",
    )?;
    shell.host.state.page(Page::Dock);
    shell.views[p].render = true;
    shell.pump()?;
    shell.save_view(p, &dir.join("dock-settings.png"))?;
    shell.host.state.set_offset(Scroll::Prefs, 100000.);
    shell.views[p].render = true;
    shell.pump()?;
    shell.pump()?;
    shell.save_view(p, &dir.join("hidden-items.png"))?;
    shell.click(p, Act::File(F::RestoreDesktopItems(Some(0))))?;
    wait_desktop(shell)?;
    ensure(
        visible(&shell.views[desk]) == 2,
        "single restore in settings",
    )?;
    context_item(shell, desk, Act::Desktop, Act::Toggle(Toggle::Desktop))?;
    ensure(
        visible(&shell.views[desk]) == 0,
        "hidden hit targets remain",
    )?;
    context_item(shell, desk, Act::Desktop, Act::Toggle(Toggle::Desktop))?;
    wait_desktop(shell)?;
    ensure(visible(&shell.views[desk]) == 2, "show desktop items")?;
    context_item(
        shell,
        desk,
        Act::File(F::Desk(0)),
        Act::File(F::HideDesktopItems),
    )?;
    context_item(
        shell,
        desk,
        Act::Desktop,
        Act::File(F::RestoreDesktopItems(None)),
    )?;
    wait_desktop(shell)?;
    ensure(
        visible(&shell.views[desk]) == 2 && std::fs::read(&doc)? == b"untouched",
        "hidden files were affected",
    )?;
    shell.host.state.folders[1] = previous;
    report +=
        "PASS desktop menu, hide one/all, restore in settings and menu, real file unchanged\n";
    Ok(report)
}
