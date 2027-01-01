//! Razer mice and their receivers. The format is the one the OpenRazer project documents: 90 bytes with status,
//! transaction, size, class, command, arguments and a checksum. Commands from 0x80 on read, the ones below change something.
//! An answer counts only if it is a complete reply to the very question asked.
use super::{wire::Wire, Access, Capabilities, Entry, Fail, Level, Outcome, PeripheralDriver, Setup, Steps};
use std::{thread::sleep, time::Duration};

/// Size of the report with its number.
pub const REPORT: u16 = 91;

const STATUS: usize = 0;
const TRANSACTION: usize = 1;
const SIZE: usize = 5;
const CLASS: usize = 6;
const COMMAND: usize = 7;
const ARGUMENTS: usize = 8;
const CHECKSUM: usize = 88;

/// Class, command and size of the arguments.
type Command = (u8, u8, u8);
const BATTERY: Command = (0x07, 0x80, 2);
const GET_DPI: Command = (0x04, 0x85, 7);
const SET_DPI: Command = (0x04, 0x05, 7);
const GET_SLEEP: Command = (0x07, 0x83, 2);
const SET_SLEEP: Command = (0x07, 0x03, 2);
/// Mice up to 1000 Hz, and the Viper V3 Pro on its cable.
const GET_RATE: Command = (0x00, 0x85, 1);
const SET_RATE: Command = (0x00, 0x05, 1);
const RATES: &[(u32, u8)] = &[(125, 8), (500, 2), (1000, 1)];
/// Receivers up to 8000 Hz.
const GET_FAST_RATE: Command = (0x00, 0xc0, 1);
const SET_FAST_RATE: Command = (0x00, 0x40, 2);
const FAST_RATES: &[(u32, u8)] = &[(125, 0x40), (500, 0x10), (1000, 8), (2000, 4), (4000, 2), (8000, 1)];
/// What OpenRazer allows.
const SLEEP: (u32, u32) = (60, 900);

const PAUSE: Duration = Duration::from_millis(60);

fn checksum(r: &[u8]) -> u8 {
    r[2..CHECKSUM].iter().fold(0, |sum, b| sum ^ b)
}

fn frame(transaction: u8, (class, command, size): Command, arguments: &[u8]) -> [u8; 91] {
    let mut full = [0; 91];
    let r = &mut full[1..];
    (r[TRANSACTION], r[SIZE], r[CLASS], r[COMMAND]) = (transaction, size, class, command);
    r[ARGUMENTS..ARGUMENTS + arguments.len()].copy_from_slice(arguments);
    r[CHECKSUM] = checksum(r);
    full
}

/// None = not ready, or still the answer to another question.
fn parse(question: &[u8], answer: &[u8]) -> Option<Outcome<[u8; 8]>> {
    let (q, r) = (&question[1..], answer.get(1..91)?);
    if [TRANSACTION, CLASS, COMMAND].iter().any(|&i| r[i] != q[i]) {
        return None;
    }
    match r[STATUS] {
        2 if checksum(r) == r[CHECKSUM] => Some(Ok(*r[ARGUMENTS..].first_chunk()?)),
        3 | 5 => Some(Err(Fail::Refused)),
        4 => Some(Err(Fail::Asleep)),
        _ => None,
    }
}

pub struct Razer {
    wire: Box<dyn Wire>,
    transaction: u8,
    fast: bool,
    dpi: Option<(u32, u32)>,
}

impl Razer {
    pub fn new(wire: Box<dyn Wire>, entry: &Entry) -> Self {
        Self { wire, transaction: entry.transaction.unwrap_or(0x1f), fast: entry.variant == "hyper", dpi: entry.dpi }
    }

    fn ask(&mut self, command: Command, arguments: &[u8]) -> Outcome<[u8; 8]> {
        let question = frame(self.transaction, command, arguments);
        self.wire.set_feature(&question)?;
        for _ in 0..6 {
            sleep(PAUSE);
            if let Some(answer) = parse(&question, &self.wire.get_feature(0)?) {
                return answer;
            }
        }
        Err(Fail::Asleep)
    }
}

