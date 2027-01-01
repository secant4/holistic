use crate::{
    db::Db,
    eco::{policy, Policy},
    error::{AppError, Result},
    ffmpeg::{self, Probe},
    modules::{capture::CaptureManager, editor::queue::Queue, snapback::Snapback},
    settings::Settings,
    telemetry::Metrics,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
};
use tauri::async_runtime::JoinHandle;
use tokio::sync::watch;

pub struct AppState {
    pub db: Db,
    settings: RwLock<Settings>,
    /// The window is minimised or has been closed to the tray.
    hidden: Mutex<bool>,
    view: Mutex<String>,
    policy: watch::Sender<Policy>,
    /// Configured path the cached result belongs to, plus the result.
    probe: Mutex<Option<(String, Arc<Probe>)>>,
    pub workers: Mutex<HashMap<&'static str, JoinHandle<()>>>,
    pub metrics: Metrics,
    pub queue: Queue,
    pub capture: CaptureManager,
    pub snapback: Snapback,
    pub froobies_lock: tokio::sync::Mutex<()>,
    pub active_profile: Mutex<Option<String>>,
}

impl AppState {
    pub fn new(db: Db) -> Self {
        let settings = Settings::load(&db);
        Self {
            policy: watch::Sender::new(policy(&settings, false, "")),
            settings: RwLock::new(settings),
            db,
            hidden: Default::default(),
            view: Default::default(),
            probe: Default::default(),
            workers: Default::default(),
            metrics: Default::default(),
            queue: Default::default(),
            capture: Default::default(),
            snapback: Default::default(),
            froobies_lock: Default::default(),
            active_profile: Default::default(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_settings(&self, s: Settings) -> Result<()> {
        s.save(&self.db)?;
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = s;
        self.refresh_policy();
        Ok(())
    }

    pub fn policy(&self) -> Policy {
        self.policy.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Policy> {
        self.policy.subscribe()
    }

    /// Wakes workers only if a limit actually changed.
    fn refresh_policy(&self) -> bool {
        let new = policy(&self.settings(), self.hidden(), &self.active_view());
        self.policy.send_if_modified(|p| {
            let changed = *p != new;
            *p = new;
            changed
        })
    }

    pub fn hidden(&self) -> bool {
        *self.hidden.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_hidden(&self, hidden: bool) -> bool {
        *self.hidden.lock().unwrap_or_else(|e| e.into_inner()) = hidden;
        self.refresh_policy()
    }

    pub fn active_view(&self) -> String {
        self.view.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_view(&self, v: String) -> bool {
        *self.view.lock().unwrap_or_else(|e| e.into_inner()) = v;
        self.refresh_policy()
    }

    pub fn require(&self, module: &str) -> Result<()> {
        if self.settings().modules.enabled(module) {
            Ok(())
        } else {
            Err(AppError::msg(format!("The {module} module is turned off")))
        }
    }

    /// Probed once per configured path. Blocks for about a second the first time.
    pub fn require_ffmpeg(&self) -> Result<Arc<Probe>> {
        let configured = self.settings().paths.ffmpeg;
        let mut slot = self.probe.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((key, p)) = slot.as_ref().filter(|(key, p)| *key == configured && p.ffmpeg.is_file()) {
            debug_assert_eq!(*key, configured);
            return Ok(p.clone());
        }
        let exe = ffmpeg::locate(&configured)
            .ok_or_else(|| AppError::msg("FFmpeg was not found. Set its path in Settings › Capture & Encoders"))?;
        let p = Arc::new(ffmpeg::probe(&exe)?);
        *slot = Some((configured, p.clone()));
        Ok(p)
    }

    /// Not during a capture: the AMD route is busy then, and a new probe would wrongly rule it out.
    pub fn forget_ffmpeg(&self) {
        if self.capture.active() {
            return;
        }
        *self.probe.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `name.mp4`, `name (2).mp4`, … so output never overwrites anything.
pub fn unique_path(p: &Path) -> PathBuf {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().unwrap_or_default().to_string_lossy().into_owned();
    std::iter::once(p.to_path_buf())
        .chain((2..).map(|n| p.with_file_name(format!("{stem} ({n}).{ext}"))))
        .find(|p| !p.exists())
        .expect("unbounded")
}

/// Retry for up to two seconds while another program (or our own thumbnailer) has the file open.
pub fn when_free<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    for _ in 0..20 {
        match op() {
            Err(e) if matches!(e.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION)) => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            done => return done,
        }
    }
    op()
}

/// A Windows-safe file name without its extension.
pub fn safe_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .take(120)
        .collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    let upper = clean.split('.').next().unwrap_or("").trim().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")) && upper.ends_with(|c: char| c.is_ascii_digit()));
    match clean {
        "" => "Untitled".into(),
        c if reserved => format!("_{c}"),
        c => c.into(),
    }
}

/// Free space on the volume holding `path` (which may not exist yet).
pub fn free_gb(path: &Path) -> Option<f64> {
    let disks = sysinfo::Disks::new_with_refreshed_list_specifics(sysinfo::DiskRefreshKind::nothing().with_storage()).ok()?;
    disks
        .iter()
        .filter(|d| path.to_string_lossy().to_lowercase().starts_with(&d.mount_point().to_string_lossy().to_lowercase()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space() as f64 / 1e9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_on_windows() {
        assert_eq!(safe_name("a/b:c?.."), "a_b_c_");
        assert_eq!(safe_name("..\\..\\x"), ".._.._x");
        assert_eq!(safe_name("  "), "Untitled");
        assert_eq!(safe_name("con"), "_con");
        assert_eq!(safe_name("com1.x"), "_com1.x");
        assert_eq!(safe_name("Comet"), "Comet");
    }

    #[test]
    fn waits_for_a_briefly_locked_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::write(&a, "x").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&a).unwrap();
        assert!(std::fs::rename(&a, &b).is_err());
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drop(held);
        });
        when_free(|| std::fs::rename(&a, &b)).unwrap();
        t.join().unwrap();
        assert!(when_free(|| std::fs::rename(&a, &b)).is_err());
    }

    #[test]
    fn unique_path_never_reuses_a_name() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.mp4");
        assert_eq!(unique_path(&p), p);
        std::fs::write(&p, "").unwrap();
        assert_eq!(unique_path(&p), d.path().join("a (2).mp4"));
    }
}
