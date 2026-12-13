# Changelog — BTA6 Runtime

All notable engineering optimizations and stability changes introduced in this fork (licensed under GPL-3.0-or-later).

## Unreleased / Mainline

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
