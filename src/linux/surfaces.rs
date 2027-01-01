//! Independently invalidated surfaces. Popovers and the Dock have precise
//! input regions, so transparent pixels never swallow clicks in other apps.
use super::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::rc::Rc;
#[derive(Clone)]
pub struct Display {
    pub monitor: gdk::Monitor,
    pub rect: Bounds,
    pub primary: bool,
    pub device: i32,
}
impl Display {
    pub fn enumerate() -> Vec<Self> {
        let Some(d) = gdk::Display::default() else {
            return Vec::new();
        };
        let primary = d.primary_monitor();
        (0..d.n_monitors())
            .filter_map(|i| {
                let m = d.monitor(i)?;
                let g = m.geometry();
                if g.width() < 1 || g.height() < 1 {
                    return None;
                }
                Some(Self {
                    primary: primary.as_ref().map_or(i == 0, |p| *p == m),
                    device: m.scale_factor().max(1),
                    rect: at(g.x(), g.y(), g.width(), g.height()),
                    monitor: m,
                })
            })
            .collect()
    }
    pub fn apply(&self, s: &mut State) {
        s.dpi = 1.;
        let w = self.rect.width() as f32;
        let h = self.rect.height() as f32;
        s.scale = s.pref.scale.min((w / 812.).min(h / 612.).max(0.35));
        s.screen = r(0., 0., w / s.scale, h / s.scale);
        s.display_size = s.screen;
    }
    pub fn local(&self, x: i32, y: i32, scale: f32) -> Point {
        pt(
            (x - self.rect.left) as f32 / scale,
            (y - self.rect.top) as f32 / scale,
        )
    }
    fn device(&self, b: Rect, k: f32) -> Bounds {
        at(
            self.rect.left + (b.x * k).round() as i32,
            self.rect.top + (b.y * k).round() as i32,
            (b.w * k).round() as i32,
            (b.h * k).round() as i32,
        )
    }
}
pub fn at(x: i32, y: i32, w: i32, h: i32) -> Bounds {
    Bounds {
        left: x,
        top: y,
        right: x + w.max(1),
        bottom: y + h.max(1),
    }
}
impl Bounds {
    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}
