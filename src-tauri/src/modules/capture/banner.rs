//! "Clipped 30s" for when Holistic's window is not in front, which is the usual case in a game.
//! A plain always-on-top window of this process: it takes no clicks and no focus, and nothing is injected anywhere.
//! A game in exclusive fullscreen covers it; borderless and windowed games do not. Captures leave it out.
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::{
            Dwm::DwmFlush,
            Gdi::{
                CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GdiFlush, GetMonitorInfoW, MonitorFromWindow, SelectObject,
                SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
                DEFAULT_CHARSET, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, HBITMAP, HDC, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
                OUT_DEFAULT_PRECIS, TRANSPARENT,
            },
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, PeekMessageW, SetWindowDisplayAffinity, ShowWindow,
                UpdateLayeredWindow, MSG, PM_REMOVE, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
};

const WIDTH: f32 = 248.0;
const HEIGHT: f32 = 60.0;
const MARGIN: f32 = 24.0;
const ENTER: Duration = Duration::from_millis(380);
const HOLD: Duration = Duration::from_millis(2200);
const LEAVE: Duration = Duration::from_millis(220);

pub struct Look {
    pub accent: [u8; 3],
    /// Off in Eco Mode: the banner simply appears and goes.
    pub animate: bool,
}

/// Returns at once. A newer banner replaces the one on screen.
pub fn show(title: String, detail: String, look: Look) {
    static TURN: AtomicU32 = AtomicU32::new(0);
    let turn = TURN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        // Without a banner there is still the chime and the clip itself.
        let _ = unsafe { run(&title, &detail, &look, &|| TURN.load(Ordering::SeqCst) != turn) };
    });
}

/// Distance to the edge of a rounded rectangle; negative inside.
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (dx, dy) = ((x - w / 2.0).abs() - w / 2.0 + r, (y - h / 2.0).abs() - h / 2.0 + r);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}

fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (px, py, bx, by) = (x - a.0, y - a.1, b.0 - a.0, b.1 - a.1);
    let t = ((px * bx + py * by) / (bx * bx + by * by)).clamp(0.0, 1.0);
    (px - bx * t).hypot(py - by * t)
}

/// Colour and alpha of the panel, without text. Sizes are in unscaled pixels, `px` is the size of one real pixel.
fn panel(x: f32, y: f32, px: f32, accent: [f32; 3]) -> [f32; 4] {
    let cover = |d: f32| (0.5 - d / px).clamp(0.0, 1.0);
    let edge = rounded(x, y, WIDTH, HEIGHT, 16.0);
    let mut c = [0.075, 0.085, 0.11];
    let mut over = |to: [f32; 3], a: f32| (0..3).for_each(|i| c[i] += (to[i] - c[i]) * a);
    over([1.0; 3], 0.06 * (1.0 - y / HEIGHT)); // a little light from above
    over([1.0; 3], cover((edge + 0.5).abs() - 0.5) * (0.28 - 0.16 * y / HEIGHT));
    over(accent, cover(rounded(x - 14.0, y - 14.0, 32.0, 32.0, 10.0)));
    let tick = segment(x, y, (24.0, 30.5), (28.5, 35.0)).min(segment(x, y, (28.5, 35.0), (36.5, 25.5)));
    over([0.03, 0.05, 0.09], cover(tick - 1.4));
    [c[0], c[1], c[2], cover(edge) * 0.95]
}

fn size(scale: f32) -> SIZE {
    SIZE { cx: (WIDTH * scale) as i32, cy: (HEIGHT * scale) as i32 }
}

/// The finished picture as premultiplied BGRA. The pixels belong to the bitmap.
unsafe fn draw<'a>(dc: HDC, title: &str, detail: &str, scale: f32, accent: [u8; 3]) -> Result<(HBITMAP, &'a mut [u32])> {
    let size = size(scale);
    let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.cx, biHeight: -size.cy, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
    let old = SelectObject(dc, bitmap.into());
    let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (size.cx * size.cy) as usize);
    // White text on black first: its brightness is then the coverage of the letters.
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0xFF_FFFF));
    for (text, top, height, weight) in [(title, 11.0, 15.0, 600), (detail, 31.0, 12.0, 400)] {
        let font = CreateFontW(
            -(height * scale) as i32, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0,
            w!("Segoe UI Variable Display"),
        );
        let before = SelectObject(dc, font.into());
        let mut area = RECT { left: (58.0 * scale) as i32, top: (top * scale) as i32, right: size.cx - (14.0 * scale) as i32, bottom: size.cy };
        DrawTextW(dc, &mut text.encode_utf16().collect::<Vec<_>>(), &mut area, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, before);
        let _ = DeleteObject(font.into());
    }
    let _ = GdiFlush(); // the letters must have arrived before the pixels are read
    SelectObject(dc, old);
    let accent = accent.map(|c| c as f32 / 255.0);
    for (i, p) in pixels.iter_mut().enumerate() {
        let (x, y) = ((i as i32 % size.cx) as f32 + 0.5, (i as i32 / size.cx) as f32 + 0.5);
        let text = (*p & 0xFF) as f32 / 255.0 * if y / scale < 31.0 { 1.0 } else { 0.68 };
        let [r, g, b, a] = panel(x / scale, y / scale, 1.0 / scale, accent);
        let channel = |c: f32| (((c + (1.0 - c) * text) * a * 255.0) as u32).min(255);
        *p = ((a * 255.0) as u32) << 24 | channel(r) << 16 | channel(g) << 8 | channel(b);
    }
    Ok((bitmap, pixels))
}

