//! Cairo backing stores are shared by all GTK surfaces. Coordinates from the
//! shell are logical points. The window's device scale is applied just once.
use crate::geom::*;
use cairo::{Context, Format, ImageSurface};
use gdk_pixbuf::prelude::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io::{self, Result},
    path::Path,
};
#[path = "symbols.rs"]
mod symbols;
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

pub type Bitmap = ImageSurface;
pub struct Size {
    pub width: f32,
    pub height: f32,
}
pub fn bitmap_size(img: &Bitmap) -> Size {
    Size {
        width: img.width() as f32,
        height: img.height() as f32,
    }
}
#[derive(Clone)]
pub struct TextRun {
    layout: pango::Layout,
    pub width: f32,
    pub height: f32,
}
const U: f32 = pango::SCALE as f32;
impl TextRun {
    pub fn caret(&self, text: &str, byte: usize) -> Rect {
        let (a, _) = self
            .layout
            .cursor_pos(text.floor_char_boundary(byte.min(text.len())) as i32);
        r(
            a.x() as f32 / U,
            a.y() as f32 / U,
            1.,
            a.height() as f32 / U,
        )
    }
    pub fn index_at(&self, text: &str, x: f32, y: f32) -> Option<usize> {
        let (_, idx, trailing) = self.layout.xy_to_index((x * U) as i32, (y * U) as i32);
        let base = text.floor_char_boundary((idx.max(0) as usize).min(text.len()));
        let extra = text[base..]
            .chars()
            .take(trailing.max(0) as usize)
            .map(char::len_utf8)
            .sum::<usize>();
        Some(base + extra)
    }
    pub fn selection(&self, text: &str, sel: std::ops::Range<usize>, origin: Point) -> Vec<Rect> {
        let mut rects = Vec::new();
        if sel.is_empty() {
            return rects;
        }
        for line in self.layout.lines_readonly() {
            let idx = line.start_index();
            if idx as usize >= sel.end {
                break;
            }
            if (idx + line.length()) as usize <= sel.start {
                continue;
            }
            let q = self.caret(text, idx as usize);
            for pair in line
                .x_ranges(sel.start as i32, sel.end as i32)
                .as_chunks::<2>()
                .0
            {
                rects.push(r(
                    origin.x + pair[0] as f32 / U,
                    origin.y + q.y,
                    (pair[1] - pair[0]) as f32 / U,
                    q.h,
                ));
            }
        }
        rects
    }
}
#[derive(PartialEq, Eq, Hash)]
struct CacheKey(String, u32, u32, Face, bool);

