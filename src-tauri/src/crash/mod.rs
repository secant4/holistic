//! Why did it crash? Holistic keeps a short diary while it runs (`journal`). If that did not end well, the next start puts it
//! next to what Windows wrote down (`events`) and decides which of the two went down, and how. The page puts it into words
//! (`src/lib/crash.ts`). Nothing is sent from here: a report is a link that the user opens.
mod events;
pub mod journal;
mod pc;
pub mod webview;

use crate::{db::Db, error::Result, paths, state::now_ms, state::AppState};
use events::Event;
use journal::{Kind, Session};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};
use tauri::{AppHandle, Manager, State};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// How far back "Crashes" in Settings looks.
const HISTORY: i64 = 30 * DAY;
const KEPT: usize = 10;
const SHOWN: usize = 20;
/// Entries of the diary that go into a report.
const STEPS: usize = 8;
const CRASHES: &str = "crashes";

/// Mirrors `Cause` in ipc.ts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Cause {
    /// Windows stopped itself. The code says why.
    BlueScreen { code: u32, params: Vec<String> },
    /// The PC went off or froze so hard that Windows could not write anything. `button`: somebody held the power button.
    PowerLoss { button: bool },
    /// Windows had to restart the graphics driver, and carried on.
    DriverReset { code: String },
    /// Windows closed a program because of an error in `module`.
    Fault { program: String, module: String, code: String, offset: String },
    Hang,
    /// An error in Holistic's own code.
    Panic { message: String },
    /// WebView2, which draws the window, ended.
    Page { message: String },
    /// Gone without an error and without a goodbye: another program or the Task Manager ended it.
    Closed,
    /// Like `Closed`, but Windows' log could not be read.
    Unknown,
}

impl Cause {
    /// Two records of the same kind at the same time are the same crash.
    fn class(&self) -> u8 {
        match self {
            Cause::BlueScreen { .. } | Cause::PowerLoss { .. } => 0,
            Cause::DriverReset { .. } => 1,
            _ => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    at: i64,
    text: String,
}

/// Mirrors `Incident` in ipc.ts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Incident {
    /// The last sign of life.
    at: i64,
    /// When the PC was on again, if it went down.
    back: Option<i64>,
    cause: Cause,
    /// Holistic's version. Empty for what only Windows' log knows about: then nobody can say whether Holistic was running.
    version: String,
    /// What was going on in Holistic.
    running: Vec<String>,
    steps: Vec<Moment>,
    /// Failures of the graphics driver during the same run that Windows survived.
    resets: Vec<Moment>,
    /// Hardware errors that Windows noted during the same run.
    hardware: usize,
    os: String,
    pc: pc::Pc,
}

impl Incident {
    fn same(&self, other: &Self) -> bool {
        let time = |i: &Self| i.back.unwrap_or(i.at);
        self.cause.class() == other.cause.class() && (time(self) - time(other)).abs() < 10 * MINUTE
    }

    /// It may happen again as soon as the same capture starts.
    fn while_capturing(&self) -> bool {
        self.cause.class() < 2 && !self.running.is_empty()
    }
}

struct Logs {
    /// None: could not be read.
    system: Option<Vec<Event>>,
    application: Vec<Event>,
}

impl Logs {
    fn since(t: i64) -> Self {
        Self { system: events::system(t), application: events::application(t) }
    }

    fn system(&self) -> &[Event] {
        self.system.as_deref().unwrap_or_default()
    }

    fn faults<'a>(&'a self, program: &'a str) -> impl Iterator<Item = (i64, Cause)> + 'a {
        self.application.iter().filter_map(move |e| {
            let value = |name: &str, place| Some(e.get(name)).filter(|v| !v.is_empty()).unwrap_or(e.at_place(place)).to_string();
            let cause = match e.id {
                1000 => Cause::Fault {
                    program: value("AppName", 0),
                    module: value("ModuleName", 3),
                    code: value("ExceptionCode", 6).trim_start_matches("0x").to_string(),
                    offset: value("FaultingOffset", 7).trim_start_matches("0x").trim_start_matches('0').to_string(),
                },
                1002 => Cause::Hang,
                _ => return None,
            };
            value("AppName", 0).eq_ignore_ascii_case(program).then_some((e.at, cause))
        })
    }

