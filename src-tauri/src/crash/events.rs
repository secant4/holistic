//! What Windows wrote down about crashes. Only reads, only the System and Application logs, which every user may see, and only
//! once per start, if the last run did not end well or captured something, and when Settings lists the crashes.
use windows::{
    core::HSTRING,
    Win32::System::EventLog::{EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryForwardDirection, EvtRender, EvtRenderEventXml, EVT_HANDLE},
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Event {
    pub provider: String,
    pub id: u32,
    pub at: i64,
    /// Name (empty in older events) and value.
    pub data: Vec<(String, String)>,
    binary: String,
}

const SYSTEM: &str = "(Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=13) \
    or (Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=41) \
    or (Provider[@Name='EventLog'] and EventID=6008) \
    or (Provider[@Name='Microsoft-Windows-WER-SystemErrorReporting'] and EventID=1001) \
    or (Provider[@Name='Microsoft-Windows-Winlogon'] and EventID=7002) \
    or (Provider[@Name='Display'] and EventID=4101) \
    or (Provider[@Name='Microsoft-Windows-WHEA-Logger'] and (Level=1 or Level=2 or Level=3))";
const PROGRAMS: &str = "(Provider[@Name='Application Error'] and EventID=1000) or (Provider[@Name='Application Hang'] and EventID=1002)";
const LIVE_DUMPS: &str = "Provider[@Name='Windows Error Reporting'] and EventID=1001";

/// More than this has no bearing on one crash, and a broken PC can have endless lists.
const ENOUGH: usize = 4000;

/// None if the log cannot be read, which is not the same as nothing being in it.
pub fn system(since: i64) -> Option<Vec<Event>> {
    read("System", since, SYSTEM, "")
}

/// Crashes and hangs of programs, and failures of the graphics driver that Windows survived.
pub fn application(since: i64) -> Vec<Event> {
    let mut all = read("Application", since, PROGRAMS, "").unwrap_or_default();
    all.extend(read("Application", since, LIVE_DUMPS, " and EventData[Data='LiveKernelEvent']").unwrap_or_default());
    all
}

struct Handle(EVT_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { EvtClose(self.0) };
    }
}

fn read(log: &str, since: i64, filter: &str, more: &str) -> Option<Vec<Event>> {
    let from = chrono::DateTime::from_timestamp_millis(since)?.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let query = format!("*[System[TimeCreated[@SystemTime>='{from}'] and ({filter})]{more}]");
    let flags = EvtQueryChannelPath.0 | EvtQueryForwardDirection.0;
    let found = Handle(unsafe { EvtQuery(None, &HSTRING::from(log), &HSTRING::from(query), flags) }.ok()?);
    let mut out = vec![];
    while out.len() < ENOUGH {
        let (mut batch, mut n) = ([0isize; 32], 0);
        if unsafe { EvtNext(found.0, &mut batch, 2000, 0, &mut n) }.is_err() {
            break;
        }
        let handles: Vec<Handle> = batch[..n as usize].iter().map(|h| Handle(EVT_HANDLE(*h))).collect();
        out.extend(handles.iter().filter_map(|h| parse(&xml(h.0)?)));
    }
    Some(out)
}

fn xml(event: EVT_HANDLE) -> Option<String> {
    let (mut bytes, mut count) = (0, 0);
    // The first call only tells the size.
    let _ = unsafe { EvtRender(None, event, EvtRenderEventXml.0, 0, None, &mut bytes, &mut count) };
    let mut buf = vec![0u16; bytes as usize / 2 + 1];
    let room = (buf.len() * 2) as u32;
    unsafe { EvtRender(None, event, EvtRenderEventXml.0, room, Some(buf.as_mut_ptr().cast()), &mut bytes, &mut count) }.ok()?;
    Some(String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string())
}

fn plain(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").trim().to_string()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let rest = tag.split(&format!(" {name}=")).nth(1)?;
    let quote = rest.chars().next()?;
    Some(plain(rest[1..].split(quote).next()?))
}

/// Windows always writes events the same way, so this does without an XML library.
fn parse(xml: &str) -> Option<Event> {
    let tag = |name: &str| xml.split(&format!("<{name}")).nth(1)?.split('>').next();
    let text = |name: &str| xml.split(&format!("<{name}")).nth(1)?.split_once('>')?.1.split('<').next().map(str::trim);
    let data = xml.split("<Data").skip(1).map(|d| {
        let (head, rest) = d.split_once('>').unwrap_or((d, ""));
        let value = if head.ends_with('/') { "" } else { rest.split("</Data").next().unwrap_or("") };
        (attribute(head, "Name").unwrap_or_default(), plain(value))
    });
    Some(Event {
        provider: attribute(tag("Provider")?, "Name")?,
        id: text("EventID")?.parse().ok()?,
        at: chrono::DateTime::parse_from_rfc3339(&attribute(tag("TimeCreated")?, "SystemTime")?).ok()?.timestamp_millis(),
        data: data.collect(),
        binary: text("Binary").unwrap_or_default().to_string(),
    })
}

impl Event {
    pub fn is(&self, provider: &str, id: u32) -> bool {
        self.id == id && self.provider == provider
    }

