//! What has to be true before a recording can work, with a fix for each thing that is not.
use super::audio::{self, Kind, DEFAULT};
use crate::{ffmpeg::{self, Probe}, settings::Settings, state::free_gb};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub label: &'static str,
    pub status: Status,
    pub detail: String,
}

fn check(id: &'static str, label: &'static str, status: Status, detail: impl Into<String>) -> Check {
    Check { id, label, status, detail: detail.into() }
}

/// Devices that are present right now, or why they could not be listed.
type Devices = std::result::Result<Vec<String>, String>;

pub fn run(s: &Settings, probe: Result<&Probe, String>) -> Vec<Check> {
    let ids = |k| audio::endpoints(k).map(|l| l.into_iter().map(|e| e.id).collect()).map_err(|e| e.to_string());
    let folder = |p: &str| match std::fs::create_dir_all(p).and_then(|_| tempfile_in(Path::new(p))) {
        Ok(()) => Ok(free_gb(Path::new(p))),
        Err(e) => Err(e.to_string()),
    };
    let folders = [
        ("recordings", "Recordings folder", s.paths.recordings.as_str()),
        ("clips", "Clips folder", s.paths.clips.as_str()),
    ]
    .map(|(id, label, p)| (id, label, p, folder(p)));
    evaluate(s, probe, &ids(Kind::Desktop), &ids(Kind::Mic), &folders)
}

fn tempfile_in(dir: &Path) -> std::io::Result<()> {
    let p = dir.join(format!(".holistic-{}", uuid::Uuid::new_v4()));
    std::fs::write(&p, b"")?;
    std::fs::remove_file(p)
}

type Folder<'a> = (&'static str, &'static str, &'a str, Result<Option<f64>, String>);

