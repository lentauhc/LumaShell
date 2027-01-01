use super::*;
use crate::fileops::{self, Operation, Request, Transfer};
impl Session {
    pub(super) fn process_drop(&mut self, h: HWND, p: POINT, files: Vec<PathBuf>) {
        let Some(v) = self
            .views
            .iter()
            .find(|v| v.hwnd == h && matches!(v.role, Desktop | Client(Finder | Settings)))
        else {
            return;
        };
        let point = v.client_point(p, self.screens[v.display]);
        let s = &mut self.host.state;
        if v.role == Client(Settings) {
            if files.len() == 1
                && s.settings.page == Page::Wallpaper
                && crate::wallpaper::supported(&files[0])
            {
                s.effects.push(Effect::MediaWall(files[0].clone()));
            } else {
                s.notify(
                    s.t(
                        "Перетащите один файл в раздел «Обои»",
                        "Drop one file on the Wallpaper page",
                    ),
                    Some(Settings),
                );
            }
            return;
        }
        let dest = if v.role == Desktop {
            &s.desktop
        } else {
            &s.finder
        };
        let mut dir = dest.path.clone();
        if let Some(hit) = v.hits().iter().rev().find(|h| h.rect.contains(point)) {
            match hit.act {
                Act::File(FilesCmd::Item(i) | FilesCmd::Desk(i)) => {
                    if let Some(folder) = dest.entries.get(i)
                        && folder.kind == Kind::Dir
                    {
                        dir = folder.path.clone();
                    }
                }
                Act::File(FilesCmd::Sidebar(i)) => {
                    if let Some(path) = s.folder_at(i) {
                        dir = path.clone()
                    }
                }
                Act::File(FilesCmd::SwitchTab(i)) => {
                    if let Some(f) = s.tab(i) {
                        dir = f.path.clone()
                    }
                }
                _ => (),
            }
        }
        if !dir.is_absolute()
            || files.is_empty()
            || files
                .iter()
                .any(|f| f.parent() == Some(&dir) || dir.starts_with(f))
        {
            return;
        }
        s.effects.push(Effect::FileOp(Request::Transfer(Transfer {
            files,
            action: Operation::CopyTo(dir),
        })));
    }
    pub(super) fn process_request(&mut self, req: Request) {
        let owner = self
            .views
            .iter()
            .find(|v| v.role == Client(Finder) && !v.minimized)
            .or_else(|| {
                self.views
                    .iter()
                    .find(|v| v.role == Desktop && v.display == self.target)
            })
            .map(|v| v.hwnd)
            .unwrap_or(self.host.hwnd);
        let s = &mut self.host.state;
        let out = self.host.workers.out.clone();
        let run = |job: Transfer| {
            let raw = owner.0 as isize;
            let out = out.clone();
            std::thread::Builder::new()
                .name("Luma Finder operation".into())
                .spawn(move || {
                    let ok = if let Ok(_com) = platform::Apartment::new() {
                        job.perform(HWND(raw as *mut _)).unwrap_or(false)
                    } else {
                        false
                    };
                    let _ = out.send(Reply::FileResult(ok));
                })
                .is_ok()
        };
        let ok = match req {
            Request::Drag(paths) => {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let _ = fileops::drag(owner, &paths);
                s.browser.dragging = false;
                s.refresh_files();
                true
            }
            Request::Clipboard(paths, cut) => {
                if fileops::clipboard(owner, &paths, cut).is_ok() {
                    let label = if cut {
                        s.t("Выбрано для переноса", "Ready to move")
                    } else {
                        s.t("Скопировано", "Copied")
                    };
                    s.notify(format!("{label} · {}", paths.len()), Some(Finder));
                    true
                } else {
                    false
                }
            }
            Request::Paste(path) => {
                if let Ok(op) = fileops::paste(owner, path) {
                    run(op)
                } else {
                    s.notify(
                        s.t("В буфере обмена нет файлов", "No files on the clipboard"),
                        Some(Finder),
                    );
                    true
                }
            }
            Request::Transfer(job) => run(job),
            Request::Explorer(path) => {
                if s.pref.route_folders {
                    self.allow_explorer = Some((path.clone(), Instant::now()));
                }
                folder_handler::open_native(&path)
            }
            Request::Properties(path) => fileops::properties(owner, &path).is_ok(),
            Request::OpenWith(path) => {
                let _ = fileops::open_with(owner, &path);
                true
            }
        };
        if !ok {
            s.notify(
                s.t(
                    "Не удалось выполнить операцию с файлами",
                    "File operation failed",
                ),
                Some(Finder),
            );
        }
    }
}
