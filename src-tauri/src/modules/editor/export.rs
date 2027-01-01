//! Pure FFmpeg command construction for timeline exports and proxies.
use super::timeline::{Timeline, TrackKind};
use crate::{
    error::{AppError, Result},
    ffmpeg::{encoder_args, secs, Rate},
    settings::RateMode,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    Discord10,
    Discord25,
    High1080,
    Archive1440,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub rate: Rate2,
    pub audio_kbps: u32,
    /// Hard size limit, if the preset has one.
    pub max_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rate2 {
    Kbps(u32),
    Quality(u32),
}

/// `scale` shrinks the video bitrate on a retry after overshooting a size limit.
pub fn target(preset: Preset, duration_ms: i64, scale: f64) -> Result<Target> {
    let fixed = |width, height, q| Target {
        width, height, fps: 60, rate: Rate2::Quality(q), audio_kbps: 192, max_bytes: None,
    };
    let limit: u64 = match preset {
        Preset::High1080 => return Ok(fixed(1920, 1080, 20)),
        Preset::Archive1440 => return Ok(fixed(2560, 1440, 18)),
        Preset::Discord10 => 10_000_000,
        Preset::Discord25 => 25_000_000,
    };
    let audio_kbps = 96;
    let total_kbps = limit as f64 * 8.0 * 0.95 / duration_ms.max(1) as f64;
    let video = ((total_kbps - audio_kbps as f64) * scale).min(12_000.0);
    if video < 150.0 {
        return Err(AppError::msg("This timeline is too long for that size limit. Shorten it or pick a larger preset."));
    }
    let (width, height, fps) = match video as u32 {
        0..=900 => (854, 480, 30),
        901..=3500 => (1280, 720, if video < 2200.0 { 30 } else { 60 }),
        _ => (1920, 1080, 60),
    };
    Ok(Target { width, height, fps, rate: Rate2::Kbps(video as u32), audio_kbps, max_bytes: Some(limit) })
}

fn rate(r: Rate2) -> Rate {
    match r {
        Rate2::Kbps(kbps) => Rate { mode: RateMode::Cbr, kbps, cqp: 0 },
        Rate2::Quality(cqp) => Rate { mode: RateMode::Cqp, kbps: 16_000, cqp },
    }
}

/// One seeked input per clip, composited bottom-to-top over black, audio mixed without normalising.
pub fn build_export(t: &Timeline, target: Target, encoder: &str, out: &str) -> Result<Vec<String>> {
    t.validate()?;
    let total = t.duration_ms();
    if total == 0 {
        return Err(AppError::msg("The timeline is empty"));
    }
    let Target { width: w, height: h, fps, .. } = target;
    let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-y", "-v", "error", "-progress", "pipe:1"]
        .map(String::from)
        .to_vec();
    let mut graph = vec![format!("color=black:s={w}x{h}:r={fps}:d={}[base]", secs(total))];
    let (mut inputs, mut base, mut audio) = (0, "base".to_string(), Vec::new());

    for track in t.tracks.iter().filter(|t| !t.muted) {
        let mut clips: Vec<_> = t.clips.iter().filter(|c| c.track_id == track.id && !c.muted).collect();
        clips.sort_by_key(|c| c.timeline_start_ms);
        for c in clips {
            let src = t.source(&c.source_id).expect("validated");
            if track.kind == TrackKind::Audio && c.audio_stream >= src.audio_streams {
                continue;
            }
            let n = inputs;
            inputs += 1;
            args.extend(["-ss".into(), secs(c.source_in_ms), "-t".into(), secs(c.len_ms()), "-i".into(), src.path.clone()]);
            let start = secs(c.timeline_start_ms);
            match track.kind {
                TrackKind::Video => {
                    graph.push(format!(
                        "[{n}:v:0]fps={fps},scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,\
                         setsar=1,format=yuv420p,setpts=PTS-STARTPTS+{start}/TB[v{n}]"
                    ));
                    graph.push(format!(
                        "[{base}][v{n}]overlay=(W-w)/2:(H-h)/2:eof_action=pass:enable='gte(t,{start})*lt(t,{})'[o{n}]",
                        secs(c.end_ms())
                    ));
                    base = format!("o{n}");
                }
                TrackKind::Audio => {
                    graph.push(format!(
                        "[{n}:a:{}]asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,\
                         volume={:.3},adelay={}:all=1[a{n}]",
                        c.audio_stream, c.volume, c.timeline_start_ms
                    ));
                    audio.push(format!("[a{n}]"));
                }
            }
        }
    }
    graph.push(format!("[{base}]format=yuv420p[vout]"));
    if !audio.is_empty() {
        graph.push(format!("{}amix=inputs={}:duration=longest:normalize=0,apad[aout]", audio.concat(), audio.len()));
    }
    args.extend(["-filter_complex".into(), graph.join(";"), "-map".into(), "[vout]".into()]);
    if !audio.is_empty() {
        args.extend(["-map", "[aout]", "-c:a", "aac", "-b:a"].map(String::from));
        args.push(format!("{}k", target.audio_kbps));
    }
    args.extend(encoder_args(encoder, rate(target.rate), fps, false));
    args.extend(["-t".into(), secs(total), "-movflags".into(), "+faststart".into(), "-f".into(), "mp4".into(), out.into()]);
    Ok(args)
}

/// Small, seek-friendly copy used only by the preview.
pub fn build_proxy(input: &str, encoder: &str, out: &str) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-y", "-v", "error", "-progress", "pipe:1", "-i", input]
        .map(String::from)
        .to_vec();
    a.extend(["-map", "0:v:0", "-map", "0:a?", "-vf", "scale=-2:540,fps=30,format=yuv420p"].map(String::from));
    a.extend(encoder_args(encoder, Rate { mode: RateMode::Cbr, kbps: 2500, cqp: 0 }, 15, true));
    a.extend(["-c:a", "aac", "-b:a", "96k", "-movflags", "+faststart", "-f", "mp4", out].map(String::from));
    a
}

