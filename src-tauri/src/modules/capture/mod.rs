mod audio;
pub mod backend;
mod banner;
mod chime;
mod ffmpeg_backend;
mod machine;
mod preflight;
mod ring;
mod sources;

use crate::{
    crash,
    error::{AppError, Result},
    ffmpeg, foreground,
    modules::snapback::origin::{Origin, Watch},
    paths,
    state::{free_gb, safe_name, unique_path, AppState},
    tray,
};
use backend::{CaptureBackend, CaptureSource, ReplayInfo};
use machine::{next, RecEvent, RecState};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Below this, starting a recording is refused outright.
const HARD_MIN_FREE_GB: f64 = 1.0;
/// A game changing the resolution ends the capture underneath. Start again this often before giving up.
const REPLAY_RETRIES: u32 = 5;
/// Seconds the window has to be out of sight during a capture before it is closed to the tray.
const FREE_WINDOW_AFTER: u32 = 10;
/// Seconds before each look at the replay buffer after a start that should switch it on.
const ARM_AFTER: [u64; 5] = [0, 5, 10, 20, 30];
/// How many of those wait for the chosen encoder at sign-in, before the next best one will do.
const WAIT_FOR_ENCODER: usize = 3;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureStatus {
    state: RecState,
    started_ms: Option<i64>,
    replay_armed: bool,
    backend: &'static str,
    encoder: String,
    error: Option<String>,
    low_space: bool,
}

#[derive(Default)]
struct Inner {
    status: CaptureStatus,
    path: Option<PathBuf>,
    backend: Option<Arc<dyn CaptureBackend>>,
    recording_since: Option<Instant>,
}

/// A saved replay, for the "Clipped 30s" message. Mirrors `ClipSaved` in ipc.ts.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipSaved {
    path: String,
    seconds: f64,
    /// Empty unless a game was being played.
    game: String,
    /// The message is already on screen, outside the window.
    shown: bool,
}

#[derive(Default)]
pub struct CaptureManager {
    inner: Mutex<Inner>,
    /// Serialises start/stop/arm so a hotkey and a click cannot interleave.
    op: Mutex<()>,
    monitoring: AtomicBool,
    /// The user or a shutdown has decided about the replay buffer, so the start leaves it alone.
    decided: AtomicBool,
    /// Which programs were in front during the capture.
    watch: Mutex<Watch>,
}

impl CaptureManager {
    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.inner.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn step(&self, e: RecEvent) -> Result<()> {
        self.with(|i| {
            i.status.state = next(i.status.state, e)
                .ok_or_else(|| AppError::msg(format!("Recorder is busy ({:?})", i.status.state).to_lowercase()))?;
            Ok(())
        })
    }

    /// The file currently being written, which the indexer must leave alone.
    pub fn current_path(&self) -> Option<PathBuf> {
        self.with(|i| i.path.clone())
    }

    pub fn active(&self) -> bool {
        self.with(|i| i.status.state == RecState::Recording || i.status.replay_armed)
    }

    /// From the click on record until the file is complete.
    pub fn recording_or_about_to(&self) -> bool {
        self.with(|i| matches!(i.status.state, RecState::Starting | RecState::Recording | RecState::Stopping))
    }

    /// Replay buffer armed, recording running.
    pub fn flags(&self) -> (bool, bool) {
        self.with(|i| (i.status.replay_armed, i.status.state == RecState::Recording))
    }

    pub fn replay_info(&self) -> Option<ReplayInfo> {
        self.with(|i| i.backend.clone())?.replay_info()
    }

    /// Costs two Win32 calls, and a look at the disk when the program in front is a new one.
    fn look(&self) {
        if let Some(f) = foreground::front() {
            self.watch.lock().unwrap_or_else(|e| e.into_inner()).see(&f, Instant::now());
        }
    }

    fn origin(&self, window: Duration) -> Origin {
        self.look();
        self.watch.lock().unwrap_or_else(|e| e.into_inner()).pick(window, Instant::now())
    }

    fn current_backend(&self) -> Result<Arc<dyn CaptureBackend>> {
        self.with(|i| i.backend.clone()).ok_or_else(|| AppError::msg("Nothing is being captured"))
    }
}

