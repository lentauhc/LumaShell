//! Textures and CPU-side copies. The supplied PNG is the atlas, not a screenshot
//! displayed under the controls. Every icon and surface is composited separately.
use crate::{geom::*, paint::*};
#[cfg(target_os = "linux")]
use std::io::Result;
use std::{collections::HashMap, path::Path};
#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, GENERIC_READ},
        Graphics::Imaging::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{HSTRING, Result},
};

#[derive(Clone)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
#[derive(Clone)]
pub struct Texture {
    pub bitmap: Bitmap,
    pub transparent: bool,
}
impl Pixels {
    #[cfg(target_os = "linux")]
    pub fn into_texture(self, c: &Canvas) -> Result<Texture> {
        Ok(Texture {
            transparent: self.bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 255),
            bitmap: c.owned_bitmap(self)?,
        })
    }
    pub fn texture(&self, c: &Canvas) -> Result<Texture> {
        Ok(Texture {
            bitmap: self.upload(c)?,
            transparent: self.bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 255),
        })
    }
    pub fn upload(&self, c: &Canvas) -> Result<Bitmap> {
        c.upload(self.w, self.h, &self.bgra)
    }
    pub fn generate(w: u32, h: u32, mut f: impl FnMut(u32, u32) -> [u8; 4]) -> Self {
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                bgra.extend_from_slice(&f(x, y));
            }
        }
        Self { w, h, bgra }
    }
    #[cfg(windows)]
    fn preview(&self) -> Self {
        // Settings shows the wallpaper inside small cards. Never duplicate
        // the desktop's full 4K texture in that window or its animation.
        let ratio = (840. / self.w.max(self.h) as f32).min(1.);
        let w = ((self.w as f32 * ratio).round() as u32).max(1);
        let h = ((self.h as f32 * ratio).round() as u32).max(1);
        let original =
            image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(self.w, self.h, &self.bgra)
                .unwrap();
        Self {
            w,
            h,
            bgra: image::imageops::thumbnail(&original, w, h).into_raw(),
        }
    }
    pub fn blur(&self) -> Self {
        // Blur a reduced texture only when the wallpaper changes.
        use image::imageops::{blur, thumbnail};
        let src =
            image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(self.w, self.h, &self.bgra)
                .unwrap();
        let w = self.w.min(288);
        let h = ((self.h as f32 * w as f32 / self.w as f32).round() as u32).clamp(1, 320);
        let mini = thumbnail(&src, w, h);
        Self {
            w,
            h,
            bgra: blur(&mini, 5.2).into_raw(),
        }
    }
}

