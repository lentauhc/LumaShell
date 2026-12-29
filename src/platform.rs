//! Windows integration. COM object lifetimes are contained in their apartment.
//! No system settings are written at startup. External actions are explicit.
pub mod pins;
use crate::{
    assets::Pixels,
    data::{Day, Link, Now},
};
use std::{
    mem::size_of,
    path::{Path, PathBuf},
    ptr::null,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*, Imaging::*},
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        Networking::WinInet::*,
        Storage::FileSystem::*,
        System::{
            Com::*, DataExchange::*, Memory::*, Power::*, Registry::*, SystemInformation::*,
            Threading::*,
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, Result, w},
};

pub struct Apartment;
impl Apartment {
    pub fn new() -> Result<Self> {
        unsafe {
            windows::Win32::System::Ole::OleInitialize(None)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Ole::OleUninitialize() }
    }
}
pub(crate) fn take(s: PWSTR) -> String {
    if s.is_null() {
        return String::new();
    }
    unsafe {
        let val = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0.cast()));
        val
    }
}
pub fn now() -> Now {
    let t = unsafe { GetLocalTime() };
    Now {
        day: Day {
            y: t.wYear as i32,
            m: t.wMonth as i32,
            d: t.wDay as i32,
        },
        h: t.wHour,
        m: t.wMinute,
        s: t.wSecond,
    }
}
pub fn known(id: &GUID) -> PathBuf {
    unsafe {
        SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None)
            .map(|p| PathBuf::from(take(p)))
            .unwrap_or_default()
    }
}
pub fn folders() -> Vec<PathBuf> {
    let mut v: Vec<_> = [
        FOLDERID_Profile,
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Pictures,
        FOLDERID_Music,
        FOLDERID_Videos,
    ]
    .iter()
    .map(known)
    .collect();
    let drives = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if drives & (1 << i) != 0 {
            let path = format!("{}:\\", (b'A' + i) as char);
            if matches!(unsafe { GetDriveTypeW(&HSTRING::from(&path)) }, 2 | 3) {
                v.push(PathBuf::from(path));
            }
        }
    }
    v
}
fn reg_text(key: PCWSTR, name: PCWSTR) -> String {
    unsafe {
        let mut buf = [0u16; 512];
        let mut len = 1024;
        if RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
        .is_ok()
        {
            String::from_utf16_lossy(&buf[..(len / 2).saturating_sub(1) as usize])
                .trim()
                .to_string()
        } else {
            String::new()
        }
    }
}
pub fn dark_windows() -> bool {
    unsafe {
        let mut light = 1u32;
        let mut len = 4;
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::addr_of_mut!(light).cast()),
            Some(&mut len),
        );
        light == 0
    }
}
#[derive(Clone, Debug, Default)]
pub struct Machine {
    pub cpu: String,
    pub gpu: String,
    pub os: String,
    pub user: String,
    pub ram: u64,
    pub free: u64,
    pub disk: u64,
    pub space: u64,
    pub uptime: u64,
    pub cpu_load: f32,
    pub history: Vec<f32>,
    pub(crate) prev: Option<(u64, u64)>,
}
impl Machine {
    pub fn detect() -> Self {
        unsafe {
            let cpu = reg_text(
                w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
                w!("ProcessorNameString"),
            );
            let build = reg_text(
                w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
                w!("CurrentBuildNumber"),
            );
            let os = format!(
                "Windows {}  ·  {}",
                if build.parse::<u32>().unwrap_or(0) >= 22000 {
                    "11"
                } else {
                    "10"
                },
                build
            );
            let user = std::env::var("USERNAME").unwrap_or_else(|_| "Local".into());
            let mut dev = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            let mut gpu = String::new();
            for i in 0..32 {
                if !EnumDisplayDevicesW(None, i, &mut dev, 0).as_bool() {
                    break;
                }
                if dev.StateFlags.contains(DISPLAY_DEVICE_PRIMARY_DEVICE) {
                    gpu = String::from_utf16_lossy(&dev.DeviceString)
                        .trim_end_matches('\0')
                        .to_string();
                    break;
                }
            }
            let mut this = Self {
                cpu,
                gpu,
                os,
                user,
                ..Default::default()
            };
            this.sample();
            this
        }
    }
    pub fn sample(&mut self) {
        unsafe {
            let mut m = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if GlobalMemoryStatusEx(&mut m).is_ok() {
                self.ram = m.ullTotalPhys;
                self.free = m.ullAvailPhys;
            }
            self.uptime = GetTickCount64() / 1000;
            let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
            let _ = GetDiskFreeSpaceExW(
                &HSTRING::from(format!("{sys}\\")),
                Some(&mut self.space),
                Some(&mut self.disk),
                None,
            );
            let (mut idle, mut kernel, mut user) = (
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
            );
            if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
                let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) + f.dwLowDateTime as u64;
                let (i, n) = (t(idle), t(kernel) + t(user));
                if let Some((old, total)) = self.prev
                    && n > total
                {
                    self.cpu_load =
                        (1. - (i.saturating_sub(old)) as f32 / (n - total) as f32).clamp(0., 1.);
                    self.history.push(self.cpu_load);
                    if self.history.len() > 80 {
                        self.history.remove(0);
                    }
                }
                self.prev = Some((i, n));
            }
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub battery: Option<u8>,
    pub ac: bool,
    pub online: bool,
    pub sound: f32,
    pub muted: bool,
    pub audio: bool,
    pub dark: bool,
}
fn endpoint() -> Result<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER)?;
        en.GetDefaultAudioEndpoint(eRender, eMultimedia)?
            .Activate(CLSCTX_ALL, None)
    }
}
pub fn volume(level: Option<f32>, mute: bool) -> Result<()> {
    unsafe {
        let dev = endpoint()?;
        if let Some(level) = level {
            dev.SetMasterVolumeLevelScalar(level.clamp(0., 1.), null())?
        }
        dev.SetMute(mute, null())
    }
}
pub fn status() -> Status {
    unsafe {
        let mut p = SYSTEM_POWER_STATUS::default();
        let battery = if GetSystemPowerStatus(&mut p).is_ok()
            && p.BatteryLifePercent <= 100
            && p.BatteryFlag & 128 == 0
        {
            Some(p.BatteryLifePercent)
        } else {
            None
        };
        let online = InternetGetConnectedState(&mut INTERNET_CONNECTION::default(), None).is_ok();
        let mut st = Status {
            battery,
            ac: p.ACLineStatus == 1,
            online,
            dark: dark_windows(),
            ..Default::default()
        };
        if let Ok(e) = endpoint() {
            st.audio = true;
            st.muted = e.GetMute().unwrap_or_default().as_bool();
            st.sound = e.GetMasterVolumeLevelScalar().unwrap_or_default();
        }
        st
    }
}
pub fn launch(target: &str, hwnd: HWND) -> bool {
    unsafe {
        if target.is_empty() || target.contains('\0') {
            return false;
        }
        let result = ShellExecuteW(
            Some(hwnd),
            None,
            &HSTRING::from(target),
            None,
            None,
            SW_SHOWNORMAL,
        );
        result.0 as isize > 32
    }
}
pub fn pick_glass(hwnd: HWND) -> Result<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dlg.SetTitle(w!("Liquid Glass · Luma"))?;
        dlg.SetFileTypes(&[Common::COMDLG_FILTERSPEC {
            pszName: w!("LumaGlass.luma"),
            pszSpec: w!("*.luma"),
        }])?;
        dlg.SetOptions(
            FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT,
        )?;
        dlg.Show(Some(hwnd))?;
        Ok(PathBuf::from(take(
            dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?,
        )))
    }
}
pub fn pick_wallpaper(hwnd: HWND) -> Result<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dlg.SetTitle(w!("Обои · Luma"))?;
        dlg.SetFileTypes(&[
            Common::COMDLG_FILTERSPEC{pszName:w!("Обои · Фото, GIF и видео"),pszSpec:w!("*.png;*.jpg;*.jpeg;*.jpe;*.jfif;*.webp;*.bmp;*.gif;*.tif;*.tiff;*.heic;*.heif;*.avif;*.ico;*.jxr;*.wdp;*.mp4;*.m4v;*.mov;*.mkv;*.webm;*.wmv;*.avi;*.asf;*.mpg;*.mpeg;*.m2v;*.mts;*.m2ts;*.ts;*.flv;*.ogv;*.3gp;*.3g2;*.vob;*.divx;*.mxf;*.hevc;*.h264;*.h265;*.av1;*.m2t;*.f4v")},
            Common::COMDLG_FILTERSPEC{pszName:w!("Изображения"),pszSpec:w!("*.png;*.jpg;*.jpeg;*.jpe;*.jfif;*.webp;*.bmp;*.gif;*.tif;*.tiff;*.heic;*.heif;*.avif;*.ico;*.jxr;*.wdp")},
            Common::COMDLG_FILTERSPEC{pszName:w!("GIF и WebP"),pszSpec:w!("*.gif;*.webp")},
            Common::COMDLG_FILTERSPEC{pszName:w!("Видео"),pszSpec:w!("*.mp4;*.m4v;*.mov;*.mkv;*.webm;*.wmv;*.avi;*.asf;*.mpg;*.mpeg;*.m2v;*.mts;*.m2ts;*.ts;*.flv;*.ogv;*.3gp;*.3g2;*.vob;*.divx;*.mxf;*.hevc;*.h264;*.h265;*.av1;*.m2t;*.f4v")}
        ])?;
        dlg.SetOptions(
            FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT,
        )?;
        dlg.Show(Some(hwnd))?;
        Ok(PathBuf::from(take(
            dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?,
        )))
    }
}
pub fn pick_image(hwnd: HWND) -> Result<String> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dlg.SetFileTypes(&[Common::COMDLG_FILTERSPEC {
            pszName: w!("PNG, JPEG, BMP, WebP, GIF, TIFF"),
            pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.tif;*.tiff"),
        }])?;
        dlg.SetOptions(FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR)?;
        dlg.Show(Some(hwnd))?;
        Ok(take(dlg.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?))
    }
}
pub fn copy_text(hwnd: HWND, text: &str) -> Result<()> {
    unsafe {
        let bytes: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        OpenClipboard(Some(hwnd))?;
        let result = (|| {
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len() * 2)?;
            let dst = GlobalLock(mem).cast::<u16>();
            if dst.is_null() {
                let _ = GlobalFree(Some(mem));
                return Err(E_OUTOFMEMORY.into());
            }
            dst.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(mem);
            if let Err(e) = EmptyClipboard().and_then(|_| SetClipboardData(13, Some(HANDLE(mem.0))))
            {
                let _ = GlobalFree(Some(mem));
                return Err(e);
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}
pub fn paste_text(hwnd: HWND) -> Result<String> {
    unsafe {
        OpenClipboard(Some(hwnd))?;
        let result = (|| {
            let mem = HGLOBAL(GetClipboardData(13)?.0);
            let len = (GlobalSize(mem) / 2).min(512 * 1024);
            let ptr = GlobalLock(mem).cast::<u16>();
            if ptr.is_null() {
                return Err(E_FAIL.into());
            }
            let buf = std::slice::from_raw_parts(ptr, len);
            let end = buf.iter().position(|q| *q == 0).unwrap_or(len);
            let s = String::from_utf16_lossy(&buf[..end]);
            let _ = GlobalUnlock(mem);
            Ok(s.replace("\r\n", "\n"))
        })();
        let _ = CloseClipboard();
        result
    }
}
pub fn programs() -> Result<Vec<(Link, IShellItem)>> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let en: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = Vec::new();
        loop {
            let mut buf = [None];
            let mut count = 0;
            if en.Next(&mut buf, Some(&mut count)).is_err() || count == 0 {
                break;
            }
            let Some(item) = buf[0].take() else { break };
            let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(take) else {
                continue;
            };
            let Ok(id) = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(take) else {
                continue;
            };
            if name.is_empty() || id.is_empty() {
                continue;
            }
            let target = if Path::new(&id).is_absolute() {
                id.clone()
            } else {
                format!("shell:AppsFolder\\{id}")
            };
            let key = id.to_lowercase();
            let search = format!("{} {}", name.to_lowercase(), key);
            out.push((
                Link {
                    pin_rank: None,
                    executable: String::new(),
                    id: ShellId::capture(&item),
                    name,
                    key,
                    target,
                    search,
                },
                item,
            ));
        }
        attach_pins(&mut out);
        out.sort_by_cached_key(|(p, _)| p.name.to_lowercase());
        out.dedup_by(|a, b| a.0.key == b.0.key);
        Ok(out)
    }
}
pub fn shell_icon(item: &IShellItem, side: i32, icon_only: bool) -> Result<Pixels> {
    unsafe {
        let factory: IShellItemImageFactory = item.cast()?;
        let flags = if icon_only {
            SIIGBF_ICONONLY | SIIGBF_SCALEUP
        } else {
            SIIGBF_RESIZETOFIT
        };
        let hb = factory.GetImage(SIZE { cx: side, cy: side }, flags)?;
        let res = (|| {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let b = wic.CreateBitmapFromHBITMAP(
                hb,
                HPALETTE::default(),
                WICBitmapUsePremultipliedAlpha,
            )?;
            let mut w = 0;
            let mut h = 0;
            b.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 || w > 1024 || h > 1024 {
                return Err(E_INVALIDARG.into());
            }
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            b.CopyPixels(null(), 4 * w, &mut bgra)?;
            if bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
                for px in bgra.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
            let mut pixels = Pixels { w, h, bgra };
            if icon_only {
                pixels.normalize_shell_icon();
            }
            Ok(pixels)
        })();
        let _ = DeleteObject(hb.into());
        res
    }
}
pub fn file_icon(path: &Path, size: i32, icon_only: bool) -> Result<Pixels> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        shell_icon(&item, size, icon_only)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub title: String,
    pub app_id: String,
    pub hwnd: isize,
    pub file: String,
    pub pid: u32,
    pub minimized: bool,
}
unsafe extern "system" fn enum_task(h: HWND, l: LPARAM) -> windows::core::BOOL {
    unsafe {
        let yes = true.into();
        if !IsWindowVisible(h).as_bool()
            || GetWindow(h, GW_OWNER).is_ok()
            || GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOOLWINDOW.0 as isize != 0
        {
            return yes;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == GetCurrentProcessId() || pid == 0 {
            return yes;
        }
        let mut cloak = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, std::ptr::addr_of_mut!(cloak).cast(), 4);
        if cloak != 0 {
            return yes;
        }
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(h, &mut buf);
        if len <= 0 {
            return yes;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        let mut class = [0u16; 100];
        let len = GetClassNameW(h, &mut class);
        if matches!(
            String::from_utf16_lossy(&class[..len.max(0) as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Windows.UI.Core.CoreWindow"
        ) {
            return yes;
        }
        let mut file = String::new();
        let mut app_id = String::new();
        if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut path = [0u16; 2048];
            let mut n = path.len() as u32;
            if QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut n,
            )
            .is_ok()
            {
                file = String::from_utf16_lossy(&path[..n as usize]);
            }
            let mut model = [0u16; 512];
            let mut len = model.len() as u32;
            if windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId(
                process,
                &mut len,
                Some(PWSTR(model.as_mut_ptr())),
            )
            .is_ok()
            {
                app_id = String::from_utf16_lossy(
                    &model[..model.iter().position(|v| *v == 0).unwrap_or_default()],
                )
                .to_lowercase();
            }
            let _ = CloseHandle(process);
        }
        let out = &mut *(l.0 as *mut Vec<Task>);
        out.push(Task {
            title,
            app_id,
            hwnd: h.0 as isize,
            file,
            pid,
            minimized: IsIconic(h).as_bool(),
        });
        yes
    }
}
pub fn tasks() -> Vec<Task> {
    unsafe {
        let mut out: Vec<Task> = Vec::new();
        let _ = EnumWindows(
            Some(enum_task),
            LPARAM(std::ptr::addr_of_mut!(out) as isize),
        );
        out
    }
}
pub fn focus_task(t: &Task) -> bool {
    unsafe {
        let h = HWND(t.hwnd as *mut _);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != t.pid {
            return false;
        }
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool()
    }
}

/// Query Shell namespace resolution without opening any applications.
pub fn resolves_program(link: &Link) -> bool {
    if let Some(id) = &link.id
        && id.item().is_ok()
    {
        return true;
    }
    let result: Result<IShellItem> =
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(&link.target), None) };
    result.is_ok()
}