    /// Code and time of each failure of the graphics driver, oldest first.
    fn resets(&self) -> Vec<Moment> {
        let mut all: Vec<Moment> = self.application.iter().filter_map(Event::live_dump).map(|(text, at)| Moment { at, text }).collect();
        // Mostly Windows notes the same failure in both logs. The dump has the better code, but only the minute.
        let known: Vec<i64> = all.iter().filter(|r| is_timeout(r)).map(|r| r.at).collect();
        let noted = self.system().iter().filter(|e| e.is("Display", 4101) && !known.iter().any(|k| (e.at - k).abs() < 2 * MINUTE));
        all.extend(noted.map(|e| Moment { at: e.at, text: "4101".into() }));
        all.sort_by(|a, b| (a.at, &a.text).cmp(&(b.at, &b.text)));
        all.dedup();
        all
    }

    fn hardware(&self, from: i64, to: i64) -> usize {
        self.system().iter().filter(|e| e.provider == "Microsoft-Windows-WHEA-Logger" && (from..=to).contains(&e.at)).count()
    }

    /// Each time the PC came back without having been shut down.
    fn downs(&self) -> Vec<Down> {
        self.system().iter().filter(|e| e.is("Microsoft-Windows-Kernel-Power", 41)).map(|e| self.down(e)).collect()
    }

    fn down(&self, power: &Event) -> Down {
        let away = |e: &&Event| (e.at - power.at).abs();
        // The closest one, as a PC can crash again within minutes.
        let near = |provider, id| self.system().iter().filter(|e| e.is(provider, id) && away(e) < 10 * MINUTE).min_by_key(away);
        let alive = near("EventLog", 6008).and_then(Event::last_alive).filter(|t| *t <= power.at);
        let (mut code, mut params) = (number(power.get("BugcheckCode")), vec![]);
        if code != 0 {
            params = (1..=4).map(|i| power.get(&format!("BugcheckParameter{i}")).to_string()).collect();
        } else if let Some(e) = near("Microsoft-Windows-WER-SystemErrorReporting", 1001) {
            // "0x00000119 (0x0000000000000002, 0x…, 0x…, 0x…)"
            let (c, p) = e.at_place(0).split_once('(').unwrap_or((e.at_place(0), ""));
            code = number(c.trim());
            params = p.trim_end_matches(')').split(',').map(|v| format!("{:#x}", long(v.trim()))).collect();
        }
        let pressed = power.get("LongPowerButtonPressDetected") == "true" || long(power.get("PowerButtonTimestamp")) != 0;
        let cause = if code == 0 { Cause::PowerLoss { button: pressed } } else { Cause::BlueScreen { code, params } };
        Down { at: alive.unwrap_or(power.at), back: power.at, cause }
    }
}

struct Down {
    at: i64,
    back: i64,
    cause: Cause,
}

fn long(text: &str) -> u64 {
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => text.parse(),
    }
    .unwrap_or(0)
}

fn number(text: &str) -> u32 {
    long(text) as u32
}

/// Timeouts of the graphics card. Windows makes the same kind of record for lesser things, which are no reason to speak up.
fn is_timeout(reset: &Moment) -> bool {
    matches!(reset.text.as_str(), "117" | "141" | "4101")
}

struct Verdict {
    at: i64,
    back: Option<i64>,
    cause: Cause,
}

