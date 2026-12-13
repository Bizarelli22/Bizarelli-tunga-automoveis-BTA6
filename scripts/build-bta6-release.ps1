<#
.SYNOPSIS
Builds and packages a clean portable Windows x64 archive for BTA6 (source-built binary + launcher + docs).
.DESCRIPTION
Compiles the release binary (unless -SkipBuild is passed) and stages a portable folder and ZIP
under dist\ with SHA256SUMS.txt. Contains zero third-party game files, saves, or shader caches.
.EXAMPLE
.\scripts\build-bta6-release.ps1
.EXAMPLE
.\scripts\build-bta6-release.ps1 -SkipBuild -TargetCpu x86-64-v3
#>
[CmdletBinding()]
param(
    [string]$TargetCpu = "x86-64-v3",
    [string]$OutDir = "",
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
foreach ($c in @(
    (Join-Path $repoRoot "target\release\bta6.exe"),
    (Join-Path $repoRoot "target\release\vodka.exe")
)) {
    if (Test-Path -LiteralPath $c -PathType Leaf) {
        $binSrc = $c
        break
    }
}
if (-not $binSrc) {
    throw "No release binary found under target\release\. Run without -SkipBuild first."
}

$stageDir = Join-Path $OutDir "BTA6-win64-portable"
$zipPath  = Join-Path $OutDir "BTA6-win64-portable.zip"
$sumPath  = Join-Path $OutDir "SHA256SUMS.txt"

if (Test-Path -LiteralPath $stageDir) { Remove-Item -Recurse -Force -LiteralPath $stageDir }
if (Test-Path -LiteralPath $zipPath)  { Remove-Item -Force -LiteralPath $zipPath }
New-Item -ItemType Directory -Force -Path $stageDir, (Join-Path $stageDir "scripts"), (Join-Path $stageDir "docs") | Out-Null

Copy-Item -LiteralPath $binSrc -Destination (Join-Path $stageDir "bta6.exe")
Copy-Item -LiteralPath (Join-Path $repoRoot "PLAY_BTA6.ps1") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "README.md") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "NOTICE.md") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "LICENSE") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "CHANGELOG.md") -Destination $stageDir
Copy-Item -LiteralPath (Join-Path $repoRoot "scripts\get-runtimes.ps1") -Destination (Join-Path $stageDir "scripts")
Copy-Item -LiteralPath (Join-Path $repoRoot "docs\settings.recommended-8gb.ini") -Destination (Join-Path $stageDir "docs")

Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($stageDir, $zipPath, [IO.Compression.CompressionLevel]::Optimal, $false)

$zipHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
$exeHash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $stageDir "bta6.exe")).Hash.ToLowerInvariant()
@(
    "$zipHash  BTA6-win64-portable.zip"
    "$exeHash  bta6.exe"
) | Set-Content -LiteralPath $sumPath -Encoding ascii

Write-Host "[BTA6-PKG] Created: $zipPath" -ForegroundColor Green
Write-Host "[BTA6-PKG] SHA256 : $zipHash" -ForegroundColor Yellow
