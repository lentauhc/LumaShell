//! Liquid Glass is an optional material pack, not a dynamically linked library.
//! Keep the same byte layout on both platforms. No image decoder runs on it.
use crate::{data::*, model::*};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const FILE: &str = "LumaGlass.luma";
const HASH: &str = include_str!("../plugins/glass.sha256");
const HEADER: usize = 5 + 15 + 6;
pub const SIDE: usize = 128;
const LENGTH: usize = HEADER + SIDE * SIDE * 4;

pub struct Pack(Vec<u8>);
#[derive(Clone, Copy)]
pub struct Optics {
    pub clarity: f32,
    pub frost: f32,
    pub tint: f32,
    pub shine: f32,
    pub lens: f32,
}

fn verify(data: &[u8]) -> bool {
    if data.len() != LENGTH || !data.starts_with(b"LGLS\x01") {
        return false;
    }
    #[cfg(windows)]
    {
        crate::host::session::plugins::glass_digest(data, HASH.trim())
    }
    #[cfg(target_os = "linux")]
    {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(data)) == HASH.trim()
    }
}

fn installed() -> PathBuf {
    #[cfg(windows)]
    let dir = Prefs::path().with_file_name("plugins");
    #[cfg(target_os = "linux")]
    let dir = glib::user_data_dir().join("luma-shell/plugins");
    dir.join("glass-v1").join(FILE)
}

impl Pack {
    fn read(path: &Path) -> Option<Self> {
        if !path.is_absolute() {
            return None;
        }
        let info = path.symlink_metadata().ok()?;
        if !info.is_file() || info.len() != LENGTH as u64 {
            return None;
        }
        let mut bytes = Vec::with_capacity(LENGTH);
        fs::File::open(path)
            .ok()?
            .take((LENGTH + 1) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        verify(&bytes).then_some(Self(bytes))
    }
    pub fn find(downloads: Option<&PathBuf>) -> Option<Self> {
        Self::read(&installed())
            .or_else(|| Self::read(&std::env::current_exe().ok()?.parent()?.join(FILE)))
            .or_else(|| Self::read(&downloads?.join(FILE)))
    }
    fn install(&self, path: &Path) -> std::io::Result<()> {
        if Self::read(path).is_some() {
            return Ok(());
        }
        if !path.is_absolute() {
            return Err(std::io::Error::other("Invalid plugin location"));
        }
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = file.write_all(&self.0).and_then(|_| file.sync_all());
        drop(file);
        let result = result.and_then(|_| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    pub fn optics(&self, f: &Style) -> Optics {
        let idx = 5 + f.finish.min(2) as usize * 5;
        let at = |i: usize| self.0[idx + i] as f32 / 255.;
        Optics {
            clarity: at(0),
            frost: at(1),
            tint: at(2),
            shine: at(3) * f.shine,
            lens: at(4) * f.refraction,
        }
    }
    pub fn bend(&self) -> &[u8] {
        &self.0[20..HEADER]
    }
    pub fn pixels(&self) -> &[u8] {
        &self.0[HEADER..]
    }
    #[cfg(test)]
    pub fn fixture() -> Self {
        Self(generator::pack())
    }
}

impl State {
    pub fn load_glass(&mut self) {
        self.material = Pack::find(self.folders.get(3));
    }
    pub fn glass(&self) -> Option<&Pack> {
        self.material.as_ref().filter(|_| self.pref.style.enabled)
    }
    pub fn import_glass(&mut self, path: &Path) {
        if let Some(pack) = Pack::read(path) {
            self.material = Some(pack);
            self.pref.style.enabled = false;
            self.toggle_glass();
        } else {
            self.notify(
                self.t(
                    "Файл Liquid Glass не прошёл проверку.",
                    "The Liquid Glass file did not pass verification.",
                ),
                Some(Settings),
            );
        }
    }
    pub fn toggle_glass(&mut self) {
        if self.glass().is_some() {
            self.pref.style.enabled = false;
        } else {
            if self.material.is_none() {
                self.load_glass();
            }
            let Some(pack) = &self.material else {
                self.effects.push(Effect::ChooseGlass);
                return;
            };
            if !self.demo && !cfg!(test) && pack.install(&installed()).is_err() {
                self.notify(
                    self.t(
                        "Не удалось сохранить плагин в профиле.",
                        "Could not save the plugin in your profile.",
                    ),
                    Some(Settings),
                );
                return;
            }
            self.pref.style.enabled = true;
        }
        self.effects.push(Effect::DesktopChanged);
        self.mark();
    }
}
#[cfg(test)]
#[path = "../plugins/glass.rs"]
mod generator;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_pack_only() {
        let mut data = generator::pack();
        assert!(verify(&data));
        assert!(
            data[HEADER..]
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3].iter().all(|c| *c <= p[3]))
        );
        data[HEADER + 240] ^= 1;
        assert!(!verify(&data));
        assert!(!verify(&data[..HEADER]));
    }
}
