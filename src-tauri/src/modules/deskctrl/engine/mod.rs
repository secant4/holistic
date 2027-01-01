//! Talks to mice and keyboards without their maker's software. [`table.json`](table.json) says which device speaks which
//! protocol and what may be done with it; one adapter per protocol does the talking. Rules for all of them:
//! - A device that is not in the table is never sent anything.
//! - The table is the upper limit. An adapter can only offer less, never more, and [`gate`] checks every change against
//!   both and against what the device itself offers.
//! - Nothing runs on its own: reading happens when DeskCtrl opens or on a click, changing only after a confirmation.
//! - Only [`wire`] can reach a device, and it refuses collections that carry keys, clicks or movement, apart from the
//!   report of the Razer mice, which it opens without read or write access.
mod logitech;
mod mice;
mod razer;
mod wire;
mod wooting;

use serde::{Deserialize, Serialize};
use std::{fmt, sync::Mutex, thread::sleep, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    #[default]
    None,
    Read,
    Write,
}

/// What can be done with a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Capabilities {
    pub battery: Access,
    pub dpi: Access,
    pub polling: Access,
    pub sleep: Access,
    pub profile: Access,
}

impl Capabilities {
    fn all(&self) -> [(&'static str, Access); 5] {
        [("battery", self.battery), ("dpi", self.dpi), ("polling", self.polling), ("sleep", self.sleep), ("profile", self.profile)]
    }
    fn at_most(self, o: Self) -> Self {
        Self {
            battery: self.battery.min(o.battery),
            dpi: self.dpi.min(o.dpi),
            polling: self.polling.min(o.polling),
            sleep: self.sleep.min(o.sleep),
            profile: self.profile.min(o.profile),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Adapter {
    Razer,
    Logitech,
    Ninjutso,
    Compx,
    Wooting,
}

/// A line of the table.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    /// USB vendor and product, `1532:00C1`, or all products of a vendor, `046D:*`.
    id: String,
    /// Empty = the name the device gives itself.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    adapter: Option<Adapter>,
    /// Tells apart devices of one maker that want different commands. Each adapter knows its own.
    #[serde(default)]
    variant: String,
    #[serde(default)]
    transaction: Option<u8>,
    #[serde(default)]
    can: Capabilities,
    /// Smallest and largest DPI, where the device does not say so itself.
    #[serde(default)]
    dpi: Option<(u32, u32)>,
    /// Capabilities that were tried out completely on a real device.
    #[serde(default)]
    tested: Vec<String>,
    #[serde(default)]
    note: String,
    /// DeskCtrl offers to list what the device says about itself.
    #[serde(default)]
    pub probe: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Support {
    /// Everything it offers was tried out on a real one.
    Verified,
    /// Something it offers was not.
    Partial,
    ReadOnly,
    Unsupported,
}

impl Entry {
    pub fn talks(&self) -> bool {
        self.adapter.is_some()
    }
    pub fn support(&self) -> Support {
        let offered = || self.can.all().into_iter().filter(|(_, a)| *a > Access::None);
        if self.adapter.is_none() || offered().count() == 0 {
            Support::Unsupported
        } else if offered().all(|(name, _)| self.tested.iter().any(|t| t == name)) {
            Support::Verified
        } else if offered().all(|(_, a)| a == Access::Read) {
            Support::ReadOnly
        } else {
            Support::Partial
        }
    }
    pub fn note(&self) -> String {
        match (self.note.is_empty(), self.adapter) {
            (true, Some(_)) => "Built from public documents and not tested on a real device.".into(),
            _ => self.note.clone(),
        }
    }
}

/// Read anew each time and dropped again: that takes well under a millisecond, and nothing stays in memory.
fn table() -> Vec<Entry> {
    serde_json::from_str(include_str!("table.json")).expect("checked by a test")
}

/// The exact device first, then its maker. None = leave it alone.
pub fn look_up(model: &str) -> Option<Entry> {
    let vendor = format!("{}:*", model.split(':').next().filter(|v| v.len() == 4)?);
    let mut list = table();
    let at = list.iter().position(|e| e.id == model).or_else(|| list.iter().position(|e| e.id == vendor))?;
    Some(list.swap_remove(at))
}

/// Why something did not work.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// No collection that fits the adapter.
    Absent,
    /// The receiver is there, the device behind it does not answer.
    Asleep,
    /// Another program holds it.
    InUse,
    /// It said no, or nothing sensible.
    Refused,
    /// It works, but has no percentage to give.
    NoLevel(String),
    /// The change is not allowed. Nothing was sent.
    NotAllowed(String),
    /// It was sent, and the device still says something else.
    Kept(String),
}

impl fmt::Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Absent => "The device does not offer the connection this needs",
            Self::Asleep => "The device does not answer. Move it to wake it up and try again",
            Self::InUse => "Another program is using the device. Close its maker's software and try again",
            Self::Refused => "The device refused",
            Self::NoLevel(t) | Self::NotAllowed(t) | Self::Kept(t) => t,
        })
    }
}

