//! Battery levels in two steps. First what Windows itself knows, the same figure as in Settings > Bluetooth & devices: it
//! comes from the device database, so no device is opened and nothing is sent to one. Only for devices without a level
//! there, and only if the user switched it on, comes the read-only check in `hid_battery`. Wireless receivers with a maker's
//! own protocol answer neither; asking them would mean writing to the device, which DeskCtrl does not do.
use serde::Serialize;
use std::collections::BTreeMap;
use windows::{
    core::{GUID, HSTRING, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_PRESENT,
                CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
            },
            Properties::DEVPROPTYPE,
        },
        Foundation::DEVPROPKEY,
    },
};

const fn key(fmtid: u128, pid: u32) -> DEVPROPKEY {
    DEVPROPKEY { fmtid: GUID::from_u128(fmtid), pid }
}
const CLASS: DEVPROPKEY = key(0xa45c254e_df1c_4efd_8020_67d146a850e0, 9);
const FRIENDLY_NAME: DEVPROPKEY = key(0xa45c254e_df1c_4efd_8020_67d146a850e0, 14);
const PRODUCT: DEVPROPKEY = key(0x540b947e_8b40_45bc_a8a2_6a0b894cbda2, 4);
const CONTAINER: DEVPROPKEY = key(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c, 2);
const BATTERY: DEVPROPKEY = key(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5, 2);
const CONNECTED: DEVPROPKEY = key(0x83da6326_97a6_4088_9453_a1923f573b29, 15);

/// One entry of the device database. A mouse has several that share a container.
#[derive(Debug, Clone, Default)]
struct Node {
    id: String,
    container: String,
    class: String,
    name: String,
    battery: Option<u8>,
    connected: Option<bool>,
}

/// What came of asking the device itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(feature = "hid"), allow(dead_code))]
pub enum Check {
    /// Not asked: switched off, or Windows already had the level.
    Skipped,
    /// The device lists no battery in the USB standard's terms.
    Absent,
    /// It lists one but did not answer.
    Silent,
    Read,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    pub name: String,
    /// USB vendor and product such as `1532:00C1`, or empty.
    pub model: String,
    /// `mouse` or `keyboard`.
    pub kind: &'static str,
    /// `bluetooth` or `usb`, which includes wireless receivers.
    pub connection: &'static str,
    /// None = neither step found one.
    pub percent: Option<u8>,
    /// None = not reported. Windows has a level for Bluetooth devices but no charging state.
    pub charging: Option<bool>,
    pub check: Check,
}

struct Found {
    battery: Battery,
    /// Entries the second step may look at: everything but keyboard and mouse input.
    #[cfg_attr(not(feature = "hid"), allow(dead_code))]
    ask: Vec<String>,
}

/// `USB\VID_1532&PID_00C1\…` → `1532:00C1`.
fn model(id: &str) -> Option<String> {
    let part = |tag: &str| id.split(tag).nth(1)?.get(..4).filter(|v| v.chars().all(|c| c.is_ascii_hexdigit()));
    Some(format!("{}:{}", part("VID_")?, part("PID_")?).to_uppercase())
}

/// Mice and keyboards, one entry per device.
fn peripherals(nodes: &[Node]) -> Vec<Found> {
    let mut groups = BTreeMap::<&str, Vec<&Node>>::new();
    for n in nodes.iter().filter(|n| !n.container.is_empty()) {
        groups.entry(&n.container).or_default().push(n);
    }
    groups
        .into_values()
        .filter_map(|mut g| {
            g.sort_by(|a, b| a.id.cmp(&b.id));
            // Gaming mice also act as keyboards and the reverse. The first interface is what the device really is.
            let kind = g.iter().find_map(|n| match n.class.as_str() {
                "Mouse" => Some("mouse"),
                "Keyboard" => Some("keyboard"),
                _ => None,
            })?;
            let bluetooth = g.iter().any(|n| n.id.starts_with("BTH"));
            if bluetooth && g.iter().any(|n| n.connected == Some(false)) {
                return None;
            }
            // The device itself has the best name: its entry carries no interface number.
            let name = g.iter().filter(|n| !n.name.is_empty() && !n.id.starts_with("HID")).min_by_key(|n| n.id.contains("&MI_"));
            let battery = Battery {
                name: name.map_or_else(|| if kind == "mouse" { "Mouse" } else { "Keyboard" }.to_string(), |n| n.name.clone()),
                model: g.iter().find_map(|n| model(&n.id)).unwrap_or_default(),
                kind,
                connection: if bluetooth { "bluetooth" } else { "usb" },
                percent: g.iter().find_map(|n| n.battery).map(|p| p.min(100)),
                charging: None,
                check: Check::Skipped,
            };
            let ask = g.iter().filter(|n| n.id.starts_with("HID") && n.class == "HIDClass").map(|n| n.id.clone()).collect();
            Some(Found { battery, ask })
        })
        .collect()
}

fn property(node: u32, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let mut buf = [0u8; 1024];
    let (mut size, mut kind) = (buf.len() as u32, DEVPROPTYPE::default());
    let r = unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(buf.as_mut_ptr()), &mut size, 0) };
    (r == CR_SUCCESS).then(|| buf[..(size as usize).min(buf.len())].to_vec())
}

fn string(bytes: Vec<u8>) -> String {
    let wide: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&wide).trim().to_string()
}

