//! Control-center routes are data, never shell input. Include installed
//! XDG settings launchers in addition to the cross-desktop categories.
use crate::{
    data::tr,
    platform::{executable, quick, run_first, schema},
};
use gio::prelude::*;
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
        7 => ("Расширения", "Extensions", "\u{e74c}", 0x32ad52),
        8 => (
            "Специальные возможности",
            "Accessibility",
            "\u{e776}",
            0x3377ee,
        ),
        9 => (
            "Конфиденциальность и защита",
            "Privacy & security",
            "\u{e72e}",
            0x4c83cc,
        ),
        _ => ("Центр обновления", "Software updates", "\u{e895}", 0x748090),
    };
    (tr(en, ru, eng), sym, col)
}

const TABLE: &str = include_str!("../../assets/linux-settings.txt");
#[derive(Debug)]
pub struct Route {
    pub id: &'static str,
    pub section: usize,
    ru: String,
    en: String,
    search: String,
    target: String,
}
impl Route {
    pub fn name(&self, en: bool) -> &str {
        if en { &self.en } else { &self.ru }
    }
    pub fn url(&self) -> String {
        self.target.clone()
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
        let mut pages = Vec::new();
        for row in TABLE.lines() {
            let fields: Vec<_> = row.split('|').collect();
            if let [section, id, ru, en, ..] = fields.as_slice() {
                pages.push(Route {
                    id,
                    section: section.parse().unwrap(),
                    ru: ru.to_string(),
                    en: en.to_string(),
                    search: normalize(row),
                    target: format!("ms-settings:{id}"),
                });
            }
        }
        Self {
            pages,
            items: Vec::new(),
            loaded: false,
        }
    }
}
fn desktop() -> String {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase()
}
fn center() -> (usize, &'static str) {
    let de = desktop();
    let options = [
        ("cinnamon", 4, "cinnamon-settings"),
        ("kde", 5, "systemsettings"),
        ("gnome", 6, "gnome-control-center"),
        ("xfce", 7, "xfce4-settings-manager"),
        ("mate", 8, "mate-control-center"),
    ];
    options
        .iter()
        .filter(|(name, _, _)| de.contains(name))
        .chain(options.iter())
        .find(|(_, _, cmd)| executable(cmd).is_some())
        .map(|&(_, i, cmd)| (i, cmd))
        .unwrap_or((0, ""))
}
fn panel(id: &str, index: usize) -> Option<&'static str> {
    TABLE.lines().find_map(|line| {
        let mut fields = line.split('|');
        if fields.nth(1)? != id || index < 4 {
            return None;
        }
        fields.nth(index - 2).filter(|s| !s.is_empty())
    })
}
pub fn launch(route: &str) -> bool {
    let (index, center) = center();
    let id = match route {
        "gaming-gamemode" => "appsfeatures",
        "keyboard-advanced" => "devices-keyboard",
        other => other,
    };
    if let Some(module) = panel(id, index) {
        if let Some(cmd) = module.strip_prefix('!') {
            if run_first(&[cmd]) {
                return true;
            }
        } else if index == 5 {
            if run_first(&[&format!("kcmshell6 kcm_{module}")]) {
                return true;
            }
        } else if index == 4 || index == 6 {
            if run_first(&[&format!("{center} {module}")]) {
                return true;
            }
        } else if run_first(&[module]) {
            return true;
        }
    }
    let fallback: &[&str] = match id {
        "display" => &["wdisplays", "arandr", "lxrandr", "nwg-displays"],
        "sound" | "apps-volume" => &["pavucontrol", "pwvucontrol", "helvum"],
        "bluetooth" => &["blueman-manager", "overskride"],
        "windowsupdate" => &[
            "mintupdate",
            "cachyos-hello",
            "pamac-manager --updates",
            "octopi",
            "plasma-discover --mode Update",
            "gnome-software --mode=updates",
        ],
        "appsfeatures" => &[
            "mintinstall",
            "pamac-manager",
            "plasma-discover",
            "gnome-software",
            "octopi",
        ],
        "printers" => &["system-config-printer"],
        "storagesense" => &["gnome-disks", "filelight", "baobab", "gparted"],
        "powersleep" => &["xfce4-power-manager-settings", "mate-power-preferences"],
        route if route.starts_with("network-") => &["nm-connection-editor"],
        _ => &[],
    };
    run_first(fallback)
        || (!center.is_empty() && run_first(&[center]))
        || run_first(&["lxqt-config", "lxappearance", "nwg-look"])
}
impl Catalog {
    pub fn read() -> Self {
        let mut out = Self::default();
        for a in gio::AppInfo::all() {
            let Some(d) = a.downcast_ref::<gio::DesktopAppInfo>() else {
                continue;
            };
            let Some(id) = a.id() else { continue };
            if !a.should_show()
                || id.starts_with("luma-shell")
                || !d
                    .categories()
                    .is_some_and(|cs| cs.split(';').any(|s| s == "Settings"))
            {
                continue;
            }
            let title = a.display_name().to_string();
            let description = a.description().unwrap_or_default();
            let search = normalize(&format!(
                "{title} {description} {id} {}",
                d.keywords().join(" ")
            ));
            let page = out.pages.len();
            out.pages.push(Route {
                id: "desktop",
                section: if search.contains("network") {
                    2
                } else if search.contains("security") {
                    9
                } else {
                    0
                },
                ru: title.clone(),
                en: title,
                search,
                target: format!("desktop:{id}"),
            });
            if !description.is_empty() {
                out.items.push(Item {
                    page,
                    title: description.to_string(),
                    search: normalize(&description),
                });
            }
        }
        if center().0 == 5
            && let Some(data) = quick("kcmshell6", &["--list"])
        {
            for line in data.lines() {
                let Some((id, title)) = line.split_once(" - ") else {
                    continue;
                };
                let id = id.trim();
                if !valid_kcm(id) {
                    continue;
                }
                let title = title.trim().to_string();
                out.pages.push(Route {
                    id: "kcm",
                    section: 0,
                    ru: title.clone(),
                    en: title,
                    search: normalize(line),
                    target: format!("kcm:{id}"),
                });
            }
        }
        out.loaded = true;
        out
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
                let score = if normalize(&p.ru).starts_with(&q) || normalize(&p.en).starts_with(&q)
                {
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
            Rate => (1, 50),
            Delay => (0, 3),
        }
    }