type Outcome<T> = std::result::Result<T, Fail>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    /// None = the device does not say.
    pub charging: Option<bool>,
}

/// Every DPI from `min` to `max` in steps of `step`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Steps {
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

impl Steps {
    fn has(&self, v: u32) -> bool {
        (self.min..=self.max).contains(&v) && (v - self.min).is_multiple_of(self.step.max(1))
    }
}

/// What a device is set to, and what it can be set to.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// Already limited to what the table allows.
    pub can: Capabilities,
    pub dpi: Option<u32>,
    pub dpi_steps: Vec<Steps>,
    pub polling_hz: Option<u32>,
    pub polling_options: Vec<u32>,
    pub sleep_seconds: Option<u32>,
    /// Shortest and longest.
    pub sleep_range: Option<(u32, u32)>,
    /// Counted from 0.
    pub profile: Option<u8>,
    pub profiles: u8,
    /// What keeps the device from being changed, if anything.
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", tag = "what", content = "value")]
pub enum Change {
    Dpi(u32),
    Polling(u32),
    Sleep(u32),
    Profile(u8),
}

/// One protocol, connected to one device. What a device cannot do keeps the default, which sends nothing.
pub trait PeripheralDriver {
    /// What the protocol offers at most. The table and the device can take away from it.
    fn capabilities(&self) -> Capabilities;
    /// Checks that the device speaks the protocol, if that takes a question of its own.
    fn probe(&mut self) -> Outcome<()> {
        Ok(())
    }
    fn read_battery(&mut self) -> Outcome<Level> {
        Err(Fail::NoLevel("It has no battery.".into()))
    }
    fn get_state(&mut self) -> Outcome<Setup>;
    fn set_dpi(&mut self, _dpi: u32) -> Outcome<()> {
        unsupported()
    }
    fn set_polling_rate(&mut self, _hz: u32) -> Outcome<()> {
        unsupported()
    }
    fn set_sleep(&mut self, _seconds: u32) -> Outcome<()> {
        unsupported()
    }
    fn set_profile(&mut self, _index: u8) -> Outcome<()> {
        unsupported()
    }
}

fn unsupported() -> Outcome<()> {
    Err(Fail::NotAllowed("This device does not support that".into()))
}

/// Stands between a wish and the device: nothing is sent that the table, the protocol or the device rules out.
fn gate(change: Change, s: &Setup) -> Outcome<()> {
    let no = |what: String| Err(Fail::NotAllowed(what));
    let (access, offered, what) = match change {
        Change::Dpi(v) => (s.can.dpi, s.dpi_steps.iter().any(|r| r.has(v)), format!("{v} DPI")),
        Change::Polling(v) => (s.can.polling, s.polling_options.contains(&v), format!("{v} Hz")),
        Change::Sleep(v) => (s.can.sleep, s.sleep_range.is_some_and(|(a, b)| (a..=b).contains(&v)), format!("{v} seconds")),
        Change::Profile(v) => (s.can.profile, v < s.profiles, format!("profile {}", v as u32 + 1)),
    };
    match (access, offered) {
        (Access::Write, true) => Ok(()),
        (Access::Write, false) => no(format!("The device does not offer {what}")),
        _ => no("Holistic cannot change that on this device".into()),
    }
}

fn kept(change: Change, s: &Setup) -> Option<String> {
    let text = |now: Option<u32>, unit: &str| now.map_or("says nothing about it".to_string(), |n| format!("still says {n} {unit}"));
    let (same, now) = match change {
        Change::Dpi(v) => (s.dpi == Some(v), text(s.dpi, "DPI")),
        Change::Polling(v) => (s.polling_hz == Some(v), text(s.polling_hz, "Hz")),
        Change::Sleep(v) => (s.sleep_seconds == Some(v), text(s.sleep_seconds, "seconds")),
        Change::Profile(v) => (s.profile == Some(v), s.profile.map_or("says nothing about it".into(), |p| format!("still uses profile {}", p as u32 + 1))),
    };
    (!same).then(|| format!("The change was sent, but the device {now}"))
}

