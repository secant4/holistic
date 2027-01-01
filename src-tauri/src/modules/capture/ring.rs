//! The replay buffer: compressed video only, in memory, cut at keyframes.
//! FFmpeg writes an MPEG-TS stream; this splits it into GOPs (a keyframe and everything up to the next one) and
//! drops the oldest GOP as soon as the time window or the byte limit is passed. A raw 1080p frame is 8 MB and never
//! gets here: a whole second of encoded video is about 1 MB.
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

const PACKET: usize = 188;
const SYNC: u8 = 0x47;
/// FFmpeg's defaults: programme tables, then the first mapped stream, which is always the video.
const PAT: u16 = 0;
const PMT: u16 = 0x1000;
const VIDEO: u16 = 0x100;

struct Gop {
    start: Instant,
    /// Shared with a save in progress, so saving copies nothing and never blocks the capture.
    data: Arc<Vec<u8>>,
}

pub struct Ring {
    window: Duration,
    limit: usize,
    /// Latest PAT and PMT. A clip starts with them, as the GOP itself may not repeat them for a while.
    tables: [Vec<u8>; 2],
    done: VecDeque<Gop>,
    done_bytes: usize,
    /// The GOP being written, once the first keyframe has arrived.
    open: Option<(Instant, Vec<u8>)>,
    /// Start of a packet whose end has not been read yet.
    partial: Vec<u8>,
}

impl Ring {
    pub fn new(window: Duration, limit: usize) -> Self {
        Self { window, limit, tables: Default::default(), done: VecDeque::new(), done_bytes: 0, open: None, partial: Vec::with_capacity(PACKET) }
    }

