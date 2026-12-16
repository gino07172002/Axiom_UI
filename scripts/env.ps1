# Axiom UI Windows build environment helper.
# Reuses D:\rust_learn\.tools so Cargo/Rustup/TEMP never consume C: disk space.
$axiomTools = 'D:\rust_learn\.tools'
if (Test-Path $axiomTools) {
    $env:CARGO_HOME = Join-Path $axiomTools 'cargo'
    $env:RUSTUP_HOME = Join-Path $axiomTools 'rustup'
    $env:TEMP = Join-Path $axiomTools 'tmp'
    $env:TMP = $env:TEMP
    New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null
    $linker = Join-Path $axiomTools 'mingw64\bin'
    if (-not (Test-Path (Join-Path $linker 'gcc.exe'))) { $linker = 'D:\w64devkit\bin' }
    $env:PATH = "$env:CARGO_HOME\bin;$linker;$env:PATH"
}
$env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot '..\target'
