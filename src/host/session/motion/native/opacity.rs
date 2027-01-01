//! Reversible opacity for one unlayered foreground window. The application
//! keeps mouse capture, focus, position and size. Never change its region,
//! owner or visibility, or try to replace an application's own alpha mode.
use super::*;
use windows::Win32::System::SystemInformation::GetTickCount64;

const TAG: PCWSTR = w!("Luma.Jelly.Opacity.Owner.1");
const ACTIVE: PCWSTR = w!("Luma.Jelly.Opacity.Window.1");
const BEAT: PCWSTR = w!("Luma.Jelly.Opacity.Tick.1");
const LAYERED: isize = WS_EX_LAYERED.0 as isize;
// Zero would pass clicks through during the settling frames. With alpha 1
// even the brightest pixel contributes at most one level to an 8-bit channel.
const DRAG_ALPHA: u8 = 1;

pub(super) fn supported(h: HWND, ex: WINDOW_EX_STYLE) -> bool {
    let incompatible = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
    unsafe {
        ex.0 & incompatible.0 == 0
            && GetClassLongPtrW(h, GCL_STYLE) & (CS_CLASSDC | CS_OWNDC).0 as usize == 0
            && GetPropW(h, TAG).is_invalid()
    }
}
fn tagged(h: HWND, owner: u32) -> bool {
    owner != 0 && unsafe { GetPropW(h, TAG).0 as usize == owner as usize }
}
fn alpha(h: HWND) -> Option<u8> {
    let mut a = 0;
    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
    unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut flags)) }.ok()?;
    (flags == LWA_ALPHA).then_some(a)
}
fn restore(h: HWND, owner: u32) {
    if !tagged(h, owner) {
        return;
    }
    unsafe {
        // Restore opacity before any possibly synchronous WM_STYLECHANGING.
        // Preserve style changes made by the application during the drag.
        if GetWindowLongPtrW(h, GWL_EXSTYLE) & LAYERED != 0 {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            if !IsHungAppWindow(h).as_bool() && tagged(h, owner) {
                let current = GetWindowLongPtrW(h, GWL_EXSTYLE);
                if current & LAYERED != 0 {
                    SetWindowLongPtrW(h, GWL_EXSTYLE, current & !LAYERED);
                }
            }
        }
        if tagged(h, owner)
            && (GetWindowLongPtrW(h, GWL_EXSTYLE) & LAYERED == 0 || alpha(h) == Some(255))
        {
            let _ = RemovePropW(h, TAG);
        }
    }
}

pub(in crate::host::session) struct Lease {
    source: HWND,
    controller: HWND,
    owner: u32,
    last: Instant,
}
impl Lease {
    // Prepare the layered style before showing the preview. A foreign
    // window can take a full frame to handle WM_STYLECHANGING. Until that
    // returns, only the real, moving application may be visible.
    pub(in crate::host::session) fn prepare(source: HWND, controller: HWND) -> Result<Self> {
        let owner = std::process::id();
        unsafe {
            let ex = GetWindowLongPtrW(source, GWL_EXSTYLE);
            if !supported(source, WINDOW_EX_STYLE(ex as u32))
                || rescue::pid_of(controller) != owner
                || !GetPropW(controller, ACTIVE).is_invalid()
            {
                return Err(E_INVALIDARG.into());
            }
            // Record ownership before changing anything. Properties belong to
            // the HWND, so they do not follow a recycled numeric handle.
            SetPropW(source, TAG, Some(HANDLE(owner as usize as _)))?;
            let lease = Self {
                source,
                controller,
                owner,
                last: Instant::now(),
            };
            lease.heartbeat()?;
            SetPropW(controller, ACTIVE, Some(HANDLE(source.0)))?;
            SetWindowLongPtrW(source, GWL_EXSTYLE, ex | LAYERED);
            if GetWindowLongPtrW(source, GWL_EXSTYLE) & LAYERED == 0 {
                return Err(E_FAIL.into());
            }
            SetLayeredWindowAttributes(source, COLORREF(0), 255, LWA_ALPHA)?;
            Ok(lease)
        }
    }
    pub(in crate::host::session) fn fade(&self) -> Result<()> {
        if !tagged(self.source, self.owner) {
            return Err(E_FAIL.into());
        }
        unsafe {
            SetLayeredWindowAttributes(self.source, COLORREF(0), DRAG_ALPHA, LWA_ALPHA)?;
        }
        self.verify()
    }
    pub(super) fn reveal(&self) -> bool {
        if !tagged(self.source, self.owner) {
            return true;
        }
        unsafe { SetLayeredWindowAttributes(self.source, COLORREF(0), 255, LWA_ALPHA) }.is_ok()
    }
    fn heartbeat(&self) -> Result<()> {
        unsafe {
            SetPropW(
                self.controller,
                BEAT,
                Some(HANDLE((GetTickCount64() as usize).max(1) as _)),
            )
        }
    }
    fn verify(&self) -> Result<()> {
        if !tagged(self.source, self.owner) || alpha(self.source) != Some(DRAG_ALPHA) {
            return Err(E_FAIL.into());
        }
        Ok(())
    }
    pub(super) fn maintain(&mut self, now: Instant) -> Result<()> {
        self.verify()?;
        if now.saturating_duration_since(self.last) >= Duration::from_millis(200) {
            self.heartbeat()?;
            self.last = now;
        }
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        restore(self.source, self.owner);
        unsafe {
            if GetPropW(self.controller, ACTIVE).0 == self.source.0 {
                let _ = RemovePropW(self.controller, ACTIVE);
                let _ = RemovePropW(self.controller, BEAT);
            }
        }
    }
}

