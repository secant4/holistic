//! The only way from Holistic to a device. Everything that sends is in this file.
//! Collections with keys, clicks or movement are never opened for reading. Most adapters get a collection of the maker's own;
//! the Razer mice carry their report in the mouse collection, which is opened without read or write access, so that nothing
//! but that report can pass.
use super::{Fail, Outcome};
use crate::modules::deskctrl::hid_battery::{interface_path, open, Handle};
use std::time::{Duration, Instant};
use windows::{
    core::PCWSTR,
    Win32::{
        Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_SetFeature},
        Foundation::{ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0},
        Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::{
            Threading::{CreateEventW, WaitForSingleObject},
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        },
    },
};

/// Reports start with their number, 0 where the device has only one.
pub trait Wire {
    fn set_feature(&mut self, report: &[u8]) -> Outcome<()>;
    /// `number` is the report to read. The answer starts with it.
    fn get_feature(&mut self, number: u8) -> Outcome<Vec<u8>>;
    fn write(&mut self, report: &[u8]) -> Outcome<()>;
    /// Waits for the next report. None = nothing came in time.
    fn read(&mut self, wait: Duration) -> Outcome<Option<Vec<u8>>>;
}

/// Usage page, usage (0 = any), and the smallest feature, output and input report that will do, each with its number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub page: u16,
    pub usage: u16,
    pub feature: u16,
    pub output: u16,
    pub input: u16,
}

/// Generic desktop, keyboard and media keys: what people type, click and move.
fn is_input(page: u16) -> bool {
    matches!(page, 0x01 | 0x07 | 0x09 | 0x0c)
}

/// The first collection of that shape, over a handle without read or write access, and its real sizes.
fn find(nodes: &[String], shape: Shape) -> Option<(&String, Handle, Shape)> {
    nodes.iter().find_map(|node| {
        let (device, _about, c) = open(node)?;
        let fits = c.UsagePage == shape.page
            && (c.Usage == shape.usage || shape.usage == 0)
            && c.FeatureReportByteLength >= shape.feature
            && c.OutputReportByteLength >= shape.output
            && c.InputReportByteLength >= shape.input;
        let real = Shape { feature: c.FeatureReportByteLength, output: c.OutputReportByteLength, input: c.InputReportByteLength, ..shape };
        fits.then_some((node, device, real))
    })
}

/// Feature reports only, over a handle without read or write access.
struct Features {
    device: Handle,
    size: usize,
}

impl Wire for Features {
    fn set_feature(&mut self, report: &[u8]) -> Outcome<()> {
        if report.len() > self.size {
            return Err(Fail::Absent);
        }
        // Windows wants the full length.
        let mut full = report.to_vec();
        full.resize(self.size, 0);
        if unsafe { HidD_SetFeature(self.device.0, full.as_ptr() as _, self.size as u32) } { Ok(()) } else { Err(Fail::Refused) }
    }
    fn get_feature(&mut self, number: u8) -> Outcome<Vec<u8>> {
        let mut report = vec![0; self.size];
        report[0] = number;
        if unsafe { HidD_GetFeature(self.device.0, report.as_mut_ptr() as _, self.size as u32) } { Ok(report) } else { Err(Fail::Refused) }
    }
    fn write(&mut self, _: &[u8]) -> Outcome<()> {
        Err(Fail::Absent)
    }
    fn read(&mut self, _: Duration) -> Outcome<Option<Vec<u8>>> {
        Err(Fail::Absent)
    }
}

pub fn features(nodes: &[String], shape: Shape) -> Outcome<Box<dyn Wire>> {
    let (_, device, real) = find(nodes, shape).filter(|_| !is_input(shape.page)).ok_or(Fail::Absent)?;
    Ok(Box::new(Features { device, size: real.feature as usize }))
}

/// The report of `size` bytes in the collection of a mouse.
pub fn mouse_report(mice: &[String], size: u16) -> Outcome<Box<dyn Wire>> {
    let (_, device, real) = find(mice, Shape { page: 0x01, usage: 0x02, feature: size, output: 0, input: 0 }).ok_or(Fail::Absent)?;
    Ok(Box::new(Features { device, size: real.feature as usize }))
}

/// A collection of the maker's own, open in both directions.
struct Line {
    asked: Shape,
    real: Shape,
    device: Handle,
    features: Features,
}

