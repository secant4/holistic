//! Timeline model and math. `src/modules/editor/timeline.ts` implements the same rules for the UI;
//! both are checked against `fixtures/timeline-cases.json` so they cannot drift apart.
// The UI edits locally and the exporter only validates, so the edit functions are the tested
// reference for the TypeScript port rather than code the app calls.
#![cfg_attr(not(test), allow(dead_code))]

use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Shortest clip an edit may leave behind (about one frame at 30 fps).
pub const MIN_CLIP_MS: i64 = 33;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    pub source_id: String,
    pub track_id: String,
    pub timeline_start_ms: i64,
    pub source_in_ms: i64,
    pub source_out_ms: i64,
    pub volume: f64,
    pub muted: bool,
    pub locked: bool,
    /// Which audio stream of the source this clip plays (audio tracks only).
    #[serde(default)]
    pub audio_stream: u32,
    /// Clips sharing a link move, split and trim together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_id: Option<String>,
}

impl Clip {
    pub fn len_ms(&self) -> i64 {
        self.source_out_ms - self.source_in_ms
    }
    pub fn end_ms(&self) -> i64 {
        self.timeline_start_ms + self.len_ms()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Video,
    Audio,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub kind: TrackKind,
    pub name: String,
    pub muted: bool,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub path: String,
    pub duration_ms: i64,
    pub audio_streams: u32,
    #[serde(default)]
    pub proxy_path: Option<String>,
}

/// Tracks are listed bottom to top: later video tracks cover earlier ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub tracks: Vec<Track>,
    pub clips: Vec<Clip>,
    pub sources: Vec<Source>,
}

pub fn overlaps(a: &Clip, b: &Clip) -> bool {
    a.track_id == b.track_id && a.timeline_start_ms < b.end_ms() && b.timeline_start_ms < a.end_ms()
}

/// Split at a timeline position. None if that would leave a sliver or misses the clip.
pub fn split(c: &Clip, at_ms: i64, right_id: &str) -> Option<(Clip, Clip)> {
    if at_ms - c.timeline_start_ms < MIN_CLIP_MS || c.end_ms() - at_ms < MIN_CLIP_MS {
        return None;
    }
    let cut = c.source_in_ms + at_ms - c.timeline_start_ms;
    let left = Clip { source_out_ms: cut, ..c.clone() };
    let right = Clip { id: right_id.into(), timeline_start_ms: at_ms, source_in_ms: cut, ..c.clone() };
    Some((left, right))
}

/// Drag the left edge. Limited by the source start, the timeline start and the minimum length.
pub fn trim_start(c: &Clip, new_start_ms: i64) -> Clip {
    let lo = (c.timeline_start_ms - c.source_in_ms).max(0);
    let start = new_start_ms.min(c.end_ms() - MIN_CLIP_MS).max(lo);
    Clip {
        timeline_start_ms: start,
        source_in_ms: c.source_in_ms + start - c.timeline_start_ms,
        ..c.clone()
    }
}

/// Drag the right edge. Limited by the source length and the minimum length.
pub fn trim_end(c: &Clip, new_end_ms: i64, source_duration_ms: i64) -> Clip {
    let hi = c.timeline_start_ms + source_duration_ms - c.source_in_ms;
    let end = new_end_ms.max(c.timeline_start_ms + MIN_CLIP_MS).min(hi);
    Clip { source_out_ms: c.source_in_ms + end - c.timeline_start_ms, ..c.clone() }
}

/// Nearest snap point within the threshold (earliest wins a tie), else the input.
pub fn snap(t: i64, points: &[i64], threshold: i64) -> i64 {
    points
        .iter()
        .copied()
        .filter(|p| (p - t).abs() <= threshold)
        .min_by_key(|p| ((p - t).abs(), *p))
        .unwrap_or(t)
}

