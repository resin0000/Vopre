@echo off
cd /d "%~dp0.."
set "PATH=%CD%\ffmpeg;%LocalAppData%\Microsoft\WinGet\Links;%PATH%"
set "PYTHONUTF8=1"

if not exist "venv\Scripts\pythonw.exe" (
  echo [Error] Virtual environment not found. Please run the installer bat first.
  pause
  exit /b 1
)

start "" "venv\Scripts\pythonw.exe" src\launcher.py
