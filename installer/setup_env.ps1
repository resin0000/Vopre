# EasyCover 安裝精靈呼叫的環境建置腳本（不詢問任何問題，可重複執行、接續未完成的步驟）。
# 以「##STEP|第幾步|總步數|說明」回報進度給安裝畫面。
param(
    [Parameter(Mandatory = $true)][string]$AppDir,
    [ValidateSet("zhtw", "en", "ja")][string]$Language = "zhtw",
    [ValidateSet("gpu", "cpu")][string]$Device = "cpu"
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$env:PYTHONUTF8 = "1"
$env:PIP_DISABLE_PIP_VERSION_CHECK = "1"
Set-Location $AppDir
. (Join-Path $PSScriptRoot "torch_variant.ps1")

$PythonUrl    = "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.11.18%2B20261215-x86_64-pc-windows-msvc-install_only.tar.gz"
$PythonSha256 = "5a58e2f6b1dae96d8c6494b9d6452ef428498a6513a6097a157a6569f7aeb489"
# gyan.dev 本站常回 503，改用作者在 GitHub 的官方鏡像，固定版本並核對雜湊
$FfmpegUrl    = "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip"
$FfmpegSha256 = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd"
$WebView2Url  = "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
# 每一步的說明：繁中、英文、日文
$Steps = @(
    @("下載執行環境", "Downloading the runtime", "実行環境をダウンロード中"),
    @("下載 AI 運算套件（檔案較大，請耐心等候）", "Downloading AI compute packages (large, please wait)", "AI 演算パッケージをダウンロード中（大容量です）"),
    @("安裝運算元件", "Installing compute components", "演算コンポーネントをインストール中"),
    @("安裝程式套件", "Installing app packages", "アプリのパッケージをインストール中"),
    @("下載影音工具", "Downloading media tools", "メディアツールをダウンロード中"),
    @("下載 AI 模型", "Downloading AI models", "AI モデルをダウンロード中"),
    @("檢查視窗元件", "Checking the window component", "ウィンドウ部品を確認中"),
    @("完成收尾", "Finishing up", "仕上げ中")
)
$Total = $Steps.Count
$column = @{ zhtw = 0; en = 1; ja = 2 }[$Language]

function Write-Step([int]$Number) {
    [Console]::Out.WriteLine("##STEP|$Number|$Total|$($Steps[$Number - 1][$column])")
}

# 訊息：繁中、英文、日文
$Messages = @{
    error   = @("[錯誤] {0}", "[Error] {0}", "[エラー] {0}")
    exit    = @("{0} 執行失敗（代碼 {1}）", "{0} failed (exit code {1})", "{0} が失敗しました（コード {1}）")
    corrupt = @("下載的檔案不完整或遭到竄改：{0}", "The downloaded file is incomplete or was altered: {0}", "ダウンロードしたファイルが不完全か改変されています：{0}")
    models  = @("模型下載失敗（代碼 {0}），詳見 models.log", "Model download failed (exit code {0}). See models.log", "モデルのダウンロードに失敗しました（コード {0}）。models.log を確認してください")
    running = @("EasyCover 正在執行中，請關閉後按「重試」。", "EasyCover is running. Close it, then press Retry.", "EasyCover が起動中です。終了してから「再試行」を押してください。")
    gpu     = @("顯示卡加速沒有成功啟用，程式仍可用 CPU 執行（速度較慢）。請把 NVIDIA 驅動程式更新到最新版後重新執行安裝檔。", "GPU acceleration could not be enabled. The app still works on the CPU (slower). Update your NVIDIA driver and run the setup again.", "GPU アクセラレーションを有効にできませんでした。CPU でも動作します（低速）。NVIDIA ドライバーを更新してセットアップを再実行してください。")
}

function Invoke-Checked([string]$Exe, [string[]]$Arguments) {
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw ($Messages.exit[$column] -f $Exe, $LASTEXITCODE) }
}

function Save-Download([string]$Url, [string]$Path) {
    Invoke-Checked "curl.exe" @("-L", "--fail", "--silent", "--show-error", "--retry", "5", "--connect-timeout", "30", "--speed-limit", "1024", "--speed-time", "60", "-o", $Path, $Url)
}

function Assert-Sha256([string]$Path, [string]$Expected) {
    $actual = (Get-FileHash -Algorithm SHA256 -Path $Path).Hash
    if ($actual -ne $Expected.Trim()) {
        Remove-Item -Force $Path
        throw ($Messages.corrupt[$column] -f $Path)
    }
}