pub struct Canvas {
    pub live_backdrop: bool,
    pub surface: ImageSurface,
    ctx: Context,
    scale: Cell<f32>,
    text: pango::Context,
    layouts: RefCell<HashMap<CacheKey, TextRun>>,
    masks: RefCell<Vec<f32>>,
    pub text_shadow: Cell<f32>,
    pub search_caret: Cell<Option<(Rect, Color, bool)>>,
}
thread_local! {
    static GLYPHS: RefCell<HashMap<(char,i32),Bitmap>>=RefCell::new(HashMap::new());
}
fn rgba(c: Color) -> (f64, f64, f64, f64) {
    (
        ((c.0 >> 16) & 255) as f64 / 255.,
        ((c.0 >> 8) & 255) as f64 / 255.,
        (c.0 & 255) as f64 / 255.,
        c.1 as f64,
    )
}
impl Canvas {
    pub fn new(_: Option<()>, width: u32, height: u32) -> Result<Self> {
        let surface = ImageSurface::create(Format::ARgb32, width as i32, height as i32)
            .map_err(io::Error::other)?;
        let ctx = Context::new(&surface).map_err(io::Error::other)?;
        let text = pangocairo::functions::create_context(&ctx);
        text.set_round_glyph_positions(false);
        Ok(Self {
            live_backdrop: false,
            surface,
            ctx,
            scale: Cell::new(1.),
            text,
            layouts: RefCell::default(),
            text_shadow: Cell::default(),
            masks: RefCell::default(),
            search_caret: Cell::new(None),
        })
    }
    pub fn save(&self, path: &Path) -> std::result::Result<(), Box<dyn std::error::Error>> {
        self.surface
            .write_to_png(&mut std::io::BufWriter::new(std::fs::File::create(path)?))?;
        Ok(())
    }
    #[cfg(test)]
    pub fn copy_bgra(&self, out: &mut [u8]) -> Result<()> {
        self.copy_region(
            out,
            self.surface.width(),
            self.surface.height(),
            self.surface.width(),
        )
    }
    #[cfg(test)]
    pub fn copy_region(&self, out: &mut [u8], width: i32, height: i32, stride: i32) -> Result<()> {
        if width <= 0
            || height <= 0
            || stride < width
            || width > self.surface.width()
            || height > self.surface.height()
            || out.len() < stride as usize * height as usize * 4
        {
            return Err(io::Error::other("bad destination"));
        }
        let stride_in = self.surface.stride() as usize;
        self.surface
            .with_data(|buf| {
                for (a, b) in buf
                    .chunks_exact(stride_in)
                    .zip(out.chunks_exact_mut(stride as usize * 4))
                    .take(height as usize)
                {
                    b[..width as usize * 4].copy_from_slice(&a[..width as usize * 4]);
                }
            })
            .map_err(|e| io::Error::other(e.to_string()))
    }
    fn clear(&self, col: Color) {
        self.ctx.set_operator(cairo::Operator::Source);
        self.ink(col);
        let _ = self.ctx.paint();
        self.ctx.set_operator(cairo::Operator::Over);
    }
    pub fn clear_alpha(&self) {
        self.clear(BLACK.a(0.))
    }
    pub fn begin(&self, scale: f32) {
        self.begin_frame(scale);
        self.clear(BLACK);
    }
    pub fn begin_frame(&self, scale: f32) {
        self.search_caret.set(None);
        self.scale.set(scale);
        self.reset();
    }
    pub fn end(&self) -> Result<()> {
        self.surface.flush();
        self.ctx.status().map_err(io::Error::other)
    }
    fn ink(&self, c: Color) {
        let (r, g, b, a) = rgba(c);
        self.ctx.set_source_rgba(r, g, b, a);
    }
    fn shape(&self, b: Rect, rad: f32) {
        use std::f64::consts::{FRAC_PI_2 as Q, PI};
        let c = &self.ctx;
        let (x, y, w, h) = (
            b.x as f64,
            b.y as f64,
            b.w.max(0.) as f64,
            b.h.max(0.) as f64,
        );
        let t = (rad as f64).min(w.min(h) * 0.5);
        c.new_path();
        if t < 0.001 {
            c.rectangle(x, y, w, h);
            return;
        }
        c.arc(x + w - t, y + t, t, -Q, 0.);
        c.arc(x + w - t, y + h - t, t, 0., Q);
        c.arc(x + t, y + h - t, t, Q, PI);
        c.arc(x + t, y + t, t, PI, PI + Q);
        c.close_path();
    }
    pub fn rect(&self, b: Rect, c: Color) {
        self.round(b, 0., c)
    }
    pub fn round(&self, b: Rect, rad: f32, c: Color) {
        self.shape(b, rad);
        self.ink(c);
        let _ = self.ctx.fill();
    }
    pub fn rim(&self, b: Rect, rad: f32, c: Color, w: f32) {
        self.shape(b, rad);
        self.ink(c);
        self.ctx.set_line_width(w as f64);
        let _ = self.ctx.stroke();
    }
    pub fn line(&self, a: Point, b: Point, c: Color, w: f32) {
        self.ink(c);
        self.ctx.set_line_width(w as f64);
        self.ctx.new_path();
        self.ctx.move_to(a.x as f64, a.y as f64);
        self.ctx.line_to(b.x as f64, b.y as f64);
        let _ = self.ctx.stroke();
    }
    pub fn dot(&self, x: f32, y: f32, rad: f32, c: Color) {
        self.ctx.new_path();
        self.ctx
            .arc(x as f64, y as f64, rad as f64, 0., std::f64::consts::TAU);
        self.ink(c);
        let _ = self.ctx.fill();
    }
    pub fn gradient(&self, b: Rect, rad: f32, a: Color, z: Color) {
        self.linear(b, rad, pt(b.cx(), b.y), pt(b.cx(), b.bot()), a, z);
    }
    pub fn linear(&self, b: Rect, rad: f32, p: Point, q: Point, a: Color, z: Color) {
        let g = cairo::LinearGradient::new(p.x as f64, p.y as f64, q.x as f64, q.y as f64);
        for (t, c) in [(0., a), (1., z)] {
            let (r, gc, b, a) = rgba(c);
            g.add_color_stop_rgba(t, r, gc, b, a);
        }
        self.shape(b, rad);
        let _ = self.ctx.set_source(g);
        let _ = self.ctx.fill();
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
        let _ = self.ctx.save();
        self.shape(b, 0.);
        self.ctx.clip();
    }
    pub fn unclip(&self) {
        let _ = self.ctx.restore();
    }
    pub fn mask(&self, b: Rect, rad: f32, alpha: f32) {
        let _ = self.ctx.save();
        self.shape(b, rad);
        self.ctx.clip();
        if alpha < 1. {
            self.ctx.push_group();
        }
        self.masks.borrow_mut().push(alpha);
    }
    pub fn unmask(&self) {
        if let Some(alpha) = self.masks.borrow_mut().pop() {
            if alpha < 1. {
                let _ = self.ctx.pop_group_to_source();
                let _ = self.ctx.paint_with_alpha(alpha as f64);
            }
            self.unclip();
        }
    }
    pub fn scaled(&self, scale: f32, center: Point, paint: impl FnOnce()) {
        if scale == 1. {
            return paint();
        }
        let previous = self.ctx.matrix();
        self.ctx.translate(
            (center.x * (1. - scale)) as f64,
            (center.y * (1. - scale)) as f64,
        );
        self.ctx.scale(scale as f64, scale as f64);
        paint();
        self.ctx.set_matrix(previous);
    }
    pub fn transform(&self, scale: f32, from: Point, to: Point) {
        self.reset();
        self.ctx.translate(
            (to.x - from.x * scale) as f64,
            (to.y - from.y * scale) as f64,
        );
        self.ctx.scale(scale as f64, scale as f64);
    }
    pub fn reset(&self) {
        self.ctx.identity_matrix();
        let s = self.scale.get() as f64;
        self.ctx.scale(s, s);
    }
    pub fn upload(&self, w: u32, h: u32, bgra: &[u8]) -> Result<Bitmap> {
        self.owned_bitmap(crate::assets::Pixels {
            w,
            h,
            bgra: bgra.to_vec(),
        })
    }
    pub fn owned_bitmap(&self, pixels: crate::assets::Pixels) -> Result<Bitmap> {
        let crate::assets::Pixels { w, h, bgra } = pixels;
        if w == 0 || h == 0 || w > 32767 || h > 32767 || bgra.len() != w as usize * h as usize * 4 {
            return Err(io::Error::other("invalid pixel data"));
        }
        ImageSurface::create_for_data(bgra, Format::ARgb32, w as i32, h as i32, w as i32 * 4)
            .map_err(io::Error::other)
    }
    pub fn bitmap(&self, img: &Bitmap, b: Rect, src: Option<Rect>, opacity: f32) {
        let s = src.unwrap_or_else(|| r(0., 0., img.width() as f32, img.height() as f32));
        if [b.w, b.h, s.w, s.h, opacity]
            .iter()
            .any(|&v| v <= 0. || !v.is_finite())
        {
            return;
        }
        self.clip(b);
        self.ctx.translate(b.x as f64, b.y as f64);
        self.ctx.scale((b.w / s.w) as f64, (b.h / s.h) as f64);
        let _ = self.ctx.set_source_surface(img, -s.x as f64, -s.y as f64);
        let p = self.ctx.source();
        p.set_extend(cairo::Extend::Pad);
        p.set_filter(cairo::Filter::Bilinear);
        let _ = self.ctx.paint_with_alpha(opacity as f64);
        self.unclip();
    }
    pub fn cover(&self, img: &Bitmap, b: Rect, rad: f32, opacity: f32) {
        let size = bitmap_size(img);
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
        let size = bitmap_size(img);
        let k = (b.w / size.width).min(b.h / size.height);
        self.bitmap(img, b.centered(size.width * k, size.height * k), None, 1.);
    }

