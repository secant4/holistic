//! The optional second look for a battery level, off until the user switches it on. It reads the description Windows
//! already holds of a device, and asks the device itself only if that lists a battery in a readable report of the USB
//! standard. Of an AULA F75 HE it also reads the maker's own report once, to say why there is no level. Rules, all of them on
//! purpose:
//! - Handles are opened without read or write access, so input cannot be seen and nothing can be written through them.
//! - Keyboard input collections are never opened: SDL's copy of hidapi notes keyboards that stopped responding after that.
//!   Of mice, only the engine opens one, for the Razer models.
//! - Only `HidD_GetFeature` is used. `HidD_GetInputReport` hangs some devices, as Microsoft's "Obtaining HID Reports" warns.
//! - Nothing is sent. Makers' own protocols need a command first; those Holistic knows are in `engine`. Without one,
//!   an AULA F75 HE hands out an empty report.
use serde::Serialize;
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{CM_Get_Device_Interface_ListW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS},
            HumanInterfaceDevice::{
                HidD_FreePreparsedData, HidD_GetFeature, HidD_GetPreparsedData, HidP_Feature, HidP_GetCaps, HidP_GetSpecificButtonCaps,
                HidP_GetSpecificValueCaps, HidP_GetUsageValue, HidP_GetUsages, HidP_GetValueCaps, GUID_DEVINTERFACE_HID, HIDP_BUTTON_CAPS,
                HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA,
            },
        },
        Foundation::{CloseHandle, HANDLE},
        Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The device lists no battery that can be asked for.
    Absent,
    /// It lists one but did not answer.
    Silent,
    /// It has no battery in the standard's terms, only a report in its maker's own format.
    Locked(Private),
    Level { percent: u8, charging: Option<bool> },
}

/// What came of reading the maker's own report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Private {
    pub bytes: u16,
    pub answer: PrivateAnswer,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrivateAnswer {
    Refused,
    /// Only zeros: it waits for a command.
    Empty,
    /// Something in a format nobody has published.
    Unknown,
}

impl std::fmt::Display for Private {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let n = self.bytes;
        match self.answer {
            PrivateAnswer::Refused => write!(f, "Vendor-locked report: it has one of {n} bytes, but refuses to be read."),
            PrivateAnswer::Empty => write!(f, "Vendor-locked report: its {n} bytes stay empty until the maker's software sends a command."),
            PrivateAnswer::Unknown => write!(f, "Vendor-locked report: its {n} bytes are in the maker's own format."),
        }
    }
}

/// The keyboard whose own report may be read, by USB vendor and product. Any other is left alone.
pub const AULA_F75_HE: &str = "38A6:2729";
/// From here on, usage pages belong to the makers.
const VENDOR_PAGES: u16 = 0xff00;

/// `report` starts with its number, which says nothing about the content.
fn private_answer(answered: bool, report: &[u8]) -> PrivateAnswer {
    match report.get(1..) {
        _ if !answered => PrivateAnswer::Refused,
        Some(content) if content.iter().any(|b| *b != 0) => PrivateAnswer::Unknown,
        _ => PrivateAnswer::Empty,
    }
}

const BATTERY_SYSTEM: u16 = 0x85;
const CHARGING: u16 = 0x44;
/// Usage page, usage, and whether the value already is a percentage.
const LEVELS: [(u16, u16, bool); 3] = [
    (BATTERY_SYSTEM, 0x65, true), // absolute state of charge
    (BATTERY_SYSTEM, 0x64, true), // relative state of charge
    (0x06, 0x20, false),          // battery strength, on a scale of the device's own
];

fn to_percent(value: u32, min: i32, max: i32, is_percent: bool) -> Option<u8> {
    let (v, min, max) = (value as i64, min as i64, max as i64);
    if is_percent {
        return (v <= 100).then_some(v as u8);
    }
    (max > min && (min..=max).contains(&v)).then(|| ((v - min) * 100 / (max - min)) as u8)
}

