//! A single transparent surface stays fixed for the entire transition.
//! The GPU scales one snapshot, or draws a batch of moving fragments.
//! Software fallback retains premultiplied alpha throughout.
use super::*;
use crate::{
    paint::{Bitmap, LauncherDevice, Sprites},
    transition::Dust,
};

#[derive(Clone, Copy)]
pub(super) struct PathSpec {
    pub bounds: RECT,
    pub screen: RECT,
    pub target: Point,
    pub pad: i32,
    pub style: MotionStyle,
}
impl PathSpec {
    pub fn new(b: RECT, target: Point, kind: Kind, style: MotionStyle) -> Self {
        let (w, h) = (width(b), height(b));
        let pad = match style {
            MotionStyle::Fade => 0,
            MotionStyle::Glide => ((w.max(h) as f32 * 0.02) as i32 + 20).min(100),
            MotionStyle::Dust => ((w.min(h) as f32 * 0.28) as i32).clamp(32, 198),
        };
        let mut screen = at(b.left - pad, b.top - pad, w + 2 * pad, h + 2 * pad);
        if style == MotionStyle::Glide && matches!(kind, Fold | Restore) {
            let (x, y) = (target.x.round() as i32, target.y.round() as i32);
            screen.left = screen.left.min(x - w / 20 - 2);
            screen.right = screen.right.max(x + w / 20 + 2);
            screen.top = screen.top.min(y - h / 20 - 18);
            screen.bottom = screen.bottom.max(y + h / 20 + 2);
        }
        Self {
            bounds: b,
            screen,
            target,
            pad,
            style,
        }
    }
    // Coordinates are relative to the stationary animation surface.
    pub fn sample(&self, s: &State, kind: Kind, t: f32) -> (Rect, f32) {
        let b = self.bounds;
        let (w, h) = (width(b) as f32, height(b) as f32);
        let forward = matches!(kind, Open | Restore);
        let progress = if forward { t } else { 1. - t };
        let start = pt(
            (b.left - self.screen.left) as f32,
            (b.top - self.screen.top) as f32,
        );
        if self.style != MotionStyle::Glide {
            return (r(start.x, start.y, w, h), smooth(progress));
        }
        let dock = matches!(kind, Fold | Restore);
        let amount = match kind {
            Open => s.plugins.sample(2, 0, t),
            Close => 1. - s.plugins.sample(2, 1, t),
            _ => s.plugins.sample(2, 2, progress),
        };
        let alpha = s.plugins.sample(2, 3, progress).clamp(0., 1.);
        let scale = lerp(if dock { 0.085 } else { 0.84 }, 1., amount);
        let mid = pt(start.x + 0.5 * w, start.y + 0.5 * h);
        let end = if dock {
            pt(
                self.target.x - self.screen.left as f32,
                self.target.y - self.screen.top as f32,
            )
        } else {
            pt(mid.x, mid.y + 14.)
        };
        let x = lerp(end.x, mid.x, amount);
        let y = lerp(end.y, mid.y, amount)
            - if dock {
                56. * amount * (1. - amount)
            } else {
                0.
            };
        (
            r(
                x - w * scale * 0.5,
                y - h * scale * 0.5,
                w * scale,
                h * scale,
            ),
            alpha,
        )
    }
}