fn publish(app: &AppHandle) -> CaptureStatus {
    let s = app.state::<AppState>().capture.with(|i| i.status.clone());
    let _ = app.emit("capture://status", &s);
    tray::sync(app);
    s
}

/// The engine in use stays put while it is active; otherwise start fresh from the current settings.
fn select_backend(state: &AppState) -> Result<Arc<dyn CaptureBackend>> {
    if state.capture.active() {
        return state.capture.current_backend();
    }
    let cfg = state.settings().capture;
    let probe = state.require_ffmpeg()?;
    let encoder = ffmpeg::resolve_encoder(&cfg.encoder, &probe).unwrap_or_default();
    let backend: Arc<dyn CaptureBackend> = Arc::new(ffmpeg_backend::FfmpegBackend::new(probe));
    state.capture.with(|i| {
        (i.status.backend, i.status.encoder) = (backend.id(), encoder);
        i.backend = Some(backend.clone());
    });
    Ok(backend)
}

fn output_file(dir: &str, prefix: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    Ok(unique_path(&Path::new(dir).join(format!("{prefix}_{stamp}.mp4"))))
}

fn check_space(state: &AppState, dir: &str) -> Result<()> {
    let Some(free) = free_gb(Path::new(dir)) else { return Ok(()) };
    state.capture.with(|i| i.status.low_space = free < state.settings().paths.min_free_gb as f64);
    if free < HARD_MIN_FREE_GB {
        return Err(AppError::msg(format!("Only {free:.1} GB free in {dir}")));
    }
    Ok(())
}

pub fn start(app: &AppHandle) -> Result<CaptureStatus> {
    let state = app.state::<AppState>();
    state.require("capture")?;
    let _op = state.capture.op.lock().unwrap_or_else(|e| e.into_inner());
    state.capture.step(RecEvent::Start)?;
    publish(app);
    let cfg = state.settings();
    let result = (|| {
        check_space(&state, &cfg.paths.recordings)?;
        let backend = select_backend(&state)?;
        let out = output_file(&cfg.paths.recordings, "Recording")?;
        state.capture.with(|i| i.path = Some(out.clone()));
        backend.start_recording(&cfg.capture, &out)
    })();
    match result {
        Ok(()) => {
            state.capture.step(RecEvent::Started)?;
            state.capture.with(|i| {
                i.status.started_ms = Some(crate::state::now_ms());
                i.status.error = None;
                i.recording_since = Some(Instant::now());
            });
            monitor(app);
            Ok(publish(app))
        }
        Err(e) => {
            fail(app, &e.to_string());
            Err(e)
        }
    }
}

pub fn stop(app: &AppHandle) -> Result<CaptureStatus> {
    let state = app.state::<AppState>();
    let _op = state.capture.op.lock().unwrap_or_else(|e| e.into_inner());
    state.capture.step(RecEvent::Stop)?;
    publish(app);
    let result = state.capture.current_backend().and_then(|b| b.stop_recording());
    if let Err(e) = result {
        fail(app, &e.to_string());
        return Err(e);
    }
    state.capture.step(RecEvent::Stopped)?;
    let path = state.capture.with(|i| {
        i.status.started_ms = None;
        i.path.take()
    });
    file_ready(app, path);
    Ok(publish(app))
}

fn fail(app: &AppHandle, error: &str) {
    let state = app.state::<AppState>();
    let _ = state.capture.step(RecEvent::Fail);
    let path = state.capture.with(|i| {
        i.status.started_ms = None;
        i.status.error = Some(error.to_string());
        i.path.take()
    });
    // Nothing was captured: do not leave an empty file behind.
    if let Some(p) = path.filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() == 0)) {
        let _ = std::fs::remove_file(p);
    }
    publish(app);
}

pub fn set_replay(app: &AppHandle, on: bool) -> Result<CaptureStatus> {
    let state = app.state::<AppState>();
    let _op = state.capture.op.lock().unwrap_or_else(|e| e.into_inner());
    if on {
        state.require("capture")?;
        select_backend(&state)?.start_replay(&state.settings().capture)?;
    } else if let Ok(b) = state.capture.current_backend() {
        b.stop_replay();
    }
    state.capture.with(|i| {
        i.status.replay_armed = on;
        i.status.error = None;
    });
    if on {
        monitor(app);
    }
    Ok(publish(app))
}

