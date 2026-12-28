# BTA6 — High-Efficiency D3D12 / HLE Compatibility Runtime & Biza's Launcher

<p align="center">
  <img src="docs/bta6-cover.jpg" alt="BTA6 — Independent D3D12 Runtime & Biza's Launcher" width="420" />
</p>

<p align="center">
  <a href="https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6/releases/latest">
    <img src="https://img.shields.io/badge/DOWNLOAD%20BIZA'S%20LAUNCHER-v2.6.0%20(Windows%20x64)-22c55e?style=for-the-badge&logo=windows" alt="Download Biza's Launcher v2.6.0" />
  </a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-blue.svg" alt="GPL-3.0-or-later" /></a>
  <a href="#quick-start-no-command-line-needed"><img src="https://img.shields.io/badge/Setup-100%25%20Visual%20Launcher-eab308.svg" alt="Visual Setup" /></a>
  <a href="#verified-v260-benchmarks--fps-targets"><img src="https://img.shields.io/badge/Graphics-D3D12%20SM%206.6%20%2B%20DXR-E63946.svg" alt="D3D12 DXR" /></a>
  <a href="#hardware--display-compatibility-matrix"><img src="https://img.shields.io/badge/VRAM-6--24%20GB%20Universal-2A9D8F.svg" alt="6-24 GB Universal" /></a>
</p>

