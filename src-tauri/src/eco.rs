//! Pure throttle policy: settings + window state in, limits out.
//! Workers only ever read the resulting [`Policy`]; none of them look at Eco Mode directly.
use crate::settings::Settings;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub eco: bool,
    /// None = no automatic polling.
    pub froobies_poll_minutes: Option<u32>,
    pub export_workers: u32,
    /// New thumbnails, and only while the Snapback gallery is on screen.
    pub thumbnails: bool,
    /// Folder watchers run even when Snapback is not the visible module.
    pub background_watchers: bool,
    /// None = sampling paused (nobody is looking at it).
    pub telemetry_seconds: Option<u32>,
    /// None = DeskCtrl is not on screen, so nobody needs to know which program is in front.
    pub foreground_poll_seconds: Option<u32>,
    /// DeskCtrl may ask a device itself for its battery, if the user switched that on.
    pub device_checks: bool,
    /// Holistic may look for a new version when it starts. The button in Settings always may.
    pub update_checks: bool,
    pub animations: bool,
    pub blur: bool,
}

/// `hidden`: the window is minimised or gone. `view`: the module it shows otherwise.
pub fn policy(s: &Settings, hidden: bool, view: &str) -> Policy {
    let eco = s.general.eco_mode;
    let shows = |id| !hidden && view == id;
    let froobies = if s.froobies.only_when_open && !shows("froobies") {
        None
    } else if eco {
        (s.froobies.eco_poll_minutes > 0).then_some(s.froobies.eco_poll_minutes)
    } else {
        Some(s.froobies.poll_minutes)
    };
    Policy {
        eco,
        froobies_poll_minutes: froobies,
        export_workers: if eco { 1 } else { s.resources.max_export_workers },
        thumbnails: !eco && shows("snapback"),
        background_watchers: !eco,
        telemetry_seconds: match view {
            // The start screen shows no figures.
            _ if hidden || view == "home" => None,
            _ if eco => Some(s.resources.sample_seconds.max(10)),
            "settings" => Some(s.resources.sample_seconds),
            _ => Some(s.resources.sample_seconds.max(5)),
        },
        foreground_poll_seconds: shows("deskctrl").then_some(if eco { 5 } else { 2 }),
        device_checks: !eco,
        update_checks: !eco && s.general.check_updates,
        animations: !eco,
        blur: !eco && s.general.transparency && s.appearance.glassy(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(eco: bool) -> Settings {
        let mut s = Settings::default();
        s.general.eco_mode = eco;
        s.resources.max_export_workers = 3;
        s
    }

    #[test]
    fn normal_mode_uses_configured_limits() {
        let p = policy(&settings(false), false, "froobies");
        assert_eq!(p.froobies_poll_minutes, Some(15));
        assert_eq!(p.export_workers, 3);
        assert!(p.background_watchers && p.animations && p.blur && p.device_checks && p.update_checks);
        let mut quiet = settings(false);
        quiet.general.check_updates = false;
        assert!(!policy(&quiet, false, "home").update_checks);
    }

    #[test]
    fn eco_throttles_everything() {
        let p = policy(&settings(true), false, "froobies");
        assert_eq!(p.froobies_poll_minutes, Some(60));
        assert_eq!(p.export_workers, 1);
        assert_eq!(p.telemetry_seconds, Some(10));
        assert!(!p.background_watchers && !p.animations && !p.blur && !p.device_checks && !p.update_checks);
        assert!(!policy(&settings(true), false, "snapback").thumbnails);
    }

    #[test]
    fn modules_only_work_while_they_are_on_screen() {
        let s = settings(false);
        for (view, froobies, deck, thumbs) in
            [("froobies", true, false, false), ("deskctrl", false, true, false), ("snapback", false, false, true), ("editor", false, false, false)]
        {
            let p = policy(&s, false, view);
            assert_eq!((p.froobies_poll_minutes.is_some(), p.foreground_poll_seconds.is_some(), p.thumbnails), (froobies, deck, thumbs), "{view}");
            let p = policy(&s, true, view);
            assert_eq!((p.froobies_poll_minutes, p.foreground_poll_seconds, p.telemetry_seconds, p.thumbnails), (None, None, None, false), "{view}");
        }
    }

    #[test]
    fn resources_are_measured_only_where_they_are_shown() {
        let s = settings(false);
        let every = |view| policy(&s, false, view).telemetry_seconds;
        assert_eq!((every("home"), every("settings"), every("editor")), (None, Some(2), Some(5)));
    }

    #[test]
    fn opaque_themes_need_no_backdrop() {
        let mut s = settings(false);
        s.appearance.theme = "oled".into();
        assert!(!policy(&s, false, "home").blur);
        s.appearance.theme = "daylight".into();
        assert!(policy(&s, false, "home").blur);
        s.general.transparency = false;
        assert!(!policy(&s, false, "home").blur);
    }

    #[test]
    fn eco_zero_means_manual_only() {
        let mut s = settings(true);
        s.froobies.eco_poll_minutes = 0;
        assert_eq!(policy(&s, false, "froobies").froobies_poll_minutes, None);
    }

    #[test]
    fn offers_can_be_checked_in_the_background_on_request() {
        let mut s = settings(false);
        s.froobies.only_when_open = false;
        assert_eq!(policy(&s, true, "editor").froobies_poll_minutes, Some(15));
    }

    #[test]
    fn eco_interval_can_never_be_shorter_than_normal() {
        let mut s = settings(true);
        s.froobies.poll_minutes = 120;
        s.froobies.eco_poll_minutes = 30;
        assert_eq!(policy(&s.sanitized(), false, "froobies").froobies_poll_minutes, Some(120));
    }
}
