pub mod hash;
pub mod index;
pub mod origin;

use crate::{
    error::{AppError, Result},
    ffmpeg::{self, Probe},
    process,
    state::{safe_name, unique_path, when_free, AppState},
};
use index::{ClipPatch, ClipRow, FileFacts};
use notify::{RecursiveMode, Watcher};
use origin::{Kind, Origin};
use std::{
    collections::HashSet,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Mutex,
    },
    time::{Duration, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

const EXTENSIONS: &[&str] = &["mp4", "mkv", "mov", "webm"];

#[derive(Default)]
pub struct Snapback {
    scanning: AtomicBool,
    rescan: AtomicBool,
    /// Dropping the watcher closes its channel, which ends the debounce thread.
    watcher: Mutex<Option<(Vec<String>, notify::RecommendedWatcher)>>,
    thumb_slot: Mutex<()>,
    /// Trims run one at a time, so two can never pick the same file name.
    trim_slot: Mutex<()>,
}

impl Snapback {
    pub fn trimming(&self) -> bool {
        matches!(self.trim_slot.try_lock(), Err(std::sync::TryLockError::WouldBlock))
    }
}

fn is_clip(p: &Path) -> bool {
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    !name.ends_with(".part.mp4") && name.rsplit_once('.').is_some_and(|(_, e)| EXTENSIONS.contains(&e))
}

fn millis(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

/// Capture and export folders are always part of the library.
pub fn sync_dirs(app: &AppHandle) -> Result<Vec<String>> {
    let state = app.state::<AppState>();
    let p = state.settings().paths;
    let dirs: Vec<String> = {
        let c = state.db.lock();
        for d in [&p.recordings, &p.clips, &p.exports, &p.archive].into_iter().filter(|d| !d.is_empty()) {
            c.execute("INSERT OR IGNORE INTO watch_dirs(path) VALUES(?1)", [d])?;
        }
        let mut q = c.prepare("SELECT path FROM watch_dirs WHERE enabled = 1 ORDER BY path")?;
        let rows = q.query_map([], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for d in &dirs {
        app.asset_protocol_scope().allow_directory(d, true)?;
    }
    app.asset_protocol_scope().allow_directory(crate::paths::thumbs_dir(), false)?;
    Ok(dirs)
}

/// Watch when the policy allows it: always normally, only while Snapback is open in Eco Mode.
pub fn sync_watcher(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let wanted = state.settings().modules.snapback
        && (state.policy().background_watchers || state.active_view() == "snapback");
    let dirs = if wanted { sync_dirs(app)? } else { vec![] };
    let mut slot = state.snapback.watcher.lock().unwrap_or_else(|e| e.into_inner());
    if !wanted {
        *slot = None;
        return Ok(());
    }
    if slot.as_ref().is_some_and(|(d, _)| *d == dirs) {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel::<PathBuf>();
    let events = app.clone();
    let mut w = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
        let Ok(e) = e else { return };
        if e.kind.is_access() {
            return;
        }
        // A running recording grows all the time; it is indexed once, when it is finished.
        let recording = events.state::<AppState>().capture.current_path();
        for p in e.paths.into_iter().filter(|p| is_clip(p) && recording.as_ref() != Some(p)) {
            let _ = tx.send(p);
        }
    })
    .map_err(|e| AppError::msg(e.to_string()))?;
    for d in dirs.iter().filter(|d| Path::new(d).is_dir()) {
        let _ = w.watch(Path::new(d), RecursiveMode::Recursive);
    }
    *slot = Some((dirs, w));
    drop(slot);
    let handle = app.clone();
    std::thread::spawn(move || {
        let state = handle.state::<AppState>();
        let _w = state.metrics.worker("snapback");
        while let Ok(first) = rx.recv() {
            let mut changed = HashSet::from([first]);
            // Let bursts (and files still being copied) settle.
            while let Ok(p) = rx.recv_timeout(Duration::from_millis(1500)) {
                changed.insert(p);
            }
            refresh(&handle, changed);
        }
    });
    request_scan(app);
    Ok(())
}

/// Bring just these files up to date. New ones come first, so a moved file is recognised before its old place counts
/// as missing.
fn refresh(app: &AppHandle, changed: HashSet<PathBuf>) {
    let state = app.state::<AppState>();
    if !state.settings().modules.snapback {
        return;
    }
    let ffprobe = state.require_ffmpeg().ok().and_then(|p| p.ffprobe.clone());
    let (present, gone): (Vec<_>, Vec<_>) = changed.into_iter().partition(|p| p.is_file());
    for p in &present {
        // One unreadable file must not stop the others; its next change tries again.
        let _ = index_file(&state, p, ffprobe.as_deref());
    }
    for p in &gone {
        let _ = index::mark_path_missing(&state.db.lock(), &p.to_string_lossy());
    }
    state.metrics.polled("snapback");
    let _ = app.emit("snapback://changed", ());
}

/// Add a file Holistic has just written, without looking at the rest of the library.
pub fn index_soon(app: &AppHandle, path: PathBuf, origin: Origin) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let _w = state.metrics.worker("snapback");
        let name = path.to_string_lossy().into_owned();
        refresh(&app, HashSet::from([path]));
        // After indexing, so it also holds when the folder watcher was quicker.
        if origin.kind != Kind::Unknown && index::set_origin(&state.db.lock(), &name, &origin).is_ok() {
            let _ = app.emit("snapback://changed", ());
        }
    });
}

