//! Per-session local control socket. There is no network listener. Arguments
//! sent to an existing instance are limited to a closed set of UI actions.
use super::*;
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        net::UnixDatagram,
    },
};
#[derive(Clone, Debug, Default)]
pub enum Command {
    #[default]
    Start,
    App(App),
    Launcher,
    Mission,
    Search,
    Desktop,
    Center,
    Quit,
    Power,
    Terminal,
    SessionClose,
    Directory(PathBuf),
    Folder(PathBuf),
    Open(PathBuf),
    SetWallpaper(PathBuf),
    ImportGlass(PathBuf),
}
impl Command {
    pub fn parse(arg: &str, param: Option<&OsStr>) -> Result<Self> {
        let path = || -> Result<PathBuf> {
            let value = param.ok_or("a file or folder is required")?;
            if value.as_bytes().starts_with(b"file://") {
                return gio::File::for_uri(&value.to_string_lossy())
                    .path()
                    .ok_or("expected a local file URI".into());
            }
            Ok(std::path::absolute(Path::new(value))?)
        };
        Ok(match arg {
            "" | "--session" | "--windowed" | "--start" => Self::Start,
            "--launcher" => Self::Launcher,
            "--settings" => Self::App(Settings),
            "--finder" => Self::App(Finder),
            "--search" => Self::Search,
            "--mission" => Self::Mission,
            "--desktop" => Self::Desktop,
            "--control-center" => Self::Center,
            "--power" => Self::Power,
            "--session-close" => Self::SessionClose,
            "--quit" | "--restore" => Self::Quit,
            "--folder" if param.is_none() => Self::App(Finder),
            "--directory" if param.is_none() => Self::App(Finder),
            "--directory" => Self::Directory(path()?),
            "--terminal" => Self::Terminal,
            "--folder" => Self::Folder(path()?),
            "--open" => Self::Open(path()?),
            "--wallpaper" => Self::SetWallpaper(path()?),
            _ => return Err(format!("Unknown command {arg}. See luma-shell --help.").into()),
        })
    }
}
pub struct Control {
    pub socket: UnixDatagram,
    path: PathBuf,
    _lock: fs::File,
}
fn runtime() -> Result<PathBuf> {
    // SAFETY: geteuid only returns the current process's effective user ID.
    let uid = unsafe { libc::geteuid() };
    let root = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(std::env::temp_dir);
    let folder = root.join(format!("luma-shell-{uid}"));
    use std::os::unix::fs::DirBuilderExt;
    match fs::DirBuilder::new().mode(0o700).create(&folder) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let m = folder.symlink_metadata()?;
    if !m.is_dir() || m.uid() != uid || m.permissions().mode() & 0o077 != 0 {
        return Err("insecure user runtime directory".into());
    }
    Ok(folder)
}
impl Control {
    pub fn open(arg: &str, cmd: &Command) -> Result<Option<Self>> {
        let display = std::env::var("WAYLAND_DISPLAY")
            .or_else(|_| std::env::var("DISPLAY"))
            .unwrap_or_default();
        let slug: String = display
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(26)
            .collect();
        let dir = runtime()?;
        let path = dir.join(format!("shell-{slug}.sock"));
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir.join(format!("shell-{slug}.lock")))?;
        match lock.try_lock() {
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => {
                let mut bytes = arg.as_bytes().to_vec();
                if let Command::Folder(p)
                | Command::Directory(p)
                | Command::Open(p)
                | Command::SetWallpaper(p) = cmd
                {
                    bytes.push(0);
                    bytes.extend_from_slice(p.as_os_str().as_bytes());
                }
                if bytes.is_empty() {
                    bytes.extend_from_slice(b"--settings");
                }
                let client = UnixDatagram::unbound()?;
                client.set_write_timeout(Some(Duration::from_secs(1)))?;
                client.send_to(&bytes, &path)?;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
        let _ = fs::remove_file(&path);
        if matches!(cmd, Command::Quit | Command::SessionClose) {
            return Ok(None);
        }
        let socket = UnixDatagram::bind(&path)?;
        socket.set_nonblocking(true)?;
        Ok(Some(Self {
            socket,
            path,
            _lock: lock,
        }))
    }
    pub fn drain(&self, out: &mut Vec<Command>) {
        let mut data = [0u8; 8192];
        for _ in 0..32 {
            let Ok(n) = self.socket.recv(&mut data) else {
                break;
            };
            if n == data.len() {
                continue;
            }
            let mut parts = data[..n].splitn(2, |c| *c == 0);
            let Some(arg) = parts.next().and_then(|a| std::str::from_utf8(a).ok()) else {
                continue;
            };
            let path = parts.next().map(|s| OsString::from_vec(s.to_vec()));
            if let Ok(cmd) = Command::parse(arg, path.as_deref()) {
                out.push(cmd);
            }
        }
    }
}
impl Drop for Control {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

const MARKER: &str = "X-Luma-Managed=true";
fn login_file() -> PathBuf {
    glib::user_config_dir().join("autostart/luma-shell.desktop")
}
pub fn at_login() -> bool {
    fs::read_to_string(login_file()).is_ok_and(|v| v.lines().any(|l| l == MARKER))
}
pub fn set_login(enabled: bool) -> Result<()> {
    let path = login_file();
    if path.exists() && !at_login() {
        return Err("unmanaged login file".into());
    }
    if enabled {
        let binary = std::env::current_exe()?;
        let program = binary.to_str().ok_or("non-UTF8 path")?;
        if program.contains(['\r', '\n', '"', '\x60', '$', '\\', '%']) {
            return Err("unsupported autostart path".into());
        }
        fs::create_dir_all(path.parent().unwrap())?;
        let data = format!(
            "[Desktop Entry]\nType=Application\nName=Luma Shell\nExec=\"{program}\" --start\nTerminal=false\n{MARKER}\n"
        );
        let temp = path.with_extension(format!("{}-new", std::process::id()));
        use std::io::Write;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?
            .write_all(data.as_bytes())?;
        fs::rename(temp, path)?;
    } else if at_login() {
        fs::remove_file(path)?;
    }
    Ok(())
}
