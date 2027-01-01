//! Native audio for FFmpeg, which has no way to record what Windows is playing.
//! Each source is a thread that reads WASAPI (loopback for desktop sound) and writes 48 kHz stereo floats to a
//! private named pipe. Loopback delivers nothing during silence, so gaps are filled using device timestamps;
//! every track therefore stays in step with the picture and with the other track.
use crate::error::{AppError, Result};
use serde::Serialize;
use std::{
    fs::File,
    io::Write,
    os::windows::io::FromRawHandle,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, OnceLock,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::{
    core::{HSTRING, PWSTR},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{ERROR_PIPE_CONNECTED, HANDLE},
        Media::Audio::*,
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_OUTBOUND},
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, StructuredStorage::PropVariantToStringAlloc,
                CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT},
        },
    },
};

pub const RATE: i64 = 48_000;
const FRAME_BYTES: usize = 8; // two 32-bit floats
const HNS_PER_SEC: i64 = 10_000_000;
/// Smaller timing differences are normal jitter; correcting them would only add clicks.
const TOLERANCE: i64 = RATE / 50;
/// Silence is written this far behind real time, so a late packet still finds its place free.
const LAG: i64 = RATE / 10;

/// Selects the current Windows default, and follows it when it changes.
pub const DEFAULT: &str = "default";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Desktop,
    Mic,
}

#[derive(Debug, Clone, Serialize)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
}

/// Keeps one track on the shared clock. Positions are frames since the start of the recording.
struct Aligner {
    start_hns: i64,
    written: i64,
}

impl Aligner {
    fn position(&self, hns: i64) -> i64 {
        (hns - self.start_hns) * RATE / HNS_PER_SEC
    }

    /// For a packet captured at `at`: frames of silence to insert, then frames of the packet to skip.
    fn packet(&mut self, at: Option<i64>, frames: i64) -> (i64, i64) {
        let off = at.map_or(0, |t| self.position(t) - self.written);
        let pad = if off > TOLERANCE { off } else { 0 };
        let skip = if off < -TOLERANCE { (-off).min(frames) } else { 0 };
        self.written += pad + frames - skip;
        (pad, skip)
    }

    /// Silence needed so FFmpeg never waits for a track on which nothing is playing.
    fn idle(&mut self, now: i64) -> i64 {
        let pad = (self.position(now) - LAG - self.written).max(0);
        self.written += pad;
        pad
    }
}

fn now_hns() -> i64 {
    let (mut t, mut f) = (0, 1);
    unsafe {
        let _ = QueryPerformanceCounter(&mut t);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (t as i128 * HNS_PER_SEC as i128 / f as i128) as i64
}

fn win(e: windows::core::Error) -> AppError {
    AppError::msg(e.message())
}

/// COM for the current thread, released on drop.
struct Com(bool);
impl Com {
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

unsafe fn take_string(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn flow(kind: Kind) -> EDataFlow {
    match kind {
        Kind::Desktop => eRender,
        Kind::Mic => eCapture,
    }
}

fn default_id(kind: Kind) -> Option<String> {
    unsafe {
        let d = enumerator().ok()?.GetDefaultAudioEndpoint(flow(kind), eConsole).ok()?;
        Some(take_string(d.GetId().ok()?))
    }
}

/// Connected devices. An empty list means Windows has none of that kind.
pub fn endpoints(kind: Kind) -> Result<Vec<Endpoint>> {
    let _com = Com::new();
    let list = || unsafe {
        let all = enumerator()?.EnumAudioEndpoints(flow(kind), DEVICE_STATE_ACTIVE)?;
        (0..all.GetCount()?)
            .map(|i| {
                let d = all.Item(i)?;
                let name = d.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?;
                Ok(Endpoint { id: take_string(d.GetId()?), name: take_string(PropVariantToStringAlloc(&name)?) })
            })
            .collect::<windows::core::Result<Vec<_>>>()
    };
    list().map_err(win)
}

struct Client {
    id: String,
    audio: IAudioClient,
    capture: IAudioCaptureClient,
}

impl Client {
    fn open(kind: Kind, device: &str) -> windows::core::Result<Self> {
        unsafe {
            let all = enumerator()?;
            let d = match device {
                DEFAULT => all.GetDefaultAudioEndpoint(flow(kind), eConsole)?,
                id => all.GetDevice(&HSTRING::from(id))?,
            };
            let audio: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
                nChannels: 2,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * FRAME_BYTES as u32,
                nBlockAlign: FRAME_BYTES as u16,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            // Windows converts whatever the device runs at to the format above.
            let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if kind == Kind::Desktop {
                flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }
            audio.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, HNS_PER_SEC / 2, 0, &format, None)?;
            let capture = audio.GetService()?;
            Ok(Self { id: take_string(d.GetId()?), audio, capture })
        }
    }

    /// Append everything the device has ready to `out`, in its proper place on the timeline.
    fn drain(&self, align: &mut Aligner, out: &mut Vec<u8>) -> windows::core::Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags, mut at) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut at))?;
                let has = |f: _AUDCLNT_BUFFERFLAGS| flags & f.0 as u32 != 0;
                let time = (!has(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR)).then_some(at as i64);
                let (pad, skip) = align.packet(time, frames as i64);
                silence(out, pad);
                if has(AUDCLNT_BUFFERFLAGS_SILENT) {
                    silence(out, frames as i64 - skip);
                } else {
                    let bytes = std::slice::from_raw_parts(data as *const u8, frames as usize * FRAME_BYTES);
                    out.extend_from_slice(&bytes[skip as usize * FRAME_BYTES..]);
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

fn silence(out: &mut Vec<u8>, frames: i64) {
    out.resize(out.len() + frames as usize * FRAME_BYTES, 0);
}

/// The instant all tracks of one recording count from: when FFmpeg opens its first audio input, which it does
/// right after grabbing the first picture.
pub type SharedStart = Arc<OnceLock<i64>>;

pub struct Feed {
    pub title: &'static str,
    pub pipe: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Feed {
    /// Opens the device and the pipe, and reports a device that cannot be used right away.
    pub fn start(kind: Kind, device: &str, title: &'static str, start: SharedStart) -> Result<Self> {
        let pipe = format!(r"\\.\pipe\holistic-{}", uuid::Uuid::new_v4());
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let (name, device, stopped) = (pipe.clone(), device.to_string(), stop.clone());
        let thread = std::thread::spawn(move || {
            let _com = Com::new();
            let opened = Client::open(kind, &device).map_err(win).and_then(|c| Ok((c, create_pipe(&name)?)));
            match opened {
                Ok((client, handle)) => {
                    let _ = tx.send(Ok(()));
                    pump(kind, &device, client, handle, &start, &stopped);
                }
                Err(e) => drop(tx.send(Err(e))),
            }
        });
        let opened = rx.recv().unwrap_or_else(|_| Err(AppError::msg("audio thread stopped")));
        opened.map_err(|e| AppError::msg(format!("{title} audio is not available: {e}")))?;
        Ok(Self { title, pipe, stop, thread: Some(thread) })
    }
}

impl Drop for Feed {
    /// Runs after FFmpeg has gone, so a blocked write has already failed. Opening the pipe releases a thread
    /// that is still waiting for FFmpeg to connect.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = File::open(&self.pipe);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn create_pipe(name: &str) -> Result<HANDLE> {
    let h = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name),
            PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            1 << 20,
            0,
            0,
            None,
        )
    };
    if h.is_invalid() { Err(std::io::Error::last_os_error().into()) } else { Ok(h) }
}