/// Full look through the folders: at start, when folders change, or by hand. Never on a timer.
/// At most one scan runs; requests during a scan cause exactly one more.
pub fn request_scan(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.settings().modules.snapback {
        return;
    }
    state.snapback.rescan.store(true, Ordering::SeqCst);
    if state.snapback.scanning.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let _w = state.metrics.worker("snapback");
        loop {
            while state.snapback.rescan.swap(false, Ordering::SeqCst) {
                let _ = app.emit("snapback://scanning", true);
                if let Err(e) = scan(&app) {
                    let _ = app.emit("app://error", format!("Library scan: {e}"));
                }
                state.metrics.polled("snapback");
                let _ = app.emit("snapback://scanning", false);
                let _ = app.emit("snapback://changed", ());
            }
            state.snapback.scanning.store(false, Ordering::SeqCst);
            // A request that landed between the two lines above must not be lost.
            if !state.snapback.rescan.load(Ordering::SeqCst) || state.snapback.scanning.swap(true, Ordering::SeqCst) {
                return;
            }
        }
    });
}

fn scan(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let ffprobe = state.require_ffmpeg().ok().and_then(|p| p.ffprobe.clone());
    let busy = state.capture.current_path();
    for dir in sync_dirs(app)? {
        let files = walkdir::WalkDir::new(&dir).max_depth(6).into_iter().flatten();
        for e in files.filter(|e| e.file_type().is_file() && is_clip(e.path())) {
            if !state.settings().modules.snapback {
                return Ok(());
            }
            if busy.as_deref() != Some(e.path()) {
                // One unreadable file must not end the scan; it is retried next time.
                let _ = index_file(&state, e.path(), ffprobe.as_deref());
            }
        }
    }
    // Checking files can wait on a sleeping drive, so the database is not locked meanwhile.
    let paths = index::paths(&state.db.lock())?;
    let gone: HashSet<i64> = paths.into_iter().filter(|(_, p)| !Path::new(p).exists()).map(|(id, _)| id).collect();
    index::mark_missing(&state.db.lock(), &gone)?;
    if state.db.get_setting("snapback.origins")?.is_none() {
        index::guess_origins(&state.db.lock())?;
        state.db.set_setting("snapback.origins", "1")?;
    }
    Ok(())
}

fn index_file(state: &AppState, path: &Path, ffprobe: Option<&Path>) -> Result<()> {
    let meta = std::fs::metadata(path)?;
    let path_s = path.to_string_lossy().into_owned();
    let (size, modified) = (meta.len() as i64, millis(meta.modified()));
    if size == 0 || index::is_current(&state.db.lock(), &path_s, size, modified, ffprobe.is_some())? {
        return Ok(());
    }
    let facts = FileFacts {
        name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        path: path_s,
        size_bytes: size,
        modified_ms: modified,
        created_ms: match millis(meta.created()) {
            0 => modified,
            c => c.min(modified),
        },
        hash: hash::partial_hash(path)?,
        media: ffprobe.and_then(|f| ffmpeg::media_info(f, path).ok()),
    };
    index::upsert(&state.db.lock(), &facts, |p| Path::new(p).exists())?;
    Ok(())
}

fn clip(state: &AppState, id: i64) -> Result<ClipRow> {
    index::get(&state.db.lock(), id)?.ok_or_else(|| AppError::msg("That clip is no longer in the library"))
}

#[tauri::command(async)]
pub fn snapback_list(state: State<AppState>) -> Result<Vec<ClipRow>> {
    state.require("snapback")?;
    index::list(&state.db.lock())
}

