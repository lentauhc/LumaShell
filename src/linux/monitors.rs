//! Brightness providers are hardware-only. Associate DDC writes with both
//! the bus and monitor identity so a pending value cannot follow a hotplug.
use super::{Reading, Requests, Scale};
use crate::platform::{command, executable, quick};
use glib::variant::ToVariant;
use std::{fs, path::Path, time::Duration};

fn backlight(path: &Path) -> Option<Scale> {
    let raw = |n: &str| {
        fs::read_to_string(path.join(n))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
    };
    Scale::new(0, raw("brightness")?, raw("max_brightness")?)
}
fn write_light(name: &str, raw: u32) -> bool {
    let value = raw.max(1);
    if let Ok(system) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        && crate::media::call(
            &system,
            "org.freedesktop.login1",
            "/org/freedesktop/login1/session/auto",
            "org.freedesktop.login1.Session",
            "SetBrightness",
            Some(&("backlight", name, value).to_variant()),
        )
        .is_some()
    {
        return true;
    }
    quick(
        "brightnessctl",
        &[
            "--class",
            "backlight",
            "--device",
            name,
            "set",
            &value.to_string(),
        ],
    )
    .is_some()
}
fn buses(data: &str) -> Vec<(String, String)> {
    let mut list = Vec::new();
    let mut current = None;
    for line in data.lines().map(str::trim) {
        if line.starts_with("Display ") || line.starts_with("Invalid display") {
            current = None;
        } else if let Some(bus) = line
            .strip_prefix("I2C bus:")
            .and_then(|s| s.trim().strip_prefix("/dev/i2c-"))
            && bus.parse::<u32>().is_ok()
        {
            current = Some(bus.to_string());
        } else if let Some(id) = line.strip_prefix("Monitor:")
            && let Some(bus) = current.take()
            && !id.trim().is_empty()
        {
            list.push((bus, id.trim().to_string()));
        }
    }
    list
}
fn parse_vcp(s: &str) -> Option<Scale> {
    s.lines().find_map(|line| {
        let tokens: Vec<_> = line.split_whitespace().collect();
        match tokens.as_slice() {
            ["VCP", "10", "C", now, max, ..] => Scale::new(0, now.parse().ok()?, max.parse().ok()?),
            _ => None,
        }
    })
}
fn ddc(args: &[&str]) -> Option<String> {
    command("ddcutil", args, Duration::from_secs(7)).ok()
}
pub(super) fn scan(requests: &Requests, _probe: bool) -> Vec<Reading> {
    let mut rows = Vec::new();
    let mut devices: Vec<_> = fs::read_dir("/sys/class/backlight")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    devices.sort();
    for path in devices {
        let Some(level) = backlight(&path) else {
            continue;
        };
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let key = format!("backlight:{name}");
        let expected = requests.get(&key);
        let ok = expected.is_none_or(|&n| write_light(name, level.raw(n)));
        let value = backlight(&path).map(|s| s.pct());
        let failed = !ok || expected.is_some_and(|&n| value.is_none_or(|v| v.abs_diff(n) > 2));
        rows.push(Reading {
            display: rows.len(),
            protocol: "Backlight",
            key,
            value,
            failed,
        });
    }
    if executable("ddcutil").is_some()
        && let Some(data) = ddc(&["detect", "--brief"])
    {
        for (bus, id) in buses(&data).into_iter().take(12) {
            let key = format!("ddc:{bus}:{id}");
            let read = || parse_vcp(&ddc(&["--bus", &bus, "getvcp", "10", "--terse"])?);
            let mut level = read();
            let mut failed = false;
            if let Some(&n) = requests.get(&key)
                && let Some(scale) = level.as_ref()
            {
                let raw = scale.raw(n).to_string();
                let result = ddc(&["--bus", &bus, "setvcp", "10", &raw]);
                level = read();
                failed = result.is_none() || level.as_ref().is_none_or(|s| s.pct().abs_diff(n) > 2);
            }
            rows.push(Reading {
                display: rows.len(),
                protocol: "DDC/CI",
                key,
                value: level.map(|s| s.pct()),
                failed,
            });
        }
    }
    rows
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ddc_requires_monitor_identity() {
        let list = buses(
            "Display 1\n   I2C bus: /dev/i2c-3\n   DRM connector: card0-HDMI-1\n   Monitor: DEL:XYZ:123\nDisplay 2\n   I2C bus: /dev/i2c-7\n",
        );
        assert_eq!(list, vec![("3".to_string(), "DEL:XYZ:123".to_string())]);
        assert_eq!(parse_vcp("VCP 10 C  40 80").unwrap().pct(), 50);
        assert!(parse_vcp("VCP 10 ERR").is_none());
        assert!(parse_vcp("VCP 12 C 30 100").is_none());
    }
}
