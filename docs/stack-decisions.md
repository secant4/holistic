# Stack decisions

## Choices

| Area | Choice | Why |
| --- | --- | --- |
| Shell | Tauri 2, WebView2 | One Rust process plus the system WebView. No bundled browser or Node runtime. |
| UI | React 19, TypeScript, Tailwind 4, Zustand | Each module view is a separate chunk, mounted only while it is open. |
| Storage | SQLite through `rusqlite` (bundled) | One file, WAL mode, versioned migrations in `src-tauri/src/db/migrations`. |
| Media | FFmpeg as a child process | Crashes and codec bugs stay outside the app, and no native encoder code to maintain. |
| Toolchain | `stable-x86_64-pc-windows-msvc` | Pinned in `rust-toolchain.toml` because Tauri needs the MSVC ABI. |

## Native dependencies

| Dependency | Needed for | If it is missing |
| --- | --- | --- |
| WebView2 runtime | The window | Part of Windows 11. The installer fetches it if absent. |
| VS 2022 Build Tools and a Windows SDK | Building only | The build fails. |
| `ffmpeg.exe` and `ffprobe.exe` | Capture, export, proxies, thumbnails, trimming, metadata | Capture shows a pre-flight check that can install it. Snapback still indexes files, without duration or codec, and fills those in later. |
| AMD AMF (GPU driver) | `h264_amf`, `hevc_amf` | NVIDIA's encoder, else `libx264`, then `h264_mf`. |
| NVIDIA NVENC (GPU driver; 610 or newer for FFmpeg 9.1, 570 for 7.1.1) | `h264_nvenc`, `hevc_nvenc` | AMD's encoder, else `libx264`, then `h264_mf`. An outdated driver is named in Settings and in the pre-flight check. |
| AMD capture (`vsrc_amf`, `vpp_amf` in FFmpeg) | Replay buffer without copies | Desktop Duplication takes over. |
| Desktop Duplication (`ddagrab`) | Display capture | Displays are captured through GDI (`gdigrab`) instead, which is slower. |
| Win32 | Source list, foreground program name, job objects | Always present. |
| `hidapi` (`hid` Cargo feature, on by default, pure-Rust backend) | Listing USB mice and keyboards | The Devices panel says the adapter is not in this build. |
| Windows HID functions (same feature) | Battery and settings of known mice and keyboards | Only levels that Windows has are shown. |
| `tauri-plugin-updater`, `tauri-plugin-process` | Looking for updates and installing them | Settings says that the check did not work. Installing by hand always works. |
| OpenRGB with its SDK server | Setting the color of a profile | DeskCtrl says that OpenRGB does not answer. |

