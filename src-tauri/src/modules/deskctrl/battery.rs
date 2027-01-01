//! Battery levels in two steps. First what Windows itself knows, the same figure as in Settings > Bluetooth & devices: it
//! comes from the device database, so no device is opened and nothing is sent to one. Only for devices without a level
//! there, and only if the user switched it on, comes the device itself: `engine` for the devices of its table, and for any
//! other `hid_battery`, which reads what the USB standard offers.
//! For Bluetooth LE that figure is the one Windows reads from the device's GATT Battery Service (0x180F), so there is no
//! connection of our own.
use serde::{Deserialize, Serialize};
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
#[cfg(feature = "hid")]
const HARDWARE_IDS: DEVPROPKEY = key(0xa45c254e_df1c_4efd_8020_67d146a850e0, 3);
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
    /// Its receiver answered, the device did not.
    Asleep,
    /// Another program holds it.
    InUse,
    /// It only has a report in its maker's own format.
    Locked,
    Read,
}

/// A level from an earlier look.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Last {
    pub percent: u8,
    pub ms: i64,
}
/// The last level of each device that ever had one.
pub type Memory = BTreeMap<String, Last>;
/// After this, a level says nothing anymore.
const FORGET_MS: i64 = 30 * 24 * 3_600_000;

/// Notes the levels there are and fills in the last one where there is none now.
pub fn remember(memory: &mut Memory, devices: &mut [Battery], now: i64) {
    memory.retain(|_, l| now - l.ms < FORGET_MS);
    for d in devices {
        let key = format!("{} {}", d.kind, if d.model.is_empty() { &d.name } else { &d.model });
        match d.percent {
            Some(percent) => drop(memory.insert(key, Last { percent, ms: now })),
            None => d.last = memory.get(&key).copied(),
        }
    }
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
    /// More on `check`, or empty.
    pub detail: String,
    /// What the table says about the device. Empty = nothing.
    pub link: String,
    pub note: String,
    pub support: Support,
    /// DeskCtrl can ask it. Without this, only the USB standard's own report is tried.
    pub talks: bool,
    /// DeskCtrl offers to list its parts.
    pub probe: bool,
    /// What it is set to, if it was asked and answered.
    pub setup: Option<Setup>,
    /// Its maker's program on this PC.
    pub app: Option<super::companion::App>,
    /// Set by [`remember`], and only without a level of today.
    pub last: Option<Last>,
}

#[cfg(feature = "hid")]
pub use super::engine::{Setup, Support};
/// Without the engine no device has any of this.
#[cfg(not(feature = "hid"))]
pub type Setup = ();
#[cfg(not(feature = "hid"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Support {
    Unsupported,
}

pub struct Found {
    pub battery: Battery,
    #[cfg(feature = "hid")]
    entry: Option<super::engine::Entry>,
    /// Entries the second step may look at: everything but keyboard and mouse input.
    #[cfg_attr(not(feature = "hid"), allow(dead_code))]
    ask: Vec<String>,
    /// Mouse input, which carries the report of the Razer models. Empty for every device that is not in the table.
    #[cfg(feature = "hid")]
    mice: Vec<String>,
}