#[tauri::command]
pub fn snapback_rescan(app: AppHandle) {
    request_scan(&app);
}

#[tauri::command(async)]
pub fn snapback_update(state: State<AppState>, id: i64, patch: ClipPatch) -> Result<ClipRow> {
    if patch.rating.is_some_and(|r| r > 5) {
        return Err(AppError::msg("Rating must be 0 to 5"));
    }
    index::patch(&mut state.db.lock(), id, &patch)?;
    clip(&state, id)
}

#[tauri::command(async)]
pub fn snapback_rename(state: State<AppState>, id: i64, name: String) -> Result<ClipRow> {
    let c = clip(&state, id)?;
    let name = safe_name(&name);
    let from = Path::new(&c.path);
    let to = from.with_file_name(format!("{name}.{}", from.extension().unwrap_or_default().to_string_lossy()));
    if to != from {
        // Changing only upper/lower case refers to the same file on Windows.
        if to.exists() && name.to_lowercase() != c.name.to_lowercase() {
            return Err(AppError::msg("A file with that name already exists"));
        }
        when_free(|| std::fs::rename(from, &to))?;
        index::set_path(&state.db.lock(), id, &to.to_string_lossy(), &name)?;
    }
    clip(&state, id)
}

#[tauri::command(async)]
pub fn snapback_reveal(app: AppHandle, state: State<AppState>, id: i64) -> Result<()> {
    app.opener().reveal_item_in_dir(clip(&state, id)?.path).map_err(|e| AppError::msg(e.to_string()))
}

/// Recycle Bin only. If Windows cannot recycle the file, nothing is deleted.
#[tauri::command(async)]
pub fn snapback_delete(app: AppHandle, state: State<AppState>, id: i64) -> Result<()> {
    let c = clip(&state, id)?;
    if Path::new(&c.path).exists() {
        // The Recycle Bin API reports locks vaguely, so wait for the file to be free first.
        when_free(|| std::fs::OpenOptions::new().read(true).share_mode(0).open(&c.path).map(drop))?;
        trash::delete(&c.path).map_err(|e| AppError::msg(format!("Could not move to the Recycle Bin: {e}")))?;
    }
    index::remove(&state.db.lock(), id)?;
    let _ = app.emit("snapback://changed", ());
    Ok(())
}

/// Move to the archive folder, usually on another drive. The original goes only after the copy checks out.
#[tauri::command(async)]
pub fn snapback_archive(state: State<AppState>, id: i64) -> Result<ClipRow> {
    let dir = state.settings().paths.archive;
    if dir.is_empty() {
        return Err(AppError::msg("Choose an archive folder in Settings › Storage first"));
    }
    let c = clip(&state, id)?;
    let from = PathBuf::from(&c.path);
    if from.starts_with(&dir) {
        return Err(AppError::msg("This clip is already archived"));
    }
    std::fs::create_dir_all(&dir)?;
    let to = unique_path(&Path::new(&dir).join(from.file_name().unwrap_or_default()));
    if when_free(|| std::fs::rename(&from, &to)).is_err() {
        let part = to.with_extension("part.mp4");
        let copied = std::fs::copy(&from, &part)
            .map_err(AppError::from)
            .and_then(|_| Ok(hash::partial_hash(&from)? == hash::partial_hash(&part)?));
        if !matches!(copied, Ok(true)) {
            let _ = std::fs::remove_file(&part);
            return Err(copied.err().unwrap_or_else(|| AppError::msg("The copy did not match; the original was kept")));
        }
        std::fs::rename(&part, &to)?;
        // Point the index at the copy before removing the original.
        index::set_path(&state.db.lock(), id, &to.to_string_lossy(), &c.name)?;
        when_free(|| std::fs::remove_file(&from))?;
    }
    let name = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    index::set_path(&state.db.lock(), id, &to.to_string_lossy(), &name)?;
    clip(&state, id)
}

/// Mirrors `TrimUpdate` in ipc.ts.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TrimUpdate {
    clip_id: i64,
    state: &'static str,
    progress: f64,
    name: Option<String>,
    error: Option<String>,
}

fn trim_args(from: &Path, in_ms: i64, out_ms: i64, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-y", "-v", "error", "-progress", "pipe:1", "-stats_period", "0.1"].map(String::from).to_vec();
    // Before -i, both times refer to the source file and FFmpeg jumps straight to the start.
    a.extend(["-ss".into(), ffmpeg::secs(in_ms), "-to".into(), ffmpeg::secs(out_ms), "-i".into(), from.to_string_lossy().into_owned()]);
    a.extend(["-map", "0:v:0", "-map", "0:a?", "-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"].map(String::from));
    a.push(out.to_string_lossy().into_owned());
    a
}

