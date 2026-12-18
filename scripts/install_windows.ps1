param(
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
[Console]::InputEncoding  = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding           = [System.Text.Encoding]::UTF8
$env:PYTHONUTF8           = "1"
$env:PYTHONIOENCODING     = "utf-8"

$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)  # 本腳本在 scripts\ 裡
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
    Write-Host "  Vopre Windows 一鍵安裝精靈" -ForegroundColor Yellow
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
            throw "Python 3.11 已安裝，但系統 PATH 尚未更新。請關閉此視窗後重新雙擊「安裝Vopre.bat」。"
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
                Write-Host "       可手動下載 https://www.gyan.dev/ffmpeg/builds/ 並將 ffmpeg.exe 放入 Vopre\ffmpeg\" -ForegroundColor Yellow
            }
        } else {
            Write-Host "[警告] 找不到 winget，請手動下載 FFmpeg：https://www.gyan.dev/ffmpeg/builds/" -ForegroundColor Yellow
        }
    }
    if ($ff) {
        Write-Host "[OK] FFmpeg：$($ff.Source)" -ForegroundColor Green
    }

    . (Join-Path $RootDir "installer\torch_variant.ps1")
    $hasNvidia = (Get-NvidiaGpuName).Count -gt 0
    $discreteGpus = Get-DiscreteGpuName

    $defaultAccel = if ($hasNvidia) { "1" } elseif ($discreteGpus) { "2" } else { "3" }
    if ($hasNvidia) {
        Write-Host "[OK] 已偵測到 NVIDIA 顯示卡，可使用完整 CUDA 版或輕量 DirectML 版。" -ForegroundColor Green
    } elseif ($discreteGpus) {
        Write-Host "[OK] 偵測到非 NVIDIA 顯示卡（$($discreteGpus -join ', ')），推薦選擇輕量 DirectML 版加速 ONNX。" -ForegroundColor Green
    } else {
        Write-Host "[提示] 未偵測到獨立顯示卡，建議使用純 CPU 模式。" -ForegroundColor Yellow
    }

    Write-Host ""
    Write-Host "請選擇安裝環境版本（A > C > B）："
    Write-Host "  [1] 完整 NVIDIA GPU 版 (A)：約 8 GB｜支援最高精度 RoFormer，但體積最大、速度較慢且僅限 N 卡"
    Write-Host "  [2] 輕量全顯卡 DirectML 版 (C)：約 3.5 GB｜免裝龐大 CUDA，NVIDIA / AMD / Intel 皆可加速平衡 ONNX 與輕量版"
    Write-Host "  [3] 純 CPU 版 (B)：約 3 GB｜不需顯示卡，任何電腦都能跑（建議配合輕量方案）"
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

    $device = switch ($accelChoice) {
        "1" { "cuda" }
        "2" { "dml" }
        default { "cpu" }
    }
    $variant = Get-TorchVariant $device @($discreteGpus + (Get-NvidiaGpuName))
    $torchTag = if ($variant.TorchTag) { $variant.TorchTag } else { $variant.Tag }
    $installed = if ($DryRun) { "" } else { Get-InstalledTorch $venvPy }
    if ($installed -and $installed -ne "$($variant.Torch)+$torchTag") {
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "uninstall", "-y", "torch", "torchaudio", "torchvision", "onnxruntime", "onnxruntime-gpu", "onnxruntime-directml") -StepName "移除舊版本的 PyTorch 與 ONNX Runtime"
    }
    Run-Checked -Exe $venvPy -ArgList (@("-m", "pip", "install") + (Get-TorchPackages $variant)) -StepName "安裝 PyTorch ($torchTag)"
    if ($variant.Tag -eq "dml") {
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "uninstall", "-y", "onnxruntime", "onnxruntime-gpu") -StepName "清理互斥的 onnxruntime 套件"
    }
    Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", $variant.Onnx) -StepName "安裝 ONNX Runtime ($($variant.Tag))"

    Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "-r", "requirements.txt") -StepName "安裝 Vopre 相依套件 (requirements.txt)"
    Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "--no-deps", "audio-separator==0.49.1", "basic-pitch==0.4.0") -StepName "安裝分軌與轉譜核心 (audio-separator / basic-pitch)"

    # swift-f0 會連帶裝上 CPU 版 onnxruntime 蓋掉 GPU 版：移除後重裝對應的 GPU 版
    if ($variant.Tag -ne "cpu") {
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "uninstall", "-y", "onnxruntime") -StepName "移除 CPU 版 onnxruntime"
        Run-Checked -Exe $venvPy -ArgList @("-m", "pip", "install", "--force-reinstall", "--no-deps", $variant.Onnx) -StepName "重裝 $($variant.Onnx)"
    }

    # 5. 啟動互動式模型下載精靈
    Write-Host ""
    $wizPreset = if ($variant.Tag -eq "dml") { @("--preset", "balanced") } else { @() }
    if ($DryRun) {
        Write-Host "  [DryRun] $venvPy src\setup_wizard.py $($wizPreset -join ' ')" -ForegroundColor DarkGray
    } else {
        & $venvPy @(@(Join-Path $RootDir "src\setup_wizard.py") + $wizPreset)
    }

    # 6. 建立桌面捷徑（直接用 pythonw 啟動，不會出現終端機視窗）
    if ($DryRun) {
        Write-Host "  [DryRun] 建立桌面捷徑 Vopre.lnk" -ForegroundColor DarkGray
    } else {
        try {
            $shortcutPath = Join-Path ([Environment]::GetFolderPath("Desktop")) "Vopre.lnk"
            $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcutPath)
            $shortcut.TargetPath = Join-Path $RootDir "venv\Scripts\pythonw.exe"
            $shortcut.Arguments = "src\launcher.py"
            $shortcut.WorkingDirectory = $RootDir
            $shortcut.IconLocation = Join-Path $RootDir "assets\favicon.ico"
            $shortcut.Save()
            Write-Host "[OK] 已建立桌面捷徑 Vopre" -ForegroundColor Green
        } catch {
            Write-Host "[警告] 桌面捷徑建立失敗：$($_.Exception.Message)" -ForegroundColor Yellow
        }
    }

    Write-Host ""
    Write-Host "==============================================" -ForegroundColor Green
    Write-Host "  安裝精靈執行完成！" -ForegroundColor Green
    Write-Host "  雙擊桌面的「Vopre」捷徑即可開始使用。" -ForegroundColor Green
    Write-Host "==============================================" -ForegroundColor Green
} catch {
    Write-Host ""
    Write-Host "[錯誤] $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "請依上方訊息排解後，重新雙擊「安裝Vopre.bat」。" -ForegroundColor Yellow
    exit 1
}
