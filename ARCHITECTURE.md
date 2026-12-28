# BTA6 Architecture & Modular Design (`v2.8.0`)

**BTA6** is built on a transparent **Progressive Modular Architecture**: it retains the open-source `GPL-3.0-or-later` compatibility-layer foundation (`crates/larp-*`, `shaders/replace/`, see [`NOTICE.md`](NOTICE.md) and [`LICENSE`](LICENSE)) while isolating BTA6's original runtime governors, hardware calibration SSoT, PC quality-of-life plugins, and portable desktop frontend into dedicated sovereign packages.

---

## 1. Sovereign BTA6 Packages

| Package | Path | Role & Key Subsystems |
| :--- | :--- | :--- |
| **`bta6-hydration`** | [`crates/bta6-hydration/`](crates/bta6-hydration/) | Zero-allocation, `#[inline]` runtime governors wired into `larp-gpu` and `larp-hle`:<br>• **`vram`**: 4-state Windows WDDM hysteresis (`Open / OnDemand / Tight / Drain`), planned `Place::Pc` subtraction (preventing false `Drain` lock-in on SAM/ReBAR), elastic streaming-heap reserve (`256 → 128 → 64 MiB`), and DXGI anti-paging headroom.<br>• **`pacing`**: Post-FG display cap interval scaling (`LARP_FG_DISPLAY_CAP`), automatic `60 FPS` Pause/Menu cap under `unlimited` (`LARP_MENU_CAP`, instant 3D release), and XeLL post-FG ceiling helpers (`LARP_FG_MAX_FPS`).<br>• **`adaptive`**: 3-tier 5-channel Adaptive FPS Hydration asymmetric PI controller coupled to `VramState::Drain`.<br>• **`streaming`**: Express DirectStorage streaming worker priority policy (`LARP_DSTORAGE_EXPRESS_WORKER`) and pressure-triggered bounce/zlib RAM reclamation (`LARP_DSTORAGE_ZLIB_RECLAIM`, Issue `#5`). |
| **`bta6-calibration`** | [`crates/bta6-calibration/`](crates/bta6-calibration/) | Shared Single Source of Truth (SSoT) consumed by both the runtime workspace and **Biza's Launcher**:<br>• **`hardware`**: Deterministic `4×3×2` (`VRAM × CPU Threads × System RAM`) hardware auto-calibration matrix, validated `max_tex_upgrades_per_frame` enum bounds (`1, 2, 5, 10, 20, 40`), and `<= 8T` CPU guardrails.<br>• **`audit`**: Zero-Placebo & Anti-Inversion `settings.ini` audit/sanitization rules (`4K + Series S`, `rt_local_shadows`, `shadow_alpha_shadow_quality=ultra -> high`, `bvh_quality` 8 GB floor, negative `manual_mip_bias`). |
| **`bta6-ui`** | [`crates/bta6-ui/`](crates/bta6-ui/) | Native PC UI engine powering the `F10` Control Center, `F9` Telemetry HUD, live visual/shadow sliders, and `F4` mouse bridge:<br>• **`font`**: Native Windows TrueType anti-aliased glyph rasterizer (`Segoe UI Semibold` + `Cascadia Mono` / `Consolas`) via GDI `GetGlyphOutlineW(GGO_GRAY8_BITMAP)` with full PT-BR/Unicode accent coverage and permanent in-RAM caching (`0.00 ms` gameplay cost).<br>• **`layout`**: Deterministic screen-space hit-test engine (`MenuHitMap`), clickable tab pills, hover rows, draggable slider tracks, and Side-Dock placement (`Center / Right / Left`).<br>• **`mouse`**: Lock-free atomic pointer/drag bridge for `F10` and direct FFI pointer handoff (`bta6_set_panel_open` + `bta6_take_panel_pointer`) for `F4` (`BTA6_Lab.asi`).<br>• **`visuals`**: Live zero-restart visual grading, reactive-masked sharpening falloff, 1px stipple damping, and live `ffxConfigure` FSR 3.1.x temporal smoothing sliders persisted in `visual_tuning.ini`. |
| **`bta6-lab`** | [`mods/bta6-lab/`](mods/bta6-lab/) | Sovereign clean-room `F4` trainer extensions compiled into `BTA6_Lab.asi` (on upstream Kerosene `v0.15.0-alpha` + ViceHook `v0.36.0`):<br>• **`bta6_mouse.h`**: Native PC mouse & live slider engine (non-invasive hover, 1-click activate/toggle/step, smooth continuous `Int`/`Float` slider drag, 1:1 mouse wheel via `bta6_take_panel_pointer`, right-click & breadcrumb back, 100% simultaneous keyboard/gamepad support).<br>• **Quick Waypoint Teleport**: 1-click **Teleport to Waypoint** and **Undo Last Teleport** promoted directly onto `F4`'s Main Menu.<br>• **Sovereign Data Isolation**: Dedicated `mods/BTA6_Lab/` storage preserving user settings, bookmarks, and PT-BR localization. |
| **`bta6-qol`** | [`mods/bta6-qol/`](mods/bta6-qol/) | 100% original Rust PC Quality-of-Life plugin (`BTA6_QoL.asi`): Phone Auto-Pilot (`TASK_VEHICLE_DRIVE_TO_COORD`), Manual Auto-Pilot & Wander, Highway Cruise Control, one-tap door lock / windows / indicators / keep-engine-running, walk toggle, native `bta6_set_phone_active` focus bridge, and `bta6_set_panel_open` `F4` mouse cursor bridge. |
| **Biza's Launcher** | [`launcher/`](launcher/) | Portable Tauri v2 + Rust desktop frontend (`BizasLauncher.exe`): 1-click conflict quarantine (`_bta6_quarantine_backup\`), SHA-256 verified official GPU runtime installer, `4×3×2` Auto-Calibrate PC, live bidirectional `F10 ↔ Launcher` sync with explicit `Restart required` indicators, Safe Start recovery banner, Mods editor, and independent Launcher/Engine SHA-256 updater. |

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
