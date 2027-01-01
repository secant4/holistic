# Defender and anti-cheat safety

Antivirus and anti-cheat software judge a program by what it does. Holistic avoids what they look for, and leaves out features that
would need it.

## What Holistic does not do

| Not used | Consequence |
| --- | --- |
| Kernel drivers, services, admin rights | Everything runs as your user, and the installer asks for no elevation. |
| Keyboard or mouse hooks, injected DLLs, overlays inside a game | No key remapping. Games are recorded from the display. |
| Simulated input | Macros in a profile are notes; nothing plays them. |
| Writing to USB devices | DPI, polling rate and lighting in a profile are targets to set in the maker's software. |
| Autostart entries, scheduled tasks, hidden processes | Holistic runs when you start it, and shows a tray icon while it does. |
| Packers, obfuscation, code loaded or changed at run time | The program is a normal Rust build. It does not update itself. |

## What it does that can look unusual

- **Global hotkeys** use `RegisterHotKey`. Windows reports only the chosen combinations, so other keys are never seen.
- **Screen and sound capture** use Desktop Duplication, AMD's capture and WASAPI, through `ffmpeg.exe`, a separate program you install.
- **The program in front** is read once a second during a capture, and every few seconds while DeskCtrl is open, to name clips and switch
  profiles. That is its path and window title. It opens the process only to ask for the path, not for its memory.
- **The list of games** Windows keeps for its Game Bar is read from the registry, never written.
- **Battery levels** come from the device properties Windows already has. No device is opened.
- **The read-only look on the device** is off until you switch it on in DeskCtrl or Settings. It is for devices whose level Windows does not
  have, and only asks those that list a battery in the USB standard's own report. The device is opened without read or write access,
  keyboard and mouse input is never opened, and nothing is written. A test fails if that code ever gains a call that could.
- **List USB devices** is off until you click it. It lists names and ids and sends nothing to the device.
- **The "Clipped 30s" banner** is an ordinary topmost window that ignores clicks, not an overlay in the game.
- **Network**: Froobies asks GamerPower, Epic Games and CheapShark for offers and loads the pictures. Nothing about you is sent, though like
  any website they see your IP address. WebView2, which draws the window, sends Microsoft diagnostic data of its own.

## SmartScreen and false alarms

Local builds are not signed. That has two effects:

- SmartScreen may say "Windows protected your PC" for a copy that was downloaded. A build made on the same PC has no download mark and
  normally starts without it.
- Defender's machine-learning rules can flag a new unsigned program that nobody else runs. An earlier Holistic build was quarantined that
  way in December 2026 (`Bearfoos.B!ml`; the `!ml` ending means machine learning, not a known virus).

If it happens again:

1. Check that the file is the one you built: compare `Get-FileHash` of the file with your build output.
2. Report it as a false positive at <https://www.microsoft.com/wdsi/filesubmission>.
3. Update Defender's definitions after the answer, then restore or rebuild.

Do not add an exclusion for the folder, as that would also cover anything else that lands there. Do not change the program only to get
past a detection.

The lasting fix is a signature: a code-signing certificate, or Microsoft's Trusted Signing, set in `bundle.windows` of `tauri.conf.json`.
Signed builds collect reputation, which SmartScreen and Defender both take into account.

## Before a release

- `cargo tree` shows no new dependency that hooks input, injects code or installs a driver.
- After installing, `Get-MpThreatDetection` has no new entry for `Holistic.exe`.