/// `USB\VID_1532&PID_00C1\…` → `1532:00C1`.
pub fn model(id: &str) -> Option<String> {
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
            let model = g.iter().find_map(|n| model(&n.id)).unwrap_or_default();
            #[cfg_attr(not(feature = "hid"), allow(unused_mut))]
            let mut battery = Battery {
                name: name.map_or_else(|| if kind == "mouse" { "Mouse" } else { "Keyboard" }.to_string(), |n| n.name.clone()),
                kind,
                connection: if bluetooth { "bluetooth" } else { "usb" },
                percent: g.iter().find_map(|n| n.battery).map(|p| p.min(100)),
                charging: None,
                check: Check::Skipped,
                detail: String::new(),
                link: String::new(),
                note: String::new(),
                support: Support::Unsupported,
                talks: false,
                probe: false,
                setup: None,
                app: None,
                last: None,
                model,
            };
            #[cfg(feature = "hid")]
            let entry = super::engine::look_up(&battery.model).filter(|_| !bluetooth);
            #[cfg(feature = "hid")]
            if let Some(e) = &entry {
                if !e.name.is_empty() {
                    battery.name = e.name.clone();
                }
                (battery.link, battery.note, battery.support, battery.talks, battery.probe) = (e.link.clone(), e.note(), e.support(), e.talks(), e.probe);
            }
            let entries = |class: &str| g.iter().filter(|n| n.id.starts_with("HID") && n.class == class).map(|n| n.id.clone()).collect();
            Some(Found {
                ask: entries("HIDClass"),
                #[cfg(feature = "hid")]
                mice: if battery.talks { entries("Mouse") } else { vec![] },
                #[cfg(feature = "hid")]
                entry,
                battery,
            })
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
impl Found {
    /// Asks the device itself.
    pub fn ask(&mut self) {
        use super::{engine, engine::Fail, hid_battery, hid_battery::Answer};
        let b = &mut self.battery;
        if let Some(entry) = self.entry.as_ref().filter(|e| e.talks()) {
            let (level, setup) = engine::read(entry, &self.ask, &self.mice);
            b.setup = setup;
            b.check = match level {
                Ok(l) => {
                    (b.percent, b.charging) = (Some(l.percent), l.charging);
                    Check::Read
                }
                Err(Fail::Asleep) => Check::Asleep,
                Err(Fail::InUse) => Check::InUse,
                Err(Fail::Refused) => Check::Silent,
                Err(Fail::NoLevel(why)) => {
                    b.detail = why;
                    Check::Absent
                }
                Err(_) => Check::Absent,
            };
            if b.check != Check::Absent || !b.detail.is_empty() {
                return;
            }
        }
        b.check = match hid_battery::ask(&b.model, &self.ask) {
            Answer::Absent => Check::Absent,
            Answer::Silent => Check::Silent,
            Answer::Locked(report) => {
                b.detail = report.to_string();
                Check::Locked
            }
            Answer::Level { percent, charging } => {
                (b.percent, b.charging) = (Some(percent), charging);
                Check::Read
            }
        };
    }

    /// Applies what the user confirmed and returns what the device says afterwards.
    pub fn apply(&self, changes: &[super::engine::Change]) -> std::result::Result<Setup, super::engine::Fail> {
        let entry = self.entry.as_ref().ok_or(super::engine::Fail::Absent)?;
        super::engine::apply(entry, &self.ask, &self.mice, changes)
    }
}

/// One part of a device, as it describes itself.
#[cfg(feature = "hid")]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// Interface and collection, such as `MI_01 COL04`.
    name: String,
    usage_page: u16,
    usage: u16,
    /// None = keyboard or mouse input, which is not opened.
    sizes: Option<super::hid_battery::Sizes>,
}

/// `HID_DEVICE_UP:FF67_U:0061` → page and usage. Windows notes them for every collection, so nothing has to be opened.
#[cfg(feature = "hid")]
fn usage(hardware_ids: &str) -> Option<(u16, u16)> {
    let (page, rest) = hardware_ids.split("HID_DEVICE_UP:").nth(1)?.split_once("_U:")?;
    Some((u16::from_str_radix(page, 16).ok()?, u16::from_str_radix(rest.get(..4)?, 16).ok()?))
}

/// `HID\VID_38A6&PID_2729&MI_01&COL04\8&1` → `MI_01 COL04`.
#[cfg(feature = "hid")]
fn part_name(id: &str) -> String {
    let middle = id.split('\\').nth(1).unwrap_or_default().to_uppercase();
    let parts: Vec<&str> = middle.split('&').filter(|p| p.starts_with("MI_") || p.starts_with("COL")).collect();
    if parts.is_empty() { "Whole device".into() } else { parts.join(" ") }
}

