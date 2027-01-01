pub use App::*;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum App {
    Finder,
    Apps,
    Browser,
    Messages,
    Mail,
    Maps,
    Photos,
    Camera,
    Phone,
    Calendar,
    Contacts,
    Reminders,
    Notes,
    Videos,
    Music,
    Slides,
    Sheets,
    Pages,
    Store,
    Games,
    Devices,
    Board,
    Settings,
    Downloads,
    Trash,
    Calculator,
    Clock,
    About,
    Preview,
    Help,
    Monitor,
}
pub const APPS: [App; 31] = [
    Finder, Apps, Browser, Messages, Mail, Maps, Photos, Camera, Phone, Calendar, Contacts,
    Reminders, Notes, Videos, Music, Slides, Sheets, Pages, Store, Games, Devices, Board, Settings,
    Downloads, Trash, Calculator, Clock, About, Preview, Help, Monitor,
];
pub const ACCENTS: [u32; 8] = [
    0x087bf6, 0x8b55da, 0xef4789, 0xe83e40, 0xfa8422, 0xd29800, 0x35ad58, 0x71757b,
];
pub const COLORS: [u32; 8] = [
    0x20242b, 0x087bf6, 0xb15ce8, 0xff4775, 0xf04444, 0xff9c16, 0x2ebd62, 0xffffff,
];
pub const fn system_text(windows: &'static str, linux: &'static str) -> &'static str {
    if cfg!(target_os = "linux") {
        linux
    } else {
        windows
    }
}
pub fn tr<'a>(en: bool, ru: &'a str, eng: &'a str) -> &'a str {
    if en { eng } else { ru }
}
impl App {
    pub fn title(self, en: bool) -> &'static str {
        let (a, b) = match self {
            Finder => ("Finder", "Finder"),
            Apps => ("Приложения", "Applications"),
            Browser => ("Браузер", "Browser"),
            Messages => ("Сообщения", "Messages"),
            Mail => ("Почта", "Mail"),
            Maps => ("Карты", "Maps"),
            Photos => ("Фото", "Photos"),
            Camera => ("Камера", "Camera"),
            Phone => ("Телефон", "Phone"),
            Calendar => ("Календарь", "Calendar"),
            Contacts => ("Контакты", "Contacts"),
            Reminders => ("Напоминания", "Reminders"),
            Notes => ("Заметки", "Notes"),
            Videos => ("Видео", "TV"),
            Music => ("Музыка", "Music"),
            Slides => ("Презентации", "Presentations"),
            Sheets => ("Таблицы", "Spreadsheets"),
            Pages => ("Документы", "Documents"),
            Store => ("Магазин", "App Store"),
            Games => ("Игры", "Games"),
            Devices => ("Устройства", "Devices"),
            Board => ("Доска", "Freeform"),
            Settings => ("Системные настройки", "System Settings"),
            Downloads => ("Загрузки", "Downloads"),
            Trash => ("Корзина", "Trash"),
            Calculator => ("Калькулятор", "Calculator"),
            Clock => ("Часы", "Clock"),
            About => ("Об этом компьютере", "About This PC"),
            Preview => ("Просмотр", "Preview"),
            Help => ("Справка Luma", "Luma Help"),
            Monitor => ("Мониторинг системы", "Activity Monitor"),
        };
        tr(en, a, b)
    }
    pub fn keywords(self) -> &'static str {
        match self {
            Finder => "проводник файлы folders files explorer",
            Apps => "launchpad пуск start",
            Settings => "settings настройки параметры",
            Browser => "веб web safari интернет",
            Calculator => "calc счёт",
            Notes => "текст блокнот notepad",
            Clock => "таймер timer секундомер",
            Photos => "изображения pictures",
            Messages => "chat чат",
            Videos => "кино фильмы movies",
            Music => "аудио audio",
            Games => "xbox game",
            Board => "рисование sketch draw paint",
            Monitor => "задачи память task manager cpu",
            _ => "",
        }
    }
    pub fn size(self) -> (f32, f32) {
        match self {
            Settings => (886., 632.),
            Finder => (924., 570.),
            Calendar => (848., 548.),
            Notes => (838., 540.),
            Reminders => (746., 484.),
            Calculator => (334., 484.),
            About => (396., 492.),
            Clock => (532., 438.),
            Contacts => (744., 482.),
            Help => (702., 534.),
            Browser => (742., 438.),
            Preview => (778., 562.),
            Monitor => (674., 477.),
            Board => (882., 570.),
            _ => (814., 530.),
        }
    }
    pub fn minimum(self) -> (f32, f32) {
        match self {
            Calculator | About | Clock => self.size(),
            Monitor => (590., 420.),
            Settings => (742., 426.),
            Finder => (624., 370.),
            Calendar => (715., 440.),
            Preview => (480., 340.),
            _ => (618., 382.),
        }
    }
    pub fn fixed(self) -> bool {
        matches!(self, Calculator | About | Clock)
    }
    pub fn library(self) -> bool {
        matches!(self, Photos | Music | Videos)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Pin {
    Local(App),
    Windows(String),
}
#[derive(Clone, Debug)]
pub struct Link {
    pub pin_rank: Option<usize>,
    pub executable: String,
    pub id: Option<crate::platform::ShellId>,
    pub name: String,
    pub key: String,
    pub target: String,
    pub search: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    pub stamp: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    pub done: bool,
    pub date: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    pub detail: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stroke {
    pub color: u32,
    pub thickness: f32,
    pub pts: Vec<[f32; 2]>,
}
/// Visual choices only. Resetting these never changes files or pinned apps.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Style {
    pub enabled: bool,
    pub finish: u8,
    pub shine: f32,
    pub refraction: f32,
    pub contrast: bool,
    pub glass_dock: bool,
    pub glass_bar: bool,
    pub glass_windows: bool,
    pub glass_menus: bool,
    pub glass_widgets: bool,
    pub glass_icons: bool,
    pub gap: f32,
    pub margin: f32,
    pub rounding: f32,
    pub dock_tint: f32,
    /// None keeps the original glass material and follows Appearance.
    pub dock_transparency: Option<f32>,
    pub dock_border_transparency: f32,
    pub align: u8,
    pub indicator: u8,
    pub separator: bool,
    pub bounce: bool,
    pub downloads: bool,
    pub trash: bool,
    pub bar: u8,
    pub bar_shade: f32,
    pub menus: bool,
    pub app_name: bool,
    pub labels: bool,
    pub label_plate: bool,
    pub icon_scale: f32,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            enabled: false,
            finish: 0,
            shine: 0.90,
            refraction: 0.80,
            contrast: false,
            glass_dock: true,
            glass_bar: true,
            glass_windows: true,
            glass_menus: true,
            glass_widgets: true,
            glass_icons: true,
            gap: 55.36 / 42. - 1.,
            margin: 5.,
            rounding: 0.57 / (1.715 + 1. / 42.) * 2.,
            dock_tint: 0.,
            dock_transparency: None,
            dock_border_transparency: 0.,
            align: 1,
            indicator: 0,
            separator: true,
            bounce: true,
            downloads: true,
            trash: true,
            bar: 0,
            bar_shade: 0.,
            menus: true,
            app_name: true,
            labels: true,
            label_plate: false,
            icon_scale: 1.,
        }
    }
}
impl Style {
    fn normalize(&mut self) {
        for field in [
            &mut self.shine,
            &mut self.refraction,
            &mut self.rounding,
            &mut self.dock_tint,
            &mut self.dock_border_transparency,
            &mut self.bar_shade,
        ] {
            *field = field.clamp(0., 1.);
        }
        self.dock_transparency = self.dock_transparency.map(|v| v.clamp(0., 1.));
        self.gap = self.gap.clamp(0.06, 0.7);
        self.margin = self.margin.round().clamp(0., 28.);
        self.icon_scale = self.icon_scale.clamp(0.65, 1.15);
        for mode in [
            &mut self.finish,
            &mut self.align,
            &mut self.indicator,
            &mut self.bar,
        ] {
            *mode = (*mode).min(2);
        }
    }
    pub fn tail(&self) -> usize {
        self.downloads as usize + self.trash as usize
    }
    pub fn pitch(&self) -> f32 {
        1. + self.gap
    }
    pub fn separator_gap(&self) -> f32 {
        if self.separator && self.tail() > 0 {
            0.585
        } else {
            0.
        }
    }
    pub fn dock_units(&self, count: f32) -> f32 {
        // Keep end padding independent of the distance between icons.
        count * self.pitch() + 0.44 + (55.36 / 42. - 1. - self.gap) + self.separator_gap()
    }
    pub fn dock_start(&self, span: f32, length: f32) -> f32 {
        let free = (span - length).max(0.);
        let inset = free.min(18.).min(free * 0.5);
        match self.align {
            0 => inset,
            2 => free - inset,
            _ => free * 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accessory {
    Island,
    Weather,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessoryLook {
    pub layout: u8,
    pub palette: u8,
    pub material: u8,
    pub transparency: f32,
    pub outline: f32,
    pub rounding: f32,
}
impl Default for AccessoryLook {
    fn default() -> Self {
        Self {
            layout: 1,
            palette: 0,
            material: 0,
            transparency: 0.,
            outline: 0.16,
            rounding: 1.,
        }
    }
}
impl AccessoryLook {
    fn normalize(&mut self) {
        self.layout = self.layout.min(2);
        self.palette = self.palette.min(3);
        self.material = self.material.min(2);
        for v in [
            &mut self.transparency,
            &mut self.outline,
            &mut self.rounding,
        ] {
            *v = v.clamp(0., 1.);
        }
    }
}
pub const PLUGIN_COUNT: usize = 5;

// Pre-release profiles had a now-retired fourth slot. Never shift its
// switch onto Cursor Companion or turn on Gravity Mode by accident.
fn read_addons<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<[bool; crate::addons::FILES.len()], D::Error> {
    let mut flags = Vec::<bool>::deserialize(d)?;
    if flags.len() == 6 {
        flags.remove(3);
    }
    let mut enabled = [false; crate::addons::FILES.len()];
    for (slot, flag) in enabled.iter_mut().zip(flags) {
        *slot = flag;
    }
    Ok(enabled)
}

// Older profiles contain only Tray and Animations. Missing slots stay off.
fn read_plugins<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[bool; PLUGIN_COUNT], D::Error> {
    let mut enabled = [false; PLUGIN_COUNT];
    for (slot, flag) in enabled.iter_mut().zip(Vec::<bool>::deserialize(d)?) {
        *slot = flag;
    }
    Ok(enabled)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub style: Style,
    pub english: bool,
    pub theme: u8,
    pub accent: usize,
    pub glass: f32,
    pub wall: usize,
    pub picture: String,
    pub wallpaper_fps: u32,
    pub wallpaper_fit: u8,
    pub pause_wallpaper: bool,
    pub battery_saver: bool,
    pub pause_covered: bool,
    pub recent_wallpapers: Vec<PathBuf>,
    pub dock: Vec<Pin>,
    pub sync_pins: bool,
    pub sync_quick_access: bool,
    pub route_folders: bool,
    pub start_keys: bool,
    pub bars: bool,
    pub hide_other_bars: bool,
    pub last_windows_pins: Vec<String>,
    pub dock_size: f32,
    pub zoom: f32,
    pub enlarge: bool,
    pub hide: bool,
    pub side: u8,
    pub indicators: bool,
    pub recent: bool,
    pub show_desktop: bool,
    #[serde(deserialize_with = "read_plugins")]
    pub plugins: [bool; PLUGIN_COUNT],
    pub jelly_strength: u8,
    pub window_motion: crate::transition::Style,
    pub animate_apps: bool,
    pub click_level: u8,
    pub fx: [bool; 3],
    pub speed: u8,
    pub desktop_positions: std::collections::BTreeMap<PathBuf, [i32; 2]>,
    pub hidden_desktop_items: std::collections::BTreeSet<PathBuf>,
    pub motion: bool,
    pub scale: f32,
    pub show_battery: bool,
    pub percent: bool,
    pub show_wifi: bool,
    pub show_search: bool,
    pub date: bool,
    pub time24: bool,
    pub seconds: bool,
    pub warm: bool,
    pub focus: bool,
    pub sound_icon: bool,
    pub hints: bool,
    pub notes: Vec<Note>,
    pub todos: Vec<Todo>,
    pub contacts: Vec<Contact>,
    pub strokes: Vec<Stroke>,
    pub pinned_dirs: Vec<PathBuf>,
    pub overrides: Vec<(App, String)>,
    pub list_view: bool,
    pub hidden_files: bool,
    pub widgets: [bool; 4],
    pub widgets_locked: bool,
    #[serde(deserialize_with = "read_addons")]
    pub addons: [bool; crate::addons::FILES.len()],
    pub weather_city: String,
    pub weather_look: AccessoryLook,
    pub island_look: AccessoryLook,
    pub weather_pos: Option<[f32; 2]>,
    pub widget_pos: [Option<[f32; 2]>; 4],
    // Separate from the four fixed-size widgets so older JSON arrays remain valid.
    pub music_widget: bool,
    pub music_style: usize,
    pub music_pos: Option<[f32; 2]>,
    pub edge_bars: bool,
    pub hotkeys: bool,
    pub use_animations: bool,
    pub show_names: bool,
    pub open_fullscreen: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            english: false,
            theme: 0,
            accent: 0,
            glass: 0.78,
            style: Style::default(),
            wall: 0,
            picture: String::new(),
            wallpaper_fps: 30,
            wallpaper_fit: 0,
            pause_wallpaper: false,
            battery_saver: true,
            pause_covered: true,
            recent_wallpapers: vec![],
            sync_pins: true,
            sync_quick_access: true,
            route_folders: true,
            start_keys: true,
            bars: true,
            hide_other_bars: false,
            last_windows_pins: Vec::new(),
            dock: APPS[..23].iter().copied().map(Pin::Local).collect(),
            dock_size: 42.,
            zoom: 1.52,
            enlarge: true,
            hide: false,
            side: 0,
            indicators: true,
            recent: false,
            show_desktop: false,
            plugins: [false; PLUGIN_COUNT],
            jelly_strength: 1,
            window_motion: Default::default(),
            animate_apps: true,
            click_level: 1,
            fx: [true; 3],
            speed: 1,
            desktop_positions: Default::default(),
            hidden_desktop_items: Default::default(),
            motion: true,
            scale: 1.,
            show_battery: true,
            percent: false,
            show_wifi: true,
            show_search: false,
            date: true,
            time24: true,
            seconds: false,
            warm: false,
            focus: false,
            sound_icon: false,
            hints: true,
            notes: vec![],
            todos: vec![],
            contacts: vec![],
            strokes: vec![],
            pinned_dirs: vec![],
            overrides: vec![],
            list_view: false,
            hidden_files: false,
            widgets: [false; 4],
            widgets_locked: false,
            addons: [false; crate::addons::FILES.len()],
            weather_city: String::new(),
            weather_look: AccessoryLook::default(),
            island_look: AccessoryLook::default(),
            weather_pos: None,
            widget_pos: [None; 4],
            music_widget: false,
            music_style: 0,
            music_pos: None,
            edge_bars: false,
            hotkeys: false,
            use_animations: true,
            show_names: true,
            open_fullscreen: true,
        }
    }
}
impl Prefs {
    pub fn look_mut(&mut self, which: Accessory) -> &mut AccessoryLook {
        match which {
            Accessory::Island => &mut self.island_look,
            Accessory::Weather => &mut self.weather_look,
        }
    }
    #[cfg(target_os = "linux")]
    pub fn path() -> PathBuf {
        glib::user_config_dir()
            .join("luma-shell")
            .join("shell.json")
    }
    #[cfg(windows)]
    pub fn path() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("LumaDesktop")
            .join("workspace.json")
    }
    /// Never replace an unreadable profile with defaults. Use a distinct
    /// workspace until the original can be read again.
    pub fn open_profile(path: &Path) -> io::Result<(Self, PathBuf)> {
        match Self::load(path) {
            Ok(p) => Ok((p, path.to_owned())),
            Err(_) => {
                let fallback = path.with_extension("recovery.json");
                Ok((Self::load(&fallback)?, fallback))
            }
        }
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut pref = serde_json::from_slice::<Self>(&bytes)?;
        pref.style.normalize();
        pref.island_look.normalize();
        pref.weather_look.normalize();
        pref.wall = pref.wall.min(5);
        pref.wallpaper_fit = pref.wallpaper_fit.min(2);
        pref.wallpaper_fps = pref.wallpaper_fps.clamp(10, 60);
        pref.recent_wallpapers.truncate(6);
        pref.theme = pref.theme.min(2);
        pref.side = pref.side.min(2);
        pref.accent = pref.accent.min(ACCENTS.len() - 1);
        pref.glass = pref.glass.clamp(0., 1.);
        pref.dock_size = pref.dock_size.clamp(28., 78.);
        pref.zoom = pref.zoom.clamp(1.1, 2.1);
        pref.scale = pref.scale.clamp(0.8, 1.5);
        pref.speed = pref.speed.min(2);
        pref.jelly_strength = pref.jelly_strength.min(2);
        pref.click_level = pref.click_level.min(2);
        pref.dock
            .retain(|p| !matches!(p, Pin::Local(Downloads | Trash)));
        pref.weather_city = pref
            .weather_city
            .chars()
            .filter(|v| !v.is_control())
            .take(90)
            .collect();
        pref.music_style = pref.music_style.min(crate::now_playing::STYLES.len() - 1);
        for point in pref
            .widget_pos
            .iter_mut()
            .flatten()
            .chain(&mut pref.music_pos)
            .chain(&mut pref.weather_pos)
        {
            point[0] = point[0].clamp(0., 1.);
            point[1] = point[1].clamp(0., 1.);
        }
        pref.dock.truncate(64);
        if !pref.dock.contains(&Pin::Local(Finder)) {
            pref.dock.insert(0, Pin::Local(Finder))
        }
        if !pref.dock.contains(&Pin::Local(Apps)) {
            pref.dock.insert(1, Pin::Local(Apps))
        }
        Ok(pref)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(self)?;
        #[cfg(windows)]
        let mut f = fs::File::create(&tmp)?;
        #[cfg(target_os = "linux")]
        let mut f = {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .create(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&tmp)?
        };
        io::Write::write_all(&mut f, &bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, path)
    }
    pub fn reset_look(&mut self) {
        *self = Self {
            notes: std::mem::take(&mut self.notes),
            todos: std::mem::take(&mut self.todos),
            contacts: std::mem::take(&mut self.contacts),
            strokes: std::mem::take(&mut self.strokes),
            pinned_dirs: std::mem::take(&mut self.pinned_dirs),
            desktop_positions: std::mem::take(&mut self.desktop_positions),
            show_desktop: self.show_desktop,
            hidden_desktop_items: std::mem::take(&mut self.hidden_desktop_items),
            overrides: std::mem::take(&mut self.overrides),
            english: self.english,
            ..Default::default()
        };
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    pub y: i32,
    pub m: i32,
    pub d: i32,
}
impl Day {
    pub fn key(self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
    pub fn month_length(self) -> i32 {
        match self.m {
            2 if self.y % 400 == 0 || self.y % 4 == 0 && self.y % 100 != 0 => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
    pub fn shift(self, n: i32) -> Self {
        let z = (self.y * 12 + self.m - 1 + n).clamp(12, 119999);
        let mut date = Self {
            y: z / 12,
            m: z % 12 + 1,
            d: self.d,
        };
        date.d = date.d.min(date.month_length());
        date
    }
    pub fn weekday(self) -> usize {
        let offset = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][(self.m - 1) as usize];
        let y = self.y - i32::from(self.m < 3);
        ((y + y / 4 - y / 100 + y / 400 + offset + self.d + 6) % 7) as usize
    }
    pub fn grid(self, index: i32) -> Self {
        let mut a = Self { d: 1, ..self };
        let d = index + 1 - a.weekday() as i32;
        if d < 1 {
            a = a.shift(-1);
            a.d = a.month_length() + d;
        } else if d > a.month_length() {
            let d = d - a.month_length();
            a = a.shift(1);
            a.d = d;
        } else {
            a.d = d;
        }
        a
    }
    pub fn mon(self, en: bool) -> &'static str {
        (if en {
            [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ]
        } else {
            [
                "Январь",
                "Февраль",
                "Март",
                "Апрель",
                "Май",
                "Июнь",
                "Июль",
                "Август",
                "Сентябрь",
                "Октябрь",
                "Ноябрь",
                "Декабрь",
            ]
        })[(self.m - 1) as usize]
    }
    pub fn short_mon(self, en: bool) -> &'static str {
        (if en {
            [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ]
        } else {
            [
                "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
            ]
        })[(self.m - 1) as usize]
    }
    pub fn wd(self, en: bool) -> &'static str {
        days(en)[self.weekday()]
    }
    pub fn short(self, en: bool) -> String {
        if en {
            format!("{} {} {}", self.wd(en), self.short_mon(en), self.d)
        } else {
            format!("{} {}, {}", self.d, self.short_mon(en), self.wd(en))
        }
    }
}
pub fn days(en: bool) -> [&'static str; 7] {
    if en {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    } else {
        ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    pub day: Day,
    pub h: u16,
    pub m: u16,
    pub s: u16,
}
impl Now {
    pub fn clock(self, time24: bool, secs: bool) -> String {
        let h = if time24 {
            format!("{:02}", self.h)
        } else {
            ((self.h + 11) % 12 + 1).to_string()
        };
        let s = if secs {
            format!(":{:02}", self.s)
        } else {
            String::new()
        };
        let am = if time24 {
            ""
        } else if self.h < 12 {
            " AM"
        } else {
            " PM"
        };
        format!("{h}:{:02}{s}{am}", self.m)
    }
    pub fn stamp(self) -> String {
        format!("{}   {}", self.day.key(), self.clock(true, false))
    }
}
