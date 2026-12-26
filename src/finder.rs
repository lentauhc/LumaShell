//! Finder tabs share a single visible folder. Inactive folders retain their
//! own histories and selection. Every scan uses a monotonic request ID.
use crate::{data::*, fileops::*, files::*, geom::*, model::*, tools::Editor};
use std::path::PathBuf;

/// Interpret an address as a local path, never as a shell command. Keep
/// the final component intact so Navigator history follows directory links.
#[cfg(target_os = "linux")]
pub(crate) fn resolve_location(base: &std::path::Path, input: &str) -> Option<PathBuf> {
    let input = input.trim();
    let input = input
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(input);
    if input.is_empty() || input.contains('\0') {
        return None;
    }
    let path = if input.contains("://") {
        let (path, host) = glib::filename_from_uri(input).ok()?;
        if host.is_some_and(|h| !h.is_empty() && !h.eq_ignore_ascii_case("localhost")) {
            return None;
        }
        path
    } else if let Ok(sub) = std::path::Path::new(input).strip_prefix("~") {
        glib::home_dir().join(sub)
    } else {
        base.join(input)
    };
    if !path.is_absolute() {
        return None;
    }
    // Resolve '..' with filesystem semantics, including links. Preserve
    // non-existent absolute paths for Finder's normal error and Back UI.
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Some(path.canonicalize().unwrap_or(path));
    }
    Some(path.components().collect())
}

