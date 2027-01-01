mod battery;
#[cfg(feature = "hid")]
mod hid_battery;
pub mod provider;

use crate::{
    error::{AppError, Result},
    foreground,
    state::{now_ms, AppState},
};
use provider::{Device, PeripheralProvider, SoftwareProvider};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub input: String,
    /// `key`, `macro` or `disabled`.
    pub action: String,
    pub value: String,
}

/// Targets, not device state: nothing in a profile is written to hardware.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub executables: Vec<String>,
    pub dpi_stages: Vec<u32>,
    pub active_dpi: usize,
    pub polling_hz: u32,
    pub bindings: Vec<Binding>,
    pub lighting_color: String,
    pub notes: String,
}

fn load(state: &AppState) -> Result<Vec<Profile>> {
    let c = state.db.lock();
    let mut q = c.prepare("SELECT data FROM desk_profiles ORDER BY name COLLATE NOCASE")?;
    let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.iter().filter_map(|s| serde_json::from_str(s).ok()).collect())
}

pub fn match_profile<'a>(profiles: &'a [Profile], exe: &str) -> Option<&'a Profile> {
    profiles.iter().find(|p| p.executables.iter().any(|e| e.eq_ignore_ascii_case(exe)))
}

/// True when switching has anything to do; without app bindings no worker runs at all.
pub fn needs_worker(state: &AppState) -> bool {
    load(state).is_ok_and(|p| p.iter().any(|p| !p.executables.is_empty()))
}

/// Reads the name of the foreground program every few seconds while DeskCtrl is on screen, and sleeps otherwise:
/// profiles hold targets only, so there is nothing to apply in the background. No hooks, no injection.
pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let _w = state.metrics.worker("deskctrl");
    let profiles = load(&state).unwrap_or_default();
    let mut active: Option<String> = None;
    let mut policy = state.subscribe();
    loop {
        let Some(every) = policy.borrow_and_update().foreground_poll_seconds else {
            if policy.changed().await.is_err() {
                return;
            }
            continue;
        };
        let front = foreground::front().and_then(|f| Some(f.exe.file_name()?.to_string_lossy().into_owned()));
        if let Some(exe) = front {
            let hit = match_profile(&profiles, &exe).map(|p| p.id.clone());
            if hit != active {
                active = hit.clone();
                *state.active_profile.lock().unwrap_or_else(|e| e.into_inner()) = hit.clone();
                let _ = app.emit("desk://active", hit);
            }
        }
        state.metrics.polled("deskctrl");
        tokio::time::sleep(Duration::from_secs(every as u64)).await;
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Devices {
    hid_compiled: bool,
    hid_enabled: bool,
    devices: Vec<Device>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Batteries {
    read_ms: i64,
    /// Whether this build can also ask devices.
    can_ask: bool,
    devices: Vec<battery::Battery>,
}

/// Batteries of mice and keyboards: what Windows knows, then, if switched on, what the devices say. Read when the page
/// asks, never on a timer.
#[tauri::command(async)]
pub fn desk_battery(state: State<AppState>) -> Result<Batteries> {
    state.require("deskctrl")?;
    let ask = state.settings().deskctrl.ask_battery;
    Ok(Batteries { read_ms: now_ms(), can_ask: cfg!(feature = "hid"), devices: battery::read(ask) })
}

#[tauri::command(async)]
pub fn desk_devices(state: State<AppState>) -> Result<Devices> {
    state.require("deskctrl")?;
    let hid_enabled = state.settings().deskctrl.hid_enabled;
    #[allow(unused_mut)]
    let mut devices = SoftwareProvider.devices()?;
    #[cfg(feature = "hid")]
    if hid_enabled {
        devices.extend(provider::HidProvider.devices()?);
    }
    Ok(Devices { hid_compiled: cfg!(feature = "hid"), hid_enabled, devices })
}

#[tauri::command(async)]
pub fn desk_profiles(state: State<AppState>) -> Result<Vec<Profile>> {
    state.require("deskctrl")?;
    load(&state)
}

#[tauri::command]
pub fn desk_active(state: State<AppState>) -> Option<String> {
    state.active_profile.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[tauri::command(async)]
pub fn desk_save(app: AppHandle, state: State<AppState>, profile: Profile) -> Result<Vec<Profile>> {
    if profile.name.trim().is_empty() {
        return Err(AppError::msg("Give the profile a name"));
    }
    state.db.lock().execute(
        "INSERT INTO desk_profiles(id, name, data, updated_ms) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data, updated_ms = excluded.updated_ms",
        params![profile.id, profile.name, serde_json::to_string(&profile)?, now_ms()],
    )?;
    crate::restart_desk_worker(&app);
    load(&state)
}

#[tauri::command(async)]
pub fn desk_delete(app: AppHandle, state: State<AppState>, id: String) -> Result<Vec<Profile>> {
    state.db.lock().execute("DELETE FROM desk_profiles WHERE id = ?1", [id])?;
    crate::restart_desk_worker(&app);
    load(&state)
}

fn json_path(path: &str) -> Result<&Path> {
    let p = Path::new(path);
    match p.extension() {
        Some(e) if e.eq_ignore_ascii_case("json") => Ok(p),
        _ => Err(AppError::msg("Profiles are .json files")),
    }
}

/// Returns raw text: the UI validates it and saves through [`desk_save`].
#[tauri::command(async)]
pub fn desk_read_file(path: String) -> Result<String> {
    let p = json_path(&path)?;
    if std::fs::metadata(p)?.len() > 1_000_000 {
        return Err(AppError::msg("That file is too large to be a profile"));
    }
    Ok(std::fs::read_to_string(p)?)
}

#[tauri::command(async)]
pub fn desk_write_file(path: String, text: String) -> Result<()> {
    Ok(std::fs::write(json_path(&path)?, text)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executables_match_ignoring_case() {
        let p = |id: &str, exe: &str| Profile {
            id: id.into(),
            name: id.into(),
            executables: vec![exe.into()],
            dpi_stages: vec![800],
            active_dpi: 0,
            polling_hz: 1000,
            bindings: vec![],
            lighting_color: "#ffffff".into(),
            notes: String::new(),
        };
        let all = [p("a", "WutheringWaves.exe"), p("b", "VALORANT-Win64-Shipping.exe")];
        assert_eq!(match_profile(&all, "valorant-win64-shipping.EXE").unwrap().id, "b");
        assert!(match_profile(&all, "explorer.exe").is_none());
    }
}
