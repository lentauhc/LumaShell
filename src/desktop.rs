//! Explorer positions and local overrides live in physical virtual-screen coordinates.
#[cfg(any(test, windows))]
use crate::files::File;
#[cfg(target_os = "linux")]
pub use crate::platform::Bounds as RECT;
#[cfg(windows)]
use crate::platform::take;
use crate::{geom::*, model::State};
#[cfg(windows)]
use std::collections::HashMap;
#[cfg(any(test, windows))]
use std::path::PathBuf;
#[cfg(windows)]
use windows::{
    Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        System::{Com::*, Variant::VARIANT},
        UI::Shell::*,
    },
    core::{Interface, Result},
};

#[cfg(windows)]
pub fn explorer(files: &mut Vec<File>) {
    let view = (|| -> Result<IFolderView2> {
        unsafe {
            let windows: IShellWindows =
                CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let empty = VARIANT::default();
            let dispatch =
                windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
            let browser: IShellBrowser = dispatch
                .cast::<IServiceProvider>()?
                .QueryService(&SID_STopLevelBrowser)?;
            browser.QueryActiveShellView()?.cast()
        }
    })();
    let Ok(view) = view else { return };
    let index: HashMap<_, _> = files
        .iter()
        .enumerate()
        .map(|(i, f)| (f.path.to_string_lossy().to_lowercase(), i))
        .collect();
    unsafe {
        let mut spacing = POINT { x: 76, y: 76 };
        let _ = view.GetSpacing(&mut spacing);
        let mut origin = POINT::default();
        if let Ok(h) = view.cast::<IShellView>().and_then(|v| v.GetWindow()) {
            let _ = ClientToScreen(h, &mut origin);
        }
        for i in 0..view.ItemCount(SVGIO_ALLVIEW).unwrap_or(0) {
            let Ok(pidl) = view.Item(i) else { continue };
            let position = view.GetItemPosition(pidl);
            CoTaskMemFree(Some(pidl.cast()));
            let (Ok(p), Ok(item)) = (position, view.GetItem::<IShellItem>(i)) else {
                continue;
            };
            let slot = [
                origin.x.saturating_add(p.x),
                origin.y.saturating_add(p.y),
                spacing.x.clamp(40, 320),
                spacing.y.clamp(42, 360),
            ];
            if let Ok(path) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                let name = take(path);
                if let Some(&j) = index.get(&name.to_lowercase()) {
                    files[j].explorer = Some(slot);
                }
            } else if let Ok(id) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
                let id = take(id);
                if !id.starts_with("::{") {
                    continue;
                }
                let Ok(label) = item.GetDisplayName(SIGDN_NORMALDISPLAY) else {
                    continue;
                };
                let mut f = File::new(PathBuf::from(id), false, 0, 0);
                f.name = take(label);
                f.lower = f.name.to_lowercase();
                f.explorer = Some(slot);
                files.push(f);
            }
        }
    }
}

