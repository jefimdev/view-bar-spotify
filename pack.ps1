# View Bar Spotify, by jefimdev
# Makes dist\View-Bar-Spotify.zip for the GitHub release: it installs on computers without .NET.
$ErrorActionPreference = 'Stop'
$out = "$PSScriptRoot\dist\View-Bar-Spotify"
if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out -Recurse -Force }

dotnet publish "$PSScriptRoot\src" -c Release -r win-x64 --self-contained -o "$out\app" --nologo -v q
if ($LASTEXITCODE) { throw 'The build failed.' }
Get-ChildItem -LiteralPath "$out\app" -Filter *.xml | Remove-Item

# licenses of the Microsoft components that go inside "app"
New-Item -ItemType Directory "$out\licenses" | Out-Null
$version = ([xml](Get-Content "$PSScriptRoot\src\SpotifyBarWidget.csproj")).SelectSingleNode("//PackageReference[@Include='Microsoft.Web.WebView2']").Version
$cache = ((dotnet nuget locals global-packages --list) -replace '^[^:]*:\s*', '').Trim()
Copy-Item "$cache\microsoft.web.webview2\$version\LICENSE.txt" "$out\licenses\WebView2-LICENSE.txt"
Copy-Item "$cache\microsoft.web.webview2\$version\NOTICE.txt" "$out\licenses\WebView2-NOTICE.txt"
$net = Split-Path (Get-Command dotnet).Source
Copy-Item "$net\LICENSE.txt" "$out\licenses\dotnet-LICENSE.txt"
Copy-Item "$net\ThirdPartyNotices.txt" "$out\licenses\dotnet-ThirdPartyNotices.txt"

foreach ($f in 'install.ps1', 'viewbar.cmd', 'view-bar-spotify.txt') { Copy-Item -LiteralPath "$PSScriptRoot\$f" $out }
Compress-Archive -LiteralPath $out "$out.zip" -Force
Write-Host "Ready: $out.zip"