fn evaluate(s: &Settings, probe: Result<&Probe, String>, desktop: &Devices, mics: &Devices, folders: &[Folder]) -> Vec<Check> {
    use Status::{Fail, Warn};
    const GOOD: Status = Status::Ok;
    let mut out = vec![];
    match &probe {
        Err(e) => out.push(check("ffmpeg", "FFmpeg", Fail, e.clone())),
        Ok(p) => {
            out.push(check("ffmpeg", "FFmpeg", GOOD, format!("{} at {}", p.version, p.ffmpeg.display())));
            if p.ffprobe.is_none() {
                out.push(check("ffprobe", "ffprobe", Warn, "Missing next to FFmpeg. Recording works, but clips have no length or preview details."));
            }
            let wanted = &s.capture.encoder;
            let name = |id: &str| p.encoders.iter().find(|e| e.id == id && !e.label.is_empty()).map_or(id.to_string(), |e| e.label.clone());
            let used = ffmpeg::resolve_encoder(wanted, p);
            let on_gpu = used.as_deref().is_some_and(ffmpeg::on_gpu);
            // Why the card is not used, if it could be.
            let advice = p.encoders.iter().filter(|_| !on_gpu).find_map(|e| e.problem.as_deref());
            let say = |text: String| [Some(text.as_str()), advice].into_iter().flatten().collect::<Vec<_>>().join(" ");
            out.push(match &used {
                None => check("encoder", "Encoder", Fail, say("No video encoder works here. Update the graphics driver, or use a full FFmpeg build.".into())),
                Some(e) if e == wanted || (wanted == ffmpeg::AUTO && on_gpu) => check("encoder", "Encoder", GOOD, format!("{} passed a test encode", name(e))),
                Some(e) if wanted == ffmpeg::AUTO => check("encoder", "Encoder", Warn, say(format!("No graphics card encoder works here, so the processor does it with {}.", name(e)))),
                Some(e) => check("encoder", "Encoder", Warn, say(format!("{} does not work here, so {} is used.", name(wanted), name(e)))),
            });
            if s.capture.source.starts_with("display:") {
                let fed = |g: &&ffmpeg::Grab| used.as_deref().is_some_and(|e| g.feeds(e));
                let route = p.gpu_grabs.iter().find(fed);
                out.push(if route.is_some_and(|g| *g != ffmpeg::Grab::DdagrabNvenc || s.capture.height == 0) {
                    check("display", "Display capture", GOOD, "Frames stay on the graphics card from capture to encoding")
                } else if p.desktop_duplication {
                    let way_out = match used.as_deref() {
                        _ if route.is_some() => "Set the resolution to Source to avoid that.",
                        Some(e) if e.ends_with("_amf") => "FFmpeg 9.1 or newer avoids that.",
                        Some(e) if e.ends_with("_nvenc") => "That is normal if the display is not connected to the NVIDIA card, as in many laptops.",
                        _ => "An encoder on an AMD or NVIDIA graphics card avoids that.",
                    };
                    check("display", "Display capture", Warn, format!("Works, but frames are copied through system memory, which costs CPU. {way_out}"))
                } else {
                    check("display", "Display capture", Warn, "This FFmpeg lacks ddagrab, so the slower GDI method is used")
                });
            }
        }
    }
    for (id, label, device, found) in [
        ("desktop", "Desktop audio", &s.capture.desktop_audio, desktop),
        ("mic", "Microphone", &s.capture.mic, mics),
    ] {
        out.push(match (device.as_str(), found) {
            ("", _) => check(id, label, GOOD, "Off"),
            (_, Err(e)) => check(id, label, Fail, e.clone()),
            (DEFAULT, Ok(l)) if !l.is_empty() => check(id, label, GOOD, "Follows the Windows default device"),
            (d, Ok(l)) if l.iter().any(|x| x == d) => check(id, label, GOOD, "Connected"),
            _ => check(id, label, Fail, "The device is not connected. Pick another one or turn this track off."),
        });
    }
    for (id, label, path, state) in folders {
        out.push(match state {
            Err(e) => check(id, label, Fail, format!("Cannot write to {path}: {e}")),
            Ok(Some(gb)) if *gb < super::HARD_MIN_FREE_GB => check(id, label, Fail, format!("{gb:.1} GB free in {path}")),
            Ok(Some(gb)) if *gb < s.paths.min_free_gb as f64 => check(id, label, Warn, format!("{gb:.0} GB free in {path}")),
            Ok(Some(gb)) => check(id, label, GOOD, format!("{gb:.0} GB free in {path}")),
            Ok(None) => check(id, label, GOOD, path.to_string()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::EncoderStatus;

    fn probe(works: &[&str], ddagrab: bool) -> Probe {
        Probe {
            ffmpeg: "ffmpeg.exe".into(),
            ffprobe: Some("ffprobe.exe".into()),
            version: "8".into(),
            encoders: works.iter().map(|id| EncoderStatus { id: id.to_string(), label: String::new(), works: true, problem: None }).collect(),
            desktop_duplication: ddagrab,
            gpu_grabs: if ddagrab { vec![ffmpeg::Grab::VsrcAmf] } else { vec![] },
            hybrid_mp4: true,
            input_queue: true,
        }
    }
    fn status(c: &[Check], id: &str) -> Status {
        c.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no {id}")).status
    }

    #[test]
    fn missing_ffmpeg_fails_but_other_checks_still_run() {
        let c = evaluate(&Settings::default(), Err("not found".into()), &Ok(vec!["a".into()]), &Ok(vec![]), &[]);
        assert_eq!(status(&c, "ffmpeg"), Status::Fail);
        assert_eq!(status(&c, "desktop"), Status::Ok);
        assert!(!c.iter().any(|c| c.id == "encoder"));
    }

    #[test]
    fn fallbacks_warn_and_dead_ends_fail() {
        let s = Settings::default();
        let run = |p: &Probe| evaluate(&s, Ok(p), &Ok(vec!["a".into()]), &Ok(vec![]), &[]);
        assert_eq!(status(&run(&probe(&["h264_amf"], true)), "encoder"), Status::Ok);
        let cpu = run(&probe(&["libx264"], false));
        assert_eq!((status(&cpu, "encoder"), status(&cpu, "display")), (Status::Warn, Status::Warn));
        assert_eq!(status(&run(&probe(&[], true)), "encoder"), Status::Fail);
    }

    #[test]
    fn nvidia_cards_pass_and_old_drivers_get_advice() {
        let mut s = Settings::default();
        let run = |s: &Settings, p: &Probe| evaluate(s, Ok(p), &Ok(vec![]), &Ok(vec![]), &[]);
        let detail = |c: &[Check], id: &str| c.iter().find(|c| c.id == id).unwrap().detail.clone();
        let mut p = Probe { gpu_grabs: vec![ffmpeg::Grab::DdagrabNvenc], ..probe(&["h264_nvenc", "libx264"], true) };
        let c = run(&s, &p);
        assert_eq!((status(&c, "encoder"), status(&c, "display")), (Status::Ok, Status::Ok));
        s.capture.height = 720;
        let c = run(&s, &p);
        assert!(status(&c, "display") == Status::Warn && detail(&c, "display").contains("resolution to Source"));
        p.gpu_grabs.clear();
        assert!(detail(&run(&s, &p), "display").contains("laptops"));
        (p.encoders[0].works, p.encoders[0].problem) = (false, Some("Update the driver.".into()));
        let c = run(&s, &p);
        assert!(status(&c, "encoder") == Status::Warn && detail(&c, "encoder").ends_with("libx264. Update the driver."), "{}", detail(&c, "encoder"));
    }

    #[test]
    fn audio_and_folders() {
        let mut s = Settings::default();
        s.capture.mic = "gone".into();
        let folders: [Folder; 3] = [("recordings", "", "p", Ok(Some(0.5))), ("clips", "", "p", Ok(Some(5.0))), ("other", "", "p", Err("denied".into()))];
        let p = probe(&["h264_amf"], true);
        let c = evaluate(&s, Ok(&p), &Ok(vec![]), &Ok(vec!["other".into()]), &folders);
        let got = ["desktop", "mic", "recordings", "clips", "other"].map(|id| status(&c, id));
        assert_eq!(got, [Status::Fail, Status::Fail, Status::Fail, Status::Warn, Status::Fail]);
    }
}
