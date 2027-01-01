# View Bar Spotify, by jefimdev
# Makes dist\View-Bar-Spotify.zip for the GitHub release: one program that needs nothing else installed.
$ErrorActionPreference = 'Stop'
$out = "$PSScriptRoot\dist\View-Bar-Spotify"
$target = 'x86_64-pc-windows-msvc'
if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out -Recurse -Force }
if (Test-Path -LiteralPath "$out.zip") { Remove-Item -LiteralPath "$out.zip" -Force }

# Validate required companion files up front.
foreach ($req in 'install.ps1', 'viewbar.cmd', 'view-bar-spotify.txt', 'README.md') {
    $p = Join-Path $PSScriptRoot $req
    if (-not (Test-Path -LiteralPath $p)) { throw "Missing required file: $req" }
}

# the folders of whoever builds it stay out of the program
$prevFlags = $env:CARGO_ENCODED_RUSTFLAGS
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
$flags = '-Ctarget-feature=+crt-static', '-Clink-arg=/PDBALTPATH:%_PDB%', "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$rustupHome=rustup", "--remap-path-prefix=$PSScriptRoot=."
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
try {
    cargo build --release --locked --target $target --manifest-path "$PSScriptRoot\Cargo.toml" --target-dir "$PSScriptRoot\target\pack"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $prevFlags
}
if ($LASTEXITCODE) { throw 'The build failed.' }
$builtExe = "$PSScriptRoot\target\pack\$target\release\view-bar-spotify.exe"
if (-not (Test-Path -LiteralPath $builtExe)) { throw "Missing built executable: $builtExe" }

New-Item -ItemType Directory "$out\app", "$out\licenses" | Out-Null
Copy-Item -LiteralPath $builtExe "$out\app"

# project license if present
foreach ($lic in 'LICENSE', 'LICENSE.txt', 'LICENSE-MIT', 'LICENSE-APACHE') {
    $p = Join-Path $PSScriptRoot $lic
    if (Test-Path -LiteralPath $p) { Copy-Item -LiteralPath $p "$out\licenses\$lic" }
}

# licenses of bundled crates (MIT / Apache-2.0, case-insensitive)
$metaJson = cargo metadata --format-version 1 --locked --manifest-path "$PSScriptRoot\Cargo.toml"
if ($LASTEXITCODE) { throw 'cargo metadata failed.' }
$packages = ($metaJson | ConvertFrom-Json).packages
foreach ($pkg in $packages) {
    if (-not ($pkg.name -like 'windows*' -or $pkg.name -eq 'regex-lite')) { continue }
    $dir = Split-Path $pkg.manifest_path
    $found = Get-ChildItem -LiteralPath $dir -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(?i)license' }
    foreach ($f in $found) {
        Copy-Item -LiteralPath $f.FullName "$out\licenses\$($pkg.name)-$($f.Name)"
    }
}
$rustCopyright = "$(rustc --print sysroot)\share\doc\rust\COPYRIGHT-library.html"
if (Test-Path -LiteralPath $rustCopyright) {
    Copy-Item -LiteralPath $rustCopyright "$out\licenses\rust-COPYRIGHT.html"
}

foreach ($f in 'install.ps1', 'viewbar.cmd', 'view-bar-spotify.txt', 'README.md') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $f) $out
}
if (Test-Path -LiteralPath "$PSScriptRoot\docs") {
    Copy-Item -LiteralPath "$PSScriptRoot\docs" -Destination "$out\docs" -Recurse
}
Compress-Archive -LiteralPath $out "$out.zip" -Force
Write-Host "Ready: $out.zip"