fn pump(kind: Kind, device: &str, client: Client, pipe: HANDLE, start: &OnceLock<i64>, stop: &AtomicBool) {
    // The file owns the handle from here on.
    let mut sink = unsafe { File::from_raw_handle(pipe.0 as _) };
    let connected = unsafe { ConnectNamedPipe(pipe, None) };
    if connected.is_err_and(|e| e.code() != ERROR_PIPE_CONNECTED.to_hresult()) {
        return;
    }
    let mut align = Aligner { start_hns: *start.get_or_init(now_hns), written: 0 };
    let run = |c: Client| unsafe { c.audio.Start() }.ok().map(|_| c);
    let mut client = run(client);
    let mut checked = Instant::now();
    let mut out = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        out.clear();
        if client.as_ref().is_some_and(|c| c.drain(&mut align, &mut out).is_err()) {
            client = None; // unplugged or reconfigured
        }
        if checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            // Headset plugged in mid-game: move to the new default device. The gap becomes silence.
            let moved = device == DEFAULT && client.as_ref().is_some_and(|c| default_id(kind).is_some_and(|id| id != c.id));
            if client.is_none() || moved {
                client = Client::open(kind, device).ok().and_then(run);
            }
        }
        silence(&mut out, align.idle(now_hns()).min(RATE * 10));
        if sink.write_all(&out).is_err() {
            return; // FFmpeg closed its end
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 10_000; // hns
    fn aligner() -> Aligner {
        Aligner { start_hns: 1000 * MS, written: 0 }
    }

    #[test]
    fn steady_packets_pass_through_despite_jitter() {
        let mut a = aligner();
        for i in 0..100 {
            let jitter = if i % 2 == 0 { 3 * MS } else { -3 * MS };
            assert_eq!(a.packet(Some((1000 + i * 10) * MS + jitter), 480), (0, 0));
        }
        assert_eq!(a.written, 48_000);
    }

    #[test]
    fn sound_after_silence_lands_where_it_was_played() {
        let mut a = aligner();
        assert_eq!(a.idle(3000 * MS), 96_000 - LAG);
        assert_eq!(a.packet(Some(2990 * MS), 480), (LAG - 480, 0));
        assert_eq!(a.written, 96_000);
        assert_eq!(a.idle(3010 * MS), 0);
    }

    #[test]
    fn sound_from_before_the_start_is_dropped() {
        let mut a = aligner();
        assert_eq!(a.packet(Some(900 * MS), 480), (0, 480));
        assert_eq!(a.packet(Some(1000 * MS), 480), (0, 0));
        assert_eq!(a.packet(None, 480), (0, 0));
        assert_eq!(a.written, 960);
    }

    #[test]
    fn a_fast_device_clock_is_reined_in() {
        let mut a = aligner();
        // Each 10 ms packet carries one frame too many.
        for i in 0..6000 {
            a.packet(Some((1000 + i * 10) * MS), 481);
        }
        assert!((a.written - 60 * RATE).abs() <= TOLERANCE + 481, "{}", a.written);
    }
}