fn nodes() -> Vec<Node> {
    let flags = CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0;
    let mut ids: Vec<u16>;
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut len, PCWSTR::null(), flags) != CR_SUCCESS {
            return vec![];
        }
        // Devices can arrive between the two calls.
        ids = vec![0; len as usize + 4096];
        if CM_Get_Device_ID_ListW(PCWSTR::null(), &mut ids, flags) != CR_SUCCESS {
            return vec![];
        }
    }
    String::from_utf16_lossy(&ids)
        .split('\0')
        .filter(|id| ["HID\\", "USB\\", "BTH"].iter().any(|p| id.starts_with(p)))
        .filter_map(|id| {
            let mut node = 0;
            if unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
                return None;
            }
            let text = |k| property(node, k).map(string).unwrap_or_default();
            let product = text(&PRODUCT);
            Some(Node {
                id: id.into(),
                container: property(node, &CONTAINER).map(|b| format!("{b:02x?}")).unwrap_or_default(),
                class: text(&CLASS),
                name: if product.is_empty() { text(&FRIENDLY_NAME) } else { product },
                battery: property(node, &BATTERY).and_then(|b| b.first().copied()),
                connected: property(node, &CONNECTED).and_then(|b| b.first().map(|v| *v != 0)),
            })
        })
        .collect()
}

#[cfg(feature = "hid")]
fn ask(f: &mut Found) {
    use super::hid_battery::{ask, Answer};
    f.battery.check = match ask(&f.ask) {
        Answer::Absent => Check::Absent,
        Answer::Silent => Check::Silent,
        Answer::Level { percent, charging } => {
            (f.battery.percent, f.battery.charging) = (Some(percent), charging);
            Check::Read
        }
    };
}
#[cfg(not(feature = "hid"))]
fn ask(_: &mut Found) {}

/// Those with a level first. Without `ask_devices` this takes a few milliseconds. Nothing calls it on a timer.
pub fn read(ask_devices: bool) -> Vec<Battery> {
    let mut found = peripherals(&nodes());
    if ask_devices {
        found.iter_mut().filter(|f| f.battery.percent.is_none()).for_each(ask);
    }
    let mut out: Vec<Battery> = found.into_iter().map(|f| f.battery).collect();
    out.sort_by_key(|b| b.percent.is_none());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, container: &str, class: &str, name: &str) -> Node {
        Node { id: id.into(), container: container.into(), class: class.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn interfaces_of_one_device_become_one_entry() {
        let list = [
            node(r"HID\VID_1532&PID_00C1&MI_00\8", "a", "Mouse", "HID-compliant mouse"),
            node(r"HID\VID_1532&PID_00C1&MI_01&COL01\8", "a", "Keyboard", ""),
            node(r"HID\VID_1532&PID_00C1&MI_01&COL05\8", "a", "HIDClass", ""),
            node(r"USB\VID_1532&PID_00C1&MI_00\7", "a", "HIDClass", "Interface"),
            node(r"USB\VID_1532&PID_00C1\0", "a", "USB", "Viper V3 Pro"),
            node(r"HID\VID_38A6&PID_2729&MI_00\8", "b", "Keyboard", ""),
            node(r"HID\VID_38A6&PID_2729&MI_01&COL04\8", "b", "Mouse", ""),
            node(r"USB\VID_0001\1", "c", "MEDIA", "Headset"),
        ];
        let p = peripherals(&list);
        assert_eq!(p.len(), 2);
        let (mouse, keyboard) = (&p[0].battery, &p[1].battery);
        assert_eq!((mouse.name.as_str(), mouse.kind, mouse.connection, mouse.percent), ("Viper V3 Pro", "mouse", "usb", None));
        assert_eq!((mouse.model.as_str(), mouse.check), ("1532:00C1", Check::Skipped));
        assert_eq!((keyboard.name.as_str(), keyboard.kind, keyboard.model.as_str()), ("Keyboard", "keyboard", "38A6:2729"));
        // The second step must never get to see what is typed or clicked.
        assert_eq!(p[0].ask, [r"HID\VID_1532&PID_00C1&MI_01&COL05\8"]);
        assert!(p[1].ask.is_empty());
    }

    #[test]
    fn models_are_read_from_usb_ids_only() {
        assert_eq!(model(r"USB\VID_1532&PID_00c1\6&1").as_deref(), Some("1532:00C1"));
        assert_eq!(model(r"BTHENUM\{1124}_VID&0002054C_PID&0CE6\7"), None);
        assert_eq!(model(r"HID\VID_15"), None);
    }

    #[test]
    fn a_level_from_windows_is_used_and_switched_off_devices_do_not_show() {
        let mut level = node(r"BTHLE\DEV_1\1", "k", "Bluetooth", "MX Keys");
        (level.battery, level.connected) = (Some(140), Some(true));
        let mut off = node(r"BTHLE\DEV_2\1", "m", "Bluetooth", "Old mouse");
        (off.battery, off.connected) = (Some(50), Some(false));
        let list = [
            node(r"HID\VID_1&MI_00\1", "a", "Keyboard", ""),
            level,
            node(r"HID\{00001812}&COL01\1", "k", "Keyboard", ""),
            off,
            node(r"HID\{00001812}&COL01\2", "m", "Mouse", ""),
        ];
        let p = peripherals(&list);
        assert_eq!(p.len(), 2);
        let keys = &p.iter().find(|f| f.battery.name == "MX Keys").unwrap().battery;
        assert_eq!((keys.percent, keys.connection, keys.charging), (Some(100), "bluetooth", None));
        assert_eq!(p.iter().filter(|f| f.battery.percent.is_none()).count(), 1);
    }

    /// Lists what this PC has, first from the device database only, then with the read-only check.
    #[test]
    #[ignore]
    fn real_devices() {
        for ask in [false, true] {
            let t = std::time::Instant::now();
            let list = read(ask);
            println!("asking devices: {ask}, {:?}\n{list:#?}", t.elapsed());
            assert!(!list.is_empty());
        }
    }
}