try {
    Remove-Item -Force -ErrorAction SilentlyContinue ".installed"
    $work = Join-Path $AppDir "_download"
    New-Item -ItemType Directory -Force $work | Out-Null
    # 下載暫存放在安裝資料夾：中途失敗可沿用，成功後一併刪除，不占系統的 pip 暫存
    $env:PIP_CACHE_DIR = Join-Path $work "pip"
    $busy = Get-Process python, pythonw -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$AppDir\*" }
    if ($busy) { throw $Messages.running[$column] }

    Write-Step 1
    if (-not (Test-Path "python\python.exe")) {
        $archive = Join-Path $work "python.tar.gz"
        Save-Download $PythonUrl $archive
        Assert-Sha256 $archive $PythonSha256
        Invoke-Checked "$env:SystemRoot\System32\tar.exe" @("-xzf", $archive, "-C", $AppDir)
    }
    $venvPy = Join-Path $AppDir "venv\Scripts\python.exe"
    if (-not (Test-Path $venvPy)) {
        Invoke-Checked "python\python.exe" @("-m", "venv", "venv")
    }
    $pip = @("-m", "pip", "install", "--retries", "10", "--timeout", "60")

    $variant = Get-TorchVariant $Device (Get-NvidiaGpuName)
    $target = "$($variant.Torch)+$($variant.Tag)"
    $installed = Get-InstalledTorch $venvPy
    [Console]::Out.WriteLine("torch: installed=$installed target=$target")

    Write-Step 2
    if ($installed -and $installed -ne $target) {
        # 換版本（CPU↔顯卡版）：舊的先移除乾淨
        Invoke-Checked $venvPy @("-m", "pip", "uninstall", "-y", "torch", "torchaudio", "torchvision", "onnxruntime", "onnxruntime-gpu")
    }
    Invoke-Checked $venvPy ($pip + (Get-TorchPackages $variant))

    Write-Step 3
    Invoke-Checked $venvPy ($pip + @($variant.Onnx))

    Write-Step 4
    Invoke-Checked $venvPy ($pip + @("-r", "requirements.txt"))
    Invoke-Checked $venvPy ($pip + @("--no-deps", "audio-separator", "basic-pitch"))
    if ($variant.Tag -ne "cpu") {
        # swift-f0 會連帶裝上 CPU 版 onnxruntime 蓋掉 GPU 版：移除後重裝 GPU 版
        Invoke-Checked $venvPy @("-m", "pip", "uninstall", "-y", "onnxruntime")
        Invoke-Checked $venvPy ($pip + @("--force-reinstall", "--no-deps", $variant.Onnx))
    }

    Write-Step 5
    if (-not (Test-Path "ffmpeg\ffmpeg.exe")) {
        $zip = Join-Path $work "ffmpeg.zip"
        Save-Download $FfmpegUrl $zip
        Assert-Sha256 $zip $FfmpegSha256
        Expand-Archive -Force -Path $zip -DestinationPath (Join-Path $work "ffmpeg")
        New-Item -ItemType Directory -Force "ffmpeg" | Out-Null
        Get-ChildItem -Recurse (Join-Path $work "ffmpeg") -Include ffmpeg.exe, ffprobe.exe | Copy-Item -Destination "ffmpeg"
    }

    Write-Step 6
    $env:PATH = (Join-Path $AppDir "ffmpeg") + ";" + $env:PATH
    & $venvPy "src\setup_wizard.py" "--preset" "fast" | Out-File -Encoding utf8 "models.log"
    if ($LASTEXITCODE -ne 0) { throw ($Messages.models[$column] -f $LASTEXITCODE) }

    Write-Step 7
    if ($variant.Tag -ne "cpu") {
        # 實際在顯卡上算一次；失敗只提醒，不中止安裝
        & $venvPy (Join-Path $PSScriptRoot "gpu_check.py")
        if ($LASTEXITCODE -ne 0) { [Console]::Out.WriteLine("##WARN|$($Messages.gpu[$column])") }
    }
    $clientKey = "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    $hasWebView = (Test-Path "HKLM:\SOFTWARE\WOW6432Node\$clientKey") -or (Test-Path "HKCU:\Software\$clientKey")
    if (-not $hasWebView) {
        $setup = Join-Path $work "MicrosoftEdgeWebview2Setup.exe"
        Save-Download $WebView2Url $setup
        Start-Process -FilePath $setup -ArgumentList "/silent", "/install" -Wait
    }

    Write-Step 8
    Remove-Item -Recurse -Force $work
    Set-Content -Path ".installed" -Value (Get-Date -Format s) -Encoding ascii
    exit 0
} catch {
    [Console]::Out.WriteLine(($Messages.error[$column] -f $_.Exception.Message))
    exit 1
}
