//! Direct2D and DirectWrite. Device resources live on the UI thread, and can all
//! be recreated from CPU assets after a display switch or D2DERR_RECREATE_TARGET.
mod composition;
mod sprites;
use crate::geom::*;
use composition::Composition;
pub use composition::LauncherDevice;
pub(crate) use sprites::Sprites;
use std::{
    cell::RefCell,
    collections::HashMap,
    mem::ManuallyDrop,
    path::Path,
    rc::{Rc, Weak},
};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{Interface, Result, w},
};
use windows_numerics::Matrix3x2;
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Normal,
    Medium,
    Bold,
    Light,
    Symbols,
    Mono,
}
#[derive(Clone, Copy)]
pub enum Align {
    Start,
    Center,
    End,
}
pub use Align::{Center, End, Start};
pub use Face::{Bold, Light, Medium, Mono, Normal, Symbols};

#[derive(Clone)]
pub struct TextRun {
    pub layout: IDWriteTextLayout,
    pub width: f32,
    pub height: f32,
}
#[derive(PartialEq, Eq, Hash)]
struct CacheKey(String, u32, u32, Face, bool);
pub struct Canvas {
    pub live_backdrop: bool,
    fac: Rc<ID2D1Factory>,
    dw: IDWriteFactory,
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    hardware: Option<ID2D1HwndRenderTarget>,
    composition: Option<Composition>,
    buffer: Option<IWICBitmap>,
    gradients: RefCell<HashMap<[u32; 4], ID2D1LinearGradientBrush>>,
    formats: RefCell<HashMap<(u32, Face, bool), IDWriteTextFormat>>,
    layouts: RefCell<HashMap<CacheKey, TextRun>>,
    layers: RefCell<Vec<ID2D1Layer>>,
    depth: std::cell::Cell<usize>,
    pub text_shadow: std::cell::Cell<f32>,
    pub search_caret: std::cell::Cell<Option<(Rect, Color, bool)>>,
}
pub type Bitmap = ID2D1Bitmap;
pub fn bitmap_size(img: &Bitmap) -> windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
    unsafe { img.GetSize() }
}
fn rounded(b: Rect, rad: f32) -> D2D1_ROUNDED_RECT {
    let m = rad.min(b.w * 0.5).min(b.h * 0.5).max(0.);
    D2D1_ROUNDED_RECT {
        rect: b.native(),
        radiusX: m,
        radiusY: m,
    }
}
fn format(alpha: D2D1_ALPHA_MODE) -> D2D1_PIXEL_FORMAT {
    D2D1_PIXEL_FORMAT {
        format: DXGI_FORMAT_B8G8R8A8_UNORM,
        alphaMode: alpha,
    }
}
impl Canvas {
    // A factory per window also creates separate device caches. Share it on
    // the UI thread, without keeping COM alive past the last canvas.
    fn factory() -> Result<Rc<ID2D1Factory>> {
        thread_local! {
            static FACTORY: RefCell<Weak<ID2D1Factory>> = const { RefCell::new(Weak::new()) };
        }
        FACTORY.with_borrow_mut(|slot| {
            if let Some(factory) = slot.upgrade() {
                return Ok(factory);
            }
            let factory =
                Rc::new(unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? });
            *slot = Rc::downgrade(&factory);
            Ok(factory)
        })
    }
    pub fn share_bitmap(&self, bitmap: &Bitmap) -> Result<Bitmap> {
        let mut out = None;
        unsafe {
            self.target
                .CreateSharedBitmap(&ID2D1Bitmap::IID, bitmap.as_raw(), None, &mut out)?;
        }
        out.ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())
    }
    pub fn is_hwnd(&self) -> bool {
        self.hardware.is_some()
    }
    pub fn new(hwnd: Option<HWND>, width: u32, height: u32) -> Result<Self> {
        Self::create(
            hwnd,
            width,
            height,
            D2D1_PRESENT_OPTIONS_NONE,
            D2D1_ALPHA_MODE_IGNORE,
        )
    }
    // In shell mode one UI thread paints several independent HWNDs. Don't
    // wait for a separate monitor refresh for each client and desktop.
    pub fn shell(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        Self::create(
            Some(hwnd),
            width,
            height,
            D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            D2D1_ALPHA_MODE_IGNORE,
        )
    }
    pub fn client(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        Self::create(
            Some(hwnd),
            width,
            height,
            D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            D2D1_ALPHA_MODE_PREMULTIPLIED,
        )
        .or_else(|_| Self::shell(hwnd, width, height))
    }
    pub fn supports_alpha(&self) -> bool {
        unsafe { self.target.GetPixelFormat().alphaMode == D2D1_ALPHA_MODE_PREMULTIPLIED }
    }
    pub fn launcher(
        cache: &mut LauncherDevice,
        hwnd: HWND,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let fac = Self::factory()?;
        let (composition, target) = Composition::new(cache, &fac, hwnd, width, height)?;
        Self::with_target(fac, target, None, None, Some(composition))
    }
    pub fn share_device(&self, cache: &mut LauncherDevice) {
        let _ = cache.reuse(&self.target);
    }
    pub fn trim_device(&self) {
        unsafe {
            if let Ok(device) = self
                .target
                .cast::<ID2D1DeviceContext>()
                .and_then(|ctx| ctx.GetDevice())
            {
                device.ClearResources(1000);
            }
        }
    }
    pub fn composed(&self) -> bool {
        self.composition.is_some()
    }
    /// Render the client directly into a bitmap on the animation device.
    /// No GPU readback or extra full-size WIC surface on the normal path.
    pub fn image_target(&self, w: u32, h: u32) -> Result<Self> {
        let target = unsafe {
            self.target.CreateCompatibleRenderTarget(
                None,
                Some(&D2D_SIZE_U {
                    width: w,
                    height: h,
                }),
                Some(&format(D2D1_ALPHA_MODE_PREMULTIPLIED)),
                D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
            )?
        };
        Self::with_target(self.fac.clone(), target.cast()?, None, None, None)
    }
    pub fn image(&self) -> Result<Bitmap> {
        unsafe { self.target.cast::<ID2D1BitmapRenderTarget>()?.GetBitmap() }
    }
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<(u32, u32)> {
        self.composition.as_ref()?.shown()
    }
    fn create(
        hwnd: Option<HWND>,
        width: u32,
        height: u32,
        present: D2D1_PRESENT_OPTIONS,
        alpha: D2D1_ALPHA_MODE,
    ) -> Result<Self> {
        unsafe {
            let fac = Self::factory()?;
            let mut hardware = None;
            let mut buffer = None;
            let target: ID2D1RenderTarget = if let Some(hwnd) = hwnd {
                let h = fac.CreateHwndRenderTarget(
                    &D2D1_RENDER_TARGET_PROPERTIES {
                        pixelFormat: format(alpha),
                        dpiX: 96.,
                        dpiY: 96.,
                        ..Default::default()
                    },
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd,
                        pixelSize: D2D_SIZE_U { width, height },
                        presentOptions: present,
                    },
                )?;
                let rt = h.cast()?;
                hardware = Some(h);
                rt
            } else {
                let wic: IWICImagingFactory =
                    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                let b = wic.CreateBitmap(
                    width,
                    height,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnLoad,
                )?;
                let rt = fac.CreateWicBitmapRenderTarget(
                    &b,
                    &D2D1_RENDER_TARGET_PROPERTIES {
                        pixelFormat: format(D2D1_ALPHA_MODE_PREMULTIPLIED),
                        dpiX: 96.,
                        dpiY: 96.,
                        ..Default::default()
                    },
                )?;
                buffer = Some(b);
                rt
            };
            Self::with_target(fac, target, hardware, buffer, None)
        }
    }
    fn with_target(
        fac: Rc<ID2D1Factory>,
        target: ID2D1RenderTarget,
        hardware: Option<ID2D1HwndRenderTarget>,
        buffer: Option<IWICBitmap>,
        composition: Option<Composition>,
    ) -> Result<Self> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&BLACK.native(), None)?;
            Ok(Self {
                // Layered windows and DirectComposition already carry alpha.
                // Native clients opt in once DWM accepts their backing store.
                live_backdrop: hardware.is_none(),
                fac,
                dw,
                target,
                brush,
                hardware,
                composition,
                buffer,
                gradients: Default::default(),
                formats: Default::default(),
                layouts: Default::default(),
                layers: Default::default(),
                depth: Default::default(),
                text_shadow: Default::default(),
                search_caret: Default::default(),
            })
        }
    }
    pub fn resize(&self, w: u32, h: u32) -> Result<()> {
        if let Some(t) = &self.hardware {
            unsafe {
                t.Resize(&D2D_SIZE_U {
                    width: w,
                    height: h,
                })?
            }
        }
        Ok(())
    }
    pub fn save(&self, path: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
        let b = self.buffer.as_ref().ok_or("No offscreen buffer")?;
        let (mut w, mut h) = (0, 0);
        unsafe {
            b.GetSize(&mut w, &mut h)?;
        }
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        unsafe {
            b.CopyPixels(std::ptr::null(), w * 4, &mut bytes)?;
        }
        for p in bytes.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        image::save_buffer(path, &bytes, w, h, image::ColorType::Rgba8)?;
        Ok(())
    }
    pub fn copy_bgra(&self, bytes: &mut [u8]) -> Result<()> {
        let b = self
            .buffer
            .as_ref()
            .ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        let (mut w, mut h) = (0, 0);
        unsafe {
            b.GetSize(&mut w, &mut h)?;
            assert_eq!(bytes.len(), 4 * w as usize * h as usize);
            b.CopyPixels(std::ptr::null(), w * 4, bytes)
        }
    }
    /// Copy only the visible top-left rectangle of an overallocated strip.
    pub fn copy_region(&self, out: &mut [u8], w: i32, h: i32, stride: i32) -> Result<()> {
        let b = self
            .buffer
            .as_ref()
            .ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        if w < 1 || h < 1 || w > stride || stride as usize * h as usize > out.len() / 4 {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let rect = WICRect {
            X: 0,
            Y: 0,
            Width: w,
            Height: h,
        };
        unsafe { b.CopyPixels(&rect, 4 * stride as u32, out) }
    }
    pub fn clear_alpha(&self) {
        unsafe { self.target.Clear(None) }
    }
    pub fn begin(&self, scale: f32) {
        self.begin_frame(scale);
        unsafe {
            self.target.Clear(Some(&BLACK.native()));
        }
    }
    pub fn begin_frame(&self, scale: f32) {
        self.search_caret.set(None);
        unsafe {
            self.target.SetDpi(96. * scale, 96. * scale);
            self.target.BeginDraw();
            self.target.SetTransform(&Matrix3x2::identity());
        }
    }
    pub fn end(&self) -> Result<()> {
        unsafe {
            debug_assert_eq!(self.depth.get(), 0);
            if self.composed()
                && let Some((caret, color, true)) = self.search_caret.get()
            {
                self.target.SetDpi(96., 96.);
                self.rect(caret, color);
            }
            self.target.EndDraw(None, None)?;
            if let Some(composition) = &self.composition {
                composition.present()?;
            }
            Ok(())
        }
    }
    fn ink(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&c.native());
        }
        &self.brush
    }
    pub fn rect(&self, b: Rect, c: Color) {
        if b.w > 0. && b.h > 0. && c.1 > 0. {
            unsafe { self.target.FillRectangle(&b.native(), self.ink(c)) }
        }
    }
    pub fn round(&self, b: Rect, rad: f32, c: Color) {
        if b.w > 0. && b.h > 0. && c.1 > 0. {
            unsafe {
                self.target
                    .FillRoundedRectangle(&rounded(b, rad), self.ink(c))
            }
        }
    }
    pub fn rim(&self, b: Rect, rad: f32, c: Color, w: f32) {
        if b.w > 0. && b.h > 0. && c.1 > 0. {
            unsafe {
                self.target
                    .DrawRoundedRectangle(&rounded(b, rad), self.ink(c), w, None)
            }
        }
    }
    pub fn line(&self, a: Point, b: Point, c: Color, w: f32) {
        unsafe { self.target.DrawLine(a.v(), b.v(), self.ink(c), w, None) }
    }
    pub fn dot(&self, x: f32, y: f32, rad: f32, c: Color) {
        self.round(r(x - rad, y - rad, rad * 2., rad * 2.), rad, c)
    }
    pub fn gradient(&self, b: Rect, rad: f32, a: Color, z: Color) {
        self.linear(b, rad, pt(b.x, b.y), pt(b.x, b.bot()), a, z)
    }
    pub fn linear(&self, b: Rect, rad: f32, p: Point, q: Point, a: Color, z: Color) {
        unsafe {
            if b.w <= 0. || b.h <= 0. {
                return;
            }
            let key = [a.0, a.1.to_bits(), z.0, z.1.to_bits()];
            let mut gradients = self.gradients.borrow_mut();
            if let Some(brush) = gradients.get(&key) {
                brush.SetStartPoint(p.v());
                brush.SetEndPoint(q.v());
                self.target.FillRoundedRectangle(&rounded(b, rad), brush);
                return;
            }
            if let Ok(stops) = self.target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: a.native(),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: z.native(),
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) && let Ok(brush) = self.target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: p.v(),
                    endPoint: q.v(),
                },
                None,
                &stops,
            ) {
                self.target.FillRoundedRectangle(&rounded(b, rad), &brush);
                if gradients.len() >= 96 {
                    gradients.clear();
                }
                gradients.insert(key, brush);
            }
        }
    }
    pub fn shadow(&self, b: Rect, rad: f32, blur: f32, dy: f32, alpha: f32) {
        // Overlapping penumbras approximate a Gaussian, without a full-screen temporary bitmap.
        let steps = ((blur * 0.8).ceil() as i32).clamp(3, 18);
        let inner = dy.abs() + 2.;
        let edge_only = b.w * b.h >= 145000. && rad >= inner && b.w.min(b.h) > 2. * rad;
        for i in (0..steps).rev() {
            let t = (i as f32 + 0.5) / steps as f32;
            let d = blur * t;
            let color = BLACK.a(alpha * (1. - t).powi(2) * 3. / steps as f32);
            if edge_only {
                // Large windows cover the interior. Shade just the visible perimeter.
                let offset = (inner - d) * 0.5;
                self.rim(
                    b.shift(0., dy).inset(offset),
                    rad - offset,
                    color,
                    inner + d,
                );
            } else {
                self.round(b.shift(0., dy).inset(-d), rad + d, color);
            }
        }
    }
    pub fn clip(&self, b: Rect) {
        unsafe {
            self.target
                .PushAxisAlignedClip(&b.native(), D2D1_ANTIALIAS_MODE_ALIASED)
        }
    }
    pub fn unclip(&self) {
        unsafe { self.target.PopAxisAlignedClip() }
    }
    pub fn mask(&self, b: Rect, rad: f32, alpha: f32) {
        unsafe {
            let depth = self.depth.get();
            let mut layers = self.layers.borrow_mut();
            if depth >= layers.len() {
                layers.push(self.target.CreateLayer(None).expect("Direct2D layer"));
            }
            let mask = if rad > 0. {
                self.fac
                    .CreateRoundedRectangleGeometry(&rounded(b, rad))
                    .ok()
                    .and_then(|g| g.cast::<ID2D1Geometry>().ok())
            } else {
                None
            };
            let mut params = D2D1_LAYER_PARAMETERS {
                contentBounds: b.native(),
                geometricMask: ManuallyDrop::new(mask),
                maskTransform: Matrix3x2::identity(),
                opacity: alpha.clamp(0., 1.),
                ..Default::default()
            };
            self.target.PushLayer(&params, &layers[depth]);
            // The generated COM struct stores the reference as ManuallyDrop.
            ManuallyDrop::drop(&mut params.geometricMask);
            self.depth.set(depth + 1);
        }
    }
    pub fn unmask(&self) {
        unsafe { self.target.PopLayer() }
        self.depth.set(self.depth.get() - 1)
    }
    // The widget picker can itself be inside a moving window or a Mission
    // Control thumbnail. Compose with that transform, then put it back.
    pub fn scaled(&self, scale: f32, center: Point, paint: impl FnOnce()) {
        if scale == 1. {
            return paint();
        }
        let mut previous = Matrix3x2::identity();
        unsafe {
            self.target.GetTransform(&mut previous);
            self.target
                .SetTransform(&(Matrix3x2::scale_around(scale, scale, center.v()) * previous));
        }
        paint();
        unsafe {
            self.target.SetTransform(&previous);
        }
    }
    pub fn transform(&self, scale: f32, from: Point, to: Point) {
        let mut m = Matrix3x2::scale(scale, scale);
        m.M31 = to.x - from.x * scale;
        m.M32 = to.y - from.y * scale;
        unsafe { self.target.SetTransform(&m) }
    }
    pub fn reset(&self) {
        unsafe { self.target.SetTransform(&Matrix3x2::identity()) }
    }
    pub fn upload(&self, w: u32, h: u32, bgra: &[u8]) -> Result<Bitmap> {
        assert_eq!(bgra.len(), (w as usize) * (h as usize) * 4);
        unsafe {
            self.target.CreateBitmap(
                D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                Some(bgra.as_ptr().cast()),
                4 * w,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: format(D2D1_ALPHA_MODE_PREMULTIPLIED),
                    dpiX: 96.,
                    dpiY: 96.,
                },
            )
        }
    }
    pub fn bitmap(&self, img: &Bitmap, b: Rect, src: Option<Rect>, opacity: f32) {
        let from = src.map(|v| v.native());
        if b.w > 0. && b.h > 0. {
            unsafe {
                self.target.DrawBitmap(
                    img,
                    Some(&b.native()),
                    opacity,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    from.as_ref().map(std::ptr::from_ref),
                );
            }
        }
    }
    pub fn cover(&self, img: &Bitmap, b: Rect, rad: f32, opacity: f32) {
        let size = unsafe { img.GetSize() };
        let k = (b.w / size.width).max(b.h / size.height);
        if rad > 0. {
            self.mask(b, rad, 1.);
        }
        self.bitmap(
            img,
            b,
            Some(r(0., 0., size.width, size.height).centered(b.w / k, b.h / k)),
            opacity,
        );
        if rad > 0. {
            self.unmask()
        }
    }
    pub fn fit(&self, img: &Bitmap, b: Rect) {
        let size = unsafe { img.GetSize() };
        let k = (b.w / size.width).min(b.h / size.height);
        self.bitmap(img, b.centered(size.width * k, size.height * k), None, 1.);
    }
    pub fn cache_slots(&self) -> (usize, usize, usize) {
        (
            self.formats.borrow().len(),
            self.layouts.borrow().len(),
            self.gradients.borrow().len(),
        )
    }
    pub fn run(&self, s: &str, size: f32, face: Face, max_w: f32, wrap: bool) -> TextRun {
        unsafe {
            let width = max_w.max(1.).ceil();
            let key = CacheKey(s.to_owned(), size.to_bits(), width.to_bits(), face, wrap);
            if let Some(l) = self.layouts.borrow().get(&key) {
                return l.clone();
            }
            // Animated calendar icons produce thousands of fractional sizes.
            // Bound the formats independently of the text-layout cache.
            let mut fmts = self.formats.borrow_mut();
            if fmts.len() >= 256 {
                fmts.clear();
            }
            let fmt = fmts.entry((size.to_bits(), face, wrap)).or_insert_with(|| {
                let family = match face {
                    Symbols => w!("Segoe Fluent Icons"),
                    Mono => w!("Consolas"),
                    _ => w!("Segoe UI"),
                };
                let weight = match face {
                    Light => DWRITE_FONT_WEIGHT_LIGHT,
                    Medium => DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    Bold => DWRITE_FONT_WEIGHT_BOLD,
                    _ => DWRITE_FONT_WEIGHT_NORMAL,
                };
                let fmt = self
                    .dw
                    .CreateTextFormat(
                        family,
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        w!("ru-RU"),
                    )
                    .expect("DirectWrite text format");
                if !wrap {
                    let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                    if let Ok(ellipsis) = self.dw.CreateEllipsisTrimmingSign(&fmt) {
                        let _ = fmt.SetTrimming(
                            &DWRITE_TRIMMING {
                                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                                ..Default::default()
                            },
                            &ellipsis,
                        );
                    }
                }
                fmt
            });
            let layout = self
                .dw
                .CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &*fmt, width, 100000.)
                .expect("DirectWrite layout");
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            let run = TextRun {
                layout,
                width: m.widthIncludingTrailingWhitespace.min(width),
                height: m.height,
            };
            let mut cache = self.layouts.borrow_mut();
            if cache.len() >= 1350 {
                cache.clear();
            }
            if s.len() < 1024 {
                cache.insert(key, run.clone());
            }
            run
        }
    }
    pub fn place(&self, run: &TextRun, p: Point, c: Color) {
        unsafe {
            let shade = self.text_shadow.get();
            if shade > 0. {
                self.target.DrawTextLayout(
                    pt(p.x, p.y + 1.).v(),
                    &run.layout,
                    self.ink(BLACK.a(shade * c.1)),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
            self.target.DrawTextLayout(
                p.v(),
                &run.layout,
                self.ink(c),
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }
    pub fn width(&self, s: &str, sz: f32, f: Face) -> f32 {
        self.run(s, sz, f, 16000., false).width
    }
    pub fn label(&self, s: &str, b: Rect, sz: f32, f: Face, c: Color, a: Align) {
        if s.is_empty() || b.w < 1. || b.h <= 0. || c.1 <= 0. {
            return;
        }
        let run = self.run(s, sz, f, b.w, false);
        let x = match a {
            Start => b.x,
            Center => b.cx() - run.width / 2.,
            End => b.end() - run.width,
        };
        self.place(&run, pt(x, b.cy() - run.height / 2.), c);
    }
    // Never retain clipboard previews in the text layout cache.
    pub fn private_txt(&self, s: &str, b: Rect, sz: f32, c: Color) {
        self.txt(s, b, sz, c);
        self.layouts.borrow_mut().remove(&CacheKey(
            s.to_owned(),
            sz.to_bits(),
            b.w.max(1.).ceil().to_bits(),
            Normal,
            false,
        ));
    }
    pub fn txt(&self, s: &str, b: Rect, sz: f32, c: Color) {
        self.label(s, b, sz, Normal, c, Start)
    }
    pub fn strong(&self, s: &str, b: Rect, sz: f32, c: Color) {
        self.label(s, b, sz, Medium, c, Start)
    }
    pub fn ctr(&self, s: &str, b: Rect, sz: f32, c: Color) {
        self.label(s, b, sz, Medium, c, Center)
    }
    pub fn right(&self, s: &str, b: Rect, sz: f32, c: Color) {
        self.label(s, b, sz, Normal, c, End)
    }
    pub fn sym(&self, s: &str, b: Rect, sz: f32, c: Color) {
        self.label(s, b, sz, Symbols, c, Center)
    }
    pub fn para(&self, s: &str, b: Rect, sz: f32, c: Color) -> f32 {
        let run = self.run(s, sz, Normal, b.w, true);
        self.clip(b);
        self.place(&run, pt(b.x, b.y), c);
        self.unclip();
        run.height
    }
}

// Shared controls use UTF-8 byte offsets. DirectWrite indexes UTF-16.
impl TextRun {
    pub fn caret(&self, text: &str, byte: usize) -> Rect {
        let units = text[..text.floor_char_boundary(byte.min(text.len()))]
            .encode_utf16()
            .count() as u32;
        let mut info = DWRITE_HIT_TEST_METRICS::default();
        let (mut x, mut y) = (0., 0.);
        unsafe {
            let _ = self
                .layout
                .HitTestTextPosition(units, false, &mut x, &mut y, &mut info);
        }
        r(x, y, info.width, info.height)
    }
    pub fn index_at(&self, text: &str, x: f32, y: f32) -> Option<usize> {
        let mut info = DWRITE_HIT_TEST_METRICS::default();
        let (mut trailing, mut inside) = (Default::default(), Default::default());
        unsafe {
            self.layout
                .HitTestPoint(x, y, &mut trailing, &mut inside, &mut info)
        }
        .ok()?;
        Some(crate::tools::utf8pos(
            text,
            info.textPosition + if trailing.as_bool() { info.length } else { 0 },
        ))
    }
    pub fn selection(&self, text: &str, sel: std::ops::Range<usize>, origin: Point) -> Vec<Rect> {
        let start = text[..sel.start].encode_utf16().count() as u32;
        let count = text[sel].encode_utf16().count() as u32;
        let mut data = vec![Default::default(); 128];
        let mut actual = 0;
        unsafe {
            let _ = self.layout.HitTestTextRange(
                start,
                count,
                origin.x,
                origin.y,
                Some(&mut data),
                &mut actual,
            );
        }
        data.into_iter()
            .take(actual as usize)
            .map(|t| r(t.left, t.top, t.width, t.height))
            .collect()
    }
}
