//! Battery of mice by smaller makers, whose receivers come in a few families. Only questions, nothing is ever changed. The
//! formats are those that owners worked out for the projects named in the docs.
use super::{
    wire::{Shape, Wire},
    Access, Capabilities, Entry, Fail, Level, Outcome, PeripheralDriver, Setup,
};
use std::{thread::sleep, time::Duration};

const BATTERY: Capabilities = Capabilities { battery: Access::Read, dpi: Access::None, polling: Access::None, sleep: Access::None, profile: Access::None };
const PAUSE: Duration = Duration::from_millis(30);

fn level(percent: u8, charging: u8) -> Outcome<Level> {
    if percent > 100 { Err(Fail::Refused) } else { Ok(Level { percent, charging: Some(charging != 0) }) }
}

/// Ninjutso: feature reports that start with their number and a command, which the answer repeats.
pub struct Ninjutso {
    wire: Box<dyn Wire>,
    sora2: bool,
    cable: bool,
}

impl Ninjutso {
    pub fn collection(variant: &str) -> Shape {
        let (page, feature) = if variant == "sora2" { (0xffa0, 32) } else { (0xff01, 16) };
        Shape { page, usage: 1, feature, output: 0, input: 0 }
    }
    pub fn new(wire: Box<dyn Wire>, entry: &Entry) -> Self {
        Self { wire, sora2: entry.variant == "sora2", cable: entry.link == "USB cable" }
    }
    fn ask(&mut self, report: u8, size: usize, command: u8) -> Outcome<Vec<u8>> {
        let mut question = vec![0; size];
        (question[0], question[1], question[4]) = (report, command, 1);
        self.wire.set_feature(&question)?;
        for _ in 0..4 {
            sleep(PAUSE);
            let a = self.wire.get_feature(report)?;
            if a.len() >= size && a[..2] == question[..2] {
                return Ok(a);
            }
        }
        Err(Fail::Asleep)
    }
}

impl PeripheralDriver for Ninjutso {
    fn capabilities(&self) -> Capabilities {
        BATTERY
    }
    fn read_battery(&mut self) -> Outcome<Level> {
        if self.sora2 {
            let a = self.ask(0x05, 32, 0x15)?;
            return match (a[12] != 0 || self.cable, a[9]) {
                (false, _) => Err(Fail::Asleep),
                // The maker's own software reads 0 as full.
                (true, 0) => level(100, a[10]),
                (true, percent) => level(percent, a[10]),
            };
        }
        let mut value = |command| self.ask(0x06, 16, command).map(|a| a[8]);
        let (percent, charging) = (value(0x12)?, value(0x11)?);
        if !self.cable && self.ask(0x06, 16, 0x13)?[8] != 1 {
            return Err(Fail::Asleep);
        }
        level(percent, charging)
    }
    fn get_state(&mut self) -> Outcome<Setup> {
        Ok(Setup { can: BATTERY, ..Default::default() })
    }
}

/// Receivers by Compx: reports of 17 bytes with number 8, a command and a checksum.
pub struct Compx(Box<dyn Wire>);
pub const COMPX: Shape = Shape { page: 0xff02, usage: 2, feature: 0, output: 17, input: 17 };

fn compx_checksum(r: &[u8]) -> u8 {
    r[..16].iter().fold(0x55u8, |sum, b| sum.wrapping_sub(*b))
}

impl Compx {
    pub fn new(wire: Box<dyn Wire>) -> Self {
        Self(wire)
    }
    fn ask(&mut self, command: u8) -> Outcome<Vec<u8>> {
        let mut question = [0; 17];
        (question[0], question[1]) = (8, command);
        question[16] = compx_checksum(&question);
        self.0.write(&question)?;
        // Other reports can come in between.
        for _ in 0..20 {
            let Some(a) = self.0.read(Duration::from_millis(300))? else { break };
            if a.len() == 17 && a[..2] == question[..2] && a[16] == compx_checksum(&a) {
                return Ok(a);
            }
        }
        Err(Fail::Asleep)
    }
}

impl PeripheralDriver for Compx {
    fn capabilities(&self) -> Capabilities {
        BATTERY
    }
    fn read_battery(&mut self) -> Outcome<Level> {
        let a = self.ask(0x04)?;
        // A receiver without its mouse says 0.
        if a[6] == 0 { Err(Fail::Asleep) } else { level(a[6], a[7]) }
    }
    fn get_state(&mut self) -> Outcome<Setup> {
        Ok(Setup { can: BATTERY, ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::{super::{look_up, wire::fake::fake}, *};

    #[test]
    fn compx_questions_and_answers_carry_a_checksum() {
        let (wire, log) = fake(|q| {
            let mut a = q.to_vec();
            (a[6], a[7]) = (64, 1);
            let broken = a.clone();
            a[16] = compx_checksum(&a);
            vec![vec![1, 2, 3], broken, a]
        });
        assert_eq!(Compx::new(wire).read_battery(), Ok(Level { percent: 64, charging: Some(true) }));
        assert_eq!(log.borrow().sent, [[8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49]]);
        let (silent, _) = fake(|_| vec![]);
        assert_eq!(Compx::new(silent).read_battery(), Err(Fail::Asleep));
    }

    #[test]
    fn a_sora_v2_is_read_with_its_own_rules() {
        let sora = |model: &str, percent: u8, online: u8| {
            let (wire, log) = fake(move |q| {
                let mut a = q.to_vec();
                (a[9], a[10], a[12]) = (percent, 0, online);
                vec![vec![0; 32], a]
            });
            let level = Ninjutso::new(wire, &look_up(model).unwrap()).read_battery();
            assert_eq!((log.borrow().sent[0].len(), &log.borrow().sent[0][..5]), (32, &[5, 0x15, 0, 0, 1][..]));
            level
        };
        assert_eq!(sora("1915:AE1C", 81, 1).unwrap().percent, 81);
        assert_eq!(sora("1915:AE1C", 0, 1).unwrap().percent, 100);
        assert_eq!(sora("1915:AE1C", 81, 0), Err(Fail::Asleep));
        assert_eq!(sora("1915:AE11", 81, 0).unwrap().percent, 81, "on the cable it never counts as online");
        assert_eq!(sora("1915:AE1C", 101, 1), Err(Fail::Refused));
    }

    #[test]
    fn a_sora_v3_answers_one_value_at_a_time() {
        let sora = |model: &str, online: u8| {
            let (wire, log) = fake(move |q| {
                let mut a = q.to_vec();
                a[8] = match q[1] { 0x13 => online, 0x12 => 55, _ => 0 };
                vec![a]
            });
            let level = Ninjutso::new(wire, &look_up(model).unwrap()).read_battery();
            let commands: Vec<u8> = log.borrow().sent.iter().map(|q| q[1]).collect();
            (level, commands)
        };
        assert_eq!(sora("093A:EB02", 1), (Ok(Level { percent: 55, charging: Some(false) }), vec![0x12, 0x11, 0x13]));
        assert_eq!(sora("093A:EB02", 0).0, Err(Fail::Asleep));
        assert_eq!(sora("093A:E010", 0).1, [0x12, 0x11], "its cable does not know that question");
    }
}
