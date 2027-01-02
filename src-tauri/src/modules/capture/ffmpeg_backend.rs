//! Real capture through the FFmpeg CLI.
//! On AMD and NVIDIA cards display frames stay on the GPU from capture to encoder (see `Grab`); other routes are fallbacks.
//! Windows use GDI. Sound comes from `audio.rs` through named pipes, one track per source.
//! The replay buffer reads FFmpeg's encoded output into memory (`ring.rs`) and is saved without re-encoding.
use super::{
    audio::{Feed, Kind, RATE},
    backend::{CaptureBackend, CaptureSource, Health, ReplayInfo},
    ring::Ring,
    sources,
};
use crate::{
    crash::journal,
    error::{AppError, Result},
    ffmpeg::{encoder_args, last_line, resolve_encoder, Grab, Probe, written_seconds, Rate},
    process::{self, Tracked},
    settings::{Capture, RateMode},
};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type SharedRing = Arc<Mutex<Ring>>;

/// How the crash diary calls them.
const RECORDING: &str = "Recording";
const REPLAY: &str = "Replay buffer";

struct Session {
    child: Tracked,
    /// Dropped after `child`, as their threads end once FFmpeg closes the pipes.
    _audio: Vec<Feed>,
    stderr: Arc<Mutex<Vec<u8>>>,
    started: Instant,
    settled: bool,
}

/// By now FFmpeg has loaded the drivers and encoded its first seconds.
const SETTLED_AFTER: Duration = Duration::from_secs(4);

