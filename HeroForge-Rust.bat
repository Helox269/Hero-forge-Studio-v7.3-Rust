@echo off
title HeroForge Studio v7.3 (Rust)
cd /d "%~dp0"

if not exist "heroforge-studio.exe" (
    call build.bat
    exit /b %errorlevel%
)

echo [LAUNCH] Starting HeroForge Studio v7.3 (Rust) at http://127.0.0.1:8765 ...
start "" cmd /c "timeout /t 1 /nobreak >nul && (start msedge --app=http://127.0.0.1:8765 || start http://127.0.0.1:8765)"
heroforge-studio.exe
pause
