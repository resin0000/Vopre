param(
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
[Console]::InputEncoding  = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding           = [System.Text.Encoding]::UTF8
$env:PYTHONUTF8           = "1"
$env:PYTHONIOENCODING     = "utf-8"

$RootDir = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $RootDir

function Refresh-SessionPath {
    $machinePath = [Environment]::GetEnvironmentVariable("Path", "Machine")
    $userPath    = [Environment]::GetEnvironmentVariable("Path", "User")
    $extra = @(
        (Join-Path $RootDir "ffmpeg"),
        (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Links")
    )
    $parts = @()
    foreach ($p in ($extra + ($userPath -split ";") + ($machinePath -split ";"))) {
        if ($p -and -not ($parts -contains $p)) {
            $parts += $p
        }
    }
    $env:PATH = ($parts -join ";")
}

function Find-Python {
    # 1. py launcher -3.11
    if (Get-Command py -ErrorAction SilentlyContinue) {
        try {
            & py -3.11 --version *> $null
            if ($LASTEXITCODE -eq 0) {
                return @{ Exe = "py"; Args = @("-3.11") }
            }
        } catch {}
    }

    # 2. Common Python 3.11 install paths
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA "Programs\Python\Python311\python.exe"),
        "C:\Program Files\Python311\python.exe",
        "C:\Python311\python.exe"
    )
    foreach ($cand in $candidates) {
        if (Test-Path $cand) {
            return @{ Exe = $cand; Args = @() }
        }
    }

    # 3. python on PATH if version is 3.10 ~ 3.12
    $pyCmd = Get-Command python -ErrorAction SilentlyContinue
    if ($pyCmd) {
        try {
            $ver = & $pyCmd.Source -c "import sys; print(f'{sys.version_info.major}.{sys.version_info.minor}')" 2>$null
            if ($LASTEXITCODE -eq 0 -and ($ver -in @("3.10", "3.11", "3.12"))) {
                return @{ Exe = $pyCmd.Source; Args = @() }
            }
        } catch {}
    }
    return $null
}

function Run-Checked {
    param(
        [string]$Exe,
        [string[]]$ArgList,
        [string]$StepName
    )
    Write-Host ""
    Write-Host ">>> $StepName" -ForegroundColor Cyan
    if ($DryRun) {
        Write-Host "  [DryRun] $Exe $($ArgList -join ' ')" -ForegroundColor DarkGray
        return
    }
    & $Exe @ArgList
    if ($LASTEXITCODE -ne 0) {
        throw "步驟「$StepName」執行失敗（exit code: $LASTEXITCODE）。"
    }
}

