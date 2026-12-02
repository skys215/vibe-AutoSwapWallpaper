@echo off
setlocal
taskkill /IM auto_swap_wallpaper.exe /F >nul 2>&1
timeout /t 1 /nobreak >nul
set "TOOLCHAIN=C:\Users\skys2\.rustup\toolchains\stable-x86_64-pc-windows-msvc"
set "RUSTC=%TOOLCHAIN%\bin\rustc.exe"
set "PATH=%TOOLCHAIN%\bin;%PATH%"
call "%TOOLCHAIN%\bin\cargo.exe" build --release
if errorlevel 1 exit /b %errorlevel%
start "" "%~dp0target\x86_64-pc-windows-msvc\release\auto_swap_wallpaper.exe"
