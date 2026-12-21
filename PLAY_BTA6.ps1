<#
.SYNOPSIS
Portable hardware-adaptive launcher for the BTA6 D3D12/HLE compatibility runtime.
.DESCRIPTION
Auto-detects GPU VRAM, system RAM, CPU threads, and monitor resolution to select an optimal
Tier 0..4 memory and streaming profile. Automatically fetches official publisher runtimes
(Microsoft Direct3D 12 Agility SDK and AMD FidelityFX FSR) via scripts\get-runtimes.ps1 on
first run if missing.
Zero hardcoded drive paths: runtime data (data\) and caches (cache\) live beside this script
(matching BizasLauncher.exe 1:1, and reading launcher-config.json if present) unless overridden
via -DataDir / -CacheDir or LARP_DATA_DIR / LARP_CACHE_DIR.
.EXAMPLE
.\PLAY_BTA6.ps1 -Target 'D:\Apps\TargetApp\app.exe'
.EXAMPLE
.\PLAY_BTA6.ps1 -Target 'D:\Apps\TargetApp'
.EXAMPLE
.\PLAY_BTA6.ps1 -DryRun -SimulateVramGb 8 -SimulateRamGb 32 -SimulateCores 16
#>
[CmdletBinding()]
param(
    [Alias("Game")]
    [string]$Target = "",
    [ValidateSet("auto", "0", "1", "2", "3", "4")]
    [string]$Tier = "auto",
    [switch]$NativeOnly,
    [string]$Resolution = "",
    [ValidateRange(20, 240)]
    [int]$FrameRate = 60,
    [int]$CardBudgetMb = 0,
    [int]$StreamBudgetMb = 0,
    [ValidateSet("", "series-s", "series-x")]
    [string]$Console = "",
    [string]$DataDir = "",
    [string]$CacheDir = "",
    [switch]$SkipRuntimes,
    [switch]$DryRun,
    [double]$SimulateVramGb = 0,
    [double]$SimulateRamGb = 0,
    [int]$SimulateCores = 0
)

$ErrorActionPreference = "Stop"
$here = if ($PSScriptRoot) { $PSScriptRoot } else { (Get-Location).Path }

function Resolve-Bta6RuntimeBinary {
    param([string]$Root)
    $candidates = @(
        (Join-Path $Root "bta6.exe"),
        (Join-Path $Root "target\release\bta6.exe"),
        (Join-Path $Root "vodka.exe"),
        (Join-Path $Root "target\release\vodka.exe")
    )
    foreach ($c in $candidates) {
        if (Test-Path -LiteralPath $c -PathType Leaf) {
            return $c
        }
    }
    return $null
}

function Resolve-TargetExecutable {
    param([string]$InputPath)
    if (Test-Path -LiteralPath $InputPath -PathType Leaf) {
        return $InputPath
    }
    if (Test-Path -LiteralPath $InputPath -PathType Container) {
        # Check direct folder and common nested subfolders (e.g. "TargetRoot\game\")
        $searchDirs = @($InputPath)
        foreach ($sub in @("game", "Game", "Content", "bin")) {
            $cand = Join-Path $InputPath $sub
            if (Test-Path -LiteralPath $cand -PathType Container) {
                $searchDirs += $cand
            }
        }
        foreach ($dir in $searchDirs) {
            $exes = Get-ChildItem -LiteralPath $dir -Filter "*.exe" -File -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -notmatch '^(unins|setup|install|crash|report|launcher|updater|bta6|bizas|vodka|larp|tequila|kelvaroq|victory)' } |
                Sort-Object Length -Descending
            if ($exes -and $exes.Count -gt 0) {
                return $exes[0].FullName
            }
        }
    }
    return $InputPath
}

