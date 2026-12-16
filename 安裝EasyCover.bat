@echo off
chcp 65001 >nul
setlocal enabledelayedexpansion
cd /d "%~dp0"

echo ==============================================
echo   EasyCover Windows 一鍵安裝精靈
echo ==============================================
echo.

:: ---------------------------------------------------------
:: 1. 檢查並安裝 Python 3.11
:: ---------------------------------------------------------
call :find_python
if defined PY_EXE goto :python_ok

echo [提示] 尚未偵測到 Python 3.10～3.12（推薦 Python 3.11）。
where winget >nul 2>&1
if errorlevel 1 (
  echo [錯誤] 系統找不到 winget，請手動下載安裝 Python 3.11：
  echo   https://www.python.org/downloads/release/python-3119/
  echo   （安裝時請勾選 Add python.exe to PATH）
  goto :fail
)

echo 正在透過 winget 自動安裝 Python 3.11，請稍候...
winget install --id Python.Python.3.11 -e --source winget --accept-package-agreements --accept-source-agreements
call :find_python
if not defined PY_EXE (
  echo [提示] Python 3.11 安裝完畢但可能需要重新開啟安裝精靈讓 PATH 生效。
  echo        請關閉此視窗後，再次雙擊「安裝EasyCover.bat」。
  goto :fail
)

:python_ok
echo [OK] Python："!PY_EXE!" !PY_ARGS!

:: ---------------------------------------------------------
:: 2. 檢查並安裝 FFmpeg
:: ---------------------------------------------------------
set "PATH=%~dp0ffmpeg;%LocalAppData%\Microsoft\WinGet\Links;%PATH%"
where ffmpeg >nul 2>&1
if not errorlevel 1 goto :ffmpeg_ok

echo.
echo [提示] 尚未偵測到 FFmpeg。
where winget >nul 2>&1
if errorlevel 1 (
  echo [警告] 找不到 winget，無法自動安裝 FFmpeg。
  echo        請手動下載：https://www.gyan.dev/ffmpeg/builds/
  echo        解壓後把 ffmpeg.exe 與 ffprobe.exe 放入 EasyCover\ffmpeg\ 資料夾。
  goto :ffmpeg_done
)

echo 正在透過 winget 自動安裝 FFmpeg，請稍候...
winget install --id Gyan.FFmpeg -e --source winget --accept-package-agreements --accept-source-agreements
where ffmpeg >nul 2>&1
if errorlevel 1 (
  echo [提醒] FFmpeg 安裝完成後若仍顯示未偵測，重開「啟動EasyCover.bat」通常即可抓到。
  goto :ffmpeg_done
)

:ffmpeg_ok
echo [OK] FFmpeg 已就緒

:ffmpeg_done

:: ---------------------------------------------------------
:: 3. 選擇 GPU（NVIDIA CUDA）或純 CPU 模式
:: ---------------------------------------------------------
echo.
set "DEFAULT_ACCEL=2"
nvidia-smi >nul 2>&1
if not errorlevel 1 (
  set "DEFAULT_ACCEL=1"
  echo [OK] 已偵測到 NVIDIA 顯示卡，建議使用 GPU 加速模式。
) else (
  echo [提示] 未偵測到 NVIDIA 顯示卡，建議使用純 CPU 模式。
)

echo.
echo 請選擇 PyTorch 與 ONNX Runtime 安裝版本：
echo   [1] NVIDIA GPU 加速版（CUDA 12.4，有獨立 N 卡強烈推薦）
echo   [2] 純 CPU 版（無 NVIDIA 顯示卡時使用）
set "ACCEL_CHOICE="
set /p "ACCEL_CHOICE=請輸入選項 [預設 !DEFAULT_ACCEL!]："
if "!ACCEL_CHOICE!"=="" set "ACCEL_CHOICE=!DEFAULT_ACCEL!"

:: ---------------------------------------------------------
:: 4. 建立虛擬環境並安裝所有相依套件
:: ---------------------------------------------------------
if not exist "venv\Scripts\python.exe" (
  echo.
  echo 正在建立虛擬環境 venv...
  "!PY_EXE!" !PY_ARGS! -m venv venv
  if errorlevel 1 (
    echo [錯誤] 建立虛擬環境失敗。
    goto :fail
  )
)

set "VENV_PY=%~dp0venv\Scripts\python.exe"
echo.
echo 正在更新 pip...
"%VENV_PY%" -m pip install --upgrade pip
if errorlevel 1 goto :fail

echo.
if "!ACCEL_CHOICE!"=="1" (
  echo 正在安裝 PyTorch (CUDA 12.4) 與 onnxruntime-gpu...
  "%VENV_PY%" -m pip install torch torchaudio torchvision --index-url https://download.pytorch.org/whl/cu124
  if errorlevel 1 goto :fail
  "%VENV_PY%" -m pip install onnxruntime-gpu
  if errorlevel 1 goto :fail
) else (
  echo 正在安裝 PyTorch (CPU) 與 onnxruntime...
  "%VENV_PY%" -m pip install torch torchaudio torchvision --index-url https://download.pytorch.org/whl/cpu
  if errorlevel 1 goto :fail
  "%VENV_PY%" -m pip install onnxruntime
  if errorlevel 1 goto :fail
)

echo.
echo 正在安裝 EasyCover 相依套件（requirements.txt）...
"%VENV_PY%" -m pip install -r requirements.txt
if errorlevel 1 goto :fail

echo.
echo 正在安裝分軌與轉譜核心（audio-separator、basic-pitch）...
"%VENV_PY%" -m pip install --no-deps audio-separator basic-pitch
if errorlevel 1 goto :fail

:: ---------------------------------------------------------
:: 5. 啟動互動式模型下載精靈（可選 GAME 大中小＋核心分離模型）
:: ---------------------------------------------------------
echo.
"%VENV_PY%" setup_wizard.py

echo.
echo ==============================================
echo   安裝精靈執行完成！
echo   雙擊「啟動EasyCover.bat」即可開始使用。
echo ==============================================
pause
exit /b 0

:find_python
set "PY_EXE="
set "PY_ARGS="
py -3.11 --version >nul 2>&1
if not errorlevel 1 (
  set "PY_EXE=py"
  set "PY_ARGS=-3.11"
  exit /b 0
)
if exist "%LocalAppData%\Programs\Python\Python311\python.exe" (
  set "PY_EXE=%LocalAppData%\Programs\Python\Python311\python.exe"
  exit /b 0
)
python -c "import sys; raise SystemExit(0 if (3,10) <= sys.version_info[:2] <= (3,12) else 1)" >nul 2>&1
if not errorlevel 1 (
  set "PY_EXE=python"
  exit /b 0
)
exit /b 1

:fail
echo.
echo 安裝未完成，請依上方提示排解後重新執行「安裝EasyCover.bat」。
pause
exit /b 1
