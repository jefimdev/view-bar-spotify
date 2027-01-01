@echo off
rem View Bar Spotify: "viewbar" opens it, "viewbar off" closes it
if /i "%~1"=="off" (
    start "" "%LOCALAPPDATA%\WinRust\spotify-widget\view-bar-spotify.exe" --close
) else (
    start "" "%LOCALAPPDATA%\WinRust\spotify-widget\view-bar-spotify.exe" %*
)