function Get-Bta6HardwareInfo {
    param(
        [double]$SimVramGb,
        [double]$SimRamGb,
        [int]$SimCores
    )

    $gpuName = "Unknown GPU"
    $vramMb  = 0

    if ($SimVramGb -gt 0) {
        $gpuName = "Simulated GPU (${SimVramGb} GB VRAM)"
        $vramMb  = [int][math]::Round($SimVramGb * 1024)
    } else {
        # Read 64-bit qwMemorySize from Display Class registry (Win32_VideoController.AdapterRAM overflows at 4 GB)
        $regBase  = 'HKLM:\SYSTEM\ControlSet001\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
        $bestMb   = 0
        $bestName = ""
        Get-ChildItem $regBase -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -match '^\d{4}$' } | ForEach-Object {
            $p = Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue
            if ($p -and $p.DriverDesc -and $p.DriverDesc -notmatch 'Microsoft Basic|Parsec|Virtual|Remote') {
                $bytes = 0
                if ($p.'HardwareInformation.qwMemorySize') {
                    $bytes = [uint64]$p.'HardwareInformation.qwMemorySize'
                } elseif ($p.'HardwareInformation.MemorySize') {
                    if ($p.'HardwareInformation.MemorySize' -is [byte[]]) {
                        $bytes = [BitConverter]::ToUInt32($p.'HardwareInformation.MemorySize', 0)
                    } else {
                        $bytes = [uint64]$p.'HardwareInformation.MemorySize'
                    }
                }
                $mb = [int][math]::Round($bytes / 1MB)
                if ($mb -gt $bestMb) {
                    $bestMb   = $mb
                    $bestName = [string]$p.DriverDesc
                }
            }
        }
        if ($bestMb -gt 0) {
            $vramMb  = $bestMb
            $gpuName = $bestName
        } else {
            $vcFallback = Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -notmatch 'Microsoft Basic|Virtual' } |
                Sort-Object AdapterRAM -Descending | Select-Object -First 1
            if ($vcFallback) {
                $gpuName = [string]$vcFallback.Name
                $vramMb  = [int][math]::Round([uint64]$vcFallback.AdapterRAM / 1MB)
            }
        }
    }

    $cs = Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue
    $ramGb = if ($SimRamGb -gt 0) {
        [math]::Round($SimRamGb, 1)
    } elseif ($cs) {
        [math]::Round($cs.TotalPhysicalMemory / 1GB, 1)
    } else {
        16.0
    }

    $cores = if ($SimCores -gt 0) {
        $SimCores
    } elseif ($cs) {
        [int]$cs.NumberOfLogicalProcessors
    } else {
        8
    }

    $monW = 1920
    $monH = 1080
    $vcMon = Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue |
        Where-Object { $_.CurrentHorizontalResolution -gt 0 } | Select-Object -First 1
    if ($vcMon) {
        $monW = [int]$vcMon.CurrentHorizontalResolution
        $monH = [int]$vcMon.CurrentVerticalResolution
    }

    return [pscustomobject]@{
        GpuName = $gpuName
        VramMb  = $vramMb
        VramGb  = [math]::Round($vramMb / 1024.0, 2)
        RamGb   = $ramGb
        Cores   = $cores
        MonW    = $monW
        MonH    = $monH
    }
}