    pub fn bytes(&self) -> usize {
        self.done_bytes + self.open.as_ref().map_or(0, |(_, d)| d.len())
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    /// How far back a clip saved now would reach.
    pub fn held(&self, now: Instant) -> Duration {
        let first = self.done.front().map(|g| g.start).or(self.open.as_ref().map(|(s, _)| *s));
        first.map_or(Duration::ZERO, |s| now.saturating_duration_since(s))
    }

    pub fn push(&mut self, mut data: &[u8], now: Instant) {
        if !self.partial.is_empty() {
            let take = (PACKET - self.partial.len()).min(data.len());
            self.partial.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.partial.len() < PACKET {
                return;
            }
            let whole = std::mem::take(&mut self.partial);
            self.packet(&whole, now);
        }
        while let Some(at) = data.iter().position(|b| *b == SYNC) {
            data = &data[at..];
            if data.len() < PACKET {
                self.partial.extend_from_slice(data);
                break;
            }
            self.packet(&data[..PACKET], now);
            data = &data[PACKET..];
        }
    }

    fn packet(&mut self, p: &[u8], now: Instant) {
        let pid = u16::from_be_bytes([p[1], p[2]]) & 0x1FFF;
        match pid {
            PAT => self.tables[0] = p.to_vec(),
            PMT => self.tables[1] = p.to_vec(),
            _ => {}
        }
        let starts_unit = p[1] & 0x40 != 0;
        let random_access = p[3] & 0x20 != 0 && p[4] > 0 && p[5] & 0x40 != 0;
        if pid == VIDEO && starts_unit && random_access {
            self.close_gop(now);
        }
        // Until the first keyframe there is nothing a player could decode.
        if let Some((_, d)) = &mut self.open {
            d.extend_from_slice(p);
        }
        self.evict(now);
    }

    fn close_gop(&mut self, now: Instant) {
        let mut size = 0;
        if let Some((start, mut data)) = self.open.take() {
            size = data.len();
            data.shrink_to_fit();
            self.done_bytes += size;
            self.done.push_back(Gop { start, data: Arc::new(data) });
        }
        // Consecutive GOPs are about the same size, so this rarely has to grow.
        self.open = Some((now, Vec::with_capacity(size + size / 8)));
    }

    fn evict(&mut self, now: Instant) {
        loop {
            let next = self.done.get(1).map(|g| g.start).or(self.open.as_ref().map(|(s, _)| *s));
            let covered = next.is_some_and(|s| now.saturating_duration_since(s) >= self.window);
            if !covered && self.bytes() <= self.limit {
                return;
            }
            match self.done.pop_front() {
                Some(g) => self.done_bytes -= g.data.len(),
                None if self.bytes() > self.limit => {
                    // One GOP alone is over the limit. Start again at the next keyframe rather than break the promise.
                    self.open = None;
                    return;
                }
                None => return,
            }
        }
    }

    /// A playable stream from the oldest keyframe up to this moment. Empty while there is no keyframe yet.
    pub fn snapshot(&self) -> Vec<Arc<Vec<u8>>> {
        let Some((_, open)) = &self.open else { return vec![] };
        let tables = Arc::new(self.tables.concat());
        let done = self.done.iter().map(|g| g.data.clone());
        [tables].into_iter().chain(done).chain([Arc::new(open.clone())]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(pid: u16, key: bool, mark: u8) -> Vec<u8> {
        let mut p = vec![mark; PACKET];
        p[0] = SYNC;
        [p[1], p[2]] = (pid | if key { 0x4000 } else { 0 }).to_be_bytes();
        (p[3], p[4], p[5]) = if key { (0x30, 7, 0x40) } else { (0x10, mark, mark) };
        p
    }
    fn gop(mark: u8, packets: usize) -> Vec<u8> {
        (0..packets).flat_map(|i| packet(VIDEO, i == 0, mark)).collect()
    }
    fn ring(seconds: u64, packets: usize) -> Ring {
        Ring::new(Duration::from_secs(seconds), packets * PACKET)
    }
    fn first_marks(r: &Ring) -> Vec<u8> {
        r.snapshot().iter().skip(1).map(|g| g[PACKET - 1]).collect()
    }

    #[test]
    fn starts_at_a_keyframe_with_the_tables_first() {
        let (mut r, t) = (ring(10, 100), Instant::now());
        r.push(&packet(VIDEO, false, 1), t);
        r.push(&packet(PAT, true, 2), t);
        r.push(&packet(PMT, true, 3), t);
        assert!(r.snapshot().is_empty() && r.bytes() == 0);
        r.push(&gop(4, 3), t);
        let out = r.snapshot().iter().flat_map(|g| g.to_vec()).collect::<Vec<_>>();
        let marks: Vec<u8> = out.chunks(PACKET).map(|p| p[PACKET - 1]).collect();
        assert_eq!(marks, [2, 3, 4, 4, 4]);
    }

    #[test]
    fn audio_keyframe_flags_do_not_cut_a_gop() {
        let (mut r, t) = (ring(10, 100), Instant::now());
        r.push(&gop(1, 2), t);
        r.push(&packet(VIDEO + 1, true, 9), t);
        assert_eq!(r.snapshot().len(), 2);
    }

    #[test]
    fn old_gops_leave_once_the_rest_covers_the_window() {
        let (mut r, t) = (ring(6, 1000), Instant::now());
        for i in 0..20u64 {
            r.push(&gop(i as u8, 5), t + Duration::from_secs(i * 2));
            let held = r.held(t + Duration::from_secs(i * 2));
            assert!(held <= Duration::from_secs(8) && (i < 3 || held >= Duration::from_secs(6)), "{i}: {held:?}");
        }
        assert_eq!(first_marks(&r), [16, 17, 18, 19]);
    }

    #[test]
    fn the_byte_limit_always_holds() {
        let (mut r, t) = (ring(600, 20), Instant::now());
        for i in 0..50 {
            for p in gop(i, 7).chunks(PACKET) {
                r.push(p, t);
                assert!(r.bytes() <= r.limit());
            }
        }
        assert_eq!(first_marks(&r), [48, 49]);
        // A single GOP over the limit: nothing is kept, and the next keyframe starts afresh.
        r.push(&gop(60, 30), t);
        assert!(r.bytes() == 0 && r.snapshot().is_empty());
        r.push(&gop(61, 4), t);
        assert_eq!(first_marks(&r), [61]);
    }

    #[test]
    fn reads_of_any_size_give_the_same_result() {
        let t = Instant::now();
        let data: Vec<u8> = (0..6).flat_map(|i| gop(i, 9)).collect();
        let mut whole = ring(60, 1000);
        whole.push(&data, t);
        for size in [1, 100, 187, 189, 500] {
            let mut r = ring(60, 1000);
            data.chunks(size).for_each(|c| r.push(c, t));
            assert_eq!(r.snapshot(), whole.snapshot(), "{size}");
        }
    }

    #[test]
    fn a_save_in_progress_survives_eviction() {
        let (mut r, t) = (ring(600, 20), Instant::now());
        r.push(&gop(1, 7), t);
        r.push(&gop(2, 7), t);
        let clip = r.snapshot();
        for i in 3..20 {
            r.push(&gop(i, 7), t);
        }
        assert_eq!(clip[1][PACKET - 1], 1);
        assert!(!first_marks(&r).contains(&1));
    }
}
