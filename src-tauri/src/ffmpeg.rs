//! FFmpeg discovery, capability probing, encoder selection and media metadata.
use crate::{
    crash::journal::Noted,
    error::{AppError, Result},
    process,
    settings::RateMode,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncoderStatus {
    pub id: String,
    pub label: String,
    /// A real one-frame test encode succeeded, not just "listed by ffmpeg".
    pub works: bool,
    /// What the user can do about it, where that is known.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub ffmpeg: PathBuf,
    pub ffprobe: Option<PathBuf>,
    pub version: String,
    pub encoders: Vec<EncoderStatus>,
    pub desktop_duplication: bool,
    /// Ways to get a display to a hardware encoder that work here and never leave the GPU.
    pub gpu_grabs: Vec<Grab>,
    pub hybrid_mp4: bool,
    /// Inputs still take `-thread_queue_size`. FFmpeg 9 dropped it, and refuses to start when it is given.
    pub input_queue: bool,
}

/// How display frames reach the encoder, cheapest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Grab {
    /// AMD's own capture. The leanest, but only one can run at a time and it leaves out the mouse pointer.
    VsrcAmf,
    /// Desktop Duplication, converted by AMF on the GPU. Shows the pointer and can run next to the other.
    DdagrabAmf,
    /// Desktop Duplication straight into NVIDIA's encoder, which converts the colours itself. Shows the pointer. It cannot
    /// resize, and the card has to be the one the display is connected to.
    DdagrabNvenc,
    /// Desktop Duplication, copied through system memory. Works with every encoder.
    DdagrabCopy,
    Gdi,
}

impl Grab {
    pub fn zero_copy(self) -> bool {
        matches!(self, Self::VsrcAmf | Self::DdagrabAmf | Self::DdagrabNvenc)
    }

    /// Whether frames can go from here to this encoder without leaving the GPU.
    pub fn feeds(self, encoder: &str) -> bool {
        match self {
            Self::VsrcAmf | Self::DdagrabAmf => encoder.ends_with("_amf"),
            Self::DdagrabNvenc => encoder.ends_with("_nvenc"),
            _ => false,
        }
    }

    /// More flags for the encoder behind a GPU route.
    pub fn encoder_extras(self) -> &'static [&'static str] {
        match self {
            // Fewer frames in flight than the default 16, so less graphics memory. Known to every FFmpeg with these routes.
            Self::VsrcAmf | Self::DdagrabAmf => &["-async_depth", "4"],
            _ => &[],
        }
    }

    /// FFmpeg source for those that stay on the GPU. `height` 0 keeps the size of the display.
    pub fn gpu_source(self, display: u32, fps: u32, height: u32) -> String {
        let size = if height == 0 { String::new() } else { format!("w=-2:h={height}:") };
        // The colours are spelled out: left alone, AMF tags some conversions as full-range RGB.
        let convert = format!(",vpp_amf={size}format=nv12:color_profile=bt709:out_color_range=studio");
        match self {
            Self::DdagrabAmf => format!("ddagrab=output_idx={display}:framerate={fps}{convert}"),
            Self::DdagrabNvenc => format!("ddagrab=output_idx={display}:framerate={fps}"),
            _ => {
                let scale = if height == 0 { "" } else { &convert };
                format!("vsrc_amf=monitor_index={display}:framerate={fps}:capture_mode=keep_framerate{scale}")
            }
        }
    }
}

/// Let Holistic pick, see [`resolve_encoder`].
pub const AUTO: &str = "auto";

const ENCODERS: &[(&str, &str)] = &[
    ("h264_amf", "AMD AMF H.264"),
    ("hevc_amf", "AMD AMF HEVC"),
    ("h264_nvenc", "NVIDIA NVENC H.264"),
    ("hevc_nvenc", "NVIDIA NVENC HEVC"),
    ("libx264", "x264 (CPU)"),
    ("h264_mf", "Media Foundation H.264"),
];