/// The chosen encoder works here and, on a graphics card, gets its frames without a copy.
fn encoder_ready(state: &AppState) -> bool {
    let wanted = state.settings().capture.encoder;
    let Ok(p) = state.require_ffmpeg() else { return false };
    ffmpeg::resolve_encoder(&wanted, &p).is_some_and(|e| {
        let fed = p.gpu_grabs.iter().any(|g| g.feeds(&e));
        if wanted == ffmpeg::AUTO { fed } else { e == wanted && (fed || !ffmpeg::on_gpu(&e)) }
    })
}

/// Switches the replay buffer on without a click, if the user wants that. Right after signing in, the graphics driver, a
/// display or a USB microphone may not be there yet, or go away once more, so this looks again for about a minute.
pub fn arm_on_start(app: &AppHandle, signing_in: bool) {
    let s = app.state::<AppState>().settings();
    if !s.modules.capture || !s.capture.replay_on_start {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if crash::hold_capture(&app) {
            if signing_in {
                tray::show(&app); // the page tells why, and that the buffer is off
            }
            return;
        }
        let state = app.state::<AppState>();
        let mut problem = None;
        for (i, seconds) in ARM_AFTER.into_iter().enumerate() {
            std::thread::sleep(Duration::from_secs(seconds));
            if state.capture.decided.load(Ordering::SeqCst) {
                return;
            }
            if state.capture.flags().0 {
                continue;
            }
            // What was found too early would otherwise keep the GPU out of it until the next start.
            if signing_in && i < WAIT_FOR_ENCODER && !encoder_ready(&state) {
                state.forget_ffmpeg();
                continue;
            }
            problem = set_replay(&app, true).err();
            if problem.is_some() {
                state.forget_ffmpeg();
            }
        }
        // Nobody would notice a buffer that is off until a clip is missing, so open the window, which says why.
        if let Some(e) = problem.filter(|_| !state.capture.flags().0) {
            report(&app, Err(e));
            tray::show(&app);
        }
    });
}

/// Renames a finished recording after the game in it. Another program may hold the file; then it keeps its name.
fn name_after_game(path: PathBuf, origin: &Origin) -> PathBuf {
    let old = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let Some(rest) = old.strip_prefix("Recording_").filter(|_| !origin.game.is_empty()) else { return path };
    let new = unique_path(&path.with_file_name(format!("{}_{rest}", safe_name(&origin.game))));
    if std::fs::rename(&path, &new).is_ok() { new } else { path }
}

/// The chime and the message. Both also work without a window, which is the normal case in a game.
fn confirm(app: &AppHandle, path: &Path, seconds: f64, origin: &Origin) {
    let state = app.state::<AppState>();
    let s = state.settings();
    if s.sound.enabled && s.sound.chime && !paths::offscreen() {
        chime::play(s.sound.volume as f32 / 100.0);
    }
    // In front of Holistic itself, the page shows the message in its own style.
    let own = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
    let shown = s.capture.clip_banner && !own && !paths::offscreen();
    if shown {
        let detail = if origin.game.is_empty() { "Saved to your library" } else { &origin.game };
        let look = banner::Look { accent: s.appearance.accent_rgb(), animate: state.policy().animations };
        banner::show(format!("Clipped {seconds:.0}s"), detail.to_string(), look);
    }
    let _ = app.emit("capture://clip", ClipSaved { path: path.to_string_lossy().into_owned(), seconds, game: origin.game.clone(), shown });
}

pub fn save_clip(app: &AppHandle) -> Result<String> {
    let state = app.state::<AppState>();
    state.require("capture")?;
    if !state.capture.with(|i| i.status.replay_armed) {
        return Err(AppError::msg("Turn on the replay buffer first"));
    }
    let cfg = state.settings();
    let origin = state.capture.origin(Duration::from_secs(cfg.capture.replay_seconds as u64));
    let name = if origin.game.is_empty() { "Clip".to_string() } else { safe_name(&origin.game) };
    let out = output_file(&cfg.paths.clips, &name)?;
    let seconds = state.capture.current_backend()?.save_replay(&out)?;
    confirm(app, &out, seconds, &origin);
    crate::modules::snapback::index_soon(app, out.clone(), origin);
    Ok(out.to_string_lossy().into_owned())
}

