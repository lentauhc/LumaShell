//! Asynchronous wallpaper player. Exactly one decoder per source, shared by
//! every display. There is one pending frame and one spare buffer. Slow
//! consumers never create a queue proportional to movie length.
use crate::{
    assets::{self, Pixels},
    platform,
};
use image::{AnimationDecoder, ImageDecoder};
use std::{
    fs::File,
    io::{BufReader, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        Media::MediaFoundation::*,
        System::{
            Com::StructuredStorage::PROPVARIANT,
            Threading::{CREATE_NO_WINDOW, GetCurrentThreadId},
        },
        UI::WindowsAndMessaging::{PostThreadMessageW, WM_NULL},
    },
    core::{GUID, HSTRING, Interface},
};
type MediaResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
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
pub struct Frame {
    pub pixels: Pixels,
    pub backup: Option<assets::PhotoBackup>,
    pub backend: &'static str,
    pub animated: bool,
    pub cycle: u64,
    pub serial: u64,
}
struct Pending {
    frame: Option<Frame>,
    spare: Vec<u8>,
    error: Option<String>,
}
struct Shared {
    ui: u32,
    closed: AtomicBool,
    paused: AtomicBool,
    fps: AtomicU32,
    pending: Mutex<Pending>,
}
pub struct Player {
    pub path: PathBuf,
    shared: Arc<Shared>,
    thread: thread::Thread,
}
impl Player {
    pub fn start(path: PathBuf, fps: u32, paused: bool) -> MediaResult<Self> {
        if !path.is_absolute() || !path.is_file() || !supported(&path) {
            return Err("Failed to open wallpaper".into());
        }
        let shared = Arc::new(Shared {
            ui: unsafe { GetCurrentThreadId() },
            closed: AtomicBool::new(false),
            paused: AtomicBool::new(paused),
            fps: AtomicU32::new(fps.clamp(10, 60)),
            pending: Mutex::new(Pending {
                frame: None,
                spare: vec![],
                error: None,
            }),
        });
        let handle = {
            let src = path.clone();
            let pipe = shared.clone();
            thread::Builder::new()
                .name("Luma wallpaper".into())
                .spawn(move || {
                    let mut clock = Presenter {
                        pipe: pipe.clone(),
                        next: Instant::now(),
                        last: None,
                        serial: 0,
                        cycle: 0,
                    };
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        clock.play(&src).map_err(|e| e.to_string())
                    }));
                    if !pipe.closed.load(Ordering::Acquire) && !matches!(result, Ok(Ok(()))) {
                        let msg = result
                            .err()
                            .map(|_| "Wallpaper decoder stopped".to_owned())
                            .unwrap_or_else(|| "Cannot decode media".to_owned());
                        if let Ok(mut pending) = pipe.pending.lock() {
                            pending.error = Some(msg);
                        }
                        pipe.notify();
                    }
                })?
        };
        Ok(Self {
            path,
            shared,
            thread: handle.thread().clone(),
        })
    }
    pub fn take(&self) -> Option<Frame> {
        self.shared.pending.lock().ok()?.frame.take()
    }
    pub fn recycle(&self, mut data: Vec<u8>) {
        if let Ok(mut p) = self.shared.pending.lock() {
            data.clear();
            p.spare = data;
        }
    }
    pub fn error(&self) -> Option<String> {
        self.shared.pending.lock().ok()?.error.take()
    }
    pub fn control(&self, paused: bool, fps: u32) {
        self.shared.fps.store(fps.clamp(10, 60), Ordering::Release);
        if self.shared.paused.swap(paused, Ordering::AcqRel) != paused {
            self.thread.unpark();
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Release);
        self.thread.unpark();
    }
}
impl Shared {
    fn notify(&self) {
        unsafe {
            let _ = PostThreadMessageW(self.ui, WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
struct Presenter {
    pipe: Arc<Shared>,
    next: Instant,
    last: Option<Instant>,
    serial: u64,
    cycle: u64,
}
impl Presenter {
    fn done(&self) -> bool {
        self.pipe.closed.load(Ordering::Acquire)
    }
    fn wait(&mut self) -> bool {
        while !self.done() {
            if self.serial > 0 && self.pipe.paused.load(Ordering::Acquire) {
                thread::park_timeout(Duration::from_secs(2));
                self.next = Instant::now();
                self.last = None;
                continue;
            }
            let now = Instant::now();
            if self.next <= now {
                if now.duration_since(self.next) > Duration::from_millis(125) {
                    self.next = now;
                }
                return true;
            }
            thread::park_timeout(self.next - now);
        }
        false
    }
    fn should_draw(&mut self, delay: Duration) -> bool {
        let now = self.next;
        self.next += delay.clamp(Duration::from_millis(4), Duration::from_secs(120));
        let fps = self.pipe.fps.load(Ordering::Relaxed).max(1);
        let limit = Duration::from_secs_f64(1. / fps as f64);
        if self.last.is_some_and(|prev| {
            now.saturating_duration_since(prev) + Duration::from_micros(800) < limit
        }) {
            return false;
        }
        self.last = Some(next_slot(self.last, now, limit));
        true
    }
    fn buffer(&self, len: usize) -> Vec<u8> {
        let mut bytes = self
            .pipe
            .pending
            .lock()
            .map(|mut p| std::mem::take(&mut p.spare))
            .unwrap_or_default();
        bytes.resize(len, 0);
        bytes
    }
    fn present(&mut self, pixels: Pixels, backend: &'static str, animated: bool) {
        self.post(pixels, backend, animated, None);
    }
    fn post(
        &mut self,
        pixels: Pixels,
        backend: &'static str,
        animated: bool,
        backup: Option<assets::PhotoBackup>,
    ) {
        self.serial += 1;
        let frame = Frame {
            pixels,
            backup,
            backend,
            animated,
            cycle: self.cycle,
            serial: self.serial,
        };
        if let Ok(mut p) = self.pipe.pending.lock() {
            if let Some(old) = p.frame.replace(frame) {
                p.spare = old.pixels.bgra;
            } else {
                self.pipe.notify();
            }
        }
    }
    fn play(&mut self, path: &Path) -> MediaResult {
        let _com = platform::Apartment::new()?;
        match kind(path) {
            Kind::Picture => {
                let (pixels, backup) = assets::load_wallpaper(path)?;
                self.post(pixels, "Windows Imaging", false, backup);
            }
            Kind::Gif | Kind::WebP => self.animation(path)?,
            Kind::Video => {
                if let Err(native) = self.native(path)
                    && !self.done()
                {
                    if self.serial == 0
                        && let Some(exe) = ffmpeg()
                    {
                        self.external(path, &exe)?;
                    } else {
                        return Err(native);
                    }
                }
            }
        }
        Ok(())
    }
    fn animation(&mut self, path: &Path) -> MediaResult {
        let gif = kind(path) == Kind::Gif;
        let len = path.metadata()?.len();
        if len > if gif { 512 << 20 } else { 96 << 20 } {
            return Err("Animation is too large".into());
        }
        loop {
            if self.done() {
                return Ok(());
            }
            let stream = BufReader::new(File::open(path)?);
            let mut frames = if gif {
                let dec = image::codecs::gif::GifDecoder::new(stream)?;
                let (w, h) = dec.dimensions();
                validate(w, h, 16_777_216)?;
                dec.into_frames()
            } else {
                let dec = image::codecs::webp::WebPDecoder::new(stream)?;
                let (w, h) = dec.dimensions();
                validate(w, h, 16_777_216)?;
                if !dec.has_animation() {
                    let rgba = image::DynamicImage::from_decoder(dec)?.to_rgba8();
                    self.present(from_rgba(rgba), "WebP", false);
                    return Ok(());
                }
                dec.into_frames()
            }
            .peekable();
            let mut count = 0;
            while self.wait() {
                let Some(frame) = frames.next() else { break };
                let frame = frame?;
                let (num, den) = frame.delay().numer_denom_ms();
                let millis = num as f64 / den.max(1) as f64;
                let delay =
                    Duration::from_secs_f64(if millis < 11. { 0.1 } else { millis / 1000. });
                let animated = count > 0 || frames.peek().is_some();
                if self.should_draw(delay) {
                    self.present(
                        from_rgba(frame.into_buffer()),
                        if gif { "GIF" } else { "WebP" },
                        animated,
                    );
                }
                count += 1;
                if !animated {
                    return Ok(());
                }
            }
            if self.done() {
                return Ok(());
            }
            if count == 0 {
                return Err("No animation frames".into());
            }
            self.cycle += 1;
        }
    }
    fn native(&mut self, path: &Path) -> MediaResult {
        let _mf = Foundation::start()?;
        let mut decoder = Reader::new(path, true).or_else(|_| Reader::new(path, false))?;
        let mut count = 0u64;
        while self.wait() {
            let Some(sample) = decoder.read()? else {
                if count == 0 {
                    return Err("Empty movie".into());
                }
                if decoder.rewind().is_err() {
                    decoder = Reader::new(path, true).or_else(|_| Reader::new(path, false))?;
                }
                count = 0;
                self.cycle += 1;
                continue;
            };
            let frame_time = unsafe { sample.GetSampleDuration() }
                .ok()
                .filter(|dt| *dt > 0)
                .unwrap_or(decoder.dt);
            if self.should_draw(Duration::from_nanos(
                (frame_time.clamp(1, 1_200_000_000) as u64) * 100,
            )) {
                let mut bytes = self.buffer((decoder.w * decoder.h * 4) as usize);
                decoder.copy(&sample, &mut bytes)?;
                self.present(
                    Pixels {
                        w: decoder.w,
                        h: decoder.h,
                        bgra: bytes,
                    },
                    "Media Foundation",
                    true,
                );
            }
            count += 1;
        }
        Ok(())
    }
    fn external(&mut self, path: &Path, exe: &Path) -> MediaResult {
        let speed = self.pipe.fps.load(Ordering::Relaxed).min(60);
        let mut child = External::start(exe, path, speed)?;
        while self.wait() {
            let pixels = child.frame(self)?;
            if self.should_draw(Duration::from_secs_f64(1. / speed as f64)) {
                self.present(pixels, "FFmpeg", true);
            }
        }
        Ok(())
    }
}
fn validate(w: u32, h: u32, limit: u64) -> MediaResult {
    if w == 0 || h == 0 || w > 16384 || h > 16384 || w as u64 * h as u64 > limit {
        return Err("Invalid media size".into());
    }
    Ok(())
}
fn from_rgba(img: image::RgbaImage) -> Pixels {
    let (w, h) = img.dimensions();
    let mut bgra = img.into_raw();
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if p[3] != 255 {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    Pixels { w, h, bgra }
}

struct Foundation;
impl Foundation {
    fn start() -> MediaResult<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        }
        Ok(Self)
    }
}
impl Drop for Foundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
struct Reader {
    inner: IMFSourceReader,
    w: u32,
    h: u32,
    stride: i32,
    dt: i64,
}
impl Reader {
    fn new(path: &Path, advanced: bool) -> MediaResult<Self> {
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 4)?;
            let attr = attributes.ok_or("Media attributes")?;
            if advanced {
                attr.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
                attr.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            } else {
                attr.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            }
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attr)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            let input = reader.GetNativeMediaType(VIDEO, 0)?;
            let original = input.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (iw, ih) = ((original >> 32) as u32, original as u32);
            validate(iw, ih, 35_000_000)?;
            let output = MFCreateMediaType()?;
            output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            if advanced && iw.max(ih) > 2560 {
                let shrink = |n: u32| ((n as u64 * 2560 / iw.max(ih) as u64) & !1).max(2);
                output.SetUINT64(&MF_MT_FRAME_SIZE, (shrink(iw) << 32) | shrink(ih))?;
            }
            reader.SetCurrentMediaType(VIDEO, None, &output)?;
            let media = reader.GetCurrentMediaType(VIDEO)?;
            let size = media.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (w, h) = ((size >> 32) as u32, size as u32);
            validate(w, h, 16_777_216)?;
            let stride = media
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|n| n as i32)
                .unwrap_or_else(|_| {
                    MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, w)
                        .unwrap_or((w * 4) as i32)
                });
            if stride.unsigned_abs() < w * 4 || stride.unsigned_abs() > w * 4 + 65536 {
                return Err("Invalid video stride".into());
            }
            let rate = media
                .GetUINT64(&MF_MT_FRAME_RATE)
                .unwrap_or((30u64 << 32) | 1);
            let dt = (10_000_000 * (rate as u32).max(1) as i64 / ((rate >> 32).max(1) as i64))
                .clamp(41666, 10_000_000);
            Ok(Self {
                inner: reader,
                w,
                h,
                stride,
                dt,
            })
        }
    }
    fn read(&self) -> MediaResult<Option<IMFSample>> {
        for _ in 0..64 {
            let mut sample = None;
            let mut flags = 0u32;
            unsafe {
                self.inner
                    .ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err("Read error".into());
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                let format = unsafe { self.inner.GetCurrentMediaType(VIDEO)? };
                let size = unsafe { format.GetUINT64(&MF_MT_FRAME_SIZE)? };
                if (size >> 32) as u32 != self.w
                    || size as u32 != self.h
                    || unsafe { format.GetGUID(&MF_MT_SUBTYPE)? } != MFVideoFormat_RGB32
                {
                    return Err("Video format changed".into());
                }
            }
            if sample.is_some() {
                return Ok(sample);
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
        Err("Missing video frames".into())
    }
    fn rewind(&self) -> MediaResult {
        let zero = PROPVARIANT::from(0i64);
        unsafe {
            self.inner.SetCurrentPosition(&GUID::zeroed(), &zero)?;
        }
        Ok(())
    }
    fn copy(&self, sample: &IMFSample, out: &mut [u8]) -> MediaResult {
        unsafe {
            if let Ok(plane) = sample.GetBufferByIndex(0)?.cast::<IMF2DBuffer2>() {
                let (mut top, mut base) = (std::ptr::null_mut(), std::ptr::null_mut());
                let (mut step, mut len) = (0i32, 0u32);
                if plane
                    .Lock2DSize(
                        MF2DBuffer_LockFlags_Read,
                        &mut top,
                        &mut step,
                        &mut base,
                        &mut len,
                    )
                    .is_ok()
                {
                    let line = self.w as usize * 4;
                    let span = step as i64 * (self.h as i64 - 1);
                    let offset = top.addr() as i64 - base.addr() as i64;
                    let safe = !top.is_null()
                        && !base.is_null()
                        && step.unsigned_abs() as usize >= line
                        && offset + span.min(0) >= 0
                        && offset + span.max(0) + line as i64 <= len as i64
                        && out.len() == line * self.h as usize;
                    if safe {
                        for (row, dst) in out.chunks_exact_mut(line).enumerate() {
                            let src = top.offset(row as isize * step as isize);
                            dst.as_mut_ptr().copy_from_nonoverlapping(src, line);
                        }
                    }
                    plane.Unlock2D()?;
                    if !safe {
                        return Err("Invalid 2D video buffer".into());
                    }
                    for p in out.as_chunks_mut::<4>().0 {
                        p[3] = 255;
                    }
                    return Ok(());
                }
            }
            let mem = sample.ConvertToContiguousBuffer()?;
            let mut ptr = std::ptr::null_mut();
            let mut length = 0u32;
            mem.Lock(&mut ptr, None, Some(&mut length))?;
            let pitch = self.stride.unsigned_abs() as usize;
            let line = self.w as usize * 4;
            if ptr.is_null()
                || (length as usize) < pitch * (self.h as usize - 1) + line
                || out.len() != line * self.h as usize
            {
                let _ = mem.Unlock();
                return Err("Movie buffer is truncated".into());
            }
            for (row, dst) in out.chunks_exact_mut(line).enumerate() {
                let y = if self.stride < 0 {
                    self.h as usize - row - 1
                } else {
                    row
                };
                dst.as_mut_ptr()
                    .copy_from_nonoverlapping(ptr.add(pitch * y), line);
            }
            mem.Unlock()?;
            for p in out.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
        }
        Ok(())
    }
}

/// Optional fallback. Never look for a program next to the user's media file,
/// never run a shell, and never pass a network URL or a playlist to FFmpeg.
pub fn ffmpeg() -> Option<PathBuf> {
    let mut paths = vec![];
    if let Some(path) = std::env::var_os("LUMA_FFMPEG") {
        paths.push(PathBuf::from(path));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
    {
        paths.push(dir.join("LumaCodecs").join("ffmpeg.exe"));
    }
    if let Some(dir) = std::env::var_os("ProgramFiles") {
        for sub in [r"FFmpeg\bin\ffmpeg.exe", r"FFmpeg\ffmpeg.exe"] {
            paths.push(PathBuf::from(&dir).join(sub));
        }
    }
    paths.push(PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"));
    paths.into_iter().find(|p| {
        p.is_absolute()
            && p.file_name()
                .is_some_and(|v| v.eq_ignore_ascii_case("ffmpeg.exe"))
            && p.is_file()
    })
}
fn next_slot(last: Option<Instant>, now: Instant, limit: Duration) -> Instant {
    // Preserve fractional frame time when sampling 30 fps footage at 24 fps.
    last.map(|p| p + limit)
        .filter(|p| now.saturating_duration_since(*p) < limit)
        .unwrap_or(now)
}

struct DecoderJob(windows::Win32::Foundation::HANDLE);
impl DecoderJob {
    fn contain(child: &Child) -> windows::core::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{Foundation::HANDLE, System::JobObjects::*};
        unsafe {
            let job = Self(CreateJobObjectW(None, windows::core::PCWSTR::null())?);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            )?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle()))?;
            Ok(job)
        }
    }
}
impl Drop for DecoderJob {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
struct External {
    _job: DecoderJob,
    child: Child,
    src: BufReader<ChildStdout>,
}
impl Drop for External {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl External {
    fn start(exe: &Path, path: &Path, fps: u32) -> MediaResult<Self> {
        let vf = format!(
            "fps={fps},scale=w='min(iw,1920)':h='min(ih,1920)':force_original_aspect_ratio=decrease:force_divisible_by=2"
        );
        let mut child=Command::new(exe).creation_flags(CREATE_NO_WINDOW.0)
            .args(["-nostdin","-hide_banner","-loglevel","error","-threads","2","-filter_threads","2",
                "-protocol_whitelist","file,pipe","-format_whitelist","mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,asf,mpeg,mpegts,mpegvideo,ogg,flv,hevc,h264,mxf,av1",
                "-stream_loop","-1","-i"])
            .arg(path)
            .args(["-map","0:v:0","-an","-sn","-dn","-vf",&vf,"-pix_fmt","bgra","-vcodec","bmp","-threads","1","-f","image2pipe","pipe:1"])
            .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let src =
            BufReader::with_capacity(128 * 1024, child.stdout.take().ok_or("Video decoder pipe")?);
        let job = match DecoderJob::contain(&child) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e.into());
            }
        };
        Ok(Self {
            _job: job,
            child,
            src,
        })
    }
    fn frame(&mut self, clock: &Presenter) -> MediaResult<Pixels> {
        let mut header = [0u8; 54];
        self.src.read_exact(&mut header)?;
        let n = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
        let w = n(18);
        let signed = n(22) as i32;
        let h = signed.unsigned_abs();
        validate(w, h, 1920 * 1920)?;
        let total = (w * h * 4) as usize;
        if !header.starts_with(b"BM")
            || n(10) != 54
            || n(2) as usize != total + 54
            || n(30) != 0
            || header[28] != 32
        {
            return Err("Unexpected video frame header".into());
        }
        let mut bgra = clock.buffer(total);
        self.src.read_exact(&mut bgra)?;
        if signed > 0 {
            let stride = w as usize * 4;
            for row in 0..h as usize / 2 {
                let (first, other) = bgra.split_at_mut((h as usize - row - 1) * stride);
                first[row * stride..(row + 1) * stride].swap_with_slice(&mut other[..stride]);
            }
        }
        for p in bgra.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        Ok(Pixels { w, h, bgra })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_thirty_fps_at_fractional_rates() {
        for fps in [15, 24, 30, 60] {
            let mut clock = Presenter {
                pipe: Arc::new(Shared {
                    ui: 0,
                    closed: AtomicBool::new(false),
                    paused: AtomicBool::new(false),
                    fps: AtomicU32::new(fps),
                    pending: Mutex::new(Pending {
                        frame: None,
                        spare: vec![],
                        error: None,
                    }),
                }),
                next: Instant::now(),
                last: None,
                serial: 0,
                cycle: 0,
            };
            let total = (0..300)
                .filter(|_| clock.should_draw(Duration::from_secs_f64(1. / 30.)))
                .count();
            assert_eq!(total, 10 * fps.min(30) as usize);
        }
    }

    #[test]
    fn wallpaper_types_are_case_insensitive() {
        for ext in ["Mp4", "WEBM", "wmv", "Avi", "Mov", "MKv", "OGV", "ts"] {
            assert_eq!(kind(Path::new(&format!("file.{ext}"))), Kind::Video);
        }
        assert_eq!(kind(Path::new("Апрель.GIF")), Kind::Gif);
        assert!(supported(Path::new("A.PNG")));
        assert!(!supported(Path::new("image.png.exe")));
    }
    #[test]
    fn wallpaper_alpha_is_premultiplied() {
        let rgba = image::RgbaImage::from_raw(2, 1, vec![255, 0, 31, 128, 10, 20, 30, 0]).unwrap();
        assert_eq!(from_rgba(rgba).bgra, vec![16, 0, 128, 128, 0, 0, 0, 0]);
    }
}
