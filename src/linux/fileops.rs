//! Finder and the desktop share one local-file backend. GTK clipboard and
//! dialog APIs run on the main thread, transfers run on a worker.
use crate::{
    data::{Finder, tr},
    files::{self, Outbox, Reply},
    host::View,
    model::State,
    platform,
};
use gtk::prelude::*;
use std::{
    collections::HashSet,
    ffi::{CString, OsStr, OsString},
    fs, io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub enum Operation {
    CopyTo(PathBuf),
    MoveTo(PathBuf),
    Rename(String),
    Recycle,
}
#[derive(Clone, Debug)]
pub struct Transfer {
    pub action: Operation,
    pub files: Vec<PathBuf>,
}
#[derive(Clone, Debug)]
pub enum Request {
    Clipboard(Vec<PathBuf>, bool),
    Paste(PathBuf),
    Transfer(Transfer),
    Properties(PathBuf),
    OpenWith(PathBuf),
    Explorer(PathBuf),
    Drag(Vec<PathBuf>),
}

const LIMIT: usize = 16_384;
const GNOME: &str = "x-special/gnome-copied-files";
const MATE: &str = "x-special/mate-copied-files";
const KDE: &str = "application/x-kde-cutselection";
const URIS: &str = "text/uri-list";
const TEXT: &str = "text/plain;charset=utf-8";

fn local_file(uri: &str) -> Option<PathBuf> {
    if uri.contains('\0') {
        return None;
    }
    let (file, host) = glib::filename_from_uri(uri).ok()?;
    if host.is_some_and(|h| !h.is_empty() && !h.eq_ignore_ascii_case("localhost")) {
        return None;
    }
    (file.is_absolute() && file.file_name().is_some()).then_some(file)
}
fn decode(data: &[u8], with_header: bool) -> Option<(Vec<PathBuf>, bool)> {
    let mut lines = std::str::from_utf8(data)
        .ok()?
        .trim_end_matches('\0')
        .lines();
    let cut = if with_header {
        match lines.next()? {
            "cut" => true,
            "copy" => false,
            _ => return None,
        }
    } else {
        false
    };
    let mut files = Vec::new();
    for uri in lines.filter(|u| !u.is_empty() && !u.starts_with('#')) {
        if files.len() == LIMIT {
            return None;
        }
        files.push(local_file(uri)?);
    }
    (!files.is_empty()).then_some((files, cut))
}
fn encode(files: &[PathBuf]) -> Vec<String> {
    files
        .iter()
        .map(|p| gio::File::for_path(p).uri().to_string())
        .collect()
}
fn set_clipboard(files: Vec<PathBuf>, cut: bool) -> bool {
    if files.is_empty() || files.len() > LIMIT {
        return false;
    }
    let targets = [GNOME, MATE, KDE, URIS, TEXT, "UTF8_STRING"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| gtk::TargetEntry::new(name, gtk::TargetFlags::empty(), i as u32))
        .collect::<Vec<_>>();
    let uris = encode(&files);
    let list = format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n"));
    let text = files
        .iter()
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\n");
    let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    cb.set_with_data(&targets, move |_, data, info| match info {
        0 | 1 => data.set(&data.target(), 8, list.as_bytes()),
        2 => data.set(&data.target(), 8, if cut { b"1" } else { b"0" }),
        3 => {
            data.set_uris(&uris.iter().map(String::as_str).collect::<Vec<_>>());
        }
        _ => {
            data.set_text(&text);
        }
    })
}

// Request one format at a time without nesting the GTK event loop. A file
// manager may publish only text/uri-list plus KDE's separate cut flag.
fn paste(cb: &gtk::Clipboard, dest: PathBuf, out: Outbox, index: usize) {
    let Some(fmt) = [GNOME, MATE, URIS].get(index) else {
        return;
    };
    cb.request_contents(&gdk::Atom::intern(fmt), move |cb, data| {
        if data.length() <= 0 {
            paste(cb, dest, out, index + 1);
            return;
        }
        if data.length() > 16 * 1024 * 1024 {
            return;
        }
        let Some((files, cut)) = decode(&data.data(), index < 2) else {
            return;
        };
        let submit = move |cut| {
            let action = if cut {
                Operation::MoveTo(dest)
            } else {
                Operation::CopyTo(dest)
            };
            run(Transfer { action, files }, out);
        };
        if index == 2 {
            cb.request_contents(&gdk::Atom::intern(KDE), move |_, flag| {
                submit((1..=2).contains(&flag.length()) && flag.data().first() == Some(&b'1'));
            });
        } else {
            submit(cut);
        }
    });
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.to_owned())
}
/// Never replace a destination, even if it appeared during a copy. Testing
/// path.exists() first would miss dangling links as well as concurrent writers.
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both C strings live through this call; renameat2 retains neither.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn numbered(name: &OsStr, index: u32, folder: bool) -> OsString {
    if index == 1 {
        return name.to_owned();
    }
    let ext = (!folder)
        .then(|| Path::new(name).extension())
        .flatten()
        .filter(|ext| ext.len() < 120);
    let end = ext.map_or(name.len(), |x| name.len() - 1 - x.len());
    let suffix = format!(" ({index})");
    let mut stop = end.min(255 - suffix.len() - (name.len() - end));
    if let Some(txt) = name.to_str() {
        stop = txt.floor_char_boundary(stop);
    }
    let mut bytes = name.as_bytes()[..stop].to_vec();
    bytes.extend_from_slice(suffix.as_bytes());
    bytes.extend_from_slice(&name.as_bytes()[end..]);
    OsString::from_vec(bytes)
}
fn publish(from: &Path, parent: &Path, name: &OsStr, dir: bool) -> io::Result<()> {
    for i in 1..=100_000 {
        let dst = parent.join(numbered(name, i, dir));
        match rename_exclusive(from, &dst) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            r => return r,
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no available destination",
    ))
}