#[derive(Default)]
pub struct Layout {
    pub monitors: Vec<RECT>,
    pub display: usize,
    pub slots: Vec<[i32; 4]>,
    pub dragging: Option<(usize, [i32; 2])>,
}
fn inside(r: RECT, [x, y]: [i32; 2]) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
impl State {
    pub fn arrange_desktop(&mut self) {
        let n = self.desktop.entries.len();
        let l = &mut self.layout;
        if n == l.slots.len() {
            return;
        }
        l.dragging = None;
        let main = l.monitors.first().copied().unwrap_or(RECT {
            left: 0,
            top: 0,
            right: (self.screen.w * self.scale) as i32,
            bottom: (self.screen.h * self.scale) as i32,
        });
        let w = (main.right - main.left).max(1);
        let h = (main.bottom - main.top - 100).max(1);
        let mut cell = 84;
        while cell > 1 && (w / cell) as usize * ((h / cell) as usize) < n {
            cell -= 1;
        }
        let rows = (h / cell).max(1);
        let mut used = std::collections::HashSet::new();
        l.slots = vec![[0; 4]; n];
        let mut missing = vec![];
        for (i, file) in self.desktop.entries.iter().enumerate() {
            let [x, y, a, b] = file.explorer.unwrap_or([0, 0, cell, cell]);
            let p = self
                .pref
                .desktop_positions
                .get(&file.path)
                .copied()
                .or_else(|| {
                    file.explorer
                        .map(|_| [x.saturating_add(a / 2), y.saturating_add(b / 2)])
                });
            if let Some([cx, cy]) = p.filter(|&p| l.monitors.iter().any(|&m| inside(m, p))) {
                l.slots[i] = [cx, cy, a, b];
                if inside(main, [cx, cy]) {
                    used.insert(((cx - main.left) / cell, (cy - main.top - 40).max(0) / cell));
                }
            } else {
                missing.push(i);
            }
        }
        let mut next = 0;
        for i in missing {
            while used.contains(&(next / rows, next % rows)) {
                next += 1;
            }
            l.slots[i] = [
                main.left + next / rows * cell + cell / 2,
                main.top + 40 + next % rows * cell + cell / 2,
                cell,
                cell,
            ];
            next += 1;
        }
    }
    pub fn desktop_rect(&self, i: usize) -> Option<Rect> {
        let l = &self.layout;
        let [mut x, mut y, w, h] = *l.slots.get(i)?;
        if let Some((id, point)) = l.dragging
            && id == i
        {
            [x, y] = point;
        }
        let m = l.monitors.get(l.display).copied().unwrap_or(RECT {
            left: 0,
            top: 0,
            right: (self.screen.w * self.scale) as i32,
            bottom: (self.screen.h * self.scale) as i32,
        });
        if !inside(m, [x, y]) {
            return None;
        }
        let a = (w as f32 / self.scale).min(115.);
        let b = (h as f32 / self.scale).min(112.);
        let area = self.work_area();
        let left = area.x;
        let top = area.y;
        let cx = (x - m.left) as f32 / self.scale;
        let cy = (y - m.top) as f32 / self.scale;
        // Only compact edge cells where an AppBar overlaps the original slot.
        let raw = r(cx - a / 2., cy - b / 2., a, b);
        let available = raw.intersect(area);
        let w = available.w.max(a * 0.62).min(a);
        let h = available.h.max(b * 0.62).min(b);
        Some(r(
            raw.x.clamp(left, (area.end() - w).max(left)),
            raw.y.clamp(top, (area.bot() - h).max(top)),
            w,
            h,
        ))
    }
    pub fn move_icon(&mut self, i: usize, p: Point, finish: bool) {
        let Some(&m) = self.layout.monitors.get(self.layout.display) else {
            return;
        };
        let pos = [
            m.left + (p.x * self.scale).round() as i32,
            m.top + (p.y * self.scale).round() as i32,
        ];
        if !self.layout.monitors.iter().any(|&m| inside(m, pos)) {
            if finish {
                self.layout.dragging = None;
            }
            return;
        }
        if finish {
            self.layout.dragging = None;
            if let Some(f) = self.desktop.entries.get(i) {
                self.pref.desktop_positions.insert(f.path.clone(), pos);
                self.desktop.select(i, false, false);
                self.layout.slots.clear();
                self.last_click = None;
                self.mark();
            }
        } else {
            self.layout.dragging = Some((i, pos));
        }
    }
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    #[ignore = "reads the current Windows desktop positions"]
    fn live_positions() {
        let _com = crate::platform::Apartment::new().unwrap();
        let mut files = Vec::new();
        for id in [FOLDERID_Desktop, FOLDERID_PublicDesktop] {
            if let Ok(iter) = std::fs::read_dir(crate::platform::known(&id)) {
                for f in iter.flatten() {
                    files.push(File::new(f.path(), false, 0, 0));
                }
            }
        }
        let count = files.len();
        explorer(&mut files);
        let positions: Vec<_> = files.iter().filter_map(|f| f.explorer).collect();
        println!(
            "file count {} namespace {} positions {} first slots {:?}",
            count,
            files.len(),
            positions.len(),
            &positions[..positions.len().min(5)]
        );
        assert!(!positions.is_empty());
    }
}
#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn attached_displays_and_user_overrides() {
        let mut s = crate::showcase::fixture();
        s.scale = 1.;
        s.screen = r(0., 0., 1920., 1080.);
        s.layout.monitors = vec![
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            },
        ];
        let mut f = File::new(PathBuf::from("test.lnk"), false, 0, 0);
        f.explorer = Some([-1840, 90, 74, 82]);
        s.desktop.entries = vec![f];
        s.arrange_desktop();
        assert!(s.desktop_rect(0).is_none());
        s.layout.display = 1;
        assert_eq!(s.desktop_rect(0).unwrap().x, 80.);
        s.move_icon(0, pt(2210., 700.), true);
        s.arrange_desktop();
        s.layout.display = 0;
        assert_eq!(s.desktop_rect(0).unwrap().mid(), pt(290., 700.));
        let stored = serde_json::to_string(&s.pref).unwrap();
        let saved: crate::data::Prefs = serde_json::from_str(&stored).unwrap();
        assert_eq!(saved.desktop_positions, s.pref.desktop_positions);
    }
    #[test]
    fn dense_desktop_has_no_item_cap() {
        let mut s = crate::showcase::fixture();
        s.screen = r(0., 0., 1366., 768.);
        s.scale = 1.;
        s.desktop.entries = (0..500)
            .map(|i| File::new(PathBuf::from(format!("test{i}.lnk")), false, 0, 0))
            .collect();
        s.arrange_desktop();
        let mut occupied = std::collections::HashSet::new();
        for i in 0..500 {
            let b = s.desktop_rect(i).unwrap();
            assert!(occupied.insert((b.x as i32, b.y as i32)));
        }
    }
}
