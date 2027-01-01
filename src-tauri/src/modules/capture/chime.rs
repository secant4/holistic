//! The sound that confirms a clip. Made here rather than in the page, because the window is usually gone while a game
//! runs. Two rising bell notes, computed when needed and freed after playing.
use std::f32::consts::TAU;
use windows::{
    core::PCWSTR,
    Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC},
};

const RATE: u32 = 44_100;
const SECONDS: f32 = 0.7;
/// Start in seconds, pitch in Hz, loudness.
const NOTES: [(f32, f32, f32); 3] = [(0.0, 987.77, 0.75), (0.09, 1479.98, 1.0), (0.09, 2959.96, 0.16)];

fn samples() -> Vec<f32> {
    let count = (RATE as f32 * SECONDS) as usize;
    let bell = |t: f32, f: f32| {
        // Higher overtones fade sooner, which is what makes it sound struck rather than beeped.
        let tone = |ratio: f32, level: f32, decay: f32| level * (TAU * f * ratio * t).sin() * (-decay * t).exp();
        (t / 0.003).min(1.0) * (tone(1.0, 1.0, 8.5) + tone(2.0, 0.32, 15.0) + tone(3.01, 0.12, 26.0))
    };
    let mut out: Vec<f32> = (0..count)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let end = ((SECONDS - t) / 0.08).clamp(0.0, 1.0);
            end * NOTES.iter().filter(|(start, ..)| t >= *start).map(|(start, f, level)| level * bell(t - start, *f)).sum::<f32>()
        })
        .collect();
    let peak = out.iter().fold(0.0f32, |p, s| p.max(s.abs()));
    out.iter_mut().for_each(|s| *s /= peak);
    out
}

fn wav(volume: f32) -> Vec<u8> {
    let data: Vec<u8> = samples().iter().flat_map(|s| ((s * volume.clamp(0.0, 1.0) * 0.6 * i16::MAX as f32) as i16).to_le_bytes()).collect();
    let mut w = Vec::with_capacity(44 + data.len());
    w.extend(b"RIFF");
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes())); // PCM, mono
    w.extend([RATE, RATE * 2].iter().flat_map(|v| v.to_le_bytes()));
    w.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    w
}

/// Returns at once. `volume` runs from 0 to 1.
pub fn play(volume: f32) {
    std::thread::spawn(move || {
        let sound = wav(volume);
        // Waits for the end, so the memory outlives the playback.
        let _ = unsafe { PlaySoundW(PCWSTR(sound.as_ptr() as *const u16), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chime_is_valid_short_and_never_clips() {
        let w = wav(1.0);
        assert_eq!((&w[..4], &w[8..16], &w[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        let s: Vec<i16> = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap();
        assert!((15_000..22_000).contains(&peak), "{peak}");
        // No click at either end.
        assert!(s[..4].iter().chain(&s[s.len() - 4..]).all(|v| v.abs() < 1500));
        assert!(wav(0.0)[44..].iter().all(|b| *b == 0));
    }
}