// Run in the existing independent shell guard. A stalled renderer must not
// leave the app transparent even if the main UI process is still running.
pub(in crate::host::session) fn watchdog(controller: HWND, owner: u32) {
    unsafe {
        let source = HWND(GetPropW(controller, ACTIVE).0);
        if source.is_invalid() || !tagged(source, owner) {
            return;
        }
        let stamp = GetPropW(controller, BEAT).0 as usize;
        if (GetTickCount64() as usize).wrapping_sub(stamp) > 1500
            && alpha(source) == Some(DRAG_ALPHA)
        {
            let _ = SetLayeredWindowAttributes(source, COLORREF(0), 255, LWA_ALPHA);
        }
    }
}
unsafe extern "system" fn recover_window(h: HWND, lp: LPARAM) -> BOOL {
    restore(h, lp.0 as u32);
    true.into()
}
pub(in crate::host::session) fn recover(owner: u32) {
    unsafe {
        let _ = EnumWindows(Some(recover_window), LPARAM(owner as isize));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn window(ex: WINDOW_EX_STYLE) -> Result<Target> {
        unsafe {
            Ok(Target(CreateWindowExW(
                WS_EX_TOOLWINDOW | ex,
                w!("STATIC"),
                w!("Luma test"),
                WS_POPUP,
                -5000,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )?))
        }
    }
    #[test]
    fn respect_existing_transparency() -> Result<()> {
        let ctrl = window(WINDOW_EX_STYLE(0))?;
        let src = window(WS_EX_LAYERED)?;
        unsafe {
            SetLayeredWindowAttributes(src.0, COLORREF(0), 189, LWA_ALPHA)?;
        }
        assert!(Lease::prepare(src.0, ctrl.0).is_err());
        assert_eq!(alpha(src.0), Some(189));
        Ok(())
    }
    #[test]
    fn release_and_stalled_renderer_restore_opacity() -> Result<()> {
        let ctrl = window(WINDOW_EX_STYLE(0))?;
        let src = window(WINDOW_EX_STYLE(0))?;
        let owner = std::process::id();
        let initial = unsafe { GetWindowLongPtrW(src.0, GWL_EXSTYLE) };
        {
            let lease = Lease::prepare(src.0, ctrl.0)?;
            assert_eq!(alpha(src.0), Some(255));
            lease.fade()?;
            watchdog(ctrl.0, owner);
            assert_eq!(alpha(src.0), Some(DRAG_ALPHA));
            unsafe {
                SetPropW(
                    ctrl.0,
                    BEAT,
                    Some(HANDLE(GetTickCount64().wrapping_sub(3000) as usize as _)),
                )?;
            }
            watchdog(ctrl.0, owner);
            assert_eq!(alpha(src.0), Some(255));
            assert!(lease.verify().is_err());
        }
        assert_eq!(initial, unsafe { GetWindowLongPtrW(src.0, GWL_EXSTYLE) });
        assert!(!tagged(src.0, owner));
        assert!(unsafe { GetPropW(ctrl.0, ACTIVE) }.is_invalid());
        Ok(())
    }
}
