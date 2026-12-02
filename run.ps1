$ErrorActionPreference = "Stop"

$process = Get-Process -Name "auto_swap_wallpaper" -ErrorAction SilentlyContinue
if ($process) {
    $process | Stop-Process -Force
    Start-Sleep -Milliseconds 500
}

$toolchain = "C:\Users\skys2\.rustup\toolchains\stable-x86_64-pc-windows-msvc"
$env:RUSTC = "$toolchain\bin\rustc.exe"
$env:PATH = "$toolchain\bin;" + $env:PATH
$cargo = "$toolchain\bin\cargo.exe"

& $cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

& ".\target\x86_64-pc-windows-msvc\release\auto_swap_wallpaper.exe"
