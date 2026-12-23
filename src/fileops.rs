//! Shell file operations run only in response to explicit user actions.
//! Use the Windows shell's conflict UI, progress and undo stack. No permanent
//! deletion primitive or silent overwrite. Copies out of Finder also work in
//! ordinary Windows programs through the standard CF_HDROP clipboard format.
use std::{
    mem::size_of,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            Com::*,
            DataExchange::*,
            Memory::*,
            Ole::{DROPEFFECT_COPY, DROPEFFECT_MOVE},
        },
        UI::Shell::*,
    },
    core::{HSTRING, PCWSTR, Result},
};
const HDROP_FORMAT: u32 = 15;
const MAX_FILES: usize = 16384;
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
pub fn item(path: &Path) -> Result<IShellItem> {
    if !path.is_absolute() {
        return Err(E_INVALIDARG.into());
    }
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None) }
}
pub fn properties(hwnd: HWND, path: &Path) -> Result<()> {
    unsafe {
        SHObjectProperties(
            Some(hwnd),
            SHOP_FILEPATH,
            &HSTRING::from(path.as_os_str()),
            None,
        )
        .ok()
    }
}
pub fn open_with(hwnd: HWND, path: &Path) -> Result<()> {
    let file = HSTRING::from(path.as_os_str());
    let param = OPENASINFO {
        pcszFile: PCWSTR(file.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION,
    };
    unsafe { SHOpenWithDialog(Some(hwnd), &param) }
}
impl Transfer {
    pub fn perform(&self, owner: HWND) -> Result<bool> {
        if self.files.is_empty()
            || self.files.len() > MAX_FILES
            || self
                .files
                .iter()
                .any(|f| !f.is_absolute() || f.parent().is_none())
        {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            let mut flags = FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | FOF_WANTNUKEWARNING;
            if matches!(self.action, Operation::Recycle) {
                flags |= FOFX_RECYCLEONDELETE;
            }
            if let Operation::CopyTo(dest) = &self.action
                && self.files.iter().all(|p| p.parent() == Some(dest))
            {
                flags |= FOF_RENAMEONCOLLISION;
            }
            op.SetOperationFlags(flags)?;
            if !owner.is_invalid() {
                op.SetOwnerWindow(owner)?;
            }
            let dest = match &self.action {
                Operation::MoveTo(p) | Operation::CopyTo(p) => {
                    if !p.is_dir() || self.files.iter().any(|f| p.starts_with(f)) {
                        return Err(E_INVALIDARG.into());
                    }
                    Some(item(p)?)
                }
                _ => None,
            };
            for f in &self.files {
                let src = item(f)?;
                match &self.action {
                    Operation::Recycle => op.DeleteItem(&src, None)?,
                    Operation::Rename(name) => {
                        if self.files.len() != 1
                            || !crate::actions::valid_folder(name)
                            || name.trim() != name
                        {
                            return Err(E_INVALIDARG.into());
                        }
                        op.RenameItem(&src, &HSTRING::from(name), None)?;
                    }
                    Operation::CopyTo(_) => op.CopyItem(&src, dest.as_ref(), None, None)?,
                    Operation::MoveTo(p) => {
                        if f.parent() != Some(p) {
                            op.MoveItem(&src, dest.as_ref(), None, None)?;
                        }
                    }
                }
            }
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        }
    }
}
struct Clipboard;
impl Clipboard {
    fn open(hwnd: HWND) -> Result<Self> {
        unsafe {
            OpenClipboard(Some(hwnd))?;
        }
        Ok(Self)
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
struct Block(HGLOBAL);
impl Block {
    fn alloc(size: usize) -> Result<Self> {
        unsafe { Ok(Self(GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size)?)) }
    }
    fn with<T>(&self, f: impl FnOnce(*mut u8) -> T) -> Result<T> {
        unsafe {
            let p = GlobalLock(self.0);
            if p.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            let r = f(p.cast());
            let _ = GlobalUnlock(self.0);
            Ok(r)
        }
    }
    fn publish(self, format: u32) -> Result<()> {
        unsafe {
            SetClipboardData(format, Some(HANDLE(self.0.0)))?;
        }
        std::mem::forget(self);
        Ok(())
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalFree(Some(self.0));
        }
    }
}
fn pack(paths: &[PathBuf]) -> Result<Block> {
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(E_INVALIDARG.into());
    }
    let mut words = Vec::new();
    for p in paths {
        if !p.is_absolute() {
            return Err(E_INVALIDARG.into());
        }
        words.extend(p.as_os_str().encode_wide());
        words.push(0);
        if words.len() > 16 * 1024 * 1024 {
            return Err(E_OUTOFMEMORY.into());
        }
    }
    words.push(0);
    let offset = size_of::<DROPFILES>();
    let mem = Block::alloc(offset + words.len() * 2)?;
    mem.with(|dst| unsafe {
        dst.cast::<DROPFILES>().write_unaligned(DROPFILES {
            pFiles: offset as u32,
            fWide: true.into(),
            ..Default::default()
        });
        dst.add(offset)
            .cast::<u16>()
            .copy_from_nonoverlapping(words.as_ptr(), words.len());
    })?;
    Ok(mem)
}
pub fn dropped(drop: HDROP) -> Result<Vec<PathBuf>> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None) as usize;
        if count == 0 || count > MAX_FILES {
            return Err(E_INVALIDARG.into());
        }
        let mut paths = Vec::with_capacity(count);
        let mut units = 0;
        for i in 0..count as u32 {
            let n = DragQueryFileW(drop, i, None) as usize;
            units += n;
            if n == 0 || n > 32767 || units > 16 * 1024 * 1024 {
                return Err(E_INVALIDARG.into());
            }
            let mut buf = vec![0u16; n + 1];
            if DragQueryFileW(drop, i, Some(&mut buf)) as usize != n {
                return Err(E_INVALIDARG.into());
            }
            let p = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
            if !p.is_absolute() {
                return Err(E_INVALIDARG.into());
            }
            paths.push(p);
        }
        Ok(paths)
    }
}
pub fn receive(drop: HDROP) -> Result<(POINT, Vec<PathBuf>)> {
    let mut point = POINT::default();
    unsafe {
        let _ = DragQueryPoint(drop, &mut point);
    }
    let out = dropped(drop);
    unsafe {
        DragFinish(drop);
    }
    out.map(|paths| (point, paths))
}
pub fn clipboard(hwnd: HWND, paths: &[PathBuf], cut: bool) -> Result<()> {
    let data = pack(paths)?;
    let effect = Block::alloc(4)?;
    let mode = if cut {
        DROPEFFECT_MOVE
    } else {
        DROPEFFECT_COPY
    };
    effect.with(|p| unsafe { p.cast::<u32>().write_unaligned(mode.0) })?;
    let format = unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) };
    if format == 0 {
        return Err(E_FAIL.into());
    }
    let _clip = Clipboard::open(hwnd)?;
    unsafe {
        EmptyClipboard()?;
    }
    data.publish(HDROP_FORMAT)?;
    effect.publish(format)
}
pub fn paste(hwnd: HWND, dest: PathBuf) -> Result<Transfer> {
    let _clip = Clipboard::open(hwnd)?;
    unsafe {
        let data = GetClipboardData(HDROP_FORMAT)?;
        let files = dropped(HDROP(data.0))?;
        let format = RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT);
        let mut cut = false;
        if format != 0
            && let Ok(h) = GetClipboardData(format)
        {
            let mem = HGLOBAL(h.0);
            if GlobalSize(mem) >= 4 {
                let ptr = GlobalLock(mem).cast::<u32>();
                if !ptr.is_null() {
                    cut = ptr.read_unaligned() == DROPEFFECT_MOVE.0;
                    let _ = GlobalUnlock(mem);
                }
            }
        }
        let action = if cut {
            Operation::MoveTo(dest)
        } else {
            Operation::CopyTo(dest)
        };
        Ok(Transfer { files, action })
    }
}
pub fn drag(hwnd: HWND, files: &[PathBuf]) -> Result<()> {
    if files.is_empty() || files.len() > MAX_FILES || files.iter().any(|p| !p.is_absolute()) {
        return Err(E_INVALIDARG.into());
    }
    unsafe {
        let ids = files
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())).cast_const())
            .collect::<Vec<_>>();
        let array = if ids.iter().any(|id| id.is_null()) {
            Err(E_INVALIDARG.into())
        } else {
            SHCreateShellItemArrayFromIDLists(&ids)
        };
        for id in ids {
            if !id.is_null() {
                ILFree(Some(id));
            }
        }
        let obj: IDataObject = array?.BindToHandler(None, &BHID_DataObject)?;
        let _ = SHDoDragDrop(Some(hwnd), &obj, None, DROPEFFECT_COPY | DROPEFFECT_MOVE)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_drag_format_roundtrip_without_using_the_clipboard() {
        let names = vec![
            PathBuf::from(r"C:\Example\hi there.png"),
            PathBuf::from(r"D:\Пример\Апрель 🌙.txt"),
        ];
        let mem = pack(&names).unwrap();
        let decoded = dropped(HDROP(mem.0.0)).unwrap();
        assert_eq!(names, decoded);
        assert!(pack(&[PathBuf::from("..")]).is_err());
        assert!(pack(&[]).is_err());
    }
}
