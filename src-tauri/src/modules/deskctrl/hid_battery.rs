//! The optional second look for a battery level, off until the user switches it on. It reads the description Windows
//! already holds of a device, and asks the device itself only if that lists a battery in a readable report of the USB
//! standard. Rules, all of them on purpose:
//! - Handles are opened without read or write access, so input cannot be seen and nothing can be written through them.
//! - Keyboard and mouse input collections are never opened. SDL's copy of hidapi notes keyboards that stopped responding
//!   after that.
//! - Only `HidD_GetFeature` is used. `HidD_GetInputReport` hangs some devices, as Microsoft's "Obtaining HID Reports" warns.
//! - No maker's own protocol: those need a command written to the device first.
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{CM_Get_Device_Interface_ListW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS},
            HumanInterfaceDevice::{
                HidD_FreePreparsedData, HidD_GetFeature, HidD_GetPreparsedData, HidP_Feature, HidP_GetCaps, HidP_GetSpecificButtonCaps,
                HidP_GetSpecificValueCaps, HidP_GetUsageValue, HidP_GetUsages, GUID_DEVINTERFACE_HID, HIDP_BUTTON_CAPS, HIDP_CAPS,
                HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, PHIDP_PREPARSED_DATA,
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
    /// It lists one but did not answer, for example because it is asleep.
    Silent,
    Level { percent: u8, charging: Option<bool> },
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

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
struct Description(PHIDP_PREPARSED_DATA);
impl Drop for Description {
    fn drop(&mut self) {
        unsafe { HidD_FreePreparsedData(self.0) };
    }
}

fn interface_path(node: &str) -> Option<Vec<u16>> {
    let mut buf = [0u16; 1024];
    let r = unsafe { CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_HID, &HSTRING::from(node), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    let end = buf.iter().position(|c| *c == 0)?;
    (r == CR_SUCCESS && end > 0).then(|| buf[..=end].to_vec())
}

fn ask_one(node: &str) -> Option<Answer> {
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
        if HidP_GetCaps(about.0, &mut caps) != HIDP_STATUS_SUCCESS || caps.FeatureReportByteLength == 0 {
            return None;
        }
        // Up to here nothing was sent to the device.
        let (usage, value, is_percent) = LEVELS.iter().find_map(|&(page, usage, is_percent)| {
            let (mut value, mut n) = (HIDP_VALUE_CAPS::default(), 1);
            let r = HidP_GetSpecificValueCaps(HidP_Feature, Some(page), None, Some(usage), &mut value, &mut n, about.0);
            (r == HIDP_STATUS_SUCCESS && n > 0).then_some((usage, value, is_percent))
        })?;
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
pub fn ask(nodes: &[String]) -> Answer {
    let mut best = Answer::Absent;
    for node in nodes {
        match ask_one(node) {
            Some(a @ Answer::Level { .. }) => return a,
            Some(Answer::Silent) => best = Answer::Silent,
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
        assert_eq!(ask(&["HID\\VID_0000&PID_0000\\NOPE".into()]), Answer::Absent);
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
