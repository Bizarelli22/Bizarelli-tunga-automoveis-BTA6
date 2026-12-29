# BTA6 Architecture & Modular Design (`v2.9.0`)

**BTA6** is built on a transparent **Progressive Modular Architecture**: it retains the open-source `GPL-3.0-or-later` compatibility-layer foundation (`crates/larp-*`, `shaders/replace/`, see [`NOTICE.md`](NOTICE.md) and [`LICENSE`](LICENSE)) while isolating BTA6's original runtime governors, hardware calibration SSoT, PC quality-of-life plugins, and portable desktop frontend into dedicated sovereign packages.

---

## 1. Sovereign BTA6 Packages

| Package | Path | Role & Key Subsystems |
| :--- | :--- | :--- |
| **`bta6-hydration`** | [`crates/bta6-hydration/`](crates/bta6-hydration/) | Zero-allocation, `#[inline]` runtime governors wired into `larp-gpu` and `larp-hle`:<br>• **`vram`**: 4-state Windows WDDM hysteresis v2 (`Open / OnDemand / Tight / Drain`) with 3D-world-anchored `SHARED_BASELINE`, planned `Place::Pc` subtraction, compact 8 GB heap quanta (`Fixed 2 MiB`, `Geom 4 MiB`, `TexBlock 16 MiB`), `CardBindScratch` immortal-pin isolation (`1 MiB`), pressure-aware `sparse.rs` unmap (`500 ms`), and adaptive compaction backoff.<br>• **`residency`**, **`copy_slab`**, **`owned_slab`**, **`diagnostics`**: WDDM `HIGH` residency governor (`LARP_BTA6_RESIDENCY_GOVERNOR`), adaptive `1 MiB`/`256 KiB` copy slabs, `16→8→4 MiB` owned-copy slabs with out-of-lock `CreateHeap`, and structured `free_heaps`/`SlowThin` telemetry.<br>• **`pacing`**, **`adaptive`**, **`streaming`**, **`temporal`**: Post-FG/menu/background (`Alt+Tab`) pacing, 3-tier 5-channel Adaptive FPS Hydration, Express DirectStorage streaming + TLS bounce reclamation (Issue `#5`), and 5-tap dilated Reactive-Masked RCAS/CAS. |
| **`bta6-calibration`** | [`crates/bta6-calibration/`](crates/bta6-calibration/) | Shared Single Source of Truth (SSoT) consumed by both the runtime workspace and **Biza's Launcher**:<br>• **`hardware`**: Deterministic `4×3×2` (`VRAM × CPU Threads × System RAM`) hardware auto-calibration matrix, validated `max_tex_upgrades_per_frame` enum bounds (`1, 2, 5, 10, 20, 40`), and `<= 8T` CPU guardrails.<br>• **`audit`**: Zero-Placebo, Anti-Inversion & compound-effect `settings.ini` audit/sanitization rules (particle/rain stack, 5-way reflection stack, `hair_gpu_memory_budget`, `max_tex_upgrades_per_frame` thrashing, `reflex+anti_lag` conflict, `volumetrics_raymarch_resolution_unclamped`, `4K + Series S`, `shadow_alpha_shadow_quality`, `bvh_quality`). |
| **`bta6-ui`** | [`crates/bta6-ui/`](crates/bta6-ui/) | Native PC UI engine powering the `F10` Control Center, `F9` Telemetry HUD, `F1` shortcut guide, `Esc` mouse rigging, live visual sliders, and `F4` mouse bridge:<br>• **`font`**, **`layout`**, **`mouse`**: Native Windows TrueType anti-aliased glyph rasterizer (`Segoe UI Semibold` + `Cascadia Mono`), `MenuHitMap`, Side-Dock (`Center / Right / Left`), and lock-free FFI pointer handoff (`bta6_set_panel_open` + `bta6_take_panel_pointer`).<br>• **`visuals`**: SSoT `visual_tuning.ini` live grading, reactive-masked sharpening, and `ffxConfigure` FSR 3.1.x temporal smoothing shared directly with Biza's Launcher.<br>• **`esc_rig`**: Memory-safe 16-region cached `VirtualQuery` probe (`mem_readable`), `.rdata` vtable guard, top tab bar geometry resolver, inline `< >` stepper zones, and lock-free `Esc` hover action bridge (`0.00 ms` overhead). |
| **`bta6-lab`** | [`mods/bta6-lab/`](mods/bta6-lab/) | Sovereign clean-room `F4` trainer extensions compiled into `BTA6_Lab.asi` (on upstream Kerosene `v0.15.0-alpha` + ViceHook `v0.36.0`):<br>• **`bta6_mouse.h`**: Native PC mouse & live slider engine (`BTA6 LAB` branding, non-invasive hover, 1-click activate/toggle/step, smooth continuous `Int`/`Float` slider drag, 1:1 mouse wheel via `bta6_take_panel_pointer`, right-click & breadcrumb back, 100% simultaneous `WASD` + Mouse + Gamepad support).<br>• **Quick Waypoint Teleport**: 1-click **Teleport to Waypoint** and **Undo Last Teleport** promoted directly onto `F4`'s Main Menu.<br>• **Sovereign Data Isolation**: Dedicated `mods/BTA6_Lab/` storage preserving user settings, bookmarks, and PT-BR localization. |
| **`bta6-qol`** | [`mods/bta6-qol/`](mods/bta6-qol/) | 100% original Rust PC Quality-of-Life plugin (`BTA6_QoL.asi`): Phone Auto-Pilot (`TASK_VEHICLE_DRIVE_TO_COORD`), Manual Auto-Pilot & Wander, Highway Cruise Control, one-tap door lock / windows / indicators / keep-engine-running, walk toggle, native `bta6_set_phone_active` focus bridge, and `bta6_set_panel_open` `F4` mouse cursor bridge. |
| **Biza's Launcher** | [`launcher/`](launcher/) | Portable Tauri v2 + Rust desktop frontend (`BizasLauncher.exe`): VRAM-free WebView2 compositor (`-324 MB` VRAM), native DXGI VRAM Pre-Flight (`IDXGIAdapter3`), 1-click versioned Save Snapshots/Restore, `Alt+Tab` background FPS cap selector, bidirectional `visual_tuning.ini` sync, 1-click conflict quarantine, SHA-256 GPU runtime installer, `4×3×2` Auto-Calibrate PC, Safe Start recovery banner, Mods editor, and independent SHA-256 updater. |