impl Line {
    /// Starts reading or writing and waits. None = nothing happened in time.
    fn transfer(&self, wait: Duration, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>) -> Outcome<Option<usize>> {
        unsafe {
            let done = Handle(CreateEventW(None, true, false, None).map_err(|_| Fail::Refused)?);
            let mut state = OVERLAPPED { hEvent: done.0, ..Default::default() };
            if start(self.device.0, &mut state).is_err_and(|e| e.code() != ERROR_IO_PENDING.to_hresult()) {
                return Err(Fail::InUse);
            }
            if WaitForSingleObject(done.0, wait.as_millis() as u32) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.device.0, Some(&state));
            }
            // Waits for the end in any case: until then Windows may still write to `state` and the buffer.
            let mut n = 0;
            match GetOverlappedResult(self.device.0, &state, &mut n, true) {
                Ok(()) => Ok(Some(n as usize)),
                Err(e) if e.code() == ERROR_OPERATION_ABORTED.to_hresult() => Ok(None),
                Err(_) => Err(Fail::InUse),
            }
        }
    }
}

struct Conversation(Vec<Line>);

impl Wire for Conversation {
    fn set_feature(&mut self, report: &[u8]) -> Outcome<()> {
        self.0[0].features.set_feature(report)
    }
    fn get_feature(&mut self, number: u8) -> Outcome<Vec<u8>> {
        self.0[0].features.get_feature(number)
    }
    /// Goes to the collection that was asked for with that length.
    fn write(&mut self, report: &[u8]) -> Outcome<()> {
        let line = self.0.iter().find(|l| l.asked.output as usize == report.len()).ok_or(Fail::Absent)?;
        let mut full = report.to_vec();
        full.resize(line.real.output as usize, 0);
        let sent = line.transfer(Duration::from_millis(500), |h, o| unsafe { WriteFile(h, Some(&full), None, Some(o)) })?;
        sent.map(|_| ()).ok_or(Fail::Asleep)
    }
    fn read(&mut self, wait: Duration) -> Outcome<Option<Vec<u8>>> {
        let end = Instant::now() + wait;
        // Alternates between the collections: HID++ answers in either.
        let each = if self.0.len() > 1 { Duration::from_millis(5) } else { wait };
        loop {
            for line in &self.0 {
                let mut report = vec![0; line.real.input as usize];
                if let Some(n) = line.transfer(each, |h, o| unsafe { ReadFile(h, Some(&mut report), None, Some(o)) })? {
                    report.truncate(n);
                    // Devices without numbered reports get a 0 in front from Windows.
                    if report.first() == Some(&0) {
                        report.remove(0);
                    }
                    return Ok(Some(report));
                }
            }
            if Instant::now() >= end {
                return Ok(None);
            }
        }
    }
}

/// Connects to every one of `shapes` the device has, in that order, and needs at least one. Only the collections that fit
/// are opened, which is why this does not go through hidapi: that opens every device there is, keyboards too.
pub fn conversation(nodes: &[String], shapes: &[Shape]) -> Outcome<Box<dyn Wire>> {
    let mut lines = vec![];
    for shape in shapes.iter().filter(|s| !is_input(s.page)) {
        let Some((node, quiet, real)) = find(nodes, *shape) else { continue };
        let path = interface_path(node).ok_or(Fail::Absent)?;
        let (access, share) = (GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE);
        let device = unsafe { CreateFileW(PCWSTR(path.as_ptr()), access, share, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None) };
        let device = Handle(device.map_err(|_| Fail::InUse)?);
        lines.push(Line { asked: *shape, real, device, features: Features { device: quiet, size: real.feature as usize } });
    }
    if lines.is_empty() { Err(Fail::Absent) } else { Ok(Box::new(Conversation(lines))) }
}

