//! A layered bitmap contains the client paint, but no compositor backdrop.
//! Use the same DWM material as the stationary client on a regular alpha
//! surface. Both the bitmap and the glass clip follow the same bent rows.
use super::*;
use crate::paint::Bitmap;

pub(super) struct Frost {
    image: Bitmap,
    canvas: Canvas,
    glass: Option<Backdrop>,
    edges: Vec<(i32, i32)>,
    bands: Vec<RECT>,
    last: (i32, i32),
}

impl Frost {
    pub(super) fn new(
        hwnd: HWND,
        bounds: RECT,
        glass: Backdrop,
        b: RECT,
        pixels: &[u8],
    ) -> Result<Self> {
        let canvas = Canvas::client(hwnd, width(bounds) as _, height(bounds) as _)?;
        if !canvas.supports_alpha() {
            return Err(E_FAIL.into());
        }
        let w = width(b) as usize;
        let image = canvas.upload(w as _, height(b) as _, pixels)?;
        // Retain the antialiased corner shape from the client's alpha mask.
        let edges = pixels
            .chunks_exact(w * 4)
            .map(|line| {
                let px = line.as_chunks::<4>().0;
                let left = px.iter().position(|p| p[3] > 0).unwrap_or(0);
                let right = px.iter().rposition(|p| p[3] > 0).map_or(w, |n| n + 1);
                (left as i32, right as i32)
            })
            .collect();
        Ok(Self {
            image,
            canvas,
            glass: Some(glass),
            edges,
            bands: Vec::with_capacity(128),
            last: (i32::MIN, i32::MIN),
        })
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
            self.draw(hwnd, spring, width(b), delta)?;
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
    fn draw(&mut self, hwnd: HWND, spring: &Spring, w: i32, delta: (f32, f32)) -> Result<()> {
        // Reserve two RECT slots for the aligned RGNDATAHEADER.
        const HEADER: usize = size_of::<RGNDATAHEADER>() / size_of::<RECT>();
        const {
            assert!(size_of::<RGNDATAHEADER>() == HEADER * size_of::<RECT>());
        }
        let bands = &mut self.bands;
        bands.clear();
        bands.resize(HEADER, RECT::default());
        self.canvas.begin_frame(1.);
        self.canvas.clear_alpha();
        let mut rows = spring.rows(delta).enumerate().peekable();
        let mut bounds = RECT {
            left: i32::MAX,
            right: 0,
            top: 0,
            bottom: rows.len() as i32,
        };
        while let Some((y, (x, sy))) = rows.next() {
            let (l, rgt) = self.edges[sy];
            let mut n = 1;
            while rows
                .peek()
                .is_some_and(|&(_, (nx, ny))| nx == x && ny == sy + n && self.edges[ny] == (l, rgt))
            {
                n += 1;
                rows.next();
            }
            let left = x as i32 + l;
            let right = x as i32 + rgt;
            bounds.left = bounds.left.min(left);
            bounds.right = bounds.right.max(right);
            let bottom = (y + n) as i32;
            if bands.len() > HEADER
                && let Some(p) = bands.last_mut()
                && p.left == left
                && p.right == right
            {
                p.bottom = bottom;
            } else {
                bands.push(RECT {
                    left,
                    top: y as i32,
                    right,
                    bottom,
                });
            }
            self.canvas.bitmap(
                &self.image,
                r(x as _, y as _, w as _, n as _),
                Some(r(0., sy as _, w as _, n as _)),
                1.,
            );
        }
        let count = bands.len() - HEADER;
        let header = RGNDATAHEADER {
            dwSize: size_of::<RGNDATAHEADER>() as _,
            iType: RDH_RECTANGLES,
            nCount: count as _,
            nRgnSize: (count * size_of::<RECT>()) as _,
            rcBound: bounds,
        };
        unsafe {
            // ExtCreateRegion copies the header and sorted, non-overlapping
            // rectangles. SetWindowRgn takes ownership only on success.
            bands.as_mut_ptr().cast::<RGNDATAHEADER>().write(header);
            let region = ExtCreateRegion(
                None,
                std::mem::size_of_val(&bands[..]) as _,
                bands.as_ptr().cast(),
            );
            if region.is_invalid() {
                return Err(E_FAIL.into());
            }
            if SetWindowRgn(hwnd, Some(region), false) == 0 {
                let _ = DeleteObject(region.into());
                return Err(E_FAIL.into());
            }
        }
        if let Some(glass) = self.glass.take() {
            // This proxy never takes focus. Paint it as the active frame
            // before enabling DWM, otherwise acrylic uses a flat tint.
            if !TESTING.get() {
                unsafe {
                    SetWindowPos(
                        hwnd,
                        Some(HWND_TOP),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOMOVE | SWP_SHOWWINDOW | SWP_NOACTIVATE,
                    )?;
                }
            }
            unsafe {
                SendMessageW(hwnd, WM_NCACTIVATE, Some(WPARAM(1)), Some(LPARAM(0)));
            }
            if !glass.apply(hwnd, Backdrop::Opaque) {
                return Err(E_FAIL.into());
            }
        }
        self.canvas.end()
    }
}
