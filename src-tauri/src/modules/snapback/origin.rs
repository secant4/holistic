//! Tells a game clip from a desktop recording: by the program in front while capturing, or by how other recorders name
//! and sort their files. Read-only: paths, window titles, and the list of games Windows keeps for its Game Bar.
use crate::foreground::{self, Front};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Game,
    Desktop,
    Browser,
    #[default]
    Unknown,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Desktop => "desktop",
            Self::Browser => "browser",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Origin {
    pub kind: Kind,
    /// Empty unless this is a game.
    pub game: String,
}

impl Origin {
    fn new(kind: Kind) -> Self {
        Self { kind, game: String::new() }
    }
    fn game(name: impl Into<String>) -> Self {
        Self { kind: Kind::Game, game: name.into() }
    }
}

const BROWSERS: &[&str] = &[
    "chrome", "msedge", "firefox", "brave", "opera", "opera_gx", "vivaldi", "arc", "zen", "librewolf", "waterfox", "thorium", "chromium",
];
/// Programs that are never a game, even when they run fullscreen or sit in a games folder.
const DESKTOP: &[&str] = &[
    "explorer", "searchhost", "startmenuexperiencehost", "shellexperiencehost", "applicationframehost", "lockapp", "taskmgr", "obs64", "obs32",
    "medal", "holistic", "claude", "discord", "slack", "ms-teams", "teams", "zoom", "spotify", "steam", "steamwebhelper", "epicgameslauncher",
    "riotclientservices", "riotclientux", "riotclientuxrender", "riot client", "leagueclientux", "leagueclientuxrender", "battle.net", "galaxyclient",
    "eadesktop", "ubisoftconnect", "upc", "vlc", "mpv", "mpc-hc64", "mpc-be64", "wmplayer", "photos", "parsecd", "mstsc", "code", "cursor", "devenv",
    "windowsterminal", "powershell", "pwsh", "cmd", "notepad", "blender", "photoshop", "adobe premiere pro", "afterfx", "resolve", "unity",
    "unrealeditor", "godot", "robloxstudiobeta", "winword", "excel", "powerpnt", "outlook", "acrobat", "wallpaper64", "wallpaper32",
];
/// Names that neither the path nor the file name gives away.
const TITLES: &[(&str, &str)] = &[
    ("valorant-win64-shipping", "VALORANT"), ("cs2", "Counter-Strike 2"), ("league of legends", "League of Legends"),
    ("robloxplayerbeta", "Roblox"), ("fortniteclient-win64-shipping", "Fortnite"), ("genshinimpact", "Genshin Impact"),
    ("starrail", "Honkai: Star Rail"), ("zenlesszonezero", "Zenless Zone Zero"), ("r5apex", "Apex Legends"), ("r5apex_dx12", "Apex Legends"),
    ("wutheringwaves", "Wuthering Waves"), ("gta5", "Grand Theft Auto V"), ("gta5_enhanced", "Grand Theft Auto V"), ("overwatch", "Overwatch 2"),
    ("rocketleague", "Rocket League"), ("osu!", "osu!"), ("marvel-win64-shipping", "Marvel Rivals"), ("deadlock", "Deadlock"),
];
/// The folder right behind one of these is the game's own.
const LIBRARIES: &[&str] = &["steamapps\\common", "epic games", "riot games", "xboxgames", "gog games", "gog galaxy\\games", "ea games", "origin games", "ubisoft game launcher\\games", "hoyoplay\\games"];
/// Files that game engines and stores put next to the program.
const MARKERS: &[&str] = &["UnityPlayer.dll", "GameAssembly.dll", "steam_api64.dll", "steam_api.dll", "EOSSDK-Win64-Shipping.dll", "steam_appid.txt"];