#[cfg(target_os = "linux")]
pub use crate::platform::load_photo;
#[cfg(windows)]
pub fn load_photo(path: &Path, max_side: u32) -> Result<Pixels> {
    unsafe {
        let fac: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = fac.CreateDecoderFromFilename(
            &HSTRING::from(path.as_os_str()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        decode_photo(&fac, &decoder, max_side)
    }
}

#[cfg(windows)]
fn decode_photo(
    fac: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
    max_side: u32,
) -> Result<Pixels> {
    unsafe {
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 180_000_000 {
            return Err(E_INVALIDARG.into());
        }
        let converter = fac.CreateFormatConverter()?;
        if w.max(h) > max_side {
            let k = max_side as f32 / w.max(h) as f32;
            w = ((w as f32 * k).round() as u32).max(1);
            h = ((h as f32 * k).round() as u32).max(1);
            let scaler = fac.CreateBitmapScaler()?;
            scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeFant)?;
            converter.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )?;
        } else {
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.,
                WICBitmapPaletteTypeCustom,
            )?;
        }
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        converter.CopyPixels(std::ptr::null(), 4 * w, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}

// Recreate the full-size bitmap after a device change even if the original
// file is moved. Keep the file's bytes only when smaller than its BGRA image.
#[cfg(windows)]
pub struct PhotoBackup {
    bytes: Vec<u8>,
    preview: Pixels,
}

#[cfg(windows)]
fn decode_wallpaper(bytes: &[u8]) -> Result<Pixels> {
    decode_bytes(bytes, 5120)
}
#[cfg(windows)]
pub fn decode_bytes(bytes: &[u8], max_side: u32) -> Result<Pixels> {
    unsafe {
        let fac: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream =
            windows::Win32::UI::Shell::SHCreateMemStream(Some(bytes)).ok_or(E_INVALIDARG)?;
        let decoder =
            fac.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        decode_photo(&fac, &decoder, max_side)
    }
}

#[cfg(windows)]
pub fn load_wallpaper(path: &Path) -> Result<(Pixels, Option<PhotoBackup>)> {
    use std::io::Read;
    const LIMIT: u64 = 24 * 1024 * 1024;
    if let Ok(file) = std::fs::File::open(path)
        && file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
    {
        let mut bytes = Vec::new();
        if file.take(LIMIT + 1).read_to_end(&mut bytes).is_ok()
            && bytes.len() <= LIMIT as usize
            && let Ok(pixels) = decode_wallpaper(&bytes)
        {
            let backup = (pixels.bgra.len() > bytes.len() + 3 * 1024 * 1024).then(|| {
                bytes.shrink_to_fit();
                PhotoBackup {
                    bytes,
                    preview: pixels.preview(),
                }
            });
            return Ok((pixels, backup));
        }
    }
    load_photo(path, 5120).map(|pixels| (pixels, None))
}

#[cfg(windows)]
enum WallSource {
    Raw {
        pixels: Pixels,
        animated: bool,
        preview: std::cell::OnceCell<Pixels>,
    },
    Photo {
        staging: std::cell::RefCell<Option<Pixels>>,
        backup: PhotoBackup,
    },
}
#[cfg(windows)]
impl WallSource {
    fn new(pixels: Pixels, backup: Option<PhotoBackup>, animated: bool) -> std::rc::Rc<Self> {
        std::rc::Rc::new(match backup {
            Some(backup) => Self::Photo {
                staging: std::cell::RefCell::new(Some(pixels)),
                backup,
            },
            None => Self::Raw {
                pixels,
                animated,
                preview: Default::default(),
            },
        })
    }
    fn shareable(&self) -> bool {
        !matches!(self, Self::Raw { animated: true, .. })
    }
    fn upload(&self, c: &Canvas) -> Result<Bitmap> {
        match self {
            Self::Raw { pixels, .. } => pixels.upload(c),
            Self::Photo { staging, backup } => match staging.borrow().as_ref() {
                Some(pixels) => pixels.upload(c),
                None => decode_wallpaper(&backup.bytes)?.upload(c),
            },
        }
    }
    fn preview(&self) -> &Pixels {
        match self {
            Self::Photo { backup, .. } => &backup.preview,
            Self::Raw {
                pixels, preview, ..
            } => preview.get_or_init(|| pixels.preview()),
        }
    }
}

fn wallpaper(atlas: &image::RgbImage) -> Pixels {
    // Leave the middle untouched; the very top and foot sample only clean
    // wallpaper texels. This also works with the Dock hidden or on the side.
    Pixels::generate(1610, 1046, |x, y| {
        let fy = y as f32;
        let fx = x as f32;
        if y <= 875 {
            // Interpolate only under the two menu clusters. This preserves
            // the thin diagonal highlight that reaches the very top edge.
            if (6..=28).contains(&y) && (x <= 414 || x >= 1292) {
                let a = atlas.get_pixel(x, 5).0;
                let b = atlas.get_pixel(x, 29).0;
                let sample =
                    |i: usize| lerp(a[i] as f32, b[i] as f32, (fy - 5.) / 24.).round() as u8;
                return [sample(2), sample(1), sample(0), 255];
            }
            let [r, g, b] = atlas.get_pixel(x, y).0;
            return [b, g, r, 255];
        }
        let foot = ((fx - 74.) / 14.).min((1537. - fx) / 14.).clamp(0., 1.);
        let sy = fy - 86. * ((fy - 875.) / 170.).powi(2) * foot;
        let depth = (fy - sy).max(0.);
        let shift = (depth * (0.28 - 0.0019 * depth)) * ((fx - 130.) / 290.).clamp(0., 1.);
        let sample_x = (fx + shift).clamp(1., 1608.);
        let sx = sample_x as u32;
        let a = atlas.get_pixel(sx, sy as u32).0;
        let b = atlas.get_pixel(sx, (sy as u32 + 1).min(1045)).0;
        let u = atlas.get_pixel(sx + 1, sy as u32).0;
        let v = atlas.get_pixel(sx + 1, (sy as u32 + 1).min(1045)).0;
        let get = |i: usize| {
            lerp(
                lerp(a[i] as f32, b[i] as f32, sy.fract()),
                lerp(u[i] as f32, v[i] as f32, sy.fract()),
                sample_x.fract(),
            )
            .round() as u8
        };
        [get(2), get(1), get(0), 255]
    })
}
const ICON_X: [u32; 23] = [
    107, 162, 218, 273, 328, 384, 439, 494, 550, 605, 661, 716, 771, 827, 882, 937, 993, 1048,
    1104, 1159, 1214, 1270, 1325,
];
fn icon(atlas: &image::RgbImage, i: usize) -> Pixels {
    use image::imageops::{FilterType, crop_imm, resize};
    // Reconstruct a larger, antialiased texture for HiDPI, Launchpad and
    // magnification. Re-evaluate the silhouette at the destination scale.
    const K: u32 = 3;
    let image = crop_imm(atlas, ICON_X[i], 983, 42, 42);
    let high = resize(&*image, 42 * K, 42 * K, FilterType::Lanczos3);
    Pixels::generate(42 * K, 42 * K, |x, y| {
        let [r, g, b] = high.get_pixel(x, y).0;
        let dx = (((x as f32 + 0.5) / K as f32 - 21.).abs() - 10.65).max(0.);
        let dy = (((y as f32 + 0.5) / K as f32 - 21.).abs() - 10.65).max(0.);
        let a = ((10.22 - dx.hypot(dy)) * K as f32 + 0.5).clamp(0., 1.);
        [
            (b as f32 * a) as u8,
            (g as f32 * a) as u8,
            (r as f32 * a) as u8,
            (255. * a) as u8,
        ]
    })
}
fn apple(atlas: &image::RgbImage) -> Pixels {
    Pixels::generate(18, 20, |x, y| {
        let b = atlas.get_pixel(19 + x, 7 + y).0[2] as f32;
        let a = ((b - 83.) * 1.5).clamp(0., 255.) as u8;
        [a, a, a, a]
    })
}
pub fn landscape(id: usize, w: u32, h: u32) -> Pixels {
    // A set of original flowing, layered backgrounds. Noise breaks up banding.
    let palettes = [
        [
            0x27177b, 0x98cfff, 0xe5c5ff, 0x7265fb, 0x292cb7, 0x171444, 0x595edc,
        ],
        [
            0x014a79, 0xacfff0, 0xd4f5fa, 0x02accd, 0x01549f, 0x02345b, 0x008589,
        ],
        [
            0x743c8d, 0xffc98b, 0xffe1b4, 0xfa7559, 0xb33565, 0x4d1f61, 0x291841,
        ],
        [
            0x090b18, 0x595e74, 0xb6bbd0, 0x373c54, 0x17182e, 0x050811, 0x32374a,
        ],
    ];
    let pal = palettes[id.saturating_sub(1) % palettes.len()].map(rgb);
    let mut seed = 18321u32;
    Pixels::generate(w, h, |ix, iy| {
        let x = ix as f32 / w as f32;
        let y = iy as f32 / h as f32;
        let a = (x * 5.5 + id as f32).sin();
        let b = (x * 7.2 + 1.7).cos();
        let mut color = pal[0].mix(pal[1], (y * 1.33 + 0.34 * x + 0.15 * a).clamp(0., 1.));
        let glow = ((x - 0.68) * 1.6).hypot(y - 0.4);
        color = color.mix(pal[2], 0.58 * (1. - glow * 2.).max(0.).powi(2));
        if id == 3 && glow < 0.1 {
            color = color.mix(rgb(0xffefce), ((0.1 - glow) * h as f32).min(1.));
        }
        let layers = [
            0.42 + 0.12 * a + 0.09 * b,
            0.50 + 0.2 * (x * 4. - 0.55).sin() + 0.07 * b,
            0.78 + 0.17 * a - 0.2 * x,
            0.80 + 0.15 * b - 0.12 * a,
        ];
        for (i, s) in layers.into_iter().enumerate() {
            let t = y - s;
            let tone = pal[i + 3].mix(pal[(i + 4).min(6)], (t * 2.4 + 0.25 * x).clamp(0., 1.));
            let tone = tone.mix(
                pal[2],
                (1. - t.abs() * 3.).max(0.).powi(4) * (0.13 + 0.22 * x),
            );
            let edge = (t * h as f32 + 0.5).clamp(0., 1.);
            color = color.mix(tone, edge);
        }
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((seed >> 24) as f32 / 255. - 0.5) * 3.;
        let v = |sh: u32| ((((color.0 >> sh) & 255) as f32 + noise).clamp(0., 255.)) as u8;
        [v(0), v(8), v(16), 255]
    })
}

// The original Dock material is sampled only in gaps between glyphs.
// Interpolating the palette keeps the tint when the shelf changes width.
fn silk_palette(src: &image::RgbImage) -> Pixels {
    let mut stops = vec![103];
    for x in ICON_X.windows(2) {
        stops.push((x[0] + 42 + x[1]) / 2);
    }
    stops.extend([1375, 1395, 1456, 1507]);
    Pixels::generate(403, 17, |u, v| {
        let x = (u * 4).clamp(103, 1507);
        let y = (973 + v * 4).min(1036);
        let i = stops.partition_point(|&k| k < x).clamp(1, stops.len() - 1);
        let (l, r) = (stops[i - 1], stops[i]);
        let t = (x - l) as f32 / (r - l) as f32;
        let sample = |sx: u32, ch: usize| {
            (0..3)
                .map(|n| src.get_pixel(sx + n - 1, y).0[ch] as f32)
                .sum::<f32>()
                / 3.
        };
        let v = |i: usize| lerp(sample(l, i), sample(r, i), t).round() as u8;
        [v(2), v(1), v(0), 255]
    })
}
struct Small {
    icons: Vec<Pixels>,
    logo: Pixels,
    silk: Pixels,
    original_frost: std::rc::Rc<Pixels>,
    #[cfg(windows)]
    original: std::rc::Rc<WallSource>,
    thumbs: Vec<Pixels>,
}
pub struct Art {
    #[cfg(windows)]
    source: std::rc::Rc<WallSource>,
    #[cfg(windows)]
    shared_wall: std::cell::OnceCell<Bitmap>,
    #[cfg(windows)]
    pub photo_src: Option<(String, Pixels)>,
    small: std::rc::Rc<Small>,
    pub extra_src: std::rc::Rc<std::cell::RefCell<HashMap<String, Pixels>>>,
    #[cfg(windows)]
    frost_src: std::rc::Rc<Pixels>,
    #[cfg(windows)]
    source_only: bool,
    pub silk: Bitmap,
    pub wall: Bitmap,
    pub frost: Bitmap,
    pub lens: std::cell::OnceCell<Bitmap>,
    pub cover: std::cell::RefCell<Option<(crate::now_playing::Cover, Bitmap)>>,
    pub samples: Vec<Bitmap>,
    pub logo: Bitmap,
    icons: [std::cell::OnceCell<Bitmap>; 23],
    pub extra: std::cell::RefCell<HashMap<String, Texture>>,
    pub photo: Option<(String, Bitmap)>,
    pub wall_id: usize,
}
impl Art {
    pub fn new(c: &Canvas, wall_id: usize, custom: &str) -> Result<Self> {
        Self::create(c, wall_id, custom, false)
    }
    pub fn create(c: &Canvas, wall_id: usize, custom: &str, source_only: bool) -> Result<Self> {
        let atlas = image::load_from_memory(include_bytes!("../assets/reference.png"))
            .expect("bundled atlas")
            .to_rgb8();
        let pixels = wallpaper(&atlas);
        let frost_src = std::rc::Rc::new(pixels.blur());
        let small = std::rc::Rc::new(Small {
            original_frost: frost_src.clone(),
            #[cfg(windows)]
            original: WallSource::new(pixels, None, false),
            thumbs: (1..5).map(|i| landscape(i, 232, 138)).collect(),
            icons: (0..23).map(|i| icon(&atlas, i)).collect(),
            logo: apple(&atlas),
            silk: silk_palette(&atlas),
        });
        let silk = small.silk.upload(c)?;
        let icons = Default::default();
        let logo = small.logo.upload(c)?;
        #[cfg(windows)]
        let wall = if source_only {
            logo.clone()
        } else {
            small.original.upload(c)?
        };
        #[cfg(target_os = "linux")]
        let wall = c.owned_bitmap(pixels)?;
        let frost = frost_src.upload(c)?;
        let mut samples = vec![wall.clone()];
        if !source_only {
            for thumb in &small.thumbs {
                samples.push(thumb.upload(c)?);
            }
        }
        let mut this = Self {
            #[cfg(windows)]
            source: small.original.clone(),
            #[cfg(windows)]
            shared_wall: Default::default(),
            #[cfg(windows)]
            source_only,
            #[cfg(windows)]
            photo_src: None,
            silk,
            small,
            extra_src: Default::default(),
            #[cfg(windows)]
            frost_src,
            wall,
            frost,
            samples,
            logo,
            icons,
            extra: Default::default(),
            lens: Default::default(),
            cover: Default::default(),
            photo: None,
            wall_id: 0,
        };
        if wall_id > 0 {
            let _ = this.select(c, wall_id, custom);
        }
        Ok(this)
    }
    /// Each render target needs its own bitmap, but only for icons it actually draws.
    pub fn icon(&self, c: &Canvas, index: usize) -> Option<&Bitmap> {
        let slot = self.icons.get(index)?;
        if slot.get().is_none() {
            let _ = slot.set(self.small.icons[index].upload(c).ok()?);
        }
        slot.get()
    }
    #[cfg(windows)]
    pub fn strip(&self, c: &Canvas) -> Result<Self> {
        self.panel_assets(c, true)
    }
    #[cfg(windows)]
    pub fn panel_assets(&self, c: &Canvas, needs_glass: bool) -> Result<Self> {
        let icons = Default::default();
        let logo = self.small.logo.upload(c)?;
        // The island and firefly never sample wallpaper textures. Reuse
        // the tiny logo for the unused bitmap slots on these surfaces.
        let frost = if needs_glass {
            self.frost_src.upload(c)?
        } else {
            logo.clone()
        };
        Ok(Self {
            silk: if needs_glass {
                self.small.silk.upload(c)?
            } else {
                logo.clone()
            },
            source: self.source.clone(),
            shared_wall: Default::default(),
            source_only: false,
            #[cfg(windows)]
            photo_src: None,
            small: self.small.clone(),
            extra_src: self.extra_src.clone(),
            frost_src: self.frost_src.clone(),
            wall: frost.clone(),
            frost,
            icons,
            logo,
            samples: Vec::new(),
            extra: Default::default(),
            lens: Default::default(),
            cover: Default::default(),
            photo: None,
            wall_id: self.wall_id,
        })
    }
    #[cfg(windows)]
    pub fn for_window(&self, c: &Canvas, full: bool, settings: bool) -> Result<Self> {
        let mut out = self.strip(c)?;
        if settings {
            out.wall = self.source.preview().upload(c)?;
        } else if full {
            // One texture for compatible desktops. Direct2D rejects sharing
            // across resource domains, so keep the original upload fallback.
            out.wall = if c.is_hwnd() && self.source_only && self.source.shareable() {
                if let Some(first) = self.shared_wall.get() {
                    c.share_bitmap(first).or_else(|_| self.source.upload(c))?
                } else {
                    let first = self.source.upload(c)?;
                    let _ = self.shared_wall.set(first.clone());
                    first
                }
            } else {
                self.source.upload(c)?
            };
        }
        if settings {
            out.samples.push(if self.wall_id == 0 {
                out.wall.clone()
            } else {
                self.small.original_frost.upload(c)?
            });
            for p in &self.small.thumbs {
                out.samples.push(p.upload(c)?);
            }
        }
        Ok(out)
    }
    #[cfg(windows)]
    pub fn outdated(&self, host: &Art) -> bool {
        !std::rc::Rc::ptr_eq(&self.source, &host.source)
    }
    #[cfg(windows)]
    pub fn reset_displays(&mut self) {
        self.shared_wall.take();
    }
    #[cfg(windows)]
    pub fn release_staging(&self) {
        if let WallSource::Photo { staging, .. } = &*self.source
            && self.shared_wall.get().is_some()
        {
            staging.borrow_mut().take();
        }
    }
    // Bitmaps belong to a render target. Share the decoded source across displays,
    // then upload on first use on this specific target, including offscreen frames.
    pub fn texture(&self, c: &Canvas, key: &str) -> Option<Texture> {
        if let Some(img) = self.extra.borrow().get(key) {
            return Some(img.clone());
        }
        let img = self.extra_src.borrow().get(key)?.texture(c).ok()?;
        self.extra.borrow_mut().insert(key.to_owned(), img.clone());
        Some(img)
    }
    #[cfg(target_os = "linux")]
    pub fn poster(&mut self, c: &Canvas, pixels: Pixels) -> Result<()> {
        self.set_wall(c, pixels, 5)
    }
    #[cfg(windows)]
    pub fn poster(
        &mut self,
        c: &Canvas,
        pixels: Pixels,
        backup: Option<PhotoBackup>,
        animated: bool,
    ) -> Result<()> {
        self.set_wall(c, pixels, 5, (backup, animated))
    }
    fn set_wall(
        &mut self,
        c: &Canvas,
        pixels: Pixels,
        id: usize,
        #[cfg(windows)] info: (Option<PhotoBackup>, bool),
    ) -> Result<()> {
        let frost_src = std::rc::Rc::new(pixels.blur());
        let frost = frost_src.upload(c)?;
        #[cfg(windows)]
        {
            let wall = if self.source_only {
                self.logo.clone()
            } else {
                pixels.upload(c)?
            };
            self.frost_src = frost_src;
            self.wall = wall;
            self.shared_wall.take();
            self.source = WallSource::new(pixels, info.0, info.1);
        }
        #[cfg(target_os = "linux")]
        {
            self.wall = c.owned_bitmap(pixels)?;
        }
        self.frost = frost;
        self.wall_id = id;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    pub fn update_frame(&mut self, c: &Canvas, px: Pixels) -> Result<()> {
        self.wall = c.owned_bitmap(px)?;
        Ok(())
    }
    #[cfg(windows)]
    pub fn update_frame(&mut self, c: &Canvas, px: &Pixels) -> Result<()> {
        let size = unsafe { self.wall.GetPixelSize() };
        if size.width == px.w && size.height == px.h && self.wall_id == 5 {
            unsafe {
                self.wall
                    .CopyFromMemory(None, px.bgra.as_ptr().cast(), px.w * 4)
            }?;
        } else {
            self.wall = px.upload(c)?;
        }
        Ok(())
    }
    pub fn select(&mut self, c: &Canvas, id: usize, path: &str) -> Result<()> {
        if id == 0 {
            let frost = self.small.original_frost.upload(c)?;
            #[cfg(windows)]
            {
                self.frost_src = self.small.original_frost.clone();
                self.shared_wall.take();
                self.source = self.small.original.clone();
            }
            self.frost = frost;
            self.wall = self.samples[0].clone();
            self.wall_id = 0;
            return Ok(());
        }
        let pixels = match id {
            1..=4 => landscape(id, 1920, 1200),
            _ => load_photo(Path::new(path), 3840)?,
        };
        #[cfg(windows)]
        return self.set_wall(c, pixels, id, (None, false));
        #[cfg(target_os = "linux")]
        self.set_wall(c, pixels, id)
    }
    pub fn dock_frost(&self, c: &Canvas, screen: Rect, b: Rect, rad: f32, fit: u8, opacity: f32) {
        if opacity <= 0. {
            return;
        }
        let size = bitmap_size(&self.frost);
        let (x, y) = (screen.w / size.width, screen.h / size.height);
        let bounds = match fit {
            2 => screen,
            1 => screen.centered(size.width * x.min(y), size.height * x.min(y)),
            _ => screen.centered(size.width * x.max(y), size.height * x.max(y)),
        };
        let part = b.intersect(bounds);
        if part.w <= 0. || part.h <= 0. {
            return;
        }
        let (sx, sy) = (size.width / bounds.w, size.height / bounds.h);
        let src = r(
            (part.x - bounds.x) * sx,
            (part.y - bounds.y) * sy,
            part.w * sx,
            part.h * sy,
        );
        c.mask(b, rad, 1.);
        c.bitmap(&self.frost, part, Some(src), opacity);
        c.unmask();
    }
    pub fn glass(&self, c: &Canvas, screen: Rect, b: Rect, rad: f32, fill: Color, opacity: f32) {
        if opacity > 0. {
            let size = bitmap_size(&self.frost);
            let k = (screen.w / size.width).max(screen.h / size.height);
            let src = r(
                (b.x - screen.cx()) / k + size.width * 0.5,
                (b.y - screen.cy()) / k + size.height * 0.5,
                b.w / k,
                b.h / k,
            );
            c.mask(b, rad, 1.);
            c.bitmap(&self.frost, b, Some(src), opacity);
            c.unmask();
        }
        c.round(b, rad, fill);
    }
}

#[cfg(all(windows, test))]
#[test]
fn wallpaper_reupload_preserves_every_pixel() {
    let _com = crate::platform::Apartment::new().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/reference.png");
    let direct = load_photo(&path, 5120).unwrap();
    let (pixels, backup) = load_wallpaper(&path).unwrap();
    assert!(backup.is_some());
    assert!(pixels.bgra == direct.bgra);
    let c = Canvas::new(None, direct.w, direct.h).unwrap();
    let mut host = Art::create(&c, 0, "", true).unwrap();
    host.poster(&c, pixels, backup, false).unwrap();
    let first = host.source.upload(&c).unwrap();
    assert!(host.shared_wall.set(first).is_ok());
    host.release_staging();
    let WallSource::Photo { staging, .. } = &*host.source else {
        panic!()
    };
    assert!(staging.borrow().is_none());
    host.reset_displays();
    assert!(host.source.preview().bgra == direct.preview().bgra);
    let reloaded = host.for_window(&c, true, false).unwrap();
    c.begin(1.);
    c.bitmap(
        &reloaded.wall,
        r(0., 0., direct.w as f32, direct.h as f32),
        None,
        1.,
    );
    c.end().unwrap();
    let mut out = vec![0u8; direct.bgra.len()];
    c.copy_bgra(&mut out).unwrap();
    assert!(direct.bgra == out);
    host.poster(&c, direct, None, true).unwrap();
    assert!(!host.source.shareable());
    assert!(reloaded.outdated(&host));
}