/// A shell-provided absolute ITEMIDLIST is opaque and may refer to a packaged
/// program without a normal filesystem path. Keep an aligned copy in memory,
/// never accept raw lists from persisted settings or user input.
#[derive(Clone, Debug)]
pub struct ShellId(Box<[u64]>);
impl ShellId {
    fn capture(item: &IShellItem) -> Option<Self> {
        unsafe {
            let raw = SHGetIDListFromObject(item).ok()?;
            if raw.is_null() {
                return None;
            }
            let len = ILGetSize(Some(raw)) as usize;
            let output = if (3..=1024 * 1024).contains(&len) {
                let mut data = vec![0u64; len.div_ceil(8)];
                std::ptr::copy_nonoverlapping(
                    raw.cast::<u8>(),
                    data.as_mut_ptr().cast::<u8>(),
                    len,
                );
                Some(Self(data.into_boxed_slice()))
            } else {
                None
            };
            CoTaskMemFree(Some(raw.cast()));
            output
        }
    }
    fn item(&self) -> Result<IShellItem> {
        unsafe { SHCreateItemFromIDList(self.0.as_ptr().cast()) }
    }
    fn execute(&self, hwnd: HWND) -> bool {
        unsafe {
            let mut params = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                hwnd,
                fMask: SEE_MASK_INVOKEIDLIST,
                lpIDList: self.0.as_ptr().cast_mut().cast(),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            ShellExecuteExW(&mut params).is_ok()
        }
    }
}
pub fn invoke(target: &str, programs: &[Link], hwnd: HWND) -> bool {
    if let Some(id) = programs
        .iter()
        .find(|v| v.target == target)
        .and_then(|v| v.id.as_ref())
    {
        return id.execute(hwnd);
    }
    launch(target, hwnd)
}