/// PATH as saved in the registry. Our own copy is from launch, so it misses a just-installed FFmpeg.
fn saved_path() -> Vec<PathBuf> {
    use windows::{
        core::w,
        Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ},
    };
    let machine = w!(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
    [(HKEY_LOCAL_MACHINE, machine), (HKEY_CURRENT_USER, w!("Environment"))]
        .into_iter()
        .flat_map(|(root, key)| {
            let mut buf = vec![0u16; 32_768];
            let mut size = (buf.len() * 2) as u32;
            // Expands %VARIABLES% as well.
            let r = unsafe { RegGetValueW(root, key, w!("Path"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
            let len = if r.is_ok() { (size as usize / 2).saturating_sub(1) } else { 0 };
            let text = String::from_utf16_lossy(&buf[..len]);
            std::env::split_paths(&text).collect::<Vec<_>>()
        })
        .collect()
}

/// Configured path, then `bin\` or the folder next to the app, then PATH (ours, then the saved one).
pub fn locate(configured: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        let p = if p.is_dir() { p.join("ffmpeg.exe") } else { p };
        return p.is_file().then_some(p);
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let mut dirs: Vec<PathBuf> = exe_dir.iter().flat_map(|d| [d.join("bin"), d.clone()]).collect();
    dirs.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    dirs.extend(saved_path());
    dirs.into_iter().map(|d| d.join("ffmpeg.exe")).find(|p| p.is_file())
}

fn text(exe: &Path, args: &[&str]) -> String {
    process::output(process::command(exe).arg("-hide_banner").args(args), "capture")
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Takes around a second; callers cache the result.
pub fn probe(ffmpeg: &Path) -> Result<Probe> {
    let version = text(ffmpeg, &["-version"]);
    let version = version
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("ffmpeg version "))
        .and_then(|l| l.split_whitespace().next())
        .ok_or_else(|| AppError::msg(format!("{} did not run as FFmpeg", ffmpeg.display())))?
        .to_string();
    let listed = text(ffmpeg, &["-encoders"]);
    let encoders: Vec<EncoderStatus> = ENCODERS
        .iter()
        .map(|(id, label)| {
            let listed = listed.split_whitespace().any(|w| w == *id);
            let tried = if listed { test_encode(ffmpeg, id) } else { Err(String::new()) };
            EncoderStatus { id: id.to_string(), label: label.to_string(), works: tried.is_ok(), problem: tried.err().and_then(|log| advice(&log)) }
        })
        .collect();
    let ffprobe = ffmpeg.with_file_name("ffprobe.exe");
    let filters = text(ffmpeg, &["-filters"]);
    let desktop_duplication = filters.contains(" ddagrab ");
    let works = |id: &str| encoders.iter().any(|e| e.id == id && e.works);
    let has = |f: &str| filters.contains(&format!(" {f} "));
    let gpu_grabs = [
        (Grab::VsrcAmf, "h264_amf", has("vsrc_amf") && has("vpp_amf")),
        (Grab::DdagrabAmf, "h264_amf", desktop_duplication && has("vpp_amf")),
        (Grab::DdagrabNvenc, "h264_nvenc", desktop_duplication),
    ]
    .into_iter()
    .filter(|(g, encoder, listed)| *listed && works(encoder) && test_gpu_grab(ffmpeg, *g, encoder))
    .map(|(g, ..)| g)
    .collect();
    Ok(Probe {
        ffprobe: ffprobe.is_file().then_some(ffprobe),
        desktop_duplication,
        gpu_grabs,
        input_queue: accepts(ffmpeg, &["-thread_queue_size", "64"]),
        hybrid_mp4: text(ffmpeg, &["-h", "muxer=mp4"]).contains("hybrid_fragmented"),
        ffmpeg: ffmpeg.to_path_buf(),
        version,
        encoders,
    })
}

/// Whether FFmpeg starts with these options in front of an input.
fn accepts(ffmpeg: &Path, options: &[&str]) -> bool {
    let input = ["-f", "lavfi", "-i", "color=black:s=64x64:r=30", "-frames:v", "1", "-f", "null", "-"];
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-v", "error"]).args(options).args(input);
    process::output(&mut cmd, "capture").is_ok_and(|o| o.status.success())
}

/// What the tests encode with: the flags of a real capture, as a card may know the encoder but not every flag.
fn test_flags(encoder: &str) -> Vec<String> {
    encoder_args(encoder, Rate { mode: RateMode::Cbr, kbps: 5000, cqp: 22 }, 30, true)
}

/// Returns FFmpeg's messages if it fails.
fn test_encode(ffmpeg: &Path, encoder: &str) -> std::result::Result<(), String> {
    let _note = Noted::new("Encoder test", encoder);
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-v", "error", "-f", "lavfi", "-i", "color=black:s=640x360:r=30", "-frames:v", "5", "-pix_fmt", "nv12"]);
    cmd.args(test_flags(encoder)).args(["-f", "null", "-"]);
    match process::output(&mut cmd, "capture") {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).into_owned()),
        Err(e) => Err(e.to_string()),
    }
}

/// What a GPU accepts depends on the FFmpeg version and the driver, so try it. Frames are discarded.
fn test_gpu_grab(ffmpeg: &Path, grab: Grab, encoder: &str) -> bool {
    let _note = Noted::new("Capture test", &format!("{grab:?}"));
    let mut cmd = process::command(ffmpeg);
    cmd.args(["-hide_banner", "-v", "error", "-f", "lavfi", "-i", &grab.gpu_source(0, 30, 0), "-frames:v", "3"]);
    cmd.args(test_flags(encoder)).args(grab.encoder_extras()).args(["-f", "null", "-"]);
    process::output(&mut cmd, "capture").is_ok_and(|o| o.status.success())
}

/// NVIDIA's drivers from here on leave out the GeForce GTX 900 and 1000, so an FFmpeg that asks for one never works with those.
const WITHOUT_GTX_1000: f64 = 590.0;

/// The two reasons why an NVIDIA card is there but does not encode. Without such a card FFmpeg cannot load its driver,
/// which is no problem worth a word.
fn advice(log: &str) -> Option<String> {
    if log.contains("does not support the required nvenc API version") {
        let named = log.split("driver for nvenc is ").nth(1).and_then(|l| l.split_whitespace().next());
        // FFmpeg 7.1.1 needs 13.0 but calls the driver "(unknown)". Later versions name 570.0 for it.
        let version = named.filter(|v| v.parse::<f64>().is_ok()).or_else(|| log.contains("Required: 13.0 ").then_some("570.0"));
        let which = version.map_or("the newest one".to_string(), |v| format!("version {v} or newer"));
        let out_of_reach = version.and_then(|v| v.parse::<f64>().ok()).is_some_and(|v| v >= WITHOUT_GTX_1000);
        let old_card = if out_of_reach { " There is none for a GeForce GTX 900 or 1000: use FFmpeg 7.1.1 with those, as the guide explains." } else { "" };
        return Some(format!("The NVIDIA driver is too old for this FFmpeg. Update it to {which}.{old_card}"));
    }
    log.contains("No capable devices found").then(|| "This NVIDIA card has no video encoder that FFmpeg can use.".into())
}

pub fn on_gpu(encoder: &str) -> bool {
    encoder.ends_with("_amf") || encoder.ends_with("_nvenc")
}

/// The requested encoder if it works, otherwise the best one that does. With two graphics cards that is the one the display
/// is connected to, as its frames need no copy. If neither gets them that way, NVIDIA goes first: AMD may then be no more
/// than the graphics inside the processor.
pub fn resolve_encoder(requested: &str, probe: &Probe) -> Option<String> {
    let works = |id: &str| probe.encoders.iter().any(|e| e.id == id && e.works);
    let fed = |id: &str| works(id) && probe.gpu_grabs.iter().any(|g| g.feeds(id));
    let wanted = works(requested).then_some(requested);
    wanted
        .or_else(|| ["h264_amf", "h264_nvenc"].into_iter().find(|id| fed(id)))
        .or_else(|| ["h264_nvenc", "h264_amf", "libx264", "h264_mf"].into_iter().find(|id| works(id)))
        .map(str::to_string)
}

#[derive(Debug, Clone, Copy)]
pub struct Rate {
    pub mode: RateMode,
    pub kbps: u32,
    pub cqp: u32,
}

/// Encoder flags shared by capture and export.
pub fn encoder_args(encoder: &str, rate: Rate, fps: u32, realtime: bool) -> Vec<String> {
    let (kbps, q) = (format!("{}k", rate.kbps), rate.cqp.to_string());
    let mut a: Vec<String> = vec!["-c:v".into(), encoder.into()];
    let mut add = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
    match (encoder, rate.mode) {
        ("h264_amf" | "hevc_amf", mode) => {
            add(&["-quality", if realtime { "speed" } else { "quality" }]);
            match mode {
                RateMode::Cbr => add(&["-rc", "cbr", "-b:v", &kbps, "-maxrate", &kbps, "-bufsize", &kbps]),
                RateMode::Cqp => add(&["-rc", "cqp", "-qp_i", &q, "-qp_p", &q]),
            }
        }
        ("h264_nvenc" | "hevc_nvenc", mode) => {
            add(&["-preset", if realtime { "p4" } else { "p5" }, "-tune", "hq"]);
            if realtime {
                // Each frame comes out as soon as it is encoded. NVENC otherwise holds some back, and a clip would end early.
                add(&["-bf", "0", "-delay", "0"]);
            }
            if encoder == "h264_nvenc" {
                add(&["-profile:v", "high"]); // FFmpeg 7 starts with "main"
            }
            match mode {
                RateMode::Cbr => add(&["-rc", "cbr", "-b:v", &kbps, "-maxrate", &kbps, "-bufsize", &kbps]),
                RateMode::Cqp => add(&["-rc", "constqp", "-qp", &q]),
            }
        }
        ("libx264", mode) => {
            add(&["-preset", if realtime { "veryfast" } else { "medium" }]);
            match mode {
                RateMode::Cbr => {
                    let buf = format!("{}k", rate.kbps * 2);
                    add(&["-b:v", &kbps, "-maxrate", &kbps, "-bufsize", &buf])
                }
                RateMode::Cqp => add(&["-crf", &q]),
            }
        }
        // Media Foundation has no portable constant-quality mode.
        _ => add(&["-b:v", &kbps]),
    }
    add(&["-g", &(fps * 2).to_string()]);
    if encoder.starts_with("hevc") {
        add(&["-tag:v", "hvc1"]);
    }
    a
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub path: String,
    pub duration_ms: i64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    pub audio_streams: u32,
}

pub fn media_info(ffprobe: &Path, file: &Path) -> Result<MediaInfo> {
    let out = process::output(
        process::background_command(ffprobe)
            .args(["-v", "error", "-of", "json", "-show_entries"])
            .arg("format=duration:stream=codec_type,codec_name,width,height,avg_frame_rate")
            .arg(file),
        "snapback",
    )?;
    if !out.status.success() {
        return Err(AppError::msg(format!("Cannot read {}: {}", file.display(), last_line(&out.stderr))));
    }
    parse_media_info(&String::from_utf8_lossy(&out.stdout), file)
}

fn parse_media_info(json: &str, file: &Path) -> Result<MediaInfo> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let empty = vec![];
    let streams = v["streams"].as_array().unwrap_or(&empty);
    let of = |kind: &'static str| streams.iter().filter(move |s| s["codec_type"] == kind);
    // Music files have no video; the size then stays 0.
    let nothing = serde_json::Value::Null;
    let video = match (of("video").next(), of("audio").next()) {
        (Some(v), _) => v,
        (None, Some(_)) => &nothing,
        _ => return Err(AppError::msg("No video or audio in this file")),
    };
    let fps = video["avg_frame_rate"]
        .as_str()
        .and_then(|r| r.split_once('/'))
        .and_then(|(n, d)| Some((n.parse::<f64>().ok()?, d.parse::<f64>().ok()?)))
        .filter(|(_, d)| *d > 0.0)
        .map_or(0.0, |(n, d)| n / d);
    let secs: f64 = v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    Ok(MediaInfo {
        path: file.to_string_lossy().into_owned(),
        duration_ms: (secs * 1000.0).round() as i64,
        width: video["width"].as_u64().unwrap_or(0) as u32,
        height: video["height"].as_u64().unwrap_or(0) as u32,
        fps,
        codec: video["codec_name"].as_str().unwrap_or("").to_string(),
        audio_streams: of("audio").count() as u32,
    })
}