impl Timeline {
    pub fn duration_ms(&self) -> i64 {
        self.clips.iter().map(Clip::end_ms).max().unwrap_or(0)
    }

    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    /// The UI keeps these true; the exporter refuses to trust it.
    pub fn validate(&self) -> Result<()> {
        let tracks: HashSet<_> = self.tracks.iter().map(|t| t.id.as_str()).collect();
        for (i, c) in self.clips.iter().enumerate() {
            let src = self
                .source(&c.source_id)
                .ok_or_else(|| AppError::msg(format!("Clip {} has no source", c.id)))?;
            if !tracks.contains(c.track_id.as_str()) {
                return Err(AppError::msg(format!("Clip {} is on an unknown track", c.id)));
            }
            if c.timeline_start_ms < 0 || c.source_in_ms < 0 || c.len_ms() <= 0 || c.source_out_ms > src.duration_ms {
                return Err(AppError::msg(format!("Clip {} has an invalid range", c.id)));
            }
            if !(0.0..=4.0).contains(&c.volume) {
                return Err(AppError::msg(format!("Clip {} has an invalid volume", c.id)));
            }
            if self.clips[i + 1..].iter().any(|o| overlaps(c, o)) {
                return Err(AppError::msg(format!("Clip {} overlaps another clip", c.id)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn clip(id: &str, track: &str, start: i64, src_in: i64, src_out: i64) -> Clip {
        Clip {
            id: id.into(),
            source_id: "s".into(),
            track_id: track.into(),
            timeline_start_ms: start,
            source_in_ms: src_in,
            source_out_ms: src_out,
            volume: 1.0,
            muted: false,
            locked: false,
            audio_stream: 0,
            link_id: None,
        }
    }

    #[derive(Deserialize)]
    struct Span {
        start: i64,
        #[serde(rename = "in")]
        src_in: i64,
        out: i64,
    }
    impl Span {
        fn clip(&self) -> Clip {
            clip("c", "V1", self.start, self.src_in, self.out)
        }
        fn is(&self, c: &Clip) -> bool {
            (self.start, self.src_in, self.out) == (c.timeline_start_ms, c.source_in_ms, c.source_out_ms)
        }
    }

    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "camelCase")]
    enum Case {
        Split { clip: Span, at: i64, expect: Option<(Span, Span)> },
        TrimStart { clip: Span, to: i64, expect: Span },
        #[serde(rename_all = "camelCase")]
        TrimEnd { clip: Span, to: i64, source_duration: i64, expect: Span },
        Overlap { clip: Span, other: Span, expect: bool },
        Snap { t: i64, points: Vec<i64>, threshold: i64, expect: i64 },
    }

    #[test]
    fn shared_fixture_cases() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../../fixtures/timeline-cases.json")).unwrap();
        assert!(cases.len() > 10);
        for (i, case) in cases.iter().enumerate() {
            let ok = match case {
                Case::Split { clip, at, expect } => match (split(&clip.clip(), *at, "r"), expect) {
                    (None, None) => true,
                    (Some((l, r)), Some((el, er))) => el.is(&l) && er.is(&r),
                    _ => false,
                },
                Case::TrimStart { clip, to, expect } => expect.is(&trim_start(&clip.clip(), *to)),
                Case::TrimEnd { clip, to, source_duration, expect } => {
                    expect.is(&trim_end(&clip.clip(), *to, *source_duration))
                }
                Case::Overlap { clip, other, expect } => overlaps(&clip.clip(), &other.clip()) == *expect,
                Case::Snap { t, points, threshold, expect } => snap(*t, points, *threshold) == *expect,
            };
            assert!(ok, "fixture case {i} failed");
        }
    }

    pub fn timeline(clips: Vec<Clip>) -> Timeline {
        let track = |id: &str, kind| Track { id: id.into(), kind, name: id.into(), muted: false, locked: false };
        Timeline {
            tracks: vec![
                track("V1", TrackKind::Video),
                track("V2", TrackKind::Video),
                track("A1", TrackKind::Audio),
                track("A2", TrackKind::Audio),
            ],
            clips,
            sources: vec![Source {
                id: "s".into(),
                path: "C:\\in put\\a.mp4".into(),
                duration_ms: 10_000,
                audio_streams: 2,
                proxy_path: None,
            }],
        }
    }

    #[test]
    fn validation_rejects_bad_timelines() {
        assert!(timeline(vec![clip("a", "V1", 0, 0, 1000), clip("b", "V1", 1000, 0, 1000)]).validate().is_ok());
        assert!(timeline(vec![clip("a", "V1", 0, 0, 1000), clip("b", "V1", 999, 0, 1000)]).validate().is_err());
        assert!(timeline(vec![clip("a", "V1", 0, 0, 10_001)]).validate().is_err());
        assert!(timeline(vec![clip("a", "nope", 0, 0, 100)]).validate().is_err());
        assert_eq!(timeline(vec![clip("a", "V1", 500, 0, 1000)]).duration_ms(), 1500);
    }
}
