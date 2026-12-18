@echo off
setlocal
title HeroForge Studio v7.3 - Native Rust Build & Launch
cd /d "%~dp0"

echo ============================================================
echo   HEROFORGE STUDIO v7.3 (NATIVE RUST - HP VICTUS TUNED)
echo ============================================================

where cargo >nul 2>nul
if errorlevel 1 (
    echo [ERROR] Rust toolchain not found.
    echo Install Rust once from: https://rustup.rs/
    echo During install, accept the default MSVC build tools option.
    echo.
    echo TIP: You can also upload this folder to GitHub to build the
    echo .exe automatically via .github\workflows\build-windows.yml!
    pause
    exit /b 1
)

echo [BUILD] Compiling optimized Rust release binary...
cargo build --release
if errorlevel 1 (
    echo [ERROR] Rust build failed. Check the compiler message above.
    pause
    exit /b 1
)

copy /Y "target\release\heroforge-studio.exe" "heroforge-studio.exe" >nul
echo [CHECK] Running native hardware pre-flight check...
heroforge-studio.exe --self-test

echo [LAUNCH] Starting HeroForge Studio v7.3 at http://127.0.0.1:8765 ...
start "" cmd /c "timeout /t 1 /nobreak >nul && (start msedge --app=http://127.0.0.1:8765 || start http://127.0.0.1:8765)"
heroforge-studio.exe
pause
