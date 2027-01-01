//! Starting with Windows, off until the user asks for it. It is one value under the user's own `Run` key, which Windows
//! shows under Settings > Apps > Startup. The uninstaller removes it. No service, no scheduled task.
use crate::{
    error::{AppError, Result},
    paths,
};
use std::path::Path;
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ},
    },
};

/// Windows passes this at sign-in: stay in the tray, without a window.
pub const TRAY_ARG: &str = "--tray";

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where Windows keeps its own switch for each entry.
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// The product name, as the uninstaller looks for exactly that.
const NAME: PCWSTR = w!("Holistic");

/// Trial runs and development builds must not end up in the user's startup list.
fn allowed() -> bool {
    paths::sandbox_dir().is_none() && !cfg!(debug_assertions)
}

fn command(exe: &Path) -> String {
    format!("\"{}\" {TRAY_ARG}", exe.display())
}

fn program(command: &str) -> &Path {
    Path::new(command.strip_prefix('"').and_then(|c| c.split('"').next()).unwrap_or(command))
}

fn read(key: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut bytes = size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, NAME, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut bytes)) };
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..(bytes as usize / 2).saturating_sub(1)]))
}

fn write(key: PCWSTR, command: &str) -> Result<()> {
    let text = HSTRING::from(command);
    let bytes = (text.len() as u32 + 1) * 2; // with the closing zero
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, NAME, REG_SZ.0, Some(text.as_ptr().cast()), bytes) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(AppError::msg(format!("Windows did not accept the startup entry: {}", r.to_hresult().message()))) }
}

fn remove(key: PCWSTR) -> Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) } {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        r => Err(AppError::msg(format!("Windows did not remove the startup entry: {}", r.to_hresult().message()))),
    }
}

/// The user's choice in Windows itself, which wins over the entry. An odd first byte means off.
fn switched_off_in_windows() -> bool {
    let mut buf = [0u8; 64];
    let mut bytes = buf.len() as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut bytes)) };
    r.is_ok() && buf[0] % 2 == 1
}

/// What an existing entry means for the program at `exe`: whether it is on, and whether the entry needs a new path.
fn judge(entry: Option<&str>, exe: &Path) -> (bool, bool) {
    match entry {
        Some(e) if e == command(exe) => (true, false),
        // Holistic was moved. An entry of a second copy that still exists stays as it is.
        Some(e) if program(e) == exe || !program(e).is_file() => (true, true),
        _ => (false, false),
    }
}

/// On start. The entry decides, not the saved setting: whoever deleted it elsewhere does not get it back.
pub fn check(saved: bool) -> bool {
    let Some(exe) = std::env::current_exe().ok().filter(|_| allowed()) else { return saved };
    let (on, moved) = judge(read(RUN).as_deref(), &exe);
    if moved {
        let _ = write(RUN, &command(&exe));
    }
    on
}

pub fn set(on: bool) -> Result<()> {
    if !allowed() {
        return Ok(());
    }
    if !on {
        return remove(RUN);
    }
    write(RUN, &command(&std::env::current_exe()?))?;
    if switched_off_in_windows() {
        return Err(AppError::msg("Windows itself keeps Holistic from starting. Switch it on in Windows, under Settings > Apps > Startup."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteKeyW;

    #[test]
    fn the_entry_is_written_read_and_removed() {
        // A key of its own, so the real startup list is left alone.
        let name = HSTRING::from(format!(r"Software\Holistic-test-{}", uuid::Uuid::new_v4()));
        let key = PCWSTR(name.as_ptr());
        assert_eq!(read(key), None);
        remove(key).unwrap();
        let wanted = command(Path::new(r"E:\my apps\Hölistic\Holistic.exe"));
        write(key, &wanted).unwrap();
        assert_eq!(read(key).as_deref(), Some(r#""E:\my apps\Hölistic\Holistic.exe" --tray"#));
        remove(key).unwrap();
        assert_eq!(read(key), None);
        assert!(unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, key) }.is_ok());
    }

    #[test]
    fn a_moved_program_keeps_its_entry_and_a_second_copy_does_not_take_it() {
        let d = tempfile::tempdir().unwrap();
        let (here, other) = (d.path().join("Holistic.exe"), d.path().join("other.exe"));
        std::fs::write(&other, "").unwrap();
        assert_eq!(judge(None, &here), (false, false));
        assert_eq!(judge(Some(&command(&here)), &here), (true, false));
        assert_eq!(judge(Some(&command(&d.path().join("gone.exe"))), &here), (true, true));
        assert_eq!(judge(Some(&here.to_string_lossy()), &here), (true, true), "an entry without the argument");
        assert_eq!(judge(Some(&command(&other)), &here), (false, false));
    }
}
