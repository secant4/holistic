//! Tray icon and headless mode. Closing the window destroys it, WebView2 processes included; the core process,
//! the replay buffer, recordings, exports and hotkeys carry on. The window is built again when it is needed.
use crate::{crash::journal, modules::capture, open_window, paths, set_backdrop, state::AppState};
use std::{
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    menu::{CheckMenuItem, CheckMenuItemBuilder, MenuBuilder, MenuItem, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WebviewWindow, Wry,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWNORMAL, WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

struct Items {
    icon: TrayIcon,
    replay: CheckMenuItem<Wry>,
    clip: MenuItem<Wry>,
    record: MenuItem<Wry>,
    eco: CheckMenuItem<Wry>,
}

/// Opening and closing take turns, so a double click cannot build two windows. Remembers where the window was.
#[derive(Default)]
struct Turn(Mutex<Option<WINDOWPLACEMENT>>);

fn placement(w: &WebviewWindow) -> Option<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(w.hwnd().ok()?, &mut p) }.ok()?;
    // It may be minimised right now, but should not come back that way.
    let maximized = p.showCmd == SW_SHOWMAXIMIZED.0 as u32 || p.flags.contains(WPF_RESTORETOMAXIMIZED);
    p.showCmd = if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }.0 as u32;
    Some(p)
}

/// Waits for the page's answer while the window is about to close.
#[derive(Default)]
pub struct Closing(Mutex<Option<mpsc::Sender<()>>>);

/// The page has written everything it had.
#[tauri::command]
pub fn window_saved(closing: State<Closing>) {
    if let Some(answer) = closing.0.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = answer.send(());
    }
}

/// Lets the open window save its work; the editor otherwise does so a moment after each change. A game may be using the
/// whole processor right now, so wait for the answer, but not for a page that hangs.
fn save_work(app: &AppHandle) {
    if app.get_webview_window("main").is_none() {
        return;
    }
    let (answer, saved) = mpsc::channel();
    *app.state::<Closing>().0.lock().unwrap_or_else(|e| e.into_inner()) = Some(answer);
    let _ = app.emit("app://closing", ());
    let _ = saved.recv_timeout(Duration::from_secs(3));
}

/// End the program.
pub fn quit(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        save_work(&app);
        app.exit(0);
    });
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItemBuilder::with_id("open", "Open Holistic").build(app)?;
    let replay = CheckMenuItemBuilder::with_id("replay", "Replay buffer").build(app)?;
    let clip = MenuItemBuilder::with_id("clip", "Save replay").build(app)?;
    let record = MenuItemBuilder::with_id("record", "Start recording").build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit").build(app)?;
    let eco = CheckMenuItemBuilder::with_id("eco", "Eco Mode").build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&open)
        .separator()
        .items(&[&replay, &clip, &record])
        .separator()
        .item(&eco)
        .separator()
        .item(&quit)
        .build()?;
    let mut icon = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show(app),
            "quit" => self::quit(app),
            "eco" => toggle_eco(app),
            id => capture::from_tray(app, id),
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(t.app_handle());
            }
        });
    if let Some(image) = app.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    let icon = icon.build(app)?;
    app.manage(Turn::default());
    app.manage(Closing::default());
    app.manage(Items { icon, replay, clip, record, eco });
    sync(app);
    Ok(())
}

/// The same switch as in the header and in Settings. An open window is told through `app://settings`.
fn toggle_eco(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let old = state.settings();
        let mut new = old.clone();
        new.general.eco_mode = !old.general.eco_mode;
        match state.set_settings(new) {
            Ok(()) => drop(crate::apply(&app, Some(&old))),
            Err(e) => drop(app.emit("app://error", e.to_string())),
        }
        let _ = app.emit("app://settings", state.settings());
        sync(&app); // the system has already flipped the tick, also when saving failed
    });
}

/// Bring the menu and the tooltip in line with the recorder and the settings. Never waits for the main thread.
pub fn sync(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (Some(items), state) = (handle.try_state::<Items>(), handle.state::<AppState>()) else { return };
        let settings = state.settings();
        let on = settings.modules.capture;
        let _ = items.eco.set_checked(settings.general.eco_mode);
        let (armed, recording) = state.capture.flags();
        let seconds = settings.capture.replay_seconds;
        let _ = items.replay.set_checked(armed);
        let _ = items.replay.set_enabled(on);
        let _ = items.clip.set_text(format!("Save last {seconds} s"));
        let _ = items.clip.set_enabled(armed);
        let _ = items.record.set_text(if recording { "Stop recording" } else { "Start recording" });
        let _ = items.record.set_enabled(on);
        let _ = items.icon.set_tooltip(Some(match (recording, armed) {
            (true, true) => "Holistic: recording, replay buffer on",
            (true, false) => "Holistic: recording",
            (false, true) => "Holistic: replay buffer on",
            _ => "Holistic",
        }));
    });
}

/// Focus the window, building it first if it is gone. Runs on its own thread: creating a WebView2 window from an
/// event handler would wait for the very thread it blocks.
pub fn show(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let turn = app.state::<Turn>();
        let place = turn.0.lock().unwrap_or_else(|e| e.into_inner());
        if app.get_webview_window("main").is_none() {
            let state = app.state::<AppState>();
            state.set_hidden(false); // the page reads the policy as soon as it loads
            if let Err(e) = open_window(&app) {
                state.set_hidden(true);
                eprintln!("window: {e}");
                return;
            }
            set_backdrop(&app);
            let hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok());
            if let (Some(p), Some(h)) = (place.as_ref(), hwnd.filter(|_| !paths::offscreen())) {
                let _ = unsafe { SetWindowPlacement(h, p) };
            }
        }
        if let Some(w) = app.get_webview_window("main").filter(|_| !paths::offscreen()) {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    });
}

/// Destroy the window and keep running.
pub fn hide(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let turn = app.state::<Turn>();
        let mut place = turn.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(w) = app.get_webview_window("main") else { return };
        *place = placement(&w);
        save_work(&app);
        app.state::<AppState>().set_hidden(true);
        let _ = w.destroy();
        journal::note("Window closed to the tray", "");
    });
}

/// Replaces a window whose page is gone for good. There is nothing left in it to save.
pub fn rebuild(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        {
            let turn = app.state::<Turn>();
            let mut place = turn.0.lock().unwrap_or_else(|e| e.into_inner());
            let Some(w) = app.get_webview_window("main") else { return };
            *place = placement(&w);
            app.state::<AppState>().set_hidden(true); // without any window Holistic would otherwise quit
            let _ = w.destroy();
            let deadline = Instant::now() + Duration::from_secs(5);
            while app.get_webview_window("main").is_some() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        show(&app);
    });
}
