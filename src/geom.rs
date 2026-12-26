//! All UI coordinates are logical pixels.  The final scale belongs to the render target.
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
#[cfg(windows)]
use windows_numerics::Vector2;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
pub const fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}
impl Point {
    #[cfg(windows)]
    pub fn v(self) -> Vector2 {
        Vector2 {
            X: self.x,
            Y: self.y,
        }
    }
    pub fn distance(self, b: Self) -> f32 {
        (self.x - b.x).hypot(self.y - b.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }
    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }
    pub fn mid(self) -> Point {
        pt(self.cx(), self.cy())
    }
    pub fn end(self) -> f32 {
        self.x + self.w
    }
    pub fn bot(self) -> f32 {
        self.y + self.h
    }
    #[cfg(windows)]
    pub fn native(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.end(),
            bottom: self.bot(),
        }
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.end() && p.y < self.bot()
    }
    pub fn inset(self, d: f32) -> Self {
        self.pad(d, d)
    }
    pub fn pad(self, x: f32, y: f32) -> Self {
        r(self.x + x, self.y + y, self.w - 2. * x, self.h - 2. * y)
    }
    pub fn shift(self, dx: f32, dy: f32) -> Self {
        r(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn centered(self, w: f32, h: f32) -> Self {
        r(self.cx() - w / 2., self.cy() - h / 2., w, h)
    }
    pub fn sq(self, d: f32) -> Self {
        self.centered(d, d)
    }
    pub fn sub(self, x: f32, y: f32, w: f32, h: f32) -> Self {
        r(self.x + x, self.y + y, w, h)
    }
    pub fn row(self, y: f32, h: f32) -> Self {
        self.sub(0., y, self.w, h)
    }
    pub fn intersect(self, b: Self) -> Self {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        r(
            x,
            y,
            (self.end().min(b.end()) - x).max(0.),
            (self.bot().min(b.bot()) - y).max(0.),
        )
    }
    pub fn keep_in(self, bounds: Self) -> Self {
        let w = self.w.min(bounds.w);
        let h = self.h.min(bounds.h);
        r(
            self.x.clamp(bounds.x, (bounds.end() - w).max(bounds.x)),
            self.y.clamp(bounds.y, (bounds.bot() - h).max(bounds.y)),
            w,
            h,
        )
    }
    pub fn mix(self, b: Self, t: f32) -> Self {
        r(
            lerp(self.x, b.x, t),
            lerp(self.y, b.y, t),
            lerp(self.w, b.w, t),
            lerp(self.h, b.h, t),
        )
    }
}
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub u32, pub f32);
pub const fn rgb(hex: u32) -> Color {
    Color(hex, 1.)
}
pub const WHITE: Color = rgb(0xffffff);
pub const BLACK: Color = rgb(0);
impl Color {
    pub const fn a(self, alpha: f32) -> Self {
        Self(self.0, self.1 * alpha)
    }
    #[cfg(windows)]
    pub fn native(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: ((self.0 >> 16) & 255) as f32 / 255.,
            g: ((self.0 >> 8) & 255) as f32 / 255.,
            b: (self.0 & 255) as f32 / 255.,
            a: self.1,
        }
    }
    pub fn mix(self, other: Self, t: f32) -> Self {
        let channel = |s: u32| {
            lerp(
                ((self.0 >> s) & 255) as f32,
                ((other.0 >> s) & 255) as f32,
                t,
            )
            .round() as u32
        };
        Color(
            (channel(16) << 16) | (channel(8) << 8) | channel(0),
            lerp(self.1, other.1, t),
        )
    }
}
