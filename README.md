<h1 align="center">View Bar Spotify</h1>

<p align="center">A now-playing widget and desktop music backdrop for the <a href="https://github.com/HuhDept/WinRust">WinRust</a> taskbar.</p>

<p align="center"><img src="docs/demo.gif" alt="The widget opening in the taskbar, showing the preview card, changing track, seeking, changing volume and switching styles"></p>

> [!IMPORTANT]
> This is a mod for WinRust, not a standalone app. **[WinRust](https://github.com/HuhDept/WinRust) must be installed.**

## Highlights

- **Taskbar widget** — Glass look by default (or match your bar), cover-based accent color, automatic placement (above bottom docks, below top docks, inside full-width bars), up to 4 monitors.
- **Desktop backdrop** — active by default in **Subtle motion** mode (`Off`, `Subtle motion`, `Dynamic`, `Static`), keeping your normal wallpaper when no video or tunnel is playing.
- **Synced lyrics & audio spectrum** — optional word-synced lyrics (**off** by default — toggle from the panel button or **Settings**), live 34-band FFT visualizer, stabilized panel/cover motion, and optional bass drop shockwave (**off** by default).
- **Music video & motion artwork** — mirrors Spotify Desktop's full video first, falling back to Apple's muted looping preview (`1920w` max) and optional Apple Music animated album covers.
- **Simple Settings & quick menu** — 4-tab Settings window with short descriptions under every option, dynamic option hiding (hides controls that do not apply to the active mode), and a compact right-click menu.
- **No Spotify login or plugins** — no Spotify account, external client plugins, or API keys needed. Languages: English, Portuguese, French (auto-detected).

<p align="center"><img src="docs/preview.png" alt="Preview card with album art, track details and playback controls"></p>

| Match the bar | Glass (default)* | Compact |
|:---:|:---:|:---:|
| <img src="docs/style-bar.png" width="228" alt="Widget in the bar's own style"> | <img src="docs/style-glass.png" width="228" alt="Widget in the Glass style"> | <img src="docs/style-compact.png" width="228" alt="Widget in compact mode"> |

<sub>*`style-glass.png` predates the removal of the legacy ring indicator around the taskbar cover.</sub>

## Requirements & Install

- **WinRust** with `topbar` and `rust-search` (`rust-explorer` is also needed for the desktop backdrop).
- **Windows 11 x64** (Windows 10 2004+ should work but is untested).

1. Download `View-Bar-Spotify.zip` from [Releases](https://github.com/jefimdev/view-bar-spotify/releases) and extract it.
2. Open PowerShell in the extracted folder and run (do **not** run as administrator):

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

WinRust starts the widget on sign-in. Manual commands (`Win+R` or terminal): `viewbar` to open, `viewbar off` to close, `viewbar --diag` for diagnostics (requires `%LOCALAPPDATA%\Microsoft\WindowsApps` on `PATH`; otherwise run `viewbar.cmd` by full path).

> Note: installing cleans known legacy v1 files and folders (`web/`, `runtimes/`, `SpotifyBarWidget.*`, `videos.txt`). Personal `.json`/`.xml`/`.exe`/`.dll` files, `settings.ini`, and `covers/` are preserved.

<details>
<summary>Build from source & diagnostics</summary>

Clone the repo and run `install.ps1` (without the `app` folder it builds from `src`, requiring [Rust](https://rustup.rs) + Visual Studio C++ build tools).

- `cargo test --locked` — offline unit tests (**94 passed, 0 failed**)
- `cargo test --locked -- --ignored --test-threads=1` — live/visual tests (5 local Direct3D tests + 3 online tests; run locally with a desktop session)
- `cargo build --release --locked` — optimized release binary
- `view-bar-spotify.exe --diag` — saves `diag.txt` with monitors, refresh rates, cache size, and active settings
- `fx/compilar.sh` — rebuilds shaders after editing `fx/fundo.hlsl` (needs Git Bash / MSYS2 and the Windows SDK `fxc.exe`)

</details>

## Controls

<p align="center"><img src="docs/backdrop.jpg" alt="Desktop player with album art, visualizer and controls"></p>

| Where | Action | Result |
|---|---|---|
| **Taskbar widget** | Hover | Preview card (optional 1-line or 3-line lyrics) |
| | Scroll | Active player volume |
| | Click progress bar / cover | Seek / focus player |
| | Drag | Move horizontally along the bar |
| | Right-click | Quick menu (`Settings…`, `Reload app`, `Desktop backdrop`, `Lyrics`, `Music tunnel`, `Keep icons over video`, `Clear cache`, `Reset position`, `Reset 3D position`, `Close widget` — hides pill only, restore with `Ctrl+Alt+S` — `Close app` — exits widget & backdrop) |
| **Desktop panel** | Drag empty space | Move the panel (stays locked until release) |
| | `Ctrl` + double-click | Reset panel position |
| | Top-right button | Cycle **Lyrics → 3D Title → Panel only → Lyrics** |
| | Drag progress bar | Live scrub & timestamp preview |
| | Click a lyric line | Seek directly to that line or syllable |
| | `Shift` + wheel | Adjust lyrics offset (±50 ms, saved in `settings.ini`, ±5 s max) |
| | Double-click empty desktop | Hide/show desktop icons while video plays (panel, controls, and lyrics stay clickable during video; use **Keep icons over video** in the right-click menu to toggle icons back anytime) |
| **Global shortcuts** | `Ctrl+Alt+S` | Show/hide widget (`Ctrl+Alt+Home` on AltGr keyboards) |
| | `Ctrl+Alt+Up` / `Down` | Active player volume (±5%) |

<details>
<summary>Customizing shortcuts in <code>settings.ini</code></summary>

Add any line to `%LOCALAPPDATA%\WinRust\spotify-widget\settings.ini` and restart:

```ini
hotkey_toggle=Ctrl+Alt+S
hotkey_volume_up=Ctrl+Alt+Up
hotkey_volume_down=Ctrl+Alt+Down
# Optional (only registered when set):
hotkey_backdrop=Ctrl+Alt+B
hotkey_lyrics=Ctrl+Alt+L
hotkey_tunnel=Ctrl+Alt+T
hotkey_sync_up=Ctrl+Alt+OemPlus   # active while lyrics are enabled
hotkey_sync_down=Ctrl+Alt+OemMinus # active while lyrics are enabled
# Set atalhos=nao to disable all global shortcuts
```

</details>

## Settings Overview

Open **Settings…** from the taskbar right-click menu or by right-clicking the desktop panel. Every option has a short description, and irrelevant sub-options hide automatically when their parent toggle is off.

| Tab | What's inside |
|---|---|
| **General** | Backdrop mode (`Off` / `Subtle motion` / `Dynamic` / `Static`), real monitor selector + **All screens**, look presets (*Default*, *Minimal*, *Glass*, *Cinema*, *Cover Match*), taskbar style, compact mode, hover card, idle hide delay, other music apps, reset all positions (widget + backdrop panel) |
| **Music** | Synced lyrics, fast dim, hover card lines, sync offset (`ms`), animated album cover, music video (`Full video first` / `Immediate preview while loading`), video dim/tint/smoke, Music Tunnel (off by default), web player extras (animated cover, video, and tunnel controls hide automatically in **Static** mode) |
| **Visuals** | Wallpaper type (`Your wallpaper` / `Album art` / `Scenery` / `Custom picture`), darken/blur, audio reactivity, drop shockwave (off by default), 3D title effect, ring, spheres, panel size/opacity, clock corner/size, clear cache (deletes `cache/`), restore defaults (keeps wallpaper file, backdrop mode, widget behavior, screen selection, custom TTML feeds, cache quota, and hotkeys) |
| **About** | Project repo, authors (with cached GitHub avatars), and credited services/projects |

**Live wallpapers**: works cleanly behind desktop icons with **Sucrose Wallpaper**, **Lively Wallpaper**, and **Wallpaper Engine**.  
**Frame rate**: timer-driven rendering (~60 fps cap on AC power under standard Windows timer resolution; drops to 30 fps on battery). High-refresh displays (120 / 144 / 180 Hz, up to a 600 Hz display refresh cap) request shorter timer intervals (down to 4 ms), though actual presented fps is governed by Windows timer granularity and DWM composition.

## Compatible Players

| Player / Site | Status | Notes |
|---|---|---|
| **Spotify Desktop** | **Tested live** | Full experience: live video mirroring (keep Spotify open), preview fallback, lyrics, motion artwork, volume, focus, Shuffle/Repeat/Seek |
| **Spotify Web** | **Tested live** | Verified via Deezer/iTunes; Shuffle/Repeat are usually disabled by browser MediaSession |
| **YouTube Music Web** | **Tested live** | Cleans `- Topic`, `VEVO`, `(Official Audio)`, and `&` collaborations; recovers album name; rare crowd-sourced LRCLIB entries can still be mislabeled |
| **Apple Music** (Store), **iTunes**, **Deezer** (PC/Web), **TIDAL**, **SoundCloud** (PC/Web), **Qobuz**, **YouTube Music** (app), **MusicBee**, **foobar2000**, **AIMP**, **Winamp**, **Dopamine**, **Windows Media Player** (`zunemusic`) | **Not manually tested yet** | Share the same Windows SMTC, process/volume mapping, and reference-matching pipeline — may still have player-specific bugs |
| **Browsers** (Chrome, Edge, Firefox, Brave, Opera, Vivaldi, Zen, Arc, Floorp, Waterfox, LibreWolf) | Partial | Windows SMTC does not expose tab URLs, so music videos on regular YouTube can trigger the backdrop; vlogs/podcasts are filtered out |

- **Amazon Music** is not supported. **VLC** is explicitly excluded so movies do not trigger music mode.
- Unofficial YouTube stream extractors (`yt-dlp`, InnerTube, Piped/Invidious) are not used to keep the mod lightweight and standalone.

## Privacy & Online Services

Track info comes from Windows media controls (SMTC). Audio reactivity uses an in-memory WASAPI loopback **2048-sample FFT** (~23.4 Hz bin resolution at 48 kHz) on the default console audio output (no audio is recorded or sent). Volume controls adjust the player app's active audio session(s) independently (falling back to inactive sessions only when none are active). Spotify's full video is mirrored by Windows like an Alt+Tab thumbnail (briefly moving Spotify's miniplayer off-screen via UI Automation, which can momentarily trigger focus changes).

| Feature | Default | Endpoints | Data sent |
|---|---|---|---|
| Video preview fallback | **On** | `itunes.apple.com`, `mzstatic.com` / `apple.com` | Title, lead artist, Windows region + `US` |
| Lyrics (parallel, best score wins) | Off | `lyrics-api.boidu.dev`, `unison.betterlyrics.org`, `music.163.com`, `lrclib.net` | Title, artist, album, duration |
| Browser song check | **On** | `api.deezer.com`, `itunes.apple.com` | Cleaned title/artist candidates, region + `US` |
| Motion artwork | Off | `itunes.apple.com`, `music.apple.com`, `mzstatic.com`, local `covers/*.mp4` / `.m4v` | Title, artist, album, region + `US` |
| Cover art fallback | Off (with Motion artwork) | `itunes.apple.com`, `api.deezer.com` (`dzcdn.net`), `www.theaudiodb.com`, `music.163.com` (`music.126.net`) | Title, lead artist, album |
| Author avatars | When opening About tab | `avatars.githubusercontent.com` | Standard image fetch (cached locally) |

<details>
<summary>Defaults, cache & advanced config</summary>

- **Default values**: `estilo=glass`, `fundo=calmo`, `fundo_tipo=original`, `lyrics=nao`, `other_player_extras=sim`, `fundo_efeito=rodizio`, `painel_tamanho=85`, `painel_solidez=70`, `clipe=sim`, `clipe_escurecer=36`, `clipe_cor=12`, `clipe_fumaca=28`, `relogio=inferiordireito`, `cor=capa`, `anel=sim`, `esferas=sim`, `music_tunnel=nao`, `art_motion=nao`, `drop_wave=nao`.
- **Local files** (next to `settings.ini`): `errors.log` (error codes, settings warnings, panic file/line — never track names, rotated to `errors.log.1` above ~58 KB), optional `diag.txt` (`--diag`), and `cache/` (`clip`, `ttml`, `unison`, `yrc`, `lrc`, `motion`, `songref` with FNV-1a hashed filenames, 7-day TTL, and a `cache_max_mb` quota of 10 MB – 2 GB, default **250 MB**; note `songref` stores canonical title/artist/album inside the cached file; `avatars/` is cached by handle outside the quota but included in the displayed size; **Clear cache** removes the entire `cache/` directory).
- **Restore defaults keeps**: `fundo`, `fundo_imagem`, `cor`, `compacto`, `previa`, `sumir`, `outros`, `backdrop_monitor`, `monitores`, `posicao`, `posicao2..4`, `fundo_lugar_<dev>`, `icons_visible`, `lyrics_ttml_1..3`, `cache_max_mb`, `atalhos`, and `hotkey_*`.
- **Custom TTML feeds** (optional in `settings.ini`): `lyrics_ttml_1` .. `lyrics_ttml_3` with `{title}`, `{artist}`, `{album}`, `{duration}`.
- **Lyrics ranking**: verified artist matches always beat unverified title+duration fallbacks; full word-synced lyrics (≥ 4 word-timed lines or ≥ 50% of voiced lines from Unison / cached TTML / NetEase `yrc`) sit in the top tier, partial word-synced scores proportionally above line-synced (LRCLIB / `lrc`), then duration and album match.
- **Video previews & motion artwork**: strict `1920w` maximum (larger streams are skipped); HLS playlists prefer H.264/AVC (`avc1`) when available, falling back to non-AVC only if no AVC stream is present.
- **Query cleanup**: removes `- Topic`, `VEVO`, `Official`, `(Official Audio)`, and `feat.`/`ft.` outside parentheses, and splits `&` / `x` / `/` in artist search terms so iTunes and Deezer return clean matches for collaborations.

</details>

Like any website, online services see your IP address.

## Known Limits

- Horizontal, visible taskbar required (no vertical, auto-hidden, or fullscreen bars; on some WinRust styles like Oxid only the cover shows).
- Manually tested on **Windows 11**, **2560×1080 @ 180 Hz**, with **Spotify Desktop**, **Spotify Web**, and **YouTube Music Web** only.
- Spotify Desktop full-video mirroring depends on Spotify's window layout (an update can break it; Apple preview fallback still works).
- Crowd-sourced lyrics databases (like LRCLIB) occasionally contain mislabeled entries for specific songs.

If something breaks, open an issue with `%LOCALAPPDATA%\WinRust\spotify-widget\errors.log`.

## Uninstall

```powershell
# Keeps your settings.ini and covers/
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Uninstall

# Also deletes the entire %LOCALAPPDATA%\WinRust\spotify-widget folder (settings.ini, logs, cache/, covers/, etc.)
powershell -ExecutionPolicy Bypass -File .\install.ps1 -Uninstall -PurgeData
```

## Credits

- **[WinRust](https://github.com/HuhDept/WinRust)** by [HuhDept](https://github.com/HuhDept) — taskbar and mod system.
- **View Bar Spotify** by [jefimdev](https://github.com/jefimdev).
- **3D Backdrop v2, Music Tunnel, Lyrics & enhancements** by **[3rgoune](https://github.com/3rgoune)** (GitHub & Discord) · `3rgoune@proton.me`.
- **Lyrics & media services**: [Unison](https://github.com/better-lyrics/unison), [LRCLIB](https://lrclib.net), [lyrics-api.boidu.dev](https://lyrics-api.boidu.dev), NetEase Cloud Music, Apple Music, Deezer, TheAudioDB.

Independent project, not affiliated with or endorsed by WinRust or Spotify. Spotify is a trademark of Spotify AB.