#[derive(PartialEq, Eq, Clone, Copy, Hash, Debug)]
pub enum Role {
    Desktop,
    Top,
    Dock,
    Overlay,
    Client(App),
    Notice,
    Island,
    Firefly,
    Update,
    Windowed,
}
use Role::*;
impl Role {
    pub fn bar(self) -> bool {
        matches!(self, Top | Dock)
    }
    pub fn client(self) -> Option<App> {
        if let Client(a) = self { Some(a) } else { None }
    }
    pub fn label(self, s: &State) -> String {
        if let Client(a) = self {
            return a.title(s.en()).to_string();
        }
        format!("Luma Shell · {self:?}")
    }
    pub fn bounds(self, d: &Display, s: &State) -> Bounds {
        let scale = s.scale;
        let r = d.rect;
        let (x, y, w, h) = (r.left, r.top, r.width(), r.height());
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

struct Dispersal {
    dust: crate::transition::Dust,
    output: cairo::ImageSurface,
}
impl Dispersal {
    fn new(w: i32, h: i32) -> Option<Self> {
        if w < 1 || h < 1 || w as i64 * h as i64 > 13_000_000 {
            return None;
        }
        let output = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
        Some(Self {
            dust: crate::transition::Dust::fine(w as u32, h as u32),
            output,
        })
    }
    fn render(&mut self, src: &cairo::ImageSurface, phase: f32) -> Option<()> {
        let stride = self.output.stride() as usize;
        if src.stride() != src.width() * 4 {
            return None;
        }
        let mut dst = self.output.data().ok()?;
        src.with_data(|pixels| self.dust.paint(pixels, &mut dst, stride, 0, phase))
            .ok()
    }
}

#[derive(Default)]
pub struct Frame {
    pub surface: Option<cairo::ImageSurface>,
    pub scale: i32,
    pub size: (i32, i32),
    pub radius: f64,
    pub alpha: f64,
    pub zoom: f64,
    pub bend: (f64, f64),
    dust: Option<Dispersal>,
}
impl Frame {
    fn disperse(&mut self, phase: f32) -> Option<()> {
        let src = self.surface.as_ref()?;
        if self
            .dust
            .as_ref()
            .is_none_or(|d| d.output.width() != src.width() || d.output.height() != src.height())
        {
            self.dust = Dispersal::new(src.width(), src.height());
        }
        self.dust.as_mut()?.render(src, phase)
    }
    fn paint(&self, c: &cairo::Context) {
        let Some(src) = self
            .dust
            .as_ref()
            .map(|d| &d.output)
            .or(self.surface.as_ref())
        else {
            return;
        };
        let _ = c.save();
        c.set_operator(cairo::Operator::Source);
        c.set_source_rgba(0., 0., 0., 0.);
        let _ = c.paint();
        let (w, h) = (self.size.0 as f64, self.size.1 as f64);
        let z = self.zoom.max(0.01);
        c.translate(w * (1. - z) * 0.5, h * (1. - z) * 0.5);
        c.scale(z, z);
        if self.radius > 0. {
            use std::f64::consts::FRAC_PI_2 as Q;
            let v = self.radius;
            c.new_path();
            for (x, y, t) in [
                (w - v, v, -Q),
                (w - v, h - v, 0.),
                (v, h - v, Q),
                (v, v, Q * 2.),
            ] {
                c.arc(x, y, v, t, t + Q);
            }
            c.close_path();
            c.clip();
        }
        let k = self.scale.max(1) as f64;
        c.scale(1. / k, 1. / k);
        let (dx, dy) = self.bend;
        if dx.abs() + dy.abs() > 0.2 {
            // Map shared strip boundaries to a continuous source, with both
            // ends pinned. Translating every strip separately can sample past
            // the bitmap or skip whole lines on a fast upward drag.
            let rows = (h * k).max(1.);
            let strips = (rows / 4.).ceil().clamp(1., 220.) as i32;
            let lag = (dy * k).clamp(-0.18 * rows, 0.18 * rows);
            let source = |y: f64| y - lag * 4. * (y / rows) * (1. - y / rows);
            c.set_antialias(cairo::Antialias::None);
            let mut a = 0.;
            let mut from = 0.;
            for i in 1..=strips {
                let b = (rows * i as f64 / strips as f64).round();
                let to = source(b);
                let t = (a + b) / (2. * rows);
                let amp = (t * std::f64::consts::PI * 0.55).sin() * t;
                let _ = c.save();
                c.rectangle(0., a, w * k, b - a);
                c.clip();
                c.translate(0., a);
                c.scale(1., (b - a) / (to - from));
                let _ = c.set_source_surface(src, dx * amp * k, -from);
                (a, from) = (b, to);
                let _ = c.paint_with_alpha(self.alpha);
                let _ = c.restore();
            }
        } else {
            let _ = c.set_source_surface(src, 0., 0.);
            let _ = c.paint_with_alpha(self.alpha);
        }
        let _ = c.restore();
    }
}
pub struct View {
    pub id: usize,
    pub role: Role,
    pub display: usize,
    pub win: gtk::Window,
    pub rect: Bounds,
    pub canvas: Canvas,
    pub frame: Rc<RefCell<Frame>>,
    pub device: i32,
    pub dirty: bool,
    pub animating: bool,
    pub transition: bool,
    pub visible: bool,
    pub minimized: bool,
    pub full: bool,
    pub desired: Option<Rect>,
    pub zoomed: bool,
    pub tile: Option<bool>,
    pub last_move: Instant,
    pub sway: (f64, f64),
    pub pointer: Point,
    pub hover: Act,
    map: Map,
    motion: Motion,
    pub zone: i32,
    pub drag_files: Rc<RefCell<Vec<String>>>,
}
impl View {
    pub fn hits(&self) -> &[Hit] {
        &self.map.hits
    }
    pub fn xid(&self) -> Option<u32> {
        self.win
            .window()?
            .downcast::<gdkx11::X11Window>()
            .ok()
            .map(|w| w.xid() as u32)
    }
    pub fn new(
        id: usize,
        role: Role,
        index: usize,
        d: &Display,
        s: &State,
        layer: bool,
    ) -> Result<Self> {
        let rect = role.bounds(d, s);
        let win = gtk::Window::new(gtk::WindowType::Toplevel);
        win.set_title(&role.label(s));
        win.set_role(&format!("luma-{:?}", role));
        win.set_icon_name(Some("luma-shell"));
        win.set_decorated(role == Windowed);
        win.set_app_paintable(true);
        if let Some(screen) = gdk::Screen::default()
            && let Some(v) = screen.rgba_visual()
        {
            win.set_visual(Some(&v));
        }
        if !matches!(role, Client(_) | Windowed) {
            win.set_resizable(false);
            win.set_skip_taskbar_hint(true);
            win.set_skip_pager_hint(true);
            win.set_focus_on_map(role == Overlay);
            win.set_accept_focus(matches!(role, Desktop | Overlay));
            if layer {
                win.init_layer_shell();
                win.set_monitor(&d.monitor);
                win.set_namespace(match role {
                    Desktop => "luma-desktop",
                    Top => "luma-menubar",
                    Dock => "luma-dock",
                    _ => "luma-popover",
                });
                win.set_layer(match role {
                    Desktop => Layer::Background,
                    Top | Dock => Layer::Top,
                    _ => Layer::Overlay,
                });
                win.set_keyboard_mode(match role {
                    Overlay => KeyboardMode::Exclusive,
                    Desktop if gtk_layer_shell::protocol_version() >= 4 => KeyboardMode::OnDemand,
                    _ => KeyboardMode::None,
                });
                win.set_exclusive_zone(-1);
            } else {
                win.set_type_hint(match role {
                    Desktop => gdk::WindowTypeHint::Desktop,
                    _ => gdk::WindowTypeHint::Dock,
                });
                if role == Desktop {
                    win.set_keep_below(true);
                } else {
                    win.set_keep_above(true);
                }
                win.stick();
            }
        } else if role == Windowed {
            win.set_title("Luma Shell");
            win.set_default_size(
                (rect.width() - 120).clamp(640, 1360),
                (rect.height() - 130).clamp(480, 860),
            );
            win.set_position(gtk::WindowPosition::Center);
        } else if let Client(a) = role {
            win.set_resizable(!a.fixed());
            win.set_default_size(rect.width(), rect.height());
            if !layer {
                win.move_(rect.left, rect.top);
            }
        }
        let frame = Rc::new(RefCell::new(Frame {
            alpha: 1.,
            zoom: 1.,
            ..Default::default()
        }));
        let draw = frame.clone();
        win.connect_draw(move |_, c| {
            draw.borrow().paint(c);
            glib::Propagation::Stop
        });
        let drag_files = Rc::new(RefCell::new(Vec::new()));
        super::events::connect(id, role, &win, drag_files.clone());
        let mut v = Self {
            id,
            role,
            display: index,
            win,
            rect,
            canvas: Canvas::new(None, 1, 1)?,
            frame,
            device: d.device,
            dirty: true,
            transition: false,
            animating: false,
            visible: false,
            minimized: false,
            full: false,
            desired: None,
            zoomed: false,
            tile: None,
            last_move: Instant::now(),
            sway: (0., 0.),
            pointer: pt(-2000., -2000.),
            hover: Act::None,
            map: Map::default(),
            motion: Motion::init(s),
            zone: -999,
            drag_files,
        };
        if !matches!(role, Client(_) | Windowed) {
            v.place(rect, d, s, layer);
        }
        Ok(v)
    }
    pub fn place(&mut self, rect: Bounds, d: &Display, s: &State, layer: bool) {
        let win = &self.win;
        self.rect = rect;
        self.dirty = true;
        if layer {
            let (top, bottom, left, right) = match self.role {
                Top => (true, false, true, true),
                Dock if s.pref.side == 1 => (true, true, true, false),
                Dock if s.pref.side == 2 => (true, true, false, true),
                Dock => (false, true, true, true),
                Notice => (true, false, false, true),
                Island | Firefly => (true, false, true, false),
                Update => (false, true, true, false),
                _ => (true, true, true, true),
            };
            for (e, on) in [
                (Edge::Top, top),
                (Edge::Bottom, bottom),
                (Edge::Left, left),
                (Edge::Right, right),
            ] {
                win.set_anchor(e, on);
            }
            if matches!(self.role, Island | Firefly) {
                win.set_layer_shell_margin(Edge::Left, rect.left - d.rect.left);
                win.set_layer_shell_margin(Edge::Top, rect.top - d.rect.top);
            } else if self.role == Update {
                win.set_layer_shell_margin(Edge::Left, rect.left - d.rect.left);
                win.set_layer_shell_margin(Edge::Bottom, d.rect.bottom - rect.bottom);
            }
        } else {
            win.move_(rect.left, rect.top);
        }
        win.set_size_request(rect.width(), rect.height());
        win.resize(rect.width(), rect.height());
    }
    pub fn reserve(&mut self, d: &Display, s: &State, x: Option<&x11::X11>, shown: bool) {
        if !self.role.bar() {
            return;
        }
        let k = s.scale;
        let (side, zone) = if self.role == Top {
            (2, (35. * k).ceil() as i32)
        } else {
            let side = match s.pref.side {
                1 => 0,
                2 => 1,
                _ => 3,
            };
            let reserve = if s.pref.hide {
                0
            } else {
                let area = s.work_area();
                let space = match s.pref.side {
                    1 => area.x,
                    2 => s.screen.w - area.end(),
                    _ => s.screen.h - area.bot(),
                };
                (space * k).round() as i32
            };
            (side, reserve)
        };
        let target = if shown { zone } else { 0 };
        let code = target + side as i32 * 10000;
        if self.zone == code {
            return;
        }
        if let Some(x) = x {
            if let Some(id) = self.xid() {
                x.strut(id, d.rect, side, target, d.device);
            } else {
                return;
            }
        } else {
            self.win
                .set_exclusive_zone(if target == 0 { -1 } else { target });
        }
        self.zone = code;
    }
    pub fn context(&mut self, s: &mut State, d: &Display) {
        d.apply(s);
        s.layout.display = self.display;
        if self.role == Windowed {
            s.resize(self.rect.width() as u32, self.rect.height() as u32);
        } else if self.role.client().is_some() {
            s.screen = r(
                0.,
                0.,
                self.rect.width() as f32 / s.scale,
                self.rect.height() as f32 / s.scale,
            );
        }
        s.pointer = self.pointer;
        s.hover = self.hover;
        if matches!(self.role, Dock | Overlay | Windowed) {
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
        if matches!(self.role, Dock | Overlay | Windowed) {
            self.motion.save(s);
        }
        self.swap_map(s);
    }

    pub fn local(&self, s: &State, d: &Display, x: f64, y: f64) -> Point {
        let p = pt(x as f32 / s.scale, y as f32 / s.scale);
        if matches!(self.role, Client(_) | Windowed) {
            p
        } else {
            let offset = d.local(self.rect.left, self.rect.top, s.scale);
            pt(p.x + offset.x, p.y + offset.y)
        }
    }
    fn input(&self, s: &State, origin: Point) {
        if !matches!(self.role, Dock | Notice | Update | Island | Firefly) {
            return;
        }
        let region = cairo::Region::create();
        let add = |b: Rect| {
            let x = (b.x - origin.x) * s.scale;
            let y = (b.y - origin.y) * s.scale;
            let _ = region.union_rectangle(&cairo::RectangleInt::new(
                x.floor() as i32,
                y.floor() as i32,
                (b.w * s.scale).ceil() as i32,
                (b.h * s.scale).ceil() as i32,
            ));
        };
        for hit in &s.hits {
            add(hit.rect);
        }
        if self.role == Dock {
            let b = s.dock_area;
            let thickness = if s.dock_visible <= 0.22 {
                3.
            } else {
                b.w.min(b.h) + 3. + s.pref.style.margin
            };
            add(match s.pref.side {
                1 => r(0., b.y, thickness, b.h),
                2 => r(s.screen.w - thickness, b.y, thickness, b.h),
                _ => r(b.x, s.screen.h - thickness, b.w, thickness),
            });
        }
        self.win.input_shape_combine_region(Some(&region));
    }
    pub fn paint(&mut self, s: &mut State, d: &Display, art: &Art) -> Result<()> {
        let (w, h) = (self.rect.width(), self.rect.height());
        let device = self.win.scale_factor().max(1);
        let size = ((w * device) as u32, (h * device) as u32);
        if self.canvas.surface.width() != size.0 as i32
            || self.canvas.surface.height() != size.1 as i32
        {
            self.canvas = Canvas::new(None, size.0, size.1)?;
        }
        self.device = device;
        self.context(s, d);
        s.animating = false;
        if matches!(self.role, Dock | Overlay) {
            s.arrange_dock();
            if self.role == Overlay && s.panel == Panel::Launchpad {
                s.animating |= s.animate_grid();
            }
        }
        if self.role == Desktop {
            s.animating |= s.animate_icon();
        }
        if self.role == Windowed {
            s.advance();
        }
        self.animating = s.animating;
        // Without a compositor, transparent ARGB pixels would appear black.
        self.canvas.live_backdrop = gdk::Screen::default().is_some_and(|s| s.is_composited())
            && self.win.visual().is_some_and(|visual| visual.depth() == 32);
        let c = &self.canvas;
        let origin = d.local(self.rect.left, self.rect.top, s.scale);
        s.surface_origin = origin;
        let scale = s.scale * device as f32;
        if self.role.bar() {
            s.hits = ui::edge_scaled(s, c, art, self.role == Top, origin, scale);
        } else {
            c.begin(scale);
            let scene = match self.role {
                Desktop => ui::Scene::Wallpaper(d.primary),
                Client(app) => ui::Scene::Client(app),
                Overlay => ui::Scene::Overlay,
                Windowed => ui::Scene::All,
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
            ui::scene(s, c, art, scene);
            c.reset();
        }
        c.end()?;
        self.input(s, origin);
        {
            let mut f = self.frame.borrow_mut();
            f.surface = Some(c.surface.clone());
            f.scale = device;
            f.size = (w, h);
            f.radius = if self.role.client().is_some() && !self.full && !self.zoomed {
                (s.scale * 17.) as f64
            } else {
                0.
            };
        }
        s.prepare_icons();
        self.finish(s);
        self.dirty = false;
        self.win.queue_draw();
        Ok(())
    }
    /// Redraw the retained window surface while springing or fading. Layout
    /// and text shaping remain untouched throughout a transition.
    pub fn animate(&mut self, s: &State) {
        let Some(a) = self.role.client() else {
            return;
        };
        let mut zoom = 1.;
        let mut alpha = 1.;
        let mut bend = (0., 0.);
        let mut active = false;
        let mut dust = None;
        let exit = s.leaving.as_ref().filter(|exit| exit.win.app == a);
        if s.transitions()
            && let Some(start) = exit.map(|v| v.at).or_else(|| s.win(a).map(|w| w.start))
        {
            use crate::transition::{Style, smooth};
            let fold = exit.is_some_and(|v| v.fold);
            let style = s.pref.window_motion;
            let t =
                start.elapsed().as_secs_f32() / style.seconds(s.duration(), fold, exit.is_none());
            if t < 1. {
                active = true;
                let phase = if exit.is_some() { t } else { 1. - t };
                match style {
                    Style::Glide if exit.is_some() => {
                        let progress = s.plugins.sample(2, if fold { 2 } else { 1 }, t) as f64;
                        alpha = 1. - progress;
                        zoom = 1. - progress * (if fold { 0.72 } else { 0.07 });
                    }
                    Style::Glide => {
                        zoom = 0.89 + 0.11 * s.plugins.sample(2, 0, t) as f64;
                        alpha = s.plugins.sample(2, 3, t) as f64;
                    }
                    Style::Fade => alpha = 1. - smooth(phase) as f64,
                    Style::Dust => dust = Some(phase),
                }
            }
        }
        let age = self.last_move.elapsed().as_secs_f32();
        if s.pref.motion && s.plugins.local_jelly() && self.sway != (0., 0.) && age < 0.65 {
            let k = s
                .plugins
                .sample(3, 2 + s.pref.jelly_strength.min(2) as u32, age) as f64;
            bend = (self.sway.0 * k, self.sway.1 * k);
            active = true;
        } else {
            self.sway = (0., 0.);
        }
        if active || self.transition {
            let mut frame = self.frame.borrow_mut();
            if let Some(phase) = dust {
                if frame.disperse(phase).is_none() {
                    frame.dust = None;
                    alpha = 1. - crate::transition::smooth(phase) as f64;
                }
            } else {
                frame.dust = None;
            }
            frame.zoom = zoom;
            frame.alpha = alpha.clamp(0., 1.);
            frame.bend = bend;
            self.win.queue_draw();
        }
        self.transition = active;
    }
    pub fn stop_transition(&mut self) {
        self.transition = false;
        let mut frame = self.frame.borrow_mut();
        frame.dust = None;
        frame.alpha = 1.;
        frame.zoom = 1.;
        frame.bend = (0., 0.);
    }
    pub fn show(&mut self, on: bool) {
        if self.visible == on {
            return;
        }
        self.visible = on;
        if on {
            self.dirty = true;
            self.win.show_all();
            if !matches!(self.role, Windowed | Client(_)) && !self.win.is_layer_window() {
                self.win.stick();
            }
            if self.role == Overlay {
                self.win.present();
            }
        } else {
            self.win.hide();
        }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        self.win.hide();
        // No callback captures a widget reference. GTK otherwise keeps a
        // toplevel alive after the last application reference is dropped.
        unsafe {
            self.win.destroy();
        }
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;
    #[test]
    fn fast_jelly_bends_keep_every_interior_scanline_opaque() {
        for scale in [1, 2] {
            let (w, h) = (229, 139);
            let (sw, sh) = (w * scale, h * scale);
            let mut src = cairo::ImageSurface::create(cairo::Format::ARgb32, sw, sh).unwrap();
            src.data().unwrap().fill(255);
            let mut f = Frame {
                surface: Some(src),
                scale,
                size: (w, h),
                alpha: 1.,
                zoom: 1.,
                ..Default::default()
            };
            let output = cairo::ImageSurface::create(cairo::Format::ARgb32, sw, sh).unwrap();
            let c = cairo::Context::new(&output).unwrap();
            c.scale(scale as f64, scale as f64);
            for zoom in [1., 0.93, 1.05] {
                f.zoom = zoom;
                for bend in [(45., -36.), (-45., 36.), (0., -1.), (-15., 22.)] {
                    f.bend = bend;
                    f.paint(&c);
                    let inset = ((1. - zoom).max(0.) * sh as f64 * 0.5).ceil() as i32 + 3;
                    output
                        .with_data(|out| {
                            for row in inset..sh - inset {
                                let a = out[((row * sw + sw / 2) * 4 + 3) as usize];
                                assert_eq!(
                                    a, 255,
                                    "row={row}, scale={scale}, zoom={zoom}, bend={bend:?}"
                                );
                            }
                        })
                        .unwrap();
                }
            }
        }
    }
    #[test]
    fn cairo_dust_keeps_source_and_premultiplied_alpha() {
        let (w, h) = (165, 111);
        let mut source = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        let pixels = [20u8, 40, 80, 103].repeat((w * h) as usize);
        source.data().unwrap().copy_from_slice(&pixels);
        let mut f = Frame {
            surface: Some(source.clone()),
            scale: 1,
            size: (w, h),
            alpha: 1.,
            zoom: 1.,
            ..Default::default()
        };
        let output = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        let c = cairo::Context::new(&output).unwrap();
        for phase in [0., 0.52, 1., 0.] {
            f.disperse(phase).unwrap();
            f.paint(&c);
            output
                .with_data(|out| {
                    if phase == 0. {
                        assert!(out == pixels);
                    } else if phase == 1. {
                        assert!(out.iter().all(|&v| v == 0));
                    } else {
                        assert!(out.contains(&103) && out.contains(&0));
                        assert!(
                            out.as_chunks::<4>()
                                .0
                                .iter()
                                .all(|p| p[..3].iter().all(|&v| v <= p[3]))
                        );
                    }
                })
                .unwrap();
        }
        f.dust = None;
        f.alpha = 0.5;
        f.paint(&c);
        output
            .with_data(|out| assert!((50..=53).contains(&out[3])))
            .unwrap();
        source.with_data(|buf| assert!(buf == pixels)).unwrap();
    }
}
