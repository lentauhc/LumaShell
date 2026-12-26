//! Low frequency health sampling. Potentially blocking D-Bus/audio/DDC
//! round trips are only made by workers, never in the GTK draw path.
use super::{executable, schema};
use gio::prelude::*;
use std::{
    fs,
    io::{self, Read},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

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

fn read(path: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

pub fn command(binary: &str, args: &[&str], timeout: Duration) -> io::Result<String> {
    let mut child = Command::new(binary)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let pipe = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("no stdout"))?;
    let drain = std::thread::spawn(move || {
        let mut output = Vec::new();
        pipe.take(2 * 1024 * 1024)
            .read_to_end(&mut output)
            .map(|_| output)
    });
    let start = Instant::now();
    loop {
        if let Some(code) = child.try_wait()? {
            let out = drain
                .join()
                .map_err(|_| io::Error::other("worker stopped"))??;
            return if code.success() {
                Ok(String::from_utf8_lossy(&out).trim().to_string())
            } else {
                Err(io::Error::other(format!("{binary} {code}")))
            };
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, binary.to_owned()));
        }
        std::thread::sleep(Duration::from_millis(12));
    }
}
pub fn quick(program: &str, args: &[&str]) -> Option<String> {
    command(program, args, Duration::from_millis(1200)).ok()
}

impl Machine {
    pub fn detect() -> Self {
        let cpu = read("/proc/cpuinfo")
            .lines()
            .find_map(|s| {
                let (k, v) = s.split_once(':')?;
                matches!(k.trim(), "model name" | "Hardware").then(|| v.trim().to_string())
            })
            .unwrap_or_else(|| std::env::consts::ARCH.to_string());
        let gpu = fs::read_dir("/sys/class/drm")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|d| fs::read_link(d.path().join("device/driver")).ok())
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .next()
            .unwrap_or_else(|| "—".to_string());
        let os = read("/etc/os-release")
            .lines()
            .find_map(|s| s.strip_prefix("PRETTY_NAME="))
            .unwrap_or("Linux")
            .trim_matches('"')
            .to_string();
        let mut value = Self {
            cpu,
            gpu,
            os,
            user: glib::user_name().to_string_lossy().to_string(),
            ..Self::default()
        };
        value.sample();
        value
    }
    pub fn sample(&mut self) {
        for row in read("/proc/meminfo").lines() {
            if let Some((k, n)) = row.split_once(':')
                && let Some(v) = n
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
            {
                match k {
                    "MemTotal" => self.ram = v * 1024,
                    "MemAvailable" => self.free = v * 1024,
                    _ => (),
                }
            }
        }
        self.uptime = read("/proc/uptime")
            .split('.')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if let Ok(info) = gio::File::for_path(glib::home_dir())
            .query_filesystem_info("filesystem::free,filesystem::size", gio::Cancellable::NONE)
        {
            self.disk = info.attribute_uint64("filesystem::size");
            self.space = info.attribute_uint64("filesystem::free");
        }
        if let Some(line) = read("/proc/stat").lines().next() {
            let mut counts = line
                .split_whitespace()
                .skip(1)
                .take(8)
                .filter_map(|s| s.parse::<u64>().ok());
            let total = counts.clone().sum::<u64>();
            let idle = counts.nth(3).unwrap_or(0) + counts.next().unwrap_or(0);
            if let Some((i, t)) = self.prev
                && total > t
            {
                self.cpu_load =
                    (1. - idle.saturating_sub(i) as f32 / (total - t) as f32).clamp(0., 1.);
                self.history.push(self.cpu_load);
                if self.history.len() > 80 {
                    self.history.remove(0);
                }
            }
            self.prev = Some((idle, total));
        }
    }
}
pub fn dark_theme() -> bool {
    for (group, key) in [
        ("org.cinnamon.desktop.interface", "gtk-theme"),
        ("org.gnome.desktop.interface", "color-scheme"),
        ("org.gnome.desktop.interface", "gtk-theme"),
    ] {
        if let Some(s) = schema(group, key)
            && s.string(key).to_lowercase().contains("dark")
        {
            return true;
        }
    }
    fs::read_to_string(glib::user_config_dir().join("kdeglobals")).is_ok_and(|v| {
        v.lines()
            .any(|l| l.starts_with("ColorScheme=") && l.to_lowercase().contains("dark"))
    })
}
fn parse_wpctl(line: &str) -> Option<(f32, bool)> {
    let n = line
        .strip_prefix("Volume:")?
        .split_whitespace()
        .next()?
        .parse::<f32>()
        .ok()?;
    n.is_finite()
        .then_some((n.clamp(0., 1.), line.contains("[MUTED]")))
}
fn sound() -> Option<(f32, bool)> {
    if executable("wpctl").is_some()
        && let Some(v) =
            quick("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).and_then(|s| parse_wpctl(&s))
    {
        return Some(v);
    }
    let vol = quick("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])?;
    let n = vol
        .split_whitespace()
        .find_map(|s| s.strip_suffix('%')?.parse::<f32>().ok())?;
    let mute = quick("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])?;
    Some(((n / 100.).clamp(0., 1.), mute.ends_with("yes")))
}
pub fn volume(level: Option<f32>, mute: bool) -> bool {
    let n = level.map(|v| v.clamp(0., 1.));
    let switch = if mute { "1" } else { "0" };
    if executable("wpctl").is_some()
        && n.is_none_or(|v| {
            quick(
                "wpctl",
                &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{v:.3}")],
            )
            .is_some()
        })
        && quick("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", switch]).is_some()
    {
        return true;
    }
    n.is_none_or(|v| {
        quick(
            "pactl",
            &[
                "set-sink-volume",
                "@DEFAULT_SINK@",
                &format!("{}%", (v * 100.).round()),
            ],
        )
        .is_some()
    }) && quick("pactl", &["set-sink-mute", "@DEFAULT_SINK@", switch]).is_some()
}
pub fn status() -> Status {
    let mut st = Status {
        dark: dark_theme(),
        ..Default::default()
    };
    if let Ok(power) = fs::read_dir("/sys/class/power_supply") {
        for dev in power.flatten() {
            let get = |name: &str| {
                fs::read_to_string(dev.path().join(name))
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            };
            if get("type") == "Battery" && get("scope") != "Device" {
                st.battery = get("capacity").parse().ok();
                st.ac |= matches!(get("status").as_str(), "Charging" | "Full");
            } else {
                st.ac |= get("online") == "1";
            }
        }
    }
    if st.battery.is_none() {
        st.ac = true;
    }
    st.online = gio::NetworkMonitor::default().is_network_available();
    if let Some((level, muted)) = sound() {
        st.sound = level;
        st.muted = muted;
        st.audio = true;
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wireplumber_output() {
        assert_eq!(parse_wpctl("Volume: 0.36 [MUTED]"), Some((0.36, true)));
        assert_eq!(parse_wpctl("Volume: 1.03"), Some((1., false)));
        assert!(parse_wpctl("Volume: nan").is_none());
    }
}
