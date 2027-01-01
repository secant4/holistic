# Holistic

A lightweight Windows 11 desktop suite for your clips, your gear and free games.

![The start screen](docs/home.png)

- **Capture**: record your screen, or keep the last seconds ready and save them with a hotkey.
- **Snapback**: your clip library, sorted by game, with desktop and browser recordings kept apart.
- **Editor**: cut, arrange and export. The Discord presets fit the upload limit and go straight to your clipboard.
- **DeskCtrl**: mouse and keyboard battery where Windows knows it, and a profile of notes for each game.
- **Froobies**: free games and good deals from GamerPower, Epic Games and CheapShark.

Eight themes, a movable dock or rail, and an Eco Mode for when your game needs everything. In the tray, with nothing running,
it uses about 5 MB of memory. Your clips, projects and profiles stay on your PC. There is no account, and Holistic sends no telemetry
([what does go online](USER_AGREEMENT.md#2-local-first-and-your-privacy)).

## Install

1. Download `Holistic_<version>_x64-setup.exe` and `SHA256SUMS.txt` from the [latest release](../../releases/latest).
2. Check the download, as shown below. This is optional, but quick.
3. Run the installer. It needs no admin rights and adds Holistic to the Start menu.
4. For recording and exporting, install FFmpeg once, in a terminal:

   ```
   winget install Gyan.FFmpeg
   ```

   Or let Holistic do it: open **Capture** and follow the check there.

### Check the download

Open PowerShell in the folder with both files and run:

```powershell
(Get-FileHash .\Holistic_0.1.0_x64-setup.exe -Algorithm SHA256).Hash -eq (-split (Get-Content .\SHA256SUMS.txt))[0]
```

`True` means the installer is exactly the one that was published here. `False` means it is damaged or changed: delete it and download it
again.

### Windows says "Windows protected your PC"

The installer is not code-signed, because a certificate costs money every year. SmartScreen warns about unsigned programs that few
people have downloaded. It does not mean that something was found. If the check above says `True`, click **More info**, then **Run
anyway**.

If your antivirus itself reports a threat, do not run the file, and do not switch the antivirus off. Open an issue here instead.

[What Holistic does and does not do on your PC](docs/defender-safety.md)

## Requirements

- Windows 11, 64-bit
- WebView2, which is part of Windows 11. The installer adds it if it is missing.
- Optional: FFmpeg, for recording, replays and exporting. 9.1 or newer is best.
- AMD graphics cards encode in hardware. With NVIDIA and Intel the processor does it, which costs some performance in games. Holistic has
  only been tested on a PC with an AMD card so far.

To remove Holistic, use **Settings > Apps** in Windows. Your clips stay where they are.

## Good to know

- Closing the window keeps Holistic in the tray. Quit from the tray icon, or change this in **Settings > General**.
- Settings and the clip list are in `%APPDATA%\Holistic`, recordings in `Videos\Holistic` until you choose another folder.
- **Take the tour** on the start screen shows the rest in about a minute.

## License and terms

- [MIT License](LICENSE): use, change and share it freely.
- [User Agreement](USER_AGREEMENT.md): what to expect, privacy, and games with anti-cheat, in plain English.

Holistic is an independent project and not affiliated with any company it mentions.

## Build it yourself

You need Node 22 or newer, Rust with the MSVC toolchain, and the Visual Studio 2022 Build Tools.

```
npm install
npm run app:dev      # development, with hot reload
npm run app:build    # release build and installer
```

The installer ends up in `src-tauri\target\release\bundle\nsis`. `npm run tauri build` works as well, but leaves the folder names of
your PC in the program.

Tests:

```
npm test
npm run typecheck
cd src-tauri
cargo test
cargo clippy --all-targets
```

To try a build without touching your real library, set `HOLISTIC_DATA_DIR` to an empty folder first.

| Path | Contents |
| --- | --- |
| `src/shell` | Window buttons, top bar, rail, dock, intro, guided tour |
| `src/modules/*` | One view per module, loaded when it is opened |
| `src/components/glass` | Shared controls; the glass surfaces are in `src/index.css` |
| `src/lib/ipc.ts` | Every command and event, typed |
| `src-tauri/src/modules/*` | The backend of each module |
| `src-tauri/src/eco.rs` | What may run in the background, and what Eco Mode limits |
| `docs/stack-decisions.md` | Choices, native dependencies, known limits |
