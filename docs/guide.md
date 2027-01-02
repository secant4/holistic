# Holistic tutorials

Short guides, one for each thing you may want to do. The pictures show made-up games, clips, devices and offers.

1. [First start](#1-first-start)
2. [Save the last 30 seconds](#2-save-the-last-30-seconds)
3. [Record your screen](#3-record-your-screen)
4. [Sort and find your clips](#4-sort-and-find-your-clips)
5. [Shorten a clip](#5-shorten-a-clip)
6. [Make a video and post it in Discord](#6-make-a-video-and-post-it-in-discord)
7. [A profile for each game](#7-a-profile-for-each-game)
8. [Never miss a free game](#8-never-miss-a-free-game)
9. [Make it yours](#9-make-it-yours)
10. [When something doesn't work](#10-when-something-doesnt-work)
11. [All shortcuts](#11-all-shortcuts)

## 1. First start

1. [Install Holistic](../README.md#install) and open it from the Start menu.
2. Click **Take the tour** below the tiles. It shows the most important parts in about a minute. You can start it again at any time.
3. Open **Capture**, the camera. Holistic checks there whether this PC can record. **All checks passed** means you are ready.
4. If FFmpeg is missing, click **Install FFmpeg**. A console window opens; follow its steps. You don't have to restart anything.

![The tour on the start screen](images/tour.webp)

**Good to know:** closing the window does not quit Holistic. It stays in the tray, next to the clock, so the replay buffer and hotkeys keep
working. Click its icon to open the window again. To quit, right-click the icon and choose **Quit**.

## 2. Save the last 30 seconds

The replay buffer always remembers the last moments of your screen. You decide afterwards whether they were worth keeping.

1. Open **Capture** and switch on **Replay buffer**.
2. Close the window if you like, and play.
3. When something good happens, press **Ctrl+Alt+F10**. You hear a chime, and a small "Clipped 30s" banner appears.
4. The clip is waiting in **Snapback**.

![Capture with the replay buffer switched on](images/capture.webp)

**Change the length:** switch the replay buffer off, pick a **Replay length** from 15 seconds to 5 minutes, and switch it on again. Longer
replays need more memory. If the limit is too low, Holistic says so and offers to raise it with one click.

**Good to know**

- The buffer is off after each start of Holistic. Switch it on before you play, here or in the tray menu.
- To have it always ready, open **Settings > General** and switch on **Start with Windows** and **Turn on the replay buffer at start**.
  Holistic then waits in the tray after you sign in, with the buffer running. If you chose a microphone in Capture, it is kept in memory too.
- It lives in memory. What you don't save is gone, and nothing is written to your drive.
- A game in exclusive fullscreen hides the banner. The chime still plays. Borderless fullscreen shows both.
- The sound is everything you hear, including voice chat. Ask your friends before you share their voices.

## 3. Record your screen

1. Open **Capture**.
2. Choose the **Source**. Take a display for games; a single window can stay black in games and browsers.
3. Choose **Resolution** and **Frame rate**. The defaults, **Source** and 60, suit most people.
4. To record your voice, pick your **Microphone**. It gets its own track, so you can change its volume later in the Editor.
5. Press **Ctrl+Alt+F9** to start, and again to stop. The button on the page does the same.

Your recording shows up in **Snapback**. Recordings and the replay buffer can run at the same time.

**Which quality?** A higher **Bitrate** looks better and makes bigger files. 20 Mbps takes about 150 MB per minute.

## 4. Sort and find your clips

![The clip library](images/snapback.webp)

- **Games and desktop:** the buttons at the top left show everything, only games, or only recordings of your desktop and browser.
- **Search** with the box at the top, or press **Ctrl+F**. It looks at names, games, tags and notes.
- **Stars and hearts:** point at a clip to rate it or mark it as a favorite.
- **Double-click** a clip to open it in the Editor.

**A clip is under the wrong game, or under none:** click it, then change **From** and **Game** in the panel on the right.

**Add a folder you already have:** click the folder button at the top right, then **Add folder**. Holistic lists the videos and leaves the
files where they are.

**Save a filter:** set up the game, tags or stars you look for often, type a name into **Save this filter as** and press Enter. From then on
it is one click.

**Delete:** **Delete** in the panel moves the file to the Recycle Bin.

## 5. Shorten a clip

![The clip panel with a start and an end set](images/trim.webp)

1. Click a clip in **Snapback**.
2. Play it to where it should begin, and click **Set start**.
3. Play on to where it should end, and click **Set end**.
4. Click **Save trimmed copy**.

You get a new file, and the original stays. The picture is copied as it is, so nothing gets worse and it takes only a moment. In return, the
start can land slightly early. For a cut exactly on the frame, use the Editor.

## 6. Make a video and post it in Discord

![The Editor](images/editor.webp)

1. In **Snapback**, double-click a clip. It opens in the **Editor**. Add more the same way, or with **Add media**.
2. Put the parts in order by dragging them. Drag the ends of a clip to shorten it.
3. To cut something out, start at its end:
   - Click the clip, then click the time scale above the tracks where the unwanted part **ends**, and press **S**.
   - Click the time scale where it **begins**, and press **S** again.
   - Click the part in between and press **Shift+Delete**. It goes, and the gap closes.
4. Choose a song with **Add media**. It lands on **A3 Music**. Click it, or any other sound, to change its **Volume**.
5. Click **Export**, choose **Discord 10 MB** and leave **Copy to Clipboard** switched on.
6. When the export is done, go to a Discord channel and press **Ctrl+V**.

![The export window with the Discord presets](images/export.webp)

**Which preset?** **Discord 10 MB** fits the upload limit without Nitro. The longer the video, the lower its resolution has to be, so short
clips look best. **1080p60 High** is good for uploads elsewhere, and **1440p60 Archive** for keeping.

**Good to know:** projects save themselves. The folder button opens an older one. If a clip stutters in the preview, click it and choose
**Create proxy**; the export still uses the original.

## 7. A profile for each game

![DeskCtrl](images/deskctrl.webp)

1. Open **DeskCtrl** and click **+** next to **Profiles**.
2. Give it the name of the game, and enter your DPI stages, polling rate and keys.
3. Under **Switch automatically for**, type the program name of the game, such as `MyGame.exe`, and press Enter. You find the name in Task
   Manager, under **Details**, while the game runs.

From now on the right profile is shown as **Active** while that game is in front.

**What it does not do:** switching profiles changes nothing on your devices, and the key list is a note. To share a profile with a friend, use
**Export** and **Import**.

### See the battery of a gaming mouse

Windows only knows the level of devices that report it, mostly over Bluetooth. Most gaming mice on a wireless receiver don't. Holistic can ask
many of them directly:

1. Click **Try read-only HID check** on the card of your mouse. This switches the check on until you turn it off in **Settings**.
2. If the card says **Asleep**, move the mouse. Holistic tries again for half a minute.

| Badge | Meaning |
| --- | --- |
| **Direct HID (No OEM App)** | The device itself gave the level, without its maker's software. |
| **Windows/BLE** | Windows knows the level. |
| **Last Known** | The level from an earlier look, with its age. |
| **Not exposed by Windows** | There is no level. The text below the badges says why. |
| **Verified**, **Partial** | Everything, or only some of what Holistic offers for this model was tried on a real one. |
| **Read-Only**, **Unsupported** | Holistic only reads from this model, or does not know how to talk to it. |
| **OEM App Installed**, **Standalone HID** | The maker's software is on this PC, or it isn't and you don't need it. |

Devices are only asked when you open DeskCtrl or click the round arrow, and never in Eco Mode or while a game or its anti-cheat runs. If the
maker's software is running, Holistic waits until you click the arrow, so the two don't get in each other's way.

### Change the mouse itself

If Holistic can change your mouse, a box with its DPI, polling rate and sleep time appears below the cards. Pick new values and click
**Change…**. Holistic shows the old and new values and sends nothing until you click **Change device**. **Apply to mouse…** does the same with
the values of a profile. Changes are saved on the mouse and stay when Holistic is closed.

Most of these controls were written from public protocol descriptions and not yet tried on real devices; the badge tells you which.
[Supported devices](devices.md) has the list and explains how to add yours.

### Lights with OpenRGB

If you use [OpenRGB](https://openrgb.org), start its SDK server and switch on **Use OpenRGB for colors** in **Settings**. **Set color with
OpenRGB** then gives your devices the color of the profile.

## 8. Never miss a free game

![Froobies](images/froobies.webp)

1. Open **Froobies**. Offers that end soonest come first.
2. Click the arrow on an offer to open it in your browser, and claim it there.
3. Click the check mark when you have it, or the crossed-out eye if you don't want it. Both are kept under **Claimed and hidden**.

**Deals** shows games that are cheaper than usual. You can switch off a source in **Settings > General**. New offers are only looked up while
Froobies is open; you can change that in **Settings > Resources**.

## 9. Make it yours

Everything is in **Settings > Appearance**.

![The appearance settings](images/settings.webp)

**Themes.** Liquid Glass and Midnight Aurora let your desktop shine through. Obsidian Matte, OLED Stealth and High Contrast are opaque. Nordic
Daylight and Warm Parchment are light.

![All eight themes](images/themes.webp)

**Liquid Glass opacity.** Move the slider to the left to see more of your desktop. Text gets stronger as the glass gets clearer.

**Layout.** Choose **Compact Dock** at the top or bottom, **Rail + Canvas** on any side, or **Focus**, which hides the navigation. In Focus
you get around by the start screen: the button at the top left or **Ctrl+0** brings you back to it.

![Four of the layouts](images/layouts.webp)

**Start screen.** Click **Customize** below the tiles to move, pin or hide them.

**Parts you don't need.** Switch them off in **Settings > General**. They leave the navigation and stop working in the background.

**Eco Mode.** The switch at the top turns off blur and animation and slows down background work. The replay buffer and recordings are not
affected. It is a good choice for older PCs, and for laptops on battery.

## 10. When something doesn't work

| What happens | What to do |
| --- | --- |
| **"FFmpeg" shows a problem in Capture** | Click **Install FFmpeg** there. If you have it already, click **Choose ffmpeg.exe**. |
| **A hotkey does nothing** | Another program may use it. Choose a different one in **Settings > Hotkeys**: click the field and press the new keys. |
| **The recording is black** | Choose a display as the **Source**, not a window. |
| **The game gets slower while recording** | Look at **Encoder** in Capture. If it says x264, the processor does the work: update the graphics driver, then click **Test again** in **Settings > Capture**. With Intel graphics, choose 30 frames per second or a lower resolution. |
| **NVIDIA's encoder is not offered** | Update the NVIDIA driver. **Settings > Capture > Encoders** says which version FFmpeg needs. With a GeForce GTX 900 or 1000, see [below](#older-nvidia-cards). |
| **No sound** | Check **Desktop audio** in Capture. It has to be the device you listen on. |
| **The clip is shorter than I set** | The memory limit was reached, or the buffer had not been on for long enough. Capture shows how many seconds fit. |
| **The buffer is not on after starting the PC** | Give it a minute, as screens and microphones can take a moment. Then check **Settings > Apps > Startup** in Windows: Holistic has to be on there. |
| **A clip is missing** | Click the round arrow in Snapback to scan the folders again. |
| **The mouse pointer is missing in replays** | Switch on **Show the mouse pointer in replays** in Capture. |
| **Windows warns about the installer** | See [the explanation in the README](../README.md#windows-says-windows-protected-your-pc). |
| **An update does not install** | Finish a running recording or export first. Otherwise download the installer from the [latest release](../../../releases/latest) and run it; your clips and settings stay. |

### When something crashes

Open Holistic again. If it, the graphics driver or the whole PC went down during the last run, a window tells you what happened, why as far as
Windows knows, what Holistic was doing, and what you can try. **Report on GitHub** opens a filled-in form in your browser: check it and click
**Create** there. You need a GitHub account, and reports are public.

**Settings > Diagnostics > Crashes** lists the crashes of the last 30 days, also those from before you had this version. Click **Why?** next to
one.

- After a crash of the PC during a capture, the replay buffer stays off for one start, so that the PC does not crash again right away. Switch
  it on in Capture.
- A blue screen names a cause. If the PC just turned off or froze, Windows had no time to write one down. Holistic says so and does not guess.
- To find out whether the graphics card's video encoder is to blame, choose **x264 (CPU)** as the **Encoder** in Capture for a while.
- "Ended from outside" means that another program closed Holistic. If you use an antivirus such as Norton, look for `Holistic.exe` and
  `ffmpeg.exe` in its history.

The report has the versions of Holistic, Windows and the graphics driver, the processor, graphics card and memory size, the names of your
antivirus and VPN adapter, and the last things Holistic did. You see all of it first. Folders, file names, games and your name are not in there.

### Report something else

Still stuck? Click **Settings > General > Report an Issue**, choose **Bug Report** or **Feature Request** and describe it in a few words.
**Open on GitHub** opens a filled-in form in your browser. You need a GitHub account, and issues are public, so read it through before you
submit it.

The form gets a few lines about your setup: the versions of Holistic and Windows, the layout, Eco Mode, the encoder, and the USB ids of your
mouse and keyboard. You see them in Holistic first and can leave them out. Folders, file names, clips and your name are never in there.

### Older NVIDIA cards

NVIDIA's drivers for the GeForce GTX 900 and 1000 end with version 580, and the newest FFmpeg needs 610. FFmpeg 7.1.1 is content with 570.
Update the driver, quit Holistic, open **Terminal** from the Start menu and run these lines:

```
winget uninstall --id Gyan.FFmpeg
winget install --id Gyan.FFmpeg --exact --version 7.1.1
winget pin add --id Gyan.FFmpeg
```

The last one keeps `winget upgrade --all` from bringing the newest FFmpeg back. Open Holistic again: under
**Settings > Capture > Encoders**, NVIDIA NVENC should now say **Working**.

## 11. All shortcuts

| Everywhere, also in games | |
| --- | --- |
| Ctrl+Alt+F9 | Start or stop recording |
| Ctrl+Alt+F10 | Save the last seconds |

Both can be changed in **Settings > Hotkeys**.

| In Holistic | |
| --- | --- |
| Ctrl+0 | Start screen |
| Ctrl+1 to Ctrl+6 | The parts, in the order of the navigation |
| Ctrl+F | Search |
| F11 | Full screen |
| Esc | Close what is open |

| In the Editor | |
| --- | --- |
| Space | Play or pause |
| S | Split at the playhead |
| Delete | Delete the selected clip |
| Shift+Delete | Delete it and close the gap |
| Left, Right | One frame back or forward |
| Shift+Left, Shift+Right | One second back or forward |
| Ctrl+Z, Ctrl+Y | Undo, redo |
