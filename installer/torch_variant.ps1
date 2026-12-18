# 兩個安裝腳本（setup_env.ps1、install_windows.ps1）共用的版本表。版本寫死，換版本前要先實測。

function Get-NvidiaGpuName {
    # 沒有 NVIDIA 顯卡或驅動時回傳空陣列
    if (-not (Get-Command nvidia-smi -ErrorAction SilentlyContinue)) { return @() }
    try {
        $names = & nvidia-smi --query-gpu=name --format=csv,noheader
        if ($LASTEXITCODE -ne 0) { return @() }
        return @($names | Where-Object { $_ })
    } catch { return @() }
}

function Get-DiscreteGpuName {
    # 列出非虛擬／非基礎顯示卡（供無 NVIDIA 時判斷是否啟用 DirectML）
    try {
        $gpus = Get-CimInstance -ClassName Win32_VideoController -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -and $_.Name -notmatch "Microsoft Basic|Remote|Virtual|RDP|Mirage|Parsec|Citrix" }
        return @($gpus | ForEach-Object { $_.Name })
    } catch { return @() }
}

function Get-TorchVariant([string]$Device, [string[]]$GpuNames) {
    # 支援顯式選擇：cuda / dml / cpu，以及向下相容的 auto / gpu
    # - cuda：PyTorch 2.7.1+cu128 + onnxruntime-gpu（支援 A 最高精度 RoFormer）
    # - dml ：PyTorch CPU + onnxruntime-directml（免裝 CUDA，NVIDIA/AMD/Intel 皆可加速 C 平衡／B 輕量 ONNX）
    # - cpu ：PyTorch CPU + onnxruntime
    $mode = if ($Device) { $Device.Trim().ToLower() } else { "cpu" }
    if ($mode -eq "cpu") {
        return @{ Tag = "cpu"; TorchTag = "cpu"; Torch = "2.6.0"; Audio = "2.6.0"; Vision = "0.21.0"; Onnx = "onnxruntime" }
    }
    if ($mode -eq "dml") {
        return @{ Tag = "dml"; TorchTag = "cpu"; Torch = "2.6.0"; Audio = "2.6.0"; Vision = "0.21.0"; Onnx = "onnxruntime-directml==1.24.4" }
    }
    if ($mode -eq "cuda") {
        return @{ Tag = "cu128"; TorchTag = "cu128"; Torch = "2.7.1"; Audio = "2.7.1"; Vision = "0.22.1"; Onnx = "onnxruntime-gpu==1.24.4" }
    }
    if (-not $GpuNames) {
        return @{ Tag = "cpu"; TorchTag = "cpu"; Torch = "2.6.0"; Audio = "2.6.0"; Vision = "0.21.0"; Onnx = "onnxruntime" }
    }
    $hasNvidia = @($GpuNames | Where-Object { $_ -match "NVIDIA|GeForce|RTX|GTX|Quadro|Tesla" }).Count -gt 0
    if ($hasNvidia) {
        return @{ Tag = "cu128"; TorchTag = "cu128"; Torch = "2.7.1"; Audio = "2.7.1"; Vision = "0.22.1"; Onnx = "onnxruntime-gpu==1.24.4" }
    }
    return @{ Tag = "dml"; TorchTag = "cpu"; Torch = "2.6.0"; Audio = "2.6.0"; Vision = "0.21.0"; Onnx = "onnxruntime-directml==1.24.4" }
}

function Get-InstalledTorch([string]$VenvPython) {
    # 回傳例如 2.6.0+cu124；還沒裝回傳空字串
    $code = "import importlib.metadata as m; print(next((d.version for d in m.distributions() if d.metadata['Name'] == 'torch'), ''))"
    return "$(& $VenvPython -c $code)".Trim()
}

function Get-TorchPackages($Variant) {
    $torchTag = if ($Variant.TorchTag) { $Variant.TorchTag } else { $Variant.Tag }
    return @(
        "torch==$($Variant.Torch)+$torchTag",
        "torchaudio==$($Variant.Audio)+$torchTag",
        "torchvision==$($Variant.Vision)+$torchTag",
        "--index-url", "https://download.pytorch.org/whl/$torchTag"
    )
}