unsafe fn run(title: &str, detail: &str, look: &Look, replaced: &dyn Fn() -> bool) -> Result<()> {
    let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(monitor, &mut info);
    let (mut dpi, mut dpi_y) = (96, 96);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    let scale = dpi as f32 / 96.0;
    let size = size(scale);
    let at = POINT { x: info.rcMonitor.right - size.cx - (MARGIN * scale) as i32, y: info.rcMonitor.top + (MARGIN * scale) as i32 };

    let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let window = CreateWindowExW(style, w!("STATIC"), w!("Holistic"), WS_POPUP, at.x, at.y, size.cx, size.cy, None, None, None, None)?;
    let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
    let dc = CreateCompatibleDC(None);
    let result = draw(dc, title, detail, scale, look.accent).map(|(bitmap, _)| {
        let old = SelectObject(dc, bitmap.into());
        animate(window, dc, at, size, look.animate, replaced);
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
    });
    let _ = DeleteDC(dc);
    let _ = DestroyWindow(window);
    result
}

/// Moves and fades the finished picture; Windows' compositor does the drawing.
unsafe fn animate(window: HWND, dc: HDC, at: POINT, size: SIZE, moves: bool, replaced: &dyn Fn() -> bool) {
    let place = |shift: f32, alpha: f32| {
        let pos = POINT { x: at.x + (shift * size.cx as f32) as i32, y: at.y };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(window, None, Some(&pos), Some(&size), Some(dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
    };
    let pump = || {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, Some(window), 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    };
    let play = |length: Duration, frame: &dyn Fn(f32)| {
        let start = Instant::now();
        while moves && start.elapsed() < length {
            frame(start.elapsed().as_secs_f32() / length.as_secs_f32());
            pump();
            // One step per screen refresh.
            if DwmFlush().is_err() {
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    };
    place(0.3, 0.0);
    let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
    play(ENTER, &|t| {
        // A spring that runs slightly past its target and settles.
        let s = 1.0 - (-6.5 * t).exp() * (7.0 * t).cos();
        place(0.3 * (1.0 - s), t * 2.5);
    });
    place(0.0, 1.0);
    let until = Instant::now() + HOLD;
    while Instant::now() < until && !replaced() {
        pump();
        std::thread::sleep(Duration::from_millis(40));
    }
    play(LEAVE, &|t| place(0.25 * t * t, 1.0 - t));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_is_opaque_inside_and_clear_outside() {
        let at = |x, y| panel(x, y, 1.0, [0.5, 0.75, 1.0]);
        assert_eq!(at(0.5, 0.5)[3], 0.0); // the corner is cut off
        assert!(at(WIDTH / 2.0, HEIGHT / 2.0)[3] > 0.9);
        assert_eq!(at(18.0, 18.0)[..3], [0.5, 0.75, 1.0]);
        assert!(at(28.5, 35.0)[2] < 0.2); // the tick
    }

    /// Writes the picture as raw BGRA to HOLISTIC_TEST_OUT, 496×120, to look at without putting it on the screen.
    #[test]
    #[ignore]
    fn banner_picture() {
        let out = std::env::var("HOLISTIC_TEST_OUT").expect("HOLISTIC_TEST_OUT");
        unsafe {
            let dc = CreateCompatibleDC(None);
            let (_, pixels) = draw(dc, "Clipped 31s", "Wuthering Waves", 2.0, [124, 192, 255]).unwrap();
            std::fs::write(out, pixels.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        }
    }

    /// Shows the banner in the top right corner for three seconds.
    #[test]
    #[ignore]
    fn real_banner() {
        show("Clipped 31s".into(), "Wuthering Waves".into(), Look { accent: [124, 192, 255], animate: true });
        std::thread::sleep(ENTER + HOLD + LEAVE + Duration::from_millis(300));
    }
}
