//! Opt-in compositor tests. Only touches windows from our separate fixture process.
use super::*;
pub(in crate::host::session::motion::native) fn check_composition(
    owner: HWND,
    h: HWND,
    b: RECT,
    sample: impl Fn() -> Result<[u32; 3]>,
    ink: u32,
    paper: u32,
) -> Result<()> {
    let mut s = crate::showcase::fixture();
    s.pref.plugins[2] = true;
    s.init_plugins();
    let distance = |a: u32, b: u32| {
        (0..3)
            .map(|i| a.to_le_bytes()[i].abs_diff(b.to_le_bytes()[i]))
            .max()
            .unwrap()
    };
    for style in [MotionStyle::Fade, MotionStyle::Dust, MotionStyle::Glide] {
        s.pref.window_motion = style;
        let start = Instant::now();
        let mut fx = Live::new(
            owner,
            &s,
            h,
            b,
            Fold,
            pt((b.left + 100) as f32, (b.bottom + 85) as f32),
        )?;
        unsafe {
            SetWindowPos(
                fx.target.0,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW,
            )?;
        }
        eprintln!("DWM frame {style:?} setup={:?}", start.elapsed());
        let first = sample()?;
        fx.paint(&s, 0.5)?;
        let mid = sample()?;
        fx.paint(&s, 1.)?;
        let last = sample()?;
        if style == MotionStyle::Dust {
            let mut times = Vec::new();
            for i in (1..=75).rev() {
                let now = Instant::now();
                fx.paint(&s, i as f32 / 75.)?;
                times.push(now.elapsed().as_micros());
            }
            times.sort_unstable();
            eprintln!(
                "Live dust {} tiles, frame CPU: p50={} us p95={} us worst={} us",
                fx.tiles.len(),
                times[37],
                times[71],
                times[74]
            );
        }
        drop(fx);
        let original = sample()?;
        eprintln!("{style:?}: {first:06X?} -> {mid:06X?} -> {last:06X?} -> {original:06X?}");
        assert!(distance(first[0], ink) < 9 && distance(first[1], ink) < 9);
        assert!(distance(last[0], paper) < 9 && distance(last[1], paper) < 9);
        assert!(distance(original[0], ink) < 9 && distance(original[1], ink) < 9);
        if style == MotionStyle::Fade {
            assert!(distance(mid[0], ink) > 15 && distance(mid[0], paper) > 15);
            assert!(distance(mid[2], paper) < 9);
        }
    }
    unsafe {
        let _ = ShowWindowAsync(h, SW_SHOWMINNOACTIVE);
        let _ = sample()?;
        assert!(IsIconic(h).as_bool());
        s.pref.window_motion = MotionStyle::Fade;
        let minimized = Live::new(owner, &s, h, b, Fold, Point::default())?;
        SetWindowPos(
            minimized.target.0,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )?;
        let pixels = sample()?;
        drop(minimized);
        let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
        let _ = sample()?;
        eprintln!("Minimized source: {pixels:06X?}");
        assert!(distance(pixels[0], ink) < 9);
    }
    Ok(())
}

pub(in crate::host::session::motion::native) fn dock(owner: HWND, h: HWND, b: RECT) -> TestResult {
    let mut s = crate::showcase::fixture();
    s.shell = true;
    s.demo = false;
    s.pref.plugins[2] = true;
    s.pref.motion = true;
    s.pref.use_animations = true;
    s.pref.animate_apps = true;
    s.init_plugins();
    assert!(s.transitions());
    let screens = [Display {
        rect: at(0, 0, 1920, 1080),
        primary: true,
        dpi: 96,
    }];
    let original = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
    assert!(supported(h, b, &screens, false));
    let mut ext = External::default();
    let mut task = platform::tasks()
        .into_iter()
        .find(|t| t.hwnd == h.0 as isize)
        .ok_or("no diagnostic task")?;
    let icon = Act::Dock(Icon::Task(task.hwnd));
    let restore = |_: &Task| unsafe {
        // Exercise the real restore, leaving keyboard focus on the user's window.
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        !IsIconic(h).as_bool()
    };
    let wait_iconic = || -> TestResult {
        let start = Instant::now();
        while !unsafe { IsIconic(h) }.as_bool() {
            if start.elapsed() > Duration::from_millis(240) {
                return Err("minimize timed out".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    };
    for style in [MotionStyle::Glide, MotionStyle::Fade, MotionStyle::Dust] {
        s.pref.window_motion = style;
        task.minimized = false;
        s.tasks = vec![task.clone()];
        s.external = Some(task.hwnd);
        s.effects.clear();
        s.dispatch(icon, Rect::default());
        let Some(crate::model::Effect::Manage(target, cmd)) = s.effects.pop() else {
            panic!("Dock didn't dispatch a window action")
        };
        assert_eq!(cmd, WindowCommand::Minimize);
        assert!(ext.exit(owner, &s, &screens, &[], &target, cmd));
        wait_iconic()?;
        let _ = unsafe { DwmFlush() };
        ext.tick(owner, &s, &screens, &[], true);
        assert!(ext.active.as_ref().is_some_and(|x| x.kind == Fold));
        s.external = None;
        task.minimized = true;
        s.tasks = vec![task.clone()];
        s.dispatch(icon, Rect::default());
        let Some(crate::model::Effect::Focus(target)) = s.effects.pop() else {
            panic!("Dock didn't issue restore")
        };
        assert!(ext.focus(Some(owner), &s, &screens, &[], &target, restore));
        assert!(!unsafe { IsIconic(h) }.as_bool());
        assert!(ext.active.as_ref().is_some_and(|x| x.kind == Restore));
        ext.reset();
        assert_eq!(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }, original);
        assert_eq!(rect_of(h), Some(b));
        eprintln!("DWM frame {style:?} native Dock click + early restore PASS");
    }
    // A WinEvent supplied by the system can arrive before or after IsIconic.
    notice(h, EVENT_SYSTEM_MINIMIZESTART);
    let _ = unsafe { ShowWindowAsync(h, SW_SHOWMINNOACTIVE) };
    wait_iconic()?;
    ext.tick(owner, &s, &screens, &[], true);
    assert!(ext.active.as_ref().is_some_and(|fx| fx.kind == Fold));
    ext.reset();
    assert!(restore(&task));
    assert_eq!(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }, original);
    notice(h, EVENT_OBJECT_SHOW);
    ext.collect(Instant::now());
    assert_eq!(ext.pending.len(), 1);
    notice(h, EVENT_SYSTEM_MINIMIZEEND);
    ext.collect(Instant::now());
    assert!(ext.pending.len() == 1 && ext.pending[0].kind == Restore);
    ext.collect(Instant::now() + Duration::from_secs(1));
    assert!(ext.pending.is_empty());
    s.pref.animate_apps = false;
    assert!(!ext.exit(owner, &s, &screens, &[], &task, WindowCommand::Minimize));
    assert!(!unsafe { IsIconic(h) }.as_bool());
    Ok(())
}