/// None if all went well, or Windows was shut down.
fn judge(s: &Session, logs: &Logs) -> Option<Verdict> {
    let (last, ended) = (s.last(), s.ended());
    let went = |at, cause| Some(Verdict { at, back: None, cause });
    // Shutting down and signing out end every program, sometimes before it can write its last line.
    let left = |from: i64, to: i64| {
        let calm = |e: &&Event| e.is("Microsoft-Windows-Kernel-General", 13) || e.is("Microsoft-Windows-Winlogon", 7002);
        logs.system().iter().filter(calm).any(|e| (from..to).contains(&e.at))
    };
    let broke = logs.faults("Holistic.exe").find(|(at, _)| !ended && *at >= s.started());
    if let Some(d) = logs.downs().into_iter().find(|d| !ended && d.back > last && !left(last, d.back)) {
        // Long after Holistic had crashed, this is another story.
        if broke.as_ref().is_none_or(|(at, _)| d.at - at < 5 * MINUTE) {
            return Some(Verdict { at: d.at.max(last), back: Some(d.back), cause: d.cause });
        }
    }
    // Windows ends the page and Holistic in no certain order, so a page that went just before the end is none.
    let harmless = |at: i64| (ended && last - at < MINUTE) || left(at - MINUTE, at + MINUTE);
    let fault = s.fault().filter(|f| f.what != webview::PAGE || !harmless(f.at));
    // Holistic's own words say more than what Windows saw of the same crash.
    if let Some((at, cause)) = broke.filter(|(at, _)| fault.is_none_or(|f| at - f.at > MINUTE)) {
        return went(at, cause);
    }
    if let Some(f) = fault {
        let message = f.detail.clone();
        return went(f.at, if f.what == webview::PAGE { Cause::Page { message } } else { Cause::Panic { message } });
    }
    let busy = |at: i64| at >= s.started() - MINUTE && !s.running(at, at + MINUTE).is_empty();
    if let Some(r) = logs.resets().into_iter().find(|r| is_timeout(r) && busy(r.at)) {
        return went(r.at, Cause::DriverReset { code: r.text });
    }
    if let Some((at, cause)) = logs.faults("ffmpeg.exe").find(|(at, _)| busy(*at)) {
        return went(at, cause);
    }
    // An installer ends the old version, which is no news.
    let replaced = s.version() != env!("CARGO_PKG_VERSION");
    if ended || replaced || left(last, i64::MAX) {
        return None;
    }
    went(last, if logs.system.is_some() { Cause::Closed } else { Cause::Unknown })
}

/// What Holistic did up to then, oldest first. Work that soon ended takes one line, not two.
fn steps(s: &Session, until: i64) -> Vec<Moment> {
    let mut out: Vec<(&str, Moment)> = vec![];
    for l in s.0.iter().filter(|l| l.at <= until && l.kind != Kind::End) {
        let begun = out.iter_mut().rev().find(|(what, _)| *what == l.what).filter(|(_, m)| l.kind == Kind::Off && l.at - m.at < MINUTE);
        match (begun, l.detail.as_str()) {
            (Some((_, m)), "") => m.text.push_str(" (ended)"),
            (Some((_, m)), why) => m.text.push_str(&format!(" (ended: {why})")),
            (None, _) if l.kind == Kind::Off => out.push((&l.what, Moment { at: l.at, text: format!("{} (ended)", l.text()) })),
            _ => out.push((&l.what, Moment { at: l.at, text: l.text() })),
        }
    }
    let skip = out.len().saturating_sub(STEPS);
    out.into_iter().skip(skip).map(|(_, m)| m).collect()
}

fn incident(s: &Session, logs: &Logs, v: Verdict) -> Incident {
    let (from, to) = (s.started() - MINUTE, v.back.unwrap_or(v.at) + 10 * MINUTE);
    let until = if v.back.is_some() { i64::MAX } else { v.at + MINUTE };
    let running = if v.back.is_some() { s.running(s.last(), s.last()) } else { s.running(v.at, v.at) };
    Incident {
        running: running.iter().map(|l| l.text()).collect(),
        steps: steps(s, until),
        resets: logs.resets().into_iter().filter(|r| (from..=to).contains(&r.at)).collect(),
        hardware: logs.hardware(from, to),
        version: s.version().to_string(),
        os: crate::os_name(),
        pc: pc::read(),
        at: v.at,
        back: v.back,
        cause: v.cause,
    }
}