/// Logitech's collections: long and short reports on a receiver, long ones only over Bluetooth and on newer cables.
pub fn hidpp(nodes: &[String]) -> Outcome<Box<dyn Wire>> {
    let shape = |page, usage, size| Shape { page, usage, feature: 0, output: size, input: size };
    conversation(nodes, &[shape(0xff00, 0x02, 20), shape(0xff00, 0x01, 7)]).or_else(|_| conversation(nodes, &[shape(0xff43, 0x0202, 20)]))
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use std::{cell::RefCell, collections::VecDeque, rc::Rc};

    /// Notes what is sent and lets `answer` reply.
    #[derive(Default)]
    pub struct Log {
        pub sent: Vec<Vec<u8>>,
        waiting: VecDeque<Vec<u8>>,
        last: Option<Vec<u8>>,
    }
    pub struct Fake<F> {
        log: Rc<RefCell<Log>>,
        answer: F,
    }
    pub fn fake<F: FnMut(&[u8]) -> Vec<Vec<u8>> + 'static>(answer: F) -> (Box<dyn Wire>, Rc<RefCell<Log>>) {
        let log = Rc::new(RefCell::new(Log::default()));
        (Box::new(Fake { log: log.clone(), answer }), log)
    }
    impl<F: FnMut(&[u8]) -> Vec<Vec<u8>>> Wire for Fake<F> {
        fn set_feature(&mut self, report: &[u8]) -> Outcome<()> {
            self.write(report)
        }
        fn get_feature(&mut self, _: u8) -> Outcome<Vec<u8>> {
            // A feature report stays until the next one.
            let next = self.read(Duration::ZERO)?;
            let mut log = self.log.borrow_mut();
            log.last = next.or(log.last.take());
            log.last.clone().ok_or(Fail::Refused)
        }
        fn write(&mut self, report: &[u8]) -> Outcome<()> {
            let mut log = self.log.borrow_mut();
            log.sent.push(report.to_vec());
            log.waiting.extend((self.answer)(report));
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Outcome<Option<Vec<u8>>> {
            Ok(self.log.borrow_mut().waiting.pop_front())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_with_input_are_out_of_reach() {
        for page in [0x01, 0x07, 0x09, 0x0c] {
            let shape = Shape { page, usage: 2, feature: 0, output: 0, input: 0 };
            assert!(matches!(features(&[], shape), Err(Fail::Absent)) && matches!(conversation(&[], &[shape]), Err(Fail::Absent)));
            assert!(is_input(page));
        }
        assert!([0xff00, 0xff43, 0xffa0, 0xff02, 0x1337].iter().all(|p| !is_input(*p)));
    }

    /// A pipe stands in for the device: reading and writing work the same way there.
    #[test]
    fn a_conversation_waits_stops_waiting_and_goes_on() {
        use windows::{core::HSTRING, Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX, Win32::System::Pipes::*};
        let name = HSTRING::from(format!(r"\\.\pipe\holistic-wire-test-{}", std::process::id()));
        let (server, client) = unsafe {
            let kind = PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT;
            let server = Handle(CreateNamedPipeW(&name, PIPE_ACCESS_DUPLEX, kind, 1, 256, 256, 0, None));
            let access = GENERIC_READ.0 | GENERIC_WRITE.0;
            (server, Handle(CreateFileW(&name, access, Default::default(), None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).unwrap()))
        };
        let say = |b: &[u8]| unsafe { WriteFile(server.0, Some(b), None, None).unwrap() };
        let quiet = Features { device: Handle(unsafe { CreateEventW(None, true, false, None).unwrap() }), size: 8 };
        let asked = Shape { page: 0xff00, usage: 1, feature: 0, output: 7, input: 7 };
        let mut c = Conversation(vec![Line { asked, real: Shape { output: 9, input: 20, ..asked }, device: client, features: quiet }]);

        let t = Instant::now();
        assert_eq!(c.read(Duration::from_millis(60)), Ok(None));
        assert!(t.elapsed() >= Duration::from_millis(50) && t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        say(&[0x10, 1, 2]);
        assert_eq!(c.read(Duration::from_secs(2)), Ok(Some(vec![0x10, 1, 2])), "a wait that ran out does no harm");
        say(&[0, 7, 8]);
        assert_eq!(c.read(Duration::from_secs(2)), Ok(Some(vec![7, 8])), "without the 0 from Windows");

        c.write(&[1, 2, 3, 4, 5, 6, 7]).unwrap();
        assert_eq!(c.write(&[1, 2]), Err(Fail::Absent), "no collection of that length");
        let (mut got, mut n) = ([0; 64], 0);
        unsafe { ReadFile(server.0, Some(&mut got), Some(&mut n), None).unwrap() };
        assert_eq!(got[..n as usize], [1, 2, 3, 4, 5, 6, 7, 0, 0], "filled up to the length Windows wants");
        drop(server);
        assert_eq!(c.read(Duration::from_secs(2)), Err(Fail::InUse));
    }

    /// The promise in the module text, checked against the code of all of DeskCtrl.
    #[test]
    fn only_this_file_sends() {
        let code = |text: &'static str| -> String {
            text.split("#[cfg(test)]").next().unwrap().lines().filter(|l| !l.trim_start().starts_with("//") && !l.starts_with("use ")).collect()
        };
        let others = [
            include_str!("mod.rs"), include_str!("razer.rs"), include_str!("logitech.rs"), include_str!("mice.rs"), include_str!("wooting.rs"),
            include_str!("../battery.rs"), include_str!("../hid_battery.rs"), include_str!("../provider.rs"), include_str!("../companion.rs"),
        ];
        for text in others.map(code) {
            for banned in ["SetFeature(", "send_feature_report", "WriteFile", "GENERIC_WRITE", "open_path", "GetInputReport"] {
                assert!(!text.contains(banned), "{banned}");
            }
        }
        let here = code(include_str!("wire.rs"));
        assert_eq!((here.matches("HidD_SetFeature(").count(), here.matches("WriteFile(").count()), (1, 1));
        for banned in ["SetOutputReport", "SetWindowsHook", "SendInput", "DeviceIoControl", "WriteProcessMemory"] {
            assert!(!here.contains(banned) && others.iter().all(|t| !code(t).contains(banned)), "{banned}");
        }
    }
}
