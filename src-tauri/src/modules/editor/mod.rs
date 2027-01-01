pub mod export;
pub mod queue;
pub mod timeline;

use crate::{
    clipboard,
    error::{AppError, Result},
    ffmpeg::{self, MediaInfo},
    modules::snapback::hash::partial_hash,
    state::{now_ms, unique_path, AppState},
};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    id: String,
    name: String,
    updated_ms: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedMedia {
    #[serde(flatten)]
    info: MediaInfo,
    proxy_path: Option<String>,
}

fn proxy_path(state: &AppState, file: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(state.settings().paths.proxies).join(format!("{}.mp4", &partial_hash(file)?[..24])))
}

/// Probe a file and make it playable in the preview.
#[tauri::command(async)]
pub fn editor_import(app: AppHandle, state: State<AppState>, path: String) -> Result<ImportedMedia> {
    state.require("editor")?;
    let file = PathBuf::from(&path);
    let probe = state.require_ffmpeg()?;
    let ffprobe = probe.ffprobe.as_deref().ok_or_else(|| AppError::msg("ffprobe.exe is missing next to FFmpeg"))?;
    let info = ffmpeg::media_info(ffprobe, &file)?;
    app.asset_protocol_scope().allow_file(&file)?;
    let proxy = proxy_path(&state, &file)?;
    let proxy_path = proxy.is_file().then(|| proxy.to_string_lossy().into_owned());
    if proxy_path.is_some() {
        app.asset_protocol_scope().allow_file(&proxy)?;
    }
    Ok(ImportedMedia { info, proxy_path })
}

#[tauri::command(async)]
pub fn editor_make_proxy(app: AppHandle, state: State<AppState>, path: String, duration_ms: i64) -> Result<queue::Job> {
    state.require("editor")?;
    let input = PathBuf::from(&path);
    let out = proxy_path(&state, &input)?;
    app.asset_protocol_scope().allow_file(&out)?;
    let label = format!("Proxy: {}", input.file_name().unwrap_or_default().to_string_lossy());
    Ok(queue::add(&app, label, out, queue::Work::Proxy { input, duration_ms }))
}

#[tauri::command(async)]
pub fn editor_export(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    timeline: timeline::Timeline,
    preset: export::Preset,
) -> Result<queue::Job> {
    state.require("editor")?;
    timeline.validate()?;
    export::target(preset, timeline.duration_ms(), 1.0)?;
    let name = crate::state::safe_name(&name);
    let out = unique_path(&Path::new(&state.settings().paths.exports).join(format!("{name}.mp4")));
    Ok(queue::add(&app, name, out, queue::Work::Export { timeline, preset }))
}

#[tauri::command]
pub fn editor_jobs(state: State<AppState>) -> Vec<queue::Job> {
    state.queue.jobs()
}

#[tauri::command]
pub fn editor_cancel_job(state: State<AppState>, id: String) -> Vec<queue::Job> {
    state.queue.cancel(&id);
    state.queue.jobs()
}

#[tauri::command]
pub fn editor_clear_jobs(state: State<AppState>) -> Vec<queue::Job> {
    state.queue.clear_finished();
    state.queue.jobs()
}

/// Ready for Ctrl+V in Discord. Returns `file`, `path` if only the path could be copied, or `revealed` if Explorer
/// had to take over.
#[tauri::command(async)]
pub fn editor_copy_export(app: AppHandle, state: State<AppState>, id: String) -> Result<&'static str> {
    let file = state.queue.finished(&id).ok_or_else(|| AppError::msg("That export is not finished"))?;
    if !file.is_file() {
        return Err(AppError::msg("That export is no longer there"));
    }
    clipboard::copy_file(&file).or_else(|_| {
        app.opener().reveal_item_in_dir(&file).map_err(|e| AppError::msg(e.to_string()))?;
        Ok("revealed")
    })
}

#[tauri::command(async)]
pub fn editor_reveal_export(app: AppHandle, state: State<AppState>, id: String) -> Result<()> {
    let file = state.queue.finished(&id).ok_or_else(|| AppError::msg("That export is not finished"))?;
    app.opener().reveal_item_in_dir(file).map_err(|e| AppError::msg(e.to_string()))
}

#[tauri::command(async)]
pub fn editor_list_projects(state: State<AppState>) -> Result<Vec<ProjectSummary>> {
    let db = state.db.lock();
    let mut q = db.prepare("SELECT id, name, updated_ms FROM editor_projects ORDER BY updated_ms DESC")?;
    let rows = q.query_map([], |r| Ok(ProjectSummary { id: r.get(0)?, name: r.get(1)?, updated_ms: r.get(2)? }))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[tauri::command(async)]
pub fn editor_save_project(state: State<AppState>, id: String, name: String, timeline: timeline::Timeline) -> Result<()> {
    state.db.lock().execute(
        "INSERT INTO editor_projects(id, name, data, updated_ms) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data, updated_ms = excluded.updated_ms",
        params![id, name, serde_json::to_string(&timeline)?, now_ms()],
    )?;
    Ok(())
}

#[tauri::command(async)]
pub fn editor_load_project(app: AppHandle, state: State<AppState>, id: String) -> Result<timeline::Timeline> {
    let data: Option<String> = state
        .db
        .lock()
        .query_row("SELECT data FROM editor_projects WHERE id = ?1", [&id], |r| r.get(0))
        .optional()?;
    let t: timeline::Timeline = serde_json::from_str(&data.ok_or_else(|| AppError::msg("Project not found"))?)?;
    for s in &t.sources {
        app.asset_protocol_scope().allow_file(&s.path)?;
        if let Some(p) = &s.proxy_path {
            app.asset_protocol_scope().allow_file(p)?;
        }
    }
    Ok(t)
}

#[tauri::command(async)]
pub fn editor_delete_project(state: State<AppState>, id: String) -> Result<()> {
    state.db.lock().execute("DELETE FROM editor_projects WHERE id = ?1", [id])?;
    Ok(())
}
