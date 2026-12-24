# Builds the package for the Microsoft Store, unsigned: the Store signs it.
# -Name, -Publisher and -PublisherName are on the app's "Product identity" page in Partner Center.
#   powershell -ExecutionPolicy Bypass -File packaging\make-package.ps1 -Name ... -Publisher "CN=..." -PublisherName "..." -MakeAppx <path to makeappx.exe>
param(
    [Parameter(Mandatory)][string]$Name,
    [Parameter(Mandatory)][string]$Publisher,
    [Parameter(Mandatory)][string]$PublisherName,
    [Parameter(Mandatory)][string]$MakeAppx,
    [string]$Title = 'Tiles Snow'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
# Keeps the builder's user folder out of the program.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
cargo build --release --locked --manifest-path "$root\Cargo.toml"
if ($LASTEXITCODE) { throw 'The build failed.' }

$out = "$root\target\package"
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory $out | Out-Null
Copy-Item -Recurse "$PSScriptRoot\Assets" $out
Copy-Item "$root\target\release\tiles-snow.exe" "$out\TilesSnow.exe"
Copy-Item "$root\LICENSE", "$root\THIRD-PARTY-NOTICES.md" $out

$version = (Select-String '^version = "(.+)"' "$root\Cargo.toml").Matches[0].Groups[1].Value + '.0'
$text = [IO.File]::ReadAllText("$PSScriptRoot\AppxManifest.xml")
$values = @{ NAME = $Name; PUBLISHER = $Publisher; PUBLISHERNAME = $PublisherName; TITLE = $Title; VERSION = $version }
foreach ($key in $values.Keys) { $text = $text.Replace("@$key@", [Security.SecurityElement]::Escape($values[$key])) }
[IO.File]::WriteAllText("$out\AppxManifest.xml", $text)

& $MakeAppx pack /o /d $out /p "$root\target\TilesSnow-$version.msix"
if ($LASTEXITCODE) { throw 'makeappx failed.' }
