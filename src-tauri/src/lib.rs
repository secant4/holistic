mod autostart;
mod clipboard;
mod crash;
mod db;
mod eco;
mod error;
mod ffmpeg;
mod foreground;
mod modules;
mod paths;
mod process;
mod settings;
mod state;
mod telemetry;
mod tray;
mod update;

use error::Result;
use modules::{capture, deskctrl, editor, froobies, snapback};
use serde::Serialize;
use settings::Settings;
use state::AppState;
use std::path::Path;
use tauri::{
    window::{Effect, EffectsBuilder},
    AppHandle, Emitter, Manager, RunEvent, State, Theme, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Boot {
    settings: Settings,
    policy: eco::Policy,
    /// Where the user was when the window was last closed to the tray. Empty on a fresh start.
    view: String,
}

#[tauri::command]
fn app_boot(state: State<AppState>) -> Boot {
    Boot { settings: state.settings(), policy: state.policy(), view: state.active_view() }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    settings: Settings,
    policy: eco::Policy,
    warnings: Vec<String>,
}

#[tauri::command(async)]
fn settings_save(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<Saved> {
    let old = state.settings();
    state.set_settings(settings.sanitized())?;
    let warnings = apply(&app, Some(&old));
    Ok(Saved { settings: state.settings(), policy: state.policy(), warnings })
}

/// Lets modules that are not on screen stop their work.
#[tauri::command(async)]
fn set_active_view(app: AppHandle, state: State<AppState>, view: String) -> Result<()> {
    if state.set_view(view) {
        let _ = app.emit("eco://policy", state.policy());
    }
    snapback::sync_watcher(&app)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnostics {
    version: &'static str,
    data_dir: String,
    cache_dir: String,
    hid_compiled: bool,
    ffmpeg: Option<ffmpeg::Probe>,
    ffmpeg_error: Option<String>,
    /// What "auto" stands for on this PC.
    auto_encoder: Option<String>,
    storage: Vec<Storage>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Storage {
    label: &'static str,
    path: String,
    free_gb: Option<f64>,
}

#[tauri::command(async)]
fn app_diagnostics(state: State<AppState>, reprobe: bool) -> Diagnostics {
    if reprobe {
        state.forget_ffmpeg();
    }
    let probe = state.require_ffmpeg();
    let p = state.settings().paths;
    let storage = [
        ("Recordings", p.recordings),
        ("Instant clips", p.clips),
        ("Exports", p.exports),
        ("Proxies", p.proxies),
        ("Archive", p.archive),
    ]
    .into_iter()
    .filter(|(_, path)| !path.is_empty())
    .map(|(label, path)| Storage { label, free_gb: state::free_gb(Path::new(&path)), path })
    .collect();
    Diagnostics {
        version: env!("CARGO_PKG_VERSION"),
        data_dir: paths::data_dir().to_string_lossy().into_owned(),
        cache_dir: paths::cache_dir().to_string_lossy().into_owned(),
        hid_compiled: cfg!(feature = "hid"),
        auto_encoder: probe.as_ref().ok().and_then(|p| ffmpeg::resolve_encoder(ffmpeg::AUTO, p)),
        ffmpeg_error: probe.as_ref().err().map(|e| e.to_string()),
        ffmpeg: probe.ok().map(|p| (*p).clone()),
        storage,
    }
}

#[derive(Serialize)]
struct System {
    os: String,
    arch: String,
}

fn os_name() -> String {
    let name = sysinfo::System::name().unwrap_or_else(|_| "Windows".into());
    let version = sysinfo::System::os_version().unwrap_or_default();
    format!("{name} {version}").trim().to_string()
}

/// For a problem report: which Windows this is, and nothing that tells who uses it.
#[tauri::command(async)]
fn app_system() -> System {
    System { os: os_name(), arch: std::env::consts::ARCH.to_string() }
}

/// Start or stop a background task. Aborting drops everything the task owns.
fn set_worker(app: &AppHandle, id: &'static str, on: bool, start: fn(AppHandle) -> tauri::async_runtime::JoinHandle<()>) {
    let state = app.state::<AppState>();
    let mut w = state.workers.lock().unwrap_or_else(|e| e.into_inner());
    match (on, w.contains_key(id)) {
        (true, false) => {
            w.insert(id, start(app.clone()));
        }
        (false, true) => {
            if let Some(h) = w.remove(id) {
                h.abort();
            }
        }
        _ => {}
    }
}

pub(crate) fn restart_desk_worker(app: &AppHandle) {
    let state = app.state::<AppState>();
    let start = |a| tauri::async_runtime::spawn(deskctrl::run(a));
    set_worker(app, "deskctrl", false, start);
    *state.active_profile.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = app.emit("desk://active", None::<String>);
    set_worker(app, "deskctrl", state.settings().modules.deskctrl && deskctrl::needs_worker(&state), start);
}

/// Bring every worker in line with the settings. `old` is None on startup.
fn apply(app: &AppHandle, old: Option<&Settings>) -> Vec<String> {
    let state = app.state::<AppState>();
    let s = state.settings();
    let mut warnings = vec![];
    if !s.modules.capture {
        capture::shutdown(app);
    }
    if !s.modules.editor {
        state.queue.cancel_all();
    }
    if old.is_none_or(|o| o.hotkeys != s.hotkeys || o.modules.capture != s.modules.capture) {
        warnings.extend(capture::sync_hotkeys(app));
    }
    if let Err(e) = snapback::sync_watcher(app) {
        warnings.push(e.to_string());
    }
    if old.is_some_and(|o| o.general.start_with_windows != s.general.start_with_windows) {
        if let Err(e) = autostart::set(s.general.start_with_windows) {
            warnings.push(e.to_string());
        }
    }
    if old.is_none_or(|o| o.modules.deskctrl != s.modules.deskctrl) {
        restart_desk_worker(app);
    }
    set_worker(app, "froobies", s.modules.froobies, |a| tauri::async_runtime::spawn(froobies::run(a)));
    let look = |s: &Settings| (s.general.eco_mode, s.general.transparency, s.appearance.theme.clone());
    if old.is_none_or(|o| look(o) != look(&s)) {
        set_backdrop(app);
    }
    editor::queue::pump(app); // the worker cap may have gone up
    let _ = app.emit("eco://policy", state.policy());
    tray::sync(app);
    warnings
}

/// What Windows draws behind the page. It turns plain while the window is in the background. Over a white window,
/// Acrylic gets as bright as rgb(146 146 146); the tints in `index.css` are made so that text stays readable on that.
fn set_backdrop(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (look, on) = (state.settings().appearance, state.policy().blur);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_theme(Some(if look.light() { Theme::Light } else { Theme::Dark }));
        let effect = match look.theme.as_str() {
            "liquid" | "aurora" => Effect::Acrylic,
            _ if look.light() => Effect::MicaLight,
            _ => Effect::MicaDark,
        };
        let _ = w.set_effects(on.then(|| EffectsBuilder::new().effect(effect).build()));
    }
}

/// Ask WebView2 to release caches while nobody is looking, and go back to normal on restore.
fn set_webview_memory(app: &AppHandle, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows::core::Interface;
    let Some(w) = app.get_webview_window("main") else { return };
    let level = if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
    let _ = w.with_webview(move |v| unsafe {
        // Older runtimes lack this interface; they simply keep their memory.
        if let Ok(core) = v.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
    });
}

fn open_window(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    let look = serde_json::json!({ "appearance": state.settings().appearance, "policy": state.policy() });
    let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .initialization_script(format!("window.__LOOK__ = {look};"))
        .title("Holistic")
        .inner_size(1320.0, 840.0)
        .min_inner_size(980.0, 620.0)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .center();
    if let Some(dir) = paths::sandbox_dir() {
        b = b.data_directory(dir.join("webview"));
        if paths::offscreen() {
            b = b.position(-20000.0, 0.0).focused(false).skip_taskbar(true);
        }
    }
    let window = b.build()?;
    crash::webview::watch(app, &window);
    crash::journal::note("Window opened", "");
    Ok(())
}

pub fn run() {
    let mut builder = tauri::Builder::default();
    if paths::sandbox_dir().is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|a| a == autostart::TRAY_ARG) {
                tray::show(app);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let db = db::Db::open(&paths::data_dir().join("holistic.db"))?;
            app.manage(crash::begin());
            // After an update the installer passes on how the old version was started, but the user is waiting for the window.
            let updated = update::just_installed(&db);
            let in_tray = !updated && std::env::args_os().any(|a| a == autostart::TRAY_ARG);
            app.manage(AppState::new(db));
            let handle = app.handle();
            let state = handle.state::<AppState>();
            let mut settings = state.settings();
            let on = autostart::check(settings.general.start_with_windows);
            if on != settings.general.start_with_windows {
                settings.general.start_with_windows = on;
                state.set_settings(settings)?;
            }
            tray::build(handle)?;
            if in_tray {
                state.set_hidden(true);
            } else {
                open_window(handle)?;
            }
            // Hotkey conflicts at startup are shown once the UI is listening.
            let warnings = apply(handle, None);
            app.manage(StartupWarnings(warnings));
            capture::arm_on_start(handle, in_tray);
            tauri::async_runtime::spawn(telemetry::run(handle.clone()));
            Ok(())
        })
        .on_window_event(|w, e| {
            let app = w.app_handle();
            let state = app.state::<AppState>();
            match e {
                WindowEvent::Resized(_) => {
                    let minimized = w.is_minimized().unwrap_or(false);
                    if minimized != state.hidden() {
                        set_webview_memory(app, minimized);
                        if state.set_hidden(minimized) {
                            let _ = app.emit("eco://policy", state.policy());
                        }
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    if state.settings().general.close_to_tray {
                        tray::hide(app);
                    } else {
                        tray::quit(app);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_boot,
            app_diagnostics,
            app_system,
            startup_warnings,
            settings_save,
            set_active_view,
            crash::crash_news,
            crash::crash_told,
            crash::crash_list,
            tray::window_saved,
            update::update_prepare,
            telemetry::telemetry_last,
            capture::capture_sources,
            capture::capture_audio_devices,
            capture::capture_preflight,
            capture::capture_install_ffmpeg,
            capture::capture_status,
            capture::capture_start,
            capture::capture_stop,
            capture::capture_set_replay,
            capture::capture_save_clip,
            editor::editor_import,
            editor::editor_make_proxy,
            editor::editor_export,
            editor::editor_jobs,
            editor::editor_cancel_job,
            editor::editor_clear_jobs,
            editor::editor_copy_export,
            editor::editor_reveal_export,
            editor::editor_list_projects,
            editor::editor_save_project,
            editor::editor_load_project,
            editor::editor_delete_project,
            snapback::snapback_list,
            snapback::snapback_rescan,
            snapback::snapback_update,
            snapback::snapback_rename,
            snapback::snapback_reveal,
            snapback::snapback_delete,
            snapback::snapback_archive,
            snapback::snapback_quick_trim,
            snapback::snapback_thumb,
            snapback::snapback_dirs,
            snapback::snapback_add_dir,
            snapback::snapback_toggle_dir,
            snapback::snapback_filters,
            snapback::snapback_save_filters,
            deskctrl::desk_battery,
            deskctrl::desk_probe,
            deskctrl::desk_apply,
            deskctrl::desk_open_app,
            deskctrl::desk_lights,
            deskctrl::desk_paint,
            deskctrl::desk_devices,
            deskctrl::desk_profiles,
            deskctrl::desk_active,
            deskctrl::desk_save,
            deskctrl::desk_delete,
            deskctrl::desk_read_file,
            deskctrl::desk_write_file,
            froobies::froobies_list,
            froobies::froobies_refresh,
            froobies::froobies_set_status,
            froobies::froobies_open,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start Holistic")
        .run(|app, e| match e {
            // No windows left, and nobody asked to quit: that is the tray mode.
            RunEvent::ExitRequested { code: None, api, .. } if app.state::<AppState>().hidden() => api.prevent_exit(),
            RunEvent::Exit => {
                capture::shutdown(app);
                crash::journal::end("");
            }
            _ => {}
        });
}

struct StartupWarnings(Vec<String>);

#[tauri::command]
fn startup_warnings(w: State<StartupWarnings>) -> Vec<String> {
    w.0.clone()
}
