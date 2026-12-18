# Vopre 安裝精靈呼叫的環境建置腳本（不詢問任何問題，可重複執行、接續未完成的步驟）。
# 以「##STEP|第幾步|總步數|說明」回報進度給安裝畫面。
param(
    [Parameter(Mandatory = $true)][string]$AppDir,
    [ValidateSet("zhtw", "en", "ja")][string]$Language = "zhtw",
    [ValidateSet("auto", "gpu", "cuda", "dml", "cpu")][string]$Device = "cpu"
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
# 解析 YouTube 需要 JavaScript 執行環境；電腦上沒有 deno 或 Node 22 以上才下載
$DenoUrl      = "https://github.com/denoland/deno/releases/download/v2.9.9/deno-x86_64-pc-windows-msvc.zip"
$DenoSha256   = "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade"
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
    reuse   = @("電腦上已有 {0}，直接使用", "Using the {0} already on this computer", "このパソコンの {0} を使用します")
    broken  = @("安裝的套件無法載入，請按「重試」。", "Installed packages failed to load. Press Retry.", "パッケージを読み込めませんでした。「再試行」を押してください。")
    error   = @("[錯誤] {0}", "[Error] {0}", "[エラー] {0}")
    exit    = @("{0} 執行失敗（代碼 {1}）", "{0} failed (exit code {1})", "{0} が失敗しました（コード {1}）")
    corrupt = @("下載的檔案不完整或遭到竄改：{0}", "The downloaded file is incomplete or was altered: {0}", "ダウンロードしたファイルが不完全か改変されています：{0}")
    models  = @("模型下載失敗（代碼 {0}），詳見 models.log", "Model download failed (exit code {0}). See models.log", "モデルのダウンロードに失敗しました（コード {0}）。models.log を確認してください")
    running = @("Vopre 正在執行中，請關閉後按「重試」。", "Vopre is running. Close it, then press Retry.", "Vopre が起動中です。終了してから「再試行」を押してください。")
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

# 執行外部程式並只看成敗（PowerShell 5.1 在 Stop 模式下，對方寫 stderr 會直接拋例外）
function Test-Run([string]$Exe, [string[]]$Arguments) {
    $ErrorActionPreference = "Continue"
    try { & $Exe @Arguments 2>&1 | Out-Null; return $LASTEXITCODE -eq 0 } catch { return $false }
}

# 電腦上可拿來建立 venv 的 64 位元 Python 3.11；找不到回傳 $null
function Find-SystemPython {
    $check = "import sys,os,struct,venv,ensurepip,tkinter; sys.exit(not (sys.version_info[:2]==(3,11) and struct.calcsize('P')==8 and not os.path.isdir(os.path.join(sys.base_prefix,'conda-meta'))))"
    foreach ($root in "HKCU:\Software", "HKLM:\SOFTWARE") {
        $key = Get-ItemProperty "$root\Python\PythonCore\3.11\InstallPath" -ErrorAction SilentlyContinue
        if (-not $key) { continue }
        $exe = Join-Path $key."(default)" "python.exe"
        if ((Test-Path $exe) -and (Test-Run $exe @("-I", "-c", $check))) { return $exe }
    }
    return $null
}

# 把電腦上的 ffmpeg／ffprobe 複製進安裝資料夾；之後對方移除或更新也不受影響
function Copy-SystemFfmpeg {
    New-Item -ItemType Directory -Force "ffmpeg" | Out-Null
    foreach ($name in "ffmpeg.exe", "ffprobe.exe") {
        $found = Get-Command $name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $found) { return $false }
        $file = Get-Item $found.Source
        if ($file.Target) { $file = Get-Item (@($file.Target)[0]) }  # winget 放的是捷徑
        Copy-Item $file.FullName "ffmpeg\$name" -Force
        # 需要額外 DLL 的版本複製後跑不起來，改用下載的
        if (-not (Test-Run (Join-Path $AppDir "ffmpeg\$name") @("-version"))) { return $false }
    }
    return $true
}

function Test-JsRuntime {
    if (Get-Command deno.exe -ErrorAction SilentlyContinue) { return $true }
    if (-not (Get-Command node.exe -ErrorAction SilentlyContinue)) { return $false }
    return "$(& node.exe --version)" -match '^v(\d+)' -and [int]$Matches[1] -ge 22
}

function Write-Reuse([string]$Name) {
    [Console]::Out.WriteLine("##STEP|$($script:Current)|$Total|$($Messages.reuse[$column] -f $Name)")
}

