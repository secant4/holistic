use crate::{db::Db, error::Result, paths};
use serde::{Deserialize, Serialize};

fn p(path: std::path::PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub general: General,
    pub modules: Modules,
    pub paths: Paths,
    pub capture: Capture,
    pub hotkeys: Hotkeys,
    pub froobies: Froobies,
    #[serde(alias = "deckctrl")]
    pub deskctrl: Deskctrl,
    pub resources: Resources,
    pub appearance: Appearance,
    pub home: Home,
    pub sound: Sound,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct General {
    pub eco_mode: bool,
    pub transparency: bool,
    pub rail_collapsed: bool,
    /// Closing the window keeps Holistic in the tray instead of ending it.
    pub close_to_tray: bool,
    /// While capturing, a window nobody can see is closed to the tray so WebView2 gives its memory back.
    pub free_window_in_game: bool,
    /// Ask GitHub once when Holistic starts.
    pub check_updates: bool,
    /// Open in the tray at sign-in. The entry in Windows decides; this follows it, see `autostart.rs`.
    pub start_with_windows: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Modules {
    pub capture: bool,
    pub editor: bool,
    pub snapback: bool,
    #[serde(alias = "deckctrl")]
    pub deskctrl: bool,
    pub froobies: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Paths {
    pub recordings: String,
    pub clips: String,
    pub proxies: String,
    pub exports: String,
    /// Bulk drive folder for "archive". Empty until the user picks one.
    pub archive: String,
    /// Empty = look next to the app, then on PATH.
    pub ffmpeg: String,
    pub min_free_gb: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RateMode {
    Cbr,
    Cqp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Capture {
    /// `display:<n>` or `window:<title>`.
    pub source: String,
    /// Output height; 0 keeps the source size.
    pub height: u32,
    pub fps: u32,
    /// An FFmpeg encoder, or `auto` for whatever fits the graphics card.
    pub encoder: String,
    pub rate_mode: RateMode,
    pub bitrate_kbps: u32,
    pub cqp: u32,
    /// Empty = off, `default` = follow Windows, otherwise a device ID. Each becomes its own track.
    pub desktop_audio: String,
    pub mic: String,
    pub replay_seconds: u32,
    /// The buffer has its own bitrate, as that decides how much memory it needs.
    pub replay_kbps: u32,
    /// Hard limit for the buffer. Past it, the oldest seconds go even if the clip gets shorter.
    pub replay_memory_mb: u32,
    /// AMD's capture leaves the mouse pointer out; this picks a slightly heavier one that has it.
    pub replay_pointer: bool,
    /// "Clipped 30s" on top of whatever is on screen when a clip is saved.
    pub clip_banner: bool,
    /// Switch the replay buffer on whenever Holistic starts.
    pub replay_on_start: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkeys {
    pub record: String,
    pub clip: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Froobies {
    pub poll_minutes: u32,
    /// 0 = manual refresh only while Eco Mode is on.
    pub eco_poll_minutes: u32,
    /// Nothing is fetched unless Froobies is on screen.
    pub only_when_open: bool,
    pub gamerpower: bool,
    pub epic: bool,
    pub cheapshark: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Deskctrl {
    /// Runtime opt-in; also needs a build with the `hid` feature.
    pub hid_enabled: bool,
    /// Ask devices themselves for their battery and settings. Needs the same feature.
    pub ask_battery: bool,
    /// Set colors through an OpenRGB server on this PC.
    pub open_rgb: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Resources {
    pub sample_seconds: u32,
    pub max_export_workers: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    /// One of [`THEMES`].
    pub theme: String,
    /// `#rrggbb`, or empty for the theme's own.
    pub accent: String,
    /// One of [`LAYOUTS`].
    pub layout: String,
    /// Which edge the rail is on, one of [`RAIL_PLACEMENTS`].
    pub rail_placement: String,
    /// One of [`DOCK_PLACEMENTS`]. A new installation has it at the top; whoever had a dock before the choice existed
    /// keeps it where it was.
    #[serde(default = "dock_before_the_choice")]
    pub dock_placement: String,
    /// The handwritten name when the program starts.
    pub intro: bool,
    /// How dense the glass of the translucent themes is, within [`GLASS`]. Kept while Eco Mode or a matte theme ignores it.
    pub glass_opacity: f64,
}

fn dock_before_the_choice() -> String {
    "bottom".into()
}

/// What the start screen shows. The page decides which tiles exist, so unknown names do no harm.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Home {
    pub order: Vec<String>,
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
    pub compact: bool,
    /// The guided tour was finished or dismissed, so Home stops pointing at it.
    pub tour_seen: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sound {
    pub enabled: bool,
    /// Percent.
    pub volume: u32,
    pub clicks: bool,
    pub typing: bool,
    /// One of [`SOUND_PROFILES`].
    pub profile: String,
    /// The chime when a clip is saved.
    pub chime: bool,
}

// The first of each list is the default.
pub const THEMES: [&str; 8] = ["liquid", "aurora", "slate", "obsidian", "daylight", "parchment", "oled", "contrast"];
/// Lowest, highest and default opacity. Same values as in `look.ts` and `index.css`.
pub const GLASS: (f64, f64, f64) = (0.25, 0.95, 0.65);
pub const LAYOUTS: [&str; 3] = ["dock", "rail", "focus"];
pub const RAIL_PLACEMENTS: [&str; 4] = ["left", "right", "top", "bottom"];
pub const DOCK_PLACEMENTS: [&str; 2] = ["top", "bottom"];
pub const SOUND_PROFILES: [&str; 3] = ["pom", "tactile", "muted"];

impl Appearance {
    /// Themes that let the desktop shine through.
    pub fn glassy(&self) -> bool {
        matches!(self.theme.as_str(), "liquid" | "aurora" | "slate" | "daylight" | "parchment")
    }
    pub fn light(&self) -> bool {
        matches!(self.theme.as_str(), "daylight" | "parchment")
    }

    /// For what Holistic draws outside its window. Same colours as in `index.css`.
    pub fn accent_rgb(&self) -> [u8; 3] {
        let own = match self.theme.as_str() {
            "obsidian" => "#e6b873",
            "slate" => "#8fb4d9",
            "daylight" => "#2763c4",
            "oled" => "#5ee0b5",
            "aurora" => "#93a8ff",
            "parchment" => "#8f4818",
            "contrast" => "#ffd94a",
            _ => "#7cc0ff",
        };
        let n = u32::from_str_radix(if self.accent.is_empty() { own } else { &self.accent }.trim_start_matches('#'), 16).unwrap_or(0x7cc0ff);
        [(n >> 16) as u8, (n >> 8) as u8, n as u8]
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: THEMES[0].into(),
            accent: String::new(),
            layout: LAYOUTS[0].into(),
            rail_placement: RAIL_PLACEMENTS[0].into(),
            dock_placement: DOCK_PLACEMENTS[0].into(),
            intro: true,
            glass_opacity: GLASS.2,
        }
    }
}
impl Default for Sound {
    fn default() -> Self {
        Self { enabled: true, volume: 40, clicks: true, typing: true, profile: SOUND_PROFILES[0].into(), chime: true }
    }
}
impl Default for General {
    fn default() -> Self {
        Self { eco_mode: false, transparency: true, rail_collapsed: false, close_to_tray: true, free_window_in_game: true, check_updates: true, start_with_windows: false }
    }
}
impl Default for Modules {
    fn default() -> Self {
        Self { capture: true, editor: true, snapback: true, deskctrl: true, froobies: true }
    }
}
impl Modules {
    pub fn enabled(&self, id: &str) -> bool {
        match id {
            "capture" => self.capture,
            "editor" => self.editor,
            "snapback" => self.snapback,
            "deskctrl" => self.deskctrl,
            "froobies" => self.froobies,
            _ => true,
        }
    }
}
impl Default for Paths {
    fn default() -> Self {
        let media = paths::media_dir();
        Self {
            recordings: p(media.join("Recordings")),
            clips: p(media.join("Clips")),
            proxies: p(paths::cache_dir().join("proxies")),
            exports: p(media.join("Exports")),
            archive: String::new(),
            ffmpeg: String::new(),
            min_free_gb: 10,
        }
    }
}
impl Default for Capture {
    fn default() -> Self {
        Self {
            source: "display:0".into(),
            height: 0,
            fps: 60,
            encoder: crate::ffmpeg::AUTO.into(),
            rate_mode: RateMode::Cbr,
            bitrate_kbps: 20_000,
            cqp: 22,
            desktop_audio: "default".into(),
            mic: String::new(),
            replay_seconds: 30,
            replay_kbps: 10_000,
            replay_memory_mb: 48,
            replay_pointer: false,
            clip_banner: true,
            replay_on_start: false,
        }
    }
}
impl Default for Hotkeys {
    fn default() -> Self {
        Self { record: "Ctrl+Alt+F9".into(), clip: "Ctrl+Alt+F10".into() }
    }
}
impl Default for Froobies {
    fn default() -> Self {
        Self {
            poll_minutes: 15,
            eco_poll_minutes: 60,
            only_when_open: true,
            gamerpower: true,
            epic: true,
            cheapshark: true,
        }
    }
}
impl Default for Resources {
    fn default() -> Self {
        Self { sample_seconds: 2, max_export_workers: 2 }
    }
}

impl Settings {
    /// Clamp anything a hand-edited database or a UI bug could push out of range.
    pub fn sanitized(mut self) -> Self {
        let c = &mut self.capture;
        c.fps = c.fps.clamp(10, 240);
        c.bitrate_kbps = c.bitrate_kbps.clamp(1_000, 200_000);
        c.cqp = c.cqp.clamp(10, 45);
        c.replay_seconds = c.replay_seconds.clamp(5, 600);
        c.replay_kbps = c.replay_kbps.clamp(2_000, 60_000);
        c.replay_memory_mb = c.replay_memory_mb.clamp(16, 1024);
        self.froobies.poll_minutes = self.froobies.poll_minutes.clamp(5, 1440);
        self.froobies.eco_poll_minutes = match self.froobies.eco_poll_minutes {
            0 => 0,
            m => m.clamp(self.froobies.poll_minutes, 1440),
        };
        self.resources.sample_seconds = self.resources.sample_seconds.clamp(1, 60);
        self.resources.max_export_workers = self.resources.max_export_workers.clamp(1, 4);
        let a = &mut self.appearance;
        let known = |v: &mut String, list: &[&str]| {
            if !list.contains(&v.as_str()) {
                *v = list[0].into()
            }
        };
        known(&mut a.theme, &THEMES);
        known(&mut a.layout, &LAYOUTS);
        known(&mut a.rail_placement, &RAIL_PLACEMENTS);
        known(&mut a.dock_placement, &DOCK_PLACEMENTS);
        if a.accent.len() != 7 || !a.accent.starts_with('#') || !a.accent[1..].bytes().all(|c| c.is_ascii_hexdigit()) {
            a.accent.clear();
        }
        a.glass_opacity = if a.glass_opacity.is_finite() { (a.glass_opacity.clamp(GLASS.0, GLASS.1) * 100.0).round() / 100.0 } else { GLASS.2 };
        known(&mut self.sound.profile, &SOUND_PROFILES);
        self.sound.volume = self.sound.volume.min(100);
        for list in [&mut self.home.order, &mut self.home.pinned, &mut self.home.hidden] {
            list.truncate(32);
        }
        let d = Paths::default();
        let fix = |v: &mut String, d: String| {
            if v.trim().is_empty() {
                *v = d
            }
        };
        fix(&mut self.paths.recordings, d.recordings);
        fix(&mut self.paths.clips, d.clips);
        fix(&mut self.paths.proxies, d.proxies);
        fix(&mut self.paths.exports, d.exports);
        self
    }

    pub fn load(db: &Db) -> Self {
        db.get_setting("app")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save(&self, db: &Db) -> Result<()> {
        db.set_setting("app", &serde_json::to_string(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the previous version stored. Nothing the user chose may be lost by the new names.
    #[test]
    fn settings_from_before_deskctrl_still_load() {
        let old = r#"{"general":{"ecoMode":true},"modules":{"deckctrl":false},"deckctrl":{"hidEnabled":true},"capture":{"replaySeconds":60}}"#;
        let s = serde_json::from_str::<Settings>(old).unwrap().sanitized();
        assert!(s.general.eco_mode && !s.modules.deskctrl && s.modules.editor && s.deskctrl.hid_enabled);
        assert_eq!((s.capture.replay_seconds, s.appearance.theme.as_str(), s.capture.clip_banner), (60, "liquid", true));
        assert!(!s.general.start_with_windows && !s.capture.replay_on_start, "both wait for the user to ask");
        let new = serde_json::to_string(&s).unwrap();
        assert!(new.contains("deskctrl") && !new.contains("deckctrl"));
        assert_eq!(serde_json::from_str::<Settings>(&new).unwrap(), s);
    }

    #[test]
    fn unknown_looks_fall_back() {
        let odd = || "ring".to_string();
        let appearance = Appearance { theme: "neon".into(), accent: "#12é45".into(), layout: odd(), rail_placement: odd(), dock_placement: odd(), intro: false, glass_opacity: f64::NAN };
        let sound = Sound { profile: "loud".into(), volume: 900, ..Default::default() };
        let s = Settings { appearance, sound, ..Default::default() }.sanitized();
        assert_eq!(s.appearance, Appearance { intro: false, ..Default::default() });
        assert_eq!((s.sound.profile.as_str(), s.sound.volume), ("pom", 100));
        assert_eq!(s.appearance.accent_rgb(), [0x7c, 0xc0, 0xff]);
        assert_eq!(Appearance { accent: "#102030".into(), ..Default::default() }.accent_rgb(), [16, 32, 48]);
    }

    #[test]
    fn a_new_installation_opens_with_the_dock_on_top() {
        let db = Db::memory();
        let a = Settings::load(&db).appearance;
        assert_eq!((a.layout.as_str(), a.dock_placement.as_str(), a.rail_placement.as_str()), ("dock", "top", "left"));
        // An update moves nobody's navigation.
        let saved = |json: &str| serde_json::from_str::<Settings>(json).unwrap().sanitized().appearance;
        let a = saved(r#"{"appearance":{"theme":"obsidian","accent":"","layout":"dock","intro":true}}"#);
        assert_eq!((a.layout.as_str(), a.dock_placement.as_str()), ("dock", "bottom"));
        let a = saved(r#"{"appearance":{"theme":"obsidian","accent":"","layout":"rail","intro":true}}"#);
        assert_eq!((a.layout.as_str(), a.rail_placement.as_str()), ("rail", "left"));
    }

    #[test]
    fn glass_opacity_stays_in_range_and_survives_eco_mode() {
        let saved = |json: &str| serde_json::from_str::<Settings>(json).unwrap().sanitized().appearance.glass_opacity;
        assert_eq!(saved(r#"{"appearance":{"theme":"slate"}}"#), 0.65, "settings from before");
        assert_eq!((saved(r#"{"appearance":{"glassOpacity":0}}"#), saved(r#"{"appearance":{"glassOpacity":9}}"#)), (0.25, 0.95));
        assert_eq!(saved(r#"{"appearance":{"glassOpacity":0.40000001}}"#), 0.4);
        let db = Db::memory();
        let mut s = Settings::default();
        s.appearance.glass_opacity = 0.35;
        for (eco, theme) in [(true, "liquid"), (false, "oled"), (false, "liquid")] {
            s.general.eco_mode = eco;
            s.appearance.theme = theme.into();
            s.clone().sanitized().save(&db).unwrap();
            s = Settings::load(&db);
            assert_eq!(s.appearance.glass_opacity, 0.35);
        }
    }
}
