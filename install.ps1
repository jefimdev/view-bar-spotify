# View Bar Spotify, by jefimdev
# Builds the widget, installs the mod into WinRust and starts it. Run it again to update.
$ErrorActionPreference = 'Stop'
$mods = "$env:APPDATA\WinRust\mods"
$dest = "$env:LOCALAPPDATA\WinRust\spotify-widget"

if (-not (Test-Path "$env:ProgramFiles\rs-search\rs-launcher.exe")) {
    throw 'WinRust was not found. Install it first: https://github.com/HuhDept/WinRust'
}
if (-not (Get-Command dotnet -ErrorAction SilentlyContinue)) {
    throw 'The .NET 10 SDK was not found. Install it first: https://dotnet.microsoft.com/download'
}

Get-Process SpotifyBarWidget -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
dotnet publish "$PSScriptRoot\src" -c Release -o $dest --nologo -v q
if ($LASTEXITCODE) { throw 'The build failed.' }

New-Item -ItemType Directory -Force $mods | Out-Null
Copy-Item "$PSScriptRoot\view-bar-spotify.txt" $mods -Force
# earlier name of this mod: both files together would start the widget twice
Remove-Item "$mods\spotify-widget.txt" -ErrorAction SilentlyContinue

# "viewbar" opens the widget and "viewbar off" closes it, from Win+R or any terminal
Copy-Item "$PSScriptRoot\viewbar.cmd" "$env:LOCALAPPDATA\Microsoft\WindowsApps" -Force

Start-Process "$dest\SpotifyBarWidget.exe" -WorkingDirectory $dest
Write-Host 'View Bar Spotify is installed and running. Play something to see it. Next time: viewbar (open) or viewbar off (close).'
