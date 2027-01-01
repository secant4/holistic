//! Every location the app uses. Nothing here assumes a drive letter.
use std::path::PathBuf;

/// Set to run against a throwaway profile (tests, trial runs).
pub fn sandbox_dir() -> Option<PathBuf> {
    std::env::var_os("HOLISTIC_DATA_DIR").map(PathBuf::from)
}

/// Automated runs must not cover or take focus from whatever is on screen.
pub fn offscreen() -> bool {
    sandbox_dir().is_some() && std::env::var_os("HOLISTIC_OFFSCREEN").is_some()
}

/// `%APPDATA%\Holistic`: database and settings.
pub fn data_dir() -> PathBuf {
    sandbox_dir().unwrap_or_else(|| dirs::config_dir().unwrap_or_default().join("Holistic"))
}

/// `%LOCALAPPDATA%\Holistic`: thumbnails and proxies (all disposable).
pub fn cache_dir() -> PathBuf {
    match sandbox_dir() {
        Some(d) => d.join("local"),
        None => dirs::data_local_dir().unwrap_or_default().join("Holistic"),
    }
}

pub fn thumbs_dir() -> PathBuf {
    cache_dir().join("thumbs")
}

/// Default parent for recordings and clips (the user's Videos folder).
pub fn media_dir() -> PathBuf {
    match sandbox_dir() {
        Some(d) => d.join("media"),
        None => dirs::video_dir().unwrap_or_else(data_dir).join("Holistic"),
    }
}