/// Writes next to the source. The final name only ever holds a finished file.
fn trim(probe: &Probe, from: &Path, in_ms: i64, out_ms: i64, tick: impl FnMut(f64)) -> Result<PathBuf> {
    let out = from.with_file_name(format!("{}_trim.mp4", from.file_stem().unwrap_or_default().to_string_lossy()));
    let part = out.with_extension("part.mp4");
    let args = trim_args(from, in_ms, out_ms, &part);
    let done = ffmpeg::run(&probe.ffmpeg, &args, out_ms - in_ms, "snapback", &AtomicBool::new(false), tick);
    let out = unique_path(&out);
    done.and_then(|()| Ok(std::fs::rename(&part, &out)?)).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    Ok(out)
}

/// Lossless: cuts on keyframes, so the start can land slightly early. Writes a new file and adds it to the library.
/// Returns once a worker has the job; `snapback://trim` reports progress and the outcome.
#[tauri::command(async)]
pub fn snapback_quick_trim(app: AppHandle, state: State<AppState>, id: i64, in_ms: i64, out_ms: i64) -> Result<()> {
    let c = clip(&state, id)?;
    if in_ms < 0 || out_ms - in_ms < 100 {
        return Err(AppError::msg("Select at least a tenth of a second"));
    }
    let probe = state.require_ffmpeg()?;
    let update = TrimUpdate { clip_id: id, state: "running", progress: 0.0, name: None, error: None };
    let _ = app.emit("snapback://trim", &update);
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let _w = state.metrics.worker("snapback");
        let _one_at_a_time = state.snapback.trim_slot.lock().unwrap_or_else(|e| e.into_inner());
        let result = trim(&probe, Path::new(&c.path), in_ms, out_ms, |progress| {
            let _ = app.emit("snapback://trim", TrimUpdate { progress, ..update.clone() });
        });
        let last = match result {
            Ok(out) => {
                // Indexed here rather than by a scan, which skips folders the user has turned off.
                let same = index_file(&state, &out, probe.ffprobe.as_deref()).and_then(|()| {
                    let db = state.db.lock();
                    db.execute(
                        "UPDATE clips SET source_kind = ?2, game_name = ?3 WHERE path = ?1",
                        [out.to_string_lossy().as_ref(), &c.source_kind, &c.game_name],
                    )?;
                    Ok(())
                });
                match same {
                    Ok(()) => drop(app.emit("snapback://changed", ())),
                    Err(_) => request_scan(&app),
                }
                let name = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                TrimUpdate { state: "done", progress: 1.0, name: Some(name), ..update }
            }
            Err(e) => TrimUpdate { state: "failed", error: Some(e.to_string()), ..update },
        };
        let _ = app.emit("snapback://trim", last);
    });
    Ok(())
}

/// Cached thumbnail, or a new one if the policy allows background work. None = show a placeholder.
#[tauri::command(async)]
pub fn snapback_thumb(state: State<AppState>, id: i64) -> Result<Option<String>> {
    let c = clip(&state, id)?;
    let out = crate::paths::thumbs_dir().join(format!("{}.jpg", &c.partial_hash[..24.min(c.partial_hash.len())]));
    let found = || Some(out.to_string_lossy().into_owned());
    if out.is_file() {
        return Ok(found());
    }
    if c.missing || !state.policy().thumbnails {
        return Ok(None);
    }
    let Ok(probe) = state.require_ffmpeg() else { return Ok(None) };
    let _one_at_a_time = state.snapback.thumb_slot.lock().unwrap_or_else(|e| e.into_inner());
    if out.is_file() {
        return Ok(found());
    }
    std::fs::create_dir_all(crate::paths::thumbs_dir())?;
    let at = (c.duration_ms.unwrap_or(0) / 2).min(1000);
    let r = process::output(
        process::background_command(&probe.ffmpeg)
            .args(["-nostdin", "-y", "-v", "error", "-ss", &ffmpeg::secs(at), "-i", &c.path])
            .args(["-frames:v", "1", "-vf", "scale=400:-2", "-q:v", "5"])
            .arg(&out),
        "snapback",
    )?;
    Ok(if r.status.success() && out.is_file() { found() } else { None })
}

#[derive(serde::Serialize)]
pub struct WatchDir {
    id: i64,
    path: String,
    enabled: bool,
}

