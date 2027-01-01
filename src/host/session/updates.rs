//! Only public, stable GitHub releases from this repository are eligible.
//! No GitHub credentials, shell profile or machine identifiers are sent.
use super::*;
use serde::Deserialize;
use std::{ffi::c_void, fs, io::Write, thread::JoinHandle};
use windows::Win32::{
    Networking::WinHttp::*,
    Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    Storage::FileSystem::MoveFileW,
};

const LATEST: &str = "/repositories/1509067060/releases/latest";
const MAX_SIZE: usize = 64 * 1024 * 1024;
const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Internet(*mut c_void);
impl Internet {
    fn wrap(h: *mut c_void) -> Option<Self> {
        if h.is_null() { None } else { Some(Self(h)) }
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

// Synchronous WinHTTP on a short-lived worker. Never block the message loop.
pub(crate) fn get(host: &str, path: &str, limit: usize) -> Option<Vec<u8>> {
    unsafe {
        let session = Internet::wrap(WinHttpOpen(
            w!("LumaShell"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 6000, 6000, 8000, 15000).ok()?;
        let conn = Internet::wrap(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let req = Internet::wrap(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).ok()?;
        let mut status = 0u32;
        let mut len = 4;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some(std::ptr::addr_of_mut!(status).cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .ok()?;
        if status != 200 {
            return None;
        }
        let mut chunk = [0u8; 32768];
        let mut body = Vec::new();
        loop {
            let mut n = 0;
            WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n).ok()?;
            if n == 0 {
                return Some(body);
            }
            if body.len() + n as usize > limit {
                return None;
            }
            body.extend_from_slice(&chunk[..n as usize]);
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: usize,
    digest: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
struct Offer {
    tag: String,
    size: usize,
    digest: String,
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut fields = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut parts = [0; 3];
    for part in &mut parts {
        let n = fields.next()?;
        if !n.bytes().all(|b| b.is_ascii_digit()) || (n.starts_with('0') && n.len() > 1) {
            return None;
        }
        *part = n.parse().ok()?;
    }
    fields.next().is_none().then_some(parts)
}

fn parse(body: &[u8], current: &str) -> Option<Offer> {
    let r: Release = serde_json::from_slice(body).ok()?;
    if r.draft || r.prerelease || version(&r.tag_name)? <= version(current)? {
        return None;
    }
    let a = r
        .assets
        .into_iter()
        .find(|a| a.name == "LumaShell.exe" && a.state == "uploaded")?;
    let digest = a.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
    if digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..=MAX_SIZE).contains(&a.size)
    {
        return None;
    }
    Some(Offer {
        tag: r.tag_name,
        size: a.size,
        digest,
    })
}

fn latest(current: &str) -> Option<Offer> {
    parse(&get("api.github.com", LATEST, 512 * 1024)?, current)
}

fn verified(data: &[u8], offer: &Offer) -> bool {
    data.len() == offer.size && matches_digest(data, &offer.digest)
}
pub(super) fn matches_digest(data: &[u8], digest: &str) -> bool {
    data.starts_with(b"MZ") && matches_sha256(data, digest)
}
pub(super) fn matches_sha256(data: &[u8], digest: &str) -> bool {
    let mut hash = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.is_ok()
        && hash.iter().map(|b| format!("{b:02x}")).collect::<String>() == digest
}

fn download(offer: &Offer) -> Option<Vec<u8>> {
    let path = format!(
        "/lentauhc/LumaShell/releases/download/{}/LumaShell.exe",
        offer.tag
    );
    let bytes = get("github.com", &path, offer.size)?;
    verified(&bytes, offer).then_some(bytes)
}

// Never overwrite another backup or an existing temporary file.
fn rename(from: &Path, to: &Path) -> Result<()> {
    unsafe {
        MoveFileW(
            &HSTRING::from(from.as_os_str()),
            &HSTRING::from(to.as_os_str()),
        )
    }
}

pub(super) struct Installed {
    exe: PathBuf,
    backup: PathBuf,
}
impl Installed {
    pub(super) fn restart(self) -> TestResult {
        if std::process::Command::new(&self.exe).spawn().is_err() {
            let failed = self.exe.with_extension("failed-update");
            rename(&self.exe, &failed)?;
            rename(&self.backup, &self.exe)?;
            std::process::Command::new(&self.exe).spawn()?;
        }
        Ok(())
    }
}

fn install(exe: PathBuf, data: &[u8], offer: &Offer) -> TestResult<Installed> {
    let stage = exe.with_extension(format!("{}.tmp", std::process::id()));
    let backup = exe.with_extension(format!("{VERSION}.bak"));
    let mut file = fs::File::create_new(&stage)?;
    let result = (|| -> TestResult {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        if !verified(&fs::read(&stage)?, offer) {
            return Err("Update integrity check failed".into());
        }
        rename(&exe, &backup)?;
        if let Err(err) = rename(&stage, &exe) {
            rename(&backup, &exe)?;
            return Err(err.into());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&stage);
    }
    result?;
    Ok(Installed { exe, backup })
}

#[derive(Default)]
pub(super) struct Updater {
    next: Option<Instant>,
    check: Option<JoinHandle<Option<Offer>>>,
    offer: Option<Offer>,
    download: Option<JoinHandle<Option<Vec<u8>>>>,
    pub(super) installed: Option<Installed>,
}
impl Updater {
    pub(super) fn diagnostic_offer(&mut self) {
        if TESTING.get() {
            self.offer = Some(Offer {
                tag: "v99.0.0".into(),
                size: 1,
                digest: String::new(),
            });
        }
    }
    pub(super) fn available(&self) -> bool {
        self.offer.is_some() && self.download.is_none() && self.installed.is_none()
    }
    pub(super) fn request(&mut self, s: &mut State) {
        if !self.available() || TESTING.get() {
            return;
        }
        let Some(offer) = self.offer.clone() else {
            return;
        };
        self.download = std::thread::Builder::new()
            .spawn(move || download(&offer))
            .ok();
        let msg = if self.download.is_some() {
            s.t(
                "Загрузка обновления Luma Shell…",
                "Downloading the Luma Shell update…",
            )
        } else {
            s.t("Не удалось начать загрузку", "Could not start download")
        };
        s.notify(msg, None);
    }
    pub(super) fn tick(&mut self, s: &mut State, hwnd: HWND) {
        if let Some(job) = &self.download {
            if job.is_finished() {
                let data = self.download.take().and_then(|j| j.join().ok()).flatten();
                if let (Some(data), Some(offer)) = (data, self.offer.as_ref()) {
                    let prompt = format!("Luma Shell {} · GitHub\n\n{}", offer.tag, s.t(
                        "Установить обновление и перезапустить Luma Shell? Окна оболочки закроются. Настройки сохранятся.",
                        "Install and restart Luma Shell? Shell windows will close. Your preferences will be kept."));
                    if unsafe {
                        MessageBoxW(
                            Some(hwnd),
                            &HSTRING::from(prompt),
                            w!("Luma Shell"),
                            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
                        )
                    } == IDYES
                    {
                        self.installed = std::env::current_exe()
                            .ok()
                            .and_then(|exe| install(exe, &data, offer).ok());
                        if self.installed.is_none() {
                            s.notify(
                                s.t(
                                    "Установка не удалась. Проверьте права на папку Luma Shell.",
                                    "Install failed. Check folder permissions.",
                                ),
                                None,
                            );
                        }
                    }
                } else {
                    self.offer = None;
                    self.next = Some(Instant::now() + Duration::from_secs(300));
                    s.notify(
                        s.t(
                            "Не удалось загрузить или проверить обновление",
                            "Could not download or verify the update",
                        ),
                        None,
                    );
                }
            }
            return;
        }
        if let Some(job) = &self.check {
            if job.is_finished() {
                self.offer = self.check.take().and_then(|j| j.join().ok()).flatten();
            }
            return;
        }
        if self.next.is_none_or(|t| Instant::now() >= t) {
            self.next = Some(Instant::now() + Duration::from_secs(6 * 3600));
            self.check = std::thread::Builder::new().spawn(|| latest(VERSION)).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> serde_json::Value {
        serde_json::json!({
            "draft": false, "prerelease": false, "tag_name": "v2.1.10",
            "assets": [{"name":"LumaShell.exe","size":6,"state":"uploaded",
                "digest":"sha256:d20ddd75a42c4db549cd1fa807dd9fbaaa30d2c02391587a2ea6d27d2950795d"}]
        })
    }
    fn offer(r: &serde_json::Value) -> Option<Offer> {
        parse(&serde_json::to_vec(r).unwrap(), "2.1.2")
    }

    #[test]
    fn only_newer_stable_semver() {
        let mut r = fixture();
        for tag in ["2.1.10", "v2.1.3", "v2.2.0", "v3.0.0"] {
            r["tag_name"] = tag.into();
            assert!(offer(&r).is_some(), "{tag}");
        }
        for tag in [
            "v2.1.2",
            "2.1.1",
            "v1.99.9",
            "v3.0.0-beta",
            "v3.0",
            "v03.0.0",
            "v3.0.0/path",
            "v3.0.0.1",
        ] {
            r["tag_name"] = tag.into();
            assert!(offer(&r).is_none(), "{tag}");
        }
    }
    #[test]
    fn ignore_incomplete_or_untrusted_releases() {
        for flag in ["draft", "prerelease"] {
            let mut r = fixture();
            r[flag] = true.into();
            assert!(offer(&r).is_none());
        }
        for key in ["digest", "size", "name", "state"] {
            let mut r = fixture();
            r["assets"][0][key] = serde_json::Value::Null;
            assert!(offer(&r).is_none());
        }
        assert!(parse(b"<html>error</html>", VERSION).is_none());
    }

    #[test]
    fn verified_install_preserves_previous_version() {
        let offer = offer(&fixture()).unwrap();
        let dir = std::env::temp_dir().join(format!("Luma-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("LumaShell.exe");
        fs::write(&exe, b"previous").unwrap();
        assert!(install(exe.clone(), b"MZbad!", &offer).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"previous");
        let done = install(exe.clone(), b"MZtest", &offer).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"MZtest");
        assert_eq!(fs::read(&done.backup).unwrap(), b"previous");
        assert!(install(exe.clone(), b"MZtest", &offer).is_err());
        fs::remove_file(exe).unwrap();
        fs::remove_file(done.backup).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "requires a published stable release on GitHub"]
    fn public_github_release() {
        let release = latest("0.0.0").expect("public release metadata");
        assert!(download(&release).is_some(), "release binary and SHA-256");
        assert!(latest(release.tag.as_str()).is_none());
    }
}