FFmpeg is not bundled. Holistic looks at the path in Settings, then `bin\` beside the program, then PATH, including the saved PATH in the
registry, so a fresh install is found without a restart.
FFmpeg 9.1 or newer is recommended, as it can capture and encode without leaving the GPU. 7.1 works, and like 9.1 it writes MP4
files that survive a crash (`hybrid_fragmented`).

## Design notes

**Encoder detection.** FFmpeg lists encoders it was compiled with, not ones that work. Holistic encodes five
frames with each and trusts only that result.

**Which encoder.** `auto` is the default. If a route without copies leads to AMD's or NVIDIA's encoder, that one is used, because the
display is connected to that card. Otherwise it is NVIDIA first, as AMD may be no more than the graphics inside the processor. The test
encodes with the flags of a real capture, so a card that knows the encoder but not one of the flags counts as not working.

**Audio.** FFmpeg cannot record what Windows plays, so `audio.rs` reads WASAPI itself (loopback for desktop sound) and
sends each source to FFmpeg through its own named pipe as 48 kHz stereo floats. Loopback delivers nothing during
silence; device timestamps decide where sound goes and silence fills the rest, so tracks cannot drift. "Windows
default" follows device changes during a recording. Most players play only the first track, desktop sound.

**GPU frames.** `Grab` in `ffmpeg.rs` lists the routes, cheapest first, and the probe tries them with real frames:

| Route | Used for | CPU | FFmpeg memory |
| --- | --- | --- | --- |
| `vsrc_amf` | Replay buffer | 0.4-0.7% | 26-31 MB |
| `ddagrab` + `vpp_amf` | Recordings, or replay with the pointer | 0.2-0.4% | 38 MB |
| `ddagrab` into NVENC | Recordings and replay on NVIDIA, at the size of the display | not measured | |
| `ddagrab` through system memory | Older FFmpeg, other encoders, NVIDIA with a smaller size | 4.6% | 79 MB |
| `gdigrab` | Windows, or no Desktop Duplication | highest | |

Measured at 1080p60 on a desktop PC with an AMD graphics card. `vsrc_amf` allows one capture at a time and leaves out the mouse
pointer, so the replay buffer gets it and recordings do not. `ddagrab` straight into an AMF encoder fails; `vpp_amf`
in between converts on the GPU, with the colours spelled out because AMF otherwise tags some results as full-range RGB.
If a route fails to start, the next one is tried.

NVENC takes the frames of `ddagrab` as they are, converts the colours itself (BT.601, and says so in the file) and always has the pointer.
It cannot resize. FFmpeg's `scale_d3d11` could, but it does not say which colours it makes and fails on the AMD card here, so a smaller size
goes through system memory. That route spells out BT.709, as FFmpeg otherwise makes BT.601 without saying so. `-delay 0` makes NVENC hand
out every frame at once; it would otherwise keep a few, and a clip would end before the key press.

**FFmpeg versions.** FFmpeg 9 refuses to start when an input gets `-thread_queue_size`, while 7.1 profits from it. The
probe tries such options instead of comparing version numbers, as builds from git have none.

**Replay buffer.** FFmpeg writes MPEG-TS to a pipe and `ring.rs` keeps it in memory, cut at keyframes two seconds
apart. The oldest stretch goes as soon as the rest covers the chosen time, or as soon as the byte limit is passed, so
the limit always holds and a clip may turn out shorter than asked; the Capture page says by how much. Nothing touches
the disk until a save, which pipes the ring through `-c copy` (about 0.1 s). A game that changes the resolution ends
the capture, so it is restarted up to five times. Recording and the buffer are separate FFmpeg processes and encode
twice.

**FFmpeg's memory.** Loading the graphics driver and encoder takes about 40 MB whatever the settings, and a running capture
touches about 5 MB of it. Four seconds after the start the rest is handed back to Windows, once (no dropped frames in
testing). It stays reserved in the page file, so the "commit size" does not shrink.

**Tray.** Closing the window destroys it, including the WebView2 processes, which cost several times what the replay
engine does. `tray.rs` builds it again on demand. While a capture runs, a window that has been minimised or covered by a
fullscreen program for ten seconds is closed the same way. Creating a window must not happen inside an event handler:
WebView2 would wait for the thread it blocks.

**Starting with Windows.** `autostart.rs` keeps one value under the user's `Run` key, with `--tray`, so no window and no WebView2 process is
made at sign-in. The value itself decides, not the saved setting: whoever deletes it elsewhere does not get it back, and only a path that no
longer exists is corrected. The replay buffer has its own switch. Right after signing in, a graphics driver, a display or a USB microphone may
be missing, so `arm_on_start` looks five times within 65 s, and at first waits for the chosen encoder instead of settling for the processor.
If it still fails, the window opens and says why. The updater hands the old program's arguments to the new one, so `update.rs` leaves a note
that the next start needs its window.

**Game or desktop.** While a capture runs, the program in front is looked at once a second. A clip counts as a game clip when a
game was in front for at least a fifth of it. Games are known by a store's library folder, a short list of titles, engine files next to
the program, or the list Windows keeps for its Game Bar. Anything else stays "unknown" instead of guessing.

**Clip confirmation.** Rust plays the chime and draws the banner, so both work with the window gone. The banner is a layered window
without focus or clicks, and it is excluded from capture. The chime is ordinary sound, so a running recording of the desktop sound has it.

**Interface sounds.** Short buffers are computed once and played through a fixed set of gain nodes, so a key press allocates next to nothing.
The engine loads with the first click and lets go of the audio device after 8 s of quiet.

**Library updates.** `notify` reports changed files and only those are indexed. A recording in progress is skipped and
indexed once it is finished.

**Quick trim.** A worker thread copies the streams into a `.part.mp4`, which the library ignores, then renames it and indexes
that one file. Trims run one at a time. `snapback://trim` carries progress, so the UI can leave Snapback meanwhile.

