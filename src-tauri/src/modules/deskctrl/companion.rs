//! Which makers' programs are installed and running. Read-only: the list of installed programs and the "App Paths" in the
//! registry, once per session or when the user reads again, and the names of running programs. No program is opened for
//! access, changed or closed. One is only started when the user clicks its button, and only if the table knows its name.
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use windows::{
    core::{w, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HWND},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
            Registry::{
                RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
            },
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

/// A program of the table.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Known {
    id: String,
    name: String,
    /// In lowercase: what its entry in the list of installed programs starts with.
    #[serde(rename = "match")]
    entry: Vec<String>,
    exe: Vec<String>,
    /// Parts that run without the program itself.
    running: Vec<String>,
    /// USB vendors whose devices it is for.
    vids: Vec<String>,
    /// In lowercase: words in the name of a device it is for.
    names: Vec<String>,
}

impl Known {
    fn is_for(&self, model: &str, name: &str) -> bool {
        let name = name.to_lowercase();
        self.vids.iter().any(|v| model.split(':').next() == Some(v)) || self.names.iter().any(|n| name.contains(n.as_str()))
    }
}

/// A program of the table that this PC has.
#[derive(Debug, Clone)]
pub struct Installed {
    known: Known,
    /// None = only the Start menu may know where it is.
    exe: Option<PathBuf>,
}

fn known_apps() -> Vec<Known> {
    serde_json::from_str(include_str!("apps.json")).expect("checked by a test")
}

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct App {
    id: String,
    name: String,
    pub running: bool,
}

#[derive(Default)]
struct Listed {
    name: String,
    folder: String,
    icon: String,
}

const UNINSTALL: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
const UNINSTALL_32: PCWSTR = w!("SOFTWARE\\Wow6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
const APP_PATHS: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths");

fn text(key: HKEY, child: &HSTRING, value: PCWSTR) -> String {
    let mut buf = [0u16; 1024];
    let mut bytes = size_of_val(&buf) as u32;
    let r = unsafe { RegGetValueW(key, child, value, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut bytes)) };
    if r.is_err() { String::new() } else { String::from_utf16_lossy(&buf[..(bytes as usize / 2).saturating_sub(1)]).trim().to_string() }
}

fn each_child(root: HKEY, path: PCWSTR, mut f: impl FnMut(HKEY, &HSTRING)) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, path, None, KEY_READ, &mut key).is_err() {
            return;
        }
        for i in 0..5000 {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            f(key, &HSTRING::from_wide(&name[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
}

fn scan(known: Vec<Known>) -> Vec<Installed> {
    let mut listed = vec![];
    for (root, path) in [(HKEY_LOCAL_MACHINE, UNINSTALL), (HKEY_LOCAL_MACHINE, UNINSTALL_32), (HKEY_CURRENT_USER, UNINSTALL)] {
        each_child(root, path, |key, child| {
            let name = text(key, child, w!("DisplayName")).to_lowercase();
            // The rest is only read for the few programs that matter.
            if known.iter().any(|k| k.entry.iter().any(|e| name.starts_with(e.as_str()))) {
                listed.push(Listed { name, folder: text(key, child, w!("InstallLocation")), icon: text(key, child, w!("DisplayIcon")) });
            }
        });
    }
    let mut paths = vec![];
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        each_child(root, APP_PATHS, |key, child| {
            let name = child.to_string();
            if known.iter().any(|k| k.exe.iter().any(|e| e.eq_ignore_ascii_case(&name))) {
                paths.push(PathBuf::from(text(key, child, PCWSTR::null()).trim_matches('"')));
            }
        });
    }
    known.into_iter().filter_map(|k| installed(k, &listed, &paths, &|p| p.is_file())).collect()
}

fn installed(known: Known, listed: &[Listed], paths: &[PathBuf], exists: &dyn Fn(&Path) -> bool) -> Option<Installed> {
    let is_ours = |p: &Path| p.file_name().is_some_and(|n| known.exe.iter().any(|e| n.eq_ignore_ascii_case(e)));
    let entry = listed.iter().find(|l| known.entry.iter().any(|e| l.name.starts_with(e.as_str())));
    let path = paths.iter().find(|p| is_ours(p));
    if entry.is_none() && path.is_none() {
        return None;
    }
    // `C:\…\App.exe,0`. Often this is an icon file or the uninstaller instead, so the name has to be one from the table.
    let icon = entry.and_then(|l| l.icon.trim_matches('"').split(',').next()).map(PathBuf::from);
    let in_folder = entry.filter(|l| !l.folder.is_empty()).into_iter().flat_map(|l| known.exe.iter().map(|e| Path::new(l.folder.trim_matches('"')).join(e)));
    let exe = path.cloned().into_iter().chain(in_folder).chain(icon).find(|p| is_ours(p) && exists(p));
    Some(Installed { known, exe })
}

static FOUND: Mutex<Option<Vec<Installed>>> = Mutex::new(None);

/// `again` looks anew. Otherwise once per session is enough.
pub fn on_this_pc(again: bool) -> Vec<Installed> {
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if again {
        *found = None;
    }
    found.get_or_insert_with(|| scan(known_apps())).clone()
}

/// File names of all running programs, in lowercase. Opens none of them.
pub fn running() -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut p).is_ok();
        while more {
            let end = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            out.push(String::from_utf16_lossy(&p.szExeFile[..end]).to_lowercase());
            more = Process32NextW(list, &mut p).is_ok();
        }
        let _ = CloseHandle(list);
    }
    out
}