/// What the parts of an AULA F75 HE say about themselves, and its own report. Nothing is sent to it.
#[cfg(feature = "hid")]
pub fn describe_aula() -> Vec<Part> {
    let parts = nodes().into_iter().filter(|n| n.id.starts_with("HID") && model(&n.id).as_deref() == Some(super::hid_battery::AULA_F75_HE));
    let mut out: Vec<Part> = parts
        .filter_map(|n| {
            let mut node = 0;
            if unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(&n.id), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
                return None;
            }
            let ids: Vec<u16> = property(node, &HARDWARE_IDS)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            let (usage_page, usage) = usage(&String::from_utf16_lossy(&ids))?;
            let sizes = (n.class == "HIDClass").then(|| super::hid_battery::describe(&n.id)).flatten();
            Some(Part { name: part_name(&n.id), usage_page, usage, sizes })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Mice and keyboards with the levels Windows knows. Takes a few milliseconds and contacts no device.
pub fn find() -> Vec<Found> {
    peripherals(&nodes())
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
        assert_eq!((mouse.name.as_str(), mouse.kind, mouse.connection, mouse.percent), (if cfg!(feature = "hid") { "Razer Viper V3 Pro" } else { "Viper V3 Pro" }, "mouse", "usb", None));
        assert_eq!((mouse.model.as_str(), mouse.check), ("1532:00C1", Check::Skipped));
        assert_eq!((keyboard.name.as_str(), keyboard.kind, keyboard.model.as_str()), (if cfg!(feature = "hid") { "AULA F75 HE" } else { "Keyboard" }, "keyboard", "38A6:2729"));
        // The second step must never get to see what is typed or clicked.
        assert_eq!(p[0].ask, [r"HID\VID_1532&PID_00C1&MI_01&COL05\8"]);
        assert!(p[1].ask.is_empty());
        #[cfg(feature = "hid")]
        {
            assert_eq!(p[0].mice, [r"HID\VID_1532&PID_00C1&MI_00\8"]);
            assert!(p[1].mice.is_empty(), "only the known mouse");
            assert_eq!((p[0].battery.support, p[1].battery.support), (Support::Partial, Support::Unsupported));
            assert!(p[1].battery.probe && !p[1].battery.talks);
        }
    }

    #[cfg(feature = "hid")]
    #[test]
    fn parts_are_named_from_what_windows_notes() {
        assert_eq!(usage("HID\\VID_38A6&UP:FF67_U:0061\0HID_DEVICE_UP:FF67_U:0061\0HID_DEVICE\0"), Some((0xff67, 0x61)));
        assert_eq!(usage("HID_DEVICE_SYSTEM_KEYBOARD\0"), None);
        assert_eq!(part_name(r"HID\VID_38A6&PID_2729&MI_01&Col04\8&1"), "MI_01 COL04");
        assert_eq!(part_name(r"HID\VID_38A6&PID_2729\8&1"), "Whole device");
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

    #[test]
    fn a_lost_level_is_remembered_with_its_time_and_not_for_ever() {
        let found = |percent| {
            let mut n = node(r"HID\VID_1532&PID_00C1&MI_00\8", "a", "Mouse", "Viper");
            n.battery = percent;
            peripherals(&[n]).into_iter().map(|f| f.battery).collect::<Vec<_>>()
        };
        let mut memory = Memory::new();
        let mut d = found(None);
        remember(&mut memory, &mut d, 1_000);
        assert_eq!((d[0].last, memory.len()), (None, 0), "nothing is made up");
        let mut d = found(Some(64));
        remember(&mut memory, &mut d, 2_000);
        assert_eq!(d[0].last, None, "a level of now needs no old one");
        let mut d = found(None);
        remember(&mut memory, &mut d, 9_000);
        assert_eq!((d[0].percent, d[0].last), (None, Some(Last { percent: 64, ms: 2_000 })));
        let mut d = found(None);
        remember(&mut memory, &mut d, 2_000 + FORGET_MS);
        assert_eq!((d[0].last, memory.len()), (None, 0));
    }

    #[cfg(feature = "hid")]
    #[test]
    #[ignore]
    fn real_aula() {
        println!("{:#?}", describe_aula());
    }

    /// Lists what this PC has, first from the device database only, then with the second step.
    #[test]
    #[ignore]
    fn real_devices() {
        let t = std::time::Instant::now();
        #[cfg_attr(not(feature = "hid"), allow(unused_mut))]
        let mut list = find();
        println!("found {} in {:?}", list.len(), t.elapsed());
        #[cfg(feature = "hid")]
        for f in &mut list {
            let t = std::time::Instant::now();
            f.ask();
            println!("asked in {:?}", t.elapsed());
        }
        println!("{:#?}", list.iter().map(|f| &f.battery).collect::<Vec<_>>());
        assert!(!list.is_empty());
    }
}
