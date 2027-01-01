//! Recording state machine. Every transition the UI can see goes through [`next`].
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RecState {
    #[default]
    Idle,
    Starting,
    Recording,
    Stopping,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecEvent {
    Start,
    Started,
    Stop,
    Stopped,
    Fail,
}

/// None = the event is not allowed in this state and must be ignored.
pub fn next(s: RecState, e: RecEvent) -> Option<RecState> {
    use {RecEvent::*, RecState::*};
    Some(match (s, e) {
        (Idle | Failed, Start) => Starting,
        (Starting, Started) => Recording,
        (Recording, Stop) => Stopping,
        (Stopping, Stopped) => Idle,
        (Starting | Recording | Stopping, Fail) => Failed,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{next, RecEvent::*, RecState::*};

    #[test]
    fn full_cycle() {
        let s = [Start, Started, Stop, Stopped].iter().try_fold(Idle, |s, e| next(s, *e));
        assert_eq!(s, Some(Idle));
    }

    #[test]
    fn double_presses_are_ignored() {
        assert_eq!(next(Starting, Start), None);
        assert_eq!(next(Recording, Start), None);
        assert_eq!(next(Stopping, Stop), None);
        assert_eq!(next(Idle, Stop), None);
    }

    #[test]
    fn failure_is_recoverable() {
        assert_eq!(next(Recording, Fail), Some(Failed));
        assert_eq!(next(Failed, Start), Some(Starting));
        assert_eq!(next(Idle, Fail), None);
    }
}