function Select-Bta6TierProfile {
    param(
        [string]$RequestedTier,
        [pscustomobject]$Hw
    )

    $tierNum = if ($RequestedTier -ne "auto") {
        [int]$RequestedTier
    } else {
        if ($Hw.VramGb -le 4.5) { 0 }
        elseif ($Hw.VramGb -lt 7.0) { 1 }
        elseif ($Hw.VramGb -lt 9.6) { 2 }
        elseif ($Hw.VramGb -lt 13.6) { 3 }
        else { 4 }
    }

    $halfCores = [math]::Max(2, [int][math]::Floor($Hw.Cores / 2))
    $nativeRes = "$($Hw.MonW)x$($Hw.MonH)"
    $lowRam    = ($Hw.RamGb -le 18.0)

    switch ($tierNum) {
        0 {
            $p = @{
                Tier            = 0
                Label           = "Tier 0 (4 GB VRAM - Ultra-Low Stable)"
                Console         = "series-s"
                CardBudgetMb    = 3200
                StreamBudgetMb  = 1280
                ArenaKeep       = 16
                DStorageWorkers = [math]::Min(4, $halfCores)
                DefaultRes      = "1280x720"
            }
        }
        1 {
            $p = @{
                Tier            = 1
                Label           = "Tier 1 (6 GB VRAM - Entry Optimized)"
                Console         = "series-s"
                CardBudgetMb    = 4600
                StreamBudgetMb  = 1600
                ArenaKeep       = 24
                DStorageWorkers = [math]::Min(6, $halfCores)
                DefaultRes      = if ($Hw.MonW -le 1366 -and $Hw.MonH -le 768) { $nativeRes } else { "1280x720" }
            }
        }
        2 {
            $p = @{
                Tier            = 2
                Label           = "Tier 2 (8 GB VRAM - Sweet-Spot RDNA 2 / 8 GB)"
                Console         = "series-s"
                CardBudgetMb    = 5400
                StreamBudgetMb  = 2048
                ArenaKeep       = 32
                DStorageWorkers = [math]::Min(6, $halfCores)
                DefaultRes      = if ($Hw.MonW -le 1600 -and $Hw.MonH -le 900) { $nativeRes } else { "1280x720" }
            }
        }
        3 {
            $calcBudget = [math]::Min(9200, [math]::Max(7600, [int][math]::Floor($Hw.VramMb * 0.78)))
            $p = @{
                Tier            = 3
                Label           = "Tier 3 (10-12 GB VRAM - High Native)"
                Console         = "series-s"
                CardBudgetMb    = $calcBudget
                StreamBudgetMb  = 3072
                ArenaKeep       = 64
                DStorageWorkers = [math]::Min(8, $halfCores)
                DefaultRes      = if ($Hw.MonW -le 1920 -and $Hw.MonH -le 1080) { $nativeRes } else { "1920x1080" }
            }
        }
        default {
            $calcBudget = [math]::Min(14000, [math]::Max(11500, [int][math]::Floor($Hw.VramMb * 0.80)))
            $p = @{
                Tier            = 4
                Label           = "Tier 4 (16+ GB VRAM - Enthusiast)"
                Console         = if ($Hw.RamGb -ge 28.0) { "series-x" } else { "series-s" }
                CardBudgetMb    = $calcBudget
                StreamBudgetMb  = 4096
                ArenaKeep       = 128
                DStorageWorkers = [math]::Min(8, $halfCores)
                DefaultRes      = $nativeRes
            }
        }
    }

    # Low-RAM guardrail (<= 18 GB DDR4/DDR5): cap arena retention and streaming to prevent pagefile thrash
    if ($lowRam -and $p.Tier -ge 2) {
        $p.ArenaKeep      = [math]::Min($p.ArenaKeep, 16)
        $p.StreamBudgetMb = [math]::Min($p.StreamBudgetMb, 1536)
        $p.Label          = "$($p.Label) [Low-RAM Guardrail <=18GB]"
    }

    return [pscustomobject]$p
}

$exe = Resolve-Bta6RuntimeBinary -Root $here
if (-not $exe -and -not $DryRun) {
    throw "No BTA6 runtime binary found in '$here' or 'target\release\'. Build with 'cargo build --release -p larp'."
}
if (-not $exe) {
    $exe = Join-Path $here "target\release\vodka.exe"
}
$runtimeRoot = $here

$targetNote = Join-Path $here "bta6_target_path.txt"
$legacyNote = Join-Path $here "bta6_game_path.txt"
if (-not $Target -and (Test-Path -LiteralPath $targetNote -PathType Leaf)) {
    $Target = (Get-Content -LiteralPath $targetNote -TotalCount 1).Trim()
} elseif (-not $Target -and (Test-Path -LiteralPath $legacyNote -PathType Leaf)) {
    $Target = (Get-Content -LiteralPath $legacyNote -TotalCount 1).Trim()
}
if (-not $Target -and -not $DryRun) {
    $Target = (Read-Host "Path to target executable (or folder containing the target .exe)").Trim('"', ' ')
}
if ($Target) {
    $Target = Resolve-TargetExecutable -InputPath $Target
    if (-not $DryRun) {
        if (-not (Test-Path -LiteralPath $Target -PathType Leaf)) {
            throw "Target executable not found at '$Target'. Pass -Target pointing to the target .exe or its folder."
        }
        Set-Content -LiteralPath $targetNote -Value $Target -Encoding utf8
    }
} else {
    $Target = "<PATH_TO_TARGET_EXECUTABLE>"
}

