//! A short diary of this run, so that the next one can tell what was going on when it ended badly. Each line is on the disk
//! before the work it announces begins, because after a blue screen nothing else is left.
//! No paths, names, window titles or clip data belong in here: it can end up in a public report.
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::Write,
    path::Path,
    sync::{Mutex, TryLockError},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// The first line. `detail` is the version.
    Start,
    Note,
    /// Work that goes on until `Off` with the same `what`.
    On,
    Off,
    /// A part of Holistic broke, which the rest may have survived.
    Fault,
    End,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub at: i64,
    pub kind: Kind,
    pub what: String,
    #[serde(default)]
    pub detail: String,
}

impl Line {
    pub fn text(&self) -> String {
        match self.detail.as_str() {
            "" => self.what.clone(),
            d => format!("{}: {d}", self.what),
        }
    }
}

static FILE: Mutex<Option<File>> = Mutex::new(None);

fn put(file: &mut Option<File>, kind: Kind, what: &str, detail: &str) {
    let Some(f) = file else { return };
    let line = Line { at: crate::state::now_ms(), kind, what: what.into(), detail: detail.into() };
    if let Ok(mut text) = serde_json::to_string(&line) {
        text.push('\n');
        // Without a diary everything else still works.
        let _ = f.write_all(text.as_bytes()).and_then(|_| f.sync_data());
    }
}

fn write(kind: Kind, what: &str, detail: &str) {
    put(&mut FILE.lock().unwrap_or_else(|e| e.into_inner()), kind, what, detail);
}

pub fn note(what: &str, detail: &str) {
    write(Kind::Note, what, detail);
}
pub fn on(what: &str, detail: &str) {
    write(Kind::On, what, detail);
}
pub fn off(what: &str, detail: &str) {
    write(Kind::Off, what, detail);
}

/// `On` now, `Off` when it goes out of scope.
pub struct Noted(String);

impl Noted {
    pub fn new(what: &str, detail: &str) -> Self {
        on(what, detail);
        Self(what.into())
    }
}

impl Drop for Noted {
    fn drop(&mut self) {
        off(&self.0, "");
    }
}

pub fn end(why: &str) {
    write(Kind::End, "End", why);
}

/// From the panic hook. The thread that panics may be the one that is writing, so this never waits.
pub fn fault(what: &str, detail: &str) {
    match FILE.try_lock() {
        Ok(mut f) => put(&mut f, Kind::Fault, what, detail),
        Err(TryLockError::Poisoned(f)) => put(&mut f.into_inner(), Kind::Fault, what, detail),
        Err(TryLockError::WouldBlock) => {}
    }
}

/// Begins a new diary in place of the old one.
pub fn open(path: &Path) {
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = File::create(path).ok();
    write(Kind::Start, "Start", env!("CARGO_PKG_VERSION"));
}

/// The diary of an earlier run.
#[derive(Debug, Clone, Default)]
pub struct Session(pub Vec<Line>);

impl Session {
    /// A power cut can leave a broken last line, which is skipped. None if nothing is readable.
    pub fn parse(text: &str) -> Option<Self> {
        let lines: Vec<Line> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        (!lines.is_empty()).then_some(Self(lines))
    }

    pub fn version(&self) -> &str {
        self.0.iter().find(|l| l.kind == Kind::Start).map_or("", |l| &l.detail)
    }

    pub fn started(&self) -> i64 {
        self.0.first().map_or(0, |l| l.at)
    }

    pub fn last(&self) -> i64 {
        self.0.last().map_or(0, |l| l.at)
    }

    /// Holistic said goodbye, and nothing came after that.
    pub fn ended(&self) -> bool {
        self.0.last().is_some_and(|l| l.kind == Kind::End)
    }

    pub fn fault(&self) -> Option<&Line> {
        self.0.iter().rev().find(|l| l.kind == Kind::Fault)
    }

    /// What was on at any time between the two.
    pub fn running(&self, from: i64, to: i64) -> Vec<&Line> {
        let mut on: Vec<&Line> = vec![];
        for l in self.0.iter().take_while(|l| l.at <= to) {
            if l.kind == Kind::On || (l.kind == Kind::Off && l.at <= from) {
                on.retain(|o| o.what != l.what);
            }
            if l.kind == Kind::On {
                on.push(l);
            }
        }
        on
    }
}

