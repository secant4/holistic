//! What has to be settled before an update. Checking, downloading, verifying and installing is the plugin's work, but it
//! ends the program the moment the installer starts, and everything that runs here would end with it.
use crate::{
    crash::journal,
    db::Db,
    error::{AppError, Result},
    modules::capture,
    state::AppState,
};
use tauri::{AppHandle, State};

fn in_the_way(capturing: bool, exports: usize, trimming: bool) -> Option<&'static str> {
    match (capturing, exports, trimming) {
        (true, ..) => Some("A recording is running. Stop it first, then install the update."),
        (_, 1.., _) => Some("The editor is still exporting. Install the update when that is done."),
        (.., true) => Some("A clip is still being trimmed. Install the update when that is done."),
        _ => None,
    }
}

const INSTALLING: &str = "update.installing";

/// Whether this is the first start after an update was begun. Answers once.
pub fn just_installed(db: &Db) -> bool {
    let begun = db.get_setting(INSTALLING).ok().flatten().is_some_and(|v| v == "1");
    if begun {
        let _ = db.set_setting(INSTALLING, "0");
    }
    begun
}

/// Returns whether the replay buffer was on, for turning it on again if the update does not start after all.
#[tauri::command(async)]
pub fn update_prepare(app: AppHandle, state: State<AppState>) -> Result<bool> {
    let (running, queued) = state.queue.counts();
    if let Some(why) = in_the_way(state.capture.recording_or_about_to(), running + queued, state.snapback.trimming()) {
        return Err(AppError::msg(why));
    }
    let (armed, _) = state.capture.flags();
    capture::shutdown(&app);
    state.db.set_setting(INSTALLING, "1")?;
    journal::end("update");
    Ok(armed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_start_after_an_update_is_recognised_once() {
        let db = Db::memory();
        assert!(!just_installed(&db));
        db.set_setting(INSTALLING, "1").unwrap();
        assert!(just_installed(&db) && !just_installed(&db));
    }

    #[test]
    fn an_update_waits_for_work_that_would_be_lost() {
        assert_eq!(in_the_way(false, 0, false), None);
        assert!(in_the_way(true, 2, true).unwrap().contains("recording"));
        assert!(in_the_way(false, 1, false).unwrap().contains("exporting"));
        assert!(in_the_way(false, 0, true).unwrap().contains("trimmed"));
    }
}
