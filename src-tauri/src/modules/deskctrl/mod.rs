mod battery;
mod companion;
#[cfg(feature = "hid")]
mod engine;
#[cfg(feature = "hid")]
mod hid_battery;
mod openrgb;
pub mod provider;

#[cfg(feature = "hid")]
use crate::crash::journal::Noted;
use crate::{
    error::{AppError, Result},
    foreground,
    modules::snapback::origin,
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

/// Targets, not device state. DPI and polling rate reach a device only through [`desk_apply`], after a confirmation.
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
/// a switch only changes what is shown, and nothing is applied in the background. No hooks, no injection.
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
    /// Why the devices themselves were left alone, though that was wanted: `in Eco Mode`, `while … is running`.
    paused: Option<String>,
    /// OpenRGB is on this PC.
    open_rgb: bool,
    devices: Vec<battery::Battery>,
}

/// How much a look at the devices may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    /// Only what Windows knows. For coming back to the window.
    Windows,
    /// The page opened. Devices whose maker's program runs are left to it.
    Open,
    /// The user clicked.
    Manual,
    /// A device slept a moment ago. Like a click, without searching for programs again.
    Retry,
}

const LAST_LEVELS: &str = "desk_battery_last";

/// No device and no OpenRGB server is contacted in Eco Mode, or next to a game or its anti-cheat service.
fn paused(state: &AppState, running: &[String]) -> Option<String> {
    if !state.policy().device_checks {
        return Some("in Eco Mode".into());
    }
    let game = origin::running_game().or_else(|| companion::anti_cheat(running).map(String::from));
    game.map(|name| format!("while {name} is running"))
}
fn not_paused(state: &AppState) -> Result<()> {
    match paused(state, &companion::running()) {
        Some(why) => Err(AppError::msg(format!("This is paused {why}"))),
        None => Ok(()),
    }
}

/// Mice and keyboards: what Windows knows, then what the devices say. That second step needs the user's setting and a
/// `look` that allows it. The page sets that when it opens, on its button, and for a few retries with a device that sleeps.
#[tauri::command(async)]
pub fn desk_battery(state: State<AppState>, look: Look) -> Result<Batteries> {
    state.require("deskctrl")?;
    let apps = companion::on_this_pc(look == Look::Manual);
    let running = companion::running();
    let wanted = look != Look::Windows && state.settings().deskctrl.ask_battery;
    let paused = if wanted { paused(&state, &running) } else { None };
    let mut found = battery::find();
    for f in &mut found {
        f.battery.app = companion::companion(&apps, &running, &f.battery.model, &f.battery.name);
        #[cfg(feature = "hid")]
        if wanted && paused.is_none() && !(look == Look::Open && f.battery.app.as_ref().is_some_and(|a| a.running)) && f.battery.percent.is_none() {
            let _note = Noted::new("Question to a device", &f.battery.model);
            f.ask();
        }
    }
    let mut devices: Vec<battery::Battery> = found.into_iter().map(|f| f.battery).collect();
    devices.sort_by_key(|b| b.percent.is_none());
    let now = now_ms();
    let before = state.db.get_setting(LAST_LEVELS)?;
    let mut memory: battery::Memory = before.as_deref().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    battery::remember(&mut memory, &mut devices, now);
    let after = serde_json::to_string(&memory)?;
    if before.as_ref() != Some(&after) && !(before.is_none() && memory.is_empty()) {
        state.db.set_setting(LAST_LEVELS, &after)?;
    }
    Ok(Batteries { read_ms: now, can_ask: cfg!(feature = "hid"), paused, open_rgb: companion::has(&apps, "openrgb"), devices })
}

/// Lists what an AULA F75 HE says about itself. Only on a click.
#[cfg(feature = "hid")]
#[tauri::command(async)]
pub fn desk_probe(state: State<AppState>) -> Result<Vec<battery::Part>> {
    state.require("deskctrl")?;
    not_paused(&state)?;
    Ok(battery::describe_aula())
}

/// Changes settings in the device itself. The page asks for a confirmation first; what the device, the table or the
/// protocol rules out is refused here. Returns what the device says afterwards.
#[cfg(feature = "hid")]
#[tauri::command(async)]
pub fn desk_apply(state: State<AppState>, model: String, changes: Vec<engine::Change>) -> Result<battery::Setup> {
    state.require("deskctrl")?;
    if !state.settings().deskctrl.ask_battery {
        return Err(AppError::msg("Switch on the HID check in DeskCtrl first"));
    }
    not_paused(&state)?;
    let found = battery::find().into_iter().find(|f| f.battery.model == model).ok_or(AppError::msg("That device is not connected"))?;
    let _note = Noted::new("Change of a device", &model);
    found.apply(&changes).map_err(|e| AppError::msg(e.to_string()))
}

#[cfg(not(feature = "hid"))]
#[tauri::command]
pub fn desk_probe() -> Result<()> {
    Err(AppError::msg("This build cannot open USB devices"))
}
#[cfg(not(feature = "hid"))]
#[tauri::command]
pub fn desk_apply() -> Result<()> {
    Err(AppError::msg("This build cannot open USB devices"))
}

/// Starts the maker's program. `id` is one of the table, so nothing else can be started.
#[tauri::command(async)]
pub fn desk_open_app(state: State<AppState>, id: String) -> Result<()> {
    state.require("deskctrl")?;
    companion::start(&id).map_err(AppError::msg)
}

fn may_use_openrgb(state: &AppState) -> Result<()> {
    state.require("deskctrl")?;
    if !state.settings().deskctrl.open_rgb {
        return Err(AppError::msg("OpenRGB is switched off in Holistic"));
    }
    not_paused(state)
}

/// Devices whose lights OpenRGB controls.
#[tauri::command(async)]
pub fn desk_lights(state: State<AppState>) -> Result<Vec<openrgb::Light>> {
    may_use_openrgb(&state)?;
    openrgb::lights().map_err(AppError::msg)
}

/// Gives all of them one color.
#[tauri::command(async)]
pub fn desk_paint(state: State<AppState>, color: String) -> Result<usize> {
    may_use_openrgb(&state)?;
    openrgb::paint(&color).map_err(AppError::msg)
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