/// Applies changes that the user confirmed, one after the other, and reads back what the device made of them.
fn change(driver: &mut dyn PeripheralDriver, allowed: Capabilities, changes: &[Change]) -> Outcome<Setup> {
    driver.probe()?;
    let before = state(driver, allowed)?;
    // All are checked before the first is sent.
    changes.iter().try_for_each(|c| gate(*c, &before))?;
    for c in changes {
        match *c {
            Change::Dpi(v) => driver.set_dpi(v),
            Change::Polling(v) => driver.set_polling_rate(v),
            Change::Sleep(v) => driver.set_sleep(v),
            Change::Profile(v) => driver.set_profile(v),
        }?;
    }
    sleep(Duration::from_millis(150));
    let after = state(driver, allowed)?;
    match changes.iter().find_map(|c| kept(*c, &after)) {
        Some(text) => Err(Fail::Kept(text)),
        None => Ok(after),
    }
}

fn state(driver: &mut dyn PeripheralDriver, allowed: Capabilities) -> Outcome<Setup> {
    let most = allowed.at_most(driver.capabilities());
    let mut s = driver.get_state()?;
    s.can = s.can.at_most(most);
    Ok(s)
}

/// Two conversations with one device at the same time would mix up their answers.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// `parts` are the collections of the device that carry no input, `mice` those of its mouse.
fn connect(entry: &Entry, parts: &[String], mice: &[String]) -> Outcome<Box<dyn PeripheralDriver>> {
    Ok(match entry.adapter.ok_or(Fail::Absent)? {
        Adapter::Razer => Box::new(razer::Razer::new(wire::mouse_report(mice, razer::REPORT)?, entry)),
        Adapter::Logitech => Box::new(logitech::Logitech::new(wire::hidpp(parts)?)),
        Adapter::Ninjutso => Box::new(mice::Ninjutso::new(wire::features(parts, mice::Ninjutso::collection(&entry.variant))?, entry)),
        Adapter::Compx => Box::new(mice::Compx::new(wire::conversation(parts, &[mice::COMPX])?)),
        Adapter::Wooting => Box::new(wooting::Wooting::new(wire::conversation(parts, &[wooting::CONFIG])?, entry.variant == "first")),
    })
}

/// The level and the settings, each on its own: a device without a battery can still have profiles.
pub fn read(entry: &Entry, parts: &[String], mice: &[String]) -> (Outcome<Level>, Option<Setup>) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut driver = match connect(entry, parts, mice).and_then(|mut d| d.probe().map(|()| d)) {
        Ok(d) => d,
        Err(e) => return (Err(e), None),
    };
    let level = match entry.can.battery {
        Access::None => Err(Fail::NoLevel("It has no battery that Holistic can read.".into())),
        _ => driver.read_battery(),
    };
    // No point in more questions to a device that sleeps.
    let setup = if level == Err(Fail::Asleep) { None } else { state(&mut *driver, entry.can).ok() };
    (level, setup)
}

