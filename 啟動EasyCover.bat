@echo off
cd /d "%~dp0"
set "PATH=%~dp0ffmpeg;%LocalAppData%\Microsoft\WinGet\Links;%PATH%"
set "PYTHONUTF8=1"

if not exist "venv\Scripts\python.exe" (
  echo [Error] Virtual environment not found. Please run the installer bat first.
  pause
  exit /b 1
)

echo Starting EasyCover...
venv\Scripts\python.exe launcher.py
if errorlevel 1 (
  echo.
  echo [Error] EasyCover exited unexpectedly. If a package is missing, run the installer bat again.
  pause
)
