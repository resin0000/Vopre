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
venv\Scripts\python.exe app.py
pause
