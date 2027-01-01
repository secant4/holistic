use crate::{error::Result, ffmpeg::Grab, settings::Capture};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSource {
    /// `display:<n>`, `window:<title>` or `game:hook`.
    pub id: String,
    pub kind: &'static str,
    pub label: String,
    pub available: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub recording_alive: bool,
    pub replay_alive: bool,
    /// Why a process that should be running is not.
    pub error: Option<String>,
}

/// What the replay buffer holds right now.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayInfo {
    pub bytes: usize,
    pub limit_bytes: usize,
    pub seconds: f64,
    pub grab: Grab,
    /// Frames go from capture to encoder without passing through system memory.
    pub zero_copy: bool,
}

/// Swappable capture engine. Calls may block; they never run on the UI thread.
/// Recording and the replay buffer are independent and can run together.
pub trait CaptureBackend: Send + Sync {
    fn id(&self) -> &'static str;
    fn list_sources(&self) -> Result<Vec<CaptureSource>>;
    fn start_recording(&self, cfg: &Capture, out: &Path) -> Result<()>;
    fn stop_recording(&self) -> Result<()>;
    fn start_replay(&self, cfg: &Capture) -> Result<()>;
    fn stop_replay(&self);
    /// Returns the length of the clip in seconds.
    fn save_replay(&self, out: &Path) -> Result<f64>;
    fn replay_info(&self) -> Option<ReplayInfo>;
    fn health_check(&self) -> Health;
}