pub fn last_line(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("FFmpeg failed without a message")
        .to_string()
}

/// `12.345` style seconds, the way FFmpeg options expect them.
pub fn secs(ms: i64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// Microseconds from a `-progress` line.
pub fn progress_us(line: &str) -> Option<i64> {
    line.strip_prefix("out_time_us=")?.trim().parse().ok()
}

/// Run a job to its end in the background priority class, passing progress from 0 to 1 to `tick`.
/// `args` must include `-progress pipe:1`.
/// Length of a finished file in seconds, from what `-progress` printed last.
pub fn written_seconds(progress: &[u8]) -> Option<f64> {
    let text = String::from_utf8_lossy(progress);
    text.lines().rev().find_map(progress_us).filter(|us| *us > 0).map(|us| us as f64 / 1e6)
}

pub fn run(exe: &Path, args: &[String], total_ms: i64, module: &'static str, cancel: &AtomicBool, mut tick: impl FnMut(f64)) -> Result<()> {
    static JOBS: AtomicU32 = AtomicU32::new(0);
    let encoder = args.windows(2).find(|a| a[0] == "-c:v").map_or("copy", |a| &a[1]);
    let _note = Noted::new(&format!("FFmpeg job {}", JOBS.fetch_add(1, Ordering::Relaxed) + 1), &format!("{module}, {encoder}"));
    let mut child = process::spawn(
        process::background_command(exe).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()),
        module,
    )?;
    let mut err = child.0.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        b
    });
    for line in BufReader::new(child.0.stdout.take().expect("piped")).lines() {
        if cancel.load(Ordering::Relaxed) {
            return Err(AppError::msg("Cancelled")); // dropping `child` kills it
        }
        if let Some(us) = line.ok().as_deref().and_then(progress_us) {
            tick((us as f64 / 1000.0 / total_ms.max(1) as f64).clamp(0.0, 0.999));
        }
    }
    let ok = child.0.wait()?.success();
    let log = errors.join().unwrap_or_default();
    if ok { Ok(()) } else { Err(AppError::msg(last_line(&log))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(works: &[&str], gpu_grabs: &[Grab]) -> Probe {
        let encoders = ENCODERS
            .iter()
            .map(|(id, label)| EncoderStatus { id: id.to_string(), label: label.to_string(), works: works.contains(id), problem: None })
            .collect();
        Probe {
            ffmpeg: "ffmpeg.exe".into(),
            ffprobe: None,
            version: String::new(),
            encoders,
            desktop_duplication: true,
            gpu_grabs: gpu_grabs.to_vec(),
            hybrid_mp4: true,
            input_queue: false,
        }
    }

    #[test]
    fn encoder_falls_back_cleanly() {
        let pick = |wanted, p: &Probe| resolve_encoder(wanted, p);
        let amd = pc(&["h264_amf", "hevc_amf", "libx264"], &[Grab::VsrcAmf, Grab::DdagrabAmf]);
        assert_eq!(pick("hevc_amf", &amd).as_deref(), Some("hevc_amf"));
        assert_eq!(pick(AUTO, &amd).as_deref(), Some("h264_amf"));
        let nvidia = pc(&["h264_nvenc", "hevc_nvenc", "libx264"], &[Grab::DdagrabNvenc]);
        for wanted in [AUTO, "h264_amf", "hevc_amf", "h264_nvenc"] {
            assert_eq!(pick(wanted, &nvidia).as_deref(), Some("h264_nvenc"), "{wanted}");
        }
        assert_eq!(pick("hevc_nvenc", &nvidia).as_deref(), Some("hevc_nvenc"));
        assert_eq!(pick("libx264", &nvidia).as_deref(), Some("libx264"), "a choice that works is kept");
        let cpu = pc(&["libx264"], &[]);
        assert_eq!(pick("hevc_amf", &cpu).as_deref(), Some("libx264"));
        assert_eq!(pick("h264_amf", &pc(&[], &[])), None);
    }

    #[test]
    fn of_two_graphics_cards_the_one_with_the_display_encodes() {
        let both = ["h264_amf", "h264_nvenc", "libx264"];
        let auto = |grabs: &[Grab]| resolve_encoder(AUTO, &pc(&both, grabs)).unwrap();
        assert_eq!(auto(&[Grab::DdagrabNvenc]), "h264_nvenc", "a Ryzen with its own graphics next to an NVIDIA card");
        assert_eq!(auto(&[Grab::DdagrabAmf]), "h264_amf", "a laptop whose screen hangs on the AMD part");
        assert_eq!(auto(&[]), "h264_nvenc");
    }

    #[test]
    fn nvidia_problems_come_with_advice() {
        // As FFmpeg prints them.
        let old = "[h264_nvenc @ 0000] Driver does not support the required nvenc API version. Required: 13.0 Found: 12.1\n\
                   [h264_nvenc @ 0000] The minimum required Nvidia driver for nvenc is 570.0 or newer\n";
        assert_eq!(advice(old).unwrap(), "The NVIDIA driver is too old for this FFmpeg. Update it to version 570.0 or newer.");
        assert_eq!(advice(&old.replace("570.0", "(unknown)")), advice(old), "FFmpeg 7.1.1");
        let unheard_of = old.replace("570.0", "(unknown)").replace("13.0", "14.0");
        assert!(advice(&unheard_of).unwrap().ends_with("Update it to the newest one."));
        let newest = advice(&old.replace("570.0", "610.00")).unwrap();
        assert!(newest.contains("610.00 or newer") && newest.contains("GTX 900 or 1000: use FFmpeg 7.1.1"), "{newest}");
        assert!(advice("[h264_nvenc @ 0000] No capable devices found\n").unwrap().contains("no video encoder"));
        assert_eq!(advice("[h264_nvenc @ 0000] Cannot load nvcuda.dll\n"), None, "there is no NVIDIA card");
    }

    #[test]
    fn rate_control_flags_per_encoder() {
        let cqp = Rate { mode: RateMode::Cqp, kbps: 8000, cqp: 21 };
        assert!(encoder_args("h264_amf", cqp, 60, true).join(" ").contains("-rc cqp -qp_i 21 -qp_p 21"));
        assert!(encoder_args("libx264", cqp, 60, true).join(" ").contains("-crf 21"));
        let live = encoder_args("h264_nvenc", cqp, 60, true).join(" ");
        assert!(live.contains("-rc constqp -qp 21") && live.contains("-bf 0 -delay 0") && !live.contains("-b:v"), "{live}");
        let cbr = Rate { mode: RateMode::Cbr, ..cqp };
        let hevc = encoder_args("hevc_amf", cbr, 60, false).join(" ");
        assert!(hevc.contains("-rc cbr -b:v 8000k") && hevc.contains("-g 120") && hevc.contains("-tag:v hvc1"));
        let nvidia = encoder_args("hevc_nvenc", cbr, 60, false).join(" ");
        assert!(nvidia.contains("-rc cbr -b:v 8000k -maxrate 8000k") && nvidia.contains("-tag:v hvc1") && !nvidia.contains("-delay"), "{nvidia}");
        assert!(encoder_args("libx264", cbr, 60, false).join(" ").contains("-maxrate 8000k -bufsize 16000k"));
    }

    #[test]
    fn parses_ffprobe_json() {
        let json = r#"{"streams":[{"codec_type":"audio"},{"codec_type":"video","codec_name":"hevc","width":2560,
            "height":1440,"avg_frame_rate":"60000/1001"},{"codec_type":"audio"}],"format":{"duration":"12.3456"}}"#;
        let m = parse_media_info(json, Path::new("a.mp4")).unwrap();
        assert_eq!((m.duration_ms, m.width, m.height, m.audio_streams), (12346, 2560, 1440, 2));
        assert!((m.fps - 59.94).abs() < 0.01);
        assert!(parse_media_info(r#"{"streams":[],"format":{}}"#, Path::new("a")).is_err());
    }

    #[test]
    fn reads_the_saved_path_with_variables_expanded() {
        let dirs = saved_path();
        assert!(dirs.iter().any(|d| d.join("cmd.exe").is_file()), "{dirs:?}");
    }

    #[test]
    fn formats_seconds_and_progress() {
        assert_eq!(secs(61_005), "61.005");
        assert_eq!(progress_us("out_time_us=1500000"), Some(1_500_000));
        assert_eq!(progress_us("out_time_us=N/A"), None);
        assert_eq!(written_seconds(b"out_time_us=1000000\nprogress=continue\nout_time_us=31500000\nprogress=end\n"), Some(31.5));
        assert_eq!(written_seconds(b"out_time_us=N/A\n"), None);
    }
}
