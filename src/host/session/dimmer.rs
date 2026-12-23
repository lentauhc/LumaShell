//! Uniform compositor alpha, no per-frame bitmap, mouse capture or monitor settings.
use super::*;
struct Shade(HWND);
impl Drop for Shade {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
#[derive(Default)]
pub(super) struct Dimmer {
    windows: Vec<Shade>,
    alpha: u8,
    raised: Option<Instant>,
}
impl Dimmer {
    pub fn reset(&mut self) {
        self.windows.clear();
        self.raised = None;
    }
    pub fn sync(&mut self, screens: &[Display], brightness: f32, force: bool) -> Result<()> {
        let alpha = ((1. - brightness.clamp(0.35, 1.)) * 255.).round() as u8;
        if alpha == 0 {
            self.reset();
            self.alpha = 0;
            return Ok(());
        }
        let changed = alpha != self.alpha || screens.len() != self.windows.len();
        if !changed && !force && self.raised.is_some_and(|v| v.elapsed().as_millis() < 500) {
            return Ok(());
        }
        unsafe {
            for (i, d) in screens.iter().enumerate() {
                if i == self.windows.len() {
                    let rc = d.rect;
                    self.windows.push(Shade(CreateWindowExW(
                        WS_EX_LAYERED
                            | WS_EX_TOOLWINDOW
                            | WS_EX_TRANSPARENT
                            | WS_EX_NOACTIVATE
                            | WS_EX_TOPMOST,
                        w!("STATIC"),
                        w!("Luma Brightness"),
                        WS_POPUP | WINDOW_STYLE(4),
                        rc.left,
                        rc.top,
                        width(rc),
                        height(rc),
                        None,
                        None,
                        Some(GetModuleHandleW(None)?.into()),
                        None,
                    )?));
                }
                let h = self.windows[i].0;
                if changed {
                    SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA)?;
                }
                if !TESTING.get() {
                    SetWindowPos(
                        h,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOSIZE
                            | SWP_NOMOVE
                            | SWP_NOACTIVATE
                            | SWP_SHOWWINDOW
                            | SWP_NOSENDCHANGING,
                    )?;
                }
            }
        }
        self.raised = Some(Instant::now());
        self.alpha = alpha;
        Ok(())
    }
    pub fn verify(&self, n: usize) -> bool {
        self.windows.len() == n
            && self.windows.iter().all(|v| unsafe {
                let style = WINDOW_EX_STYLE(GetWindowLongPtrW(v.0, GWL_EXSTYLE) as u32);
                let mut alpha = 0;
                style.contains(WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_LAYERED)
                    && GetLayeredWindowAttributes(v.0, None, Some(&mut alpha), None).is_ok()
                    && alpha == self.alpha
            })
    }
}