    pub fn run(&self, s: &str, size: f32, face: Face, max_w: f32, wrap: bool) -> TextRun {
        let max_w = max_w.clamp(1., 1_000_000.).ceil();
        let key = CacheKey(s.to_string(), size.to_bits(), max_w.to_bits(), face, wrap);
        if let Some(run) = self.layouts.borrow().get(&key) {
            return run.clone();
        }
        let mut desc = pango::FontDescription::new();
        desc.set_family(if face == Mono {
            "JetBrains Mono,DejaVu Sans Mono,monospace"
        } else {
            "Inter,Cantarell,Noto Sans,DejaVu Sans,sans-serif"
        });
        desc.set_weight(match face {
            Medium => pango::Weight::Semibold,
            Bold => pango::Weight::Bold,
            Light => pango::Weight::Light,
            _ => pango::Weight::Normal,
        });
        desc.set_absolute_size(size as f64 * U as f64);
        let layout = pango::Layout::new(&self.text);
        layout.set_font_description(Some(&desc));
        layout.set_width((max_w * U) as i32);
        if wrap {
            layout.set_wrap(pango::WrapMode::WordChar);
        } else {
            layout.set_single_paragraph_mode(true);
            layout.set_ellipsize(pango::EllipsizeMode::End);
        }
        if s.contains('\0') {
            layout.set_text(&s.replace('\0', " "));
        } else {
            layout.set_text(s);
        }
        let (w, h) = layout.size();
        let run = TextRun {
            layout,
            width: (w as f32 / U).min(max_w),
            height: h as f32 / U,
        };
        if s.len() < 512 {
            let mut cache = self.layouts.borrow_mut();
            if cache.len() >= 900 {
                cache.clear();
            }
            cache.insert(key, run.clone());
        }
        run
    }
    pub fn place(&self, run: &TextRun, p: Point, c: Color) {
        let shade = self.text_shadow.get();
        if shade > 0. {
            self.ink(BLACK.a(shade * c.1));
            self.ctx.move_to(p.x as f64, p.y as f64 + 1.);
            pangocairo::functions::show_layout(&self.ctx, &run.layout);
        }
        self.ink(c);
        self.ctx.move_to(p.x as f64, p.y as f64);
        pangocairo::functions::show_layout(&self.ctx, &run.layout);
    }
    fn vector(&self, s: &str, b: Rect, sz: f32, c: Color, a: Align) -> Option<()> {
        let svg = symbols::vector(s)?;
        let side = (sz * self.scale.get()).round().clamp(6., 256.) as i32;
        let code = s.chars().next()?;
        let mask = GLYPHS.with_borrow_mut(|cache| -> Option<Bitmap> {
            if let Some(mask) = cache.get(&(code, side)) {
                return Some(mask.clone());
            }
            let loader = gdk_pixbuf::PixbufLoader::with_type("svg").ok()?;
            loader.set_size(side, side);
            loader.write(svg.as_bytes()).ok()?;
            loader.close().ok()?;
            let buffer = loader.pixbuf()?;
            let surface = ImageSurface::create(Format::A8, side, side).ok()?;
            let ctx = Context::new(&surface).ok()?;
            gdk::prelude::GdkContextExt::set_source_pixbuf(&ctx, &buffer, 0., 0.);
            ctx.paint().ok()?;
            if cache.len() >= 512 {
                cache.clear();
            }
            cache.insert((code, side), surface.clone());
            Some(surface)
        })?;
        let x = match a {
            Start => b.x,
            Center => b.cx() - sz * 0.5,
            End => b.end() - sz,
        };
        let k = self.scale.get() as f64;
        let _ = self.ctx.save();
        self.ctx.translate(
            (x as f64 * k).round() / k,
            ((b.cy() - sz * 0.5) as f64 * k).round() / k,
        );
        self.ctx.scale(1. / k, 1. / k);
        self.ink(c);
        let _ = self.ctx.mask_surface(mask, 0., 0.);
        self.unclip();
        Some(())
    }
    pub fn width(&self, s: &str, sz: f32, f: Face) -> f32 {
        self.run(s, sz, f, 16000., false).width
    }
    pub fn label(&self, s: &str, b: Rect, sz: f32, f: Face, c: Color, a: Align) {
        if s.is_empty() || b.w < 1. || b.h <= 0. || c.1 <= 0. {
            return;
        }
        if f == Symbols && self.vector(s, b, sz, c, a).is_some() {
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