impl PeripheralDriver for Razer {
    fn capabilities(&self) -> Capabilities {
        let w = Access::Write;
        Capabilities { battery: Access::Read, dpi: w, polling: w, sleep: w, profile: Access::None }
    }

    fn read_battery(&mut self) -> Outcome<Level> {
        match self.ask(BATTERY, &[])?[1] {
            // A mouse that is on never has 0: the receiver says so while it cannot reach the mouse.
            0 => Err(Fail::Asleep),
            raw => Ok(Level { percent: ((raw as u32 * 100 + 127) / 255).max(1) as u8, charging: None }),
        }
    }

    fn get_state(&mut self) -> Outcome<Setup> {
        // Without a range in the table nobody has checked this model, so it is not asked either.
        let Some((min, max)) = self.dpi else { return Ok(Setup::default()) };
        let mut s = Setup { can: self.capabilities(), ..Default::default() };
        match self.ask(GET_DPI, &[0]) {
            Ok(a) => (s.dpi, s.dpi_steps) = (Some(u16::from_be_bytes([a[1], a[2]]) as u32), vec![Steps { min, max, step: 50 }]),
            Err(Fail::Asleep) => return Err(Fail::Asleep),
            Err(_) => s.can.dpi = Access::None,
        }
        let (get, rates, at) = if self.fast { (GET_FAST_RATE, FAST_RATES, 1) } else { (GET_RATE, RATES, 0) };
        match self.ask(get, &[]) {
            Ok(a) => {
                s.polling_hz = rates.iter().find(|r| r.1 == a[at]).map(|r| r.0);
                s.polling_options = rates.iter().map(|r| r.0).collect();
            }
            Err(_) => s.can.polling = Access::None,
        }
        match self.ask(GET_SLEEP, &[]) {
            Ok(a) => (s.sleep_seconds, s.sleep_range) = (Some(u16::from_be_bytes([a[0], a[1]]) as u32), Some(SLEEP)),
            Err(_) => s.can.sleep = Access::None,
        }
        Ok(s)
    }

    fn set_dpi(&mut self, dpi: u32) -> Outcome<()> {
        let [hi, lo] = u16::try_from(dpi).map_err(|_| Fail::Refused)?.to_be_bytes();
        // Both directions, and kept when the mouse is switched off.
        self.ask(SET_DPI, &[1, hi, lo, hi, lo]).map(|_| ())
    }

    fn set_polling_rate(&mut self, hz: u32) -> Outcome<()> {
        let rates = if self.fast { FAST_RATES } else { RATES };
        let code = rates.iter().find(|r| r.0 == hz).ok_or(Fail::Refused)?.1;
        if self.fast {
            // The receiver wants it twice.
            self.ask(SET_FAST_RATE, &[0, code])?;
            return self.ask(SET_FAST_RATE, &[1, code]).map(|_| ());
        }
        self.ask(SET_RATE, &[code]).map(|_| ())
    }

