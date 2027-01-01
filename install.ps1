# View Bar Spotify, by jefimdev
# Installs the mod into WinRust and starts it. Run it again to update; -Uninstall removes the app (keeps settings unless -PurgeData is passed).
# Uses the ready "app" folder of the release zip. Without it, builds from src (needs Rust).
param([switch]$Uninstall, [switch]$PurgeData)
$ErrorActionPreference = 'Stop'
$programs = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
$mods = "$env:APPDATA\WinRust\mods"
$dest = "$env:LOCALAPPDATA\WinRust\spotify-widget"
$bin = "$env:LOCALAPPDATA\Microsoft\WindowsApps"
$releases = 'https://github.com/jefimdev/view-bar-spotify/releases'
$v1Files = @(
    'runtimes', 'web', 'videos.txt',
    'SpotifyBarWidget.exe', 'SpotifyBarWidget.dll', 'SpotifyBarWidget.deps.json', 'SpotifyBarWidget.runtimeconfig.json',
    'Microsoft.Web.WebView2.Core.dll', 'Microsoft.Web.WebView2.WinForms.dll', 'Microsoft.Web.WebView2.Wpf.dll', 'WebView2Loader.dll'
)

function Fail($text) { Write-Host $text -ForegroundColor Red; exit 1 }

function Get-Widget {
    $session = (Get-Process -Id $PID).SessionId
    $expectedExe = [IO.Path]::GetFullPath((Join-Path $dest 'view-bar-spotify.exe'))
    $expectedOld = [IO.Path]::GetFullPath((Join-Path $dest 'SpotifyBarWidget.exe'))
    Get-Process view-bar-spotify, SpotifyBarWidget -ErrorAction SilentlyContinue | Where-Object {
        if ($_.SessionId -ne $session) { return $false }
        try {
            $p = $_.Path
            if (-not $p) { return $false }
            $full = [IO.Path]::GetFullPath($p)
            if ($_.ProcessName -eq 'SpotifyBarWidget') {
                return $full.Equals($expectedOld, [StringComparison]::OrdinalIgnoreCase)
            }
            return $full.Equals($expectedExe, [StringComparison]::OrdinalIgnoreCase)
        } catch { return $false }
    }
}

# Version 1 was called SpotifyBarWidget: it is closed and replaced too.
# Asks the widget to close, like "viewbar off". A killed backdrop leaves Spotify's miniplayer huge and off screen.
function Close-Widget {
    $asked = $false
    for ($i = 0; $i -lt 40 -and (Get-Widget); $i++) {
        if (-not $asked) {
            foreach ($wp in (Get-Widget)) {
                try {
                    $e = [Threading.EventWaitHandle]::OpenExisting("ViewBarSpotify.rust.close.$($wp.Id)")
                    $asked = $e.Set() -or $asked
                    $e.Dispose()
                } catch {
                    # Legacy single-instance close event fallback for older builds of the same installation.
                    try { $e2 = [Threading.EventWaitHandle]::OpenExisting('SpotifyBarWidget.single.close'); $asked = $e2.Set() -or $asked; $e2.Dispose() } catch { }
                }
            }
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
    $failed = @()
    foreach ($f in "$mods\view-bar-spotify.txt", "$mods\spotify-widget.txt", "$bin\viewbar.cmd") {
        if (Test-Path -LiteralPath $f) {
            Remove-Item -LiteralPath $f -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $f) { $failed += $f }
        }
    }
    if ($PurgeData) {
        # files can take a moment to be let go
        for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $dest); $i++) {
            Remove-Item -LiteralPath $dest -Recurse -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $dest) { Start-Sleep -Milliseconds 500 }
        }
        if (Test-Path -LiteralPath $dest) { Fail "Some files are still in use. Delete this folder later: $dest" }
        if ($failed.Count -gt 0) { Fail "Some files could not be removed: $($failed -join ', ')" }
        Write-Host 'View Bar Spotify and its local settings/cache were removed.'
    } else {
        foreach ($name in @('view-bar-spotify.exe', 'cache', 'errors.log', 'diag.txt') + $v1Files) {
            $p = Join-Path $dest $name
            if (Test-Path -LiteralPath $p) {
                for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $p); $i++) {
                    Remove-Item -LiteralPath $p -Recurse -Force -ErrorAction SilentlyContinue
                    if (Test-Path -LiteralPath $p) { Start-Sleep -Milliseconds 250 }
                }
                if (Test-Path -LiteralPath $p) { $failed += $p }
            }
        }
        if ($failed.Count -gt 0) { Fail "Uninstall incomplete. Files still present: $($failed -join ', ')" }
        Write-Host "View Bar Spotify was removed. Your settings.ini and covers/ were kept in $dest (use -PurgeData to delete them)."
    }
    exit 0
}