/// What Windows' log alone has to say.
fn past(logs: &Logs) -> Vec<Incident> {
    let (os, pc) = (crate::os_name(), pc::read());
    let make = |at, back: Option<i64>, cause| Incident {
        at, back, cause, version: String::new(), running: vec![], steps: vec![], resets: vec![],
        hardware: logs.hardware(at - DAY, back.unwrap_or(at) + 10 * MINUTE),
        os: os.clone(), pc: pc.clone(),
    };
    let downs = logs.downs().into_iter().map(|d| make(d.at, Some(d.back), d.cause));
    let mut resets: Vec<Moment> = logs.resets().into_iter().filter(is_timeout).collect();
    resets.dedup_by(|next, r| next.at - r.at < 10 * MINUTE); // one bad moment, not many crashes
    let resets = resets.into_iter().map(|r| make(r.at, None, Cause::DriverReset { code: r.text }));
    let own = logs.faults("Holistic.exe").map(|(at, cause)| make(at, None, cause));
    downs.chain(resets).chain(own).collect()
}

fn stored(db: &Db) -> Vec<Incident> {
    db.get_setting(CRASHES).ok().flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn store(db: &Db, new: &Incident) -> Result<()> {
    let mut all = stored(db);
    all.insert(0, new.clone());
    all.truncate(KEPT);
    db.set_setting(CRASHES, &serde_json::to_string(&all)?)
}

/// Mirrors `CrashNews` in ipc.ts.
#[derive(Debug, Clone, Default, Serialize)]
pub struct News {
    incident: Option<Incident>,
    /// The replay buffer was not switched on at this start, so that it does not happen again right away.
    held: bool,
    /// On the first start with this diary: how often the PC or its graphics driver crashed in the past weeks.
    earlier: usize,
}

/// The run before this one.
pub struct Before {
    session: Option<Session>,
    /// This is the first version that looks for crashes.
    first: bool,
    news: OnceLock<News>,
    told: AtomicBool,
}

/// Reads the diary of the last run and begins a new one. From here on, errors in Holistic's code are written down too.
pub fn begin() -> Before {
    let path = paths::data_dir().join("session.log");
    let old = std::fs::read(&path).ok();
    let session = old.as_deref().and_then(|b| Session::parse(&String::from_utf8_lossy(b)));
    journal::open(&path);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let message = p.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.payload().downcast_ref::<String>().cloned());
        let place = p.location().map(|l| format!("{}:{}", l.file().replace('\\', "/"), l.line())).unwrap_or_default();
        journal::fault("Panic", &journal::scrub(&format!("{} at {place}", message.unwrap_or_default())));
        usual(p);
    }));
    Before { session, first: old.is_none(), news: OnceLock::new(), told: AtomicBool::new(false) }
}

/// Looks once, when somebody first wants to know. Takes a moment, so not on the main thread.
fn news(app: &AppHandle) -> News {
    let (state, before) = (app.state::<AppState>(), app.state::<Before>());
    let look = || {
        if before.first {
            let happened = past(&Logs::since(now_ms() - HISTORY));
            return News { earlier: happened.iter().filter(|i| i.cause.class() < 2).count(), ..Default::default() };
        }
        // Nothing was captured and Holistic was closed as usual: then there is nothing to look up.
        let Some(s) = before.session.as_ref().filter(|s| !s.ended() || s.0.iter().any(|l| matches!(l.kind, Kind::Fault | Kind::On))) else { return News::default() };
        let logs = Logs::since(s.started() - MINUTE);
        let incident = judge(s, &logs).map(|v| incident(s, &logs, v));
        if let Some(i) = &incident {
            let _ = store(&state.db, i);
        }
        let on = state.settings();
        let held = on.modules.capture && on.capture.replay_on_start && incident.as_ref().is_some_and(Incident::while_capturing);
        News { incident, held, earlier: 0 }
    };
    before.news.get_or_init(look).clone()
}

