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

WinRust starts the widget every time you sign in. To update, get the latest files and run the script again.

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

## How it works

WinRust script mods can only show a line of text on the bar. This mod is a WinRust command mod ([`view-bar-spotify.txt`](view-bar-spotify.txt)) that starts a small WPF program, which draws the widget over the bar.

Track details come from the Windows media controls, so no Spotify login is needed. To avoid covering your icons, the widget looks at the taskbar area of the screen while it is visible. It makes no network requests and saves only its own settings.

## Uninstall

Right-click the widget and choose **Close widget**, then run:

```powershell
Remove-Item "$env:APPDATA\WinRust\mods\view-bar-spotify.txt"
Remove-Item "$env:LOCALAPPDATA\WinRust\spotify-widget" -Recurse
```

## Credits

- **[WinRust](https://github.com/HuhDept/WinRust)** by [HuhDept](https://github.com/HuhDept) and its contributors: the taskbar and mod system this project depends on, and the source of the color palettes used to match the bar.
- **View Bar Spotify** by [jefimdev](https://github.com/jefimdev).

This is an independent project, not affiliated with or endorsed by WinRust or Spotify. Spotify is a trademark of Spotify AB. The tracks and artwork in the images are fictional.