if (-not [Environment]::Is64BitOperatingSystem -or [Environment]::OSVersion.Version.Build -lt 19041) {
    Fail 'View Bar Spotify needs 64-bit Windows 10 version 2004 or later, or Windows 11.'
}
if (-not (Test-Path -LiteralPath "$programs\rs-search\rs-launcher.exe")) {
    Fail 'WinRust was not found. Install it first: https://github.com/HuhDept/WinRust'
}

# validate all required companion files before closing the running widget
$modSrc = "$PSScriptRoot\view-bar-spotify.txt"
$cmdSrc = "$PSScriptRoot\viewbar.cmd"
foreach ($req in $modSrc, $cmdSrc) {
    if (-not (Test-Path -LiteralPath $req)) {
        Fail "Required file is missing next to install.ps1: $req. Extract the whole zip to a folder and run install.ps1 from there."
    }
}

# everything is ready before the running widget closes: a failed build changes nothing
$exe = "$PSScriptRoot\app\view-bar-spotify.exe"
if (-not (Test-Path -LiteralPath $exe)) {
    if (-not (Test-Path -LiteralPath "$PSScriptRoot\Cargo.toml")) {
        Fail 'Files are missing next to install.ps1. Extract the whole zip to a folder and run install.ps1 from there.'
    }
    # a terminal opened before Rust was installed does not have cargo in its PATH
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
    $cargo = @(Get-Command cargo -CommandType Application -ErrorAction SilentlyContinue | ForEach-Object { $_.Source }) + @("$cargoHome\bin\cargo.exe") | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $cargo) {
        Fail "This copy has to be built with Rust, which was not found.`nEasiest: download the ready version, which needs nothing else: $releases`nOr install Rust (https://rustup.rs) and run this again."
    }
    Write-Host 'Building. The first time needs internet and can take a few minutes...'
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
    $prevFlags = $env:CARGO_ENCODED_RUSTFLAGS
    $env:CARGO_ENCODED_RUSTFLAGS = (@('-Ctarget-feature=+crt-static', '-Clink-arg=/PDBALTPATH:%_PDB%', "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$rustupHome=rustup", "--remap-path-prefix=$PSScriptRoot=.") -join [char]0x1f)
    try {
        & $cargo build --release --locked --target x86_64-pc-windows-msvc --manifest-path "$PSScriptRoot\Cargo.toml" --target-dir "$PSScriptRoot\target"
    } finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $prevFlags
    }
    if ($LASTEXITCODE) { Fail "The build failed; the messages above say why. Nothing was changed. The ready version needs no build: $releases" }
    $exe = "$PSScriptRoot\target\x86_64-pc-windows-msvc\release\view-bar-spotify.exe"
}

if (-not (Test-Path -LiteralPath $exe)) { Fail "Missing executable: $exe" }

Close-Widget
New-Item -ItemType Directory -Force $dest, $mods, $bin | Out-Null