/// Read the current user's pins without modifying Explorer. The binary format
/// is undocumented. Treat it only as a hint for ordering known Shell items.
/// Never call a Shell API with bytes, paths or commands read from this value.
pub fn pin_blob() -> Vec<u8> {
    unsafe {
        let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband");
        let mut size = 0;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            w!("Favorites"),
            RRF_RT_REG_BINARY,
            None,
            None,
            Some(&mut size),
        )
        .is_err()
            || size > 2 * 1024 * 1024
        {
            return vec![];
        }
        let mut buf = vec![0u8; size as usize];
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            w!("Favorites"),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .is_err()
        {
            return vec![];
        }
        buf.truncate(size as usize);
        buf
    }
}
pub fn pin_records(blob: &[u8]) -> Vec<String> {
    let mut items = Vec::new();
    let mut at = 0;
    while at + 5 <= blob.len() && items.len() < 256 {
        if blob[at] == 255 {
            break;
        }
        let length = u32::from_le_bytes(blob[at + 1..at + 5].try_into().unwrap()) as usize;
        at += 5;
        if !(2..=65536).contains(&length) || length > blob.len() - at {
            return vec![];
        }
        let raw = &blob[at..at + length];
        at += length;
        let mut hint = String::new();
        for v in [raw, &raw[1..]] {
            let words = v
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>();
            hint.push_str(&String::from_utf16_lossy(&words));
            hint.push('\n');
        }
        hint.push_str(&String::from_utf8_lossy(raw));
        items.push(hint.to_lowercase());
    }
    items
}