pub struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
pub struct Description(PHIDP_PREPARSED_DATA);
impl Drop for Description {
    fn drop(&mut self) {
        unsafe { HidD_FreePreparsedData(self.0) };
    }
}

pub fn interface_path(node: &str) -> Option<Vec<u16>> {
    let mut buf = [0u16; 1024];
    let r = unsafe { CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_HID, &HSTRING::from(node), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    let end = buf.iter().position(|c| *c == 0)?;
    (r == CR_SUCCESS && end > 0).then(|| buf[..=end].to_vec())
}

/// Opens a collection and gets the description Windows holds of it. Nothing is sent to the device.
pub fn open(node: &str) -> Option<(Handle, Description, HIDP_CAPS)> {
    let path = interface_path(node)?;
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        // Access 0: neither read nor write.
        let device = Handle(CreateFileW(PCWSTR(path.as_ptr()), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?);
        let mut data = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(device.0, &mut data) {
            return None;
        }
        let about = Description(data);
        let mut caps = HIDP_CAPS::default();
        (HidP_GetCaps(about.0, &mut caps) == HIDP_STATUS_SUCCESS).then_some((device, about, caps))
    }
}

/// The value, its usage and whether it is a percentage, if the description lists a battery that can be read.
unsafe fn standard_battery(about: &Description) -> Option<(u16, HIDP_VALUE_CAPS, bool)> {
    LEVELS.iter().find_map(|&(page, usage, is_percent)| {
        let (mut value, mut n) = (HIDP_VALUE_CAPS::default(), 1);
        let r = HidP_GetSpecificValueCaps(HidP_Feature, Some(page), None, Some(usage), &mut value, &mut n, about.0);
        (r == HIDP_STATUS_SUCCESS && n > 0).then_some((usage, value, is_percent))
    })
}

/// Reads the first report in the maker's own format, once. Also returns its content.
unsafe fn read_private(device: &Handle, about: &Description, caps: &HIDP_CAPS) -> Option<(Private, Vec<u8>)> {
    let mut count = caps.NumberFeatureValueCaps;
    let mut values = vec![HIDP_VALUE_CAPS::default(); count as usize];
    if count == 0 || HidP_GetValueCaps(HidP_Feature, values.as_mut_ptr(), &mut count, about.0) != HIDP_STATUS_SUCCESS {
        return None;
    }
    let value = values.iter().take(count as usize).find(|v| v.UsagePage >= VENDOR_PAGES)?;
    let mut report = vec![0u8; caps.FeatureReportByteLength as usize];
    report[0] = value.ReportID;
    let answered = HidD_GetFeature(device.0, report.as_mut_ptr() as _, report.len() as u32);
    Some((Private { bytes: caps.FeatureReportByteLength - 1, answer: private_answer(answered, &report) }, report.split_off(1)))
}

/// What a collection says about itself, for people who want to find out where its battery level is.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sizes {
    input: u16,
    output: u16,
    feature: u16,
    /// Lists a battery in the USB standard's terms.
    battery: bool,
    private: Option<Private>,
    /// The maker's own report in hex, unless it is empty.
    content: String,
}

pub fn describe(node: &str) -> Option<Sizes> {
    let (device, about, caps) = open(node)?;
    let (input, output, feature) = (caps.InputReportByteLength, caps.OutputReportByteLength, caps.FeatureReportByteLength);
    let battery = unsafe { standard_battery(&about) }.is_some();
    let own = if battery || feature == 0 { None } else { unsafe { read_private(&device, &about, &caps) } };
    let content = match &own {
        Some((p, bytes)) if p.answer == PrivateAnswer::Unknown => bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    };
    Some(Sizes { input, output, feature, battery, private: own.map(|(p, _)| p), content })
}

