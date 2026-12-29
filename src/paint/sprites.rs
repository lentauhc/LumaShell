//! A single batched draw per frame. All fragments reference the same image.
use super::*;
use crate::transition::Dust;

pub(crate) struct Sprites {
    context: ID2D1DeviceContext3,
    batch: ID2D1SpriteBatch,
    dust: Dust,
    areas: Vec<D2D_RECT_F>,
    colors: Vec<D2D1_COLOR_F>,
}
impl Sprites {
    pub fn new(canvas: &Canvas, w: u32, h: u32) -> Result<Self> {
        let context: ID2D1DeviceContext3 = canvas.target.cast()?;
        let dust = Dust::fine(w, h);
        let source: Vec<_> = dust
            .pieces
            .iter()
            .map(|p| D2D_RECT_U {
                left: p.x,
                top: p.y,
                right: p.x + p.w,
                bottom: p.y + p.h,
            })
            .collect();
        let batch = unsafe { context.CreateSpriteBatch()? };
        let areas = vec![D2D_RECT_F::default(); source.len()];
        let colors = vec![
            D2D1_COLOR_F {
                r: 1.,
                g: 1.,
                b: 1.,
                a: 1.
            };
            source.len()
        ];
        unsafe {
            batch.AddSprites(
                source.len() as u32,
                areas.as_ptr(),
                Some(source.as_ptr()),
                Some(colors.as_ptr()),
                None,
                size_of::<D2D_RECT_F>() as u32,
                size_of::<D2D_RECT_U>() as u32,
                size_of::<D2D1_COLOR_F>() as u32,
                0,
            )?;
        }
        Ok(Self {
            context,
            batch,
            dust,
            areas,
            colors,
        })
    }
    pub fn paint(&mut self, image: &Bitmap, pad: f32, phase: f32) -> Result<()> {
        for ((piece, area), color) in self
            .dust
            .pieces
            .iter()
            .zip(&mut self.areas)
            .zip(&mut self.colors)
        {
            if let Some((rect, alpha)) = piece.at(phase) {
                *area = rect.shift(pad, pad).native();
                color.a = alpha;
            } else {
                *area = Default::default();
                color.a = 0.;
            }
        }
        let n = self.areas.len() as u32;
        unsafe {
            self.batch.SetSprites(
                0,
                n,
                Some(self.areas.as_ptr()),
                None,
                Some(self.colors.as_ptr()),
                None,
                size_of::<D2D_RECT_F>() as u32,
                0,
                size_of::<D2D1_COLOR_F>() as u32,
                0,
            )?;
            self.context.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            self.context.DrawSpriteBatch(
                &self.batch,
                0,
                n,
                image,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                D2D1_SPRITE_OPTIONS_CLAMP_TO_SOURCE_RECTANGLE,
            );
            self.context
                .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        Ok(())
    }
}