pub fn apply(entry: &Entry, parts: &[String], mice: &[String], changes: &[Change]) -> Outcome<Setup> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    change(&mut *connect(entry, parts, mice)?, entry.can, changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        setup: Setup,
        sent: Vec<Change>,
        stubborn: bool,
    }
    const ALL: Capabilities = Capabilities { battery: Access::Read, dpi: Access::Write, polling: Access::Write, sleep: Access::Write, profile: Access::Write };
    impl PeripheralDriver for Fake {
        fn capabilities(&self) -> Capabilities {
            ALL
        }
        fn get_state(&mut self) -> Outcome<Setup> {
            Ok(self.setup.clone())
        }
        fn set_dpi(&mut self, v: u32) -> Outcome<()> {
            self.sent.push(Change::Dpi(v));
            if !self.stubborn {
                self.setup.dpi = Some(v);
            }
            Ok(())
        }
    }
    fn fake() -> Fake {
        let setup = Setup {
            can: ALL,
            dpi: Some(800),
            dpi_steps: vec![Steps { min: 100, max: 3200, step: 50 }, Steps { min: 6400, max: 6400, step: 1 }],
            polling_options: vec![500, 1000],
            sleep_range: Some((60, 900)),
            profiles: 4,
            ..Default::default()
        };
        Fake { setup, ..Default::default() }
    }

    #[test]
    fn the_table_is_sound() {
        let t = table();
        assert!(include_str!("table.json").len() < 50_000);
        let mut ids: Vec<&str> = t.iter().map(|e| e.id.as_str()).collect();
        ids.sort();
        assert!(ids.windows(2).all(|w| w[0] != w[1]), "an id is listed twice");
        for e in &t {
            let (vendor, product) = e.id.split_once(':').unwrap();
            let hex = |s: &str| s.len() == 4 && s.chars().all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c));
            assert!(hex(vendor) && (hex(product) || product == "*"), "{}", e.id);
            assert!(product == "*" || !e.name.is_empty(), "{} has no name", e.id);
            assert_eq!(e.can != Capabilities::default(), e.adapter.is_some(), "{}", e.id);
            assert!(e.can.battery < Access::Write, "{}", e.id);
            let offered = e.can.all().into_iter().filter(|(_, a)| *a > Access::None).map(|(n, _)| n).collect::<Vec<_>>();
            assert!(e.tested.iter().all(|t| offered.contains(&t.as_str())), "{} tested something it does not offer", e.id);
            // Protocols that do not introduce themselves need the exact product.
            assert!(product != "*" || matches!(e.adapter, Some(Adapter::Logitech | Adapter::Wooting)), "{}", e.id);
        }
    }

    #[test]
    fn unknown_devices_are_left_alone() {
        assert_eq!(look_up("1234:5678"), None);
        assert_eq!(look_up("1532:FFFF"), None, "another Razer device may speak another protocol");
        assert_eq!(look_up(""), None);
        assert_eq!(look_up("046D:C547").unwrap().adapter, Some(Adapter::Logitech));
        let aula = look_up("38A6:2729").unwrap();
        assert_eq!((aula.support(), aula.talks(), aula.probe), (Support::Unsupported, false, true));
        assert_eq!(connect(&aula, &[], &[]).err(), Some(Fail::Absent));
    }

    #[test]
    fn badges_promise_no_more_than_was_tried() {
        let entry = |can, tested: &[&str]| Entry { can, tested: tested.iter().map(|t| t.to_string()).collect(), ..look_up("1532:00C1").unwrap() };
        let read = Capabilities { battery: Access::Read, ..Default::default() };
        let write = Capabilities { dpi: Access::Write, ..read };
        assert_eq!(entry(read, &[]).support(), Support::ReadOnly);
        assert_eq!(entry(read, &["battery"]).support(), Support::Verified);
        assert_eq!(entry(write, &["battery"]).support(), Support::Partial);
        assert_eq!(entry(write, &["battery", "dpi"]).support(), Support::Verified);
        assert_eq!(entry(Capabilities::default(), &[]).support(), Support::Unsupported);
        assert!(!look_up("1532:00B6").unwrap().note().is_empty());
    }

    #[test]
    fn only_offered_values_get_through() {
        let s = fake().setup;
        for ok in [Change::Dpi(1600), Change::Dpi(6400), Change::Polling(500), Change::Sleep(60), Change::Profile(3)] {
            assert_eq!(gate(ok, &s), Ok(()));
        }
        for bad in [Change::Dpi(0), Change::Dpi(1625), Change::Dpi(5000), Change::Polling(8000), Change::Sleep(59), Change::Profile(4)] {
            assert!(matches!(gate(bad, &s), Err(Fail::NotAllowed(_))), "{bad:?}");
        }
        let mut read = s;
        read.can.dpi = Access::Read;
        assert!(gate(Change::Dpi(1600), &read).is_err());
    }

    #[test]
    fn nothing_is_sent_unless_every_change_is_allowed() {
        let mut d = fake();
        assert!(change(&mut d, ALL, &[Change::Dpi(1600), Change::Polling(8000)]).is_err());
        let read_only = Capabilities { dpi: Access::Read, ..ALL };
        assert!(change(&mut d, read_only, &[Change::Dpi(1600)]).is_err(), "the table has the last word");
        assert!(d.sent.is_empty());
        assert_eq!(change(&mut d, ALL, &[Change::Dpi(1600)]).unwrap().dpi, Some(1600));
        d.stubborn = true;
        let Err(Fail::Kept(text)) = change(&mut d, ALL, &[Change::Dpi(800)]) else { panic!() };
        assert!(text.ends_with("still says 1600 DPI"));
        assert!(matches!(change(&mut fake(), ALL, &[Change::Profile(1)]), Err(Fail::NotAllowed(_))), "the adapter cannot do it");
    }
}
