# Build the Windows release files: .\packaging\windows\build.ps1
#
# Needs cargo with a nightly toolchain, the Visual Studio C++ build tools and uv.
# Uses CARGO_HOME when set, otherwise ~/.cargo.
#
# Output (in dist\), both to be uploaded to the release:
#   vopre.exe
#   vopre.exe.sha256   the app checks an update with it
$ErrorActionPreference = 'Stop'

function Assert-Success([string]$what) {
    if ($LASTEXITCODE -ne 0) { throw "$what failed (exit code $LASTEXITCODE)" }
}

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$cargoHome = $cargoHome.TrimEnd('\')
if (-not (Test-Path -LiteralPath $cargoHome)) { throw "Cargo home folder not found: $cargoHome (set CARGO_HOME)" }
# The same folder with names like PROGRA~1: aws-lc-sys gives the C compiler its paths in this form.
# Volumes with 8.3 short names disabled may return the long path or throw; skip the extra flag then.
$cargoHomeShort = try {
    (New-Object -ComObject Scripting.FileSystemObject).GetFolder($cargoHome).ShortPath.TrimEnd('\')
} catch {
    $null
}
$trimFlags = @("/d1trimfile:$cargoHome\")
if ($cargoHomeShort -and $cargoHomeShort -ne $cargoHome) {
    $trimFlags += "/d1trimfile:$cargoHomeShort\"
}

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
    $env:CFLAGS_x86_64_pc_windows_msvc = ($trimFlags -join ' ')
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