**Child processes.** All of them belong to a job object that Windows closes with the app, so a crash cannot leave
FFmpeg recording in the background.

**Policy.** `src-tauri/src/eco.rs` is a pure function from settings, window state and the open module to a `Policy`.
Workers read the policy, sleep on its watch channel when they have nothing to do, and never check Eco Mode themselves.

**Timeline math exists twice.** The UI needs it on every pointer move and the exporter must not trust the UI.
Both sides run `fixtures/timeline-cases.json`.

**IPC.** `src/lib/ipc.ts` is the whole contract. It is written by hand, so a change to a Rust struct needs a matching
change there. The webview has no file system or shell permission. Besides typed commands it can only show file pickers, install signed
updates and open pages below `github.com/secant4/holistic`.

**Updates.** `latest.json` in the newest GitHub release names the version, the installer and its signature. The plugin compares versions,
verifies the signature with the public key in `tauri.conf.json`, and `requireSignedVersion` refuses an old installer that is announced as
a new one. `update.rs` first makes sure that no recording, export or trim is running, because the plugin ends the process when the installer
starts. The installer keeps the folder Holistic is in and opens it again. The plugin uses the TLS of Windows, like the rest of the program.

**Problem reports.** `src/lib/report.ts` builds a link to a GitHub form and is the only place that decides what is in it. Links stay below
2000 characters, which Windows passes on reliably. Labels are in the forms: in a link they show an error page to everyone without write access.

**Crash reports.** `src-tauri/src/crash` answers two questions after the fact: what went down, and why.

- `journal.rs` writes `session.log`: one line before each step that could go wrong (testing an encoder, starting a capture, asking a device),
  flushed to the disk, because after a blue screen nothing else is left. An idle Holistic writes nothing. No paths, names or titles go in.
- At the next start `judge` compares it with Windows' event log: Kernel-Power 41 (stop code), EventLog 6008 (last sign of life), Display 4101
  and `LiveKernelEvent` (driver resets), WHEA (hardware), Application Error 1000, and Kernel-General 13 or Winlogon 7002 for an ordinary end.
  The log is only read if the last run did not end well or captured something, and when Settings lists the crashes (about half a second).
- Event ids are not unique, so each is matched with its provider. Windows repeats a `LiveKernelEvent` for weeks (576 times for one on the
  test PC), so the time comes from the name of its dump.
- `src/lib/crash.ts` has all the wording and decides what a report contains. It names a cause only where Windows does.
- After a crash of the PC or the driver during a capture, `arm_on_start` skips one start. Otherwise a PC that crashes from capturing would do
  so at each sign-in, before anybody could read why.
- Reports are links, as for other problems. Sending them without a click would need a GitHub token inside a public program.
- If WebView2 itself fails, `webview.rs` notes it and builds the window again, at most once a minute.

**Telemetry.** Modules share a process, so CPU and memory per module cover only their FFmpeg children. The Snapback budget is the
core process plus the capture's FFmpeg. Memory is the private working set, as in Task Manager: the plain working set counts
shared system pages once per process. Nothing is sampled while the window is gone.

**Offline offers.** If the first refresh ever fails on every source, Froobies shows four always-free games marked as
built in. They vanish once any source answers.

**Device engine.** `modules/deskctrl/engine` talks to mice and keyboards. `table.json` says which adapter speaks to which model and what
it may do; each adapter implements `PeripheralDriver`; `gate` refuses whatever the table does not allow before anything is sent. Only
`wire.rs` sends, and a test checks that. It opens just the matching collection instead of using `hidapi`, which opens every HID device on
the PC, keyboards included, to build its list. Table, registry and devices are read when DeskCtrl first asks, never at start.

