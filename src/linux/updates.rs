//! Linux keeps its own release channel. Let dpkg/pacman own installed
//! files; the update button opens the verified tag in the user's browser.
use serde::Deserialize;
use std::{
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
}
fn version(value: &str) -> Option<[u32; 3]> {
    let parts: Vec<_> = value
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<_, _>>()
        .ok()?;
    parts.try_into().ok()
}
fn select(data: &str, installed: &str) -> Option<String> {
    let current = version(installed)?;
    let releases: Vec<Release> = serde_json::from_str(data).ok()?;
    let (v, _) = releases
        .into_iter()
        .filter_map(|r| {
            if r.draft || r.prerelease {
                return None;
            }
            let tag = r.tag_name.strip_prefix("linux-v")?;
            let v = version(tag)?;
            (v > current
                && r.assets
                    .iter()
                    .any(|a| a.name == format!("LumaShell-{tag}-linux-x86_64.tar.gz")))
            .then_some((v, r.tag_name))
        })
        .max_by_key(|it| it.0)?;
    Some(format!(
        "https://github.com/lentauhc/LumaShell/releases/tag/linux-v{}.{}.{}",
        v[0], v[1], v[2]
    ))
}
#[derive(Default)]
pub struct Updates {
    last: Option<Instant>,
    job: Option<JoinHandle<Option<String>>>,
    pub link: Option<String>,
}
impl Updates {
    pub fn poll(&mut self) -> bool {
        if self.last.is_none_or(|t| t.elapsed().as_secs() >= 21600)
            && self.job.is_none()
            && std::env::var_os("LUMA_NO_UPDATE_CHECK").is_none()
        {
            self.last = Some(Instant::now());
            self.job = Some(std::thread::spawn(|| {
                let data = crate::platform::command(
                    "curl",
                    &[
                        "-q",
                        "--proto",
                        "=https",
                        "-fsSL",
                        "--max-time",
                        "14",
                        "-A",
                        "LumaShell-Linux",
                        "https://api.github.com/repositories/1509067060/releases?per_page=50",
                    ],
                    Duration::from_secs(16),
                )
                .ok()?;
                select(&data, env!("CARGO_PKG_VERSION"))
            }));
        }
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            self.link = self.job.take().and_then(|j| j.join().ok()).flatten();
        }
        self.link.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_stable_linux_channel() {
        let list = r#"[{"tag_name":"linux-v2.10.0","prerelease":false,"draft":false,"assets":[{"name":"LumaShell-2.10.0-linux-x86_64.tar.gz"}]}]"#;
        assert!(select(list, "2.9.9").is_some());
        assert_eq!(select(list, "2.10.0"), None);
        for invalid in [
            list.replace("linux-v", "v"),
            list.replace("false", "true"),
            list.replace(".tar.gz", ".exe"),
            list.replace("2.10.0", "2.10.0-rc"),
        ] {
            assert_eq!(select(&invalid, "2.3.2"), None);
        }
    }
}