    fn set_sleep(&mut self, seconds: u32) -> Outcome<()> {
        let seconds = u16::try_from(seconds).map_err(|_| Fail::Refused)?;
        self.ask(SET_SLEEP, &seconds.to_be_bytes()).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::{super::{look_up, wire::fake::fake}, *};

    /// Answers like a mouse with these arguments.
    fn reply(question: &[u8], status: u8, arguments: &[u8]) -> Vec<u8> {
        let mut r = question.to_vec();
        r[1 + STATUS] = status;
        r[1 + ARGUMENTS..1 + ARGUMENTS + arguments.len()].copy_from_slice(arguments);
        r[1 + CHECKSUM] = checksum(&r[1..]);
        r
    }
    fn mouse(model: &str, status: u8) -> (Razer, std::rc::Rc<std::cell::RefCell<super::super::wire::fake::Log>>) {
        let mut dpi = [1u8, 0x06, 0x40, 0x06, 0x40];
        let (wire, log) = fake(move |q| {
            let r = &q[1..];
            let a: Vec<u8> = match (r[CLASS], r[COMMAND]) {
                (7, 0x80) => vec![0, 128],
                (4, 0x85) => dpi.to_vec(),
                (4, 0x05) => {
                    dpi.copy_from_slice(&r[ARGUMENTS..ARGUMENTS + 5]);
                    vec![]
                }
                (0, 0xc0) => vec![0, 8],
                (0, 0x85) => vec![2],
                (7, 0x83) => vec![0x01, 0x2c],
                _ => vec![],
            };
            vec![reply(q, status, &a)]
        });
        (Razer::new(wire, &look_up(model).unwrap()), log)
    }

    /// Written out by hand, so that a slip in the constants above cannot send anything else.
    #[test]
    fn the_battery_question_is_exactly_that() {
        let set: Vec<(usize, u8)> = frame(0x1f, BATTERY, &[]).into_iter().enumerate().filter(|(_, b)| *b != 0).collect();
        assert_eq!(set, [(2, 0x1f), (6, 0x02), (7, 0x07), (8, 0x80), (89, 0x85)]);
        for (_, read, _) in [BATTERY, GET_DPI, GET_RATE, GET_FAST_RATE, GET_SLEEP] {
            assert!(read & 0x80 != 0);
        }
    }

    #[test]
    fn reading_only_asks() {
        let (mut m, log) = mouse("1532:00C1", 2);
        assert_eq!(m.read_battery(), Ok(Level { percent: 50, charging: None }));
        let s = m.get_state().unwrap();
        assert_eq!((s.dpi, s.polling_hz, s.sleep_seconds), (Some(1600), Some(1000), Some(300)));
        assert_eq!(s.polling_options.last(), Some(&8000));
        assert!(log.borrow().sent.iter().all(|q| q[1 + COMMAND] & 0x80 != 0), "a command that changes something");
        let (mut wired, _) = mouse("1532:00C0", 2);
        let s = wired.get_state().unwrap();
        assert_eq!((s.polling_hz, s.polling_options.last()), (Some(500), Some(&1000)));
    }

    #[test]
    fn models_nobody_checked_are_asked_for_the_battery_only() {
        let (mut m, log) = mouse("1532:00B7", 2);
        assert_eq!(m.get_state(), Ok(Setup::default()));
        assert!(log.borrow().sent.is_empty());
    }

    #[test]
    fn changes_are_framed_as_documented() {
        let (mut m, log) = mouse("1532:00C1", 2);
        m.set_dpi(3200).unwrap();
        m.set_polling_rate(4000).unwrap();
        m.set_sleep(300).unwrap();
        let sent: Vec<Vec<u8>> = log.borrow().sent.iter().map(|q| q[1 + CLASS..1 + CLASS + 7].to_vec()).collect();
        assert_eq!(sent, [[4, 5, 1, 0x0c, 0x80, 0x0c, 0x80], [0, 0x40, 0, 2, 0, 0, 0], [0, 0x40, 1, 2, 0, 0, 0], [7, 3, 0x01, 0x2c, 0, 0, 0]]);
        assert_eq!(m.get_state().unwrap().dpi, Some(3200));
        assert!(m.set_polling_rate(333).is_err());
    }

    #[test]
    fn answers_are_only_believed_when_complete() {
        let q = frame(0x1f, BATTERY, &[]);
        let ok = reply(&q, 2, &[0, 128]);
        assert_eq!(parse(&q, &ok), Some(Ok([0, 128, 0, 0, 0, 0, 0, 0])));
        let changed = |at: usize, to: u8| { let mut r = ok.clone(); r[at] = to; parse(&q, &r) };
        assert_eq!(changed(30, 1), None, "checksum");
        assert_eq!(changed(1 + COMMAND, 0x84), None, "an answer to another program");
        assert_eq!((changed(1, 0), changed(1, 1)), (None, None), "not ready");
        assert_eq!(changed(1, 4), Some(Err(Fail::Asleep)));
        assert_eq!(parse(&q, &[0; 91]), None);
        assert_eq!(parse(&q, &[0; 20]), None);
        for (status, fail) in [(1, Fail::Asleep), (4, Fail::Asleep), (5, Fail::Refused)] {
            assert_eq!(mouse("1532:00C1", status).0.read_battery(), Err(fail));
        }
        let (wire, _) = fake(|q| vec![reply(q, 2, &[0, 0])]);
        assert_eq!(Razer::new(wire, &look_up("1532:00C1").unwrap()).read_battery(), Err(Fail::Asleep), "0 is no level");
    }
}