/// The PC or its graphics driver went down during the last capture, so starting the next one by itself could trap the user
/// in a circle of crashes.
pub fn hold_capture(app: &AppHandle) -> bool {
    news(app).held
}

/// What the page should speak up about, until it has.
#[tauri::command(async)]
pub fn crash_news(app: AppHandle, before: State<Before>) -> News {
    if before.told.load(Ordering::SeqCst) { News::default() } else { news(&app) }
}

#[tauri::command]
pub fn crash_told(before: State<Before>) {
    before.told.store(true, Ordering::SeqCst);
}

/// Everything known, newest first: what Holistic found out itself, and what is only in Windows' log.
#[tauri::command(async)]
pub fn crash_list(app: AppHandle, state: State<AppState>) -> Vec<Incident> {
    news(&app);
    let known = stored(&state.db);
    let mut all = past(&Logs::since(now_ms() - HISTORY));
    all.retain(|p| !known.iter().any(|k| k.same(p)));
    all.extend(known);
    all.sort_by_key(|i| -i.at);
    all.truncate(SHOWN);
    all
}

#[cfg(test)]
mod tests {
    use super::{events::tests::event, journal::tests::session, *};
    use Kind::*;

    const V: &str = env!("CARGO_PKG_VERSION");
    const AT: i64 = 1_798_000_000_000;

    fn busy() -> Session {
        session(&[(AT, Start, "Start", V), (AT + 1000, On, "Replay buffer", "h264_amf")])
    }
    fn closed() -> Session {
        session(&[(AT, Start, "Start", V), (AT + 1000, On, "Replay buffer", "h264_amf"), (AT + 9 * MINUTE, Off, "Replay buffer", ""), (AT + 9 * MINUTE, End, "End", "")])
    }
    fn logs(system: Vec<Event>, application: Vec<Event>) -> Logs {
        Logs { system: Some(system), application }
    }
    fn power(at: i64, code: &str, button: &str) -> Event {
        event("Microsoft-Windows-Kernel-Power", 41, at, &[("BugcheckCode", code), ("BugcheckParameter1", "0x5"), ("PowerButtonTimestamp", button), ("LongPowerButtonPressDetected", "false")])
    }
    fn shutdown(at: i64) -> Event {
        event("Microsoft-Windows-Kernel-General", 13, at, &[])
    }
    fn fault(at: i64, program: &str) -> Event {
        let v = [("AppName", program), ("AppVersion", "1"), ("AppTimeStamp", "2"), ("ModuleName", "amfrt64.dll"), ("ModuleVersion", "3"), ("ModuleTimeStamp", "4"), ("ExceptionCode", "c0000005"), ("FaultingOffset", "00000000000a1b2c")];
        event("Application Error", 1000, at, &v)
    }
    fn cause(s: &Session, l: &Logs) -> Option<Cause> {
        judge(s, l).map(|v| v.cause)
    }

    #[test]
    fn a_blue_screen_is_told_from_a_power_cut() {
        let back = AT + 20 * MINUTE;
        let v = judge(&busy(), &logs(vec![power(back, "278", "0")], vec![])).unwrap();
        assert!(matches!(&v.cause, Cause::BlueScreen { code: 0x116, params } if params[0] == "0x5"));
        assert_eq!((v.at, v.back), (back, Some(back)));
        assert_eq!(cause(&busy(), &logs(vec![power(back, "0", "0")], vec![])), Some(Cause::PowerLoss { button: false }));
        assert_eq!(cause(&busy(), &logs(vec![power(back, "0", "134")], vec![])), Some(Cause::PowerLoss { button: true }));
        // Sometimes only the second record has the code.
        let report = event("Microsoft-Windows-WER-SystemErrorReporting", 1001, back + MINUTE, &[("param1", "0x00000119 (0x0000000000000002, 0xffffffffc000000d, 0x0, 0x0)")]);
        assert!(matches!(cause(&busy(), &logs(vec![power(back, "0", "0"), report], vec![])), Some(Cause::BlueScreen { code: 0x119, params }) if params.len() == 4 && params[0] == "0x2"));
    }

