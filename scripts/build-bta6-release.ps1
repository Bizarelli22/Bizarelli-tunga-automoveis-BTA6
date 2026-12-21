<#
.SYNOPSIS
Builds and packages a clean portable Windows x64 archive for BTA6 (`bta6-win64.zip` + `SHA256SUMS.txt`).
.DESCRIPTION
Packages `BizasLauncher.exe`, `bta6.exe`, clean `shader-replace/`, custom loading art, clean `mods/`
(zero logs/state), docs, and `PLAY_BTA6.ps1` under `dist\bta6-win64.zip` + `dist\SHA256SUMS.txt`
matching `updater.rs` 1:1. Contains zero third-party game files, user saves, personal logs, or caches.
.EXAMPLE
.\scripts\build-bta6-release.ps1 -SkipBuild -BinDir "D:\BTA6\bin" -LauncherExe "D:\BTA6\BizasLauncher.exe"
#>
[CmdletBinding()]
param(
    [string]$TargetCpu = "x86-64-v3",
    [string]$OutDir = "",
    [string]$BinDir = "",
    [string]$LauncherExe = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if (-not $OutDir) {
    $OutDir = Join-Path $repoRoot "dist"
}

if (-not $SkipBuild) {
    $prevFlags = $env:RUSTFLAGS
    try {
        $env:RUSTFLAGS = "-C target-cpu=$TargetCpu"
        Push-Location $repoRoot
        try {
            Write-Host "[BTA6-PKG] Building release binary (-C target-cpu=$TargetCpu)..." -ForegroundColor Cyan
            cargo build --release -p larp --locked
            if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
        } finally {
            Pop-Location
        }
    } finally {
        $env:RUSTFLAGS = $prevFlags
    }
}

$binSrc = $null
$binCandidates = @()
if ($BinDir) {
    $binCandidates += (Join-Path $BinDir "bta6.exe")
}
$binCandidates += @(
    (Join-Path $repoRoot "target\release\bta6.exe"),
    (Join-Path $repoRoot "target\release\vodka.exe")
)
foreach ($c in $binCandidates) {
    if ($c -and (Test-Path -LiteralPath $c -PathType Leaf)) {
        $binSrc = $c
        break
    }
}
if (-not $binSrc) {
    throw "No release binary found. Pass -BinDir or run without -SkipBuild."
}

$launcherSrc = $null
$launcherCandidates = @()
if ($LauncherExe) { $launcherCandidates += $LauncherExe }
$launcherCandidates += @(
    (Join-Path $repoRoot "launcher\src-tauri\target\release\bizas-launcher.exe"),
    (Join-Path $repoRoot "BizasLauncher.exe")
)
foreach ($c in $launcherCandidates) {
    if ($c -and (Test-Path -LiteralPath $c -PathType Leaf)) {
        $launcherSrc = $c
        break
    }
}

$stageDir = Join-Path $OutDir "bta6-win64"
$zipPath  = Join-Path $OutDir "bta6-win64.zip"
$sumPath  = Join-Path $OutDir "SHA256SUMS.txt"

if (Test-Path -LiteralPath $stageDir) { Remove-Item -Recurse -Force -LiteralPath $stageDir }
if (Test-Path -LiteralPath $zipPath)  { Remove-Item -Force -LiteralPath $zipPath }
New-Item -ItemType Directory -Force -Path $stageDir, (Join-Path $stageDir "scripts"), (Join-Path $stageDir "docs") | Out-Null

Copy-Item -LiteralPath $binSrc -Destination (Join-Path $stageDir "bta6.exe")
if ($launcherSrc) {
    Copy-Item -LiteralPath $launcherSrc -Destination (Join-Path $stageDir "BizasLauncher.exe")
}
Copy-Item -LiteralPath (Join-Path $repoRoot "PLAY_BTA6.ps1") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "README.md") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "NOTICE.md") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "LICENSE") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "CHANGELOG.md") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "scripts\get-runtimes.ps1") -Destination (Join-Path $stageDir "scripts")
Copy-Item -LiteralPath (Join-Path $repoRoot "docs\settings.recommended-8gb.ini") -Destination (Join-Path $stageDir "docs")

if ($BinDir -and (Test-Path -LiteralPath $BinDir -PathType Container)) {
    # Clean curated shader-replace/ (only .dxil / .views / .interface)
    $srSrc = Join-Path $BinDir "shader-replace"
    if (Test-Path -LiteralPath $srSrc -PathType Container) {
        $srDst = Join-Path $stageDir "shader-replace"
        New-Item -ItemType Directory -Force -Path $srDst | Out-Null
        Get-ChildItem -LiteralPath $srSrc -File | Where-Object {
            $_.Extension -in @(".dxil", ".views", ".interface")
        } | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $srDst }
    }
    # Custom BTA6 loading artwork (zero third-party assets)
    $loadSrc = Join-Path $BinDir "assets\loading"
    if (Test-Path -LiteralPath $loadSrc -PathType Container) {
        $loadDst = Join-Path $stageDir "assets\loading"
        New-Item -ItemType Directory -Force -Path $loadDst | Out-Null
        Get-ChildItem -LiteralPath $loadSrc -File -Filter "bta6_load_*.bmp" | ForEach-Object {
            Copy-Item -LiteralPath $_.FullName -Destination $loadDst
        }
    }
    # Clean BTA6_Lab + ViceHook (exclude personal logs/state/restore_point)
    $modsSrc = Join-Path $BinDir "mods"
    if (Test-Path -LiteralPath $modsSrc -PathType Container) {
        $modsDst = Join-Path $stageDir "mods"
        New-Item -ItemType Directory -Force -Path $modsDst | Out-Null
        foreach ($dll in @("ViceHook.dll", "BTA6_Lab.asi")) {
            $p = Join-Path $modsSrc $dll
            if (Test-Path -LiteralPath $p -PathType Leaf) {
                Copy-Item -LiteralPath $p -Destination $modsDst
            }
        }
        $labSrc = Join-Path $modsSrc "BTA6_Lab"
        if (Test-Path -LiteralPath $labSrc -PathType Container) {
            $labDst = Join-Path $modsDst "BTA6_Lab"
            Copy-Item -Recurse -Force -LiteralPath $labSrc -Destination $labDst
            foreach ($skip in @("state.ini", "restore_point.ini", "wear_look.ini")) {
                $sp = Join-Path $labDst $skip
                if (Test-Path -LiteralPath $sp) { Remove-Item -Force -LiteralPath $sp }
            }
        }
    }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($stageDir, $zipPath, [IO.Compression.CompressionLevel]::Optimal, $false)

$zipHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
$exeHash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $stageDir "bta6.exe")).Hash.ToLowerInvariant()
$lines = @(
    "$zipHash  bta6-win64.zip"
    "$exeHash  bta6.exe"
)
if (Test-Path -LiteralPath (Join-Path $stageDir "BizasLauncher.exe")) {
    $lHash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $stageDir "BizasLauncher.exe")).Hash.ToLowerInvariant()
    $lines += "$lHash  BizasLauncher.exe"
}
$lines | Set-Content -LiteralPath $sumPath -Encoding ascii

Write-Host "[BTA6-PKG] Created: $zipPath ($([Math]::Round((Get-Item $zipPath).Length / 1MB, 2)) MB)" -ForegroundColor Green
Write-Host "[BTA6-PKG] SHA256SUMS.txt:" -ForegroundColor Yellow
$lines | ForEach-Object { Write-Host "  $_" }