fn draw_client(c: &Canvas, v: &mut View, d: Display, s: &mut State, art: &Art) -> Result<()> {
    let app = v.role.client().ok_or(E_INVALIDARG)?;
    let mut gpu = View::art_for(v.role, art, c)?;
    if app == Preview
        && let Some((key, img)) = &art.photo_src
    {
        gpu.photo = Some((key.clone(), img.upload(c)?));
    }
    v.context(s, d);
    let previous = s.surface_origin;
    s.surface_origin = d.local(v.rc.left, v.rc.top, s.scale);
    c.begin_frame(s.scale);
    c.clear_alpha();
    c.mask(s.screen, 8., 1.);
    ui::scene(s, c, &gpu, ui::Scene::Client(app));
    c.unmask();
    s.surface_origin = previous;
    v.finish(s);
    c.end()
}
pub(super) fn software_snapshot(
    v: &mut View,
    d: Display,
    s: &mut State,
    art: &Art,
) -> Result<Vec<u8>> {
    let (w, h) = (width(v.rc), height(v.rc));
    let c = Canvas::new(None, w as u32, h as u32)?;
    draw_client(&c, v, d, s, art)?;
    let mut src = vec![0; w as usize * h as usize * 4];
    c.copy_bgra(&mut src)?;
    Ok(src)
}
struct Texture {
    image: Bitmap,
    batch: Option<Sprites>,
    canvas: Canvas,
}
enum Renderer {
    Texture(Box<Texture>),
    Fade,
    Particles(Dust, Vec<u8>),
}
pub(super) struct Flight {
    renderer: Renderer,
    path: PathSpec,
    pub duration: f32,
}
impl Flight {
    #[cfg(test)]
    pub(super) fn shown(&self) -> Option<(u32, u32)> {
        if let Renderer::Texture(tex) = &self.renderer {
            tex.canvas.shown()
        } else {
            None
        }
    }
    pub(super) fn new(
        v: &mut View,
        d: Display,
        s: &mut State,
        art: &Art,
        kind: Kind,
        target: Point,
        device: &mut LauncherDevice,
    ) -> Result<(Self, Layer)> {
        let b = v.rc;
        let style = s.pref.window_motion;
        let path = PathSpec::new(b, target, kind, style);
        let duration = style.seconds(
            s.duration(),
            matches!(kind, Fold | Restore),
            matches!(kind, Open | Restore),
        );
        let make = |renderer, layer| {
            (
                Self {
                    renderer,
                    path,
                    duration,
                },
                layer,
            )
        };
        let (w, h) = (width(b) as u32, height(b) as u32);
        let (cw, ch) = (width(path.screen) as u32, height(path.screen) as u32);
        // Limit transient allocations for non-contiguous monitor layouts.
        if u64::from(cw) * u64::from(ch) > 13_000_000 {
            return Err(E_INVALIDARG.into());
        }
        let mut accelerated = || -> Result<_> {
            let layer = Layer::new(path.screen, kind, true)?;
            let canvas = Canvas::launcher(device, layer.hwnd, cw, ch)?;
            let batch = if style == MotionStyle::Dust {
                Some(Sprites::new(&canvas, w, h)?)
            } else {
                None
            };
            let offscreen = canvas.image_target(w, h)?;
            draw_client(&offscreen, v, d, s, art)?;
            let image = offscreen.image()?;
            Ok(make(
                Renderer::Texture(Box::new(Texture {
                    canvas,
                    image,
                    batch,
                })),
                layer,
            ))
        };
        if !(TESTING.get()
            && (std::env::args_os().any(|a| a == "--software-motion")
                || cfg!(test) && std::env::var("LUMA_TEST_VIEW").as_deref() == Ok("software")))
        {
            match accelerated() {
                Ok(pair) => return Ok(pair),
                Err(err) if TESTING.get() => eprintln!("GPU transition fallback: {err}"),
                Err(_) => (),
            }
        }
        let mut layer = Layer::new(path.screen, kind, false)?;
        let pixels = software_snapshot(v, d, s, art)?;
        let renderer = match style {
            MotionStyle::Fade => {
                layer
                    .dib
                    .as_mut()
                    .ok_or(E_FAIL)?
                    .pixels()
                    .copy_from_slice(&pixels);
                Renderer::Fade
            }
            MotionStyle::Dust => Renderer::Particles(Dust::fine(w, h), pixels),
            MotionStyle::Glide => {
                let canvas = Canvas::new(None, cw, ch)?;
                let image = canvas.upload(w, h, &pixels)?;
                Renderer::Texture(Box::new(Texture {
                    canvas,
                    image,
                    batch: None,
                }))
            }
        };
        Ok(make(renderer, layer))
    }
    pub fn paint(&mut self, layer: &mut Layer, s: &State, kind: Kind, t: f32) -> Result<()> {
        let (area, opacity) = self.path.sample(s, kind, t);
        let phase = if matches!(kind, Open | Restore) {
            1. - t
        } else {
            t
        };
        let pad = self.path.pad;
        let rc = self.path.screen;
        match &mut self.renderer {
            Renderer::Texture(tex) => {
                let c = &tex.canvas;
                c.begin_frame(1.);
                c.clear_alpha();
                let result = if let Some(batch) = &mut tex.batch {
                    batch.paint(&tex.image, pad as f32, phase)
                } else {
                    c.bitmap(&tex.image, area, None, opacity);
                    Ok(())
                };
                c.end()?;
                result?;
                if let Some(dib) = &mut layer.dib {
                    dib.paint(layer.hwnd, c, rc)?;
                }
                Ok(())
            }
            Renderer::Fade => layer.dib.as_ref().ok_or(E_FAIL)?.present_alpha(
                layer.hwnd,
                rc,
                (255. * opacity).round() as u8,
            ),
            Renderer::Particles(dust, src) => {
                let dib = layer.dib.as_mut().ok_or(E_FAIL)?;
                dust.paint(
                    src,
                    dib.pixels(),
                    width(rc) as usize * 4,
                    pad as usize,
                    phase,
                );
                dib.present(layer.hwnd, rc)
            }
        }
    }
}
