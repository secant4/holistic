//! Export/proxy queue. No threads exist while it is empty.
use super::{
    export::{build_export, build_proxy, target, Preset},
    timeline::Timeline,
};
use crate::{
    error::{AppError, Result},
    ffmpeg,
    state::{unique_path, AppState},
};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub kind: &'static str,
    pub label: String,
    pub state: JobState,
    pub progress: f64,
    pub out_path: String,
    pub encoder: String,
    pub error: Option<String>,
    /// For proxies: the original file, so the editor can attach the result.
    pub source_path: Option<String>,
}

pub enum Work {
    Export { timeline: Timeline, preset: Preset },
    Proxy { input: PathBuf, duration_ms: i64 },
}

struct Entry {
    job: Job,
    work: Option<Work>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Queue(Mutex<Vec<Entry>>);

impl Queue {
    fn with<T>(&self, f: impl FnOnce(&mut Vec<Entry>) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.with(|q| q.iter().map(|e| e.job.clone()).collect())
    }

    pub fn counts(&self) -> (usize, usize) {
        self.with(|q| {
            let n = |s| q.iter().filter(|e| e.job.state == s).count();
            (n(JobState::Running), n(JobState::Queued))
        })
    }

    pub fn clear_finished(&self) {
        self.with(|q| q.retain(|e| matches!(e.job.state, JobState::Queued | JobState::Running)));
    }

    /// Queued jobs are dropped at once; a running one stops at its next progress tick.
    pub fn cancel(&self, id: &str) {
        self.with(|q| {
            if let Some(e) = q.iter_mut().find(|e| e.job.id == id) {
                e.cancel.store(true, Ordering::Relaxed);
                if e.job.state == JobState::Queued {
                    e.job.state = JobState::Cancelled;
                    e.work = None;
                }
            }
        })
    }

    pub fn cancel_all(&self) {
        for j in self.jobs() {
            self.cancel(&j.id);
        }
    }

    /// Where a finished export is.
    pub fn finished(&self, id: &str) -> Option<PathBuf> {
        self.with(|q| {
            let e = q.iter().find(|e| e.job.id == id && e.job.state == JobState::Done && e.job.kind == "export")?;
            Some(PathBuf::from(&e.job.out_path))
        })
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut Job)) -> Option<Job> {
        self.with(|q| {
            let e = q.iter_mut().find(|e| e.job.id == id)?;
            f(&mut e.job);
            Some(e.job.clone())
        })
    }
}

pub fn add(app: &AppHandle, label: String, out: PathBuf, work: Work) -> Job {
    let source_path = match &work {
        Work::Proxy { input, .. } => Some(input.to_string_lossy().into_owned()),
        _ => None,
    };
    let job = Job {
        id: uuid::Uuid::new_v4().to_string(),
        kind: if source_path.is_some() { "proxy" } else { "export" },
        label,
        state: JobState::Queued,
        progress: 0.0,
        out_path: out.to_string_lossy().into_owned(),
        encoder: String::new(),
        error: None,
        source_path,
    };
    let state = app.state::<AppState>();
    state.queue.with(|q| q.push(Entry { job: job.clone(), work: Some(work), cancel: Default::default() }));
    let _ = app.emit("export://update", &job);
    pump(app);
    job
}

/// Start queued jobs up to the current policy's worker cap.
pub fn pump(app: &AppHandle) {
    let state = app.state::<AppState>();
    let cap = state.policy().export_workers as usize;
    loop {
        let next = state.queue.with(|q| {
            if q.iter().filter(|e| e.job.state == JobState::Running).count() >= cap {
                return None;
            }
            let e = q.iter_mut().find(|e| e.job.state == JobState::Queued)?;
            e.job.state = JobState::Running;
            Some((e.job.clone(), e.work.take()?, e.cancel.clone()))
        });
        let Some((job, work, cancel)) = next else { return };
        let app = app.clone();
        std::thread::spawn(move || {
            let state = app.state::<AppState>();
            let _w = state.metrics.worker("editor");
            let result = run(&app, &job, &work, &cancel);
            let done = state.queue.update(&job.id, |j| match result {
                Ok(out) => (j.state, j.progress, j.out_path) = (JobState::Done, 1.0, out.to_string_lossy().into_owned()),
                Err(_) if cancel.load(Ordering::Relaxed) => j.state = JobState::Cancelled,
                Err(e) => (j.state, j.error) = (JobState::Failed, Some(e.to_string())),
            });
            let _ = app.emit("export://update", done);
            pump(&app);
        });
    }
}

/// Returns where the file ended up: its name may have been taken since the job was queued.
fn run(app: &AppHandle, job: &Job, work: &Work, cancel: &AtomicBool) -> Result<PathBuf> {
    let state = app.state::<AppState>();
    let probe = state.require_ffmpeg()?;
    let out = PathBuf::from(&job.out_path);
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // FFmpeg writes here; the real name only ever holds a finished file.
    let part = out.with_extension("part.mp4");
    let part_s = part.to_string_lossy().into_owned();
    let pick = |want: &str| {
        ffmpeg::resolve_encoder(want, &probe.encoders).ok_or_else(|| AppError::msg("No working video encoder found"))
    };
    let encode = |args: Vec<String>, encoder: &str, total: i64| {
        state.queue.update(&job.id, |j| j.encoder = encoder.to_string());
        ffmpeg::run(&probe.ffmpeg, &args, total, "editor", cancel, |p| {
            let _ = app.emit("export://update", state.queue.update(&job.id, |j| j.progress = p));
        })
    };
    let result = (|| match work {
        Work::Proxy { input, duration_ms } => {
            let enc = pick("h264_amf")?;
            encode(build_proxy(&input.to_string_lossy(), &enc, &part_s), &enc, *duration_ms)
        }
        Work::Export { timeline, preset } => {
            let total = timeline.duration_ms();
            let mut scale = 1.0;
            for attempt in 0..3 {
                let t = target(*preset, total, scale)?;
                // x264 hits a size target far more accurately than hardware rate control.
                let enc = pick(if t.max_bytes.is_some() { "libx264" } else { "h264_amf" })?;
                encode(build_export(timeline, t, &enc, &part_s)?, &enc, total)?;
                let size = std::fs::metadata(&part)?.len();
                match t.max_bytes {
                    Some(max) if size > max && attempt < 2 => scale *= max as f64 / size as f64 * 0.95,
                    Some(max) if size > max => {
                        return Err(AppError::msg("Could not fit the size limit; try a shorter timeline"))
                    }
                    _ => break,
                }
            }
            Ok(())
        }
    })();
    match result {
        Ok(()) => {
            let out = unique_path(&out);
            std::fs::rename(&part, &out)?;
            Ok(out)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}