fn copy_tree(src: &Path, dst: &Path, ancestors: &mut HashSet<(u64, u64)>) -> io::Result<()> {
    let m = src.symlink_metadata()?;
    if m.is_file() || m.is_symlink() {
        gio::File::for_path(src)
            .copy(
                &gio::File::for_path(dst),
                gio::FileCopyFlags::NOFOLLOW_SYMLINKS,
                gio::Cancellable::NONE,
                None,
            )
            .map_err(io::Error::other)?;
        return Ok(());
    }
    if !m.is_dir() {
        return Err(invalid("cannot copy devices, sockets or pipes"));
    }
    let identity = (m.dev(), m.ino());
    if ancestors.len() >= 256 || !ancestors.insert(identity) {
        return Err(invalid("directory cycle or nesting limit"));
    }
    fs::DirBuilder::new().mode(0o700).create(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        copy_tree(&entry.path(), &dst.join(entry.file_name()), ancestors)?;
    }
    fs::set_permissions(dst, fs::Permissions::from_mode(m.mode() & 0o777))?;
    ancestors.remove(&identity);
    Ok(())
}
/// Copy into a private sibling first. On errors the source is untouched and
/// only the uncommitted staging directory is removed.
struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn copy_to(src: &Path, parent: &Path, name: &OsStr, dir: bool) -> io::Result<()> {
    let folder = parent.join(format!(".luma-transfer-{}", glib::uuid_string_random()));
    fs::DirBuilder::new().mode(0o700).create(&folder)?;
    let stage = Stage(folder);
    let temp = stage.0.join("item");
    let meta = stage.0.metadata()?;
    let mut ancestors = HashSet::from([(meta.dev(), meta.ino())]);
    copy_tree(src, &temp, &mut ancestors)?;
    publish(&temp, parent, name, dir)
}
fn recycle(src: &Path) -> io::Result<()> {
    // If the volume does not implement Trash, fail without unlinking.
    gio::File::for_path(src)
        .trash(gio::Cancellable::NONE)
        .map_err(io::Error::other)
}
fn source_path(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(invalid("absolute paths only"));
    }
    let name = path.file_name().ok_or_else(|| invalid("not a file name"))?;
    let parent = path
        .parent()
        .ok_or_else(|| invalid("no parent"))?
        .canonicalize()?;
    Ok(parent.join(name))
}
impl Transfer {
    fn execute(&self) -> io::Result<()> {
        if self.files.is_empty() || self.files.len() > LIMIT {
            return Err(invalid("invalid file count"));
        }
        let dest = match &self.action {
            Operation::CopyTo(p) | Operation::MoveTo(p) => {
                if !p.is_absolute() || !p.is_dir() {
                    return Err(invalid("invalid destination directory"));
                }
                Some(p.canonicalize()?)
            }
            Operation::Rename(name)
                if self.files.len() != 1 || !crate::actions::valid_folder(name) =>
            {
                return Err(invalid("invalid new name"));
            }
            _ => None,
        };
        let mut sources = Vec::new();
        let mut seen = HashSet::new();
        for path in &self.files {
            let src = source_path(path)?;
            if !seen.insert(src.clone()) {
                continue;
            }
            let info = src.symlink_metadata()?;
            if info.is_dir() && dest.as_ref().is_some_and(|d| d.starts_with(&src)) {
                return Err(invalid("cannot place a directory inside itself"));
            }
            sources.push((src, info));
        }
        for (src, m) in sources {
            let name = src.file_name().unwrap();
            match &self.action {
                Operation::Recycle => recycle(&src)?,
                Operation::Rename(next) => {
                    if name != OsStr::new(next) {
                        rename_exclusive(&src, &src.with_file_name(next))?;
                    }
                }
                Operation::CopyTo(_) | Operation::MoveTo(_) => {
                    let folder = dest.as_ref().unwrap();
                    let moving = matches!(self.action, Operation::MoveTo(_));
                    if moving {
                        if src.parent() == Some(folder) {
                            continue;
                        }
                        match publish(&src, folder, name, m.is_dir()) {
                            Ok(()) => continue,
                            Err(e) if e.raw_os_error() == Some(libc::EXDEV) => (),
                            Err(e) => return Err(e),
                        }
                    }
                    copy_to(&src, folder, name, m.is_dir())?;
                    if moving {
                        // Cross-device moves only send the original to Trash
                        // after the complete copy is visible at its final path.
                        let current = src.symlink_metadata()?;
                        if (
                            current.dev(),
                            current.ino(),
                            current.ctime(),
                            current.ctime_nsec(),
                        ) != (m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
                        {
                            return Err(invalid("source changed during transfer"));
                        }
                        recycle(&src)?;
                    }
                }
            }
        }
        Ok(())
    }
}
fn run(transfer: Transfer, out: Outbox) {
    std::thread::spawn(move || {
        let result = transfer.execute();
        if let Err(err) = &result {
            eprintln!("Luma Finder: {err}");
        }
        let _ = out.send(Reply::FileResult(result.is_ok()));
    });
}

pub(crate) fn external_manager(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let de = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();
    let choices = [
        ("cinnamon", "nemo"),
        ("kde", "dolphin"),
        ("xfce", "thunar"),
        ("mate", "caja"),
        ("gnome", "nautilus"),
        ("lxqt", "pcmanfm-qt"),
        ("lxde", "pcmanfm"),
    ];
    // Launch an actual manager directly. xdg-open could point straight back
    // to Luma if Finder is the preferred handler for inode/directory.
    choices
        .iter()
        .filter(|(desk, _)| de.contains(desk))
        .chain(choices.iter())
        .any(|(_, program)| platform::spawn(program, &[path.as_os_str()]))
}
fn properties(parent: Option<&gtk::Window>, path: &Path, en: bool) -> io::Result<()> {
    let m = path.symlink_metadata()?;
    let title = tr(en, "Свойства", "Properties");
    let dlg = gtk::Dialog::with_buttons(
        Some(title),
        parent,
        gtk::DialogFlags::DESTROY_WITH_PARENT,
        &[(tr(en, "Закрыть", "Close"), gtk::ResponseType::Close)],
    );
    let area = dlg.content_area();
    area.set_border_width(20);
    area.set_spacing(12);
    let grid = gtk::Grid::new();
    grid.set_row_spacing(12);
    grid.set_column_spacing(18);
    let mut details = vec![(tr(en, "Путь", "Path"), path.to_string_lossy().into_owned())];
    if m.is_symlink() {
        details.push((
            tr(en, "Ссылка на", "Link to"),
            path.read_link()?.to_string_lossy().into_owned(),
        ));
    } else if m.is_dir() {
        details.push((tr(en, "Тип", "Type"), tr(en, "Папка", "Folder").into()));
    } else {
        let (ty, _) = gio::content_type_guess(Some(path), &[]);
        details.push((
            tr(en, "Тип", "Type"),
            gio::content_type_get_description(&ty).into(),
        ));
        details.push((tr(en, "Размер", "Size"), files::bytes(m.len(), en)));
    }
    if let Ok(value) = glib::DateTime::from_unix_local(m.mtime()).and_then(|dt| dt.format("%x %X"))
    {
        details.push((tr(en, "Изменён", "Modified"), value.to_string()));
    }
    details.push((
        tr(en, "Права доступа", "Permissions"),
        format!("{:04o}", m.mode() & 0o7777),
    ));
    for (row, (key, value)) in details.into_iter().enumerate() {
        let k = gtk::Label::new(Some(key));
        k.set_xalign(1.);
        k.set_yalign(0.);
        let v = gtk::Label::new(Some(&value));
        v.set_xalign(0.);
        v.set_line_wrap(true);
        v.set_line_wrap_mode(pango::WrapMode::WordChar);
        v.set_max_width_chars(48);
        v.set_selectable(true);
        grid.attach(&k, 0, row as i32, 1, 1);
        grid.attach(&v, 1, row as i32, 1, 1);
    }
    area.pack_start(&grid, true, true, 0);
    dlg.connect_response(|d, _| d.close());
    dlg.show_all();
    dlg.present();
    Ok(())
}
fn open_with(parent: Option<&gtk::Window>, file: &Path, en: bool) {
    let f = gio::File::for_path(file);
    let dlg = gtk::AppChooserDialog::new(parent, gtk::DialogFlags::DESTROY_WITH_PARENT, &f);
    dlg.set_title(tr(en, "Открыть с помощью", "Open With"));
    dlg.connect_response(move |d, response| {
        if response == gtk::ResponseType::Ok
            && let Some(app) = d.app_info()
            && let Err(e) = app.launch(std::slice::from_ref(&f), gio::AppLaunchContext::NONE)
        {
            eprintln!("Luma Finder: {e}");
        }
        d.close();
    });
    dlg.show_all();
    dlg.present();
}
fn start_drag(view: &View, files: &[PathBuf]) -> bool {
    if files.is_empty() || files.len() > LIMIT {
        return false;
    }
    *view.drag_files.borrow_mut() = encode(files);
    let targets =
        gtk::TargetList::new(&[gtk::TargetEntry::new(URIS, gtk::TargetFlags::empty(), 0)]);
    let Some(context) =
        view.win
            .drag_begin_with_coordinates(&targets, gdk::DragAction::COPY, 1, None, -1, -1)
    else {
        return false;
    };
    context.drag_set_icon_name(
        if files.len() == 1 {
            "text-x-generic"
        } else {
            "folder"
        },
        0,
        0,
    );
    true
}
pub(crate) fn perform(
    request: Request,
    out: &Outbox,
    views: &[View],
    source: Option<usize>,
    state: &mut State,
) {
    let source = views.iter().find(|v| Some(v.id) == source);
    let parent = if state.on_desktop {
        None
    } else {
        views
            .iter()
            .find(|v| v.role.client() == Some(Finder))
            .map(|v| &v.win)
    };
    let ok = match request {
        Request::Transfer(transfer) => {
            run(transfer, out.clone());
            true
        }
        Request::Paste(dest) => {
            paste(
                &gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD),
                dest,
                out.clone(),
                0,
            );
            true
        }
        Request::Clipboard(paths, cut) => set_clipboard(paths, cut),
        Request::Drag(files) => {
            state.browser.dragging = false;
            source.is_some_and(|v| start_drag(v, &files))
        }
        Request::Properties(path) => properties(parent, &path, state.en()).is_ok(),
        Request::OpenWith(path) => {
            open_with(parent, &path, state.en());
            true
        }
        Request::Explorer(path) => external_manager(&path),
    };
    if !ok {
        state.notify(
            state.t("Не удалось выполнить действие", "The operation failed"),
            Some(Finder),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    fn temp() -> Stage {
        let path =
            std::env::temp_dir().join(format!("luma-finder-test-{}", glib::uuid_string_random()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Stage(path)
    }
    fn run_one(src: &Path, action: Operation) -> io::Result<()> {
        Transfer {
            files: vec![src.into()],
            action,
        }
        .execute()
    }
    #[test]
    fn copy_preserves_links_including_cycles_and_hidden_files() {
        let root = temp();
        let src = root.0.join("source");
        fs::create_dir(&src).unwrap();
        let sub = src.join("dir");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join(".hidden"), "abc").unwrap();
        symlink("..", sub.join("loop")).unwrap();
        symlink("missing", src.join("dangling")).unwrap();
        run_one(&src, Operation::CopyTo(root.0.clone())).unwrap();
        let dest = root.0.join("source (2)");
        assert_eq!(dest.join("dir/loop").read_link().unwrap(), Path::new(".."));
        assert_eq!(
            dest.join("dangling").read_link().unwrap(),
            Path::new("missing")
        );
        assert_eq!(fs::read(dest.join("dir/.hidden")).unwrap(), b"abc");
        assert!(src.exists());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    }
    #[test]
    fn reject_recursive_destination_even_through_alias() {
        let root = temp();
        let src = root.0.join("source");
        fs::create_dir(&src).unwrap();
        let alias = root.0.join("link");
        symlink(&src, &alias).unwrap();
        assert!(run_one(&src, Operation::CopyTo(alias.clone())).is_err());
        assert!(run_one(&src, Operation::MoveTo(alias)).is_err());
        assert_eq!(fs::read_dir(&src).unwrap().count(), 0);
        assert!(run_one(&src, Operation::Rename("../outside".to_owned())).is_err());
    }
    #[test]
    fn move_and_rename_never_replace_files_or_broken_links() {
        let root = temp();
        let dest = root.0.join("folder");
        fs::create_dir(&dest).unwrap();
        let file = root.0.join("data.txt");
        fs::write(&file, "new").unwrap();
        fs::write(dest.join("data.txt"), "old").unwrap();
        symlink("gone", dest.join("data (2).txt")).unwrap();
        run_one(&file, Operation::MoveTo(dest.clone())).unwrap();
        let third = dest.join("data (3).txt");
        assert!(!file.exists());
        assert_eq!(fs::read(&third).unwrap(), b"new");
        assert_eq!(fs::read(dest.join("data.txt")).unwrap(), b"old");
        assert!(dest.join("data (2).txt").is_symlink());
        assert!(run_one(&third, Operation::Rename("data.txt".into())).is_err());
        run_one(&third, Operation::Rename("Черновик: №1".into())).unwrap();
        assert_eq!(fs::read(dest.join("Черновик: №1")).unwrap(), b"new");
    }
    #[test]
    fn clipboard_paths_round_trip_and_reject_remote_sources() {
        let files = vec![
            PathBuf::from("/tmp/абв ?#%"),
            PathBuf::from("/tmp/two\nlines"),
            PathBuf::from(OsString::from_vec(b"/tmp/\xff".to_vec())),
        ];
        let uris = encode(&files);
        assert_eq!(
            decode(format!("cut\n{}", uris.join("\n")).as_bytes(), true),
            Some((files.clone(), true))
        );
        assert_eq!(
            decode(
                format!("# copied\r\n{}\r\n", uris.join("\r\n")).as_bytes(),
                false
            ),
            Some((files, false))
        );
        for bad in [
            "cut\nfile:///",
            "copy\nhttps://example.org",
            "cut\nfile://remote/home",
            "cut\nfile:///foo\0bar",
            "exec\nfile:///foo",
        ] {
            assert!(decode(bad.as_bytes(), true).is_none(), "{bad:?}");
        }
    }
    #[test]
    fn an_unsupported_device_cannot_leave_a_partial_copy() {
        let root = temp();
        let src = root.0.join("socket");
        let _socket = std::os::unix::net::UnixListener::bind(&src).unwrap();
        assert!(run_one(&src, Operation::CopyTo(root.0.clone())).is_err());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }
}
