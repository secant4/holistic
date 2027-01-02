# User Agreement

> **This is a plain-English community draft, not formal legal advice.** No lawyer has written or checked it. It explains what to expect
> from Holistic. The [MIT License](LICENSE) is what gives you your rights to the software; if the two ever disagree, the license counts.

*Applies to Holistic 0.1.0 and later. Author and copyright holder: secant4. Last changed: January 2027.*

By using Holistic, you accept the points below. If you do not agree with them, please do not use it.

## 1. As-is software

Holistic is a free hobby project. It is provided "as is", without warranties of any kind. It can have bugs, it can stop working after an
update of Windows or a driver, and nobody promises support or fixes. Keep a backup of clips and projects that matter to you.

## 2. Local first, and your privacy

- Your clips, editor projects, device profiles, settings and resource readings stay on your PC. They are in `%APPDATA%\Holistic`,
  `%LOCALAPPDATA%\Holistic` and the media folders you choose.
- There is no account. Holistic itself collects no data and sends no telemetry. If that ever changes, it will be written here and in the
  release notes first.
- Holistic goes online for these things only:
  - **Froobies** asks GamerPower, Epic Games and CheapShark for offers and loads their pictures, by default only while Froobies is open.
    Like any website you visit, they can see your IP address. You can switch off each source, or Froobies as a whole, in Settings.
  - **Updates:** Holistic asks GitHub once per start whether there is a new version. GitHub sees your IP address, as with any website. You can
    switch this off in Settings, and Eco Mode skips it. An update is only downloaded and installed when you click **Install & Restart**.
  - **Report an Issue** and **Report on GitHub** open a filled-in form on GitHub in your browser. Nothing is sent until you submit it there.
  - **Installing FFmpeg** from within Holistic uses Microsoft's `winget`, and only after you click the button.
  - Links to offers open in your browser.
- **Crashes:** Holistic keeps a short diary of its last run on your PC (`session.log`: what it captured and with which encoder, no names or
  files). After a crash it reads Windows' own event log to find the reason, and shows you the result. Both stay on your PC unless you report
  the crash yourself.
- **Microsoft's part:** the window is drawn by Microsoft Edge WebView2, a part of Windows 11. WebView2 sends Microsoft diagnostic data
  and crash reports of its own, which Holistic does not see. You control the optional part in Windows, under **Settings > Privacy &
  security > Diagnostics & feedback**. See [Microsoft's page on WebView2 and privacy](https://learn.microsoft.com/microsoft-edge/webview2/concepts/data-privacy).
- Recordings can contain other people's voices, names and messages. Ask before you record or share them where the law or good manners
  call for it.

## 3. Hardware, games and anti-cheat

- **DeskCtrl** installs no kernel driver, sets no keyboard or mouse hooks and injects no input. If you allow it, it asks supported mice and
  keyboards for their battery level and settings. It changes a setting on a device only after you confirmed that exact change.
- Support for most models was written from public protocol descriptions and not tried on a real device. **Changing a device is at your own
  risk.** The maker's software can set it again.
- Games are recorded from the screen. Holistic loads nothing into a game and does not read a game's memory.
- No one can promise how an anti-cheat system will judge a program. **You are responsible** for following the terms of service and
  anti-cheat rules of the games and platforms you use, including their rules on recording, overlays and peripherals. If you are not sure,
  close Holistic before you play.

[What Holistic does and does not do on your PC](docs/defender-safety.md) has the details.

## 4. No affiliation

Holistic is an independent project. It is not affiliated with, endorsed by or sponsored by Razer, AULA, Riot Games, Discord, Microsoft,
AMD, NVIDIA, Epic Games, GamerPower, CheapShark or any other company named in the app or in this repository. Their names and trademarks belong to
them and are used only to say what Holistic works with.

## 5. Limitation of liability

As far as the law allows, the author, secant4, is not liable for lost data, problems with hardware, actions taken against a game or platform account,
or any other damage that comes from using, changing or not being able to use this software.

## 6. Changes

You may change and share Holistic under the MIT License. Changed versions are the responsibility of whoever makes them. This text may
change with new versions; the one in the repository is current, and its history shows what changed.
