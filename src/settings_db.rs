//! Offline index for the System Settings window. Only predeclared destinations
//! can be opened. Localized metadata from Windows supplies labels and search
//! hints, never file paths, commands, registry actions or arbitrary URLs.
use crate::data::tr;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
use windows::{
    Win32::UI::{Shell::SHLoadIndirectString, WindowsAndMessaging::*},
    core::HSTRING,
};
pub const GROUPS: usize = 11;
pub fn group(i: usize, en: bool) -> (&'static str, &'static str, u32) {
    let (ru, eng, sym, col) = match i {
        0 => ("Система", "System", "\u{e7f4}", 0x007aff),
        1 => (
            "Bluetooth и устройства",
            "Bluetooth & devices",
            "\u{e702}",
            0x1282f7,
        ),
        2 => (
            "Сеть и интернет",
            "Network & internet",
            "\u{e701}",
            0x2d9afa,
        ),
        3 => ("Персонализация", "Personalization", "\u{e790}", 0x9f54d6),
        4 => ("Приложения", "Apps", "\u{e71d}", 0xff942b),
        5 => ("Учётные записи", "Accounts", "\u{e77b}", 0x81899d),
        6 => ("Время и язык", "Time & language", "\u{e774}", 0x33a97a),
        7 => ("Игры", "Gaming", "\u{e7fc}", 0x32ad52),
        8 => (
            "Специальные возможности",
            "Accessibility",
            "\u{e776}",
            0x3377ee,
        ),
        9 => (
            "Конфиденциальность и защита",
            "Privacy & security",
            "\u{ea18}",
            0x4c83cc,
        ),
        _ => ("Центр обновления", "Windows Update", "\u{e895}", 0x748090),
    };
    (tr(en, ru, eng), sym, col)
}
#[derive(Debug)]
pub struct Route {
    pub id: &'static str,
    pub section: usize,
    pub ru: &'static str,
    pub en: &'static str,
    search: String,
}
impl Route {
    pub fn name(&self, en: bool) -> &'static str {
        tr(en, self.ru, self.en)
    }
    pub fn url(&self) -> String {
        format!("ms-settings:{}", self.id)
    }
}
pub struct Item {
    pub title: String,
    pub page: usize,
    search: String,
}
pub struct Catalog {
    pub pages: Vec<Route>,
    pub items: Vec<Item>,
    pub loaded: bool,
}
#[derive(Clone, Copy)]
pub struct ResultRow {
    pub page: usize,
    pub entry: Option<usize>,
}
pub fn normalize(s: &str) -> String {
    s.to_lowercase()
        .replace('ё', "е")
        .replace(['‑', '–', '—'], "-")
}
impl Default for Catalog {
    fn default() -> Self {
        let mut pages = vec![];
        let mut section = 0;
        for row in include_str!("../assets/settings.txt")
            .lines()
            .map(str::trim)
        {
            if let Some(num) = row.strip_prefix('#') {
                section = num.parse().expect("built-in section");
                continue;
            }
            let mut parts = row.split('|');
            if let (Some(id), Some(ru), Some(en)) = (parts.next(), parts.next(), parts.next()) {
                pages.push(Route {
                    id,
                    ru,
                    en,
                    section,
                    search: normalize(row),
                });
            }
        }
        Self {
            pages,
            items: vec![],
            loaded: false,
        }
    }
}
fn between<'a>(source: &'a str, start: &str, end: &str) -> Option<&'a str> {
    source
        .split_once(start)?
        .1
        .split_once(end)
        .map(|(v, _)| v.trim())
}
fn localized(resource: &str) -> Option<String> {
    let name = resource
        .strip_prefix("@{windows?ms-resource://Windows.UI.SettingsAppThreshold/SearchResources/")?
        .strip_suffix('}')?;
    if name.len() > 360 || name.contains("..") || name.contains(['\\', ':', '{', '}', '@', '?']) {
        return None;
    }
    let mut buf = [0u16; 1024];
    unsafe {
        SHLoadIndirectString(&HSTRING::from(resource), &mut buf, None).ok()?;
    }
    let n = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
    let value = String::from_utf16_lossy(&buf[..n]).replace(['\n', '\r', '\t'], " ");
    (!value.trim().is_empty() && !value.starts_with('@')).then(|| value.trim().to_owned())
}
fn preferred(page: &str, hints: &str) -> &'static str {
    match page.trim_start_matches("SettingsPage") {
        "PowerAndBattery" => {
            if hints.contains("batterysaver_usage") {
                "batterysaver-usagedetails"
            } else {
                "powersleep"
            }
        }
        "Audio" => {
            if hints.contains("volume") {
                "apps-volume"
            } else if hints.contains("input") {
                "sound-defaultinputproperties"
            } else {
                "sound"
            }
        }
        "PCSystemDisplay" | "PCSystemDisplayRemote" => {
            if hints.contains("nightlight") {
                "nightlight"
            } else if hints.contains("hdr") {
                "display-hdr"
            } else if hints.contains("graphics") {
                "display-advancedgraphics"
            } else if hints.contains("advanced") {
                "display-advanced"
            } else {
                "display"
            }
        }
        "RestoreMusUpdate" => {
            if hints.contains("history") {
                "windowsupdate-history"
            } else if hints.contains("advanced") {
                "windowsupdate-options"
            } else {
                "windowsupdate"
            }
        }
        "TimeRegionLanguage" => "regionlanguage",
        "TimeRegionKeyboard" => "keyboard-advanced",
        "TimeRegionSpelling" => "typing",
        "PCSystemBluetooth" => "bluetooth",
        "PCSystemDevices" => "connecteddevices",
        "StorageSenseStorageOverview" => {
            if hints.contains("cleanup") {
                "storagerecommendations"
            } else {
                "storagesense"
            }
        }
        "SearchIndex" | "RationalizedSearchSettings" => "search",
        "EaseOfAccessNarratorNS" => "easeofaccess-narrator",
        "AccountsUsers" | "OtherUsers" => "otherusers",
        "Colors2" => "personalization-colors",
        "DeviceEncryption2" => "deviceencryption",
        "PrivacyAppDiagnostics2" => "privacy-appdiagnostics",
        "PrivacyPasskeys2" => "privacy-passkeys",
        "SharedExperiences2" => "crossdevice",
        "Start2" => "personalization-start",
        "LockScreenOld" => "lockscreen",
        "Background2" => "personalization-background",
        "NetworkWorkplace" | "WorkAccess" => "workplace",
        "RestoreOneBackup" => "backup",
        "Flights" => "windowsinsider",
        "AdvancedSystemSettings" => "about",
        "SecurityDeviceProtection" | "SecurityVirusThreat" | "SecurityBaselineCheck" => {
            "windowsdefender"
        }
        "AppBrowserProtection" => "windowsdefender",
        _ => "",
    }
}
impl Catalog {
    pub fn read() -> Self {
        let mut out = Self::default();
        let base = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let path=base.join(r"ImmersiveControlPanel\Settings\AllSystemSettings_{D6E2A6C6-627C-44F2-8A5C-4959AC0C2B2D}.xml");
        if path.metadata().is_ok_and(|m| m.len() < 12_000_000)
            && let Ok(xml) = std::fs::read_to_string(path)
        {
            out.load(&xml);
        }
        out.loaded = true;
        out
    }
    fn load(&mut self, xml: &str) {
        let pages = self
            .pages
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id, i))
            .collect::<HashMap<_, _>>();
        let mut seen = HashSet::new();
        for part in xml.split("<SearchableContent").skip(1).take(6000) {
            let Some((body, _)) = part.split_once("</SearchableContent>") else {
                continue;
            };
            let path = between(body, "<Path>", "</Path>").unwrap_or("");
            let page = between(path, "<PageID>", "</PageID>").unwrap_or("");
            let keywords = between(body, "<Filename>", "</Filename>")
                .unwrap_or("")
                .to_ascii_lowercase();
            let ids = between(path, "<PolicyIds>", "</PolicyIds>").unwrap_or("");
            let target = pages
                .get(preferred(page, &keywords))
                .or_else(|| ids.split(';').find_map(|id| pages.get(id)));
            let Some(&idx) = target else { continue };
            let Some(title) = between(body, "<Description>", "</Description>").and_then(localized)
            else {
                continue;
            };
            if !seen.insert((idx, normalize(&title)))
                || title == self.pages[idx].ru
                || title == self.pages[idx].en
            {
                continue;
            }
            let extra = between(body, "<HighKeywords>", "</HighKeywords>")
                .and_then(localized)
                .unwrap_or_default();
            let search = normalize(&format!("{title} {extra} {}", keywords.replace('_', " ")));
            self.items.push(Item {
                title,
                page: idx,
                search,
            });
        }
        self.items.sort_by_cached_key(|it| normalize(&it.title));
    }
    pub fn search(&self, q: &str) -> Vec<ResultRow> {
        let q = normalize(q.trim());
        if q.is_empty() {
            return vec![];
        }
        let terms = q.split_whitespace().take(10).collect::<Vec<_>>();
        let matches = |search: &str| terms.iter().all(|term| search.contains(term));
        let mut rows = Vec::new();
        for (i, p) in self.pages.iter().enumerate() {
            if matches(&p.search) {
                let score = if normalize(p.ru).starts_with(&q) || normalize(p.en).starts_with(&q) {
                    0
                } else {
                    2
                };
                rows.push((
                    score,
                    ResultRow {
                        page: i,
                        entry: None,
                    },
                ));
            }
        }
        for (i, it) in self.items.iter().enumerate() {
            if matches(&it.search) {
                let score = if it.search.starts_with(&q) {
                    1
                } else if matches(&normalize(&it.title)) {
                    3
                } else {
                    5
                };
                rows.push((
                    score,
                    ResultRow {
                        page: it.page,
                        entry: Some(i),
                    },
                ));
            }
        }
        rows.sort_by_key(|&(score, _)| score);
        rows.into_iter().map(|(_, r)| r).collect()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputSetting {
    Pointer,
    Wheel,
    Rate,
    Delay,
}
use InputSetting::*;
impl InputSetting {
    pub fn at(self, position: f32) -> u32 {
        let (min, max) = self.range();
        (min as f32 + (max - min) as f32 * position.clamp(0., 1.)).round() as u32
    }
    pub fn range(self) -> (u32, u32) {
        match self {
            Pointer => (1, 20),
            Wheel => (1, 100),
            Rate => (0, 31),
            Delay => (0, 3),
        }
    }
    fn actions(self) -> (SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_ACTION) {
        match self {
            Pointer => (SPI_GETMOUSESPEED, SPI_SETMOUSESPEED),
            Wheel => (SPI_GETWHEELSCROLLLINES, SPI_SETWHEELSCROLLLINES),
            Rate => (SPI_GETKEYBOARDSPEED, SPI_SETKEYBOARDSPEED),
            Delay => (SPI_GETKEYBOARDDELAY, SPI_SETKEYBOARDDELAY),
        }
    }
    fn read(self) -> Option<u32> {
        let mut value = 0u32;
        unsafe {
            SystemParametersInfoW(
                self.actions().0,
                0,
                Some((&mut value as *mut u32).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .ok()?;
        }
        Some(value)
    }
    pub fn write(self, value: u32) -> bool {
        let (min, max) = self.range();
        if !(min..=max).contains(&value) {
            return false;
        }
        let (ui, pv) = if self == Pointer {
            (0, Some(std::ptr::without_provenance_mut(value as usize)))
        } else {
            (value, None)
        };
        unsafe {
            SystemParametersInfoW(
                self.actions().1,
                ui,
                pv,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
            .is_ok()
        }
    }
}
#[derive(Default)]
pub struct InputValues(pub [Option<u32>; 4]);
impl InputValues {
    pub fn current() -> Self {
        Self([Pointer, Wheel, Rate, Delay].map(InputSetting::read))
    }
    pub fn get(&self, k: InputSetting) -> Option<u32> {
        self.0[k as usize]
    }
    pub fn set(&mut self, k: InputSetting, amount: f32) -> u32 {
        let v = k.at(amount);
        self.0[k as usize] = Some(v);
        v
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowlist_has_only_navigational_endpoints() {
        let list = Catalog::default();
        let mut keys = HashSet::new();
        assert!(list.pages.len() > 150);
        for page in &list.pages {
            assert!(keys.insert(page.id) && page.section < GROUPS);
            assert!(
                page.id
                    .chars()
                    .all(|v| v.is_ascii_alphanumeric() || v == '-')
            );
            assert!(!page.id.contains("launch") && !page.id.ends_with("-action"));
        }
        assert!(localized("@C:\\other.dll,-4").is_none());
        assert!(
            localized(
                "@{windows?ms-resource://Windows.UI.SettingsAppThreshold/SearchResources/../../bad}"
            )
            .is_none()
        );
        assert!(!list.search("клавиатур").is_empty());
        assert!(!list.search("mouse").is_empty());
    }
    #[test]
    fn keyboard_and_mouse_ranges_are_bounded() {
        let mut values = InputValues::default();
        for k in [Pointer, Wheel, Rate, Delay] {
            assert_eq!(values.set(k, -0.4), k.range().0);
            assert_eq!(values.set(k, 1.5), k.range().1);
        }
    }
}
