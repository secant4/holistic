//! Which program is in front, and which have a window. Only asks Windows for its path, title and size: no hooks, and nothing is read from or
//! written to the program itself.
use std::path::PathBuf;
use windows::{
    core::{BOOL, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
        System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::{
            EnumWindows, GetForegroundWindow, GetShellWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
        },
    },
};

#[derive(Debug, Clone, PartialEq)]
pub struct Front {
    pub exe: PathBuf,
    pub title: String,
    pub fullscreen: bool,
}

/// The window in front, unless that is Holistic itself.
pub fn front() -> Option<Front> {
    program(unsafe { GetForegroundWindow() })
}

/// Every program with a window, minimized or not, except Holistic. One entry per program.
pub fn open_programs() -> Vec<Front> {
    unsafe extern "system" fn note(window: HWND, out: LPARAM) -> BOOL {
        if IsWindowVisible(window).as_bool() {
            (*(out.0 as *mut Vec<HWND>)).push(window);
        }
        true.into()
    }
    let mut windows: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(note), LPARAM(&mut windows as *mut _ as isize)) };
    let mut out: Vec<Front> = vec![];
    for p in windows.into_iter().filter_map(program).filter(|p| !p.title.trim().is_empty()) {
        if !out.iter().any(|o| o.exe == p.exe) {
            out.push(p);
        }
    }
    out
}

fn program(window: HWND) -> Option<Front> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        ok.ok()?;
        let exe = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        let n = GetWindowTextW(window, &mut buf) as usize;
        Some(Front { exe, title: String::from_utf16_lossy(&buf[..n]), fullscreen: fills_display(window) })
    }
}

/// Whether the window in front fills the whole display that `window` is on, as a game does.
pub fn covers(window: HWND) -> bool {
    unsafe {
        let front = GetForegroundWindow();
        front != window
            && fills_display(front)
            && MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST)
    }
}

fn fills_display(window: HWND) -> bool {
    unsafe {
        if window.is_invalid() || window == GetShellWindow() {
            return false;
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if !GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() || GetWindowRect(window, &mut r).is_err() {
            return false;
        }
        let m = info.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}