# Stage and back up all 3 files so any copy/replace error restores the exact prior state.
$tx = @(
    @{ Src = $exe;    Dst = "$dest\view-bar-spotify.exe"; Existed = $false; Swapped = $false; Staged = "$dest\view-bar-spotify.exe.new"; Bak = "$dest\view-bar-spotify.exe.bak" },
    @{ Src = $modSrc; Dst = "$mods\view-bar-spotify.txt"; Existed = $false; Swapped = $false; Staged = "$mods\view-bar-spotify.txt.new"; Bak = "$mods\view-bar-spotify.txt.bak" },
    @{ Src = $cmdSrc; Dst = "$bin\viewbar.cmd";           Existed = $false; Swapped = $false; Staged = "$bin\viewbar.cmd.new";           Bak = "$bin\viewbar.cmd.bak" }
)
$targetExe = $tx[0].Dst
foreach ($item in $tx) {
    if (Test-Path -LiteralPath $item.Bak) {
        Fail "A previous incomplete rollback left a backup file: $($item.Bak). Restore or remove it before retrying."
    }
}
try {
    foreach ($item in $tx) {
        Copy-Item -LiteralPath $item.Src -Destination $item.Staged -Force
        if (Test-Path -LiteralPath $item.Dst) {
            $item.Existed = $true
            Copy-Item -LiteralPath $item.Dst -Destination $item.Bak -Force
        }
    }
    foreach ($item in $tx) {
        Move-Item -LiteralPath $item.Staged -Destination $item.Dst -Force
        $item.Swapped = $true
    }
} catch {
    $installErr = $_
    $incomplete = @()
    foreach ($item in $tx) {
        if (Test-Path -LiteralPath $item.Staged) {
            Remove-Item -LiteralPath $item.Staged -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $item.Staged) { $incomplete += $item.Staged }
        }
        if ($item.Swapped) {
            if ($item.Existed -and (Test-Path -LiteralPath $item.Bak)) {
                Move-Item -LiteralPath $item.Bak -Destination $item.Dst -Force -ErrorAction SilentlyContinue
                if (Test-Path -LiteralPath $item.Bak) {
                    $incomplete += $item.Bak
                    continue
                }
            } elseif (-not $item.Existed -and (Test-Path -LiteralPath $item.Dst)) {
                Remove-Item -LiteralPath $item.Dst -Force -ErrorAction SilentlyContinue
                if (Test-Path -LiteralPath $item.Dst) {
                    $incomplete += $item.Dst
                    continue
                }
            }
        } elseif (Test-Path -LiteralPath $item.Bak) {
            # Item was never swapped; its unused backup must not block the next retry.
            Remove-Item -LiteralPath $item.Bak -Force -ErrorAction SilentlyContinue
        }
    }
    if ($incomplete.Count -gt 0) {
        Fail "Install failed ($installErr) and rollback was incomplete. Restore or clean up manually: $($incomplete -join ', ')"
    }
    foreach ($item in $tx) {
        if (Test-Path -LiteralPath $item.Bak) { Remove-Item -LiteralPath $item.Bak -Force -ErrorAction SilentlyContinue }
    }
    Fail "Install failed and previous state was restored: $installErr"
}
foreach ($item in $tx) {
    if (Test-Path -LiteralPath $item.Bak) { Remove-Item -LiteralPath $item.Bak -Force -ErrorAction SilentlyContinue }
}

# Remove only explicitly known version 1 files; never touch user .json/.xml/.exe/.dll files.
foreach ($name in $v1Files) {
    $p = Join-Path $dest $name
    if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Recurse -Force -ErrorAction SilentlyContinue }
}
# earlier name of this mod: both files together would start the widget twice
$oldMod = "$mods\spotify-widget.txt"
if (Test-Path -LiteralPath $oldMod) {
    Remove-Item -LiteralPath $oldMod -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $oldMod) {
        Fail "Old mod file could not be removed (would start twice): $oldMod"
    }
}

$proc = Start-Process -FilePath $targetExe -WorkingDirectory $dest -PassThru
Start-Sleep -Milliseconds 1000
if ($proc -and $proc.HasExited) {
    Fail "Installed, but the widget exited immediately (exit code $($proc.ExitCode)). Check $dest\errors.log."
}
Write-Host 'View Bar Spotify is installed and running. Play something to see it. Next time: viewbar (open) or viewbar off (close).'
$normBin = [IO.Path]::GetFullPath($bin).TrimEnd('\')
$inPath = ($env:PATH -split ';') | Where-Object { $_ } | ForEach-Object {
    try { [IO.Path]::GetFullPath([Environment]::ExpandEnvironmentVariables($_.Trim().Trim('"'))).TrimEnd('\') } catch { '' }
} | Where-Object { $_.Equals($normBin, [StringComparison]::OrdinalIgnoreCase) }
if (-not $inPath) { Write-Host "The viewbar command is not in your PATH. Use its full path: $bin\viewbar.cmd" }