try {
    Refresh-SessionPath

    Write-Host "==============================================" -ForegroundColor Yellow
    Write-Host "  EasyCover Windows 一鍵安裝精靈" -ForegroundColor Yellow
    Write-Host "==============================================" -ForegroundColor Yellow
    Write-Host ""

    # 1. 檢查並安裝 Python 3.11
    $py = Find-Python
    if (-not $py) {
        Write-Host "[提示] 尚未偵測到 Python 3.10～3.12（推薦 Python 3.11）。" -ForegroundColor Yellow
        if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
            throw "找不到 winget，請手動下載安裝 Python 3.11（勾選 Add python.exe to PATH）：https://www.python.org/downloads/release/python-3119/"
        }
        Run-Checked -Exe "winget" -ArgList @(
            "install", "--id", "Python.Python.3.11", "-e", "--source", "winget",
            "--accept-package-agreements", "--accept-source-agreements"
        ) -StepName "透過 winget 自動安裝 Python 3.11"
        Refresh-SessionPath
        $py = Find-Python
        if (-not $py -and -not $DryRun) {
            throw "Python 3.11 已安裝，但系統 PATH 尚未更新。請關閉此視窗後重新雙擊「安裝EasyCover.bat」。"
        }
    }
    if ($py) {
        $verText = & $py.Exe @($py.Args + @("--version")) 2>&1
        Write-Host "[OK] Python：$verText" -ForegroundColor Green
    }

    # 2. 檢查並安裝 FFmpeg
    $ff = Get-Command ffmpeg -ErrorAction SilentlyContinue
    if (-not $ff) {
        Write-Host "[提示] 尚未偵測到 FFmpeg。" -ForegroundColor Yellow
        if (Get-Command winget -ErrorAction SilentlyContinue) {
            try {
                Run-Checked -Exe "winget" -ArgList @(
                    "install", "--id", "Gyan.FFmpeg", "-e", "--source", "winget",
                    "--accept-package-agreements", "--accept-source-agreements"
                ) -StepName "透過 winget 自動安裝 FFmpeg"
                Refresh-SessionPath
                $ff = Get-Command ffmpeg -ErrorAction SilentlyContinue
            } catch {
                Write-Host "[警告] 自動安裝 FFmpeg 未成功：$($_.Exception.Message)" -ForegroundColor Yellow
                Write-Host "       可手動下載 https://www.gyan.dev/ffmpeg/builds/ 並將 ffmpeg.exe 放入 EasyCover\ffmpeg\" -ForegroundColor Yellow
            }
        } else {
            Write-Host "[警告] 找不到 winget，請手動下載 FFmpeg：https://www.gyan.dev/ffmpeg/builds/" -ForegroundColor Yellow
        }
    }
    if ($ff) {
        Write-Host "[OK] FFmpeg：$($ff.Source)" -ForegroundColor Green
    }

    # 3. 偵測 NVIDIA GPU 並讓使用者選擇加速模式
    Write-Host ""
    $hasNvidia = $false
    if (Get-Command nvidia-smi -ErrorAction SilentlyContinue) {
        try {
            & nvidia-smi *> $null
            if ($LASTEXITCODE -eq 0) { $hasNvidia = $true }
        } catch {}
    }

    $defaultAccel = if ($hasNvidia) { "1" } else { "2" }
    if ($hasNvidia) {
        Write-Host "[OK] 已偵測到 NVIDIA 顯示卡，建議使用 GPU 加速模式。" -ForegroundColor Green
    } else {
        Write-Host "[提示] 未偵測到 NVIDIA 顯示卡，建議使用純 CPU 模式。" -ForegroundColor Yellow
    }

    Write-Host ""
    Write-Host "請選擇 PyTorch 與 ONNX Runtime 安裝版本："
    Write-Host "  [1] NVIDIA GPU 加速版（CUDA 12.4，有獨立 N 卡強烈推薦）"
    Write-Host "  [2] 純 CPU 版（無 NVIDIA 顯示卡時使用）"
    if ($DryRun) {
        $accelChoice = $defaultAccel
        Write-Host "  [DryRun] 自動使用預設選項：$accelChoice" -ForegroundColor DarkGray
    } else {
        $accelChoice = Read-Host "請輸入選項 [預設 $defaultAccel]"
        if ([string]::IsNullOrWhiteSpace($accelChoice)) { $accelChoice = $defaultAccel }
        $accelChoice = $accelChoice.Trim()
    }

    # 4. 建立虛擬環境並安裝所有相依套件
    $venvPy = Join-Path $RootDir "venv\Scripts\python.exe"
    if (-not (Test-Path $venvPy)) {
        Run-Checked -Exe $py.Exe -ArgList ($py.Args + @("-m", "venv", "venv")) -StepName "建立虛擬環境 venv"
    } else {
        Write-Host "[OK] 已存在虛擬環境 venv，將直接檢查並補齊套件。" -ForegroundColor Green
    }

    Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "--upgrade", "pip") -StepName "更新 pip"

    if ($accelChoice -eq "1") {
        Run-Checked -Exe $venvPy -ArgList @(
            "-m", "pip", "install", "torch", "torchaudio", "torchvision",
            "--index-url", "https://download.pytorch.org/whl/cu124"
        ) -StepName "安裝 PyTorch (CUDA 12.4)"
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "onnxruntime-gpu==1.24.4") -StepName "安裝 onnxruntime-gpu"
    } else {
        Run-Checked -Exe $venvPy -ArgList @(
            "-m", "pip", "install", "torch", "torchaudio", "torchvision",
            "--index-url", "https://download.pytorch.org/whl/cpu"
        ) -StepName "安裝 PyTorch (CPU)"
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "onnxruntime") -StepName "安裝 onnxruntime"
    }

    Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "-r", "requirements.txt") -StepName "安裝 EasyCover 相依套件 (requirements.txt)"
    Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "--no-deps", "audio-separator", "basic-pitch") -StepName "安裝分軌與轉譜核心 (audio-separator / basic-pitch)"

    # swift-f0 會連帶裝上 CPU 版 onnxruntime 蓋掉 GPU 版：移除後重裝 GPU 版
    & $venvPy -c "import sys, importlib.metadata as m; sys.exit(0 if any(d.metadata['Name'] == 'onnxruntime-gpu' for d in m.distributions()) else 1)"
    if ($LASTEXITCODE -eq 0) {
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "uninstall", "-y", "onnxruntime") -StepName "移除 CPU 版 onnxruntime"
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "--force-reinstall", "--no-deps", "onnxruntime-gpu==1.24.4") -StepName "重裝 onnxruntime-gpu"
    }

    # 5. 啟動互動式模型下載精靈
    Write-Host ""
    if ($DryRun) {
        Write-Host "  [DryRun] $venvPy src\setup_wizard.py" -ForegroundColor DarkGray
    } else {
        & $venvPy (Join-Path $RootDir "src\setup_wizard.py")
    }

    # 6. 建立桌面捷徑（直接用 pythonw 啟動，不會出現終端機視窗）
    if ($DryRun) {
        Write-Host "  [DryRun] 建立桌面捷徑 EasyCover.lnk" -ForegroundColor DarkGray
    } else {
        try {
            $shortcutPath = Join-Path ([Environment]::GetFolderPath("Desktop")) "EasyCover.lnk"
            $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcutPath)
            $shortcut.TargetPath = Join-Path $RootDir "venv\Scripts\pythonw.exe"
            $shortcut.Arguments = "src\launcher.py"
            $shortcut.WorkingDirectory = $RootDir
            $shortcut.IconLocation = Join-Path $RootDir "assets\favicon.ico"
            $shortcut.Save()
            Write-Host "[OK] 已建立桌面捷徑 EasyCover" -ForegroundColor Green
        } catch {
            Write-Host "[警告] 桌面捷徑建立失敗：$($_.Exception.Message)" -ForegroundColor Yellow
        }
    }

    Write-Host ""
    Write-Host "==============================================" -ForegroundColor Green
    Write-Host "  安裝精靈執行完成！" -ForegroundColor Green
    Write-Host "  雙擊桌面的「EasyCover」捷徑即可開始使用。" -ForegroundColor Green
    Write-Host "==============================================" -ForegroundColor Green
} catch {
    Write-Host ""
    Write-Host "[錯誤] $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "請依上方訊息排解後，重新雙擊「安裝EasyCover.bat」。" -ForegroundColor Yellow
    exit 1
}