**BTA6** is an independent, open-source (`GPL-3.0-or-later`) **Direct3D 12 / HLE compatibility runtime**, shader translator, and portable desktop frontend (**Biza's Launcher**) written in Rust and Tauri for Windows x64.

It focuses on **high native frame rates**, **locked post-Frame Generation display pacing (`60 / 120 / 144 Hz`)**, **stable long-session VRAM management on 6–24 GB GPUs**, **hardware-aware upscaling (`FSR 3.1 / 4.1`, `DLSS`, `XeSS 2.0`)**, and **native PC ergonomics** — all configurable visually with zero command-line setup.

> [!IMPORTANT]
> **Independent Open-Source & Clean-Room Notice:** This repository contains **only** the open-source D3D12/HLE runtime, shader translation layer, Biza's Launcher source code, and technical documentation. **No proprietary executables, media, assets, encryption keys, or copyrighted third-party files are included, hosted, or redistributed.** Users must supply their own legally owned local files. This is an independent engineering project with no affiliation with any hardware vendor, console manufacturer, or software publisher (see [`LICENSE`](LICENSE) and [`NOTICE.md`](NOTICE.md)).

---

## Quick Start (No Command Line Needed)

> [!WARNING]
> **Do NOT use `Code -> Download ZIP`!** GitHub's source archive does **not** include prebuilt executables. Always download **`bta6-win64.zip`** from the **Releases** page using the green button above.

1. **Download [`bta6-win64.zip`](https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6/releases/latest)**
   - You only need **`bta6-win64.zip`** (`~46 MiB`). The accompanying `SHA256SUMS.txt` is automatically read in the background by the Launcher's updater to verify `bta6-win64.zip`, `BizasLauncher.exe`, and `bta6.exe` independently.
   - Keep your GPU drivers current: **[AMD Drivers](https://www.amd.com/en/support)** · **[NVIDIA Drivers](https://www.nvidia.com/drivers/)** · **[Intel Arc Drivers](https://www.intel.com/content/www/us/en/download-center/home.html)**.
2. **Extract to a Clean Standalone Folder**
   - Extract `bta6-win64.zip` into its own folder (e.g. `D:\BTA6\`). Do **not** extract inside your large user-supplied content folder — Biza's Launcher runs 100% portably and never modifies original files.
   - Double-click **`BizasLauncher.exe`**.
3. **Select Your Local Folder & Isolate Old Conflicts (1 Click)**
   - Click **Choose Folder** and point to the root folder of your compatible local files (auto-detected recursively).
   - If you previously tested other runtimes, open the **System** tab and click **Isolate & Open Folder** to move legacy conflicting DLLs or environment variables into a reversible backup folder (`_bta6_quarantine_backup\`).
4. **Install GPU Runtimes, Auto-Calibrate & Prepare Shaders (First Run Only)**
   - Open **Runtimes** and click **Install Essentials** (auto-detects AMD / NVIDIA / Intel and verifies official runtime DLLs by SHA-256).
   - Return to **Play** and click **Auto-Calibrate PC** — automatically sets the optimal memory profile, upscaler, resolution scale, VRAM caps, and 6-core CPU guardrails for your hardware.
   - Click **Prepare Shaders** once. Subsequent launches warm-start in seconds (`~40 ms` cached preload).
5. **Play & Stay Updated (Offline-First)**
   - Click **Play** (works fully **offline**).
   - Use **Check Updates** inside the Launcher to verify and update **Biza's Launcher** and **`bta6.exe`** independently via SHA-256 without touching saves or shader caches.

---

## Hardware & Display Compatibility Matrix

| Hardware / Tier | Auto-Selected Stack (`v2.6.0`) | Specific Optimizations Enabled Automatically |
| :--- | :--- | :--- |
| **OS & Graphics API** | **Windows 10 (21H2+) / Windows 11 x64** · **Direct3D 12** (`FL 12_1+`, `SM 6.6`, `DXR 1.1`) | Portable standalone directory, offline-first execution, zero registry edits, reversible `_bta6_quarantine_backup\` conflict isolation |
| **AMD Radeon RX 6000 / 7000 (RDNA2 / RDNA3, 6–16+ GB)** | **Auto Native `FSR 3.1.6`** + **XeSS-FG 2×** (DP4a) + Anti-Lag 2 | Automatically selects native `FSR 3.1.6` over slow emulated `FSR 4.1.2` on non-RDNA4 (`+6` to `+9` native FPS, `-174 MB` VRAM), 4-shader AMD Windows TDR fix (`0x887A0006`), re-armable 0 B RT convergence veil, `copyheaps` 256 KiB packing (`-200 MB` VRAM), `2 MiB` RT slabs on `< 10 GB` cards |
| **AMD Radeon RX 9000 (RDNA4, 16 GB+)** | **Hardware `FSR 4.1.2`** + **XeSS-FG / FSR-FG 2×** | Hardware FP8/WMMA FSR 4.1.2 kept automatically (`LARP_FSR_VERSION` overridable), full native reactive & transparency masks |
| **NVIDIA GeForce RTX 20 / 30 / 40 / 50** | **DLSS** Super Resolution + **DLSS-G** (2×/3×/4× on RTX 40/50 via Streamline) + Reflex | Native Reflex latency pacing, Streamline VSync capability detection, optional XeSS-FG 2× fallback on RTX 20/30 |
| **Intel Arc (Alchemist / Battlemage)** | **Native XMX `XeSS 2.0`** + **XeSS-FG** (2×/3×/4×) + XeLL | Native title `R8_UNORM` reactive mask forwarded at `0 ms` / `0 B` (`LARP_XESS_NATIVE_REACTIVE`), HDR-safe AMD RCAS/CAS sharpening |
| **6–8 GB VRAM GPUs (`1080p`)** | Compact 8 GB profile · `Medium` preset · `streamBudget=1350` · `keptMipsMb=64` | 4-state WDDM VRAM hysteresis, D3D12 Tight Alignment (`4 KiB`, saves `757–1,182 MB`), `3×` static BLAS compaction, placed-texture unmap eviction, 5-channel Adaptive FPS Hydration |
| **10–12 GB VRAM GPUs (`1080p / 1440p`)** | Expanded 12+ GB profile · `High` preset · `keptMipsMb=512` | Full `1440p` Quality scaling with zero small-object culling and expanded `SLOD2–4` (`12/24/48`) |
| **16–24+ GB VRAM GPUs (`1440p / 4K`)** | Expanded 16+ GB profile · `High / Ultra` · `keptMipsMb=1024` | 4K-safe memory/shadow/volumetric caps, `Ultra` `SLOD2–4` (`16/32/64`), optional Native AA / DLAA |
| **6-Core / `<= 8`-Thread CPUs** | `frame_pacing=off` guardrail · `8` subrender workers | Cuts CPU frame-wait hitches by **`-54%`** while preserving high `1% Low` stability |
| **Displays (`60 / 120 / 144 Hz`, `16:9` & `21:9`)** | Locked post-FG display cap (`60 / 120 / 144 FPS`) | `frame_rate = 60` locks **displayed** FPS to `60.0` even with 2× FG (`30 native × 2`, menus stay `60 FPS`, zero 40 FPS VBlank quantization); true `21:9/32:9` auto-detected without downscaling `16:9` displays |

---

## Verified `v2.6.0` Benchmarks & FPS Targets

### Test Bench (Entry 8 GB VRAM Hardware Floor)
- **CPU:** AMD Ryzen 7 5700X (8c/16t) · **GPU:** AMD Radeon RX 6600 **8 GB** (RDNA2, SAM/ReBAR ON)
- **RAM:** 32 GB DDR4-3600 · **OS:** Windows 11 Pro x64 · **Ray Tracing (DXR):** **ON** in all runs

### 1. Live 3D `1920×1080` Performance (`v2.6.0`, DXR ON, `XeSS-FG 2×`, Zero Errors)

| Profile (`1920×1080` Output, RX 6600 8 GB) | Internal Render | Native FPS | Displayed FPS (FG 2×) | Worst Frame (`max ms`) | Hitches `> 50 ms` | Notes |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| **Prior Emulated `FSR 4.1.2` UQ (Non-RDNA4)** | `1472×832` | `29.9–30.1` | `60.1–60.3` | `49.9 ms` | `0` | Replaced automatically by native `FSR 3.1.6` |
| **`v2.6.0` `XeSS 2.0` Quality + Native Reactive Mask** | `1280×720` | `36.8–37.2` | `73.4–74.3` | `40.5–45.3 ms` | **`0`** | Native `R8_UNORM` mask (`0 ms` / `0 B` extra) |
| **`v2.6.0` Auto `FSR 3.1.6` Quality (Uncapped Post-FG)** | `1280×720` | **`38.8–39.7`** | **`77.9–78.9`** | **`26.3–37.8 ms`** | **`0`** | Peak smoothness (`-8 MB` VRAM via built-in RCAS) |
| **`v2.6.0` Auto `FSR 3.1.6` Ultra Quality (`+33%` pixels)** | **`1472×832`** | **`34.9–35.8`** *(peak `46.7` / `31.9` at `6,800` draws)* | **`69.7–71.2`** *(peak `83.9` / `65.0` at `6,800` draws)* | **`31.2–45.9 ms`** | **`0`** | Crisp sub-pixel geometry, hair, foliage & horizon + native reactive/transparency masks |
| **`v2.6.0` Default — Locked 60 Hz Display Cap (`LARP_FG_DISPLAY_CAP=1`)** | **`1472×832`** | **`30.0–30.4`** | **Locked `59.0–60.0`** *(menus `60.0`)* | `43.8–50.2 ms` | **`0–1`** | **`-107 MB` VRAM** (`Streamed -154 MB`), `0.1 ms` GPU headroom in open areas, zero thermal waste |

### 2. Multi-Biome Native FPS Evolution (`FG=off`, `1366×768` 1:1, DXR ON, RX 6600 8 GB)

| Multi-Biome Stress Metric (`FG=off`, DXR ON) | Initial Baseline | `v2.4.0` | **`v2.5.0 – v2.6.0` (PGO 6-Biome + Zero-Alloc)** | Verified Gain |
| :--- | :---: | :---: | :---: | :---: |
| **Urban Day / Night Storm / Open Bay Water** | `35.60 FPS` | `40.11` / `45.73` / `39.55` | **`45.93`** / **`57.23`** / **`51.75 FPS`** | **`+10.3` to `+16.1` native FPS** |
| **Heavy Rain (Urban Stress)** | `~28.0 FPS` | `36.67` *(1% `28.26`)* | **`43.58 FPS`** *(1% **`35.43–36.33`**)* | **`+6.91` avg / `+8.07` 1% Low** |
| **Dense Foliage / Wetlands** | `26.10 FPS` | `29.41` *(1% `26.25`)* | **`36.30 FPS`** *(1% **`32.34`**, `-207 MB` VRAM)* | **`+6.89` avg / `+6.09` 1% Low** |
| **CPU Submission Prep (`avg` / `max`)** | `> 10 ms` | `6.17` / `13.5 ms` | **`5.47–5.81 ms`** / **`9.8 ms`** (`-27.4%`) | Zero-alloc `thread_local!` batch + `4 KiB` write-in-place |
| **6-Core CPU Pacing Stability (`<= 8` threads)** | `154` hitches | `154` hitches | **`71` hitches (`-54%`)** | Automatic 6-core guardrail in `Auto-Calibrate PC` |

---

## Core Features & Engineering Highlights (`v2.6.0`)

- **Smart Upscaling & Clean Visuals:** Auto-selects native `FSR 3.1.6` on RDNA2/RDNA3/NVIDIA/Intel (keeping hardware `FSR 4.1.2` on RDNA4), forwards native title reactive & transparency masks to both FSR and Intel XeSS (`0 ms` / `0 B` extra), wires HDR-safe AMD RCAS/CAS (`0.1`) into XeSS/DLSS, fixes monotonic `SLOD2–4` distances (`8/16/32`), disables blurry stock VRS (`vrs_enabled=off`), and uses exact F16 precision for character facial rigs.
- **Zero-Rainbow Re-Armable RT Convergence Veil (`planes.rs`):** Holds a `0 B` convergence veil across both initial 3D boot (`WORLD_DRAW_THRESHOLD = 250`) and subsequent save reloads (`RT_CONVERGE_FRAMES = 36`), eliminating colored RTGI denoiser blotches on world reveal.
- **Locked Post-FG Display Pacing (`frame.rs`, `xefg.rs`):** High-resolution Windows Waitable Timers (`±0.1 ms`) combined with live FG-multiplier awareness keep `60 / 120 / 144 FPS` caps accurate on screen without dropping menus below `60 FPS` or triggering 40 FPS VBlank quantization.
- **AMD Windows TDR & DirectStorage Hardening (`code.rs`, `mips.rs`, `dstorage.rs`):** Neutralizes the 4 LOD-crossfade dither pixel shaders behind `0x887A0006` resets on AMD Windows without discarding geometry, adds `no_room` compaction cooldown, and falls back seamlessly from `libdeflate` to `zlib-rs` on non-standard trailing-padding streams.
- **Long-Session VRAM & RAM Stability (`cardmem.rs`, `emptypages.rs`, `population.rs`):** 4-state WDDM VRAM hysteresis, D3D12 Tight Alignment Tier 1 (`4 KiB`), `3×` static BLAS compaction, placed-texture unmap eviction, empty-page RAM trimming, and a 3-tier 5-channel Adaptive FPS Hydration controller that trims parked vehicles first under heavy city load while keeping live road traffic intact.
- **Native PC Controls, Live Prompts & `BTA6_QoL`:** Full Primary + Alternate key remapping (including `I/J/K/L` right-stick look) with live on-screen keycap updates, conflict-free `WASD` menu/phone gating, left-hand vehicle bindings (`E`/`H`/`T`/`Z`/`X`/`G`/`N`/`K`/`B`/`F`/`, . /`), bundled `BTA6_QoL` hot-reload config inside the Launcher's `Mods` tab, bidirectional `F10 ↔ Launcher` batch sync, **Safe Start** recovery banner, `10 MiB` automatic `launcher.log` rotation, and privacy-clean builds compiled with `--remap-path-prefix`.

---

## Key Reversible Environment Switches

All runtime optimizations are reversible without recompiling:

| Variable | Default | Purpose |
| :--- | :---: | :--- |
| `LARP_FSR_VERSION` | `auto` *(3.1 on non-RDNA4, 4.1 on RDNA4)* | Force a specific FidelityFX upscaler provider (`3.1`, `4.1`, `2.3`, or `auto`). |
| `LARP_FG_DISPLAY_CAP` | `1` *(ON)* | Scales native frame pacing by active FG multiplier so `frame_rate` caps **displayed** FPS (`0` = pre-FG cap). |
| `LARP_XESS_NATIVE_REACTIVE` | `1` *(ON)* | Forwards the title's native `R8_UNORM` reactive mask (`0xD8`) to XeSS at `0 ms` / `0 B` (`0` disables). |
| `LARP_XESS_AUTO_RESPONSIVE` | `0` *(opt-in)* | Synthetic responsive mask for XeSS (OFF by default to preserve XeSS 2.0 ML temporal denoising). |
| `LARP_LOADING_SETTLE_RT` | `1` *(ON)* | Holds the re-armable 0 B RT convergence veil through AMD `RT_HOLD` + `36` denoiser frames (`0` disables). |
| `LARP_ADAPTIVE_FPS` | `1` *(ON)* | 3-tier Adaptive FPS Hydration controller (`0` disables). |
| `LARP_PROMOTE_BINDINGS` | `1` *(ON)* | Promotes static CBVs/SRVs/tables directly into D3D12 Root Signatures (`VSH2`, `0` disables). |
| `LARP_NATIVE_F16` | `auto` *(`2` on SM 6.2+)* | Native 16-bit `half` ALU ops in compatible shaders (`0` off, `1` conservative, `2` full). |
| `LARP_POOL_TIGHT` | `auto` *(Tier 1+)* | `4 KiB` D3D12 Tight Alignment for placed textures (`0` disables). |
| `LARP_PACK_COPIES` | `auto` *(AMD `< 17 GB`)* | Packs small `<= 192 KiB` buffers into `256 KiB` heaps (`0` disables). |
| `LARP_PLACED_UNMAP_EVICT` | `1` *(ON)* | Fence-safe eviction of placed textures on pager unmap (`0` disables). |
| `LARP_FRAME_WAITABLE_TIMER` | `1` *(ON)* | Per-thread high-resolution Windows Waitable Timer (`±0.1 ms` pacing, `0` disables). |
| `LARP_CARD_TIMES` | `0` *(opt-in)* | Built-in hardware D3D12 command/queue profiler for diagnostics (`1` enables). |

---

<details>
<summary><strong>Building From Source (Developers)</strong></summary>

Requires [Git](https://git-scm.com/download/win), [Rust](https://rustup.rs/) `1.88+`, [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/), and Node.js `22+`:

```powershell
git clone https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6.git
cd Bizarelli-tunga-automoveis-BTA6

# 1. Build the BTA6 D3D12/HLE runtime
$env:RUSTFLAGS = "-C target-cpu=x86-64-v3"
cargo build --release -p larp

# 2. Build Biza's Launcher
cd launcher
npm install
npm run build
cd src-tauri
cargo build --release
```

Or launch via the portable helper script [`PLAY_BTA6.ps1`](PLAY_BTA6.ps1):
```powershell
powershell -ExecutionPolicy Bypass -File .\PLAY_BTA6.ps1 -Target "D:\Path\To\Your\LocalFiles"
```
</details>

---

## Support the Project

**BTA6** and **Biza's Launcher** are free, independent, and open-source. If this project improved performance or stability on your PC and you want to voluntarily support ongoing engineering:

- **LivePix:** https://livepix.gg/bizarelli
- **Pix Key (BR):** `58b8280d-4fef-415c-a23b-ecebdd71267a`

<p>
  <img src="docs/pix-qr.png" alt="Voluntary Pix Support QR Code" width="180" />
</p>

---

## License & Open-Source Ecosystem

Licensed under **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** — see [`LICENSE`](LICENSE), [`NOTICE.md`](NOTICE.md), and [`CHANGELOG.md`](CHANGELOG.md) for full licensing and attribution notices.

Built with the open-source graphics and systems ecosystem: **Rust**, **Tauri**, **SDL3**, **DirectX 12 Agility SDK**, **AMD FidelityFX SDK**, **Intel XeSS SDK**, **NVIDIA Streamline**, **SafetyHook**, and **Zydis**.
