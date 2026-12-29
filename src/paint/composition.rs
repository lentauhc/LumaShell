//! GPU presentation for the full-screen Launchpad. Its swap chain belongs
//! to the popup and is released along with it. No readback or desktop capture.
use super::*;
use windows::Win32::{
    Foundation::{E_FAIL, HMODULE},
    Graphics::{
        Direct3D::D3D_DRIVER_TYPE_HARDWARE,
        Direct3D11::*,
        DirectComposition::*,
        Dxgi::{Common::*, *},
    },
};

// Only retain the device across opens. The swap chain and textures stay
// transient. Reuse the desktop's device if its render target exposes one.
// Own this on Session, so COM objects are released before OleUninitialize.
#[derive(Default)]
pub struct LauncherDevice {
    gpu: Option<ID3D11Device>,
    dispatcher: Option<windows::System::DispatcherQueueController>,
}
impl Drop for LauncherDevice {
    fn drop(&mut self) {
        if let Some(queue) = self.dispatcher.take() {
            let _ = queue.ShutdownQueueAsync();
        }
    }
}
impl LauncherDevice {
    pub(crate) fn ensure_dispatcher(&mut self) -> Result<()> {
        use windows::{System::DispatcherQueue, Win32::System::WinRT::*};
        if self.dispatcher.is_none() && DispatcherQueue::GetForCurrentThread().is_err() {
            let options = DispatcherQueueOptions {
                dwSize: std::mem::size_of::<DispatcherQueueOptions>() as _,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            };
            self.dispatcher = Some(unsafe { CreateDispatcherQueueController(options)? });
        }
        Ok(())
    }
    pub fn trim(&self) {
        if let Some(device) = &self.gpu
            && let Ok(dxgi) = device.cast::<IDXGIDevice3>()
        {
            unsafe { dxgi.Trim() }
        }
    }

    pub(super) fn reuse(&mut self, target: &ID2D1RenderTarget) -> Result<()> {
        unsafe {
            let gpu: ID3D11Device = target
                .cast::<ID2D1DeviceContext>()?
                .GetDevice()?
                .cast::<ID2D1Device2>()?
                .GetDxgiDevice()?
                .cast()?;
            self.gpu = Some(gpu);
            Ok(())
        }
    }

    pub(crate) fn device(&mut self) -> Result<ID3D11Device> {
        unsafe {
            if let Some(d) = self.gpu.clone()
                && d.GetDeviceRemovedReason().is_ok()
            {
                return Ok(d);
            }
            let mut gpu = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut gpu),
                None,
                None,
            )?;
            let gpu = gpu.ok_or(E_FAIL)?;
            let dxgi: IDXGIDevice1 = gpu.cast()?;
            let _ = dxgi.SetMaximumFrameLatency(1);
            self.gpu = Some(gpu.clone());
            Ok(gpu)
        }
    }
}
pub(super) struct Composition {
    swap: IDXGISwapChain1,
    _root: IDCompositionVisual,
    _target: IDCompositionTarget,
    _device: IDCompositionDevice,
}

impl Composition {
    pub(super) fn new(
        cache: &mut LauncherDevice,
        fac: &ID2D1Factory,
        hwnd: HWND,
        width: u32,
        height: u32,
    ) -> Result<(Self, ID2D1RenderTarget)> {
        unsafe {
            let gpu = cache.device()?;
            let dxgi: IDXGIDevice1 = gpu.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&gpu, &desc, None)?;
            let surface: IDXGISurface = swap.GetBuffer(0)?;
            let rt = fac.CreateDxgiSurfaceRenderTarget(
                &surface,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: format(D2D1_ALPHA_MODE_PREMULTIPLIED),
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                },
            )?;
            let device: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let root = device.CreateVisual()?;
            root.SetContent(&swap)?;
            target.SetRoot(&root)?;
            device.Commit()?;
            Ok((
                Self {
                    swap,
                    _root: root,
                    _target: target,
                    _device: device,
                },
                rt,
            ))
        }
    }
    pub(super) fn present(&self) -> Result<()> {
        unsafe { self.swap.Present(0, DXGI_PRESENT(0)).ok() }
    }
    #[cfg(test)]
    pub(super) fn shown(&self) -> Option<(u32, u32)> {
        let mut stats = DXGI_FRAME_STATISTICS::default();
        unsafe { self.swap.GetFrameStatistics(&mut stats).ok()? };
        Some((stats.PresentCount, stats.PresentRefreshCount))
    }
}
