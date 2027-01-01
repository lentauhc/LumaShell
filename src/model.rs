use crate::{
    data::*,
    files::*,
    geom::*,
    platform::{Machine, Status, Task},
    tools::*,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Page {
    Plugins,
    PluginLook(Accessory),
    Shell,
    System,
    Input,
    Section(usize),
    Detail(usize),
    #[default]
    Appearance,
    Dock,
    Wallpaper,
    MenuBar,
    Control,
    Display,
    Sound,
    Network,
    Bluetooth,
    General,
    Access,
    Keyboard,
    Focus,
    Privacy,
    Apps,
    Power,
    Storage,
    Clock,
    Notifications,
    Widgets,
}
pub const PAGES: [Page; 24] = [
    Page::Shell,
    Page::System,
    Page::Input,
    Page::Network,
    Page::Bluetooth,
    Page::General,
    Page::Access,
    Page::Appearance,
    Page::MenuBar,
    Page::Control,
    Page::Dock,
    Page::Display,
    Page::Wallpaper,
    Page::Widgets,
    Page::Notifications,
    Page::Sound,
    Page::Focus,
    Page::Power,
    Page::Keyboard,
    Page::Clock,
    Page::Privacy,
    Page::Apps,
    Page::Storage,
    Page::Plugins,
];
impl Page {
    pub fn info(self, en: bool) -> (&'static str, &'static str, u32) {
        let (ru, eng, sym, col) = match self {
            Self::PluginLook(Accessory::Island) => {
                ("Dynamic Island", "Dynamic Island", "\u{e995}", 0x38394b)
            }
            Self::PluginLook(Accessory::Weather) => {
                ("Weather Desktop", "Weather Desktop", "\u{e706}", 0x308fce)
            }
            Self::Plugins => ("Плагины", "Plugins", "\u{e74c}", 0x9762db),
            Self::Shell => ("Оболочка", "Desktop shell", "\u{e737}", 0x1e75ef),
            Self::System => (
                system_text("Параметры Windows", "Настройки Linux"),
                system_text("Windows settings", "Linux settings"),
                "\u{e713}",
                0x767d88,
            ),
            Self::Input => ("Мышь и ввод", "Mouse & input", "\u{e962}", 0x606b80),
            Self::Section(i) => return crate::settings_db::group(i, en),
            Self::Detail(_) => ("Параметры", "Settings", "\u{e713}", 0x767d88),
            Self::Appearance => ("Оформление", "Appearance", "\u{e790}", 0x373d49),
            Self::Dock => (
                "Рабочий стол и Dock",
                "Desktop & Dock",
                "\u{e7f4}",
                0x1668eb,
            ),
            Self::Widgets => ("Виджеты", "Widgets", "\u{e71d}", 0x795eda),
            Self::Wallpaper => ("Обои", "Wallpaper", "\u{eb9f}", 0x22a5e8),
            Self::MenuBar => ("Строка меню", "Menu Bar", "\u{e8a1}", 0x66707c),
            Self::Control => ("Пункт управления", "Control Center", "\u{e9e9}", 0x56667e),
            Self::Display => ("Дисплеи", "Displays", "\u{e7f4}", 0x0e89f7),
            Self::Sound => ("Звук", "Sound", "\u{e767}", 0xf14d69),
            Self::Network => ("Wi-Fi", "Wi-Fi", "\u{e701}", 0x1186ff),
            Self::Bluetooth => ("Bluetooth", "Bluetooth", "\u{e702}", 0x1488fe),
            Self::General => ("Основные", "General", "\u{e713}", 0x8c93a0),
            Self::Access => (
                "Универсальный доступ",
                "Accessibility",
                "\u{e776}",
                0x137bf9,
            ),
            Self::Keyboard => ("Клавиатура", "Keyboard", "\u{e765}", 0x818793),
            Self::Focus => ("Фокусирование", "Focus", "\u{e708}", 0x7955ef),
            Self::Privacy => (
                "Конфиденциальность",
                "Privacy & Security",
                "\u{e72e}",
                0x267ef1,
            ),
            Self::Apps => ("Приложения", "Applications", "\u{e71d}", 0x237aff),
            Self::Power => ("Аккумулятор", "Battery", "\u{e850}", 0x35bd52),
            Self::Storage => ("Хранилище", "Storage", "\u{eda2}", 0x828b9a),
            Self::Clock => ("Дата и время", "Date & Time", "\u{e917}", 0xee4459),
            Self::Notifications => ("Уведомления", "Notifications", "\u{ea8f}", 0xf4453e),
        };
        (tr(en, ru, eng), sym, col)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Tray,
    Apple,
    App,
    File,
    Edit,
    View,
    Go,
    Window,
    Help,
    Desktop,
    Dock,
    FileItem,
    FolderLink,
    Launcher,
    Sort,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Closed,
    Menu(Menu),
    Center,
    Network,
    Battery,
    Sound,
    Today,
    Spotlight,
    Launchpad,
    Mission,
    Downloads,
    Bind(App),
    FolderName,
    ConfirmRecycle,
    ConfirmReset,
    ConfirmClear,
}
impl Panel {
    pub fn search(self) -> bool {
        matches!(self, Self::Launchpad | Self::Spotlight | Self::Bind(_))
    }
    pub fn full(self) -> bool {
        matches!(
            self,
            Self::Launchpad | Self::Mission | Self::Menu(Menu::Launcher)
        )
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Icon {
    #[default]
    Empty,
    Local(App),
    Link(usize),
    Task(isize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Contrast,
    GlassDock,
    GlassBar,
    GlassWindows,
    GlassMenus,
    GlassWidgets,
    GlassIcons,
    Separator,
    Bounce,
    Downloads,
    Trash,
    MenuLabels,
    AppName,
    Labels,
    LabelPlate,
    Fx(usize),
    WallpaperPause,
    WallpaperPower,
    WallpaperCovered,
    OtherBars,
    Bars,
    StartKeys,
    FolderRouting,
    SyncPins,
    #[cfg(windows)]
    QuickAccess,
    Login,
    Enlarge,
    Hide,
    Indicators,
    Recent,
    Desktop,
    Motion,
    Names,
    Battery,
    Percent,
    Wifi,
    Search,
    Date,
    Time24,
    Seconds,
    Sound,
    Warm,
    Focus,
    Hints,
    Hidden,
    Full,
    Language,
    Animate,
    #[cfg(windows)]
    AnimateApps,
    Edge,
    Global,
    MusicWidget,
    LockWidgets,
    Widget(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookSlider {
    Transparency,
    Outline,
    Rounding,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookChoice {
    Layout(u8),
    Palette(u8),
    Material(u8),
    Reset,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slide {
    Look(Accessory, LookSlider),
    Shine,
    Refraction,
    DockGap,
    DockMargin,
    Rounding,
    DockTint,
    DockTransparency,
    DockBorderTransparency,
    BarShade,
    IconScale,
    Input(crate::settings_db::InputSetting),
    Size,
    Zoom,
    Glass,
    Brightness(Option<usize>),
    Volume,
    Seek(u64),
    Scale,
}
impl Slide {
    /// The preview and the final value always use the same quantization.
    pub fn value(self, position: f32) -> f32 {
        let x = position.clamp(0., 1.);
        match self {
            Self::Input(k) => k.at(x) as f32,
            Self::Scale => (16. + 14. * x).round() / 20.,
            Self::Size => (28. + 50. * x).round(),
            Self::Zoom => 1.1 + x,
            Self::Look(..)
            | Self::Brightness(_)
            | Self::DockTransparency
            | Self::DockBorderTransparency => (x * 100.).round() / 100.,
            Self::DockGap => (6. + 64. * x).round() / 100.,
            Self::DockMargin => (28. * x).round(),
            Self::IconScale => (65. + 50. * x).round() / 100.,
            Self::Shine
            | Self::Refraction
            | Self::Rounding
            | Self::DockTint
            | Self::BarShade
            | Self::Glass
            | Self::Seek(_)
            | Self::Volume => x,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesCmd {
    SetWallpaper,
    AddTab,
    CloseTab(usize),
    SwitchTab(usize),
    NextTab(bool),
    OpenTab,
    SelectAll,
    ClearSelection,
    CopyFiles,
    CutFiles,
    PasteFiles,
    Rename,
    Recycle,
    RecycleNow,
    Properties,
    OpenWith,
    Back,
    Forward,
    Up,
    Refresh,
    Address,
    Sidebar(usize),
    Item(usize),
    Open,
    Quick,
    New,
    Create,
    Pin,
    Explorer,
    Copy,
    Sort(Sort),
    Grid(bool),
    Library(usize),
    Desk(usize),
    HideDesktopItems,
    RestoreDesktopItems(Option<usize>),
    Stack(usize),
    RevealDownloads,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
    All,
    Undo,
    Redo,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    GlassPlugin,
    Addon(usize),
    Look(Accessory, LookChoice),
    Island(crate::addons::Command),
    SetCity,
    DropWindows,
    Finish(u8),
    DockAlign(u8),
    Indicator(u8),
    BarLook(u8),
    ResetStyle,
    ResetDockTransparency,
    Plugin(usize),
    TrayItem(u64),
    Speed(u8),
    JellyStrength(u8),
    WindowMotion(crate::transition::Style),
    ClickLevel(u8),
    InstallUpdate,
    Fit(u8),
    FrameRate(u32),
    RecentWall(usize),
    Manage(isize, WindowCommand),
    WindowsPage(usize),
    ImportPins,
    ImportDesktop,
    None,
    Block,
    Desktop,
    Dismiss,
    Scroll(Scroll),
    Widget(usize),
    MusicStyle(usize),
    ResetWidgets,
    Panel(Panel),
    Bar(Menu),
    Dock(Icon),
    Launch(Icon),
    App(App),
    Pin(Icon),
    ClearBinding(App),
    Open(&'static str),
    Quit,
    Fullscreen,
    Minimize,
    HideAll,
    NextWindow,
    Move(App),
    Resize(App, u8),
    Focus(App),
    Close(App),
    Fold(App),
    Max(App),
    Tile(App, bool),
    Field(Field),
    Edit(Edit),
    Clear(Field),
    Accept,
    GoBack,
    Page(Page),
    #[cfg(windows)]
    FileManager(bool),
    Toggle(Toggle),
    Slide(Slide),
    Media(crate::media::Transport),
    Theme(u8),
    Accent(usize),
    Wall(usize),
    Picture,
    Side(u8),
    Reset,
    RefreshApps,
    Mute,
    Category(u8),
    GridPage(usize),
    Spot(usize),
    RunWeb,
    Task(isize),
    File(FilesCmd),
    Note(usize),
    AddNote,
    RemoveNote,
    Todo(usize),
    RemoveTodo(usize),
    AddTodo,
    TodoFilter(u8),
    Date(Day),
    Month(i32),
    Now,
    Event,
    Contact(usize),
    AddContact,
    RemoveContact,
    ContactMail,
    Calc(&'static str),
    ClockTab(u8),
    Watch,
    WatchLap,
    Countdown,
    ResetTime,
    Board,
    Pen(usize),
    Thickness,
    UndoStroke,
    Erase,
    DownloadBoard,
    CopyPreview,
    Notice,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scroll {
    Side,
    Prefs,
    Finder,
    Notes,
    NoteText,
    Todos,
    Contacts,
    Preview,
    Stack,
    Apps,
    Tasks,
    Help,
    Library,
    About,
    Events,
}
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub owner: Option<App>,
    pub zone: Scroll,
    pub rect: Rect,
    pub max: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub act: Act,
    pub owner: Option<App>,
}
impl Default for Hit {
    fn default() -> Self {
        Self {
            rect: Rect::default(),
            act: Act::None,
            owner: None,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Window {
    pub app: App,
    pub b: Rect,
    pub previous: Option<Rect>,
    pub tile: Option<bool>,
    pub minimized: bool,
    pub start: Instant,
    pub origin: Point,
}
#[derive(Clone, Debug)]
pub struct Press {
    pub hit: Hit,
    pub slider: f32,
    pub p: Point,
    pub original: Rect,
    pub dragged: bool,
}
pub struct Leaving {
    pub win: Window,
    pub fold: bool,
    pub target: Rect,
    pub at: Instant,
}
pub enum Removed {
    Note(usize, Note),
    Contact(usize, Contact),
    Todo(usize, Todo),
}
pub struct Toast {
    pub text: String,
    pub until: Instant,
    pub app: Option<App>,
}
#[derive(Default)]
pub struct PrefView {
    pub page: Page,
    pub filter: String,
    pub back: Vec<Page>,
    pub forward: Vec<Page>,
}
// A swipe changes page and selection every frame, not the list of apps.
pub struct GridCache {
    query: String,
    category: u8,
    english: bool,
    shell: bool,
    count: usize,
    dock: Vec<Pin>,
    icons: Vec<Icon>,
}
#[derive(Default)]
pub struct Search {
    pub grid: std::cell::RefCell<Option<GridCache>>,
    pub text: String,
    pub sel: usize,
    pub page: usize,
    pub category: u8,
    pub cols: usize,
    pub capacity: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    Launch(Icon),
    Prefs(Page),
    Folder(usize),
    File(usize),
    Note(usize),
    Math(String),
    Web,
}
#[derive(Default)]
pub struct Work {
    pub editor: Editor,
    pub web: String,
    pub addr: String,
    pub folder_name: String,
    pub new_on_desktop: bool,
    pub note: usize,
    pub note_filter: String,
    pub todo: String,
    pub todo_filter: u8,
    pub day: Day,
    pub today: Day,
    pub contact: usize,
    pub calc: Calc,
    pub watch: Watch,
    pub timer: Watch,
    pub timer_length: Duration,
    pub time_str: String,
    pub clock_tab: u8,
    pub pen: usize,
    pub thick: f32,
    pub quick: Option<File>,
    pub preview: String,
    pub quick_ready: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowCommand {
    Minimize,
    Zoom,
    Close,
}
pub enum Effect {
    InstallUpdate,
    DesktopChanged,
    MediaWall(PathBuf),
    Manage(Task, WindowCommand),
    ShowDesktop,
    FileOp(crate::fileops::Request),
    Login(bool),
    Input(crate::settings_db::InputSetting, u32),
    Launch(String),
    #[cfg(target_os = "linux")]
    RunPinned(String),
    Focus(Task),
    Sound(Option<f32>, bool),
    Close,
    Fullscreen,
    Minimize,
    Wallpaper(usize),
    ChoosePicture,
    ChooseGlass,
    Copy(String),
    Paste,
    Job(Job),
    Export,
    Resize,
    RefreshTasks,
}
pub fn same_folder(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || cfg!(windows) && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}
#[derive(Default)]
pub struct QuickAccess {
    pub paths: Vec<PathBuf>,
    extra: Vec<usize>,
    #[cfg(windows)]
    pub reading: bool,
}
pub struct State {
    pub addons: crate::addons::Addons,
    pub plugins: crate::host::session::plugins::Plugins,
    pub material: Option<crate::glass::Pack>,
    pub surface_origin: Point,
    pub brightness: crate::host::session::brightness::Brightness,
    pub pref: Prefs,
    pub screen: Rect,
    pub dpi: f32,
    pub scale: f32,
    pub full: bool,
    pub demo: bool,
    pub shell: bool,
    pub displays: Vec<String>,
    pub auto_start: bool,
    pub competing_bars: bool,
    pub wall_pending: bool,
    pub wall_meta: Option<(&'static str, u32, u32, bool)>,
    pub paused_automatically: bool,
    pub catalog: crate::settings_db::Catalog,
    pub input: crate::settings_db::InputValues,
    pub front_name: String,
    pub request_focus: Option<App>,
    pub external: Option<isize>,
    pub display_size: Rect,
    pub dirty: Option<Instant>,
    pub time: Now,
    pub status: Status,
    pub track: crate::media::Track,
    pub system: Machine,
    pub wins: Vec<Window>,
    pub leaving: Option<Leaving>,
    pub on_desktop: bool,
    pub layout: crate::desktop::Layout,
    pub nav: Option<usize>,
    pub panel: Panel,
    pub anchor: Rect,
    pub menu_target: Icon,
    pub menu_folder: Option<PathBuf>,
    pub panel_since: Instant,
    pub pointer: Point,
    pub hover: Act,
    pub pressed: Option<Press>,
    pub last_click: Option<(Instant, Act, Point)>,
    pub hits: Vec<Hit>,
    pub areas: Vec<Area>,
    pub scroll: HashMap<Scroll, f32>,
    pub effects: Vec<Effect>,
    pub settings: PrefView,
    pub search: Search,
    pub work: Work,
    pub programs: Vec<Link>,
    pub tasks: Vec<Task>,
    pub folders: Vec<PathBuf>,
    pub quick: QuickAccess,
    pub finder: Folder,
    pub browser: crate::finder::BrowserState,
    pub desktop: Folder,
    pub downloads: Folder,
    pub library: Folder,
    pub loaded: bool,
    pub requests: HashSet<String>,
    pub thumbnail_sweep: Option<Instant>,
    pub toast: Option<Toast>,
    pub restore: Option<Removed>,
    pub blink: Instant,
    pub dock_amount: f32,
    pub dock_visible: f32,
    pub dock_hover: f32,
    pub dock_area: Rect,
    pub dock_items: Vec<(Icon, Rect)>,
    pub bounce: Option<(Icon, Instant)>,
    pub animating: bool,
    pub tick: Instant,
    pub draw_area: Rect,
    pub order: Vec<App>,
}
impl State {
    pub fn new(pref: Prefs, time: Now, demo: bool) -> Self {
        let now = Instant::now();
        let full = pref.open_fullscreen;
        let work = Work {
            day: time.day,
            today: time.day,
            thick: 4.,
            timer_length: Duration::from_secs(300),
            time_str: "5".into(),
            ..Default::default()
        };
        let programs = pref.dock.iter().filter_map(Link::direct_pin).collect();
        Self {
            pref,
            screen: r(0., 0., 1610., 1046.),
            dpi: 1.,
            scale: 1.,
            demo,
            shell: false,
            displays: Vec::new(),
            auto_start: false,
            competing_bars: false,
            wall_pending: false,
            wall_meta: None,
            paused_automatically: false,
            catalog: Default::default(),
            input: Default::default(),
            front_name: String::new(),
            request_focus: None,
            external: None,
            display_size: Rect::default(),
            full,
            dirty: None,
            time,
            status: Default::default(),
            track: Default::default(),
            system: Default::default(),
            wins: vec![],
            leaving: None,
            on_desktop: true,
            layout: Default::default(),
            plugins: Default::default(),
            addons: Default::default(),
            material: None,
            surface_origin: pt(0., 0.),
            brightness: Default::default(),
            nav: None,
            panel: Panel::Closed,
            anchor: Rect::default(),
            menu_target: Icon::Empty,
            menu_folder: None,
            panel_since: now,
            pointer: pt(-200., -200.),
            hover: Act::None,
            pressed: None,
            last_click: None,
            hits: vec![],
            areas: vec![],
            scroll: HashMap::new(),
            effects: vec![],
            settings: Default::default(),
            search: Default::default(),
            work,
            programs,
            tasks: vec![],
            folders: vec![],
            quick: Default::default(),
            finder: Folder::default(),
            browser: Default::default(),
            desktop: Folder::default(),
            downloads: Folder::default(),
            library: Folder::default(),
            loaded: false,
            requests: HashSet::new(),
            thumbnail_sweep: None,
            toast: None,
            restore: None,
            blink: now,
            dock_amount: 0.,
            dock_visible: 1.,
            dock_hover: 0.,
            dock_area: Rect::default(),
            dock_items: vec![],
            bounce: None,
            animating: false,
            tick: now,
            draw_area: Rect::default(),
            order: vec![],
        }
    }
    pub fn mission_grid(&self) -> (Rect, usize, f32) {
        let area = self
            .screen
            .sub(38., 84., self.screen.w - 76., self.screen.h - 130.);
        let n = self.wins.len() + self.tasks.len();
        let cols = (n as f32).sqrt().ceil().clamp(1., 4.) as usize;
        (
            area,
            cols,
            (area.h / n.div_ceil(cols).max(1) as f32).clamp(174., 345.),
        )
    }
    pub fn en(&self) -> bool {
        self.pref.english
    }
    pub fn t<'a>(&self, ru: &'a str, eng: &'a str) -> &'a str {
        tr(self.en(), ru, eng)
    }
    pub fn watch_music(&self) -> bool {
        self.pref.music_widget
            || self.addons.island_on()
            || self.panel == Panel::Center
            || self.win(Music).is_some_and(|w| !w.minimized)
            || self.settings.page == Page::Widgets
                && self.win(Settings).is_some_and(|w| !w.minimized)
    }
    pub fn dark(&self) -> bool {
        self.pref.theme == 1 || self.pref.theme == 2 && self.status.dark
    }
    pub fn accent(&self) -> Color {
        rgb(ACCENTS[self.pref.accent])
    }
    pub fn open_in_files_label(&self) -> &'static str {
        if self.windows_folders() {
            self.t("Открыть в Проводнике", "Open in File Explorer")
        } else {
            self.t("Открыть в Finder", "Open in Finder")
        }
    }
    pub fn windows_folders(&self) -> bool {
        cfg!(windows) && self.shell && !self.pref.route_folders
    }
    pub fn title(&self, i: Icon) -> &str {
        match i {
            Icon::Local(Finder) if self.windows_folders() => self.t("Проводник", "File Explorer"),
            Icon::Local(a) => a.title(self.en()),
            Icon::Link(j) => self.programs.get(j).map(|l| l.name.as_str()).unwrap_or(""),
            Icon::Task(h) => self
                .tasks
                .iter()
                .find(|t| t.hwnd == h)
                .map(|t| t.title.as_str())
                .unwrap_or(""),
            _ => "",
        }
    }
    pub fn offset(&self, zone: Scroll) -> f32 {
        match zone {
            Scroll::Finder => self.finder.scroll,
            Scroll::Library => self.library.scroll,
            Scroll::NoteText => self.work.editor.scroll,
            _ => *self.scroll.get(&zone).unwrap_or(&0.),
        }
    }
    pub fn set_offset(&mut self, zone: Scroll, d: f32) {
        match zone {
            Scroll::Finder => self.finder.scroll = d,
            Scroll::Library => self.library.scroll = d,
            Scroll::NoteText => self.work.editor.scroll = d,
            _ => {
                self.scroll.insert(zone, d);
            }
        }
    }
    pub fn active(&self) -> Option<App> {
        if self.on_desktop {
            None
        } else {
            self.wins.iter().rev().find(|w| !w.minimized).map(|w| w.app)
        }
    }
    pub fn win(&self, a: App) -> Option<&Window> {
        self.wins.iter().find(|w| w.app == a)
    }
    pub fn window_mut(&mut self, a: App) -> Option<&mut Window> {
        self.wins.iter_mut().find(|w| w.app == a)
    }
    pub fn hit(&self, p: Point) -> Hit {
        self.hits
            .iter()
            .rev()
            .find(|h| {
                if matches!(h.act, Act::Slide(_)) && h.owner == Some(Settings) {
                    h.rect.pad(-9., 0.).contains(p)
                } else {
                    h.rect.contains(p)
                }
            })
            .copied()
            .unwrap_or_default()
    }
    pub fn mark(&mut self) {
        self.dirty = Some(Instant::now());
    }
    pub fn notify(&mut self, text: impl Into<String>, app: Option<App>) {
        if self.pref.focus && app.is_some() {
            return;
        }
        self.restore = None;
        self.toast = Some(Toast {
            text: text.into(),
            app,
            until: Instant::now() + Duration::from_secs(4),
        });
    }
    pub fn open(&mut self, url: impl Into<String>) {
        self.effects.push(Effect::Launch(url.into()));
    }
    pub fn task_link(&self, h: isize) -> Option<usize> {
        let task = self.tasks.iter().find(|t| t.hwnd == h)?;
        self.programs
            .iter()
            .position(|l| l.local_app().is_none() && matches_task(l, task))
    }
    pub fn pin_of(&self, icon: Icon) -> Option<Pin> {
        match icon {
            Icon::Local(a) => Some(Pin::Local(a)),
            Icon::Link(i) => self.programs.get(i).map(|l| Pin::Windows(l.key.clone())),
            Icon::Task(h) => self
                .task_link(h)
                .map(|i| Pin::Windows(self.programs[i].key.clone())),
            _ => None,
        }
    }
    pub fn pinned(&self, icon: Icon) -> bool {
        self.pin_of(icon)
            .is_some_and(|p| self.pref.dock.contains(&p))
    }
    pub fn icon_for(&self, p: &Pin) -> Option<Icon> {
        match p {
            Pin::Local(a) => Some(Icon::Local(*a)),
            Pin::Windows(k) => self
                .programs
                .iter()
                .position(|l| &l.key == k)
                .map(Icon::Link),
        }
    }
    pub fn running(&self, icon: Icon) -> bool {
        match icon {
            Icon::Local(Finder) if self.windows_folders() => self.tasks.iter().any(explorer_task),
            Icon::Local(a) => a == Finder || self.wins.iter().any(|w| w.app == a),
            Icon::Link(i) => self
                .programs
                .get(i)
                .is_some_and(|l| self.tasks.iter().any(|t| matches_task(l, t))),
            Icon::Task(_) => true,
            _ => false,
        }
    }
    pub fn dock(&self) -> Vec<Icon> {
        let mut v: Vec<_> = self
            .pref
            .dock
            .iter()
            .filter_map(|p| self.icon_for(p))
            .collect();
        for w in &self.wins {
            if !v.contains(&Icon::Local(w.app)) {
                v.push(Icon::Local(w.app))
            }
        }
        if self.pref.recent && !self.demo {
            for t in self.tasks.iter().take(if self.shell { 48 } else { 6 }) {
                if !v.iter().any(|i| match i {
                    Icon::Local(Finder) if self.windows_folders() => explorer_task(t),
                    Icon::Link(j) => matches_task(&self.programs[*j], t),
                    Icon::Task(h) => self
                        .tasks
                        .iter()
                        .find(|k| k.hwnd == *h)
                        .is_some_and(|k| same_program(k, t)),
                    _ => false,
                }) {
                    if self.shell
                        && let Some(i) = self
                            .programs
                            .iter()
                            .position(|p| p.local_app().is_none() && matches_task(p, t))
                    {
                        v.push(Icon::Link(i));
                    } else {
                        v.push(Icon::Task(t.hwnd));
                    }
                }
            }
        }
        if self.pref.style.downloads {
            v.push(Icon::Local(Downloads));
        }
        if self.pref.style.trash {
            v.push(Icon::Local(Trash));
        }
        v
    }
    pub fn work_area(&self) -> Rect {
        let screen = if self.shell && self.display_size.w > 0. {
            self.display_size
        } else {
            self.screen
        };
        self.work_area_for(screen.w, screen.h)
    }
    pub fn work_area_for(&self, w: f32, h: f32) -> Rect {
        let space = if self.pref.hide {
            6.
        } else if self.shell {
            let span = if self.pref.side == 0 { w } else { h - 44. };
            (self.dock_icon_size(span, self.dock_items.len() as f32) * (1.715 + 1. / 42.)).max(58.)
                + 12.
        } else {
            self.dock_area.h.min(self.dock_area.w).max(58.) + 12.
        };
        let space = if self.pref.hide {
            space
        } else {
            space + self.pref.style.margin - 5.
        };
        match self.pref.side {
            1 => r(space, 38., w - space - 6., h - 44.),
            2 => r(6., 38., w - space - 6., h - 44.),
            _ => r(6., 38., w - 12., h - 38. - space),
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        let cap = (w as f32 / 812.).min(h as f32 / 612.).max(0.45);
        self.scale = (self.dpi * self.pref.scale).min(cap);
        let old = self.screen;
        self.screen = r(0., 0., w as f32 / self.scale, h as f32 / self.scale);
        if self.shell {
            return;
        }
        let bounds = self.work_area();
        for win in &mut self.wins {
            if win.previous.is_some() {
                win.b = placed_bounds(bounds, win.app, win.tile);
                continue;
            }
            let mut b = win.b;
            b.x = b.cx() * self.screen.w / old.w - b.w / 2.;
            b.y = b.cy() * self.screen.h / old.h - b.h / 2.;
            win.b = b.keep_in(bounds);
        }
    }
    pub fn folder_label(&self, i: usize) -> String {
        if i < 7 {
            return (if self.en() {
                [
                    "Home",
                    "Desktop",
                    "Documents",
                    "Downloads",
                    "Pictures",
                    "Music",
                    "Movies",
                ]
            } else {
                [
                    "Домой",
                    "Рабочий стол",
                    "Документы",
                    "Загрузки",
                    "Изображения",
                    "Музыка",
                    "Фильмы",
                ]
            })[i]
                .into();
        }
        self.folder_at(i)
            .map(|p| {
                p.file_name()
                    .unwrap_or(p.as_os_str())
                    .to_string_lossy()
                    .to_string()
            })
            .unwrap_or_default()
    }
    pub fn sync_folders(&self) -> bool {
        cfg!(windows) && self.shell && self.pref.sync_quick_access
    }
    #[cfg(windows)]
    pub fn update_folders(&mut self, paths: Vec<PathBuf>) {
        let mut extra = Vec::new();
        let mut seen = HashSet::new();
        for p in self.folders.iter().chain(&self.pref.pinned_dirs) {
            seen.insert(p.to_string_lossy().to_lowercase());
        }
        for (i, p) in paths.iter().enumerate() {
            if p.is_absolute() && seen.insert(p.to_string_lossy().to_lowercase()) {
                extra.push(i);
            }
        }
        self.quick.paths = paths;
        self.quick.extra = extra;
    }
    pub fn folder_pinned(&self, path: &std::path::Path) -> bool {
        self.pref.pinned_dirs.iter().any(|p| same_folder(p, path))
            || self.sync_folders() && self.quick.paths.iter().any(|p| same_folder(p, path))
    }
    pub fn folder_count(&self) -> usize {
        self.folders.len()
            + self.pref.pinned_dirs.len()
            + if self.sync_folders() {
                self.quick.extra.len()
            } else {
                0
            }
    }
    pub fn folder_at(&self, i: usize) -> Option<&PathBuf> {
        if let Some(p) = self.folders.get(i) {
            return Some(p);
        }
        let i = i - self.folders.len();
        if let Some(p) = self.pref.pinned_dirs.get(i) {
            return Some(p);
        }
        if !self.sync_folders() {
            return None;
        }
        self.quick
            .paths
            .get(*self.quick.extra.get(i - self.pref.pinned_dirs.len())?)
    }
    pub fn text(&self, f: Field) -> &str {
        match f {
            Field::Query => &self.search.text,
            Field::City => &self.addons.city,
            Field::Prefs => &self.settings.filter,
            Field::Finder => &self.finder.filter,
            Field::Library => &self.library.filter,
            Field::Address => &self.work.addr,
            Field::Web => &self.work.web,
            Field::Note => self
                .pref
                .notes
                .get(self.work.note)
                .map(|n| n.text.as_str())
                .unwrap_or(""),
            Field::NoteFilter => &self.work.note_filter,
            Field::Todo => &self.work.todo,
            Field::ContactName => self
                .pref
                .contacts
                .get(self.work.contact)
                .map(|c| c.name.as_str())
                .unwrap_or(""),
            Field::ContactInfo => self
                .pref
                .contacts
                .get(self.work.contact)
                .map(|c| c.detail.as_str())
                .unwrap_or(""),
            Field::NewFolder => &self.work.folder_name,
            Field::Timer => &self.work.time_str,
        }
    }
    pub fn focus_field(&mut self, f: Field, all: bool) {
        let txt = self.text(f).to_owned();
        self.work.editor.focus(f, &txt, all);
        self.blink = Instant::now();
    }
    pub fn set_catalog(&mut self, mut links: Vec<Link>) {
        self.search.grid.get_mut().take();
        // A portable app may be absent from the launcher catalog. Prefer a
        // real shortcut if Explorer just created one for the same executable.
        let mut adopted = false;
        for pin in &mut self.pref.dock {
            let Some(direct) = Link::direct_pin(pin) else {
                continue;
            };
            if let Some(link) = links
                .iter()
                .filter(|l| {
                    l.key == direct.key
                        || same_executable(&l.executable, &direct.executable)
                        || same_executable(&l.target, &direct.executable)
                })
                .min_by_key(|l| l.pin_rank.is_none())
            {
                if direct.key != link.key {
                    *pin = Pin::Windows(link.key.clone());
                    adopted = true;
                }
            } else {
                links.push(direct);
            }
        }
        if adopted {
            let mut seen = HashSet::new();
            self.pref.dock.retain(|p| seen.insert(p.clone()));
            self.mark();
        }
        self.programs = links;
        self.loaded = true;
        if self.shell && self.pref.sync_pins {
            self.import_pins(false);
        }
    }
    pub fn apps(&self) -> Vec<Icon> {
        if !matches!(self.panel, Panel::Launchpad | Panel::Menu(Menu::Launcher)) {
            return self.collect_apps();
        }
        let search = &self.search;
        if let Some(cached) = search.grid.borrow().as_ref()
            && cached.query == search.text
            && cached.category == search.category
            && cached.english == self.en()
            && cached.shell == self.shell
            && cached.count == self.programs.len()
            && cached.dock == self.pref.dock
        {
            return cached.icons.clone();
        }
        let icons = self.collect_apps();
        search.grid.replace(Some(GridCache {
            query: search.text.clone(),
            category: search.category,
            english: self.en(),
            shell: self.shell,
            count: self.programs.len(),
            dock: self.pref.dock.clone(),
            icons: icons.clone(),
        }));
        icons
    }
    fn collect_apps(&self) -> Vec<Icon> {
        let q = self.search.text.trim().to_lowercase();
        let cat = self.search.category;
        let mut icons = Vec::new();
        if !matches!(self.panel, Panel::Bind(_)) && cat != 2 {
            for a in APPS {
                if self.shell
                    && matches!(
                        a,
                        Messages
                            | Mail
                            | Maps
                            | Camera
                            | Phone
                            | Games
                            | Pages
                            | Sheets
                            | Slides
                            | Devices
                            | Store
                    )
                    && !self.pinned(Icon::Local(a))
                {
                    continue;
                }
                if matches!(a, Apps | Downloads | Trash | Preview) {
                    continue;
                }
                if cat == 3 && !self.pinned(Icon::Local(a)) {
                    continue;
                }
                if q.is_empty()
                    || a.title(true).to_lowercase().contains(&q)
                    || a.title(false).to_lowercase().contains(&q)
                    || a.keywords().contains(&q)
                {
                    icons.push(Icon::Local(a))
                }
            }
        }
        if cat != 1 {
            for (i, l) in self.programs.iter().enumerate() {
                if self.shell
                    && let Some(a) = l.local_app()
                {
                    if (q.is_empty() || l.search.contains(&q))
                        && !icons.contains(&Icon::Local(a))
                        && !matches!(self.panel, Panel::Bind(_))
                    {
                        icons.push(Icon::Local(a));
                    }
                    continue;
                }
                if cat == 3 && !self.pinned(Icon::Link(i)) {
                    continue;
                }
                if q.is_empty() || l.search.contains(&q) {
                    icons.push(Icon::Link(i));
                }
            }
        }
        if !q.is_empty() {
            icons.sort_by_key(|i| !self.title(*i).to_lowercase().starts_with(&q));
        } else if self.shell && matches!(cat, 0 | 3) {
            let pinned = self
                .pref
                .dock
                .iter()
                .filter_map(|p| self.icon_for(p))
                .collect::<Vec<_>>();
            icons.sort_by_key(|icon| {
                pinned
                    .iter()
                    .position(|p| *p == *icon)
                    .unwrap_or(usize::MAX)
            });
        }
        icons
    }
    pub fn results(&self) -> Vec<Match> {
        let q = self.search.text.trim().to_lowercase();
        if q.is_empty() {
            return [Finder, Settings, Notes, Calculator, Calendar, Clock]
                .into_iter()
                .map(|a| Match::Launch(Icon::Local(a)))
                .collect();
        }
        let mut v = vec![];
        if q.chars().any(|c| "+-*/%×÷".contains(c))
            && let Some(ans) = calculate(&q)
        {
            v.push(Match::Math(number(ans)));
        }
        v.extend(self.apps().into_iter().take(5).map(Match::Launch));
        for pg in PAGES {
            if pg.info(true).0.to_lowercase().contains(&q)
                || pg.info(false).0.to_lowercase().contains(&q)
            {
                v.push(Match::Prefs(pg))
            }
        }
        for i in 0..self.folder_count() {
            if self.folder_label(i).to_lowercase().contains(&q) {
                v.push(Match::Folder(i))
            }
        }
        v.extend(
            self.tasks
                .iter()
                .filter(|t| t.title.to_lowercase().contains(&q))
                .take(2)
                .map(|t| Match::Launch(Icon::Task(t.hwnd))),
        );
        v.extend(
            self.finder
                .entries
                .iter()
                .enumerate()
                .filter(|(_, f)| f.lower.contains(&q))
                .take(3)
                .map(|(i, _)| Match::File(i)),
        );
        v.extend(
            self.pref
                .notes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.text.to_lowercase().contains(&q))
                .take(2)
                .map(|(i, _)| Match::Note(i)),
        );
        v.truncate(7);
        v.push(Match::Web);
        v
    }
}
fn same_executable(a: &str, b: &str) -> bool {
    !a.is_empty() && (a == b || (cfg!(windows) && a.eq_ignore_ascii_case(b)))
}
pub fn explorer_task(task: &Task) -> bool {
    std::path::Path::new(&task.file)
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
}
pub fn same_program(a: &Task, b: &Task) -> bool {
    a.hwnd == b.hwnd
        || a.pid != 0 && a.pid == b.pid
        || !a.app_id.is_empty() && a.app_id == b.app_id
        || same_executable(&a.file, &b.file)
}
pub fn matches_task(l: &Link, t: &Task) -> bool {
    if l.direct() {
        return same_executable(&l.executable, &t.file);
    }
    #[cfg(target_os = "linux")]
    if !t.app_id.is_empty() {
        let name = t.app_id.to_lowercase();
        let id = name.trim_end_matches(".desktop");
        let key = l.key.trim_end_matches(".desktop");
        if !id.is_empty()
            && (key == id
                || key.rsplit('.').next() == Some(id)
                || l.id.as_ref().is_some_and(|v| v.0 == id)
                || l.name.eq_ignore_ascii_case(id))
        {
            return true;
        }
    }
    if !t.app_id.is_empty() && l.key == t.app_id {
        return true;
    }
    let s = std::path::Path::new(&t.file)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    !s.is_empty()
        && (l.executable.eq_ignore_ascii_case(&t.file)
            || l.name.to_lowercase() == s
            || l.key.ends_with(&(s.clone() + ".exe"))
            || s.len() >= 5 && l.name.to_lowercase().contains(&s))
}

/// Bounds for a zoomed or tiled window. Tiling preserves a usable minimum
/// width even when two large windows cannot fit side by side.
pub fn placed_bounds(bounds: Rect, a: App, tile: Option<bool>) -> Rect {
    if let Some(left) = tile {
        let width = (bounds.w / 2. - 3.).max(a.minimum().0).min(bounds.w);
        r(
            if left { bounds.x } else { bounds.end() - width },
            bounds.y,
            width,
            bounds.h,
        )
    } else {
        bounds
    }
}

impl Link {
    pub fn direct(&self) -> bool {
        self.id.is_none()
            && self.executable == self.target
            && self.target == self.key
            && std::path::Path::new(&self.key).is_absolute()
    }
    fn direct_pin(pin: &Pin) -> Option<Self> {
        let Pin::Windows(path) = pin else { return None };
        Self::from_executable(path)
    }
    pub fn from_executable(path: &str) -> Option<Self> {
        let file = std::path::Path::new(path);
        if !file.is_absolute() || path.contains('\0') {
            return None;
        }
        #[cfg(windows)]
        if !file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return None;
        }
        let name = file.file_stem()?.to_str()?.to_owned();
        if name.is_empty() {
            return None;
        }
        Some(Self {
            key: path.into(),
            executable: path.into(),
            target: path.into(),
            search: format!("{} {}", name.to_lowercase(), path.to_lowercase()),
            name,
            id: None,
            pin_rank: None,
        })
    }
    pub fn local_app(&self) -> Option<App> {
        let exe = std::path::Path::new(&self.executable)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        #[cfg(target_os = "linux")]
        match self.key.as_str() {
            "nemo.desktop"
            | "thunar.desktop"
            | "org.kde.dolphin.desktop"
            | "org.gnome.nautilus.desktop"
            | "caja.desktop"
            | "pcmanfm.desktop" => return Some(Finder),
            "cinnamon-settings.desktop"
            | "systemsettings.desktop"
            | "org.gnome.settings.desktop"
            | "xfce-settings-manager.desktop"
            | "matecc.desktop" => return Some(Settings),
            _ => (),
        }
        if self.key == "microsoft.windows.explorer"
            || self.name.eq_ignore_ascii_case("File Explorer")
            || self.name == "Проводник"
            || exe.eq_ignore_ascii_case("explorer.exe")
        {
            Some(Finder)
        } else if self.key.contains("immersivecontrolpanel")
            || exe.eq_ignore_ascii_case("SystemSettings.exe")
        {
            Some(Settings)
        } else {
            None
        }
    }
}
impl State {
    #[cfg(windows)]
    pub fn pins_reply(&mut self, reply: crate::platform::pins::Answer) -> bool {
        use crate::platform::pins::Answer;
        match reply {
            Answer::Taskbar(true) => {
                self.effects.push(Effect::Job(Job::ReloadPrograms));
                false
            }
            Answer::Taskbar(false) => {
                self.notify(
                    self.t(
                        "Dock обновлён. Windows не подтвердила изменение закрепления.",
                        "Dock updated. Windows did not confirm the pin change.",
                    ),
                    None,
                );
                true
            }
            Answer::Folders(result) => {
                self.quick.reading = false;
                if let Some(paths) = result
                    && paths != self.quick.paths
                {
                    self.update_folders(paths);
                    return self.sync_folders()
                        && (self.win(Finder).is_some() || self.panel == Panel::Spotlight);
                }
                false
            }
            Answer::Folder { path, pin, ok } => {
                if ok {
                    let mut paths = std::mem::take(&mut self.quick.paths);
                    paths.retain(|p| !same_folder(p, &path));
                    if pin {
                        paths.push(path);
                    } else {
                        self.pref.pinned_dirs.retain(|p| !same_folder(p, &path));
                        self.mark();
                    }
                    self.update_folders(paths);
                } else {
                    self.notify(
                        self.t(
                            "Проводник не смог изменить быстрый доступ.",
                            "Explorer could not update Quick access.",
                        ),
                        None,
                    );
                }
                true
            }
        }
    }
    pub fn import_pins(&mut self, force: bool) {
        let mut windows: Vec<_> = self
            .programs
            .iter()
            .filter_map(|l| l.pin_rank.map(|i| (i, l)))
            .collect();
        windows.sort_by_key(|(i, _)| *i);
        let keys: Vec<_> = windows
            .into_iter()
            .filter(|(_, l)| l.local_app().is_none())
            .map(|(_, l)| l.key.clone())
            .take(56)
            .collect();
        if !force && keys == self.pref.last_windows_pins {
            return;
        }
        let prev = &self.pref.last_windows_pins;
        let mut pins = if force {
            // Explicit "Restore Windows order" also removes the demonstration
            // apps of a standalone workspace.
            let mut fresh = vec![Pin::Local(Finder), Pin::Local(Apps)];
            fresh.extend(keys.iter().cloned().map(Pin::Windows));
            fresh.push(Pin::Local(Settings));
            fresh
        } else {
            // An incoming change can remove only pins previously imported from
            // Explorer. Do not flush Luma-only icons or a custom Dock order.
            let mut pins = self.pref.dock.clone();
            let ordered = pins
                .iter()
                .filter_map(|p| match p {
                    Pin::Windows(k) if prev.contains(k) => Some(k),
                    _ => None,
                })
                .eq(prev.iter());
            pins.retain(|p| !matches!(p,Pin::Windows(k) if prev.contains(k) && !keys.contains(k)));
            for k in &keys {
                let p = Pin::Windows(k.clone());
                if !prev.contains(k) && !pins.contains(&p) && pins.len() < 64 {
                    let at = pins
                        .iter()
                        .position(|p| *p == Pin::Local(Settings))
                        .unwrap_or(pins.len());
                    pins.insert(at, p);
                }
            }
            if ordered && !prev.is_empty() {
                let present = |k: &&String| pins.contains(&Pin::Windows((*k).clone()));
                let wanted = keys.iter().filter(present).cloned().collect::<Vec<_>>();
                let slots = pins
                    .iter_mut()
                    .filter(|p| matches!(p,Pin::Windows(k) if keys.contains(k)));
                for (slot, k) in slots.zip(wanted) {
                    *slot = Pin::Windows(k);
                }
            }
            pins
        };
        let mut seen = HashSet::new();
        pins.retain(|p| seen.insert(p.clone()));
        self.pref.last_windows_pins = keys;
        self.pref.dock = pins;
        self.mark();
    }
}
