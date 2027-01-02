# Defender and anti-cheat safety

Antivirus and anti-cheat software judge a program by what it does. Holistic avoids what they look for, and leaves out features that
would need it.

## What Holistic does not do

| Not used | Consequence |
| --- | --- |
| Kernel drivers, services, admin rights | Everything runs as your user, and the installer asks for no elevation. |
| Keyboard or mouse hooks, injected DLLs, overlays inside a game | No key remapping. Games are recorded from the display. |
| Simulated input | Macros in a profile are notes; nothing plays them. |
| Firmware updates, key maps or macros sent to a device | Only battery, DPI, polling rate, sleep time and the choice of an onboard profile are supported. |
| Changing a device on its own | Every change is listed first and waits for your click on **Change device**. |
| Ending or changing other programs | If a mouse maker's software is in the way, Holistic says so and leaves it running. |
| Services, scheduled tasks, hidden processes | Holistic runs when you start it, or at sign-in if you switched that on, and always shows a tray icon. |
| Packers, obfuscation, code loaded or changed at run time | The program is a normal Rust build. An update is a normal installer, and only runs after you click **Install & Restart**. |

## What it does that can look unusual

- **Global hotkeys** use `RegisterHotKey`. Windows reports only the chosen combinations, so other keys are never seen.
- **Screen and sound capture** use Desktop Duplication, AMD's capture and WASAPI, through `ffmpeg.exe`, a separate program you install.
- **The program in front** is read once a second during a capture, and every few seconds while DeskCtrl is open, to name clips and switch
  profiles. That is its path and window title. It opens the process only to ask for the path, not for its memory.
- **The list of games** Windows keeps for its Game Bar is read from the registry, never written.
- **Battery levels** come from the device properties Windows already has. No device is opened for that.
- **Asking devices directly** is off until you switch it on in DeskCtrl or Settings. Then, when you open DeskCtrl or read again:
  - Models in the built-in table get the same question their maker's software asks: which battery level, DPI, polling rate and sleep time
    do you have? A question is itself a small packet sent to the device. It changes no setting.
  - Any other device is only checked for the battery report of the USB standard, without read or write access and without sending anything.
  - Keyboard input is never opened. Razer mice take these questions through the mouse's own collection, which is opened without read or write
    access, so movement and clicks are not seen.
  - It pauses in Eco Mode, while a game has a window open and while Easy Anti-Cheat, BattlEye or Vanguard's service runs. It sends nothing
    on a timer, except to a sleeping mouse: up to six more tries, five seconds apart, while DeskCtrl is in front.
- **Changing a device** uses the same way, only for models in the table and only after you confirmed the change. Values the device does not
  offer are refused, and Holistic reads the value back afterwards.
- **Mouse makers' software** is found by reading the list of installed programs in the registry and the names of running programs, once per
  session and when you read again. Nothing is written. **Open** starts the program the way the Start menu does.
- **OpenRGB** is off until you switch it on. Holistic then talks to OpenRGB's own server on this PC (`127.0.0.1:6742`). It neither includes
  nor installs OpenRGB or the driver OpenRGB may use.
- **List USB devices** is off until you click it. It lists names and ids and sends nothing to the device.
- **The "Clipped 30s" banner** is an ordinary topmost window that ignores clicks, not an overlay in the game.
- **Start with Windows** is off until you switch it on in **Settings > General**. Holistic then writes one value, `Holistic`, under
  `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`. Windows shows it under **Settings > Apps > Startup**, and a switch set to
  off there wins. Switching it off in Holistic, or uninstalling, removes the value.
- **The replay buffer at start** is a switch of its own and also off at first. With it, the screen and the chosen sound and microphone are kept
  in memory from the moment Holistic starts. The tray icon says when the buffer is on.
- **Updates**: when it starts, Holistic asks GitHub once whether there is a new version, unless Eco Mode is on or the switch in
  **Settings > General** is off. An update is downloaded from Holistic's releases, checked against the key built into the program, and started
  as a normal installer with your rights. Without the right signature it is thrown away.
- **Report an Issue** and **Report on GitHub** open a link to GitHub in your browser. Holistic itself sends nothing.
- **Windows' event log** (System and Application) is read after a run that crashed or captured something, and when you open
  **Settings > Diagnostics**. The names of the processor, graphics card, antivirus and VPN adapter come from the registry. Nothing is changed.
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

- `npm run app:latest` accepts the signature of the installer.
- `cargo tree` shows no new dependency that hooks input, injects code or installs a driver.
- After installing, `Get-MpThreatDetection` has no new entry for `Holistic.exe`.
