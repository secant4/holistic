//! Displays and visible top-level windows, via Win32.
use super::backend::CaptureSource;
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible},
    },
};

unsafe extern "system" fn on_monitor(_: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> BOOL {
    let (out, r) = (&mut *(out.0 as *mut Vec<RECT>), &*r);
    out.push(*r);
    true.into()
}

unsafe extern "system" fn on_window(w: HWND, out: LPARAM) -> BOOL {
    if IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() {
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(w, &mut buf) as usize;
        let title = String::from_utf16_lossy(&buf[..n]);
        if !title.trim().is_empty() && title != "Program Manager" {
            (*(out.0 as *mut Vec<String>)).push(title);
        }
    }
    true.into()
}

fn monitors() -> Vec<RECT> {
    let mut list: Vec<RECT> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(on_monitor), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// Position and size of a display on the virtual desktop: x, y, width, height.
pub fn display_area(n: u32) -> Option<(i32, i32, i32, i32)> {
    monitors().get(n as usize).map(|r| (r.left, r.top, r.right - r.left, r.bottom - r.top))
}

pub fn list() -> Vec<CaptureSource> {
    let mut windows: Vec<String> = vec![];
    unsafe {
        let _ = EnumWindows(Some(on_window), LPARAM(&mut windows as *mut _ as isize));
    }
    windows.sort();
    windows.dedup();
    let displays = monitors().into_iter().enumerate().map(|(i, r)| CaptureSource {
        id: format!("display:{i}"),
        kind: "display",
        label: format!("Display {} ({}×{})", i + 1, r.right - r.left, r.bottom - r.top),
        available: true,
    });
    let windows = windows.into_iter().map(|t| CaptureSource {
        id: format!("window:{t}"),
        kind: "window",
        label: t,
        available: true,
    });
    let hook = CaptureSource {
        id: "game:hook".into(),
        kind: "game",
        label: "Game hook (needs the native capture backend)".into(),
        available: false,
    };
    displays.chain(windows).chain([hook]).collect()
}
