# View Bar Spotify, by jefimdev
# Installs the mod into WinRust and starts it. Run it again to update; -Uninstall removes everything.
# Uses the ready "app" folder of the release zip. Without it, builds from src (needs the .NET 10 SDK).
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$programs = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
$mods = "$env:APPDATA\WinRust\mods"
$dest = "$env:LOCALAPPDATA\WinRust\spotify-widget"
$bin = "$env:LOCALAPPDATA\Microsoft\WindowsApps"
$releases = 'https://github.com/jefimdev/view-bar-spotify/releases'

function Fail($text) { Write-Host $text -ForegroundColor Red; exit 1 }

function Get-Widget {
    $session = (Get-Process -Id $PID).SessionId
    Get-Process SpotifyBarWidget -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session }
}

# Asks the widget to close, like "viewbar off". A killed backdrop leaves Spotify's miniplayer huge and off screen.
function Close-Widget {
    $asked = $false
    for ($i = 0; $i -lt 40 -and (Get-Widget); $i++) {
        if (-not $asked) {
            try { $e = [Threading.EventWaitHandle]::OpenExisting('SpotifyBarWidget.single.close'); $asked = $e.Set(); $e.Dispose() } catch { }
        }
        Start-Sleep -Milliseconds 250
    }
    $left = Get-Widget
    if ($left) {
        Write-Host 'The widget did not close by itself and was stopped. If the Spotify miniplayer looks wrong, close and open Spotify.'
        $left | Stop-Process -Force
        $left | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    }
}

if ($Uninstall) {
    Close-Widget
    foreach ($f in "$mods\view-bar-spotify.txt", "$bin\viewbar.cmd") { if (Test-Path $f) { Remove-Item $f -Force } }
    # the browser of the previews can take a moment to let go of its files
    for ($i = 0; $i -lt 10 -and (Test-Path $dest); $i++) {
        Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
        if (Test-Path $dest) { Start-Sleep -Milliseconds 500 }
    }
    if (Test-Path $dest) { Fail "Some files are still in use. Delete this folder later: $dest" }
    Write-Host 'View Bar Spotify was removed.'
    exit 0
}

if (-not [Environment]::Is64BitOperatingSystem -or [Environment]::OSVersion.Version.Build -lt 19041) {
    Fail 'View Bar Spotify needs 64-bit Windows 10 version 2004 or later, or Windows 11.'
}
if (-not (Test-Path "$programs\rs-search\rs-launcher.exe")) {
    Fail 'WinRust was not found. Install it first: https://github.com/HuhDept/WinRust'
}

# everything is ready before the running widget closes: a failed build changes nothing
$from = "$PSScriptRoot\app"
if (-not (Test-Path -LiteralPath "$from\SpotifyBarWidget.exe")) {
    if (-not (Test-Path -LiteralPath "$PSScriptRoot\src\SpotifyBarWidget.csproj")) {
        Fail 'Files are missing next to install.ps1. Extract the whole zip to a folder and run install.ps1 from there.'
    }
    # the dotnet in PATH can be the 32-bit one, or missing in a terminal opened before the SDK was installed
    $all = @("$programs\dotnet\dotnet.exe") + @(Get-Command dotnet -CommandType Application -ErrorAction SilentlyContinue | ForEach-Object { $_.Source })
    $found = @()
    $dotnet = $null
    foreach ($d in $all) {
        if ($dotnet -or -not (Test-Path $d)) { continue }
        $sdks = @(& $d --list-sdks | ForEach-Object { "$_".Split(' ')[0] })
        if ($sdks -match '^[1-9]\d\.') { $dotnet = $d } else { $found += $sdks }
    }
    if (-not $dotnet) {
        $why = if ($found) { "only an older .NET SDK was found ($(($found | Select-Object -Unique) -join ', '))" } else { 'no .NET SDK was found (the .NET runtime alone is not enough)' }
        Fail "This copy has to be built with the .NET 10 SDK, but $why.`nEasiest: download the ready version, which does not need .NET: $releases`nOr install the .NET 10 SDK and run this again: https://dotnet.microsoft.com/download/dotnet/10.0"
    }
    $from = "$dest.new"
    if (Test-Path $from) { Remove-Item $from -Recurse -Force }
    Write-Host 'Building. The first time needs internet and can take a few minutes...'
    & $dotnet publish "$PSScriptRoot\src" -c Release -o $from --nologo -v q
    if ($LASTEXITCODE) { Fail "The build failed; the messages above say why. Nothing was changed. The ready version needs no build: $releases" }
}

Close-Widget
New-Item -ItemType Directory -Force $dest, $mods, $bin | Out-Null
# old program files go away; settings.ini, the browser data and anything else stay
Get-ChildItem $dest | Where-Object { $_.Name -eq 'runtimes' -or $_.Extension -in '.dll', '.exe', '.json', '.xml' } | Remove-Item -Recurse -Force
Get-ChildItem -LiteralPath $from | Copy-Item -Destination $dest -Recurse -Force
if ($from -eq "$dest.new") { Remove-Item $from -Recurse -Force }

Copy-Item -LiteralPath "$PSScriptRoot\view-bar-spotify.txt" $mods -Force
# earlier name of this mod: both files together would start the widget twice
Remove-Item "$mods\spotify-widget.txt" -ErrorAction SilentlyContinue

# "viewbar" opens the widget and "viewbar off" closes it, from Win+R or any terminal
Copy-Item -LiteralPath "$PSScriptRoot\viewbar.cmd" $bin -Force

Start-Process "$dest\SpotifyBarWidget.exe" -WorkingDirectory $dest
Write-Host 'View Bar Spotify is installed and running. Play something to see it. Next time: viewbar (open) or viewbar off (close).'
if (($env:PATH -split ';').TrimEnd('\') -notcontains $bin) { Write-Host "The viewbar command is not in your PATH. Use its full path: $bin\viewbar.cmd" }
