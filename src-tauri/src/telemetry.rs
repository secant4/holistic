//! Resource accounting. Modules share one process, so CPU/RAM is exact for the whole app and for
//! each module's child processes (FFmpeg); in-process modules report workers and queues instead.
use crate::{
    error::Result,
    modules::capture::backend::ReplayInfo,
    paths, process,
    state::{now_ms, AppState},
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Mutex,
    time::Duration,
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Emitter, Manager, State};
use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

pub const MODULES: [&str; 5] = ["capture", "editor", "snapback", "deskctrl", "froobies"];
const SNAPSHOT_EVERY_MS: i64 = 5 * 60_000;
const KEEP_MS: i64 = 7 * 86_400_000;
/// What the replay engine may use while armed: core process, capture and buffer together.
const SNAPBACK_RAM: u64 = 80_000_000;
const SNAPBACK_CPU: f32 = 1.0;

#[derive(Default)]
pub struct Metrics {
    workers: Mutex<HashMap<&'static str, u32>>,
    polls: Mutex<HashMap<&'static str, i64>>,
    last: Mutex<Option<Sample>>,
}

/// Counts as one active worker until dropped, including when its task is aborted.
pub struct WorkerGuard<'a>(&'a Metrics, &'static str);

impl Drop for WorkerGuard<'_> {
    fn drop(&mut self) {
        if let Some(n) = self.0.workers.lock().unwrap_or_else(|e| e.into_inner()).get_mut(self.1) {
            *n -= 1;
        }
    }
}

impl Metrics {
    pub fn worker(&self, module: &'static str) -> WorkerGuard<'_> {
        *self.workers.lock().unwrap_or_else(|e| e.into_inner()).entry(module).or_default() += 1;
        WorkerGuard(self, module)
    }
    pub fn polled(&self, module: &'static str) {
        self.polls.lock().unwrap_or_else(|e| e.into_inner()).insert(module, now_ms());
    }
    fn workers(&self, module: &str) -> u32 {
        self.workers.lock().unwrap_or_else(|e| e.into_inner()).get(module).copied().unwrap_or(0)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleSample {
    id: &'static str,
    enabled: bool,
    workers: u32,
    last_poll_ms: Option<i64>,
    cache_bytes: u64,
    queue_depth: usize,
    child_cpu_pct: f32,
    child_ram_bytes: u64,
}

/// Usage of one side of the app. Limits are None where bursts are allowed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    cpu_pct: f32,
    ram_bytes: u64,
    workers: u32,
    limit_cpu_pct: Option<f32>,
    limit_ram_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    at_ms: i64,
    /// Share of the whole CPU, all cores.
    cpu_pct: f32,
    ram_bytes: u64,
    core_ram_bytes: u64,
    webview_ram_bytes: u64,
    modules: Vec<ModuleSample>,
    /// Everything that stays alive in the tray: the core process and the capture's FFmpeg.
    snapback: Budget,
    /// The editor's FFmpeg jobs. Its preview lives in WebView2 and goes when you leave the editor.
    editor: Budget,
    replay: Option<ReplayInfo>,
}

/// Memory only this process uses, the figure Task Manager shows. Shared pages would be counted once per process.
fn private_ram(pid: u32) -> u64 {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: size, ..Default::default() };
        let ok = GetProcessMemoryInfo(h, &mut m as *mut _ as *mut _, size);
        let _ = CloseHandle(h);
        if ok.is_ok() { m.PrivateWorkingSetSize as u64 } else { 0 }
    }
}

