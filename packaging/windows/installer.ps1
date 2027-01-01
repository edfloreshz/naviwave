param(
    [Parameter(Mandatory)]
    [ValidateSet("x86_64", "aarch64")]
    [string]$Arch
)

$ErrorActionPreference = "Stop"
Set-Location "$PSScriptRoot\..\.."

function Confirm-Success {
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$target = "$Arch-pc-windows-msvc"
rustup target add $target
Confirm-Success
cargo build --release --locked --target $target
Confirm-Success

$metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
Confirm-Success
$env:NAVIWAVE_VERSION = ($metadata.packages | Where-Object name -eq "naviwave").version
$env:NAVIWAVE_ARCH = $Arch
$env:NAVIWAVE_BINARY = "$($metadata.target_directory)\$target\release\Naviwave.exe"

$iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
    $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
}
& $iscc "packaging\windows\installer.iss"
Confirm-Success