#[cfg(test)]
mod tests {
    use super::super::timeline::tests::{clip, timeline};
    use super::*;

    fn graph(args: &[String]) -> String {
        args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1].clone()
    }

    #[test]
    fn upper_video_tracks_are_composited_last() {
        let t = timeline(vec![clip("top", "V2", 1000, 0, 1000), clip("bottom", "V1", 0, 500, 4500)]);
        let args = build_export(&t, target(Preset::High1080, 4000, 1.0).unwrap(), "libx264", "o.mp4").unwrap();
        let g = graph(&args);
        assert!(g.contains("color=black:s=1920x1080:r=60:d=4.000[base]"));
        assert!(g.contains("[base][v0]overlay") && g.contains("enable='gte(t,0.000)*lt(t,4.000)'[o0]"));
        assert!(g.contains("[o0][v1]overlay") && g.contains("enable='gte(t,1.000)*lt(t,2.000)'[o1]"));
        assert!(args.join(" ").contains("-ss 0.500 -t 4.000 -i C:\\in put\\a.mp4"));
        assert!(!args.iter().any(|a| a == "[aout]"));
    }

    #[test]
    fn audio_streams_are_delayed_and_mixed() {
        let mut mic = clip("m", "A2", 2500, 0, 1000);
        mic.audio_stream = 1;
        mic.volume = 0.5;
        let t = timeline(vec![clip("v", "V1", 0, 0, 4000), clip("g", "A1", 0, 0, 4000), mic]);
        let g = graph(&build_export(&t, target(Preset::High1080, 4000, 1.0).unwrap(), "h264_amf", "o.mp4").unwrap());
        assert!(g.contains("[2:a:1]") && g.contains("volume=0.500,adelay=2500:all=1[a2]"));
        assert!(g.contains("[a1][a2]amix=inputs=2:duration=longest:normalize=0"));
    }

    #[test]
    fn muted_and_missing_audio_is_skipped() {
        let mut t = timeline(vec![clip("v", "V1", 0, 0, 4000), clip("g", "A1", 0, 0, 4000)]);
        t.tracks[2].muted = true;
        assert!(!graph(&build_export(&t, target(Preset::High1080, 4000, 1.0).unwrap(), "libx264", "o").unwrap()).contains("amix"));
        t.tracks[2].muted = false;
        t.sources[0].audio_streams = 0;
        assert!(!graph(&build_export(&t, target(Preset::High1080, 4000, 1.0).unwrap(), "libx264", "o").unwrap()).contains("amix"));
    }

    #[test]
    fn discord_bitrate_fits_the_limit() {
        for (preset, limit) in [(Preset::Discord10, 10_000_000.0), (Preset::Discord25, 25_000_000.0)] {
            for dur in [5_000, 30_000, 90_000, 180_000] {
                let t = target(preset, dur, 1.0).unwrap();
                let Rate2::Kbps(k) = t.rate else { panic!() };
                assert!((k + t.audio_kbps) as f64 * dur as f64 / 8.0 <= limit);
            }
        }
        assert_eq!(target(Preset::Discord10, 180_000, 1.0).unwrap().height, 480);
        assert!(target(Preset::Discord10, 3_600_000, 1.0).is_err());
    }

    #[test]
    fn empty_timeline_is_an_error() {
        assert!(build_export(&timeline(vec![]), target(Preset::High1080, 1, 1.0).unwrap(), "libx264", "o").is_err());
    }
}
