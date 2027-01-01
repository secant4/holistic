//! The list of devices. The software layer stores targets and switches profiles; it always works and never touches a device.
//! The HID layer (feature `hid`, plus a runtime opt-in) only lists what is connected. Talking to a device is `engine`'s part.
use crate::error::Result;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(feature = "hid"), allow(dead_code))]
pub enum Support {
    SoftwareManaged,
    /// The ones below are those of the engine's table.
    Verified,
    Partial,
    ReadOnly,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    pub support: Support,
    /// None for the software layer.
    pub usb: Option<Usb>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Usb {
    pub vid: u16,
    pub pid: u16,
    /// Empty when the device does not report one.
    pub manufacturer: String,
}

pub trait PeripheralProvider {
    fn devices(&self) -> Result<Vec<Device>>;
}

pub struct SoftwareProvider;

impl PeripheralProvider for SoftwareProvider {
    fn devices(&self) -> Result<Vec<Device>> {
        Ok(vec![Device {
            id: "software".into(),
            name: "Software profiles".into(),
            kind: "virtual",
            support: Support::SoftwareManaged,
            usb: None,
        }])
    }
}

#[cfg(feature = "hid")]
pub struct HidProvider;

#[cfg(feature = "hid")]
impl PeripheralProvider for HidProvider {
    fn devices(&self) -> Result<Vec<Device>> {
        let api = hidapi::HidApi::new().map_err(|e| crate::error::AppError::msg(e.to_string()))?;
        let found = api.device_list().map(|d| Interface {
            vid: d.vendor_id(),
            pid: d.product_id(),
            manufacturer: d.manufacturer_string().unwrap_or("").trim().to_string(),
            name: d.product_string().unwrap_or("").trim().to_string(),
            usage_page: d.usage_page(),
            usage: d.usage(),
        });
        Ok(group(found))
    }
}

#[cfg(any(feature = "hid", test))]
struct Interface {
    vid: u16,
    pid: u16,
    manufacturer: String,
    name: String,
    usage_page: u16,
    usage: u16,
}

/// One physical device exposes many HID interfaces; fold them and keep mice and keyboards.
#[cfg(any(feature = "hid", test))]
fn group(list: impl Iterator<Item = Interface>) -> Vec<Device> {
    #[derive(Default)]
    struct Seen {
        manufacturer: String,
        name: String,
        mouse: bool,
        keyboard: bool,
    }
    let mut map = std::collections::BTreeMap::<(u16, u16), Seen>::new();
    for i in list {
        let s = map.entry((i.vid, i.pid)).or_default();
        if s.manufacturer.is_empty() {
            s.manufacturer = i.manufacturer;
        }
        if s.name.is_empty() {
            s.name = i.name;
        }
        s.mouse |= (i.usage_page, i.usage) == (1, 2);
        s.keyboard |= (i.usage_page, i.usage) == (1, 6);
    }
    map.into_iter()
        .filter(|(_, s)| s.mouse || s.keyboard)
        .map(|((vid, pid), s)| Device {
            id: format!("{vid:04x}:{pid:04x}"),
            name: if s.name.is_empty() { format!("HID device {vid:04X}:{pid:04X}") } else { s.name },
            // Gaming mice also expose a keyboard interface, and the reverse.
            kind: match (s.mouse, s.keyboard) {
                (true, true) => "combo",
                (true, false) => "mouse",
                _ => "keyboard",
            },
            support: support(&format!("{vid:04X}:{pid:04X}")),
            usb: Some(Usb { vid, pid, manufacturer: s.manufacturer }),
        })
        .collect()
}

#[cfg(feature = "hid")]
fn support(model: &str) -> Support {
    use super::engine;
    match engine::look_up(model).map(|e| e.support()) {
        Some(engine::Support::Verified) => Support::Verified,
        Some(engine::Support::Partial) => Support::Partial,
        Some(engine::Support::ReadOnly) => Support::ReadOnly,
        Some(engine::Support::Unsupported) | None => Support::Unsupported,
    }
}
#[cfg(all(test, not(feature = "hid")))]
fn support(_: &str) -> Support {
    Support::Unsupported
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interfaces_fold_into_devices() {
        let i = |vid, manufacturer: &str, name: &str, usage_page, usage| Interface {
            vid,
            pid: 1,
            manufacturer: manufacturer.into(),
            name: name.into(),
            usage_page,
            usage,
        };
        let list = [i(1, "", "", 1, 2), i(1, "Maker", "Mouse", 0xFF00, 1), i(2, "", "Keys", 1, 6), i(3, "", "Headset", 12, 1)];
        let d = group(list.into_iter());
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].name.as_str(), d[0].kind, d[0].support), ("Mouse", "mouse", Support::Unsupported));
        assert_eq!(d[0].usb, Some(Usb { vid: 1, pid: 1, manufacturer: "Maker".into() }));
        assert_eq!((d[1].kind, d[1].support), ("keyboard", Support::Unsupported));
    }
}
