# Build the Windows release files: .\packaging\windows\build.ps1
#
# Needs cargo with a nightly toolchain, CARGO_HOME set, the Visual Studio C++ build tools and uv.
#
# Output (in dist\), both to be uploaded to the release:
#   vopre.exe
#   vopre.exe.sha256   the app checks an update with it
$ErrorActionPreference = 'Stop'

function Assert-Success([string]$what) {
    if ($LASTEXITCODE -ne 0) { throw "$what failed (exit code $LASTEXITCODE)" }
}

if (-not $env:CARGO_HOME) { throw 'CARGO_HOME is not set' }
$cargoHome = $env:CARGO_HOME.TrimEnd('\')
# The same folder with names like PROGRA~1: aws-lc-sys gives the C compiler its paths in this form.
$cargoHomeShort = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($cargoHome).ShortPath

$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$target = 'x86_64-pc-windows-msvc'

# Else every user would get a new Python environment, or none at all.
uv lock --check --project "$root\sidecar"
Assert-Success 'uv lock --check (are uv.lock and pyproject.toml in step?)'

$before = $env:RUSTUP_AUTO_INSTALL, $env:RUSTFLAGS, $env:CFLAGS_x86_64_pc_windows_msvc
Push-Location $root
try {
    # Without nightly, fail instead of installing it.
    $env:RUSTUP_AUTO_INSTALL = '0'
    # Both keep the source paths of this computer out of the program: the first in Rust code (only
    # nightly can), the second in C code, where it cuts these folders off `__FILE__`.
    $env:RUSTFLAGS = '-Zlocation-detail=none'
    $env:CFLAGS_x86_64_pc_windows_msvc = "/d1trimfile:$cargoHome\ /d1trimfile:$cargoHomeShort\"
    cargo +nightly build --profile dist --locked --target $target --target-dir "$root\target" -p vopre-app
    Assert-Success 'The build'
} finally {
    $env:RUSTUP_AUTO_INSTALL, $env:RUSTFLAGS, $env:CFLAGS_x86_64_pc_windows_msvc = $before
    Pop-Location
}

$dist = "$root\dist"
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item "$root\target\$target\dist\vopre.exe" "$dist\vopre.exe" -Force
$hash = (Get-FileHash "$dist\vopre.exe" -Algorithm SHA256).Hash.ToLowerInvariant()
# Not with `>` or Set-Content: a byte order mark would make every update fail.
[IO.File]::WriteAllText("$dist\vopre.exe.sha256", "$hash  vopre.exe`n")

$exe = Get-Item "$dist\vopre.exe"
"Vopre $($exe.VersionInfo.ProductVersion), $([Math]::Round($exe.Length / 1MB, 1)) MB, in $dist"
