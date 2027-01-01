//! Puts a finished file on the clipboard the way Explorer does, so Ctrl+V uploads it in Discord.
//! Browsers and Tauri's clipboard plugin only offer text and pictures, hence the few Win32 calls.
use crate::error::{AppError, Result};
use std::{os::windows::ffi::OsStrExt, path::Path, time::Duration};
use windows::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{CF_HDROP, CF_UNICODETEXT},
        },
        UI::Shell::DROPFILES,
    },
};

/// Another program may hold the clipboard for a moment.
struct Open;
impl Open {
    fn new() -> Result<Self> {
        for _ in 0..20 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Err(AppError::msg("Another program is using the clipboard"))
    }

    fn put(&self, format: u32, bytes: &[u8]) -> Result<()> {
        let fail = |_| AppError::msg("Windows did not accept the clipboard data");
        unsafe {
            let memory: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(fail)?;
            let target = GlobalLock(memory);
            if target.is_null() {
                let _ = GlobalFree(Some(memory));
                return Err(AppError::msg("Out of memory"));
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target as *mut u8, bytes.len());
            let _ = GlobalUnlock(memory);
            // Windows owns the memory from here on, unless it refuses.
            SetClipboardData(format, Some(HANDLE(memory.0))).map_err(|e| {
                let _ = GlobalFree(Some(memory));
                fail(e)
            })?;
        }
        Ok(())
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

fn wide(p: &Path) -> impl Iterator<Item = u8> + '_ {
    p.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes)
}

/// The layout Explorer uses: a header, then the paths, then an empty one.
fn drop_list(p: &Path) -> Vec<u8> {
    let header = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    let head = unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, size_of::<DROPFILES>()) };
    head.iter().copied().chain(wide(p)).chain([0, 0]).collect()
}

/// Returns `file`, or `path` if only the path as text could be copied.
pub fn copy_file(p: &Path) -> Result<&'static str> {
    if !p.is_file() {
        return Err(AppError::msg("That file is no longer there"));
    }
    let clipboard = Open::new()?;
    unsafe { EmptyClipboard() }.map_err(|_| AppError::msg("Another program is using the clipboard"))?;
    if clipboard.put(CF_HDROP.0 as u32, &drop_list(p)).is_ok() {
        // "Copy", so that pasting into a folder does not move the export away.
        let _ = clipboard.put(unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }, &1u32.to_le_bytes());
        return Ok("file");
    }
    clipboard.put(CF_UNICODETEXT.0 as u32, &wide(p).collect::<Vec<_>>())?;
    Ok("path")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drop_list_is_what_explorer_writes() {
        let b = drop_list(Path::new("C:\\ü.mp4"));
        assert_eq!(b[..4], 20u32.to_le_bytes());
        assert_eq!(b[16..20], 1u32.to_le_bytes());
        let text: Vec<u16> = b[20..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&text).unwrap(), "C:\\ü.mp4\0\0");
    }

    /// Reads the file list back the way Discord and Explorer do. Runs in a window station of its own, which has its
    /// own clipboard, so whatever you copied last stays. Run it alone: it moves the whole test process there.
    #[test]
    #[ignore]
    fn hardware_a_copied_file_can_be_pasted() {
        use windows::Win32::{
            System::{
                DataExchange::GetClipboardData,
                StationsAndDesktops::{CreateWindowStationW, SetProcessWindowStation},
            },
            UI::Shell::{DragQueryFileW, HDROP},
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Ünïcode export (2).mp4");
        std::fs::write(&file, "x").unwrap();
        unsafe {
            let station = CreateWindowStationW(None, 0, 0x37F, None).unwrap();
            SetProcessWindowStation(station).unwrap();
            assert_eq!(copy_file(&file).unwrap(), "file");
            let _open = Open::new().unwrap();
            let data = GetClipboardData(CF_HDROP.0 as u32).unwrap();
            let drop = HDROP(data.0);
            assert_eq!(DragQueryFileW(drop, u32::MAX, None), 1);
            let mut buf = [0u16; 1024];
            let n = DragQueryFileW(drop, 0, Some(&mut buf)) as usize;
            assert_eq!(String::from_utf16_lossy(&buf[..n]), file.to_string_lossy());
        }
    }

    #[test]
    fn a_missing_file_leaves_the_clipboard_alone() {
        assert!(copy_file(Path::new("C:\\does\\not\\exist.mp4")).is_err());
    }
}