fn stem(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// `C:\…\steamapps\common\Deep Rock Galactic\FSD.exe` → `Deep Rock Galactic`.
fn library_folder(exe: &Path) -> Option<String> {
    let path = exe.to_string_lossy();
    let lower = path.to_lowercase();
    // Lowercasing some letters changes their length; without a safe position there is no name.
    let after = LIBRARIES.iter().find_map(|l| lower.find(&format!("\\{l}\\")).map(|at| at + l.len() + 2))?;
    let (folder, _) = path.get(after..)?.split_once('\\')?;
    Some(folder.trim().to_string()).filter(|f| !f.is_empty())
}

/// `FactoryGameSteam-Win64-Shipping` → `Factory Game Steam`.
fn readable(stem: &str) -> String {
    let cut = ["-win64", "-win32", "_win64", "_win32", "-wingdk", "_x64", ".x64"].iter().filter_map(|s| stem.to_lowercase().find(s)).min();
    let mut out = String::new();
    let mut previous = ' ';
    for c in stem.get(..cut.unwrap_or(stem.len())).unwrap_or(stem).chars() {
        let c = if c == '_' { ' ' } else { c };
        if c.is_uppercase() && previous.is_lowercase() {
            out.push(' ');
        }
        out.push(c);
        previous = c;
    }
    out.trim().to_string()
}

fn clean_title(title: &str) -> String {
    title.replace(['™', '®', '©'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `listed`: on Windows' own list of games. `marked`: game engine files lie next to the program.
fn classify(f: &Front, listed: bool, marked: bool) -> Origin {
    let name = stem(&f.exe);
    let key = name.to_lowercase();
    if BROWSERS.contains(&key.as_str()) {
        return Origin::new(Kind::Browser);
    }
    if DESKTOP.contains(&key.as_str()) {
        return Origin::new(Kind::Desktop);
    }
    // Java runs anything, so only the title can tell.
    if matches!(key.as_str(), "javaw" | "java") {
        return if f.title.starts_with("Minecraft") { Origin::game("Minecraft") } else { Origin::new(Kind::Desktop) };
    }
    if let Some((_, title)) = TITLES.iter().find(|(exe, _)| *exe == key) {
        return Origin::game(*title);
    }
    let folder = library_folder(&f.exe);
    if folder.is_none() && !listed && !marked && !key.ends_with("-win64-shipping") {
        // An unknown program that fills the screen could be either. Do not guess.
        return Origin::new(if f.fullscreen { Kind::Unknown } else { Kind::Desktop });
    }
    let title = clean_title(&f.title);
    Origin::game(match folder {
        Some(folder) => folder,
        None if (2..=60).contains(&title.chars().count()) => title,
        None => readable(&name),
    })
}

/// Windows notes every game it has seen, for its Game Bar.
fn listed_by_windows(exe: &Path) -> bool {
    use windows::{
        core::{w, HSTRING, PWSTR},
        Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ},
    };
    let wanted = exe.to_string_lossy().to_lowercase();
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("System\\GameConfigStore\\Children"), None, KEY_READ, &mut root).is_err() {
            return false;
        }
        let mut found = false;
        for i in 0..2000 {
            let mut key = [0u16; 256];
            let mut len = key.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(key.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            let mut value = [0u16; 1024];
            let mut bytes = size_of_val(&value) as u32;
            let child = HSTRING::from_wide(&key[..len as usize]);
            if RegGetValueW(root, &child, w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(value.as_mut_ptr() as _), Some(&mut bytes)).is_ok() {
                let text = String::from_utf16_lossy(&value[..(bytes as usize / 2).saturating_sub(1)]);
                if text.to_lowercase() == wanted {
                    found = true;
                    break;
                }
            }
        }
        let _ = RegCloseKey(root);
        found
    }
}

fn of_front(f: &Front) -> Origin {
    let dir = f.exe.parent().unwrap_or(Path::new(""));
    classify(f, listed_by_windows(&f.exe), MARKERS.iter().any(|m| dir.join(m).is_file()))
}

/// The name of a game that has a window right now, in front or not. A launcher is not the game yet.
pub fn running_game() -> Option<String> {
    let programs = foreground::open_programs();
    let origins = programs.iter().filter(|f| !stem(&f.exe).to_lowercase().contains("launcher")).map(of_front);
    origins.into_iter().find(|o| o.kind == Kind::Game).map(|o| o.game)
}

/// Folders of recorders that name their files after the game.
const RECORDERS: &[&str] = &["medal", "holistic", "captures", "radeon relive", "shadowplay", "nvidia", "xbox"];
/// What recorders put in front of the date when they only know about the screen.
const SCREEN: &[&str] = &["", "replay", "desktop", "screen recording", "bildschirmaufnahme", "screenrecording", "monitor", "screen"];

/// The text before a date such as `2027-01-31` or `2027.01.31`, and whether the whole name is in Holistic's own form,
/// `Deadlock_2027-01-31_20-15-00`. That one is known in any folder.
fn before_date(stem: &str) -> Option<(&str, bool)> {
    let b = stem.as_bytes();
    let at = (0..b.len().saturating_sub(9)).find(|&i| {
        b[i..i + 10].iter().enumerate().all(|(n, c)| if n == 4 || n == 7 { b"-._".contains(c) } else { c.is_ascii_digit() })
    })?;
    let time = b.get(at + 10..at + 19).is_some_and(|t| t.iter().enumerate().all(|(n, c)| match n {
        0 => *c == b'_',
        3 | 6 => *c == b'-',
        _ => c.is_ascii_digit(),
    }));
    let own = time && at > 0 && b[at - 1] == b'_';
    Some((stem.get(..at)?.trim_end_matches([' ', '_', '-']).trim(), own))
}

/// A guess for files Holistic did not record itself.
pub fn of_file(path: &Path) -> Origin {
    let name = stem(path);
    let Some((prefix, own)) = before_date(&name) else {
        let lower = name.to_lowercase();
        let screen = SCREEN[3..6].iter().any(|s| lower.starts_with(s));
        return if screen { Origin::new(Kind::Desktop) } else { Origin::default() };
    };
    let lower = prefix.to_lowercase();
    if SCREEN.contains(&lower.as_str()) {
        return Origin::new(Kind::Desktop);
    }
    let folders: Vec<String> = path.parent().into_iter().flat_map(Path::components).map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    let recorder = own || folders.iter().any(|f| RECORDERS.contains(&f.as_str())) || folders.last() == Some(&lower) || name.to_lowercase().ends_with(".dvr");
    // Holistic's own names for when it did not know either.
    if !recorder || ["clip", "recording"].contains(&lower.as_str()) {
        return Origin::default();
    }
    if ["google chrome", "microsoft edge", "mozilla firefox", "firefox", "brave", "opera"].iter().any(|b| lower.ends_with(b)) {
        return Origin::new(Kind::Browser);
    }
    if DESKTOP.contains(&lower.as_str()) {
        return Origin::new(Kind::Desktop);
    }
    Origin::game(clean_title(prefix))
}

/// What was in front while capturing. Only changes are kept, so hours of one game are a single entry.
#[derive(Default)]
pub struct Watch {
    runs: VecDeque<(Instant, Origin)>,
    /// Looking a program up reads the registry and the disk, so once per program is enough.
    last: Option<(PathBuf, Origin)>,
}

impl Watch {
    pub fn see(&mut self, f: &Front, now: Instant) {
        let origin = match &self.last {
            Some((exe, o)) if *exe == f.exe => o.clone(),
            _ => of_front(f),
        };
        self.last = Some((f.exe.clone(), origin.clone()));
        self.note(origin, now);
    }

    fn note(&mut self, origin: Origin, now: Instant) {
        if self.runs.back().is_none_or(|(_, o)| *o != origin) {
            self.runs.push_back((now, origin));
        }
        if self.runs.len() > 600 {
            self.runs.pop_front();
        }
    }

    /// The origin of the last `window`. A fifth of the time in a game makes it a game clip: looking something up in
    /// between does not change what it is about.
    pub fn pick(&self, window: Duration, now: Instant) -> Origin {
        let from = now.checked_sub(window);
        let mut total: Vec<(Duration, &Origin)> = vec![];
        for (i, (start, origin)) in self.runs.iter().enumerate() {
            let end = self.runs.get(i + 1).map_or(now, |(t, _)| *t);
            let start = from.map_or(*start, |f| f.max(*start));
            // The newest entry counts even when it has only just begun.
            let time = end.saturating_duration_since(start).max(Duration::from_millis((i + 1 == self.runs.len()) as u64));
            match total.iter_mut().find(|(_, o)| *o == origin) {
                Some((t, _)) => *t += time,
                None => total.push((time, origin)),
            }
        }
        let all: Duration = total.iter().map(|(t, _)| *t).sum();
        let most = |list: &mut dyn Iterator<Item = &(Duration, &Origin)>| list.max_by_key(|(t, _)| *t).map(|(_, o)| (*o).clone());
        most(&mut total.iter().filter(|(t, o)| o.kind == Kind::Game && *t * 5 >= all)).or_else(|| most(&mut total.iter())).unwrap_or_default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(exe: &str, title: &str, fullscreen: bool) -> Front {
        Front { exe: exe.into(), title: title.into(), fullscreen }
    }
    fn guess(exe: &str, title: &str, fullscreen: bool, listed: bool, marked: bool) -> (&'static str, String) {
        let o = classify(&front(exe, title, fullscreen), listed, marked);
        (o.kind.as_str(), o.game)
    }

    /// Lists the open programs of this PC and what they count as.
    #[test]
    #[ignore]
    fn real_programs() {
        let t = Instant::now();
        let game = running_game();
        println!("running game: {game:?}, {:?}", t.elapsed());
        for p in foreground::open_programs() {
            println!("{:?} {}", of_front(&p).kind, stem(&p.exe));
        }
    }

    #[test]
    fn programs_are_told_apart() {
        let game = |n: &str| ("game", n.to_string());
        let other = |k: &'static str| (k, String::new());
        assert_eq!(guess(r"D:\Steam\steamapps\common\Deep Rock Galactic\FSD\Binaries\Win64\FSD-Win64-Shipping.exe", "DRG", true, false, false), game("Deep Rock Galactic"));
        assert_eq!(guess(r"C:\Riot Games\VALORANT\live\VALORANT-Win64-Shipping.exe", "VALORANT  ", true, false, false), game("VALORANT"));
        assert_eq!(guess(r"E:\x\StarRail.exe", "", false, false, false), game("Honkai: Star Rail"));
        assert_eq!(guess(r"E:\x\Indie.exe", "My Indie™ Game", false, false, true), game("My Indie Game"));
        assert_eq!(guess(r"E:\x\FactoryGameSteam-Win64-Shipping.exe", "", true, false, false), game("Factory Game Steam"));
        assert_eq!(guess(r"E:\x\Thing.exe", "Thing", true, true, false), game("Thing"));
        assert_eq!(guess(r"C:\jdk\javaw.exe", "Minecraft 1.21", false, true, false), game("Minecraft"));
        assert_eq!(guess(r"C:\jdk\javaw.exe", "IntelliJ", false, true, false), other("desktop"));
        assert_eq!(guess(r"C:\Program Files\Google\Chrome\Application\chrome.exe", "Steam", true, true, false), other("browser"));
        // The store client sits inside a games folder but is not a game.
        assert_eq!(guess(r"C:\Riot Games\Riot Client\RiotClientServices.exe", "Riot", false, false, false), other("desktop"));
        assert_eq!(guess(r"C:\x\obs64.exe", "OBS", true, false, false), other("desktop"));
        assert_eq!(guess(r"C:\x\tool.exe", "Tool", false, false, false), other("desktop"));
        assert_eq!(guess(r"C:\x\tool.exe", "Tool", true, false, false), other("unknown"));
    }

    #[test]
    fn files_of_other_recorders_are_recognised() {
        let of = |p: &str| {
            let o = of_file(Path::new(p));
            (o.kind.as_str(), o.game)
        };
        let game = |n: &str| ("game", n.to_string());
        let other = |k: &'static str| (k, String::new());
        assert_eq!(of(r"C:\Videos\Holistic\Clips\Wuthering Waves_2027-01-01_02-11-05.mp4"), game("Wuthering Waves"));
        assert_eq!(of(r"C:\Videos\Holistic\Clips\Clip_2027-01-01_02-11-05.mp4"), other("unknown"));
        assert_eq!(of(r"F:\mine\Deadlock_2027-01-01_02-11-05 (2).mp4"), game("Deadlock"));
        assert_eq!(of(r"F:\mine\Recording_2027-01-01_02-11-05.mp4"), other("unknown"));
        assert_eq!(of(r"F:\mine\Trip_2027-01-01.mp4"), other("unknown"));
        assert_eq!(of(r"C:\Videos\Apex Legends\Apex Legends 2026.05.01 - 20.11.33.04.DVR.mp4"), game("Apex Legends"));
        assert_eq!(of(r"C:\Videos\Desktop\Desktop 2026.05.01 - 20.11.33.04.DVR.mp4"), other("desktop"));
        assert_eq!(of(r"C:\Videos\Captures\Google Chrome 2026-05-01 20-11-33.mp4"), other("browser"));
        assert_eq!(of(r"D:\obs\2026-05-01 20-11-33.mkv"), other("desktop"));
        assert_eq!(of(r"D:\obs\Replay 2026-05-01 20-11-33.mkv"), other("desktop"));
        assert_eq!(of(r"C:\Videos\Screen Recordings\Screen Recording 2026-05-01 201133.mp4"), other("desktop"));
        // A family video is not a game just because its name holds a date.
        assert_eq!(of(r"C:\Videos\Birthday 2026-05-01.mp4"), other("unknown"));
        assert_eq!(of(r"C:\Videos\ünïcödé 2026.mp4"), other("unknown"));
    }

    #[test]
    fn a_glance_at_the_browser_does_not_change_a_game_clip() {
        let (mut w, t) = (Watch::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        assert_eq!(w.pick(Duration::from_secs(30), t), Origin::default());
        w.note(Origin::new(Kind::Desktop), at(0));
        w.note(Origin::game("Deadlock"), at(100));
        w.note(Origin::new(Kind::Browser), at(120));
        assert_eq!(w.pick(Duration::from_secs(30), at(130)).game, "Deadlock");
        // Long after the game, the same buffer holds only the browser.
        assert_eq!(w.pick(Duration::from_secs(30), at(200)).kind, Kind::Browser);
        // A whole recording from the start: 20 of 200 seconds are too few for a game.
        assert_eq!(w.pick(Duration::from_secs(200), at(200)).kind, Kind::Desktop);
        w.note(Origin::game("Deadlock"), at(200));
        assert_eq!(w.pick(Duration::from_secs(200), at(260)).game, "Deadlock");
    }
}