#[derive(Default)]
pub struct BrowserState {
    pub tabs: Vec<Folder>,
    pub active: usize,
    pub ticket: u64,
    pub rename: Option<PathBuf>,
    pub recycle: Vec<PathBuf>,
    pub modifiers: (bool, bool),
    pub dragging: bool,
}
impl State {
    pub fn tab(&self, i: usize) -> Option<&Folder> {
        if self.browser.active == i {
            Some(&self.finder)
        } else {
            self.browser.tabs.get(i)
        }
    }
    pub fn tab_count(&self) -> usize {
        self.browser.tabs.len().max(1)
    }
    pub fn file_source(&self) -> &Folder {
        if self.on_desktop {
            &self.desktop
        } else {
            &self.finder
        }
    }
    pub fn file_source_mut(&mut self) -> &mut Folder {
        if self.on_desktop {
            &mut self.desktop
        } else {
            &mut self.finder
        }
    }
    pub fn refresh_files(&mut self) {
        if self.win(Finder).is_some() {
            self.reread(Finder);
        }
        if self.pref.show_desktop {
            self.reread(Apps);
        }
        if self.panel == Panel::Downloads {
            self.reread(Downloads);
        }
    }
    pub fn reread(&mut self, a: App) {
        self.browser.ticket = self.browser.ticket.wrapping_add(1);
        let ticket = self.browser.ticket;
        let f = self.folder_for(a);
        if f.path.as_os_str().is_empty() {
            return;
        }
        f.ticket = ticket;
        let path = f.path.clone();
        self.effects.push(Effect::Job(Job::Read(
            a,
            ticket,
            path,
            self.pref.hidden_files,
        )));
    }
    fn sync_tab(&mut self) {
        self.work.addr = self.finder.path.to_string_lossy().into_owned();
        self.work.editor = Editor::default();
        self.open_win(Finder);
        if !self.finder.loading {
            self.reread(Finder);
        }
    }
    pub fn new_tab(&mut self, path: PathBuf) {
        if path.as_os_str().is_empty() {
            return;
        }
        if self.browser.tabs.len() >= 24 {
            self.notify(
                self.t("Открыто 24 вкладки", "24 tabs are open"),
                Some(Finder),
            );
            return;
        }
        if !self.finder.path.as_os_str().is_empty() {
            if self.browser.tabs.is_empty() {
                self.browser.tabs.push(Folder::default());
            }
            self.browser.tabs[self.browser.active] = std::mem::take(&mut self.finder);
            self.browser.active = self.browser.tabs.len();
            self.browser.tabs.push(Folder::default());
        }
        self.open_win(Finder);
        self.read(Finder, path, false);
        self.work.editor = Editor::default();
    }
    pub fn route_folder(&mut self, path: PathBuf) {
        if let Some(index) =
            (0..self.tab_count()).find(|i| self.tab(*i).is_some_and(|t| t.path == path))
        {
            self.finder_cmd(FilesCmd::SwitchTab(index));
            self.open_win(Finder);
        } else if self.win(Finder).is_none() || self.finder.path.as_os_str().is_empty() {
            self.open_win(Finder);
            self.read(Finder, path, true);
        } else {
            self.new_tab(path);
        }
    }
    pub fn finder_cmd(&mut self, cmd: FilesCmd) {
        use FilesCmd as F;
        match cmd {
            F::AddTab => {
                let path = if self.finder.path.as_os_str().is_empty() {
                    self.folders.first().cloned().unwrap_or_default()
                } else {
                    self.finder.path.clone()
                };
                self.new_tab(path);
            }
            F::OpenTab => {
                if let Some(f) = self.file_source().picked()
                    && f.kind == Kind::Dir
                {
                    self.new_tab(f.path.clone());
                }
            }
            F::SwitchTab(i) => {
                if i == self.browser.active || i >= self.browser.tabs.len() {
                    return;
                }
                self.browser.tabs[self.browser.active] = std::mem::take(&mut self.finder);
                self.finder = std::mem::take(&mut self.browser.tabs[i]);
                self.browser.active = i;
                self.sync_tab();
            }
            F::CloseTab(i) => {
                let count = self.tab_count();
                if i >= count {
                    return;
                }
                if count == 1 {
                    self.dispatch(Act::Close(Finder), Rect::default());
                    return;
                }
                self.browser.tabs.remove(i);
                if i == self.browser.active {
                    self.browser.active = i.min(count - 2);
                    self.finder = std::mem::take(&mut self.browser.tabs[self.browser.active]);
                    self.sync_tab();
                } else if i < self.browser.active {
                    self.browser.active -= 1;
                }
            }
            F::NextTab(reverse) => {
                let n = self.tab_count();
                self.finder_cmd(F::SwitchTab(
                    (self.browser.active + if reverse { n - 1 } else { 1 }) % n,
                ));
            }
            F::SelectAll => {
                let f = self.file_source_mut();
                f.selected_set = f.visible().into_iter().collect();
                f.selected = f.selected_set.first().copied();
                f.anchor = f.selected;
            }
            F::ClearSelection => {
                self.file_source_mut().deselect();
                self.work.editor = Editor::default();
            }
            F::Rename => {
                let Some(f) = self.file_source().picked().cloned() else {
                    return;
                };
                self.browser.rename = Some(f.path);
                self.work.folder_name = f.name;
                self.show_panel(Panel::FolderName, Rect::default());
                self.focus_field(crate::tools::Field::NewFolder, true);
                if f.kind != Kind::Dir
                    && let Some((stem, _)) = self.work.folder_name.rsplit_once('.')
                    && !stem.is_empty()
                {
                    self.work.editor.caret = stem.len();
                    self.work.editor.anchor = 0;
                }
            }
            F::Recycle => {
                self.browser.recycle = self.file_source().selected_paths();
                if !self.browser.recycle.is_empty() {
                    self.show_panel(Panel::ConfirmRecycle, Rect::default());
                }
            }
            F::RecycleNow => {
                if self.panel != Panel::ConfirmRecycle || self.browser.recycle.is_empty() {
                    return;
                }
                let files = std::mem::take(&mut self.browser.recycle);
                self.dismiss();
                self.effects
                    .push(Effect::FileOp(Request::Transfer(Transfer {
                        action: Operation::Recycle,
                        files,
                    })));
            }
            F::CopyFiles | F::CutFiles => {
                let paths = self.file_source().selected_paths();
                if !paths.is_empty() {
                    self.effects.push(Effect::FileOp(Request::Clipboard(
                        paths,
                        cmd == F::CutFiles,
                    )));
                }
            }
            F::PasteFiles => {
                let dest = self.file_source().path.clone();
                if dest.is_absolute() {
                    self.effects.push(Effect::FileOp(Request::Paste(dest)));
                }
            }
            F::Properties | F::OpenWith => {
                let f = self.file_source();
                let path = f.picked().map(|f| &f.path).unwrap_or(&f.path).clone();
                self.effects.push(Effect::FileOp(if cmd == F::Properties {
                    Request::Properties(path)
                } else {
                    Request::OpenWith(path)
                }));
            }
            _ => (),
        }
    }
    pub fn drag_selection(&mut self, idx: usize, desktop: bool) {
        self.on_desktop = desktop;
        let f = self.file_source_mut();
        if !f.selected_at(idx) {
            f.select(idx, false, false);
        }
        let paths = f.selected_paths();
        if !paths.is_empty() {
            self.pressed = None;
            self.browser.dragging = true;
            self.effects.push(Effect::FileOp(Request::Drag(paths)));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_locations_and_names() {
        let base = std::path::Path::new("/tmp");
        assert_eq!(resolve_location(base, "~"), Some(glib::home_dir()));
        assert_eq!(resolve_location(base, "../tmp"), Some(base.to_path_buf()));
        assert_eq!(
            resolve_location(base, "sub dir"),
            Some(base.join("sub dir"))
        );
        assert_eq!(
            resolve_location(base, "file:///tmp/a%20b"),
            Some(base.join("a b"))
        );
        assert!(resolve_location(base, "file://other/tmp").is_none());
        assert!(resolve_location(base, "https://example.org/").is_none());
        assert!(crate::actions::valid_folder("CON: draft?"));
        assert!(crate::actions::valid_folder(".hidden"));
        for bad in ["", "   ", "..", ".", "a/b", "/tmp", "one\0two"] {
            assert!(!crate::actions::valid_folder(bad));
        }
        assert!(!crate::actions::valid_folder(&"Я".repeat(128)));
    }
    #[test]
    fn choose_multiple_visible_files() {
        let mut f = Folder::default();
        for i in 0..8 {
            f.entries
                .push(File::new(PathBuf::from(format!("Doc{i}")), false, i, 0));
        }
        f.select(1, false, false);
        f.select(5, false, true);
        assert_eq!(f.selected_paths().len(), 5);
        f.select(3, true, false);
        assert_eq!(f.selected_paths().len(), 4);
        f.select(3, true, false);
        assert_eq!(f.selected_paths().len(), 5);
        f.select(0, false, false);
        f.select(0, true, false);
        assert!(f.selected_paths().is_empty());
        f.sorted();
        assert!(!f.selected_at(1));
    }
    #[test]
    fn tab_scan_tokens_do_not_leak_between_tabs() {
        let mut s = State::new(Prefs::default(), crate::platform::now(), false);
        s.shell = true;
        let first = PathBuf::from(r"C:\A");
        let second = PathBuf::from(r"C:\B");
        s.new_tab(first.clone());
        let t1 = s.finder.ticket;
        s.new_tab(second.clone());
        let t2 = s.finder.ticket;
        assert_ne!(t1, t2);
        s.read_reply(
            Finder,
            t1,
            Some(vec![File::new(first.join("file"), false, 12, 0)]),
        );
        assert!(s.finder.entries.is_empty());
        s.finder_cmd(FilesCmd::NextTab(true));
        assert_eq!(s.finder.path, first);
        assert_eq!(s.finder.entries.len(), 1);
        s.finder_cmd(FilesCmd::CloseTab(0));
        assert_eq!(s.finder.path, second);
        s.read_reply(Finder, t1, None);
        assert!(s.finder.loading);
    }
}
