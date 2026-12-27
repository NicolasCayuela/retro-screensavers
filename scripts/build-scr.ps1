# Builds the screensavers and the settings window into dist\.
# Set $env:CARGO_TARGET_DIR to a short path if the project path is long
# (Windows limits paths to 260 characters and the linker can fail on deep paths).

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# Runs without the Visual C++ runtime, and leaves your user name out of the file.
$flags = '-C', 'target-feature=+crt-static', "--remap-path-prefix=$HOME=~"
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
cargo build --release --bins
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$release = Join-Path $targetDir 'release'
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null

# One program: its file name decides which screensaver it is.
$program = Join-Path $release 'screensaver-settings.exe'
$names = Select-String -Path src/savers.rs -Pattern '^        id: "(\w+)"' | ForEach-Object { $_.Matches[0].Groups[1].Value }
foreach ($name in $names) {
    Copy-Item -Force $program (Join-Path $dist "$name.scr")
}
Copy-Item -Force $program $dist
Get-ChildItem $dist | Select-Object Name, Length
