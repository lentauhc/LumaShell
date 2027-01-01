//! Native view lifetimes, isolated hit maps and per-display coordinates.
//! D2D HWND targets for desktops and clients. Alpha bars use small top-down
//! DIBs, with a full-screen surface allocated only while a menu is open.
use super::*;
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA, SHAppBarMessage,
};
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Display {
    pub rect: RECT,
    pub dpi: u32,
    pub primary: bool,
}
pub(super) fn width(r: RECT) -> i32 {
    r.right - r.left
}
pub(super) fn height(r: RECT) -> i32 {
    r.bottom - r.top
}
pub(super) fn at(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
pub(super) fn rect_of(h: HWND) -> Option<RECT> {
    let mut rc = RECT::default();
    unsafe {
        GetWindowRect(h, &mut rc).ok()?;
    }
    Some(rc)
}
pub(super) fn pointer() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}
pub(super) fn display_for(displays: &[Display], p: POINT) -> usize {
    displays
        .iter()
        .position(|d| {
            p.x >= d.rect.left && p.x < d.rect.right && p.y >= d.rect.top && p.y < d.rect.bottom
        })
        .unwrap_or(0)
}
impl Display {
    pub fn scale(self, s: &State) -> f32 {
        self.scale_at(s.pref.scale)
    }
    fn scale_at(self, zoom: f32) -> f32 {
        let cap = (width(self.rect) as f32 / 812.)
            .min(height(self.rect) as f32 / 612.)
            .max(0.35);
        (self.dpi as f32 / 96. * zoom).min(cap)
    }
    pub fn apply(self, s: &mut State) {
        s.dpi = self.dpi as f32 / 96.;
        s.scale = self.scale(s);
        s.screen = r(
            0.,
            0.,
            width(self.rect) as f32 / s.scale,
            height(self.rect) as f32 / s.scale,
        );
        s.display_size = s.screen;
    }
    pub fn local(self, x: i32, y: i32, scale: f32) -> Point {
        pt(
            (x - self.rect.left) as f32 / scale,
            (y - self.rect.top) as f32 / scale,
        )
    }
    pub fn logical(self, rc: RECT, scale: f32) -> Rect {
        let pos = self.local(rc.left, rc.top, scale);
        r(
            pos.x,
            pos.y,
            width(rc) as f32 / scale,
            height(rc) as f32 / scale,
        )
    }
    pub fn device(self, b: Rect, scale: f32) -> RECT {
        at(
            self.rect.left + (b.x * scale).round() as i32,
            self.rect.top + (b.y * scale).round() as i32,
            (b.w * scale).round() as i32,
            (b.h * scale).round() as i32,
        )
    }
}
unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(h, &mut info).as_bool()
            && width(info.rcMonitor) > 0
            && height(info.rcMonitor) > 0
        {
            let (mut dpi, mut y) = (96, 96);
            let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
            let displays = &mut *(data.0 as *mut Vec<Display>);
            if !displays.iter().any(|d| d.rect == info.rcMonitor) {
                displays.push(Display {
                    rect: info.rcMonitor,
                    dpi: dpi.clamp(60, 768),
                    primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                });
            }
        }
        true.into()
    }
}
pub(super) fn enumerate() -> TestResult<Vec<Display>> {
    let mut list: Vec<Display> = vec![];
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM((&mut list as *mut _) as isize),
        )
        .ok()?;
    }
    list.sort_by_key(|d| (!d.primary, d.rect.left, d.rect.top));
    if list.is_empty() {
        return Err("Нет активного экрана".into());
    }
    Ok(list)
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub(super) enum Role {
    Desktop,
    Top,
    Dock,
    Overlay,
    Client(App),
    Notice,
    Island,
    Firefly,
    Update,
}
use Role::*;
impl Role {
    pub fn bar(self) -> bool {
        matches!(self, Top | Dock)
    }
    pub fn client(self) -> Option<App> {
        if let Client(a) = self { Some(a) } else { None }
    }
    pub fn bounds(self, d: Display, s: &State) -> RECT {
        let scale = d.scale(s);
        let pill = &s.addons.island;
        if self == Island && !pill.moving && pill.size.y <= 30. {
            // During playback the meters redraw repeatedly. Upload only the
            // collapsed pill, with room for the lower position on narrow
            // screens. Keep the full surface fixed throughout the animation.
            let w = (((pill.size.x + 8.) * scale).ceil() as i32).min(width(d.rect));
            let h = ((74. * scale).ceil() as i32).min(height(d.rect));
            return at(d.rect.left + (width(d.rect) - w) / 2, d.rect.top, w, h);
        }
        self.bounds_at(d, s, scale)
    }
    fn backing(self, d: Display, s: &State) -> RECT {
        self.bounds_at(d, s, d.scale_at(1.5))
    }
    fn bounds_at(self, d: Display, s: &State, scale: f32) -> RECT {
        let r = d.rect;
        let (x, y, w, h) = (r.left, r.top, width(r), height(r));
        // Keep enough room for a magnified bouncing icon and its tooltip.
        let zoom = if s.pref.enlarge { s.pref.zoom } else { 1. };
        let tip = if s.pref.side == 0 { 49. } else { 375. };
        let edge = ((s.pref.dock_size * (zoom + 0.73) + tip + s.pref.style.margin - 5.) * scale)
            .ceil() as i32;
        match self {
            Top => at(x, y, w, (36. * scale).ceil() as i32),
            Dock => match s.pref.side {
                1 => at(x, y, edge.min(w), h),
                2 => at(r.right - edge.min(w), y, edge.min(w), h),
                _ => at(x, r.bottom - edge.min(h), w, edge.min(h)),
            },
            Update => {
                // Use the free corner next to the Dock when it fits, including
                // the extra space occupied during icon magnification.
                let span = w as f32 / scale;
                let count = s.dock_items.len() as f32;
                let size = s.dock_icon_size(span, count);
                let dock_width = size * (s.pref.style.dock_units(count) + (zoom - 1.) * 3.35);
                let left = if s.pref.side == 1 {
                    s.pref.dock_size * 1.75 + 9. + s.pref.style.margin
                } else {
                    10.
                };
                let bottom = if s.pref.side == 0 && s.pref.style.dock_start(span, dock_width) < 144.
                {
                    size * (1.0 + zoom).max(1.75) + 9. + s.pref.style.margin
                } else {
                    12.
                };
                let bw = (126. * scale).ceil() as i32;
                let bh = (44. * scale).ceil() as i32;
                at(
                    x + (left * scale) as i32,
                    r.bottom - bh - (bottom * scale) as i32,
                    bw,
                    bh,
                )
            }
            Island => {
                let bw = ((406. * scale).ceil() as i32).min(w);
                at(
                    x + (w - bw) / 2,
                    y,
                    bw,
                    ((310. * scale).ceil() as i32).min(h),
                )
            }
            Firefly => {
                let (sx, sy, sw, sh) = s.addons.sprite_bounds(w, h, scale);
                at(x + sx, y + sy, sw, sh)
            }
            Notice => {
                let nw = ((392. * scale).ceil() as i32).min(w);
                at(r.right - nw, y, nw, ((154. * scale).ceil() as i32).min(h))
            }
            Client(app) => s.win(app).map(|win| d.device(win.b, scale)).unwrap_or(r),
            _ => r,
        }
    }
}
pub(super) struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    prior: HGDIOBJ,
    ptr: *mut u8,
    caret: Vec<(usize, [u8; 4])>,
    ink: [u8; 4],
    w: i32,
    h: i32,
}
impl Dib {
    #[cfg(test)]
    pub(super) fn test_dc(&self) -> HDC {
        self.dc
    }
    pub(super) fn new(w: i32, h: i32) -> Result<Self> {
        if w <= 0 || h <= 0 || w as i64 * h as i64 > 100_000_000 {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_thread());
            }
            let mut ptr = std::ptr::null_mut();
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut ptr, None, 0)
            {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let prior = SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                prior,
                ptr: ptr.cast(),
                caret: Vec::new(),
                ink: [0; 4],
                w,
                h,
            })
        }
    }
    pub(super) fn size(&self) -> (u32, u32) {
        (self.w as u32, self.h as u32)
    }
    pub(super) fn pixels(&mut self) -> &mut [u8] {
        // The selected top-down DIB owns four bytes per pixel for its lifetime.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.w as usize * self.h as usize * 4) }
    }
    pub(super) fn paint(&mut self, h: HWND, c: &Canvas, rc: RECT) -> Result<()> {
        let stride = self.w;
        c.copy_region(self.pixels(), width(rc), height(rc), stride)?;
        self.caret.clear();
        if let Some((b, tint, on)) = c.search_caret.get() {
            let [blue, green, red, _] = tint.0.to_le_bytes();
            self.ink = [blue, green, red, 255];
            let x = b.x.round() as usize;
            let y = b.y.round() as usize;
            let right = x
                .saturating_add(b.w.round().max(1.) as usize)
                .min(width(rc) as usize);
            let bottom = y
                .saturating_add(b.h.round() as usize)
                .min(height(rc) as usize);
            for row in y..bottom {
                for col in x..right {
                    let offset = (row * stride as usize + col) * 4;
                    let pixel = self.pixels()[offset..offset + 4].try_into().unwrap();
                    self.caret.push((offset, pixel));
                }
            }
            self.blink(on);
        }
        self.present(h, rc)
    }
    // Patch the few pixels under the insertion bar. The scene, wallpaper
    // and icon textures stay in place while the user pauses between keys.
    fn blink(&mut self, on: bool) {
        for i in 0..self.caret.len() {
            let (offset, bg) = self.caret[i];
            let pixel = if on { self.ink } else { bg };
            self.pixels()[offset..offset + 4].copy_from_slice(&pixel);
        }
    }
    pub(super) fn present(&self, h: HWND, rc: RECT) -> Result<()> {
        self.present_alpha(h, rc, 255)
    }
    pub(super) fn present_alpha(&self, h: HWND, rc: RECT, opacity: u8) -> Result<()> {
        if width(rc) > self.w || height(rc) > self.h {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let alpha = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: opacity,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            UpdateLayeredWindow(
                h,
                None,
                Some(&POINT {
                    x: rc.left,
                    y: rc.top,
                }),
                Some(&SIZE {
                    cx: width(rc),
                    cy: height(rc),
                }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&alpha),
                ULW_ALPHA,
            )
        }
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.dc, self.prior);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
#[derive(Default)]
struct Map {
    hits: Vec<Hit>,
    areas: Vec<Area>,
    draw: Rect,
}
struct Motion {
    amount: f32,
    visible: f32,
    hover: f32,
    tick: Instant,
    area: Rect,
    items: Vec<(Icon, Rect)>,
}
impl Motion {
    fn init(s: &State) -> Self {
        Self {
            amount: 0.,
            visible: if s.pref.hide { 0. } else { 1. },
            hover: 0.,
            tick: Instant::now(),
            area: Rect::default(),
            items: vec![],
        }
    }
    fn load(&self, s: &mut State) {
        s.dock_amount = self.amount;
        s.dock_visible = self.visible;
        s.dock_hover = self.hover;
        s.tick = self.tick;
        s.dock_area = self.area;
        s.dock_items.clone_from(&self.items);
    }
    fn save(&mut self, s: &State) {
        self.amount = s.dock_amount;
        self.visible = s.dock_visible;
        self.hover = s.dock_hover;
        self.tick = s.tick;
        self.area = s.dock_area;
        self.items.clone_from(&s.dock_items);
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Backdrop {
    #[default]
    Opaque,
    Clear,
    Frosted(bool),
}

impl Backdrop {
    pub(super) fn for_client(s: &State) -> Self {
        if !s.pref.style.glass_windows || s.glass().is_none() {
            Self::Opaque
        } else if s.pref.style.finish == 1 {
            Self::Frosted(s.dark())
        } else {
            Self::Clear
        }
    }

    fn apply(self, hwnd: HWND, old: Self) -> bool {
        // DWM composites the actual windows below us. No screenshots, window
        // enumeration or polling, even if the background is playing video.
        unsafe {
            if matches!(old, Self::Frosted(_)) || matches!(self, Self::Frosted(_)) {
                let acrylic = matches!(self, Self::Frosted(_));
                let dark = BOOL::from(matches!(self, Self::Frosted(true)));
                let kind = if acrylic {
                    DWMSBT_TRANSIENTWINDOW
                } else {
                    DWMSBT_NONE
                };
                // On older systems the optional acrylic is unavailable;
                // premultiplied transparency still works.
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&dark as *const BOOL).cast(),
                    size_of::<BOOL>() as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    (&kind as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
                    size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
                );
            }
            if self == Self::Opaque {
                let _ = DwmEnableBlurBehindWindow(
                    hwnd,
                    &DWM_BLURBEHIND {
                        dwFlags: DWM_BB_ENABLE,
                        ..Default::default()
                    },
                );
                return false;
            }
            // Put the legacy blur region outside the client. This enables
            // per-pixel alpha without applying a wash to the whole rectangle.
            let region = CreateRectRgn(0, 0, -1, -1);
            if region.is_invalid() {
                return false;
            }
            let result = DwmEnableBlurBehindWindow(
                hwnd,
                &DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                    fEnable: BOOL(1),
                    hRgnBlur: region,
                    ..Default::default()
                },
            );
            let _ = DeleteObject(region.into());
            result.is_ok()
        }
    }
}