    pub fn get(&self, name: &str) -> &str {
        self.data.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v)
    }

    /// By name, or by its place in events from before the values had names.
    pub fn at_place(&self, i: usize) -> &str {
        self.data.get(i).map_or("", |(_, v)| v)
    }

    /// For "the previous shutdown was unexpected" (6008): when the PC was last known to be alive. The text in the event depends
    /// on the language of Windows, but behind it is the same as two SYSTEMTIMEs, the second in UTC.
    pub fn last_alive(&self) -> Option<i64> {
        let part = |i: usize| {
            let hex = self.binary.get(32 + i * 4..36 + i * 4)?;
            u16::from_str_radix(hex, 16).ok().map(|v| v.swap_bytes() as u32)
        };
        let day = chrono::NaiveDate::from_ymd_opt(part(0)? as i32, part(1)?, part(3)?)?;
        Some(day.and_hms_opt(part(4)?, part(5)?, part(6)?)?.and_utc().timestamp_millis())
    }

    /// For a failure of the graphics driver that Windows survived: its code and when it happened. Windows repeats such an event for
    /// weeks while it tries to send the report, so the time in the name of the dump counts, not that of the event.
    pub fn live_dump(&self) -> Option<(String, i64)> {
        if self.provider != "Windows Error Reporting" || self.get("EventName") != "LiveKernelEvent" {
            return None;
        }
        let stem = self.get("AttachedFiles").split(".dmp").next()?;
        let stamp = stem.get(stem.len().checked_sub(13)?..)?;
        let local = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M").ok()?;
        Some((self.get("P1").to_string(), local.and_local_timezone(chrono::Local).earliest()?.timestamp_millis()))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn event(provider: &str, id: u32, at: i64, data: &[(&str, &str)]) -> Event {
        let data = data.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        Event { provider: provider.into(), id, at, data, binary: String::new() }
    }

    // As Windows 11 writes them, without the parts that do not matter.
    const POWER: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='Microsoft-Windows-Kernel-Power' Guid='{331c3b3a-2005-44c2-ac5e-77220c37d6b4}'/><EventID>41</EventID><Version>10</Version><Level>1</Level><TimeCreated SystemTime='2026-12-21T00:36:34.0600812Z'/></System><EventData><Data Name='BugcheckCode'>278</Data><Data Name='BugcheckParameter1'>0x0</Data><Data Name='LongPowerButtonPressDetected'>false</Data><Data Name='Empty'/></EventData></Event>";
    const UNEXPECTED: &str = "<Event><System><Provider Name='EventLog'/><EventID Qualifiers='32768'>6008</EventID><TimeCreated SystemTime='2026-12-21T00:36:49.9110788Z'/></System><EventData><Data>3:00:56 PM</Data><Data>12/19/2026</Data><Binary>EA070C00060013000F00000038008001EA070C00060013001700000038008001600900003C000000010000006009000001000000B00400000100000001000000</Binary></EventData></Event>";

    #[test]
    fn reads_events_the_way_windows_writes_them() {
        let e = parse(POWER).unwrap();
        assert!(e.is("Microsoft-Windows-Kernel-Power", 41));
        assert_eq!((e.get("BugcheckCode"), e.get("LongPowerButtonPressDetected"), e.get("Empty"), e.get("nothing")), ("278", "false", "", ""));
        assert_eq!(chrono::DateTime::from_timestamp_millis(e.at).unwrap().to_rfc3339(), "2026-12-21T00:36:34.060+00:00");
        let e = parse(UNEXPECTED).unwrap();
        assert_eq!((e.id, e.at_place(0)), (6008, "3:00:56 PM"));
        assert_eq!(chrono::DateTime::from_timestamp_millis(e.last_alive().unwrap()).unwrap().to_rfc3339(), "2026-12-19T23:00:56+00:00");
        assert!(parse("<Event></Event>").is_none() && parse(POWER).unwrap().last_alive().is_none());
    }

    #[test]
    fn a_repeated_driver_failure_keeps_its_own_time() {
        let dump = |files| event("Windows Error Reporting", 1001, 9_999, &[("EventName", "LiveKernelEvent"), ("P1", "141"), ("AttachedFiles", files)]).live_dump();
        let (code, at) = dump("\n\\\\?\\C:\\WINDOWS\\LiveKernelReports\\WATCHDOG\\WATCHDOG-20270101-0154.dmp\n\\\\?\\C:\\x.xml").unwrap();
        let local = chrono::DateTime::from_timestamp_millis(at).unwrap().with_timezone(&chrono::Local);
        assert_eq!((code.as_str(), local.format("%Y-%m-%d %H:%M").to_string().as_str()), ("141", "2027-01-01 01:54"));
        assert!(dump("").is_none() && dump("x.dmp").is_none());
    }

    /// The real logs of this PC. Prints what there is.
    #[test]
    #[ignore]
    fn real_logs() {
        let t = std::time::Instant::now();
        let since = crate::state::now_ms() - 60 * 86_400_000;
        let (s, a) = (system(since).unwrap(), application(since));
        println!("{} + {} events in {:?}", s.len(), a.len(), t.elapsed());
        let mut counts = std::collections::BTreeMap::new();
        s.iter().chain(&a).for_each(|e| *counts.entry((e.provider.clone(), e.id)).or_insert(0) += 1);
        println!("{counts:#?}");
        for e in s.iter().filter(|e| e.id == 6008) {
            println!("down at {:?}, back at {:?}", e.last_alive().and_then(chrono::DateTime::from_timestamp_millis), chrono::DateTime::from_timestamp_millis(e.at));
        }
        assert!(s.iter().any(|e| e.is("Microsoft-Windows-Kernel-General", 13)));
    }
}
