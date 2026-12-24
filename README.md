<h1 align="center">View Bar Spotify</h1>

<p align="center">A now-playing widget that lives inside the <a href="https://github.com/HuhDept/WinRust">WinRust</a> taskbar.</p>

<p align="center"><img src="docs/demo.gif" alt="The widget opening in the taskbar, showing the preview card, changing track, seeking, changing volume and switching styles"></p>

> [!IMPORTANT]
> This is a mod for WinRust, not a standalone app. **[WinRust](https://github.com/HuhDept/WinRust) must be installed.**

## Features

- Appears when music starts and leaves after 30 seconds of silence (adjustable).
- Play, pause, skip, seek, shuffle and repeat.
- Volume control for the player only, not for the whole system.
- Matches your WinRust style, colors and font, or uses a Glass look.
- Takes its accent color from the album art.
- Works on every monitor and shrinks when the bar runs out of room.
- Spotify comes first; browsers and other media players show up when it is not playing.
- Optional 3D backdrop: a player on your desktop, behind the windows.

<p align="center"><img src="docs/preview.png" alt="Preview card with album art, track details and playback controls"></p>

| Match the bar | Glass | Compact |
|:---:|:---:|:---:|
| <img src="docs/style-bar.png" width="228" alt="Widget in the bar's own style"> | <img src="docs/style-glass.png" width="228" alt="Widget in the Glass style"> | <img src="docs/style-compact.png" width="228" alt="Widget in compact mode"> |

## Requirements

- [WinRust](https://github.com/HuhDept/WinRust), with its taskbar and search card
- Windows 10 (version 2004 or later) or Windows 11, x64
- [.NET 10 SDK](https://dotnet.microsoft.com/download), used to build the widget

## Install

1. Install WinRust.
2. Download or clone this repository.
3. Open PowerShell in its folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

WinRust starts the widget every time you sign in. To open or close it yourself, press `Win+R` or use any terminal:

| Command | Result |
|---|---|
| `viewbar` | Open the widget and, if enabled, the backdrop |
| `viewbar off` | Close everything |

To update, get the latest files and run the script again.

## Usage

| Action | Result |
|---|---|
| Hover | Open the preview card |
| Scroll | Change the player volume |
| Click the progress line | Seek |
| Click the cover or title | Open the player |
| Drag | Move the widget along the bar |
| Right-click | Settings |

| Shortcut | Result |
|---|---|
| `Ctrl+Alt+S` | Show or hide the widget |
| `Ctrl+Alt+Up` / `Ctrl+Alt+Down` | Player volume |

To change a shortcut, add any of these lines to `%LOCALAPPDATA%\WinRust\spotify-widget\settings.ini` and restart the widget:

```ini
hotkey_toggle=Ctrl+Alt+S
hotkey_volume_up=Ctrl+Alt+Up
hotkey_volume_down=Ctrl+Alt+Down
```

<details>
<summary>Settings menu</summary>
<p align="center"><img src="docs/menu.png" alt="Right-click settings menu"></p>
</details>

## 3D backdrop

<p align="center"><img src="docs/backdrop.jpg" alt="3D player on the desktop with the track title in glossy 3D letters, a ring of text around it, album art and controls"></p>

Right-click the widget and choose **3D backdrop**: calm, strong, still or off (the default). **Background** and **Title effect** are in the same menu.

- Buttons, seeking and scroll for volume work right on the desktop. Drag an empty part of the panel to move it.
- The track title gets a neon, flame or glossy effect that glows with the volume of the music. Choose one, a new one every track, or none.
- **Customize…**, also opened by right-clicking the panel, sets sizes, positions, colors, opacity, picture fit, blur, ring text, spheres and clock. Changes show right away.
- **Music video** fills the background. When the Spotify app is playing the track's video (**Switch to video**), the full video is mirrored live, in time with the music. For a sharp picture the mod opens Spotify's own miniplayer, enlarges it and parks it at the edge of the screen; it closes when the clip is turned off. Keep the Spotify window open, not minimized. Otherwise the official preview plays if there is one: about 30 seconds, muted, repeating, from Spotify or Apple's public catalog. Requires Spotify for Windows from spotify.com. Desktop icons are covered while the full video plays.
- Pick what is behind it: scenery, your own picture, the album art in motion or your original background. Your Windows wallpaper setting is never changed.
- While it is on, the widget on the primary taskbar stays in compact mode and opens on hover.
- It shows on the primary monitor and stops drawing while windows cover the desktop.

## How it works

WinRust script mods can only show a line of text on the bar. This mod is a WinRust command mod ([`view-bar-spotify.txt`](view-bar-spotify.txt)) that starts a small WPF program, which draws the widget over the bar.

Track details come from the Windows media controls, so no Spotify login is needed. To avoid covering your icons, the widget looks at the taskbar area of the screen while it is visible. The 3D backdrop is a second process inside the WinRust desktop, started only when you turn it on. For the glow it reads the player's volume meter; no sound is recorded.

The full video is shown by Windows itself, like an Alt+Tab thumbnail: nothing is recorded. To find it, the mod reads the layout of the Spotify window through Windows accessibility, and presses its miniplayer button the same way.

The mod goes online only for the previews. While the backdrop is on and Spotify is not showing a video, it asks the installed Spotify app which track is playing and checks that track's ID with Spotify. If Spotify has no preview, it sends the track title and artist to Apple's search. It then loads the preview through Microsoft Edge WebView2; an Apple preview is about 20 MB per track. Turn **Music video** off to stop all of this. It saves only its own settings and the browser data.

## Uninstall

Right-click the widget and choose **Close widget**, then run:

```powershell
Remove-Item "$env:APPDATA\WinRust\mods\view-bar-spotify.txt"
Remove-Item "$env:LOCALAPPDATA\Microsoft\WindowsApps\viewbar.cmd"
Remove-Item "$env:LOCALAPPDATA\WinRust\spotify-widget" -Recurse
```

## Credits

- **[WinRust](https://github.com/HuhDept/WinRust)** by [HuhDept](https://github.com/HuhDept) and its contributors: the taskbar and mod system this project depends on, and the source of the color palettes used to match the bar.
- **View Bar Spotify** by [jefimdev](https://github.com/jefimdev).

This is an independent project, not affiliated with or endorsed by WinRust or Spotify. Spotify is a trademark of Spotify AB. The tracks and artwork in the images are fictional.