/// Takes folders, files and the name of the user out of a message that somebody else wrote.
pub fn scrub(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        let word_before = i > 0 && c[i - 1].is_alphanumeric();
        let drive = !word_before && c[i].is_ascii_alphabetic() && c.get(i + 1) == Some(&':') && matches!(c.get(i + 2), Some('\\' | '/'));
        let share = c[i] == '\\' && c.get(i + 1) == Some(&'\\');
        if drive || share {
            out.push_str("(path)");
            i += 2;
            // Names may have spaces, so only what cannot be in one ends it.
            while i < c.len() && !matches!(c[i], '"' | '\'' | '<' | '>' | '|' | '\n') && !(c[i] == ':' && c.get(i + 1) == Some(&' ')) {
                i += 1;
            }
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    if let Some(user) = std::env::var("USERNAME").ok().filter(|u| u.len() > 2) {
        out = out.replace(&user, "(user)");
    }
    let one_line = out.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(200).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn session(lines: &[(i64, Kind, &str, &str)]) -> Session {
        Session(lines.iter().map(|(at, kind, what, detail)| Line { at: *at, kind: *kind, what: what.to_string(), detail: detail.to_string() }).collect())
    }

    #[test]
    fn a_cut_off_last_line_does_not_spoil_the_rest() {
        let whole = r#"{"at":1,"kind":"start","what":"Start","detail":"0.3.0"}
{"at":2,"kind":"on","what":"Replay buffer","detail":"h264_amf"}
"#;
        for broken in ["", "{\"at\":3,\"ki", "\0\0\0\0"] {
            let s = Session::parse(&format!("{whole}{broken}")).unwrap();
            assert_eq!((s.version(), s.0.len(), s.last(), s.ended()), ("0.3.0", 2, 2, false));
        }
        assert!(Session::parse("").is_none() && Session::parse("\0\0").is_none());
    }

    #[test]
    fn knows_what_was_running_at_any_time() {
        use Kind::*;
        let s = session(&[
            (1, Start, "Start", "1"),
            (2, On, "Replay buffer", "a"),
            (3, On, "Recording", "b"),
            (4, On, "Replay buffer", "c"),
            (5, Off, "Recording", ""),
            (6, Off, "Replay buffer", ""),
        ]);
        let at = |t| s.running(t, t).iter().map(|l| l.text()).collect::<Vec<_>>();
        assert!(at(1).is_empty() && at(6).is_empty());
        assert_eq!(at(2), ["Replay buffer: a"]);
        assert_eq!(at(4), ["Recording: b", "Replay buffer: c"], "a restart does not count twice");
        assert_eq!(at(5), ["Replay buffer: c"]);
        assert_eq!(s.running(4, 6).len(), 2, "both were still on at the beginning");
    }

    #[test]
    fn goodbye_counts_only_as_the_last_word() {
        use Kind::*;
        assert!(session(&[(1, Start, "Start", ""), (2, End, "End", "")]).ended());
        assert!(!session(&[(1, Start, "Start", ""), (2, End, "End", "update"), (3, Note, "Window", "")]).ended(), "the update did not start after all");
    }

    #[test]
    fn messages_lose_paths_and_the_user() {
        assert_eq!(scrub(r"C:\Users\Jane Doe\Videos\my clip.mp4: Permission denied"), "(path): Permission denied");
        assert_eq!(scrub("cannot open \"D:/Games/x y.exe\" now\nsecond"), "cannot open \"(path)\" now second");
        assert_eq!(scrub(r"\\server\share\x: gone"), "(path): gone");
        assert_eq!(scrub("AcquireNextFrame failed: 887a0005, ratio 16:9"), "AcquireNextFrame failed: 887a0005, ratio 16:9");
        let user = std::env::var("USERNAME").unwrap();
        assert!(!scrub(&format!("hello {user}!")).contains(&user));
        assert_eq!(scrub(&"ä".repeat(500)).chars().count(), 200);
    }
}
