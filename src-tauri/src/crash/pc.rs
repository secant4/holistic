//! The parts of a PC that matter for a crash. Everything is read from the registry, where Windows keeps it anyway, so looking
//! neither wakes the graphics card nor starts a program. No serial numbers, no names of people or of the PC.
use serde::{Deserialize, Serialize};
use windows::{
    core::{HSTRING, PWSTR},
    Win32::{
        Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW},
        System::Registry::{
            RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_ROUTINE_FLAGS, RRF_RT_ANY, RRF_RT_REG_SZ,
        },
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    name: String,
    vram_gb: Option<u32>,
    driver: String,
    /// The number AMD itself uses, such as 26.12.1. Empty for others.
    adrenalin: String,
    /// As Windows has it: month-day-year.
    date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pc {
    cpu: String,
    ram_gb: u32,
    gpus: Vec<Gpu>,
    /// The ones that are switched on.
    antivirus: Vec<String>,
    /// Network adapters that VPN programs installed.
    vpn: Vec<String>,
}

const DISPLAY: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
const NETWORK: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}";
const ANTIVIRUS: &str = r"SOFTWARE\Microsoft\Security Center\Provider\Av";

fn value(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 1024];
    let mut size = buf.len() as u32;
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), &HSTRING::from(name), kind, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    buf.truncate(size as usize);
    r.is_ok().then_some(buf)
}

fn text(key: &str, name: &str) -> String {
    let bytes = value(key, name, RRF_RT_REG_SZ).unwrap_or_default();
    let wide: Vec<u16> = bytes.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16_lossy(&wide).trim_matches(['\0', ' ']).to_string()
}

/// Some drivers save a number as such, others as plain bytes.
fn number(key: &str, name: &str) -> Option<u64> {
    let bytes = value(key, name, RRF_RT_ANY).filter(|b| (4..=8).contains(&b.len()))?;
    Some(bytes.iter().rev().fold(0, |n, b| n << 8 | *b as u64))
}

fn below(key: &str) -> Vec<String> {
    let (mut h, mut out) = (HKEY::default(), vec![]);
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), None, KEY_READ, &mut h).is_err() {
            return out;
        }
        for i in 0.. {
            let (mut name, mut len) = ([0u16; 256], 256);
            if RegEnumKeyExW(h, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            out.push(format!(r"{key}\{}", String::from_utf16_lossy(&name[..len as usize])));
        }
        let _ = RegCloseKey(h);
    }
    out
}

/// The names of the cards that are in the PC now. Windows keeps the entries of those that were taken out.
fn present() -> Vec<String> {
    let mut out = vec![];
    for i in 0.. {
        let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !unsafe { EnumDisplayDevicesW(None, i, &mut d, 0) }.as_bool() {
            break;
        }
        out.push(String::from_utf16_lossy(&d.DeviceString).trim_end_matches('\0').to_string());
    }
    out
}

/// The one with the most memory first: next to it, there is often a small one inside the processor.
fn sorted(mut all: Vec<Gpu>, present: &[String]) -> Vec<Gpu> {
    if all.iter().any(|g| present.contains(&g.name)) {
        all.retain(|g| present.contains(&g.name));
    }
    all.sort_by_key(|g| std::cmp::Reverse(g.vram_gb));
    all.dedup_by(|a, b| a.name == b.name);
    all
}

fn gpus() -> Vec<Gpu> {
    let all = below(DISPLAY)
        .iter()
        // Virtual displays of streaming programs are in the same list.
        .filter(|k| text(k, "MatchingDeviceId").to_lowercase().starts_with("pci"))
        .map(|k| Gpu {
            name: text(k, "DriverDesc"),
            vram_gb: number(k, "HardwareInformation.qwMemorySize").map(|b| (b as f64 / (1u64 << 30) as f64).round() as u32).filter(|gb| *gb > 0),
            driver: text(k, "DriverVersion"),
            adrenalin: text(k, "RadeonSoftwareVersion"),
            date: text(k, "DriverDate"),
        })
        .collect();
    sorted(all, &present())
}

/// Windows keeps the state in the second digit of its number: 1 is on.
fn switched_on(state: u64) -> bool {
    state >> 12 & 0xF == 1
}

fn antivirus() -> Vec<String> {
    let on = |k: &String| number(k, "STATE").is_none_or(switched_on);
    below(ANTIVIRUS).iter().filter(|k| on(k)).map(|k| text(k, "DISPLAYNAME")).filter(|n| !n.is_empty()).collect()
}

fn of_a_vpn(adapter: &str) -> bool {
    let a = adapter.to_lowercase();
    !a.starts_with("microsoft") && !a.starts_with("wan ") && ["vpn", "tap-", "wireguard", "wintun", "tunnel"].iter().any(|w| a.contains(w))
}

fn vpn() -> Vec<String> {
    let mut found: Vec<String> = below(NETWORK).iter().map(|k| text(k, "DriverDesc")).filter(|d| of_a_vpn(d)).collect();
    found.sort();
    found.dedup();
    found
}

pub fn read() -> Pc {
    let ram = sysinfo::System::new().map(|mut s| {
        s.refresh_memory();
        s.total_memory()
    });
    Pc {
        cpu: text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"),
        ram_gb: (ram.unwrap_or(0) as f64 / (1u64 << 30) as f64).round() as u32,
        gpus: gpus(),
        antivirus: antivirus(),
        vpn: vpn(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_pc() {
        let pc = read();
        println!("{pc:#?}");
        assert!(!pc.cpu.is_empty() && pc.ram_gb > 0);
        assert!(!serde_json::to_string(&pc).unwrap().contains(&std::env::var("COMPUTERNAME").unwrap()));
    }

    #[test]
    fn the_real_card_comes_first_and_removed_ones_are_left_out() {
        let gpu = |name: &str, vram_gb| Gpu { name: name.into(), vram_gb, driver: String::new(), adrenalin: String::new(), date: String::new() };
        let all = || vec![gpu("AMD Radeon(TM) Graphics", None), gpu("AMD Radeon RX 9070 XT", Some(16)), gpu("NVIDIA GeForce RTX 3070", Some(8))];
        let names = |present: &[&str]| sorted(all(), &present.iter().map(|p| p.to_string()).collect::<Vec<_>>()).into_iter().map(|g| g.name).collect::<Vec<_>>();
        assert_eq!(names(&["AMD Radeon(TM) Graphics", "AMD Radeon RX 9070 XT"]), ["AMD Radeon RX 9070 XT", "AMD Radeon(TM) Graphics"]);
        assert_eq!(names(&[]).len(), 3, "better too many than none");
    }

    #[test]
    fn tells_vpn_adapters_and_active_antivirus_apart() {
        for a in ["Norton VPN TAP-Adapter", "TAP-Windows Adapter V9", "WireGuard Tunnel", "Wintun Userspace Tunnel"] {
            assert!(of_a_vpn(a), "{a}");
        }
        for a in ["Realtek Gaming 2.5GbE Family Controller", "WAN Miniport (PPTP)", "Microsoft Teredo Tunneling Adapter", "Bluetooth Device (Personal Area Network)"] {
            assert!(!of_a_vpn(a), "{a}");
        }
        assert!(switched_on(0x61100) && switched_on(0x41000) && !switched_on(0x60100) && !switched_on(0x62100));
    }
}