fn runs(known: &Known, running: &[String]) -> bool {
    known.exe.iter().chain(&known.running).any(|e| running.contains(&e.to_lowercase()))
}

/// The maker's program for a device.
pub fn companion(installed: &[Installed], running: &[String], model: &str, name: &str) -> Option<App> {
    let known = &installed.iter().find(|i| i.known.is_for(model, name))?.known;
    Some(App { id: known.id.clone(), name: known.name.clone(), running: runs(known, running) })
}

pub fn has(installed: &[Installed], id: &str) -> bool {
    installed.iter().any(|i| i.known.id == id)
}

/// Services of anti-cheat software that run only together with a game.
const ANTI_CHEAT: &[(&str, &str)] = &[
    ("easyanticheat.exe", "Easy Anti-Cheat"), ("easyanticheat_eos.exe", "Easy Anti-Cheat"), ("beservice.exe", "BattlEye"),
    ("beservice_x64.exe", "BattlEye"), ("vgc.exe", "Riot Vanguard"),
];
pub fn anti_cheat(running: &[String]) -> Option<&'static str> {
    ANTI_CHEAT.iter().find(|(exe, _)| running.iter().any(|r| r == exe)).map(|(_, name)| *name)
}

/// A shortcut in the Start menu with the name of the program.
fn shortcut(known: &Known) -> Option<PathBuf> {
    fn look(dir: &Path, depth: u8, fits: &dyn Fn(&str) -> bool) -> Option<PathBuf> {
        let entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
        let hit = entries.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) && p.file_stem().is_some_and(|s| fits(&s.to_string_lossy().to_lowercase())));
        hit.cloned().or_else(|| entries.iter().filter(|p| depth > 0 && p.is_dir()).find_map(|p| look(p, depth - 1, fits)))
    }
    let fits = |name: &str| known.entry.iter().any(|e| name.starts_with(e.as_str())) && !name.contains("uninstall");
    ["ProgramData", "AppData"]
        .iter()
        .filter_map(std::env::var_os)
        .find_map(|d| look(&Path::new(&d).join("Microsoft\\Windows\\Start Menu\\Programs"), 2, &fits))
}

