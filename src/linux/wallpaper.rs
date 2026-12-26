use std::path::Path;
#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Kind {
    Picture,
    Gif,
    Video,
    WebP,
}
pub fn kind(path: &Path) -> Kind {
    match path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
        .as_str()
    {
        "gif" => Kind::Gif,
        "webp" => Kind::WebP,
        "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "wmv" | "asf" | "mpg" | "mpeg" | "m2v"
        | "mts" | "m2ts" | "ts" | "flv" | "ogv" | "3gp" | "3g2" | "vob" | "divx" | "mxf"
        | "hevc" | "h264" | "h265" | "av1" | "m2t" | "f4v" => Kind::Video,
        _ => Kind::Picture,
    }
}
pub fn supported(path: &Path) -> bool {
    kind(path) != Kind::Picture
        || matches!(
            path.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "jpe"
                | "bmp"
                | "tif"
                | "tiff"
                | "heic"
                | "heif"
                | "avif"
                | "jfif"
                | "ico"
                | "jxr"
                | "wdp"
        )
}

use crate::{
    assets::{Art, Pixels},
    model::State,
    paint::Canvas,
};
use std::{
    io::Read,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
type Shared = Arc<Mutex<Option<Child>>>;
struct Stream {
    child: Shared,
    input: mpsc::Receiver<Pixels>,
    path: PathBuf,
    fresh: bool,
    fps: u32,
    start: Instant,
}
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}
fn size(w: u32, h: u32, side: u32) -> Option<(u32, u32)> {
    if w == 0 || h == 0 || w.max(h) > 65535 {
        return None;
    }
    let k = (side as f64 / w.max(h) as f64).min(1.);
    Some((
        ((k * w as f64).round() as u32).max(1),
        ((k * h as f64).round() as u32).max(1),
    ))
}
fn decode(path: &Path, tx: mpsc::SyncSender<Pixels>, fps: u32, child: Shared) -> Option<()> {
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let still = kind(path) == Kind::Picture;
    if still && let Ok(p) = crate::platform::load_photo(path, 3840) {
        tx.send(p).ok()?;
        crate::host::wake();
        return Some(());
    }
    if kind(path) == Kind::WebP {
        use image::AnimationDecoder;
        let webp = || {
            image::codecs::webp::WebPDecoder::new(std::io::BufReader::new(
                std::fs::File::open(path).ok()?,
            ))
            .ok()
        };
        if let Some(reader) = webp() {
            if !reader.has_animation() {
                let img = image::open(path).ok()?.thumbnail(3840, 3840).to_rgba8();
                tx.send(rgba(img)).ok()?;
                crate::host::wake();
                return Some(());
            }
            loop {
                let mut count = 0;
                for frame in webp()?.into_frames() {
                    let frame = frame.ok()?;
                    let (a, b) = frame.delay().numer_denom_ms();
                    let delay =
                        Duration::from_millis((a / b.max(1)).clamp(1000 / fps, 5000) as u64);
                    let img = frame.into_buffer();
                    if img.width().max(img.height()) > 4096 {
                        return None;
                    }
                    tx.send(rgba(img)).ok()?;
                    crate::host::wake();
                    count += 1;
                    std::thread::sleep(delay);
                }
                if count <= 1 {
                    return Some(());
                }
            }
        }
    }
    let name = path.to_str()?;
    let spec = crate::platform::command(
        "ffprobe",
        &[
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0:s=x",
            "-i",
            name,
        ],
        Duration::from_secs(8),
    )
    .ok()?;
    let (a, b) = spec.lines().next()?.trim_end_matches('x').split_once('x')?;
    let (w, h) = size(
        a.parse().ok()?,
        b.parse().ok()?,
        if still { 3840 } else { 1920 },
    )?;
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-threads",
        "2",
        "-protocol_whitelist",
        "file",
    ]);
    if !still {
        cmd.args(["-stream_loop", "-1"]);
    }
    cmd.args([
        "-i",
        name,
        "-an",
        "-sn",
        "-dn",
        "-filter_threads",
        "2",
        "-vf",
        &format!("fps={fps},scale={w}:{h}:flags=fast_bilinear,format=bgra"),
        "-threads",
        "1",
        "-f",
        "rawvideo",
        "pipe:1",
    ]);
    let mut running = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = running.stdout.take()?;
    {
        // The owner may have selected another wallpaper while probing.
        let mut slot = child.lock().unwrap();
        if Arc::strong_count(&child) == 1 {
            let _ = running.kill();
            let _ = running.wait();
            return None;
        }
        *slot = Some(running);
    }
    loop {
        let mut bgra = vec![0; (w * h * 4) as usize];
        pipe.read_exact(&mut bgra).ok()?;
        tx.send(Pixels { w, h, bgra }).ok()?;
        crate::host::wake();
        if still {
            return Some(());
        }
    }
}
fn rgba(img: image::RgbaImage) -> Pixels {
    let (w, h) = img.dimensions();
    let mut bgra = img.into_raw();
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        let a = p[3] as u16;
        for c in &mut p[..3] {
            *c = (*c as u16 * a / 255) as u8;
        }
    }
    Pixels { w, h, bgra }
}
#[derive(Default)]
pub struct Player {
    current: Option<Stream>,
    incoming: Option<Stream>,
    last: Option<Instant>,
}
impl Player {
    pub fn select(&mut self, s: &mut State, path: PathBuf, fresh: bool) {
        let (output, input) = mpsc::sync_channel(1);
        let fps = s.pref.wallpaper_fps.clamp(10, 60);
        let child = Shared::default();
        self.incoming = Some(Stream {
            child: child.clone(),
            path: path.clone(),
            input,
            fps,
            fresh,
            start: Instant::now(),
        });
        s.wall_pending = true;
        std::thread::spawn(move || {
            decode(&path, output, fps, child);
            crate::host::wake();
        });
    }
    pub fn running(&self, s: &State) -> bool {
        self.current.is_some() && !s.paused_automatically && !s.pref.pause_wallpaper
    }
    pub fn poll(
        &mut self,
        s: &mut State,
        art: &mut Art,
        canvas: &Canvas,
        covered: bool,
    ) -> (bool, bool) {
        let mut settings = false;
        let mut wall = false;
        if let Some(next) = self.incoming.as_ref() {
            let frame = next.input.try_recv();
            if let Ok(px) = frame {
                let mut active = self.incoming.take().unwrap();
                let (w, h) = (px.w, px.h);
                s.wall_pending = false;
                if art.poster(canvas, px).is_ok() {
                    let moving = kind(&active.path) != Kind::Picture;
                    s.wall_meta = Some((
                        match kind(&active.path) {
                            Kind::Picture => "Image",
                            Kind::Gif => "GIF",
                            Kind::WebP => "WebP",
                            Kind::Video => "FFmpeg",
                        },
                        w,
                        h,
                        moving,
                    ));
                    s.pref.wall = 5;
                    s.pref.picture = active.path.to_string_lossy().to_string();
                    if active.fresh {
                        s.pref.pause_wallpaper = false;
                        s.pref.recent_wallpapers.retain(|p| *p != active.path);
                        s.pref.recent_wallpapers.insert(0, active.path.clone());
                        s.pref.recent_wallpapers.truncate(6);
                        s.mark();
                    }
                    active.fresh = false;
                    self.current = moving.then_some(active);
                    self.last = Some(Instant::now());
                    settings = true;
                    wall = true;
                }
            } else if matches!(frame, Err(mpsc::TryRecvError::Disconnected))
                || next.start.elapsed().as_secs() > 18
            {
                self.incoming = None;
                s.wall_pending = false;
                s.notify(
                    s.t(
                        "Не удалось открыть обои. Проверьте файл и FFmpeg.",
                        "Cannot open wallpaper. Check the file and FFmpeg.",
                    ),
                    None,
                );
                settings = true;
            }
        }
        let paused = self.current.is_some()
            && ((s.pref.battery_saver && s.status.battery.is_some() && !s.status.ac)
                || (s.pref.pause_covered && covered));
        if paused != s.paused_automatically {
            s.paused_automatically = paused;
            settings = true;
        }
        if let Some(active) = &self.current {
            if active.fps != s.pref.wallpaper_fps && self.incoming.is_none() {
                self.select(s, active.path.clone(), false);
            } else if self.running(s)
                && self
                    .last
                    .is_none_or(|t| t.elapsed().as_secs_f32() >= 0.94 / active.fps as f32)
            {
                match active.input.try_recv() {
                    Ok(px) => {
                        wall |= art.update_frame(canvas, &px).is_ok();
                        self.last = Some(Instant::now());
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.current = None;
                        if let Some(meta) = s.wall_meta.as_mut() {
                            meta.3 = false;
                        }
                        settings = true;
                    }
                    _ => (),
                }
            }
        }
        (wall, settings)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_is_bounded() {
        assert_eq!(size(3840, 2160, 1920), Some((1920, 1080)));
        assert_eq!(size(0, 1, 1920), None);
    }
}
