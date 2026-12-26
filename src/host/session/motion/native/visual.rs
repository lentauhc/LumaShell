//! Opt-in composition check on a tiny, non-activating test pattern and
//! opaque backing. Only read individual colors inside that pattern. This
//! module and its sampling code are never part of the shipped shell.
use super::*;
use std::{os::windows::process::CommandExt, process::Command};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::D2D1_COLOR_F, D2D1CreateDevice, ID2D1DeviceContext},
        Direct3D::D3D_DRIVER_TYPE_HARDWARE,
        Direct3D11::*,
        DirectComposition::*,
        Dxgi::{
            Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM},
            IDXGIDevice,
        },
    },
    core::Interface,
};
struct Gpu {
    _target: IDCompositionTarget,
    device: IDCompositionDesktopDevice,
    surface: IDCompositionSurface,
    color: u32,
}
impl Gpu {
    fn new(h: HWND, b: RECT) -> Result<Self> {
        unsafe {
            let mut device = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let dxgi: IDXGIDevice = device.unwrap().cast()?;
            let d2d = D2D1CreateDevice(&dxgi, None)?;
            let device: IDCompositionDesktopDevice = DCompositionCreateDevice2(&d2d)?;
            let target = device.CreateTargetForHwnd(h, true)?;
            let root = device.CreateVisual()?;
            let surface = device.CreateSurface(
                width(b) as u32,
                height(b) as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            root.SetContent(&surface)?;
            target.SetRoot(&root)?;
            let mut gpu = Self {
                _target: target,
                device,
                surface,
                color: 0,
            };
            gpu.draw(INK)?;
            Ok(gpu)
        }
    }
    fn draw(&mut self, color: u32) -> Result<()> {
        if self.color != color {
            unsafe {
                let mut offset = POINT::default();
                let dc: ID2D1DeviceContext = self.surface.BeginDraw(None, &mut offset)?;
                let [r, g, b, _] = color.to_le_bytes();
                dc.Clear(Some(&D2D1_COLOR_F {
                    r: r as f32 / 255.,
                    g: g as f32 / 255.,
                    b: b as f32 / 255.,
                    a: 1.,
                }));
                self.surface.EndDraw()?;
                self.device.Commit()?;
                self.color = color;
            }
        }
        Ok(())
    }
}
fn mode(which: &str) -> bool {
    std::env::var("LUMA_TEST_VIEW").as_deref() == Ok(which)
}
const CLASS_NAME: PCWSTR = w!("Luma.Drag.Diagnostic.1");
const INK: u32 = 0xb08050;
const NEXT: u32 = 0x77a79b;
const PAPER: u32 = 0x393235;
const COLOR_CHANGE: u32 = WM_APP + 18;
const STOP: u32 = WM_APP + 19;
fn messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}
unsafe extern "system" fn paint(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            COLOR_CHANGE => {
                SetWindowLongPtrW(h, GWLP_USERDATA, wp.0 as isize);
                let _ = InvalidateRect(Some(h), None, false);
                let _ = UpdateWindow(h);
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let color = GetWindowLongPtrW(h, GWLP_USERDATA) as u32;
                let brush = CreateSolidBrush(COLORREF(color));
                FillRect(dc, &ps.rcPaint, brush);
                let _ = DeleteObject(brush.into());
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            STOP => {
                let _ = ShowWindow(h, SW_HIDE);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}
fn pattern(title: &str, b: RECT, ink: u32) -> Result<Target> {
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None)?.into();
        let cls = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as _,
            lpfnWndProc: Some(paint),
            lpszClassName: CLASS_NAME,
            hInstance: inst,
            ..Default::default()
        };
        if RegisterClassExW(&cls) == 0 {
            return Err(Error::from_thread());
        }
        let window = Target(CreateWindowExW(
            WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | if ink == INK && mode("gpu") {
                    WS_EX_NOREDIRECTIONBITMAP
                } else {
                    WINDOW_EX_STYLE(0)
                },
            CLASS_NAME,
            &HSTRING::from(title),
            if ink == INK && mode("framed") {
                WS_OVERLAPPEDWINDOW
            } else {
                WS_POPUP
            },
            b.left,
            b.top,
            width(b),
            height(b),
            None,
            None,
            Some(inst),
            None,
        )?);
        SetWindowLongPtrW(window.0, GWLP_USERDATA, ink as isize);
        SetWindowPos(
            window.0,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
        )?;
        let _ = UpdateWindow(window.0);
        Ok(window)
    }
}
fn sample(x: i32, y: i32) -> Result<u32> {
    let mut pixel = Dib::new(1, 1)?;
    unsafe {
        let screen = GetDC(None);
        let result = BitBlt(
            pixel.test_dc(),
            0,
            0,
            1,
            1,
            Some(screen),
            x,
            y,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(None, screen);
        result?;
        let _ = GdiFlush();
    }
    let p = pixel.pixels();
    Ok(u32::from_le_bytes([p[2], p[1], p[0], 0]))
}
fn close_to(v: u32, w: u32) -> bool {
    (0..3).all(|i| v.to_le_bytes()[i].abs_diff(w.to_le_bytes()[i]) < 9)
}
fn settle() {
    messages();
    unsafe {
        let _ = DwmFlush();
        let _ = DwmFlush();
    }
    std::thread::sleep(Duration::from_millis(30));
    messages();
}
#[test]
#[ignore = "brief non-activating diagnostic color patch, only for interactive Windows"]
fn native_composition_pixels() -> TestResult {
    TESTING.set(true);
    let _apt = platform::Apartment::new()?;
    let b = at(72, 98, 176, 136);
    if let Ok(title) = std::env::var("LUMA_COLOR_TEST") {
        let src = pattern(&title, b, INK)?;
        let mut gpu = mode("gpu").then(|| Gpu::new(src.0, b)).transpose()?;
        unsafe {
            SetPropW(src.0, w!("Luma.Test.Ready"), Some(HANDLE(1usize as _)))?;
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4)
            && unsafe { IsWindowVisible(src.0) }.as_bool()
        {
            messages();
            if let Some(gpu) = &mut gpu {
                gpu.draw(unsafe { GetWindowLongPtrW(src.0, GWLP_USERDATA) } as u32)?;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        return Ok(());
    }
    let ctrl = Target(controller(true)?);
    let plugins = plugins::Plugins::for_jelly().ok_or("missing pinned plugin")?;
    let env = Drag {
        controller: ctrl.0,
        plugins: &plugins,
        strength: 2,
        screens: &[],
    };
    let paper = pattern(
        "Luma.Test.Backdrop",
        at(b.left - 36, b.top - 6, width(b) + 72, height(b) + 12),
        PAPER,
    )?;
    let title = format!("Luma.Color.{}", std::process::id());
    let mut child = Command::new(std::env::current_exe()?)
        .args(["native_composition_pixels", "--ignored", "--nocapture"])
        .creation_flags(0x08000000)
        .env("LUMA_COLOR_TEST", &title)
        .spawn()?;
    let start = Instant::now();
    let h = loop {
        messages();
        if let Ok(h) = unsafe { FindWindowW(CLASS_NAME, &HSTRING::from(title.as_str())) }
            && rescue::pid_of(h) == child.id()
            && unsafe { IsWindowVisible(h) }.as_bool()
            && !unsafe { GetPropW(h, w!("Luma.Test.Ready")) }.is_invalid()
        {
            break h;
        }
        if child.try_wait()?.is_some() {
            return Err("fixture failed".into());
        }
        if start.elapsed() > Duration::from_secs(3) {
            return Err("child not ready".into());
        }
        std::thread::sleep(Duration::from_millis(3));
    };
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
    let result = (|| -> TestResult {
        settle();
        let colors = || -> Result<[u32; 4]> {
            Ok([
                sample(b.left + 32, b.top + 42)?,
                sample(b.left + 12, b.bottom - 12)?,
                sample(b.right + 12, b.bottom - 12)?,
                sample(b.left + 80, b.bottom - 12)?,
            ])
        };
        let original = colors()?;
        eprintln!("Colors before movement {original:06X?}");
        assert!(
            close_to(original[0], INK)
                && close_to(original[1], INK)
                && close_to(original[2], PAPER)
        );
        let before = at(b.left + 230, b.top, width(b), height(b));
        let mut m = Mirror::new(h, before, &env)?;
        eprintln!(
            "Window={b:?} frame={:?} src={:?} offset={:?}",
            rect_of(h),
            unsafe { DwmQueryThumbnailSourceSize(m.bands[0].handle) },
            m.offset
        );
        let now = Instant::now();
        assert!(m.update(b, true, &env, now)?);
        settle();
        eprintln!("Active source {:?}", unsafe {
            DwmQueryThumbnailSourceSize(m.bands[0].handle)
        });
        let dragged = colors()?;
        eprintln!("Colors during bend {dragged:06X?}");
        assert!(close_to(dragged[0], INK), "top should remain fixed");
        assert!(close_to(dragged[1], PAPER), "original corner still visible");
        assert!(
            close_to(dragged[2], INK) && close_to(dragged[3], INK),
            "live image missing"
        );
        unsafe {
            PostMessageW(Some(h), COLOR_CHANGE, WPARAM(NEXT as usize), LPARAM(0))?;
        }
        settle();
        let changed = colors()?;
        eprintln!("Updated live content {changed:06X?}");
        assert!(
            close_to(changed[1], PAPER) && close_to(changed[2], NEXT) && close_to(changed[3], NEXT)
        );
        // The client edges at rest must line up to within one pixel also
        // for WS_OVERLAPPEDWINDOW, whose invisible resize inset is 7 px
        // at 96 DPI. A second application of the inset crops the right edge.
        let parked = now + Duration::from_millis(750);
        assert!(m.update(b, true, &env, parked)? && m.resting);
        settle();
        let client = fullscreen::client_rect(h).ok_or("no client")?;
        for x in [client.left + 2, client.right - 3] {
            assert!(
                close_to(sample(x, client.bottom - 14)?, NEXT),
                "cropped live edge at x={x}"
            );
        }
        assert!(!m.update(b, false, &env, now + Duration::from_secs(1))?);
        drop(m);
        settle();
        let restored = colors()?;
        eprintln!("Colors after release {restored:06X?}");
        assert!(close_to(restored[1], NEXT) && close_to(restored[2], PAPER));
        assert_eq!(ex, unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) });
        assert_eq!(rect_of(h), Some(b));
        Ok(())
    })();
    unsafe {
        let _ = PostMessageW(Some(h), STOP, WPARAM(0), LPARAM(0));
    }
    assert!(child.wait()?.success());
    drop(paper);
    result
}