if (-not $DryRun -and -not $SkipRuntimes) {
    $getRuntimes = Join-Path $here "scripts\get-runtimes.ps1"
    if (Test-Path -LiteralPath $getRuntimes -PathType Leaf) {
        # Fetch only official publisher SDKs (Microsoft D3D12 Agility SDK & AMD FidelityFX FSR)
        $need = @()
        if (-not (Test-Path -LiteralPath (Join-Path $runtimeRoot "D3D12\D3D12Core.dll"))) { $need += "D3D12" }
        if (-not (Test-Path -LiteralPath (Join-Path $runtimeRoot "fsr\amd_fidelityfx_loader_dx12.dll"))) { $need += "FSR" }
        if ($need.Count -gt 0) {
            Write-Host "[BTA6] Fetching official publisher SDKs ($($need -join ', '))..." -ForegroundColor Cyan
            & $getRuntimes -Destination $runtimeRoot -Components $need
        }
    }
}

$hw      = Get-Bta6HardwareInfo -SimVramGb $SimulateVramGb -SimRamGb $SimulateRamGb -SimCores $SimulateCores
$profile = Select-Bta6TierProfile -RequestedTier $Tier -Hw $hw

$finalConsole = if ($Console) { $Console } else { $profile.Console }
$finalCardMb  = if ($CardBudgetMb -gt 0) { $CardBudgetMb } else { $profile.CardBudgetMb }
$finalStream  = if ($StreamBudgetMb -gt 0) { $StreamBudgetMb } else { $profile.StreamBudgetMb }
$finalRes     = if ($Resolution) { $Resolution } else { $profile.DefaultRes }

# Read launcher-config.json beside this script (if present) so PLAY_BTA6.ps1 and
# BizasLauncher.exe always share the exact same bta6.exe, cache/, data/, and shader-replace/.
$launcherCfg = $null
$launcherCfgPath = Join-Path $here "launcher-config.json"
if (Test-Path -LiteralPath $launcherCfgPath -PathType Leaf) {
    try {
        $launcherCfg = Get-Content -LiteralPath $launcherCfgPath -Raw | ConvertFrom-Json
    } catch {}
}

$cfgData   = if ($launcherCfg -and $launcherCfg.paths -and $launcherCfg.paths.dataDir) { [string]$launcherCfg.paths.dataDir } else { "" }
$cfgCache  = if ($launcherCfg -and $launcherCfg.paths -and $launcherCfg.paths.cacheDir) { [string]$launcherCfg.paths.cacheDir } else { "" }
$cfgShader = if ($launcherCfg -and $launcherCfg.paths -and $launcherCfg.paths.shaderReplace) { [string]$launcherCfg.paths.shaderReplace } else { "" }

$resolvedData  = if ($DataDir) { $DataDir } elseif ($env:LARP_DATA_DIR) { $env:LARP_DATA_DIR } elseif ($cfgData) { $cfgData } else { Join-Path $here "data" }
$resolvedCache = if ($CacheDir) { $CacheDir } elseif ($env:LARP_CACHE_DIR) { $env:LARP_CACHE_DIR } elseif ($cfgCache) { $cfgCache } else { Join-Path $here "cache" }
$resolvedShader = if ($env:LARP_SHADER_REPLACE) { $env:LARP_SHADER_REPLACE } elseif ($cfgShader -and (Test-Path -LiteralPath $cfgShader -PathType Container)) { $cfgShader } elseif (Test-Path -LiteralPath (Join-Path $runtimeRoot "shader-replace") -PathType Container) { Join-Path $runtimeRoot "shader-replace" } else { "" }

$envNames = @(
    "LARP_CACHE_DIR",
    "LARP_DATA_DIR",
    "LARP_SHADER_REPLACE",
    "LARP_FSR_PATH",
    "LARP_FRAME_RATE",
    "LARP_ARENA_KEEP",
    "LARP_UPLOAD_HEAP_RETAIN",
    "LARP_PRELOAD_NO_DEPTH",
    "LARP_DSTORAGE_WORKERS",
    "LARP_AMD_GLASS_PREPASS",
    "LARP_HEAP_DIRECT",
    "LARP_SUBMIT_AHEAD",
    "LARP_RESOLUTION",
    "LARP_ULTRAWIDE",
    "LARP_FRAME_GENERATION"
)
$savedEnv = @{}
foreach ($k in $envNames) {
    $savedEnv[$k] = [Environment]::GetEnvironmentVariable($k, "Process")
}

