# Changelog — BTA6 Runtime

All notable engineering optimizations and stability changes introduced in this fork (licensed under GPL-3.0-or-later).

## 2026-12-14 — Universal VRAM Sovereignty, T-GRAAL-10 Native FPS & Clean Unpause

### Shaders & Native Performance (`FG=off`)
- **Multi-Vendor NaN-Safe Hardware Float Intrinsics (`LARP_HOST_FLOAT=63`, `T-GRAAL-10`):** Enables 6 strictly NaN-safe hardware intrinsics (`FMax/FMin`, constant-factor `legacy_mul`, `med3`/`Saturate`, 1-op `legacyF32ToF16`, direct `Sin/Cos`, non-strict `FMad` outside `SV_Position/SV_Depth`) across AMD, NVIDIA, and Intel while keeping `amd_strict_fp()` intact against black patches (`0` black patches verified). Paired A/B (`FG=off`): **`39.13 FPS` native avg (`+3.53 FPS` vs. baseline)**, **`29.43` 1% low**, **`24.18` 0.1% low**, **`-498 MB` Peak RSS**, **`-648 MB` Peak Private**.

### Universal VRAM Management (6–24+ GB GPUs)
- **Universal DXGI Auto-Headroom (`LARP_AUTO_CARD_HEADROOM=1`):** Automatically reserves anti-paging VRAM headroom when `--card-budget` is omitted (`<= 8.5 GiB`: `max(15%, 768 MiB)` floor `4 GiB`; `<= 13 GiB`: `512 MiB`; `> 13 GiB`: `256 MiB`).
- **3-Tier `texheap` Block Sizing (`32 / 64 / 128 MiB`):** Selects `64 MiB` D3D12MA blocks on 8 GB GPUs (`-399 MB` peak VRAM vs. `128 MiB`, `0.0%` stutter and zero `no_room` compaction storms vs. `32 MiB`).
- **Idle Command Allocator Trimming (`LARP_ALLOCATOR_TRIM=1`):** Reclaims excess idle `ID3D12CommandAllocator`s after draw-call peaks.
- **Cold `Pool::Copies` VRAM LRU Eviction (`LARP_COPIES_LRU_EVICT=1`):** Tightens `LOOSE` mapped windows under VRAM pressure and fence-safely evicts cold unreferenced `CARDED` mirrors.

### Visual Quality & Pause/Unpause Stability
- **Clean Unpause Without White Exposure Flash (`fsr.rs`):** Preserves FSR 3.1 internal auto-exposure history (`title.reset`) on menu exit while retaining the `PAUSE_EPOCH` static BLAS rehydration bump for mirrors, glass, and shadows.
- **Series S Visual Guardrails (`dlss.rs`, `settings.rs`):** Raises `upscaler_mode = native` fallback on `series-s` from `0.667` to `0.77` (`ultra quality`), lowers default `upscaler_sharpening` to `0.1`, and documents `global_illumination_quality = ultra` light-bleed caveat on `series-s`.

## Previous Mainline

### Ray Tracing & GPU Pipeline
- **Static BLAS Rehydrate Deduplication (`BLAKE3` 64-bit recipe):** Fingerprints flags, geometry descriptors, vertex/index buffer addresses, decode sources, and 48-byte transform matrices for static BLAS rehydrates (`LARP_RT_REHYDRATE_DEDUP=0` opts out). Eliminated `5,888+` redundant static BLAS rebuilds in a 5-minute open-world workload.
- **Decoded `format-53` Index Buffer Reuse:** Reuses decoded index buffers across updatable BLAS updates instead of reallocating per frame.
- **AMD FSR 3.1 KeyValue Tuning API:** Exposes `FFX_API_CONFIGURE_DESC_TYPE_UPSCALE_KEYVALUE` with conservative clamps via opt-in env vars (`LARP_FSR_SHADING_CHANGE_SCALE`, `LARP_FSR_REACTIVE_SCALE`, `LARP_FSR_VELOCITY_FACTOR`, `LARP_FSR_ACCUMULATION_PER_FRAME`, `LARP_FSR_MIN_DISOCCLUSION`) at `0.00 ms` GPU overhead.

### Memory & 8 GB VRAM Efficiency
- **Windows SegmentHeap PE Manifest:** Reduces private commit fragmentation under long streaming sessions.
- **Lazy `SEC_RESERVE` Virtual Commit:** Defers physical commit on `>= 16 MiB` `XMemAllocatePhysicalPages` allocations until touched.
- **64 KiB Tiled Alias-Pool Packing (AMD RDNA):** Packs small tiled allocations natively on AMD RDNA GPUs.
- **2 MiB Reserved Geometry Chunks (`<= 8 GB` GPUs):** Lowers geometry heap granularity overhead on 8 GB cards.
- **2 MiB Zeroed Small-UAV Slabs:** Packs `<= 64 KiB` device-local UAV buffers into pre-zeroed 2 MiB slabs.
- **Driver Cache Working-Set Trimmer (120 s):** Periodically trims inactive AMD/NVIDIA shader cache mappings from the process working set.

### CPU Frame Pacing, Stability & Tooling
- **Lock-Free `SmallSlab` Heap Creation:** Moves `2 MiB` `CreateHeap` outside the pool mutex via single-flight condvar.
- **Bounded `4 MiB` TLS Bounce Buffer (`dstorage`):** Reuses thread-local bounce buffers with `512 KiB` trim on plain reads.
- **Streaming Burst Hardening:** Raises burst change/ended logs to `2^18` (`MET_LOOK=4096`), binds zeros for unset root CBVs/heap tables, clamps VB/IB sizes, and adds `HOLD_STUCK` 180 s pipeline deadlock guard.
- **Loading Screen Ring Deck:** Fisher-Yates shuffled crossfade ring deck eliminating black loading frames with `0 B` retained during active gameplay.
- **Clean `WM_CLOSE` Exit & `cfg(pgo_gen)` Support:** Enables deterministic Profile-Guided Optimization collection without crashing on exit.
- **Portable Hardware-Adaptive Launcher (`PLAY_BTA6.ps1`):** Auto-detects Tier 0–4 GPU VRAM, system RAM (`<= 18 GB` low-RAM guardrail), CPU threads, and monitor resolution.
