# 建置 installer\build\EasyCover_Setup.exe（需要 Inno Setup 6.3 以上）。
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
New-Item -ItemType Directory -Force "$here\build" | Out-Null

$version = [regex]::Match((Get-Content "$here\..\src\version.py" -Raw), '__version__ = "(\d+\.\d+\.\d+)"').Groups[1].Value
if (-not $version) { throw "src\version.py 讀不到版本號" }
Set-Content "$here\build\AssemblyVersion.cs" "[assembly: System.Reflection.AssemblyVersion(""$version.0"")]" -Encoding utf8

$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
& $csc /nologo /target:winexe /codepage:65001 "/win32icon:$here\..\assets\favicon.ico" `
    /r:System.Windows.Forms.dll "/out:$here\build\EasyCover.exe" "$here\Launcher.cs" "$here\build\AssemblyVersion.cs"
if ($LASTEXITCODE -ne 0) { throw "EasyCover.exe 編譯失敗" }

$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "找不到 Inno Setup：winget install JRSoftware.InnoSetup" }
& $iscc /Qp "/DAppVersion=$version" "$here\EasyCover.iss"
if ($LASTEXITCODE -ne 0) { throw "安裝檔建置失敗" }
Write-Host "完成：$here\build\EasyCover_Setup.exe"