pub(super) struct View {
    pub hwnd: HWND,
    pub role: Role,
    pub display: usize,
    pub rc: RECT,
    pub scale: f32,
    pub pointer: Point,
    pub hover: Act,
    pub render: bool,
    pub moving: bool,
    pub visible: bool,
    pub minimized: bool,
    pub canvas: Canvas,
    backdrop: Backdrop,
    suppress_native_motion: bool,
    pub(super) art: Art,
    dib: Option<Dib>,
    map: Map,
    motion: Motion,
    registered: bool,
    claim: Option<(u32, RECT)>,
    sent: Option<(u32, RECT)>,
}
impl Drop for View {
    fn drop(&mut self) {
        self.release();
        MIN_SIZE.with_borrow_mut(|v| v.retain(|(h, _)| *h != self.hwnd));
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
impl View {
    pub fn create(
        role: Role,
        index: usize,
        d: Display,
        s: &State,
        art: &Art,
        cache: &mut crate::paint::LauncherDevice,
    ) -> Result<Self> {
        if role == Overlay
            && s.panel == Panel::Launchpad
            && std::env::var_os("LUMA_SOFTWARE_LAUNCHER").is_none()
            && let Ok(v) = Self::create_backend(role, index, d, s, art, Some(cache))
        {
            return Ok(v);
        }
        Self::create_backend(role, index, d, s, art, None)
    }
    fn create_backend(
        role: Role,
        index: usize,
        d: Display,
        s: &State,
        art: &Art,
        compose: Option<&mut crate::paint::LauncherDevice>,
    ) -> Result<Self> {
        let rc = role.bounds(d, s);
        let (w, h) = (width(rc).max(1), height(rc).max(1));
        let (class, title, ex, style) = match role {
            Desktop => (
                WALL_CLASS,
                "Luma Desktop",
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                WS_POPUP,
            ),
            Client(a) => (
                CLIENT_CLASS,
                a.title(s.en()),
                WS_EX_APPWINDOW,
                WS_POPUP
                    | WS_SYSMENU
                    | WS_MINIMIZEBOX
                    | if a.fixed() {
                        WINDOW_STYLE(0)
                    } else {
                        WS_THICKFRAME | WS_MAXIMIZEBOX
                    },
            ),
            Overlay => (
                PANEL_CLASS,
                "Luma Launcher",
                WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | if compose.is_some() {
                        WS_EX_NOREDIRECTIONBITMAP
                    } else {
                        WS_EX_LAYERED
                    },
                WS_POPUP,
            ),
            Firefly => (
                PANEL_CLASS,
                "Luma Firefly",
                WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                WS_POPUP,
            ),
            _ => (
                PANEL_CLASS,
                match role {
                    Island => "Luma Island",
                    Top => "Luma Menu",
                    Dock => "Luma Dock",
                    Update => "Luma Update",
                    _ => "Luma Notification",
                },
                WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                WS_POPUP,
            ),
        };
        let hwnd = unsafe {
            CreateWindowExW(
                ex,
                class,
                &HSTRING::from(title),
                style,
                rc.left,
                rc.top,
                w,
                h,
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        };
        let setup = (|| -> Result<_> {
            let layer = ex.contains(WS_EX_LAYERED);

            let c = if let Some(device) = compose {
                Canvas::launcher(device, hwnd, w as u32, h as u32)?
            } else if layer {
                Canvas::new(None, w as u32, h as u32)?
            } else if role.client().is_some() {
                Canvas::client(hwnd, w as u32, h as u32)?
            } else {
                Canvas::shell(hwnd, w as u32, h as u32)?
            };
            let gpu = Self::art_for(role, art, &c)?;
            let dib = if layer { Some(Dib::new(w, h)?) } else { None };
            Ok((c, gpu, dib))
        })();
        let (canvas, art, dib) = match setup {
            Ok(a) => a,
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(e);
            }
        };
        let mut out = Self {
            hwnd,
            role,
            display: index,
            rc,
            scale: d.scale(s),
            pointer: pt(-999., -999.),
            hover: Act::None,
            render: true,
            moving: false,
            visible: false,
            minimized: false,
            canvas,
            backdrop: Backdrop::Opaque,
            suppress_native_motion: false,
            art,
            dib,
            map: Map::default(),
            motion: Motion::init(s),
            registered: false,
            claim: None,
            sent: None,
        };
        if matches!(role, Client(Finder | Settings) | Desktop) && !TESTING.get() {
            unsafe {
                windows::Win32::UI::Shell::DragAcceptFiles(hwnd, true);
            }
        }
        if role.bar() {
            out.set_transitions(true);
        }
        if let Client(a) = role {
            out.minimum(a);
            out.set_transitions(s.transitions());
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
                    4,
                );
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    rc.left,
                    rc.top,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
        }
        Ok(out)
    }
    pub(super) fn art_for(role: Role, art: &Art, c: &Canvas) -> Result<Art> {
        if matches!(role, Island | Firefly) {
            return art.panel_assets(c, false);
        }
        art.for_window(
            c,
            matches!(role, Desktop | Client(Settings | About)),
            role == Client(Settings),
        )
    }
    // A simultaneous Windows restore would expose an empty backing surface.
    // Track plugin changes on existing windows as well as newly created ones.
    pub(super) fn set_transitions(&mut self, enabled: bool) {
        if enabled == self.suppress_native_motion {
            return;
        }
        let disabled = BOOL::from(enabled);
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&disabled as *const BOOL).cast(),
                size_of::<BOOL>() as u32,
            );
        }
        self.suppress_native_motion = enabled;
    }
    fn minimum(&mut self, app: App) {
        let (w, h) = app.minimum();
        let p = POINT {
            x: (w * self.scale).ceil() as i32,
            y: (h * self.scale).ceil() as i32,
        };
        MIN_SIZE.with_borrow_mut(|v| {
            v.retain(|(h, _)| *h != self.hwnd);
            v.push((self.hwnd, p))
        });
    }
    pub fn set_scale(&mut self, scale: f32) {
        if self.scale != scale {
            self.scale = scale;
            if let Client(a) = self.role {
                self.minimum(a);
            }
            self.render = true;
        }
    }
    pub fn change_rect(&mut self, rc: RECT, d: Display, s: &State, art: &Art) -> Result<()> {
        let scale = d.scale(s);
        let (w, h) = (width(rc), height(rc));
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        self.set_scale(scale);
        if (width(self.rc), height(self.rc)) != (w, h) {
            if let Some(dib) = &self.dib {
                // Keep WIC targets, DirectWrite layouts and icon textures across
                // all interface scales. Rebuild only for a larger Dock or rotation.
                if dib.w < w || dib.h < h {
                    let cap = if self.role == Island {
                        self.role.bounds_at(d, s, scale)
                    } else {
                        self.role.backing(d, s)
                    };
                    let (cw, ch) = (width(cap).max(w), height(cap).max(h));
                    let c = Canvas::new(None, cw as u32, ch as u32)?;
                    self.art = Self::art_for(self.role, art, &c)?;
                    self.dib = Some(Dib::new(cw, ch)?);
                    self.canvas = c;
                }
            } else {
                self.canvas.resize(w as u32, h as u32)?;
            }
            self.render = true;
        }
        if rc != self.rc && self.dib.is_some() {
            self.render = true;
        }
        self.rc = rc;
        Ok(())
    }
    pub fn context(&mut self, s: &mut State, d: Display) {
        d.apply(s);
        s.layout.display = self.display;
        if self.role.client().is_some() {
            s.screen = r(
                0.,
                0.,
                width(self.rc) as f32 / self.scale,
                height(self.rc) as f32 / self.scale,
            );
        }
        s.pointer = self.pointer;
        s.hover = self.hover;
        if matches!(self.role, Dock | Overlay) {
            self.motion.load(s);
        }
        self.swap_map(s);
    }
    fn swap_map(&mut self, s: &mut State) {
        std::mem::swap(&mut self.map.hits, &mut s.hits);
        std::mem::swap(&mut self.map.areas, &mut s.areas);
        std::mem::swap(&mut self.map.draw, &mut s.draw_area);
    }
    pub fn finish(&mut self, s: &mut State) {
        self.pointer = s.pointer;
        self.hover = s.hover;
        if matches!(self.role, Dock | Overlay) {
            self.motion.save(s);
        }
        self.swap_map(s);
    }
    pub fn dock_context(&self, s: &mut State) {
        self.motion.load(s);
    }
    pub(super) fn dock_items(&self) -> &[(Icon, Rect)] {
        &self.motion.items
    }
    pub fn blink_search(&mut self, on: bool) -> bool {
        if let Some(dib) = &mut self.dib
            && !dib.caret.is_empty()
        {
            dib.blink(on);
            return dib.present(self.hwnd, self.rc).is_ok();
        }
        false
    }
    pub fn hits(&self) -> &[Hit] {
        &self.map.hits
    }
    pub fn scroll_limit(&self, zone: Scroll) -> f32 {
        self.map
            .areas
            .iter()
            .find(|a| a.zone == zone)
            .map_or(0., |a| a.max)
    }
    pub fn client_point(&self, p: POINT, d: Display) -> Point {
        if self.role.client().is_some() {
            pt(p.x as f32 / self.scale, p.y as f32 / self.scale)
        } else {
            d.local(p.x + self.rc.left, p.y + self.rc.top, self.scale)
        }
    }
    pub fn update_frame(&mut self, src: &Art, pixels: &crate::assets::Pixels) -> Result<()> {
        if self.art.outdated(src) {
            self.art = Self::art_for(self.role, src, &self.canvas)?;
        }
        self.art.update_frame(&self.canvas, pixels)?;
        self.render = true;
        Ok(())
    }
    pub fn paint(&mut self, s: &mut State, d: Display, src: &Art) -> Result<()> {
        if self.role.client().is_some() {
            let next = Backdrop::for_client(s);
            if self.backdrop != next {
                self.canvas.live_backdrop =
                    self.canvas.supports_alpha() && next.apply(self.hwnd, self.backdrop);
                self.backdrop = next;
            }
        }
        if self.art.outdated(src) {
            self.art = Self::art_for(self.role, src, &self.canvas)?;
        }
        self.context(s, d);
        if !self.visible && self.role == Overlay && s.panel == Panel::Launchpad {
            // Creating the popup must not consume any of the entrance animation.
            s.panel_since = Instant::now();
        }
        s.animating = false;
        if matches!(self.role, Dock | Overlay) {
            s.arrange_dock();
            self.moving = s.animating;
            if self.role == Overlay && s.panel == Panel::Launchpad {
                self.moving |= s.animate_grid();
            }
        } else if self.role == Desktop {
            self.moving = s.animate_icon();
        }
        {
            if let Client(Preview) = self.role {
                if let Some((key, px)) = &src.photo_src {
                    if self.art.photo.as_ref().is_none_or(|(k, _)| k != key) {
                        self.art.photo = Some((key.clone(), px.upload(&self.canvas)?));
                    }
                } else {
                    self.art.photo = None
                }
            }
        }
        let c = &self.canvas;
        let origin = d.local(self.rc.left, self.rc.top, s.scale);
        s.surface_origin = origin;
        if self.role.bar() {
            s.hits = ui::edge(s, c, &self.art, self.role == Top, origin);
        } else {
            c.begin(s.scale);
            let scene = match self.role {
                Desktop => ui::Scene::Wallpaper(d.primary),
                Client(app) => ui::Scene::Client(app),
                Overlay => ui::Scene::Overlay,
                _ => {
                    c.clear_alpha();
                    c.transform(1., origin, pt(0., 0.));
                    if self.role == Island {
                        ui::Scene::Island
                    } else if self.role == Firefly {
                        ui::Scene::Firefly
                    } else if self.role == Update {
                        ui::Scene::Update(origin)
                    } else {
                        ui::Scene::Toast
                    }
                }
            };
            ui::scene(s, c, &self.art, scene);
            c.reset();
        }
        if let Err(err) = c.end() {
            self.finish(s);
            if !self.canvas.composed() {
                return Err(err);
            }
            // Device loss during a transition should only replace the popup.
            let mut fallback = Self::create_backend(self.role, self.display, d, s, src, None)?;
            fallback.pointer = self.pointer;
            fallback.hover = self.hover;
            std::mem::swap(&mut fallback.motion, &mut self.motion);
            *self = fallback;
            return self.paint(s, d, src);
        }
        if let Some(ref mut dib) = self.dib {
            dib.paint(self.hwnd, c, self.rc)?;
        } else {
            // EndDraw can invalidate an occluded target. This presentation has
            // already repainted the entire client area.
            unsafe {
                let _ = ValidateRect(Some(self.hwnd), None);
            }
        }
        self.render = false;
        for i in 0..s.areas.len() {
            let a = s.areas[i];
            if s.offset(a.zone) > a.max {
                s.set_offset(a.zone, a.max);
                self.render = true;
            }
        }
        s.prepare_icons();
        self.finish(s);
        Ok(())
    }

    pub fn show(&mut self, on: bool) {
        if TESTING.get() {
            self.visible = on;
            return;
        }
        unsafe {
            let was = IsWindowVisible(self.hwnd).as_bool();
            if on && !was {
                let z = match self.role {
                    Desktop => HWND_BOTTOM,
                    Client(_) => HWND_TOP,
                    _ => HWND_TOPMOST,
                };
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(z),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
                if matches!(self.role, Desktop | Client(_)) {
                    self.render = true
                }
            } else if !on && was {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.visible = on;
    }
    pub fn front(&self) {
        if TESTING.get() {
            return;
        }
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }
    pub fn place_client(&mut self, r: RECT) {
        if self.role.client().is_some() && self.rc != r {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    r.left,
                    r.top,
                    width(r),
                    height(r),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }
    fn data(&self) -> APPBARDATA {
        APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uCallbackMessage: APPBAR_MESSAGE,
            ..Default::default()
        }
    }
    pub fn reset_claim(&mut self) {
        self.registered = false;
        self.claim = None;
        self.sent = None;
    }
    pub fn release(&mut self) {
        if self.registered {
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut self.data());
            }
        }
        self.reset_claim();
    }
    pub fn reserve(&mut self, d: Display, s: &State, force: bool) {
        if !self.role.bar() || TESTING.get() {
            return;
        }
        if self.role == Dock && s.pref.hide {
            self.release();
            return;
        }
        let top = self.role == Top;
        let side = if top {
            ABE_TOP
        } else {
            match s.pref.side {
                1 => ABE_LEFT,
                2 => ABE_RIGHT,
                _ => ABE_BOTTOM,
            }
        };
        let thick = if top {
            35.
        } else {
            (self.motion.area.w.min(self.motion.area.h) + 11.).max(48.)
        };
        let t = (self.scale * thick).ceil() as i32;
        let mut rc = d.rect;
        match side {
            ABE_TOP => rc.bottom = rc.top + t,
            ABE_LEFT => rc.right = rc.left + t,
            ABE_RIGHT => rc.left = rc.right - t,
            _ => rc.top = rc.bottom - t,
        }
        let mut data = self.data();
        if !self.registered {
            self.registered = unsafe { SHAppBarMessage(ABM_NEW, &mut data) != 0 };
            if !self.registered {
                return;
            }
        }
        if !force && self.claim == Some((side, rc)) {
            return;
        }
        data.uEdge = side;
        data.rc = rc;
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
        }
        // Explorer can keep a 48px reservation even while its taskbar is
        // hidden. Request only the uncovered part, never reserve it twice.
        match side {
            ABE_TOP => data.rc.bottom = rc.bottom.max(data.rc.top),
            ABE_LEFT => data.rc.right = rc.right.max(data.rc.left),
            ABE_RIGHT => data.rc.left = rc.left.min(data.rc.right),
            _ => data.rc.top = rc.top.min(data.rc.bottom),
        }
        if self.sent != Some((side, data.rc)) {
            self.sent = Some((side, data.rc));
            unsafe {
                SHAppBarMessage(ABM_SETPOS, &mut data);
            }
        }
        self.claim = Some((side, rc));
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "brief non-activating Finder and colour patch on an interactive Windows desktop"]
    fn native_client_restore_and_live_glass() -> TestResult {
        let _apt = platform::Apartment::new()?;
        TESTING.set(true);
        let owner = controller(true)?;
        let mut s = crate::showcase::fixture();
        s.shell = true;
        s.demo = false;
        s.pref.scale = 0.8;
        s.pref.theme = 1;
        s.material = Some(crate::glass::Pack::fixture());
        let d = Display {
            rect: at(0, 0, 1024, 768),
            dpi: 96,
            primary: true,
        };
        d.apply(&mut s);
        let app = if matches!(
            std::env::var("LUMA_TEST_VIEW").as_deref(),
            Ok("settings" | "timing" | "frost-settings")
        ) {
            Settings
        } else {
            Finder
        };
        s.open_win(app);
        let art = Art::new(&Canvas::new(None, 32, 32)?, 0, "")?;
        let mut v = View::create(Client(app), 0, d, &s, &art, &mut Default::default())?;
        let h = v.hwnd;
        let b = v.rc;
        let stripes = matches!(
            std::env::var("LUMA_TEST_VIEW").as_deref(),
            Ok("frost" | "frost-settings")
        );
        let pad = if stripes { 64 } else { 0 };
        let bg_rect = at(b.left - pad, b.top, width(b) + 2 * pad, height(b) + 2 * pad);
        unsafe {
            let flags = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            SetWindowLongPtrW(h, GWL_EXSTYLE, flags.0 as isize);
            let bg = CreateWindowExW(
                flags,
                PANEL_CLASS,
                w!(""),
                WS_POPUP,
                bg_rect.left,
                bg_rect.top,
                width(bg_rect),
                height(bg_rect),
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?;
            let patch = Canvas::shell(bg, width(bg_rect) as u32, height(bg_rect) as u32)?;
            for hwnd in [bg, h] {
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW,
                )?;
            }
            let sample = |color| -> Result<u32> {
                patch.begin(1.);
                patch.rect(
                    r(0., 0., width(bg_rect) as f32, height(bg_rect) as f32),
                    rgb(color),
                );
                if stripes && matches!(color, 0xff0000 | 0x0000ff) {
                    for x in (0..width(bg_rect)).step_by(8) {
                        patch.rect(
                            r(x as f32 + 4., 0., 4., height(bg_rect) as f32),
                            rgb(color ^ 0xff00ff),
                        );
                    }
                }
                patch.end()?;
                for _ in 0..if stripes { 12 } else { 5 } {
                    if stripes {
                        let mut msg = MSG::default();
                        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = DispatchMessageW(&msg);
                        }
                    }
                    DwmFlush()?;
                }
                let dc = GetDC(None);
                let pixel = GetPixel(dc, b.left + 18, b.bottom - 30).0;
                ReleaseDC(None, dc);
                Ok(pixel)
            };
            for enabled in [false, true, false] {
                s.pref.style.enabled = enabled;
                v.paint(&mut s, d, &art)?;
                let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
                assert!(IsIconic(h).as_bool());
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                assert!(!IsIconic(h).as_bool());
                assert_eq!(fullscreen::client_rect(h), Some(b));
                v.paint(&mut s, d, &art)?;
                DwmFlush()?;
                let edge = || {
                    let dc = GetWindowDC(Some(h));
                    let pixels = [(3, 90), (100, 3), (width(b) - 4, 90), (100, height(b) - 4)]
                        .map(|(x, y)| GetPixel(dc, x, y).0);
                    ReleaseDC(Some(h), dc);
                    pixels
                };
                let before = edge();
                for active in [0, 1] {
                    SendMessageW(h, WM_NCACTIVATE, Some(WPARAM(active)), Some(LPARAM(0)));
                    SendMessageW(h, WM_NCPAINT, Some(WPARAM(1)), Some(LPARAM(0)));
                    assert_eq!(edge(), before, "Windows painted over the client");
                }
                // Only the backing window changes between samples.
                let red = sample(0xff0000)?;
                let blue = sample(0x0000ff)?;
                if enabled {
                    assert!(
                        (red & 255) > (blue & 255) + 30 && (blue >> 16) > (red >> 16) + 30,
                        "background not visible: {red:x} {blue:x}"
                    );
                    motion::check_client_transition(&mut v, d, &mut s, &art, sample)?;
                } else {
                    assert_eq!(red, blue);
                }
            }
            DestroyWindow(bg)?;
            DestroyWindow(owner)?;
        }
        Ok(())
    }

    #[test]
    fn collapsed_island_covers_content_but_skips_empty_pixels() {
        let mut s = crate::showcase::fixture();
        let d = Display {
            rect: at(-1920, -40, 1920, 1080),
            dpi: 120,
            primary: false,
        };
        for menus in [true, false] {
            s.pref.style.menus = menus;
            for n in 16..=30 {
                s.pref.scale = n as f32 / 20.;
                d.apply(&mut s);
                for w in [65., 110., 218., 282.] {
                    s.addons.island.size = pt(w, 29.);
                    s.addons.island.moving = false;
                    let rc = Island.bounds(d, &s);
                    let area = d.logical(rc, s.scale);
                    let y = if s.island_below_menu() { 38. } else { 3. };
                    assert!(area.x <= s.screen.cx() - w * 0.5 - 1.);
                    assert!(area.x + area.w >= s.screen.cx() + w * 0.5 + 1.);
                    assert!(area.h >= y + 30.);
                    s.addons.island.moving = true;
                    let full = Island.bounds(d, &s);
                    assert!(width(rc) * height(rc) * 5 < width(full) * height(full));
                }
            }
        }
    }
    #[test]
    fn retained_layers_cover_all_scales_and_orientations() {
        let mut s = crate::showcase::fixture();
        s.shell = true;
        for (w, h, dpi) in [
            (1366, 768, 96),
            (1920, 1080, 120),
            (1080, 1920, 144),
            (3840, 2160, 192),
        ] {
            let d = Display {
                rect: at(-w, -80, w, h),
                dpi,
                primary: false,
            };
            for side in [0, 1, 2] {
                s.pref.side = side;
                for role in [Top, Dock, Notice] {
                    let cap = role.backing(d, &s);
                    for size in 16..=30 {
                        s.pref.scale = size as f32 / 20.;
                        let rc = role.bounds(d, &s);
                        assert!(width(rc) <= width(cap) && height(rc) <= height(cap));
                        assert!(rc.left >= d.rect.left && rc.right <= d.rect.right);
                        assert!(rc.top >= d.rect.top && rc.bottom <= d.rect.bottom);
                    }
                }
            }
        }
    }

    #[test]
    fn signed_monitor_origins_and_fractional_scaling() {
        let displays = [
            Display {
                rect: at(0, 0, 1920, 1080),
                primary: true,
                dpi: 96,
            },
            Display {
                rect: at(-2560, -400, 2560, 1440),
                primary: false,
                dpi: 144,
            },
        ];
        assert_eq!(display_for(&displays, POINT { x: -1, y: -20 }), 1);
        assert_eq!(display_for(&displays, POINT { x: 0, y: 10 }), 0);
        let b = r(141., 91., 642., 521.);
        let px = displays[1].device(b, 1.5);
        assert!(px.left < 0);
        let back = displays[1].logical(px, 1.5);
        assert!(back.mid().distance(b.mid()) < 0.75);
    }
}
