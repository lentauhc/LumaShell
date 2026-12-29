//! The acrylic window attribute covers the whole HWND, including the
//! transparent margins Jelly reserves for motion. Apply the host backdrop
//! only to occupied bands. Glass and client share one compositor
//! transaction, including vertical stretching and rounded corners.
use super::*;
use windows::{
    Graphics::{
        DirectX::{DirectXAlphaMode, DirectXPixelFormat},
        SizeInt32,
    },
    UI::Composition::{
        CompositionBackdropBrush, Core::CompositorController, Desktop::DesktopWindowTarget,
        SpriteVisual, VisualCollection,
    },
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGIDevice},
        },
        System::WinRT::Composition::{
            ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop,
        },
    },
    core::Interface,
};
use windows_numerics::{Matrix3x2, Vector3};

pub(super) struct Frost {
    controller: CompositorController,
    target: DesktopWindowTarget,
    layers: VisualCollection,
    backdrop: CompositionBackdropBrush,
    bands: Vec<SpriteVisual>,
    paint: ICompositionDrawingSurfaceInterop,
    image: ID2D1Bitmap1,
    tint: ID2D1SolidColorBrush,
    edges: Vec<(usize, usize)>,
    last: (i32, i32),
}

fn update(
    surface: &ICompositionDrawingSurfaceInterop,
    paint: impl FnOnce(&ID2D1DeviceContext),
) -> Result<()> {
    unsafe {
        let mut offset = POINT::default();
        let dc: ID2D1DeviceContext = surface.BeginDraw(None, &mut offset)?;
        dc.SetDpi(96., 96.);
        dc.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        dc.Clear(None);
        paint(&dc);
        surface.EndDraw()
    }
}

impl Frost {
    pub(super) fn new(
        hwnd: HWND,
        bounds: RECT,
        dark: bool,
        b: RECT,
        pixels: &[u8],
        device: &mut crate::paint::LauncherDevice,
    ) -> Result<Self> {
        unsafe {
            let on = BOOL(1);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&on as *const BOOL).cast(),
                4,
            )?;
            device.ensure_dispatcher()?;
            let controller = CompositorController::new()?;
            let compositor = controller.Compositor()?;
            let desktop: ICompositorDesktopInterop = compositor.cast()?;
            let target = desktop.CreateDesktopWindowTarget(hwnd, true)?;
            let interop: ICompositorInterop = compositor.cast()?;
            let dxgi: IDXGIDevice = device.device()?.cast()?;
            let d2d = D2D1CreateDevice(&dxgi, None)?;
            let graphics = interop.CreateGraphicsDevice(&d2d)?;
            let size = SizeInt32 {
                Width: width(bounds),
                Height: height(bounds),
            };
            let paint = graphics.CreateDrawingSurface2(
                size,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                DirectXAlphaMode::Premultiplied,
            )?;
            let backdrop = compositor.CreateHostBackdropBrush()?;
            let background = compositor.CreateContainerVisual()?;
            let layers = background.Children()?;
            let extent = pt(size.Width as f32, size.Height as f32).v();
            background.SetSize(extent)?;

            let front = compositor.CreateSpriteVisual()?;
            front.SetSize(extent)?;
            front.SetBrush(&compositor.CreateSurfaceBrushWithSurface(&paint)?)?;
            layers.InsertAtTop(&front)?;
            target.SetRoot(&background)?;
            let dc = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let w = width(b) as usize;
            let image = dc.CreateBitmap(
                D2D_SIZE_U {
                    width: w as _,
                    height: height(b) as _,
                },
                Some(pixels.as_ptr().cast()),
                (w * 4) as _,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                },
            )?;
            let tint = dc.CreateSolidColorBrush(
                &(if dark { BLACK.a(0.28) } else { WHITE.a(0.54) }).native(),
                None,
            )?;
            let edges = pixels
                .chunks_exact(w * 4)
                .map(|row| {
                    let px = row.as_chunks::<4>().0;
                    let left = px.iter().position(|p| p[3] > 0).unwrap_or(0);
                    let right = px.iter().rposition(|p| p[3] > 0).map_or(0, |x| x + 1);
                    (left, right)
                })
                .collect();
            Ok(Self {
                controller,
                target,
                layers,
                backdrop,
                bands: Vec::with_capacity(48),
                paint: paint.cast()?,
                image,
                tint,
                edges,
                last: (i32::MIN, i32::MIN),
            })
        }
    }
    pub(super) fn present(
        &mut self,
        hwnd: HWND,
        spring: &Spring,
        b: RECT,
        delta: (f32, f32),
    ) -> Result<()> {
        let key = (
            (delta.0 * 16.).round() as i32,
            (delta.1 * 16.).round() as i32,
        );
        if key != self.last {
            self.draw(spring, width(b), delta)?;
            self.last = key;
        }
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                b.left - spring.margin,
                b.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            )
        }
    }
    fn draw(&mut self, spring: &Spring, w: i32, delta: (f32, f32)) -> Result<()> {
        // A host backdrop is a live brush. It cannot be used as the source
        // of a CompositionMaskBrush. Share it between adjacent spans instead
        // and keep the number of visuals bounded by the horizontal bend.
        let mut count = 0;
        let mut rows = spring.rows(delta).enumerate().peekable();
        while let Some((y, (x, sy))) = rows.next() {
            let (l, r) = self.edges[sy];
            let mut n = 1;
            while rows
                .peek()
                .is_some_and(|&(_, (nx, ny))| nx == x && self.edges[ny] == (l, r))
            {
                n += 1;
                rows.next();
            }
            if r == l {
                continue;
            }
            if count == self.bands.len() {
                let v = self.controller.Compositor()?.CreateSpriteVisual()?;
                v.SetBrush(&self.backdrop)?;
                self.layers.InsertAtBottom(&v)?;
                self.bands.push(v);
            }
            let band = &self.bands[count];
            band.SetOffset(Vector3 {
                X: (x + l) as _,
                Y: y as _,
                Z: 0.,
            })?;
            band.SetSize(pt((r - l) as _, n as _).v())?;
            count += 1;
        }
        for band in &self.bands[count..] {
            band.SetSize(Default::default())?;
        }
        update(&self.paint, |dc| unsafe {
            let mut rows = spring.rows(delta).enumerate().peekable();
            while let Some((y, (x, sy))) = rows.next() {
                let (l, rgt) = self.edges[sy];
                let mut n = 1;
                while rows.peek().is_some_and(|&(_, (nx, ny))| {
                    nx == x && ny == sy + n && self.edges[ny] == (l, rgt)
                }) {
                    n += 1;
                    rows.next();
                }
                let span = r((x + l) as _, y as _, (rgt - l) as _, n as _);
                dc.FillRectangle(&span.native(), &self.tint);
                let dst = r(x as _, y as _, w as _, n as _);
                let src = r(0., sy as _, w as _, n as _);
                dc.DrawBitmap(
                    &self.image,
                    Some(&dst.native()),
                    1.,
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    Some(&src.native()),
                    None,
                );
            }
        })?;
        self.controller.Commit()
    }
}
impl Drop for Frost {
    fn drop(&mut self) {
        let _ = self.target.Close();
        let _ = self.controller.Close();
    }
}
