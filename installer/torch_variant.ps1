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

function Get-TorchVariant([string]$Device, [string[]]$GpuNames) {
    # 顯卡版一律 CUDA 12.8：支援舊版能跑的所有顯卡，再加上 RTX 50 系列，只需維護一種
    if ($Device -ne "gpu" -or -not $GpuNames) {
        return @{ Tag = "cpu"; Torch = "2.6.0"; Audio = "2.6.0"; Vision = "0.21.0"; Onnx = "onnxruntime" }
    }
    return @{ Tag = "cu128"; Torch = "2.7.1"; Audio = "2.7.1"; Vision = "0.22.1"; Onnx = "onnxruntime-gpu==1.24.4" }
}

function Get-InstalledTorch([string]$VenvPython) {
    # 回傳例如 2.6.0+cu124；還沒裝回傳空字串
    $code = "import importlib.metadata as m; print(next((d.version for d in m.distributions() if d.metadata['Name'] == 'torch'), ''))"
    return "$(& $VenvPython -c $code)".Trim()
}

function Get-TorchPackages($Variant) {
    return @(
        "torch==$($Variant.Torch)+$($Variant.Tag)",
        "torchaudio==$($Variant.Audio)+$($Variant.Tag)",
        "torchvision==$($Variant.Vision)+$($Variant.Tag)",
        "--index-url", "https://download.pytorch.org/whl/$($Variant.Tag)"
    )
}