/// A recording is complete: say so, and add it to the library.
fn file_ready(app: &AppHandle, path: Option<PathBuf>) {
    let Some(path) = path else { return };
    let capture = &app.state::<AppState>().capture;
    let since = capture.with(|i| i.recording_since.take());
    let origin = since.map(|t| capture.origin(t.elapsed())).unwrap_or_default();
    let path = name_after_game(path, &origin);
    let _ = app.emit("capture://file", path.to_string_lossy());
    crate::modules::snapback::index_soon(app, path, origin);
}

/// Close the window to the tray once nobody has been able to see it for a while. It costs several times what the
/// replay buffer does, and a game can use that memory.
fn free_window(app: &AppHandle, unseen: &mut u32) {
    let state = app.state::<AppState>();
    let window = app.get_webview_window("main");
    let out_of_sight = window.and_then(|w| w.hwnd().ok()).is_some_and(|h| state.hidden() || foreground::covers(h));
    *unseen = if out_of_sight && state.settings().general.free_window_in_game { *unseen + 1 } else { 0 };
    if *unseen == FREE_WINDOW_AFTER {
        tray::hide(app);
    }
}

/// Watches the capture processes, and only exists while something is being captured.
fn monitor(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.capture.monitoring.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let _w = state.metrics.worker("capture");
        let (mut ticks, mut unseen) = (0u32, 0u32);
        let (mut retries, mut retried, mut why) = (0, Instant::now(), String::new());
        loop {
            std::thread::sleep(Duration::from_secs(1));
            // Never judge health in the middle of a start or stop.
            let Ok(_op) = state.capture.op.try_lock() else { continue };
            if !state.capture.active() {
                state.capture.watch.lock().unwrap_or_else(|e| e.into_inner()).clear();
                state.capture.monitoring.store(false, Ordering::SeqCst);
                return;
            }
            state.capture.look();
            free_window(&app, &mut unseen);
            let Ok(backend) = state.capture.current_backend() else { continue };
            let health = backend.health_check();
            let (recording, armed) = state.capture.with(|i| (i.status.state == RecState::Recording, i.status.replay_armed));
            if retried.elapsed() > Duration::from_secs(60) {
                retries = 0;
            }
            if let Some(e) = &health.error {
                why.clone_from(e);
            }
            if armed && !health.replay_alive && retries < REPLAY_RETRIES {
                (retries, retried) = (retries + 1, Instant::now());
                if let Err(e) = backend.start_replay(&state.settings().capture) {
                    why = e.to_string(); // and again next second
                }
            } else if armed && !health.replay_alive {
                backend.stop_replay();
                state.capture.with(|i| {
                    i.status.replay_armed = false;
                    i.status.error = Some(format!("Replay buffer stopped: {why}"));
                });
                publish(&app);
            }
            if recording && !health.recording_alive {
                let _ = backend.stop_recording();
                let file = state.capture.current_path();
                fail(&app, &format!("Recording stopped: {why}"));
                file_ready(&app, file.filter(|p| p.is_file()));
            }
            ticks += 1;
            if ticks.is_multiple_of(15) && recording {
                let before = state.capture.with(|i| i.status.low_space);
                let _ = check_space(&state, &state.settings().paths.recordings);
                if before != state.capture.with(|i| i.status.low_space) {
                    publish(&app);
                }
            }
        }
    });
}

/// Finish files cleanly; used when the module is disabled and on exit.
pub fn shutdown(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.capture.decided.store(true, Ordering::SeqCst);
    if state.capture.with(|i| i.status.state == RecState::Recording) {
        let _ = stop(app);
    }
    if state.capture.with(|i| i.status.replay_armed) {
        let _ = set_replay(app, false);
    }
}