**Protocol sources.** The adapters were written for Holistic from what these projects document; no code was copied:
[OpenRazer](https://github.com/openrazer/openrazer), [Solaar](https://github.com/pwr-Solaar/Solaar),
[Wooting RGB SDK](https://github.com/WootingKb/wooting-rgb-sdk),
[Wooting Profile Switcher](https://github.com/ShayBox/Wooting-Profile-Switcher),
[Wireless Device Battery Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) and the
[OpenRGB SDK description](https://github.com/CalcProgrammer1/OpenRGB/blob/master/Documentation/OpenRGBSDK.md).

## Native hooks to enable next

1. **Windows Graphics Capture** as a second `CaptureBackend`: real window capture for games, no GDI.

## Known limits

- **Desktop sound is the whole mix.** Game and voice chat are not separated; that needs per-process loopback.
- **Window capture uses GDI.** GPU-drawn windows (games, browsers) can record black or as a
  still image; record the display instead. The "Game hook" source is a
  placeholder.
- **Replays leave out the mouse pointer** on the lightest route. A switch in Capture picks the one that shows it.
- **Long or sharp replays need memory.** 30 s at 10 Mbps take about 46 MB; 120 s take about 172 MB and need a higher limit.
- **The editor draws no waveforms.** Audio clips are plain blocks.
- **Display numbers** follow Win32 order for labels and DXGI order for capture. They normally agree, but can differ
  with several GPUs.
- **Most device adapters were never tried on real hardware.** Reading works on a Razer Viper V3 Pro with its receiver. Everything else,
  including every change of a setting, was only tested against simulated devices.
- **The AULA F75 HE has no readable battery level.** Its standard reports have none, and the one private report that can be read stays all
  zero until AULA's software sends a command. `Probe HID` shows that, so the level can be added if a later firmware offers one.
- **List USB devices opens every USB input device for a moment** to read its name, without read or write access. That is how `hidapi` works,
  and why it only runs on a click.
- **How much the glass opacity shows depends on Windows.** Liquid Glass and Midnight Aurora use Acrylic, which shows what is behind the
  window. Frosted Slate, Nordic Daylight and Warm Parchment use Mica, which only takes a hint of color from the wallpaper, so the slider
  changes less there. The contrast limits are made for Acrylic over a white window (measured: rgb 146 146 146).
- **NVIDIA's encoder was never run on a real card.** The flags are checked against FFmpeg up to the point where it loads the driver
  (`hardware_nvidia_command_lines`), and the choice of encoder with simulated cards. With such a card the same test runs everything.
- **A GeForce GTX 900 or 1000 needs FFmpeg 7.1.1.** NVIDIA's drivers for them end with series 580, and FFmpeg 9.1 is built for 610. Holistic
  says so when it meets such a driver. 7.1.1 asks for NVENC 13.0, which is driver 570 (checked with a stub in place of the driver).
- **A clip without color information next to one from an NVIDIA card can be slightly off in an export.** NVENC makes BT.601 and says so, and
  clips that say what they are get converted. FFmpeg has to guess for the others, such as some old recordings.
- **Hardware encoding is for AMD and NVIDIA.** With Intel graphics the processor encodes (x264).
- **No snap layouts when pointing at Maximize**, since Holistic draws that button itself. Win+Z and dragging to an edge work.
- **A game in exclusive fullscreen hides the clip banner.** The chime still plays.
- **DeskCtrl does not remap keys.** Remapping needs a low-level keyboard hook, which
  anti-cheat software can object to, so that should be a deliberate decision.
- **The editor preview plays one audio stream.** The export mixes every track.
- **Crash reports know what Windows writes down, no more.** The driver behind a blue screen is only in the memory dump, which needs admin rights
  and a debugger. A diary without a last line can also mean that Holistic was ended long before the PC went down.
- **Nothing is code-signed.** See `defender-safety.md`.