    #[test]
    fn shutting_down_is_no_crash() {
        let later = AT + 20 * MINUTE;
        assert_eq!(cause(&busy(), &logs(vec![shutdown(later)], vec![])), None);
        assert_eq!(cause(&busy(), &logs(vec![event("Microsoft-Windows-Winlogon", 7002, later, &[])], vec![])), None);
        assert_eq!(cause(&busy(), &logs(vec![shutdown(later), power(later + DAY, "278", "0")], vec![])), None, "crashed a day later, without Holistic");
        assert_eq!(cause(&closed(), &logs(vec![power(later, "278", "0")], vec![])), None, "Holistic was closed by then");
    }

    #[test]
    fn errors_in_holistic_are_found_and_kept_apart_from_later_ones_of_the_pc() {
        let l = logs(vec![], vec![fault(AT + 3000, "HOLISTIC.EXE"), fault(AT + 3000, "game.exe")]);
        assert!(matches!(cause(&busy(), &l), Some(Cause::Fault { module, code, offset, .. }) if module == "amfrt64.dll" && code == "c0000005" && offset == "a1b2c"));
        let old = logs(vec![], vec![fault(AT - DAY, "Holistic.exe")]);
        assert_eq!(cause(&busy(), &old), Some(Cause::Closed), "that was an earlier run");
        let crash = |gap| cause(&busy(), &logs(vec![power(AT + gap, "278", "0")], vec![fault(AT + 3000, "Holistic.exe")]));
        assert!(matches!(crash(MINUTE), Some(Cause::BlueScreen { .. })));
        assert!(matches!(crash(DAY), Some(Cause::Fault { .. })));
    }

    #[test]
    fn a_panic_says_more_than_what_windows_saw_of_it() {
        let mut s = busy();
        s.0.extend(session(&[(AT + 2000, Kind::Fault, "Panic", "index out of bounds at holistic/src/x.rs:5")]).0);
        let message = "index out of bounds at holistic/src/x.rs:5".to_string();
        assert_eq!(cause(&s, &logs(vec![], vec![fault(AT + 2500, "Holistic.exe")])), Some(Cause::Panic { message: message.clone() }));
        s.0.extend(session(&[(AT + DAY, End, "End", "")]).0);
        assert_eq!(cause(&s, &logs(vec![], vec![])), Some(Cause::Panic { message }), "also if the rest of Holistic survived it");
    }

    #[test]
    fn a_page_that_ends_with_windows_is_no_crash() {
        let page = |end: i64| session(&[(AT, Start, "Start", V), (AT + 5000, Kind::Fault, webview::PAGE, "renderer"), (end, End, "End", "")]);
        assert_eq!(cause(&page(AT + 6000), &logs(vec![], vec![])), None);
        assert!(matches!(cause(&page(AT + DAY), &logs(vec![], vec![])), Some(Cause::Page { .. })));
    }

    #[test]
    fn no_trace_means_ended_from_outside_except_after_an_update() {
        assert_eq!(cause(&busy(), &logs(vec![], vec![])), Some(Cause::Closed));
        assert_eq!(cause(&busy(), &Logs { system: None, application: vec![] }), Some(Cause::Unknown));
        let other = session(&[(AT, Start, "Start", "0.0.1")]);
        assert_eq!(cause(&other, &logs(vec![], vec![])), None);
        assert!(cause(&other, &logs(vec![power(AT + DAY, "0", "0")], vec![])).is_some(), "but a PC crash counts for any version");
    }

    #[test]
    fn a_driver_failure_counts_if_something_was_captured() {
        let reset = |at| logs(vec![event("Display", 4101, at, &[])], vec![]);
        assert_eq!(cause(&closed(), &reset(AT + 5 * MINUTE)), Some(Cause::DriverReset { code: "4101".into() }));
        assert_eq!(cause(&closed(), &reset(AT + 30 * MINUTE)), None, "after the capture");
        assert!(matches!(cause(&closed(), &logs(vec![], vec![fault(AT + 5 * MINUTE, "ffmpeg.exe")])), Some(Cause::Fault { program, .. }) if program == "ffmpeg.exe"));
    }