try {
    Remove-Item -Force -ErrorAction SilentlyContinue ".installed"
    $work = Join-Path $AppDir "_download"
    New-Item -ItemType Directory -Force $work | Out-Null
    # 下載暫存放在安裝資料夾：中途失敗可沿用，成功後一併刪除，不占系統的 pip 暫存
    $env:PIP_CACHE_DIR = Join-Path $work "pip"
    $busy = Get-Process python, pythonw -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$AppDir\*" }
    if ($busy) { throw $Messages.running[$column] }

    $script:Current = 1
    Write-Step 1
    $venvPy = Join-Path $AppDir "venv\Scripts\python.exe"
    # 沿用的 Python 被移除後 venv 會失效：砍掉重建
    if ((Test-Path "venv") -and -not (Test-Run $venvPy @("-c", "pass"))) { Remove-Item -Recurse -Force "venv" }
    if (-not (Test-Path $venvPy)) {
        $basePython = Join-Path $AppDir "python\python.exe"
        if (-not (Test-Path $basePython)) {
            $system = Find-SystemPython
            if ($system) {
                $basePython = $system
                Write-Reuse "Python 3.11"
            } else {
                $archive = Join-Path $work "python.tar.gz"
                Save-Download $PythonUrl $archive
                Assert-Sha256 $archive $PythonSha256
                Invoke-Checked "$env:SystemRoot\System32\tar.exe" @("-xzf", $archive, "-C", $AppDir)
            }
        }
        [Console]::Out.WriteLine("python: $basePython")
        Invoke-Checked $basePython @("-m", "venv", "venv")
    }
    $pip = @("-m", "pip", "install", "--retries", "10", "--timeout", "60")

    # 沿用電腦上的 Python 時附的 pip 可能很舊，會裝不起來：先升級
    Invoke-Checked $venvPy ($pip + @("--upgrade", "pip"))

    $detectedGpus = Get-NvidiaGpuName
    if (-not $detectedGpus -and ($Device -in @("gpu", "auto", "dml"))) { $detectedGpus = Get-DiscreteGpuName }
    $variant = Get-TorchVariant $Device $detectedGpus
    $torchTag = if ($variant.TorchTag) { $variant.TorchTag } else { $variant.Tag }
    $target = "$($variant.Torch)+$torchTag"
    $installed = Get-InstalledTorch $venvPy
    [Console]::Out.WriteLine("torch: installed=$installed target=$target backend=$($variant.Tag)")

    Write-Step 2
    if ($installed -and $installed -ne $target) {
        # 換版本（CPU↔顯卡版）：舊的先移除乾淨
        Invoke-Checked $venvPy @("-m", "pip", "uninstall", "-y", "torch", "torchaudio", "torchvision", "onnxruntime", "onnxruntime-gpu", "onnxruntime-directml")
    }
    Invoke-Checked $venvPy ($pip + (Get-TorchPackages $variant))

    Write-Step 3
    if ($variant.Tag -eq "dml") {
        Invoke-Checked $venvPy @("-m", "pip", "uninstall", "-y", "onnxruntime", "onnxruntime-gpu")
    }
    Invoke-Checked $venvPy ($pip + @($variant.Onnx))

    Write-Step 4
    Invoke-Checked $venvPy ($pip + @("-r", "requirements.txt"))
    Invoke-Checked $venvPy ($pip + @("--upgrade", "yt-dlp[default]"))  # 網站常改版，重跑安裝時一併更新
    Invoke-Checked $venvPy ($pip + @("--no-deps", "audio-separator==0.49.1", "basic-pitch==0.4.0"))
    if ($variant.Tag -ne "cpu") {
        # swift-f0 會連帶裝上 CPU 版 onnxruntime 蓋掉 GPU 版：移除後重裝 GPU 版
        Invoke-Checked $venvPy @("-m", "pip", "uninstall", "-y", "onnxruntime")
        Invoke-Checked $venvPy ($pip + @("--force-reinstall", "--no-deps", $variant.Onnx))
    }

    # 三種分離方式的程式都要載得進來，缺套件在這裡就擋下，不要等到處理歌曲才失敗
    $imports = "import ml_collections; from audio_separator.separator.architectures import mdx_separator, mdxc_separator, vr_separator"
    & $venvPy -c $imports
    if ($LASTEXITCODE -ne 0) { throw $Messages.broken[$column] }

    $script:Current = 5
    Write-Step 5
    if (-not ((Test-Path "ffmpeg\ffmpeg.exe") -and (Test-Path "ffmpeg\ffprobe.exe"))) {
        if (Copy-SystemFfmpeg) {
            Write-Reuse "FFmpeg"
        } else {
            $zip = Join-Path $work "ffmpeg.zip"
            Save-Download $FfmpegUrl $zip
            Assert-Sha256 $zip $FfmpegSha256
            Expand-Archive -Force -Path $zip -DestinationPath (Join-Path $work "ffmpeg")
            New-Item -ItemType Directory -Force "ffmpeg" | Out-Null
            Get-ChildItem -Recurse (Join-Path $work "ffmpeg") -Include ffmpeg.exe, ffprobe.exe | Copy-Item -Destination "ffmpeg" -Force
        }
    }
    if (-not ((Test-Path "ffmpeg\deno.exe") -or (Test-JsRuntime))) {
        $zip = Join-Path $work "deno.zip"
        Save-Download $DenoUrl $zip
        Assert-Sha256 $zip $DenoSha256
        Expand-Archive -Force -Path $zip -DestinationPath "ffmpeg"
    }

    Write-Step 6
    $env:PATH = (Join-Path $AppDir "ffmpeg") + ";" + $env:PATH
    $wizardPreset = if ($variant.Tag -eq "dml") { "balanced" } else { "fast" }
    & $venvPy "src\setup_wizard.py" "--preset" $wizardPreset | Out-File -Encoding utf8 "models.log"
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
