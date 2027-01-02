# Holistic

**Your clips, your gear and free games, in one light Windows 11 app.**

Something great just happened in your game? Press a hotkey and the last 30 seconds are saved. Holistic files the clip under the right
game, lets you cut it, and puts a version that fits Discord on your clipboard.

**[Download](../../releases/latest)** · **[Tutorials](docs/guide.md)** · **[User Agreement](USER_AGREEMENT.md)**

![The start screen of Holistic, with a tile for each part](docs/images/home.webp)

- **Light.** In the tray, with nothing running, it uses about 5 MB of memory. Parts you don't need can be switched off.
- **Local.** Your clips, projects and profiles stay on your PC. No account, and Holistic sends no telemetry
  ([what does go online](USER_AGREEMENT.md#2-local-first-and-your-privacy)).
- **Free and open.** MIT licensed, made by [secant4](https://github.com/secant4).

## What it does

### Capture: save what just happened

![The Capture page with the replay buffer switched on](docs/images/capture.webp)

- The **replay buffer** keeps the last 15 seconds to 5 minutes in memory. Nothing is written to disk until you press **Ctrl+Alt+F10**.
- **Ctrl+Alt+F9** records for as long as you like, at up to 120 frames per second.
- Desktop sound and microphone get their own tracks.
- It carries on in the tray, so you can close the window while you play. A chime and a small banner tell you that a clip was saved.
- If you like, Holistic starts with Windows and has the replay buffer running before you open a game.

### Snapback: find it again

![The clip library, with each game in its own color](docs/images/snapback.webp)

- Clips are sorted by game, and recordings of your desktop and browser are kept apart.
- Search by name, game, tag or note. Rate clips, mark favorites, and save your filters.
- Trim a clip right there, without a loss in quality.
- Add folders you already have. Your files stay where they are.

### Editor: cut it and share it

![The Editor with five clips on the timeline](docs/images/editor.webp)

- Two video tracks and three audio tracks, for the game, your voice and music.
- Split, trim, snap and undo with the mouse or the keyboard.
- The **Discord** presets lower the resolution until the file fits 10 or 25 MB, then put it on your clipboard. Press Ctrl+V in a channel.

### DeskCtrl: a profile for each game

![DeskCtrl with battery levels and a profile](docs/images/deskctrl.webp)

- See the battery of your mouse and keyboard. If Windows doesn't know it, Holistic can ask many Razer and Logitech mice and a few others
  directly, without their maker's software. A badge says where each level comes from.
- Note DPI, polling rate and key layout for each game. The right profile comes up when the game is in front.
- On [supported devices](docs/devices.md), change DPI, polling rate and sleep time. Nothing is sent until you confirm the exact change.
- No driver, no hooks, no key remapping, no input sent to a game. Devices are left alone in Eco Mode and while a game runs.

### Froobies: free games in time

![Froobies with a page of free games](docs/images/froobies.webp)

- Free games and good deals from GamerPower, Epic Games and CheapShark on one page, with the time left.
- Mark what you have claimed, hide the rest.

### Make it yours

![The eight themes of Holistic](docs/images/themes.webp)

- Eight themes, any accent color, and a slider for how much of your desktop shines through the glass.
- Navigation as a floating dock, as a rail on any side, or out of the way.
- **Eco Mode** turns off blur, animation and most background work with one switch. Your replay buffer keeps running.

*The pictures show made-up games, clips, devices and offers.*

## Your first clip in five minutes

1. [Install Holistic](#install) and open it. **Take the tour** on the start screen shows you around in about a minute.
2. Open **Capture**. If FFmpeg is missing, click **Install FFmpeg** and follow the window that opens.
3. Switch on **Replay buffer**.
4. Play. When something good happens, press **Ctrl+Alt+F10**.
5. Open **Snapback**. Your clip is at the top.

## Tutorials

| I want to… | |
| --- | --- |
| set up Holistic | [First start](docs/guide.md#1-first-start) |
| save the last 30 seconds of a game | [Replay buffer](docs/guide.md#2-save-the-last-30-seconds) |
| record a whole session | [Recording](docs/guide.md#3-record-your-screen) |
| sort and find my clips | [Snapback](docs/guide.md#4-sort-and-find-your-clips) |
| shorten a clip quickly | [Quick trim](docs/guide.md#5-shorten-a-clip) |
| make a video and post it in Discord | [Editor](docs/guide.md#6-make-a-video-and-post-it-in-discord) |
| keep mouse settings for each game | [DeskCtrl](docs/guide.md#7-a-profile-for-each-game) |
| get free games | [Froobies](docs/guide.md#8-never-miss-a-free-game) |
| change the look | [Themes and layouts](docs/guide.md#9-make-it-yours) |
| fix a problem | [When something doesn't work](docs/guide.md#10-when-something-doesnt-work) |

## Install

1. Download `Holistic_<version>_x64-setup.exe` and `SHA256SUMS.txt` from the [latest release](../../releases/latest).
2. Check the download, as shown below. This is optional, but quick.
3. Run the installer. It needs no admin rights and adds Holistic to the Start menu.
4. For recording and exporting, Holistic uses FFmpeg. **Capture** installs it for you, or run `winget install Gyan.FFmpeg` in a terminal.

### Check the download

Open PowerShell in the folder with both files and run:

```powershell
(Get-FileHash .\Holistic_*_x64-setup.exe -Algorithm SHA256).Hash -eq (-split (Get-Content .\SHA256SUMS.txt))[0]
```

`True` means the installer is exactly the one that was published here. `False` means it is damaged or changed: delete it and download it
again.

### Updates

From version 0.2.0 on, Holistic tells you when there is a new version. **Settings > General > Install & Restart** downloads and installs it;
nothing is installed without that click. If you still have 0.1.0, download the new installer once and run it. Your clips and settings stay.

### Windows says "Windows protected your PC"

The installer is not code-signed, because a certificate costs money every year. SmartScreen warns about unsigned programs that few
people have downloaded. It does not mean that something was found. If the check above says `True`, click **More info**, then **Run
anyway**.

If your antivirus itself reports a threat, do not run the file, and do not switch the antivirus off. Open an issue here instead.

## Requirements

- Windows 11, 64-bit
- WebView2, which is part of Windows 11. The installer adds it if it is missing.
- Optional: FFmpeg, for recording, replays and exporting. 9.1 or newer is best.
- AMD and NVIDIA graphics cards encode in hardware, and Holistic picks the right one by itself. NVIDIA needs a current driver, and a
  GeForce GTX 900 or 1000 [an older FFmpeg](docs/guide.md#older-nvidia-cards). With Intel graphics the processor does it, which costs
  some performance in games.
- Holistic has only been tested on a PC with an AMD card so far. [Tell me](https://github.com/secant4/holistic/issues) how it does on NVIDIA.

To remove Holistic, use **Settings > Apps** in Windows. Your clips stay where they are.

## Questions

**Can I use it with games that have anti-cheat?** Holistic records the screen. It loads nothing into a game, reads no game memory and
installs no driver ([details](docs/defender-safety.md)). No one can promise how an anti-cheat system judges a program, so check the rules
of your game.

**Where are my files?** Recordings, clips and exports are in `Videos\Holistic` until you choose other folders in **Settings > Storage**.
Settings and the clip list are in `%APPDATA%\Holistic`.

**It crashes, or my PC does.** Open Holistic again. It tells you what went down and why, as far as Windows knows, and **Report on GitHub**
fills in a report for you ([more](docs/guide.md#when-something-crashes)).

**Something is broken, or I have an idea.** Click **Settings > General > Report an Issue**. It opens a filled-in form on GitHub that you can
check before you send it. You can also open an [issue](../../issues/new/choose) yourself.

## License and terms

Copyright © 2027 [secant4](https://github.com/secant4), the author of Holistic.

- [MIT License](LICENSE): use, change and share it freely.
- [User Agreement](USER_AGREEMENT.md): what to expect, privacy, and games with anti-cheat, in plain English.

Holistic is an independent project and not affiliated with any company it mentions.

Want to build it yourself? See [Building Holistic](docs/building.md).