impl Session {
    /// With a ring, FFmpeg's standard output is the encoded stream and goes there.
    fn start(ffmpeg: &Path, args: &[String], audio: Vec<Feed>, ring: Option<SharedRing>) -> Result<Self> {
        let out = if ring.is_some() { Stdio::piped() } else { Stdio::null() };
        let mut child = process::spawn(
            process::command(ffmpeg).args(args).stdin(Stdio::piped()).stdout(out).stderr(Stdio::piped()),
            "capture",
        )?;
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let (sink, mut pipe) = (stderr.clone(), child.0.stderr.take().expect("piped"));
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while let Ok(n @ 1..) = pipe.read(&mut buf) {
                let mut s = sink.lock().unwrap();
                s.extend_from_slice(&buf[..n]);
                let excess = s.len().saturating_sub(16_384);
                s.drain(..excess);
            }
        });
        if let (Some(ring), Some(mut pipe)) = (ring, child.0.stdout.take()) {
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 64 * 1024];
                while let Ok(n @ 1..) = pipe.read(&mut buf) {
                    ring.lock().unwrap_or_else(|e| e.into_inner()).push(&buf[..n], Instant::now());
                }
            });
        }
        let mut session = Self { child, _audio: audio, stderr, started: Instant::now(), settled: false };
        // Bad devices and sources fail within moments; report that instead of a fake "recording".
        let deadline = Instant::now() + Duration::from_millis(900);
        while Instant::now() < deadline {
            if !session.alive() {
                std::thread::sleep(Duration::from_millis(50));
                return Err(AppError::msg(session.error()));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(session)
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.0.try_wait(), Ok(None))
    }

    /// Starting the graphics driver and the encoder takes some 40 MB, of which a running capture touches about 5.
    /// Hand the rest back once, so that it is there for the game.
    fn settle(&mut self) {
        if !self.settled && self.started.elapsed() > SETTLED_AFTER {
            self.settled = true;
            process::release_unused_memory(&self.child.0);
        }
    }

    fn error(&self) -> String {
        last_line(&self.stderr.lock().unwrap())
    }

    /// A code like 0xc0000005 means that FFmpeg, or a driver inside it, crashed.
    fn note_end(&mut self) {
        let code = self.child.0.try_wait().ok().flatten().and_then(|s| s.code()).unwrap_or_default();
        journal::note("FFmpeg ended by itself", &format!("code {code:#x}, {}", journal::scrub(&self.error())));
    }

    /// `q` lets FFmpeg finish the file; killing it is the last resort.
    fn stop(mut self, patience: Duration) -> Result<()> {
        if let Some(mut stdin) = self.child.0.stdin.take() {
            let _ = stdin.write_all(b"q");
        }
        let deadline = Instant::now() + patience;
        while self.alive() {
            if Instant::now() > deadline {
                return Err(AppError::msg("FFmpeg did not finish in time; the recording may be incomplete"));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Ok(())
    }
}

struct Replay {
    session: Session,
    ring: SharedRing,
    grab: Grab,
    hevc: bool,
    tracks: Vec<&'static str>,
}

pub struct FfmpegBackend {
    probe: Arc<Probe>,
    recording: Mutex<Option<Session>>,
    replay: Mutex<Option<Replay>>,
}

impl FfmpegBackend {
    pub fn new(probe: Arc<Probe>) -> Self {
        Self { probe, recording: Default::default(), replay: Default::default() }
    }

    fn encoder(&self, cfg: &Capture) -> Result<String> {
        resolve_encoder(&cfg.encoder, &self.probe).ok_or_else(|| AppError::msg("No working video encoder found"))
    }
}

/// One feed per enabled source, all on the same clock.
fn open_audio(cfg: &Capture) -> Result<Vec<Feed>> {
    let start = Arc::default();
    [(Kind::Desktop, &cfg.desktop_audio, "Desktop"), (Kind::Mic, &cfg.mic, "Microphone")]
        .into_iter()
        .filter(|(_, device, _)| !device.is_empty())
        .map(|(kind, device, title)| Feed::start(kind, device, title, Arc::clone(&start)))
        .collect()
}

fn title_args(tracks: &[&str]) -> Vec<String> {
    tracks.iter().enumerate().flat_map(|(i, t)| [format!("-metadata:s:a:{i}"), format!("title={t}")]).collect()
}

/// Routes to try, best first. Only one `VsrcAmf` can exist, so it is left to the replay buffer, and it is skipped
/// wherever the mouse pointer matters. NVIDIA's route cannot resize.
fn routes(cfg: &Capture, encoder: &str, probe: &Probe, pointer: bool) -> Vec<Grab> {
    if !cfg.source.starts_with("display:") {
        return vec![Grab::Gdi];
    }
    let fits = |g: &Grab| match g {
        Grab::VsrcAmf => !pointer,
        Grab::DdagrabNvenc => cfg.height == 0,
        _ => true,
    };
    let gpu = probe.gpu_grabs.iter().filter(|g| g.feeds(encoder) && fits(g));
    gpu.copied().chain(probe.desktop_duplication.then_some(Grab::DdagrabCopy)).chain([Grab::Gdi]).collect()
}

/// Input, filter, mapping and encoder flags (everything before the output).
/// `queue`: this FFmpeg can hold packets for a slow consumer, see `Probe::input_queue`.
fn capture_args(cfg: &Capture, encoder: &str, grab: Grab, rate: Rate, audio: &[(&str, &str)], queue: bool) -> Result<Vec<String>> {
    let room = |packets: &str| if queue { vec!["-thread_queue_size".to_string(), packets.into()] } else { vec![] };
    let mut a: Vec<String> = ["-hide_banner", "-y", "-v", "warning"].map(String::from).to_vec();
    a.extend(room("512"));
    // FFmpeg would otherwise hold back some 20 frames to guess a rate we already know. Audio opens after that, so
    // it would end up a third of a second ahead of the picture.
    a.extend(["-probesize", "32", "-analyzeduration", "0", "-fpsprobesize", "0"].map(String::from));
    let size = match cfg.height {
        0 => "trunc(iw/2)*2:trunc(ih/2)*2".to_string(),
        h => format!("-2:{h}:flags=bicubic"),
    };
    // Left alone, this step uses the colours of old TV sets and does not say so, and players then guess wrong.
    let scale = format!("scale={size}:out_color_matrix=bt709:out_range=tv");
    let fps = cfg.fps.to_string();
    let filter = match cfg.source.split_once(':') {
        Some(("display", n)) => {
            let n: u32 = n.parse().map_err(|_| AppError::msg("Invalid display"))?;
            if grab.zero_copy() {
                a.extend(["-f".into(), "lavfi".into(), "-i".into(), grab.gpu_source(n, cfg.fps, cfg.height)]);
                None
            } else if grab == Grab::DdagrabCopy {
                a.extend(["-f".into(), "lavfi".into(), "-i".into(), format!("ddagrab=output_idx={n}:framerate={fps}")]);
                Some(format!("hwdownload,format=bgra,{scale},format=nv12"))
            } else {
                let (x, y, w, h) = sources::display_area(n).ok_or_else(|| AppError::msg("That display is not connected"))?;
                a.extend(["-f", "gdigrab", "-framerate", &fps].map(String::from));
                a.extend(["-offset_x", &x.to_string(), "-offset_y", &y.to_string()].map(String::from));
                a.extend(["-video_size", &format!("{w}x{h}"), "-i", "desktop"].map(String::from));
                Some(format!("{scale},format=nv12"))
            }
        }
        Some(("window", title)) if !title.is_empty() => {
            a.extend(["-f".into(), "gdigrab".into(), "-framerate".into(), fps.clone(), "-i".into(), format!("title={title}")]);
            Some(format!("{scale},format=nv12"))
        }
        _ => return Err(AppError::msg("Pick a display or window to capture")),
    };
    for (_, pipe) in audio {
        // The format is known, so FFmpeg must not wait for data to guess it.
        a.extend(room("1024"));
        a.extend(["-probesize", "32", "-analyzeduration", "0"].map(String::from));
        a.extend(["-f", "f32le", "-ar", &RATE.to_string(), "-ch_layout", "stereo", "-i", pipe].map(String::from));
    }
    a.extend(["-map".into(), "0:v".into()]);
    for i in 0..audio.len() {
        a.extend(["-map".into(), format!("{}:a", i + 1)]);
    }
    a.extend(title_args(&audio.iter().map(|(title, _)| *title).collect::<Vec<_>>()));
    if let Some(f) = filter {
        a.extend(["-vf".into(), f]);
    }
    // Constant rate: editors and the replay buffer both rely on evenly spaced frames.
    a.extend(["-fps_mode".into(), "cfr".into(), "-r".into(), fps]);
    a.extend(encoder_args(encoder, rate, cfg.fps, true));
    a.extend(grab.encoder_extras().iter().map(|s| s.to_string()));
    if !audio.is_empty() {
        a.extend(["-c:a", "aac", "-b:a", "160k"].map(String::from));
    }
    Ok(a)
}

/// Always a fixed bitrate, so the length that fits in the memory limit is known in advance.
fn replay_rate(cfg: &Capture) -> Rate {
    Rate { mode: RateMode::Cbr, kbps: cfg.replay_kbps, cqp: cfg.cqp }
}

/// Packets go out as soon as they exist, so a clip reaches right up to the key press.
const TO_RING: [&str; 5] = ["-f", "mpegts", "-flush_packets", "1", "pipe:1"];

impl FfmpegBackend {
    /// Start on the best route that works. Another program may hold the one AMD capture, or a driver may refuse.
    fn launch(&self, cfg: &Capture, encoder: &str, rate: Rate, pointer: bool, output: &[String], buffer: bool) -> Result<(Session, Grab, SharedRing, Vec<&'static str>)> {
        let mut failure = AppError::msg("Nothing can capture this source");
        let what = if buffer { REPLAY } else { RECORDING };
        for grab in routes(cfg, encoder, &self.probe, pointer) {
            let audio = open_audio(cfg)?;
            let inputs: Vec<_> = audio.iter().map(|f| (f.title, f.pipe.as_str())).collect();
            let mut args = capture_args(cfg, encoder, grab, rate, &inputs, self.probe.input_queue)?;
            args.extend_from_slice(output);
            let tracks = audio.iter().map(|f| f.title).collect();
            let window = Duration::from_secs(cfg.replay_seconds as u64);
            let ring = Arc::new(Mutex::new(Ring::new(window, cfg.replay_memory_mb as usize * 1_000_000)));
            let height = if cfg.height == 0 { "full size".to_string() } else { format!("{}p", cfg.height) };
            journal::on(what, &format!("{encoder}, {grab:?}, {height}, {} fps, {} kbps", cfg.fps, rate.kbps));
            match Session::start(&self.probe.ffmpeg, &args, audio, buffer.then(|| ring.clone())) {
                Ok(s) => return Ok((s, grab, ring, tracks)),
                Err(e) => {
                    journal::off(what, &journal::scrub(&e.to_string()));
                    failure = e;
                }
            }
        }
        Err(failure)
    }
}

impl CaptureBackend for FfmpegBackend {
    fn id(&self) -> &'static str {
        "ffmpeg"
    }

    fn list_sources(&self) -> Result<Vec<CaptureSource>> {
        Ok(sources::list())
    }

    fn start_recording(&self, cfg: &Capture, out: &Path) -> Result<()> {
        let rate = Rate { mode: cfg.rate_mode, kbps: cfg.bitrate_kbps, cqp: cfg.cqp };
        let mut output: Vec<String> = vec![];
        if self.probe.hybrid_mp4 {
            // Recoverable after a crash, ordinary seekable MP4 after a clean stop.
            output.extend(["-movflags", "+hybrid_fragmented"].map(String::from));
        }
        output.push(out.to_string_lossy().into_owned());
        let (session, ..) = self.launch(cfg, &self.encoder(cfg)?, rate, true, &output, false)?;
        *self.recording.lock().unwrap() = Some(session);
        Ok(())
    }

    fn stop_recording(&self) -> Result<()> {
        let s = self.recording.lock().unwrap().take().ok_or_else(|| AppError::msg("Not recording"))?;
        let stopped = s.stop(Duration::from_secs(20));
        journal::off(RECORDING, "");
        stopped
    }

    fn start_replay(&self, cfg: &Capture) -> Result<()> {
        self.stop_replay();
        let enc = self.encoder(cfg)?;
        let (session, grab, ring, tracks) =
            self.launch(cfg, &enc, replay_rate(cfg), cfg.replay_pointer, &TO_RING.map(String::from), true)?;
        *self.replay.lock().unwrap() = Some(Replay { session, ring, grab, hevc: enc.starts_with("hevc"), tracks });
        Ok(())
    }

    fn stop_replay(&self) {
        let replay = self.replay.lock().unwrap().take();
        if let Some(r) = replay {
            let _ = r.session.stop(Duration::from_secs(3));
            journal::off(REPLAY, "");
        }
    }

    fn save_replay(&self, out: &Path) -> Result<f64> {
        let (stream, held, hevc, tracks) = {
            let guard = self.replay.lock().unwrap();
            let r = guard.as_ref().ok_or_else(|| AppError::msg("The replay buffer is off"))?;
            let ring = r.ring.lock().unwrap_or_else(|e| e.into_inner());
            (ring.snapshot(), ring.held(Instant::now()), r.hevc, r.tracks.clone())
        };
        if stream.is_empty() {
            return Err(AppError::msg("The replay buffer is still filling"));
        }
        let part = out.with_extension("part.mp4");
        let mut args: Vec<String> = ["-hide_banner", "-y", "-v", "error", "-fflags", "+genpts", "-f", "mpegts", "-progress", "pipe:1", "-i", "pipe:0"].map(String::from).to_vec();
        args.extend(["-map", "0", "-c", "copy", "-movflags", "+faststart"].map(String::from));
        args.extend(title_args(&tracks)); // MPEG-TS does not carry titles
        if hevc {
            args.extend(["-tag:v", "hvc1"].map(String::from));
        }
        args.push(part.to_string_lossy().into_owned());
        let result = process::output_from(process::background_command(&self.probe.ffmpeg).args(&args), "capture", stream)?;
        if !result.status.success() {
            let _ = fs::remove_file(&part);
            return Err(AppError::msg(last_line(&result.stderr)));
        }
        fs::rename(&part, out)?;
        Ok(written_seconds(&result.stdout).unwrap_or(held.as_secs_f64()))
    }

    fn replay_info(&self) -> Option<ReplayInfo> {
        let guard = self.replay.lock().unwrap();
        let r = guard.as_ref()?;
        let ring = r.ring.lock().unwrap_or_else(|e| e.into_inner());
        Some(ReplayInfo {
            bytes: ring.bytes(),
            limit_bytes: ring.limit(),
            seconds: ring.held(Instant::now()).as_secs_f64(),
            grab: r.grab,
            zero_copy: r.grab.zero_copy(),
        })
    }

    fn health_check(&self) -> Health {
        let mut h = Health::default();
        if let Some(s) = self.recording.lock().unwrap().as_mut() {
            s.settle();
            h.recording_alive = s.alive();
            if !h.recording_alive {
                h.error = Some(s.error());
                s.note_end();
            }
        }
        if let Some(r) = self.replay.lock().unwrap().as_mut() {
            r.session.settle();
            h.replay_alive = r.session.alive();
            if !h.replay_alive {
                h.error = Some(r.session.error());
                r.session.note_end();
            }
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::EncoderStatus;

    fn probe(gpu_grabs: Vec<Grab>, desktop_duplication: bool) -> Probe {
        Probe {
            ffmpeg: "ffmpeg.exe".into(),
            ffprobe: None,
            version: String::new(),
            encoders: vec![EncoderStatus { id: "h264_amf".into(), label: String::new(), works: true, problem: None }],
            desktop_duplication,
            gpu_grabs,
            hybrid_mp4: true,
            input_queue: true,
        }
    }
    fn rate(cfg: &Capture) -> Rate {
        Rate { mode: cfg.rate_mode, kbps: cfg.bitrate_kbps, cqp: cfg.cqp }
    }
    fn line(cfg: &Capture, enc: &str, grab: Grab) -> String {
        capture_args(cfg, enc, grab, rate(cfg), &[], true).unwrap().join(" ")
    }

    #[test]
    fn gpu_routes_never_touch_system_memory() {
        let cfg = Capture::default();
        let replay = capture_args(&cfg, "hevc_amf", Grab::VsrcAmf, replay_rate(&cfg), &[], false).unwrap().join(" ");
        assert!(replay.contains("-i vsrc_amf=monitor_index=0:framerate=60:capture_mode=keep_framerate -map"), "{replay}");
        // FFmpeg 9 refuses to start with this option.
        assert!(!replay.contains("-thread_queue_size") && line(&cfg, "hevc_amf", Grab::VsrcAmf).contains("-thread_queue_size 512"));
        assert!(replay.contains("-c:v hevc_amf") && replay.contains("-rc cbr -b:v 10000k -maxrate 10000k"), "{replay}");
        let small = Capture { height: 720, ..cfg.clone() };
        for s in [replay, line(&cfg, "h264_amf", Grab::DdagrabAmf), line(&small, "h264_amf", Grab::VsrcAmf), line(&small, "h264_amf", Grab::DdagrabAmf)] {
            assert!(!s.contains("hwdownload") && !s.contains("-vf") && !s.contains(" scale="), "{s}");
        }
        assert!(line(&small, "h264_amf", Grab::VsrcAmf).contains("keep_framerate,vpp_amf=w=-2:h=720:format=nv12"));
        assert!(line(&cfg, "libx264", Grab::DdagrabCopy).contains("hwdownload,format=bgra"));
    }

    #[test]
    fn routes_prefer_the_gpu_and_always_have_a_fallback() {
        use Grab::*;
        let p = probe(vec![VsrcAmf, DdagrabAmf], true);
        let on = |source: &str, height| Capture { source: source.into(), height, ..Default::default() };
        let (full, small, window) = (on("display:0", 0), on("display:0", 720), on("window:Game", 0));
        assert_eq!(routes(&full, "h264_amf", &p, false), [VsrcAmf, DdagrabAmf, DdagrabCopy, Gdi]);
        assert_eq!(routes(&small, "h264_amf", &p, true), [DdagrabAmf, DdagrabCopy, Gdi]);
        assert_eq!(routes(&full, "libx264", &p, false), [DdagrabCopy, Gdi]);
        assert_eq!(routes(&window, "h264_amf", &p, false), [Gdi]);
        assert_eq!(routes(&full, "h264_amf", &probe(vec![], false), false), [Gdi]);
        let nvidia = probe(vec![DdagrabNvenc], true);
        for pointer in [false, true] {
            assert_eq!(routes(&full, "hevc_nvenc", &nvidia, pointer), [DdagrabNvenc, DdagrabCopy, Gdi]);
            assert_eq!(routes(&small, "h264_nvenc", &nvidia, pointer), [DdagrabCopy, Gdi]);
        }
        assert_eq!(routes(&full, "h264_amf", &nvidia, false), [DdagrabCopy, Gdi], "a route only leads to its own encoder");
        assert_eq!(routes(&window, "h264_nvenc", &nvidia, false), [Gdi]);
    }

    #[test]
    fn nvidia_gets_the_display_without_a_copy() {
        let cfg = Capture::default();
        let replay = capture_args(&cfg, "h264_nvenc", Grab::DdagrabNvenc, replay_rate(&cfg), &[], false).unwrap().join(" ");
        assert!(replay.contains("-i ddagrab=output_idx=0:framerate=60 -map"), "{replay}");
        assert!(replay.contains("-c:v h264_nvenc") && replay.contains("-rc cbr -b:v 10000k"), "{replay}");
        // That flag is AMD's. FFmpeg would refuse to start.
        assert!(!replay.contains("-async_depth") && !replay.contains("hwdownload") && !replay.contains("-vf"), "{replay}");
        let small = line(&Capture { height: 720, ..cfg }, "h264_nvenc", Grab::DdagrabCopy);
        assert!(small.contains("scale=-2:720:flags=bicubic:out_color_matrix=bt709:out_range=tv,format=nv12"), "{small}");
    }

    /// Needs FFmpeg and a display, but no NVIDIA card. Without one, every command line must get as far as loading the driver:
    /// FFmpeg reads all flags and sets up the picture before that. With one, all of it has to work.
    #[test]
    #[ignore]
    fn hardware_nvidia_command_lines() {
        let (_, backend) = hardware();
        let probe = &backend.probe;
        let card = probe.encoders.iter().any(|e| e.id == "h264_nvenc" && e.works);
        println!("NVIDIA encoder: {card}");
        for encoder in ["h264_nvenc", "hevc_nvenc"] {
            for (grab, height) in [(Grab::DdagrabNvenc, 0), (Grab::DdagrabCopy, 0), (Grab::DdagrabCopy, 720), (Grab::Gdi, 0)] {
                for rate_mode in [RateMode::Cbr, RateMode::Cqp] {
                    let cfg = Capture { height, rate_mode, ..Default::default() };
                    let mut args = capture_args(&cfg, encoder, grab, rate(&cfg), &[], probe.input_queue).unwrap();
                    args.extend(["-nostdin", "-t", "0.3", "-f", "null", "-"].map(String::from));
                    let out = process::output(process::command(&probe.ffmpeg).args(&args), "capture").unwrap();
                    let log = String::from_utf8_lossy(&out.stderr);
                    let fine = if card { out.status.success() } else { log.contains("Cannot load nvcuda.dll") };
                    assert!(fine, "{encoder} {grab:?} {height} {rate_mode:?}: {log}");
                }
            }
            // The editor's exports have flags of their own.
            for mode in [RateMode::Cbr, RateMode::Cqp] {
                let mut cmd = process::command(&probe.ffmpeg);
                cmd.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "color=black:s=1280x720:r=60", "-t", "0.3", "-vf", "format=yuv420p"]);
                cmd.args(encoder_args(encoder, Rate { mode, kbps: 16_000, cqp: 20 }, 60, false)).args(["-f", "null", "-"]);
                let out = process::output(&mut cmd, "capture").unwrap();
                let log = String::from_utf8_lossy(&out.stderr);
                assert!(if card { out.status.success() } else { log.contains("Cannot load nvcuda.dll") }, "{encoder} export {mode:?}: {log}");
            }
        }
    }

    fn hardware() -> (std::path::PathBuf, FfmpegBackend) {
        let exe = std::path::PathBuf::from(std::env::var("HOLISTIC_TEST_FFMPEG").expect("HOLISTIC_TEST_FFMPEG"));
        let probe = Arc::new(crate::ffmpeg::probe(&exe).unwrap());
        (exe, FfmpegBackend::new(probe))
    }

    /// Real hardware: set HOLISTIC_TEST_FFMPEG and run with `--ignored`. Frames are discarded, nothing is saved.
    #[test]
    #[ignore]
    fn hardware_display_capture() {
        let (_, backend) = hardware();
        let probe = &backend.probe;
        println!("stays on the GPU: {:?}", probe.gpu_grabs);
        for e in probe.encoders.iter().filter(|e| e.works) {
            for (height, fps) in [(0, 60), (720, 30)] {
                let cfg = Capture { height, fps, ..Default::default() };
                for grab in routes(&cfg, &e.id, probe, false).into_iter().filter(|g| *g != Grab::Gdi) {
                    let mut args = capture_args(&cfg, &e.id, grab, rate(&cfg), &[], probe.input_queue).unwrap();
                    args.extend(["-nostdin", "-progress", "pipe:1", "-t", "1", "-f", "null", "-"].map(String::from));
                    let out = process::output(process::command(&probe.ffmpeg).args(&args), "capture").unwrap();
                    let log = String::from_utf8_lossy(&out.stdout);
                    let frames: u32 = log.lines().rev().find_map(|l| l.strip_prefix("frame=")?.trim().parse().ok()).unwrap_or(0);
                    println!("{} {grab:?} {height}p{fps}: {frames} frames", e.id);
                    assert!(out.status.success() && frames == fps, "{}: {}", e.id, last_line(&out.stderr));
                }
            }
        }
    }

    /// Real hardware. Records desktop sound twice, standing in for desktop + mic so no microphone is switched on.
    #[test]
    #[ignore]
    fn hardware_two_audio_tracks() {
        let exe = std::env::var("HOLISTIC_TEST_FFMPEG").expect("HOLISTIC_TEST_FFMPEG");
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("a.mp4");
        let start = Arc::default();
        let feeds = ["Desktop", "Microphone"].map(|t| Feed::start(Kind::Desktop, super::super::audio::DEFAULT, t, Arc::clone(&start)).unwrap());
        let audio: Vec<_> = feeds.iter().map(|f| (f.title, f.pipe.as_str())).collect();
        let cfg = Capture { source: "display:0".into(), height: 720, fps: 30, ..Default::default() };
        let queue = crate::ffmpeg::probe(Path::new(&exe)).unwrap().input_queue;
        let mut args = capture_args(&cfg, "libx264", Grab::DdagrabCopy, rate(&cfg), &audio, queue).unwrap();
        // Black out the picture: only timing and tracks matter here.
        let vf = args.iter().position(|a| a == "-vf").unwrap() + 1;
        args[vf].push_str(",drawbox=t=fill:c=black");
        args.push(out.to_string_lossy().into_owned());
        let s = Session::start(Path::new(&exe), &args, feeds.into(), None).unwrap();
        std::thread::sleep(Duration::from_secs(4));
        let t = Instant::now();
        s.stop(Duration::from_secs(10)).unwrap();
        println!("stop took {:?}", t.elapsed());
        let info = crate::ffmpeg::media_info(&Path::new(&exe).with_file_name("ffprobe.exe"), &out).unwrap();
        println!("{info:?}");
        assert_eq!(info.audio_streams, 2);
        assert!((4000..6500).contains(&info.duration_ms));
    }

    /// Values of one metadata key over time, from FFmpeg's `metadata=print` output.
    fn series(ffmpeg: &str, file: &Path, filter: [&str; 2], key: &str) -> Vec<(f64, f64)> {
        let mut cmd = process::command(Path::new(ffmpeg));
        cmd.args(["-v", "error", "-i"]).arg(file).args(filter).args(["-f", "null", "-"]);
        let log = process::output(&mut cmd, "capture").unwrap().stdout;
        let (mut at, mut out) = (0.0, vec![]);
        for l in String::from_utf8_lossy(&log).lines() {
            if let Some(t) = l.split("pts_time:").nth(1) {
                at = t.trim().parse().unwrap();
            } else if let Some(v) = l.strip_prefix(key).and_then(|v| v.strip_prefix('=')) {
                out.push((at, v.parse().unwrap_or(f64::NEG_INFINITY)));
            }
        }
        out
    }

    /// When the value first rises above the limit, each time it does.
    fn onsets(series: &[(f64, f64)], limit: f64) -> Vec<f64> {
        let mut out: Vec<f64> = vec![];
        for w in series.windows(2) {
            if w[0].1 <= limit && w[1].1 > limit && out.last().is_none_or(|t| w[1].0 - t > 0.5) {
                out.push(w[1].0);
            }
        }
        out
    }

    /// Real hardware: shows a small flashing window in the top left corner for 12 seconds and plays faint tones.
    /// The GPU routes cannot crop, so they record the whole display into a temporary folder that is deleted again.
    /// Every route runs at once, and the replay buffer is tested from arming it to the saved clip.
    #[test]
    #[ignore]
    fn hardware_audio_video_sync() {
        let (exe, backend) = hardware();
        let dir = tempfile::tempdir().unwrap();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/flash.ps1");
        let mut flash = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-File", script])
            .spawn()
            .unwrap();
        while !sources::list().iter().any(|s| s.id == "window:HolisticSync") {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(1200));
        let replay = Capture { source: "display:0".into(), replay_kbps: 20_000, ..Default::default() };
        backend.start_replay(&replay).unwrap();
        let info = backend.replay_info().unwrap();
        let window = "window:HolisticSync";
        let encoder = backend.encoder(&Capture::default()).unwrap();
        let mut starting = vec![];
        for (name, source, grab) in [
            ("ddagrab gpu", "display:0", if encoder.ends_with("_nvenc") { Grab::DdagrabNvenc } else { Grab::DdagrabAmf }),
            ("ddagrab copy", "display:0", Grab::DdagrabCopy),
            ("gdi display", "display:0", Grab::Gdi),
            ("gdi window", window, Grab::Gdi),
        ] {
            if grab.zero_copy() && !backend.probe.gpu_grabs.contains(&grab) {
                continue;
            }
            let cfg = Capture { source: source.into(), fps: 60, ..Default::default() };
            let feeds = open_audio(&cfg).unwrap();
            let audio: Vec<_> = feeds.iter().map(|f| (f.title, f.pipe.as_str())).collect();
            let mut args = capture_args(&cfg, &encoder, grab, rate(&cfg), &audio, backend.probe.input_queue).unwrap();
            if let Some(vf) = args.iter().position(|a| a == "-vf").filter(|_| source != window) {
                args[vf + 1].push_str(",crop=256:144:4:4");
            }
            let out = dir.path().join(format!("{name}.mp4"));
            args.push(out.to_string_lossy().into_owned());
            // All at once: started in turn, the last would still be warming up at the first flash.
            let exe = exe.clone();
            starting.push((name.to_string(), out, std::thread::spawn(move || Session::start(&exe, &args, feeds, None))));
        }
        let runs: Vec<_> = starting.into_iter().map(|(name, out, t)| (name, out, t.join().unwrap().unwrap())).collect();
        flash.wait().unwrap();
        let clip = dir.path().join("replay.mp4");
        let t = Instant::now();
        backend.save_replay(&clip).unwrap();
        println!("replay via {:?} saved in {:?}", info.grab, t.elapsed());
        backend.stop_replay();
        let mut files = vec![("replay".to_string(), clip, true)];
        for (name, out, session) in runs {
            session.stop(Duration::from_secs(10)).unwrap();
            let whole = name == "ddagrab gpu";
            files.push((name, out, whole));
        }
        // Analysed side by side; decoding five files one after the other would take most of a minute.
        let exe = exe.to_string_lossy().into_owned();
        let results: Vec<_> = std::thread::scope(|s| {
            let jobs: Vec<_> = files
                .iter()
                .map(|(name, out, whole)| {
                    let exe = &exe;
                    s.spawn(move || {
                        let crop = if *whole { "crop=256:144:4:4," } else { "" };
                        let vf = format!("{crop}signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-");
                        let picture = series(exe, out, ["-vf", &vf], "lavfi.signalstats.YAVG");
                        let sound = series(
                            exe,
                            out,
                            ["-af", "bandpass=f=14000:w=200,asetnsamples=240,astats=metadata=1:reset=1,ametadata=print:key=lavfi.astats.Overall.RMS_level:file=-"],
                            "lavfi.astats.Overall.RMS_level",
                        );
                        (name.clone(), onsets(&picture, 150.0), onsets(&sound, -62.0))
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        for (name, seen, heard) in &results {
            let nearest = |t: &f64| heard.iter().map(|h| h - t).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(f64::MAX);
            let offsets: Vec<i64> = seen.iter().map(|t| (nearest(t) * 1000.0) as i64).collect();
            println!("{name}: sound after picture by {offsets:?} ms (seen {seen:.2?}, heard {heard:.2?})");
        }
        for (name, seen, heard) in &results {
            assert_eq!(seen.len(), 3, "{name}: the flashes were not all recorded");
            assert!(seen.iter().all(|t| heard.iter().any(|h| (h - t).abs() < 0.12)), "{name}: out of sync");
        }
    }

    #[test]
    fn gdi_covers_displays_without_ddagrab() {
        let s = line(&Capture::default(), "h264_amf", Grab::Gdi);
        assert!(s.contains("-f gdigrab -framerate 60 -offset_x") && s.contains("-i desktop") && !s.contains("ddagrab"));
    }

    #[test]
    fn audio_sources_become_separate_tracks() {
        let cfg = Capture {
            source: "window:My Game: Part 2".into(),
            height: 1080,
            ..Default::default()
        };
        let args = capture_args(&cfg, "libx264", Grab::Gdi, rate(&cfg), &[("Desktop", "pipe-a"), ("Microphone", "pipe-b")], true).unwrap();
        assert!(args.contains(&"title=My Game: Part 2".to_string()) && args.contains(&"title=Microphone".to_string()));
        let s = args.join(" ");
        assert!(s.contains("-ch_layout stereo -i pipe-b -map 0:v -map 1:a -map 2:a") && s.contains("scale=-2:1080"));
    }

    #[test]
    fn unsupported_sources_are_rejected() {
        for source in ["game:hook", "display:x", "window:", ""] {
            let cfg = Capture { source: source.into(), ..Default::default() };
            assert!(capture_args(&cfg, "libx264", Grab::DdagrabCopy, rate(&cfg), &[], true).is_err(), "{source}");
        }
    }
}
