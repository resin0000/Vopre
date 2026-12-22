<#
.SYNOPSIS
    Publish a new Vopre release in one step.

.DESCRIPTION
    1. Sets the workspace version in Cargo.toml (and Cargo.lock).
    2. Runs the app and env tests, then builds the release executable.
    3. Writes vopre.exe.sha256 (used by the in-app updater to check the download).
    4. Commits, tags vX.Y.Z, pushes dev/rust, main and the tag.
    5. Creates the GitHub release with vopre.exe and vopre.exe.sha256.

    The sidecar's pyproject.toml version is left alone on purpose: pyproject.toml and
    uv.lock name the Python environment, so changing them makes every user rebuild it.

.EXAMPLE
    .\scripts\release.ps1 1.0.1 -NotesFile notes.md
#>
param(
    [Parameter(Mandatory = $true)][string]$Version,
    # Markdown release notes; without it GitHub generates notes from the commits.
    [string]$NotesFile
)

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

function Invoke-Step([string]$What, [scriptblock]$Block) {
    Write-Host "==> $What" -ForegroundColor Cyan
    & $Block
    if ($LASTEXITCODE -ne 0) { throw "$What failed (exit code $LASTEXITCODE)" }
}

$Version = $Version.TrimStart('v')
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 1.2.3, got '$Version'" }
$tag = "v$Version"

if ((git branch --show-current) -ne 'dev/rust') { throw 'Run this on the dev/rust branch.' }
if (git status --porcelain) { throw 'The working tree has uncommitted changes; commit or stash them first.' }
if (git tag --list $tag) { throw "Tag $tag already exists." }
if ($NotesFile -and -not (Test-Path $NotesFile)) { throw "Notes file not found: $NotesFile" }

# uv.lock must match pyproject.toml, or the next `uv lock` changes it and forces every user
# to rebuild the Python environment.
Invoke-Step 'Check sidecar uv.lock is in sync' { uv lock --check --project sidecar }

$cargo = Get-Content Cargo.toml -Raw
$current = [regex]::Match($cargo, '(?m)^version = "([^"]+)"').Groups[1].Value
Write-Host "Releasing $current -> $Version"
$cargo = [regex]::new('(?m)^version = "[^"]+"').Replace($cargo, "version = `"$Version`"", 1)
[IO.File]::WriteAllText((Resolve-Path Cargo.toml), $cargo)

Invoke-Step 'Update Cargo.lock' { cargo update --workspace --offline }
Invoke-Step 'Run tests' { cargo test -p vopre-app -p vopre-core -p vopre-env }
Invoke-Step 'Build release executable' { cargo build --release -p vopre-app }

$exe = 'target\release\vopre.exe'
$hash = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
$sumFile = "$exe.sha256"
[IO.File]::WriteAllText((Join-Path (Get-Location) $sumFile), "$hash  vopre.exe`n")
Write-Host "SHA-256: $hash"

Invoke-Step 'Commit' { git commit -q -am "chore: release $tag" }
Invoke-Step 'Tag' { git tag $tag }
Invoke-Step 'Push dev/rust' { git push -q origin dev/rust }
Invoke-Step 'Push main' { git push -q origin dev/rust:main }
Invoke-Step 'Push tag' { git push -q origin $tag }

$notes = if ($NotesFile) { @('--notes-file', $NotesFile) } else { @('--generate-notes') }
Invoke-Step 'Create GitHub release' {
    gh release create $tag $exe $sumFile --title "Vopre $tag" @notes
}
Write-Host "Done: https://github.com/resin0000/Vopre/releases/tag/$tag" -ForegroundColor Green