/// Re-register global hotkeys from settings. Returns a message per hotkey that could not be taken.
pub fn sync_hotkeys(app: &AppHandle) -> Vec<String> {
    let state = app.state::<AppState>();
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let s = state.settings();
    if !s.modules.capture {
        return vec![];
    }
    let mut problems = vec![];
    type Action = fn(&AppHandle);
    let actions: [(&str, Action); 2] = [
        (&s.hotkeys.record, |app| {
            let recording = app.state::<AppState>().capture.with(|i| i.status.state == RecState::Recording);
            report(app, if recording { stop(app).map(drop) } else { start(app).map(drop) });
        }),
        (&s.hotkeys.clip, |app| report(app, save_clip(app).map(drop))),
    ];
    for (keys, action) in actions {
        if keys.trim().is_empty() {
            continue;
        }
        let result = shortcuts.on_shortcut(keys, move |app, _, e| {
            if e.state == ShortcutState::Pressed {
                let app = app.clone();
                std::thread::spawn(move || action(&app));
            }
        });
        if let Err(e) = result {
            let taken = e.to_string().contains("already registered");
            problems.push(if taken { format!("Another program already uses {keys}") } else { format!("{keys} does not work as a hotkey") });
        }
    }
    problems
}

/// Shown at once if the window is open. The status keeps it for when it is opened next.
fn report(app: &AppHandle, r: Result<()>) {
    if let Err(e) = r {
        let _ = app.emit("app://error", e.to_string());
        app.state::<AppState>().capture.with(|i| i.status.error = Some(e.to_string()));
        publish(app);
    }
}

/// Tray menu commands. Unlike a hotkey in a game, a failure here may open the window to explain itself.
pub fn from_tray(app: &AppHandle, id: &str) {
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        let capture = &app.state::<AppState>().capture;
        let (armed, recording) = capture.flags();
        let result = match id.as_str() {
            "replay" => {
                capture.decided.store(true, Ordering::SeqCst);
                set_replay(&app, !armed).map(drop)
            }
            "clip" => save_clip(&app).map(drop),
            "record" if recording => stop(&app).map(drop),
            "record" => start(&app).map(drop),
            _ => Ok(()),
        };
        if result.is_err() {
            report(&app, result);
            tray::show(&app);
        }
    });
}

#[tauri::command(async)]
pub fn capture_sources(state: State<AppState>) -> Result<Vec<CaptureSource>> {
    state.require("capture")?;
    match state.capture.current_backend() {
        Ok(b) => b.list_sources(),
        Err(_) => Ok(sources::list()),
    }
}

#[derive(Serialize)]
pub struct AudioDevices {
    desktop: Vec<audio::Endpoint>,
    mic: Vec<audio::Endpoint>,
}

#[tauri::command(async)]
pub fn capture_audio_devices() -> Result<AudioDevices> {
    Ok(AudioDevices { desktop: audio::endpoints(audio::Kind::Desktop)?, mic: audio::endpoints(audio::Kind::Mic)? })
}

/// `fresh` looks for FFmpeg and tests the encoders again instead of using the last result.
#[tauri::command(async)]
pub fn capture_preflight(state: State<AppState>, fresh: bool) -> Result<Vec<preflight::Check>> {
    state.require("capture")?;
    if fresh {
        state.forget_ffmpeg();
    }
    let probe = state.require_ffmpeg();
    Ok(preflight::run(&state.settings(), probe.as_deref().map_err(|e| e.to_string())))
}

/// Runs winget in its own console window, where the user sees and accepts its prompts. Returns when it closes.
#[tauri::command(async)]
pub fn capture_install_ffmpeg() -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    let status = std::process::Command::new("cmd")
        .raw_arg("/c \"title Install FFmpeg & winget install --id Gyan.FFmpeg --exact --source winget || pause\"")
        .creation_flags(CREATE_NEW_CONSOLE)
        .status()?;
    // After a failure `pause` has already shown the reason; the caller checks again either way.
    if status.success() { Ok(()) } else { Err(AppError::msg("The FFmpeg installer did not finish")) }
}

#[tauri::command]
pub fn capture_status(state: State<AppState>) -> CaptureStatus {
    state.capture.with(|i| i.status.clone())
}

#[tauri::command(async)]
pub fn capture_start(app: AppHandle) -> Result<CaptureStatus> {
    start(&app)
}

#[tauri::command(async)]
pub fn capture_stop(app: AppHandle) -> Result<CaptureStatus> {
    stop(&app)
}

#[tauri::command(async)]
pub fn capture_set_replay(app: AppHandle, on: bool) -> Result<CaptureStatus> {
    app.state::<AppState>().capture.decided.store(true, Ordering::SeqCst);
    set_replay(&app, on)
}

#[tauri::command(async)]
pub fn capture_save_clip(app: AppHandle) -> Result<String> {
    save_clip(&app)
}
