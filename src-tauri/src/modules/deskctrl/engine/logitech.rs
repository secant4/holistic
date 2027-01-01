//! Logitech's HID++, version 1.0 for the battery of old devices and 2.0 for the rest. The facts are those of Logitech's
//! public documents and the Solaar project. A 2.0 device lists its features: each has a number that is the same everywhere
//! and an index that differs per device, so every index is looked up first, through the root feature 0x0000.
use super::{wire::Wire, Access, Capabilities, Fail, Level, Outcome, PeripheralDriver, Setup, Steps};
use std::time::{Duration, Instant};

const SHORT: u8 = 0x10;
const LONG: u8 = 0x11;
/// Marks our questions, so that answers to other programs are not taken for ours.
const US: u8 = 0x0b;
/// The device on its own cable or Bluetooth, or the receiver itself.
const DIRECT: u8 = 0xff;

const UNIFIED_BATTERY: u16 = 0x1004;
const BATTERY_LEVEL: u16 = 0x1000;
const BATTERY_VOLTAGE: u16 = 0x1001;
const DPI: u16 = 0x2201;
const EXTENDED_DPI: u16 = 0x2202;
const RATE: u16 = 0x8060;
const EXTENDED_RATE: u16 = 0x8061;
const ONBOARD_PROFILES: u16 = 0x8100;
const EXTENDED_RATES: [u32; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
/// Battery percentage of HID++ 1.0.
const REGISTER_CHARGE: u8 = 0x0d;
const WAIT: Duration = Duration::from_millis(400);

#[derive(Debug, PartialEq)]
enum No {
    /// An error of HID++ 1.0 or 2.0.
    Old(u8),
    New(u8),
    Silence,
    Broken(Fail),
}
impl From<No> for Fail {
    fn from(n: No) -> Self {
        match n {
            // Connection failed, device out of reach.
            No::Old(4 | 9) | No::Silence => Fail::Asleep,
            No::Broken(f) => f,
            No::Old(_) | No::New(_) => Fail::Refused,
        }
    }
}

pub struct Logitech {
    wire: Box<dyn Wire>,
    device: u8,
    old: bool,
}

impl Logitech {
    pub fn new(wire: Box<dyn Wire>) -> Self {
        Self { wire, device: DIRECT, old: false }
    }

    fn send(&mut self, device: u8, index: u8, function: u8, arguments: &[u8]) -> Outcome<()> {
        let mut r = vec![SHORT, device, index, function];
        r.extend(arguments);
        if r.len() <= 7 {
            r.resize(7, 0);
            match self.wire.write(&r) {
                // No collection for short reports.
                Err(Fail::Absent) => {}
                done => return done,
            }
        }
        r[0] = LONG;
        r.resize(20, 0);
        self.wire.write(&r)
    }

    fn ask(&mut self, device: u8, index: u8, function: u8, arguments: &[u8]) -> Result<Vec<u8>, No> {
        self.send(device, index, function, arguments).map_err(No::Broken)?;
        let end = Instant::now() + WAIT;
        while let Some(r) = self.wire.read(end.saturating_duration_since(Instant::now())).map_err(No::Broken)? {
            // Over Bluetooth some answer as 0 instead of 0xff.
            if r.len() < 7 || (r[1] != device && r[1] != device ^ 0xff) {
                continue;
            }
            match (r[2], r[3], r[4]) {
                (i, f, _) if (i, f) == (index, function) => return Ok(r[4..].to_vec()),
                (0x8f, i, f) if (i, f) == (index, function) => return Err(No::Old(r[5])),
                (0xff, i, f) if (i, f) == (index, function) => return Err(No::New(r[5])),
                _ => {}
            }
        }
        Err(No::Silence)
    }

    /// Function 1 of the root feature answers with the version. HID++ 1.0 does not know it.
    fn is_old(&mut self, device: u8) -> Result<bool, No> {
        match self.ask(device, 0, 0x10 | US, &[0, 0, 0x5a]) {
            Ok(a) if a[2] == 0x5a => Ok(false),
            Ok(_) => Err(No::Silence),
            Err(No::Old(1)) => Ok(true),
            Err(e) => Err(e),
        }
    }

    /// None = the device does not have that feature.
    fn index(&mut self, feature: u16) -> Outcome<Option<u8>> {
        let [hi, lo] = feature.to_be_bytes();
        match self.ask(self.device, 0, US, &[hi, lo]) {
            Ok(a) => Ok(Some(a[0]).filter(|i| *i != 0)),
            Err(No::New(_)) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Calls a function of a feature whose index is known.
    fn call(&mut self, index: u8, function: u8, arguments: &[u8]) -> Outcome<Vec<u8>> {
        Ok(self.ask(self.device, index, function << 4 | US, arguments)?)
    }

    fn dpi_list(&mut self, index: u8) -> Outcome<Vec<Steps>> {
        let mut bytes = vec![];
        for page in 0..16 {
            bytes.extend_from_slice(&self.call(index, 1, &[0, 0, page])?[1..]);
            if bytes.chunks(2).any(|c| c == [0, 0]) {
                break;
            }
        }
        Ok(parse_dpi_list(&bytes))
    }
}

/// Values in a row, or `first, 0xe000 + step, last`.
fn parse_dpi_list(bytes: &[u8]) -> Vec<Steps> {
    let mut words = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b) as u32).take_while(|w| *w != 0);
    let mut out: Vec<Steps> = vec![];
    while let Some(w) = words.next() {
        match (w >> 13 == 0b111, out.last_mut()) {
            (false, _) => out.push(Steps { min: w, max: w, step: 1 }),
            (true, Some(s)) => {
                let Some(max) = words.next().filter(|m| *m > s.min) else { break };
                (s.max, s.step) = (max, (w & 0x1fff).max(1));
            }
            (true, None) => break,
        }
    }
    out
}

impl PeripheralDriver for Logitech {
    fn capabilities(&self) -> Capabilities {
        Capabilities { battery: Access::Read, dpi: Access::Write, polling: Access::Write, ..Default::default() }
    }

    fn probe(&mut self) -> Outcome<()> {
        if !self.is_old(DIRECT)? {
            return Ok(());
        }
        // A receiver, which itself speaks 1.0, with up to six devices. The first that answers is it.
        let mut sleeps = false;
        for device in 1..=6 {
            match self.is_old(device) {
                Ok(old) => {
                    (self.device, self.old) = (device, old);
                    return Ok(());
                }
                Err(No::Broken(f)) => return Err(f),
                Err(No::Silence) => return Err(Fail::Asleep),
                Err(No::Old(4 | 9)) => sleeps = true,
                Err(_) => {}
            }
        }
        Err(if sleeps { Fail::Asleep } else { Fail::Absent })
    }

    fn read_battery(&mut self) -> Outcome<Level> {
        let level = |percent: u8, charging| match percent {
            1..=100 => Ok(Level { percent, charging: Some(charging) }),
            _ => Err(Fail::NoLevel("It says how full it is only in words, not in percent.".into())),
        };
        if self.old {
            return match self.ask(self.device, 0x81, REGISTER_CHARGE, &[]) {
                Ok(a) => level(a[0], matches!(a[2] & 0xf0, 0x50 | 0x90)),
                Err(No::Old(_)) => Err(Fail::NoLevel("It is an older model that gives no percentage.".into())),
                Err(e) => Err(e.into()),
            };
        }
        if let Some(i) = self.index(UNIFIED_BATTERY)? {
            let a = self.call(i, 1, &[])?;
            return level(a[0], matches!(a[2], 1..=3));
        }
        if let Some(i) = self.index(BATTERY_LEVEL)? {
            let a = self.call(i, 0, &[])?;
            return level(a[0], matches!(a[2], 1..=4));
        }
        if let Some(i) = self.index(BATTERY_VOLTAGE)? {
            let a = self.call(i, 0, &[])?;
            return Err(Fail::NoLevel(format!("It only gives its voltage, {} mV, and no percentage.", u16::from_be_bytes([a[0], a[1]]))));
        }
        Err(Fail::NoLevel("It lists no battery.".into()))
    }

    fn get_state(&mut self) -> Outcome<Setup> {
        let mut s = Setup { can: Capabilities { battery: Access::Read, ..Default::default() }, ..Default::default() };
        if self.old {
            return Ok(s);
        }
        if let Some(i) = self.index(DPI)? {
            let now = self.call(i, 2, &[0])?;
            let word = |at: usize| u16::from_be_bytes([now[at], now[at + 1]]) as u32;
            // 0 means the default, which follows.
            s.dpi = Some(if word(1) == 0 { word(3) } else { word(1) });
            s.dpi_steps = self.dpi_list(i)?;
            s.can.dpi = Access::Write;
        } else if let Some(i) = self.index(EXTENDED_DPI)? {
            let now = self.call(i, 5, &[0])?;
            s.dpi = Some(u16::from_be_bytes([now[1], now[2]]) as u32).filter(|d| *d > 0);
            s.can.dpi = Access::Read;
        }
        if let Some(i) = self.index(RATE)? {
            let bits = self.call(i, 0, &[])?[0];
            s.polling_options = (0..8).rev().filter(|b| bits >> b & 1 == 1).map(|b| 1000 / (b + 1)).collect();
            s.polling_hz = Some(self.call(i, 1, &[])?[0] as u32).filter(|ms| *ms > 0).map(|ms| 1000 / ms);
            s.can.polling = Access::Write;
        } else if let Some(i) = self.index(EXTENDED_RATE)? {
            let a = self.call(i, 1, &[])?;
            let bits = u16::from_be_bytes([a[0], a[1]]);
            s.polling_options = EXTENDED_RATES.iter().enumerate().filter(|(b, _)| bits >> b & 1 == 1).map(|(_, hz)| *hz).collect();
            s.polling_hz = EXTENDED_RATES.get(self.call(i, 2, &[])?[0] as usize).copied();
            s.can.polling = Access::Write;
        }
        if let Some(i) = self.index(ONBOARD_PROFILES)? {
            // 1 = its own profile decides, and anything set from outside is refused or lost.
            if self.call(i, 2, &[])?[0] == 1 {
                (s.can.dpi, s.can.polling) = (s.can.dpi.min(Access::Read), s.can.polling.min(Access::Read));
                s.note = "It follows the profile in its own memory. Switch that off in G HUB to change values here.".into();
            }
        }
        Ok(s)
    }

    fn set_dpi(&mut self, dpi: u32) -> Outcome<()> {
        let [hi, lo] = u16::try_from(dpi).map_err(|_| Fail::Refused)?.to_be_bytes();
        let i = self.index(DPI)?.ok_or(Fail::Refused)?;
        self.call(i, 3, &[0, hi, lo]).map(|_| ())
    }

    fn set_polling_rate(&mut self, hz: u32) -> Outcome<()> {
        if let Some(i) = self.index(RATE)? {
            let ms = (1..=8u8).find(|ms| 1000 / *ms as u32 == hz).ok_or(Fail::Refused)?;
            return self.call(i, 2, &[ms]).map(|_| ());
        }
        let i = self.index(EXTENDED_RATE)?.ok_or(Fail::Refused)?;
        let code = EXTENDED_RATES.iter().position(|r| *r == hz).ok_or(Fail::Refused)?;
        self.call(i, 3, &[code as u8]).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::{super::wire::fake::{fake, Log}, *};
    use std::{cell::RefCell, rc::Rc};

    type Features = Vec<(u16, fn(u8, &[u8]) -> Vec<u8>)>;

    /// A receiver with one device at `at`. Feature number n of the list has index n + 5.
    fn receiver(at: u8, features: Features) -> (Logitech, Rc<RefCell<Log>>) {
        let (wire, log) = fake(move |q| {
            let (device, index, function) = (q[1], q[2], q[3]);
            let long = |a: &[u8]| {
                let mut r = vec![LONG, device, index, function];
                r.extend(a);
                r.resize(20, 0);
                r
            };
            let old = |code| vec![SHORT, device, 0x8f, index, function, code, 0];
            // A message that nobody asked for, and the answer to another program.
            let mut out = vec![vec![LONG, 3, 0x41, 0, 0, 0, 0], vec![LONG, device, index, function ^ 1, 9, 9, 9]];
            out.push(match (device, index, function >> 4) {
                (DIRECT, ..) => old(1),
                (d, ..) if d < at => old(8),
                (d, ..) if d > at => old(9),
                (_, 0, 1) => long(&[4, 2, q[6]]),
                (_, 0, 0) => {
                    let id = u16::from_be_bytes([q[4], q[5]]);
                    long(&[features.iter().position(|f| f.0 == id).map_or(0, |i| i as u8 + 5)])
                }
                (_, i, f) => long(&features[i as usize - 5].1(f, &q[4..])),
            });
            out
        });
        (Logitech::new(wire), log)
    }

    #[test]
    fn a_device_behind_a_receiver_is_found_and_read() {
        let (mut d, log) = receiver(2, vec![(0x0005, |_, _| vec![]), (UNIFIED_BATTERY, |f, _| if f == 1 { vec![73, 8, 1, 0] } else { vec![] })]);
        d.probe().unwrap();
        assert_eq!((d.device, d.old), (2, false));
        assert_eq!(d.read_battery(), Ok(Level { percent: 73, charging: Some(true) }));
        // Short reports of seven bytes, marked as ours.
        assert!(log.borrow().sent.iter().all(|r| r.len() == 7 && r[0] == SHORT && r[3] & 0x0f == US));
        assert_eq!(log.borrow().sent.last().unwrap()[..4], [SHORT, 2, 6, 0x10 | US], "the index was looked up, not assumed");
    }

    #[test]
    fn voltage_alone_is_not_turned_into_a_percentage() {
        let (mut d, _) = receiver(1, vec![(BATTERY_VOLTAGE, |_, _| vec![0x0f, 0x1e, 0])]);
        d.probe().unwrap();
        assert_eq!(d.read_battery(), Err(Fail::NoLevel("It only gives its voltage, 3870 mV, and no percentage.".into())));
    }

    #[test]
    fn settings_are_read_and_written_through_their_features() {
        fn dpi(f: u8, a: &[u8]) -> Vec<u8> {
            match f {
                1 => vec![0, 0x01, 0x90, 0xe0, 0x32, 0x0c, 0x80, 0, 0],
                2 => vec![0, 0x06, 0x40, 0x03, 0x20],
                _ => a.to_vec(),
            }
        }
        fn rate(f: u8, _: &[u8]) -> Vec<u8> {
            if f == 0 { vec![0b1000_1011] } else { vec![1] }
        }
        let (mut d, log) = receiver(1, vec![(DPI, dpi), (RATE, rate)]);
        d.probe().unwrap();
        let s = d.get_state().unwrap();
        assert_eq!((s.dpi, s.dpi_steps, s.can.dpi), (Some(1600), vec![Steps { min: 400, max: 3200, step: 50 }], Access::Write));
        assert_eq!((s.polling_hz, s.polling_options), (Some(1000), vec![125, 250, 500, 1000]));
        d.set_dpi(800).unwrap();
        assert_eq!(log.borrow().sent.last().unwrap()[2..], [5, 0x30 | US, 0, 0x03, 0x20]);
        d.set_polling_rate(500).unwrap();
        assert_eq!(log.borrow().sent.last().unwrap()[2..5], [6, 0x20 | US, 2]);
    }

    #[test]
    fn an_onboard_profile_leaves_reading_only() {
        let (mut d, _) = receiver(1, vec![(EXTENDED_RATE, |f, _| if f == 1 { vec![0, 0b1111001] } else { vec![6] }), (ONBOARD_PROFILES, |_, _| vec![1])]);
        d.probe().unwrap();
        let s = d.get_state().unwrap();
        assert_eq!((s.polling_hz, s.can.polling, s.can.dpi), (Some(8000), Access::Read, Access::None));
        assert_eq!(s.polling_options, [125, 1000, 2000, 4000, 8000]);
        assert!(!s.note.is_empty());
    }

    #[test]
    fn nobody_home_is_told_apart_from_asleep() {
        // All slots before 7 are empty; with 0 every one is out of reach.
        assert_eq!(receiver(7, vec![]).0.probe(), Err(Fail::Absent));
        assert_eq!(receiver(0, vec![]).0.probe(), Err(Fail::Asleep));
        let (wire, _) = fake(|_| vec![]);
        assert_eq!(Logitech::new(wire).probe(), Err(Fail::Asleep));
    }

    #[test]
    fn dpi_lists_come_in_two_forms() {
        let one = |v| Steps { min: v, max: v, step: 1 };
        assert_eq!(parse_dpi_list(&[0x01, 0x90, 0x03, 0x20, 0, 0, 0x06, 0x40]), [one(400), one(800)]);
        assert_eq!(parse_dpi_list(&[0xe0, 0x32, 0x0c, 0x80]), []);
        assert_eq!(parse_dpi_list(&[0x01, 0x90, 0xe0, 0x32]), [one(400)], "cut off");
    }
}