/// Starts an installed program of the table, as a double-click would.
pub fn start(id: &str) -> Result<(), String> {
    let i = on_this_pc(false).into_iter().find(|i| i.known.id == id).ok_or("That program is not installed")?;
    let path = i.exe.or_else(|| shortcut(&i.known)).ok_or(format!("Holistic did not find where {} is. Open it from the Start menu", i.known.name))?;
    let r = unsafe { ShellExecuteW(None::<HWND>, w!("open"), &HSTRING::from(path.as_path()), None, None, SW_SHOWNORMAL) };
    // Values up to 32 are errors.
    if r.0 as usize > 32 { Ok(()) } else { Err(format!("Windows could not open {}", i.known.name)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(id: &str) -> Known {
        known_apps().into_iter().find(|k| k.id == id).unwrap()
    }
    fn listed(name: &str, folder: &str, icon: &str) -> Listed {
        Listed { name: name.to_lowercase(), folder: folder.into(), icon: icon.into() }
    }

    #[test]
    fn the_list_of_programs_is_sound() {
        let lower = |l: &[String]| l.iter().all(|t| *t == t.to_lowercase());
        for k in known_apps() {
            assert!(!k.entry.is_empty() && lower(&k.entry) && lower(&k.names) && k.exe.iter().all(|e| e.ends_with(".exe")), "{}", k.id);
        }
    }

    #[test]
    fn only_programs_of_the_table_can_be_started() {
        let all = |_: &Path| true;
        let exe = |id: &str, l: &[Listed], p: &[PathBuf]| installed(known(id), l, p, &all).map(|i| i.exe);
        assert_eq!(exe("aula", &[listed("AULA F75", r"C:\AULA\F75\", r"C:\AULA\F75\uninstall.dll")], &[]), Some(Some(r"C:\AULA\F75\OemDrv.exe".into())));
        assert_eq!(exe("synapse", &[listed("Razer Synapse", "", r"C:\Razer\synapse.ico")], &[]), Some(None), "an icon is no program");
        assert_eq!(exe("ghub", &[listed("Logitech G HUB", "", r"C:\LGHUB\unins000.exe,0")], &[]), Some(None), "never the uninstaller");
        assert_eq!(exe("icue", &[], &[r"C:\Corsair\iCUE.exe".into()]), Some(Some(r"C:\Corsair\iCUE.exe".into())));
        assert_eq!(exe("openrgb", &[listed("Razer Synapse", "", "")], &[]), None);
        assert!(start("calc").is_err());
    }

    #[test]
    fn devices_find_their_program() {
        let pc = [Installed { known: known("synapse"), exe: None }, Installed { known: known("aula"), exe: None }];
        let app = |model, name| companion(&pc, &["razerappengine.exe".into()], model, name);
        assert_eq!(app("1532:00C1", "Viper").map(|a| (a.name, a.running)), Some(("Razer Synapse".into(), true)));
        assert_eq!(app("3554:FA09", "AULA F75").map(|a| (a.id, a.running)), Some(("aula".into(), false)));
        assert_eq!(app("046D:C547", "G Pro"), None, "not installed");
        assert_eq!(app("", ""), None);
    }

    #[test]
    fn running_programs_are_seen_without_opening_them() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(running().contains(&me));
        assert_eq!(anti_cheat(&["beservice.exe".into()]), Some("BattlEye"));
        assert_eq!(anti_cheat(&["vgtray.exe".into()]), None, "that one runs all day");
    }

    /// What this PC has, and how long the search takes.
    #[test]
    #[ignore]
    fn real_programs() {
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let found = on_this_pc(true);
            println!("registry {:?}: {:?}", t.elapsed(), found.iter().map(|i| (&i.known.name, &i.exe)).collect::<Vec<_>>());
        }
        let t = std::time::Instant::now();
        println!("{} programs running, {:?}, anti-cheat {:?}", running().len(), t.elapsed(), anti_cheat(&running()));
        for i in on_this_pc(false).iter().filter(|i| i.exe.is_none()) {
            println!("{} in the Start menu: {:?}", i.known.name, shortcut(&i.known));
        }
    }
}
