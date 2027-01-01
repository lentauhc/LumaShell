#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod addons;
mod app_icon;
mod assets;
mod data;
mod desktop;
#[cfg_attr(target_os = "linux", path = "linux/fileops.rs")]
mod fileops;
mod files;
mod finder;
mod geom;
mod glass;
#[cfg_attr(target_os = "linux", path = "linux/host.rs")]
mod host;
mod input;
#[cfg_attr(target_os = "linux", path = "linux/media.rs")]
mod media;
mod model;
mod now_playing;
#[cfg_attr(target_os = "linux", path = "linux/paint.rs")]
mod paint;
#[cfg_attr(target_os = "linux", path = "linux/platform.rs")]
mod platform;
#[cfg_attr(target_os = "linux", path = "linux/settings_db.rs")]
mod settings_db;
mod showcase;
mod tools;
mod transition;
mod ui;
#[cfg_attr(target_os = "linux", path = "linux/wallpaper.rs")]
mod wallpaper;
#[cfg(windows)]
use std::path::PathBuf;
#[cfg(target_os = "linux")]
#[path = "linux/keys.rs"]
mod keys;
#[cfg(windows)]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _com = platform::Apartment::new()?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let arg = |name: &str| {
        args.iter()
            .position(|s| s == name)
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
    };
    if let Some(path) = arg("--preview") {
        return showcase::render(&path, false);
    }
    if let Some(path) = arg("--gallery") {
        return showcase::render(&path, true);
    }
    #[cfg(debug_assertions)]
    if let Some(dir) = arg("--integration-check") {
        return host::session::live_test(&dir);
    }
    match args.first().and_then(|v| v.to_str()) {
        Some("--guard" | "--guard-test") => {
            host::session::rescue::watch(&args, args[0] == "--guard-test")
        }
        Some("--open-directory") if args.len() == 2 => {
            host::session::open_directory(std::path::Path::new(&args[1]))
        }
        Some("--restore") => {
            host::session::rescue::restore();
            Ok(())
        }
        Some("--self-check" | "--windowed") => host::run(true, arg("--self-check")),
        _ => host::session::run(arg("--shell-check"), arg("--folder")),
    }
}
#[cfg(windows)]
fn main() {
    if let Err(err) = run() {
        eprintln!("{err}");
        if std::env::args_os().len() == 1 {
            use windows::{
                Win32::UI::WindowsAndMessaging::*,
                core::{HSTRING, w},
            };
            let text = HSTRING::from(format!("Не удалось открыть Luma.\n{err}"));
            unsafe {
                MessageBoxW(None, &text, w!("Luma Shell"), MB_OK | MB_ICONERROR);
            }
        }
        std::process::exit(1);
    }
}
#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = host::run() {
        eprintln!("Luma Shell — {e}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests;