fn dir_size(path: &Path) -> u64 {
    walkdir::WalkDir::new(path).into_iter().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

/// This process and everything it started, WebView2 included.
fn family(sys: &System, root: Pid) -> HashSet<Pid> {
    let mut set = HashSet::from([root]);
    loop {
        let before = set.len();
        set.extend(sys.processes().iter().filter(|(_, p)| p.parent().is_some_and(|q| set.contains(&q))).map(|(id, _)| *id).collect::<Vec<_>>());
        if set.len() == before {
            return set;
        }
    }
}

fn sample(app: &AppHandle, sys: &mut System, cores: f32) -> Sample {
    let state = app.state::<AppState>();
    let me = Pid::from_u32(std::process::id());
    // Cheap pass for the process tree, detailed pass only for our own processes.
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let ours: Vec<Pid> = family(sys, me).into_iter().collect();
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&ours), false, ProcessRefreshKind::nothing().with_cpu());
    let usage = |pids: &mut dyn Iterator<Item = Pid>| {
        pids.filter_map(|p| sys.process(p)).fold((0.0, 0), |(c, m), p| (c + p.cpu_usage() / cores, m + private_ram(p.pid().as_u32())))
    };
    let (cpu_pct, ram_bytes) = usage(&mut ours.iter().copied());
    let (core_cpu, core_ram_bytes) = usage(&mut std::iter::once(me));
    let children = process::running();
    let child_ram = usage(&mut children.keys().map(|p| Pid::from_u32(*p))).1;

    let settings = state.settings();
    let previous = state.metrics.last.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // Walking cache folders costs disk time: only while the numbers are on screen.
    let measure = state.active_view() == "settings" || previous.is_none();
    let (running, queued) = state.queue.counts();
    let replay = state.capture.replay_info();
    let modules: Vec<_> = MODULES
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let (child_cpu_pct, child_ram_bytes) =
                usage(&mut children.iter().filter(|(_, m)| *m == id).map(|(p, _)| Pid::from_u32(*p)));
            let cache = match *id {
                "editor" => Some(settings.paths.proxies.clone()),
                "snapback" => Some(paths::thumbs_dir().to_string_lossy().into_owned()),
                _ => None,
            };
            ModuleSample {
                id,
                enabled: settings.modules.enabled(id),
                workers: state.metrics.workers(id),
                last_poll_ms: state.metrics.polls.lock().unwrap_or_else(|e| e.into_inner()).get(id).copied(),
                cache_bytes: match (&cache, measure) {
                    (Some(dir), true) => dir_size(Path::new(dir)),
                    _ if *id == "capture" => replay.as_ref().map_or(0, |r| r.bytes as u64),
                    _ => previous.as_ref().map_or(0, |p| p.modules[i].cache_bytes),
                },
                queue_depth: if *id == "editor" { running + queued } else { 0 },
                child_cpu_pct,
                child_ram_bytes,
            }
        })
        .collect();
    let of = |id: &str| modules.iter().find(|m: &&ModuleSample| m.id == id).expect("listed");
    let (capture, editor) = (of("capture"), of("editor"));
    let snapback = Budget {
        cpu_pct: core_cpu + capture.child_cpu_pct,
        ram_bytes: core_ram_bytes + capture.child_ram_bytes,
        workers: capture.workers + of("snapback").workers,
        limit_cpu_pct: Some(SNAPBACK_CPU),
        limit_ram_bytes: Some(SNAPBACK_RAM),
    };
    let editor = Budget {
        cpu_pct: editor.child_cpu_pct,
        ram_bytes: editor.child_ram_bytes,
        workers: editor.workers,
        limit_cpu_pct: None,
        limit_ram_bytes: None,
    };
    Sample {
        at_ms: now_ms(),
        cpu_pct,
        ram_bytes,
        core_ram_bytes,
        webview_ram_bytes: ram_bytes.saturating_sub(core_ram_bytes + child_ram),
        modules,
        snapback,
        editor,
        replay,
    }
}

pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let mut policy = state.subscribe();
    let Ok(mut sys) = System::new() else { return };
    let cores = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f32);
    let mut stored = 0;
    loop {
        let Some(every) = policy.borrow_and_update().telemetry_seconds else {
            if policy.changed().await.is_err() {
                return;
            }
            continue;
        };
        let s = sample(&app, &mut sys, cores);
        let _ = app.emit("telemetry://sample", &s);
        if s.at_ms - stored >= SNAPSHOT_EVERY_MS {
            stored = s.at_ms;
            let _ = store(&state, &s);
        }
        *state.metrics.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(every as u64)) => {}
            r = policy.changed() => if r.is_err() { return },
        }
    }
}

fn store(state: &AppState, s: &Sample) -> Result<()> {
    let c = state.db.lock();
    c.execute(
        "INSERT OR REPLACE INTO telemetry_snapshots(at_ms, cpu_pct, ram_bytes, data) VALUES(?1, ?2, ?3, ?4)",
        rusqlite::params![s.at_ms, s.cpu_pct, s.ram_bytes as i64, serde_json::to_string(&s.modules)?],
    )?;
    c.execute("DELETE FROM telemetry_snapshots WHERE at_ms < ?1", [s.at_ms - KEEP_MS])?;
    Ok(())
}

#[tauri::command]
pub fn telemetry_last(state: State<AppState>) -> Option<Sample> {
    state.metrics.last.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::Metrics;

    #[test]
    fn worker_count_follows_guards() {
        let m = Metrics::default();
        let a = m.worker("froobies");
        let b = m.worker("froobies");
        assert_eq!(m.workers("froobies"), 2);
        drop(a);
        drop(b);
        assert_eq!(m.workers("froobies"), 0);
    }
}