    fn source(self) -> Option<(gio::Settings, &'static str)> {
        let cinnamon = desktop().contains("cinnamon");
        if !cinnamon && !desktop().contains("gnome") {
            return None;
        }
        let (group, key) = match self {
            Pointer => (
                if cinnamon {
                    "org.cinnamon.desktop.peripherals.mouse"
                } else {
                    "org.gnome.desktop.peripherals.mouse"
                },
                "speed",
            ),
            Delay | Rate => (
                if cinnamon {
                    "org.cinnamon.desktop.peripherals.keyboard"
                } else {
                    "org.gnome.desktop.peripherals.keyboard"
                },
                if self == Delay {
                    "delay"
                } else {
                    "repeat-interval"
                },
            ),
            Wheel => return None,
        };
        let s = schema(group, key)?;
        (s.is_writable(key)
            && s.value(key).type_().as_str() == if self == Pointer { "d" } else { "u" })
        .then_some((s, key))
    }
    fn read(self) -> Option<u32> {
        let (s, k) = self.source()?;
        Some(match self {
            Pointer => ((s.double(k) + 1.) * 9.5).round() as u32 + 1,
            Delay => s.uint(k).div_ceil(250).clamp(1, 4) - 1,
            Rate => (1000 / s.uint(k).max(1)).clamp(1, 50),
            Wheel => return None,
        })
    }
    pub fn write(self, value: u32) -> bool {
        let (min, max) = self.range();
        if !(min..=max).contains(&value) {
            return false;
        }
        let Some((s, k)) = self.source() else {
            return false;
        };
        match self {
            Pointer => s.set_double(k, (value - 1) as f64 / 9.5 - 1.).is_ok(),
            Delay => s.set_uint(k, (value + 1) * 250).is_ok(),
            Rate => s.set_uint(k, 1000 / value).is_ok(),
            Wheel => false,
        }
    }
}
pub fn valid_kcm(id: &str) -> bool {
    id.starts_with("kcm_")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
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
    fn routes_are_unique_and_complete() {
        let mut ids = std::collections::HashSet::new();
        for row in TABLE.lines() {
            assert_eq!(row.split('|').count(), 9, "{row}");
            assert!(ids.insert(row.split('|').nth(1).unwrap()));
        }
        assert_eq!(panel("display", 4), Some("display"));
        assert_eq!(panel("display", 5), Some("kscreen"));
        assert!(!Catalog::default().search("Мониторы").is_empty());
        assert!(!valid_kcm("kcm_foo bar"));
    }
}