---

## 2. Core D3D12 / HLE Runtime Engineering (`crates/larp-*` + `apps/larp`)

Original BTA6 engineering integrated through thin hooks and focused runtime improvements on top of the audited `GPL-3.0-or-later` foundation:

- **Shader Translation & Compute Correctness (`crates/larp-shader`):**
  - Divergent compute `quad_lanes` recovery, single-exit loop analysis (`WaveWays` / `LaneLoops`), and unconditional `ballot.x`/`ballot.y` selection (`src[0] < 32`) protecting Wave32 console shaders running on AMD RDNA2 Wave64 hosts.
  - Native SM 6.2 16-bit math (`LARP_NATIVE_F16`) with exact F16 precision preserved for character facial rigs and `PedSkinning`.
  - Targeted neutralization of the 4 LOD-crossfade dither pixel shaders causing AMD Windows TDR (`0x887A0006`) without discarding visible geometry.
- **D3D12 Memory, Ray Tracing & Frame Pipeline (`crates/larp-gpu`):**
  - Root-Signature Binding Promotion (`LARP_PROMOTE_BINDINGS=1`) with dual `VSH1`/`VSH2` shader cache codec, `ViewShadow`, `FlatBundleCache`, and `StagedMemo` (Issue `#1`).
  - Zero-alloc `thread_local!` submission batches, `4 KiB` heapfeed stripes (`98%` write-in-place), D3D12 Tight Alignment Tier 1, `2 MiB` RT slabs on `<= 8 GB` GPUs, `3×` pressure-adaptive static BLAS compaction, placed-texture unmap eviction, and empty-page RAM trimming.
  - Auto-native `FSR 3.1.6` dispatch on non-RDNA4 GPUs (preserving hardware `FSR 4.1.2` on RDNA4) with official `velocity_factor = 1.0`, `reactiveness_scale = 0.35`, native title `R8_UNORM` reactive mask forwarding to Intel XeSS 2.0, HDR-safe AMD RCAS/CAS sharpening, and a re-armable `0 B` RT convergence loading veil.
- **DirectStorage & Native PC Controls (`crates/larp-hle`, `crates/larp-game`):**
  - Express high-priority streaming worker (`LARP_DSTORAGE_EXPRESS_WORKER=1`), `libdeflate -> zlib-rs` fallback for trailing-padding streams, and pressure-triggered TLS bounce reclamation (`LARP_DSTORAGE_ZLIB_RECLAIM=1`).
  - Unified `InputFocusArbiter`, Dota 2-style Primary + Alternate key remapping with live dynamic keycap prompts (`I/J/K/L` right-stick look), conflict-free `WASD` Pause/Phone gating, and left-hand vehicle bindings.

---

## 3. Public Engineering Roadmap (GitHub Issues)

| Issue | Status | Notes |
| :---: | :---: | :--- |
| **`#1`** | **Closed (`v2.4.0`)** | Root-Signature Binding Promotion (`LARP_PROMOTE_BINDINGS=1`) + `VSH1`/`VSH2` cache codec. |
| **`#5`** | **Implemented (`v2.7.0`)** | Pressure-triggered DirectStorage bounce/zlib RAM reclamation (`LARP_DSTORAGE_ZLIB_RECLAIM=1`, governed by `bta6-hydration::streaming`). |
| **`#2`** | Open | Narrow single-resource buffer barriers instead of `D3D12_GLOBAL_BARRIER` (`crates/larp-gpu/src/barriers.rs`). |
| **`#3`** | Open | Evaluate D3D12 `GPU_UPLOAD` heaps on ReBAR/SAM GPUs for hot `Pool::Copies`. |
| **`#4`** | Open | Replace fixed `LARP_RT_HOLD_FRAMES=60` with deterministic post-load BLAS/TLAS fence. |
| **`#6`** | Open | Stage-level promoted replay cache (`PromotedStageCache`) & reduced unaligned CBV scratch copies. |

---

## 4. Clean-Room & Privacy Build Standards

- Release binaries (`bta6.exe` and `BizasLauncher.exe`) are compiled with `--remap-path-prefix` and verified for zero local filesystem path leaks before packaging.
- Pre-warmed PSO discovery metadata (`pipelines-list/created-pipelines.bin`) contains only shader hashes and D3D12 render-state descriptors (zero game assets or shader bytecode) and is distributed inside the release archive so new installations avoid first-corner pipeline compilation stutters while keeping `lazyPipelines = true`.
