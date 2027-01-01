//! Which of its four profiles a Wooting keyboard uses, and switching between them, as Wootility does it. The commands are
//! the ones Wooting's RGB SDK and the Wooting Profile Switcher use. Newer firmware with another collection is not supported.
use super::{
    wire::{Shape, Wire},
    Access, Capabilities, Fail, Outcome, PeripheralDriver, Setup,
};
use std::time::Duration;

pub const CONFIG: Shape = Shape { page: 0x1337, usage: 0, feature: 8, output: 0, input: 0 };
const PROFILES: u8 = 4;
const GET_PROFILE: u8 = 11;
const ACTIVATE_PROFILE: u8 = 23;
const RELOAD_PROFILE: u8 = 7;

pub struct Wooting {
    wire: Box<dyn Wire>,
    /// The One and the Two with their first firmware answer in a shorter form.
    first: bool,
}

impl Wooting {
    pub fn new(wire: Box<dyn Wire>, first: bool) -> Self {
        Self { wire, first }
    }

    /// Returns what follows the header of the answer.
    fn ask(&mut self, command: u8, argument: u8) -> Outcome<Vec<u8>> {
        self.wire.set_feature(&[0, 0xd0, 0xda, command, argument, 0, 0, 0])?;
        let (size, header) = if self.first { (128, 4) } else { (256, 5) };
        let mut answer = vec![];
        // Some send it in pieces.
        while answer.len() < size {
            let Some(part) = self.wire.read(Duration::from_millis(1000))? else { break };
            answer.extend(part);
        }
        match answer.get(header..) {
            Some(data) if answer.len() == size && answer[..3] == [0xd0, 0xda, command] => Ok(data.to_vec()),
            _ => Err(Fail::Refused),
        }
    }
}

impl PeripheralDriver for Wooting {
    fn capabilities(&self) -> Capabilities {
        Capabilities { profile: Access::Write, ..Default::default() }
    }
    fn get_state(&mut self) -> Outcome<Setup> {
        let profile = self.ask(GET_PROFILE, 0)?.first().copied().filter(|p| *p < PROFILES).ok_or(Fail::Refused)?;
        Ok(Setup { can: self.capabilities(), profile: Some(profile), profiles: PROFILES, ..Default::default() })
    }
    fn set_profile(&mut self, index: u8) -> Outcome<()> {
        if index >= PROFILES {
            return Err(Fail::Refused);
        }
        self.ask(ACTIVATE_PROFILE, index)?;
        self.ask(RELOAD_PROFILE, index).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::{super::wire::fake::{fake, Log}, *};
    use std::{cell::RefCell, rc::Rc};

    fn keyboard(first: bool, start: u8) -> (Wooting, Rc<RefCell<Log>>) {
        let mut profile = start;
        let (wire, log) = fake(move |q| {
            let mut a = vec![0; if first { 128 } else { 256 }];
            a[..3].copy_from_slice(&q[1..4]);
            if q[3] == ACTIVATE_PROFILE {
                profile = q[4];
            }
            a[if first { 4 } else { 5 }] = profile;
            a.chunks(64).map(|c| c.to_vec()).collect()
        });
        (Wooting::new(wire, first), log)
    }

    #[test]
    fn the_profile_is_read_and_switched() {
        for first in [false, true] {
            let (mut k, log) = keyboard(first, 2);
            assert_eq!(k.get_state().unwrap().profile, Some(2));
            k.set_profile(1).unwrap();
            assert_eq!(k.get_state().unwrap().profile, Some(1));
            assert_eq!(log.borrow().sent[1..3], [[0, 0xd0, 0xda, 23, 1, 0, 0, 0], [0, 0xd0, 0xda, 7, 1, 0, 0, 0]]);
        }
    }

    #[test]
    fn nothing_outside_the_four_profiles_is_sent_or_believed() {
        let (mut k, log) = keyboard(false, 9);
        assert_eq!(k.get_state(), Err(Fail::Refused));
        let before = log.borrow().sent.len();
        assert_eq!(k.set_profile(4), Err(Fail::Refused));
        assert_eq!(log.borrow().sent.len(), before);
        let (wire, _) = fake(|_| vec![vec![0xd0, 0xda]]);
        assert_eq!(Wooting::new(wire, false).get_state(), Err(Fail::Refused), "cut off");
    }
}