fn ask_one(node: &str, known: bool) -> Option<Answer> {
    let (device, about, caps) = open(node)?;
    if caps.FeatureReportByteLength == 0 {
        return None;
    }
    unsafe {
        let Some((usage, value, is_percent)) = standard_battery(&about) else {
            return if known { read_private(&device, &about, &caps).map(|(p, _)| Answer::Locked(p)) } else { None };
        };
        let mut report = vec![0u8; caps.FeatureReportByteLength as usize];
        report[0] = value.ReportID;
        if !HidD_GetFeature(device.0, report.as_mut_ptr() as _, report.len() as u32) {
            return Some(Answer::Silent);
        }
        let mut raw = 0;
        if HidP_GetUsageValue(HidP_Feature, value.UsagePage, None, usage, &mut raw, about.0, &report) != HIDP_STATUS_SUCCESS {
            return Some(Answer::Silent);
        }
        let Some(percent) = to_percent(raw, value.LogicalMin, value.LogicalMax, is_percent) else { return Some(Answer::Silent) };

        let (mut flag, mut n) = (HIDP_BUTTON_CAPS::default(), 1);
        let has_flag = HidP_GetSpecificButtonCaps(HidP_Feature, Some(BATTERY_SYSTEM), None, Some(CHARGING), &mut flag, &mut n, about.0);
        let charging = (has_flag == HIDP_STATUS_SUCCESS && n > 0 && flag.ReportID == value.ReportID).then(|| {
            let (mut on, mut count) = ([0u16; 32], 32);
            HidP_GetUsages(HidP_Feature, BATTERY_SYSTEM, None, on.as_mut_ptr(), &mut count, about.0, &mut report) == HIDP_STATUS_SUCCESS
                && on[..count as usize].contains(&CHARGING)
        });
        Some(Answer::Level { percent, charging })
    }
}

/// `nodes` must not contain keyboard or mouse input collections; [`super::battery`] leaves those out.
pub fn ask(model: &str, nodes: &[String]) -> Answer {
    let known = model == AULA_F75_HE;
    let mut best = Answer::Absent;
    for node in nodes {
        match (ask_one(node, known), best) {
            (Some(a @ Answer::Level { .. }), _) => return a,
            // A battery that sleeps explains more than a report nobody can read.
            (Some(Answer::Silent), _) => best = Answer::Silent,
            (Some(a @ Answer::Locked(_)), Answer::Absent) => best = a,
            _ => {}
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_become_percent() {
        assert_eq!(to_percent(73, 0, 255, true), Some(73));
        assert_eq!(to_percent(130, 0, 255, true), None, "not a charge level");
        assert_eq!(to_percent(5, 0, 10, false), Some(50));
        assert_eq!(to_percent(255, 0, 255, false), Some(100));
        assert_eq!(to_percent(3, 4, 10, false), None);
        assert_eq!(to_percent(1, 0, 0, false), None, "a device without a scale");
    }

    #[test]
    fn a_device_that_is_gone_is_no_error() {
        let gone = ["HID\\VID_0000&PID_0000\\NOPE".to_string()];
        for model in ["0000:0000", AULA_F75_HE] {
            assert_eq!(ask(model, &gone), Answer::Absent);
        }
        assert_eq!((describe(&gone[0]), interface_path(&gone[0])), (None, None));
    }

    #[test]
    fn a_private_report_is_described_and_never_taken_for_a_level() {
        assert_eq!(private_answer(false, &[0, 64]), PrivateAnswer::Refused);
        assert_eq!(private_answer(true, &[5, 0, 0, 0]), PrivateAnswer::Empty, "the first byte is the number of the report");
        assert_eq!(private_answer(true, &[0, 0, 64, 0]), PrivateAnswer::Unknown);
    }

    /// The promise in the module text, checked against the code itself.
    #[test]
    fn nothing_here_can_write_or_poll_input() {
        let code = include_str!("hid_battery.rs").split("#[cfg(test)]").next().unwrap();
        let calls: String = code.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
        for banned in ["SetFeature", "SetOutputReport", "WriteFile", "ReadFile", "GetInputReport", "GENERIC_", "SetWindowsHook", "DeviceIoControl"] {
            assert!(!calls.contains(banned), "{banned}");
        }
    }
}