pub fn shortcut_target(path: &Path) -> Result<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
        let mut buf = vec![0u16; 32768];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
        Ok(String::from_utf16_lossy(
            &buf[..buf.iter().position(|i| *i == 0).unwrap_or(0)],
        ))
    }
}

fn attach_pins(list: &mut Vec<(Link, IShellItem)>) {
    let records = pin_records(&pin_blob());
    let mut taken = std::collections::HashSet::new();
    let mut root = known(&FOLDERID_UserPinned);
    if !root.is_absolute() {
        let Some(data) = std::env::var_os("APPDATA") else {
            return;
        };
        root = PathBuf::from(data).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned");
    }
    let dir = root.join("TaskBar");
    let mut shortcuts = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
        })
        .take(256)
        .map(|e| e.path())
        .collect::<Vec<_>>();
    shortcuts.sort_by_key(|path| {
        std::cmp::Reverse(path.file_name().map(|v| v.len()).unwrap_or_default())
    });
    for (n, path) in shortcuts.into_iter().enumerate() {
        let file = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let Some(rank) = records
            .iter()
            .enumerate()
            .find(|(i, r)| !taken.contains(i) && r.contains(&file))
            .map(|(i, _)| i)
            .or_else(|| records.is_empty().then_some(n))
        else {
            continue;
        };
        let item: Result<IShellItem> =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None) };
        let Ok(item) = item else { continue };
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let key = format!("pinned:{file}");
        let executable = shortcut_target(&path).unwrap_or_default();
        let search = format!("{} {}", name.to_lowercase(), executable.to_lowercase());
        let target = path.to_string_lossy().into_owned();
        // Preserve the original shortcut and its arguments. A pinned shortcut
        // can refer to a portable app absent from the Start menu.
        let p = Link {
            pin_rank: Some(rank),
            executable,
            id: ShellId::capture(&item),
            name,
            key,
            target,
            search,
        };
        taken.insert(rank);
        if let Some(found) = list
            .iter_mut()
            .find(|(l, _)| l.pin_rank.is_none() && l.name.eq_ignore_ascii_case(&p.name))
        {
            // Versioned application directories change after an update. Keep
            // the matching live AppsFolder item when the pinned exe vanished.
            let exe = Path::new(&p.executable);
            if exe.is_absolute()
                && exe
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
                && matches!(exe.try_exists(), Ok(false))
            {
                found.0.pin_rank = Some(rank);
            } else {
                let key = found.0.key.clone();
                *found = (Link { key, ..p }, item);
            }
        } else {
            list.push((p, item));
        }
    }
    for (i, record) in records.iter().enumerate() {
        if taken.contains(&i) {
            continue;
        }
        if let Some((link, _)) = list
            .iter_mut()
            .filter(|(l, _)| l.pin_rank.is_none() && l.key.len() >= 5 && record.contains(&l.key))
            .max_by_key(|(l, _)| l.key.len())
        {
            link.pin_rank = Some(i);
        }
    }
}

/// Revalidate the task handle immediately before acting. Do not terminate
/// processes. WM_CLOSE leaves any save/confirmation UI to the application.
pub fn manage_task(t: &Task, command: crate::model::WindowCommand) -> bool {
    use crate::model::WindowCommand::*;
    unsafe {
        let h = HWND(t.hwnd as *mut _);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 || pid != t.pid || pid == GetCurrentProcessId() || !IsWindowVisible(h).as_bool()
        {
            return false;
        }
        match command {
            Minimize => ShowWindowAsync(h, SW_MINIMIZE).as_bool(),
            Zoom => ShowWindowAsync(
                h,
                if IsZoomed(h).as_bool() {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                },
            )
            .as_bool(),
            Close => PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok(),
        }
    }
}
pub fn shutdown_dialog() -> Result<()> {
    unsafe {
        let shell: IShellDispatch4 =
            CoCreateInstance(&Shell, None, CLSCTX_LOCAL_SERVER | CLSCTX_INPROC_SERVER)?;
        shell.ShutdownWindows()
    }
}
pub fn show_desktop() -> Result<()> {
    unsafe {
        let desktop: IShellDispatch4 =
            CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER)?;
        desktop.ToggleDesktop()
    }
}