#[tauri::command(async)]
pub fn snapback_dirs(app: AppHandle, state: State<AppState>) -> Result<Vec<WatchDir>> {
    sync_dirs(&app)?;
    let c = state.db.lock();
    let mut q = c.prepare("SELECT id, path, enabled FROM watch_dirs ORDER BY path")?;
    let rows = q.query_map([], |r| Ok(WatchDir { id: r.get(0)?, path: r.get(1)?, enabled: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[tauri::command(async)]
pub fn snapback_add_dir(app: AppHandle, state: State<AppState>, path: String) -> Result<Vec<WatchDir>> {
    if !Path::new(&path).is_dir() {
        return Err(AppError::msg("That folder does not exist"));
    }
    state.db.lock().execute(
        "INSERT INTO watch_dirs(path) VALUES(?1) ON CONFLICT(path) DO UPDATE SET enabled = 1",
        [&path],
    )?;
    sync_watcher(&app)?;
    request_scan(&app);
    snapback_dirs(app, state)
}

#[tauri::command(async)]
pub fn snapback_toggle_dir(app: AppHandle, state: State<AppState>, id: i64, enabled: bool) -> Result<Vec<WatchDir>> {
    state.db.lock().execute("UPDATE watch_dirs SET enabled = ?2 WHERE id = ?1", rusqlite::params![id, enabled])?;
    sync_watcher(&app)?;
    snapback_dirs(app, state)
}

/// Saved smart filters are owned and validated by the UI; the backend only stores them.
#[tauri::command(async)]
pub fn snapback_filters(state: State<AppState>) -> Result<serde_json::Value> {
    Ok(match state.db.get_setting("snapback.filters")? {
        Some(s) => serde_json::from_str(&s)?,
        None => serde_json::json!([]),
    })
}

#[tauri::command(async)]
pub fn snapback_save_filters(state: State<AppState>, filters: serde_json::Value) -> Result<()> {
    state.db.set_setting("snapback.filters", &filters.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_copy_streams_between_source_times() {
        let s = trim_args(Path::new("C:\\a b.mkv"), 1500, 61_005, Path::new("o.part.mp4")).join(" ");
        assert!(s.contains("-ss 1.500 -to 61.005 -i C:\\a b.mkv ") && s.contains(" -c copy ") && s.ends_with(" o.part.mp4"), "{s}");
    }

    /// Needs HOLISTIC_TEST_FFMPEG. Uses a generated clip with a keyframe every second and two audio tracks.
    #[test]
    #[ignore]
    fn real_trim_is_lossless_reports_progress_and_cleans_up() {
        let exe = PathBuf::from(std::env::var("HOLISTIC_TEST_FFMPEG").expect("HOLISTIC_TEST_FFMPEG"));
        let ffprobe = exe.with_file_name("ffprobe.exe");
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("my.clip.mp4");
        let made = process::output(
            process::command(&exe)
                .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=20", "-f", "lavfi", "-i", "sine=440:d=20"])
                .args(["-map", "0:v", "-map", "1:a", "-map", "1:a", "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", "-c:a", "aac"])
                .arg(&src),
            "test",
        )
        .unwrap();
        assert!(made.status.success(), "{}", ffmpeg::last_line(&made.stderr));
        let probe = Probe {
            ffmpeg: exe,
            ffprobe: None,
            version: String::new(),
            encoders: vec![],
            desktop_duplication: false,
            gpu_grabs: vec![],
            hybrid_mp4: false,
            input_queue: false,
        };
        let mut ticks = vec![];
        let out = trim(&probe, &src, 5000, 12_000, |p| ticks.push(p)).unwrap();
        assert_eq!(out.file_name().unwrap(), "my.clip_trim.mp4");
        assert!(!ticks.is_empty() && ticks.iter().all(|p| (0.0..1.0).contains(p)), "{ticks:?}");
        if ffprobe.is_file() {
            let info = ffmpeg::media_info(&ffprobe, &out).unwrap();
            assert_eq!((info.codec.as_str(), info.audio_streams), ("h264", 2));
            assert!((info.duration_ms - 7000).abs() < 150, "{info:?}");
        }
        assert_eq!(trim(&probe, &src, 0, 1000, |_| {}).unwrap().file_name().unwrap(), "my.clip_trim (2).mp4");

        std::fs::write(dir.path().join("broken.mp4"), "not a video").unwrap();
        assert!(trim(&probe, &dir.path().join("broken.mp4"), 0, 1000, |_| {}).is_err());
        let left = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, 4, "no partial files stay behind");
    }
}