    #[test]
    fn steps_take_one_line_for_what_soon_ended() {
        let s = session(&[
            (AT, Start, "Start", V), (AT + 1, On, "Encoder test", "h264_amf"), (AT + 2, Off, "Encoder test", ""), (AT + 3, On, "Encoder test", "hevc_amf"),
            (AT + 4, Off, "Encoder test", ""), (AT + 5, On, "Recording", "a"), (AT + 6, Off, "Recording", "busy"), (AT + 7, On, "Recording", "b"),
            (AT + DAY, Off, "Recording", ""), (AT + DAY, End, "End", ""),
        ]);
        let text = |until| steps(&s, until).into_iter().map(|m| m.text).collect::<Vec<_>>();
        assert_eq!(text(i64::MAX)[1..], ["Encoder test: h264_amf (ended)", "Encoder test: hevc_amf (ended)", "Recording: a (ended: busy)", "Recording: b", "Recording (ended)"]);
        assert_eq!(text(AT + 3).last().unwrap(), "Encoder test: hevc_amf", "still going on");
    }

    #[test]
    fn a_driver_failure_in_both_logs_counts_once() {
        let minute = AT - AT % MINUTE;
        let name = chrono::DateTime::from_timestamp_millis(minute).unwrap().with_timezone(&chrono::Local).format("WATCHDOG-%Y%m%d-%H%M.dmp").to_string();
        let dump = event("Windows Error Reporting", 1001, minute + DAY, &[("EventName", "LiveKernelEvent"), ("P1", "141"), ("AttachedFiles", &name)]);
        let l = logs(vec![event("Display", 4101, minute + 40_000, &[]), event("Display", 4101, minute + 5 * MINUTE, &[]), event("Display", 4101, minute + DAY, &[])], vec![dump.clone(), dump]);
        assert_eq!(l.resets().iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["141", "4101", "4101"]);
        assert_eq!(past(&l).len(), 2, "two bad moments");
    }

    #[test]
    fn a_report_has_what_was_going_on_and_is_kept() {
        let s = busy();
        let l = logs(vec![power(AT + 20 * MINUTE, "278", "0"), event("Display", 4101, AT + MINUTE, &[]), event("Microsoft-Windows-WHEA-Logger", 18, AT + 21 * MINUTE, &[])], vec![]);
        let i = incident(&s, &l, judge(&s, &l).unwrap());
        assert_eq!((i.running.as_slice(), i.steps.len(), i.resets.len(), i.hardware), (["Replay buffer: h264_amf".to_string()].as_slice(), 2, 1, 1));
        assert!(i.while_capturing());
        let p = past(&l);
        assert_eq!(p.len(), 2, "the blue screen and the driver failure");
        assert!(p.iter().any(|p| i.same(p)) && p.iter().all(|p| p.version.is_empty() && !p.while_capturing()));
        let db = Db::memory();
        (0..KEPT + 3).for_each(|n| store(&db, &Incident { at: n as i64, ..i.clone() }).unwrap());
        let kept = stored(&db);
        assert_eq!((kept.len(), kept[0].at), (KEPT, KEPT as i64 + 2));
    }

    /// What Settings would list on this PC.
    #[test]
    #[ignore]
    fn real_history() {
        let t = std::time::Instant::now();
        let all = past(&Logs::since(now_ms() - 120 * DAY));
        for i in &all {
            println!("{} .. {:?}: {:?}, hardware {}", chrono::DateTime::from_timestamp_millis(i.at).unwrap(), i.back.and_then(chrono::DateTime::from_timestamp_millis), i.cause, i.hardware);
        }
        println!("{} in {:?}", all.len(), t.elapsed());
    }
}