$exitCode = 0
try {
    $env:LARP_CACHE_DIR          = $resolvedCache
    $env:LARP_DATA_DIR           = $resolvedData
    if ($resolvedShader) {
        $env:LARP_SHADER_REPLACE = $resolvedShader
    }
    if (-not $env:LARP_FSR_PATH) {
        $env:LARP_FSR_PATH = Join-Path $runtimeRoot "fsr"
    }
    $env:LARP_FRAME_RATE         = "$FrameRate"
    $env:LARP_ARENA_KEEP         = "$($profile.ArenaKeep)"
    $env:LARP_UPLOAD_HEAP_RETAIN = "0"
    $env:LARP_PRELOAD_NO_DEPTH   = "drawn"
    $env:LARP_DSTORAGE_WORKERS   = "$($profile.DStorageWorkers)"
    if (-not $env:LARP_AMD_GLASS_PREPASS) {
        $env:LARP_AMD_GLASS_PREPASS = "1"
    }
    # Direct GPU upload heap + submit-ahead pipelining (auto-falls back if GPU lacks ReBAR/GPU_UPLOAD)
    if (-not $env:LARP_HEAP_DIRECT) {
        $env:LARP_HEAP_DIRECT = "1"
    }
    if (-not $env:LARP_SUBMIT_AHEAD) {
        $env:LARP_SUBMIT_AHEAD = "1"
    }

    $standardRes = @("1280x720", "1920x1080", "2560x1440", "3840x2160")
    if ($standardRes -contains $finalRes) {
        Remove-Item Env:LARP_ULTRAWIDE -ErrorAction SilentlyContinue
        $env:LARP_RESOLUTION = $finalRes
        $resLabel = $finalRes
    } else {
        Remove-Item Env:LARP_RESOLUTION -ErrorAction SilentlyContinue
        $env:LARP_ULTRAWIDE = "1"
        $resLabel = "$finalRes (1:1 native)"
    }

    if ($NativeOnly) {
        $env:LARP_FRAME_GENERATION = "off"
        $fgLabel = "FG OFF (Native)"
    } else {
        Remove-Item Env:LARP_FRAME_GENERATION -ErrorAction SilentlyContinue
        $fgLabel = "FSR + FG (settings.ini)"
    }

    Write-Host "[BTA6] Hardware : $($hw.GpuName) ($($hw.VramGb) GB VRAM) | $($hw.RamGb) GB RAM | $($hw.Cores) threads | Monitor $($hw.MonW)x$($hw.MonH)" -ForegroundColor Yellow
    Write-Host "[BTA6] Profile  : $($profile.Label) | $fgLabel | $resLabel" -ForegroundColor Green
    Write-Host "[BTA6] Budgets  : console=$finalConsole | card-budget=${finalCardMb}MB | stream-budget=${finalStream}MB | arena-keep=$($profile.ArenaKeep)MB | dstorage-workers=$($profile.DStorageWorkers)" -ForegroundColor Cyan
    Write-Host "[BTA6] Storage  : data=$resolvedData | cache=$resolvedCache" -ForegroundColor DarkGray

    if ($DryRun) {
        Write-Output "DRYRUN_CMD: `"$exe`" run `"$Target`" --execute --console $finalConsole --stream-budget $finalStream --card-budget $finalCardMb"
        Write-Output "DRYRUN_ENV: LARP_DATA_DIR=$($env:LARP_DATA_DIR) LARP_CACHE_DIR=$($env:LARP_CACHE_DIR) LARP_SHADER_REPLACE=$($env:LARP_SHADER_REPLACE) LARP_HEAP_DIRECT=$($env:LARP_HEAP_DIRECT) LARP_SUBMIT_AHEAD=$($env:LARP_SUBMIT_AHEAD) LARP_PRELOAD_NO_DEPTH=$($env:LARP_PRELOAD_NO_DEPTH) LARP_ULTRAWIDE=$($env:LARP_ULTRAWIDE) LARP_RESOLUTION=$($env:LARP_RESOLUTION)"
        exit 0
    }

    New-Item -ItemType Directory -Force -Path $resolvedCache, $resolvedData | Out-Null

    Push-Location $runtimeRoot
    try {
        & $exe run $Target --execute --console $finalConsole --stream-budget $finalStream --card-budget $finalCardMb
        $exitCode = $LASTEXITCODE
    } finally {
        Pop-Location
    }
} finally {
    foreach ($k in $envNames) {
        [Environment]::SetEnvironmentVariable($k, $savedEnv[$k], "Process")
    }
}

exit $exitCode
