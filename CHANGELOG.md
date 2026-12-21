# Changelog — BTA6 Runtime & Biza's Launcher

All notable engineering optimizations and stability changes introduced in this project (licensed under GPL-3.0-or-later).

## 2026-12-21 — v2.2.0 (Waves 5A & 5B): AMD CopyHeaps, 2 MiB Segregated RT Slabs, 32 MiB Bind Pool & São Gonçalo Neon Launcher

### VRAM Sovereignty & Native FPS (Waves 5A & 5B)
- **AMD Small-Copy Heap Packing (`copyheaps.rs`, `LARP_PACK_COPIES=1` auto on AMD `< 17 GiB`):** Packs up to four `<= 192 KiB` shadow/buffer copies into shared `256 KiB` heaps with elevated residency priority (`0x9800_0000`), eliminating AMD's `4×` committed-buffer padding (`named by no pool` reduced by `~200 MB` and `Copies` by `~86 MB` on RX 6600 8 GB). Also extends `ALIAS_SHARE_UNDER` to `17 GiB` for 12–16 GB GPUs.
- **2 MiB Tight-VRAM Ray Tracing Slabs & Full Compaction Segregation (`rt.rs`, `LARP_RT_SLAB_MB` / `LARP_RT_COMPACT_SEGREGATE=1`):** Halves shared BLAS slabs to `2 MiB` on `< 10 GiB` GPUs (packing two slabs per `4 MiB` `CardTilesFixed` heap), allocates *busiest-first* so sparse transient slabs drain cleanly to `0`, and routes title-initiated compaction copies into `COMPACTED_SLABS` (`2,304` static BLASes compacted `666 -> 252 MB` saving `414 MB`, `RayTracing` pool down to `287 MB`).
- **Bounded 32 MiB Device-Local Constant Buffer Pool (`host.rs`, `CardConstants`):** Starts per-list constant copies in `256 KiB` slabs and recycles finished slabs into a `32 MiB` shared pool on `clear()` / `Drop`, cutting idle `Pool::Bind` retention.
- **RAM & Streaming Protections (`memory_saver.rs`, `pager.rs`, `bcpack.rs`, `mips.rs`):** Auto-shortens loose shadow idle timeout (`10s/5s -> 5s/3s`) on `<= 24 GiB` RAM PCs; locks `<= 64 MiB` map/UI streaming categories (`16/8/16/1 MB`) against scaling starvation with a `min(physical/4, 1536 MiB)` floor; decodes BCPack in 256-block stack strips (`8 MiB -> 8 KiB/thread`); adds `LARP_SMART_TRIM`, `LARP_VIEW_RESIDENCY`, and opt-in `LARP_MIP_EARLY`.
- **Verified RX 6600 8 GB Benchmark (`182 s`, `FG=off`):** **`42.45 Avg FPS`** (`p50 42.35`, `WorldFPS` peak `52.2`), **`30.52 1% low`**, **`card_mb` steady at `5,837 MB` of `6,539 MB` (`702 MB` free headroom!)**, `Slope Priv = -538.7 MB/min` (`STABLE_PLATEAU`), `Errors=0 | DevRemoved=0 | OverTarget=0`.

### Biza's Launcher v2.2.0 (*São Gonçalo Neon*)
- **Windows OS Locale Auto-Detection (`Auto`):** Detects the system locale via `GetUserDefaultLocaleName` automatically on launch with full PT-BR Play-screen localization.
- **São Gonçalo Neon Visual Identity:** Fixes the `biza` palette backend preset and applies obsidian (`#070a11`) + neon emerald (`#10e88a`) + cyan (`#22d3ee`) + royal gold (`#f5c542`) styling across all controls.
- **Non-Destructive Quarantine UX & Updater Loop Fix:** `"Isolar e abrir pasta"` / `"Abrir pasta de quarentena"` lets users inspect quarantined conflicts before deciding whether to delete them; SHA-256 equality takes precedence over SemVer to eliminate repeated-update prompts (`47/47` launcher tests passing).

## 2026-12-21 — Waves 1–4C: Multi-Hour VRAM Eviction, Clean Water & Post-Pause RT, Sharp Hair/Faces & Foolproof Biza's Launcher

### Multi-Hour VRAM & Memory Sovereignty (Wave 4C)
- **Placed-Texture Eviction on Pager Unmap (`LARP_PLACED_UNMAP_EVICT=1`, default ON):** Detaches GPU ranges released by `pager::free_map`, invalidates staged views in batches (`record_changes`), and retires host D3D12 copies behind in-flight submissions. Eliminates monotonic `PLACED_TEXTURES` VRAM growth during multi-hour sessions and stale-address texture flashes (`placed_textures=12`, `placed_evicted_held=0`, `-453 MB` Peak RSS to `9.07 GB`, `-47%` worst frame time, `0.0%` stutter, `40 ms` warm preload).
- **Opt-In Ped Mip-Cap Protection (`LARP_MIP_CAP_MODE=peds`):** Detours `tex_stream_budget_fit` to keep character/ped `.ttpf` textures at full mip 0 under 8 GB VRAM pressure while pacing world texture transitions with hysteresis.

### Water, Reflections & Zero 1-Second Post-Pause Blotch (Waves 1, 2 & 4B)
- **Eliminated 1-Second Post-Pause Water/Scene Blotch (`rt.rs`):** `LARP_RT_HOLD_FRAMES` (60 frames on AMD) now re-arms only after real loading screens (`>= 256` BLAS builds/rehydrates during the gap), never after pause menu, map, phone, or Alt+Tab. Ray-traced water reflections and shadows resume on frame 1 after unpausing.
- **Format-Alias WAR/RAW Barriers (`texture.rs`):** Brackets format-alias copies into placed views with enhanced barriers (`SHADER_RESOURCE -> COPY_DEST` / `COPY_DEST -> SHADER_RESOURCE`), preventing stale AMD TCC/L2 texel reads.
- **Selective `R11G11B10_FLOAT` Water Color Alias Isolation (`poolheap.rs`, `LARP_ALIAS_OWN=26`):** Keeps format 26 (scene color sampled by water) isolated inside the alias pool while charging only its own bytes (`+12 MB` on 8 GB GPUs).
- **Full-Resolution Water Resolve (`draw/water.rs`), Auto-Reactive FSR Mask (`reactive.rs`) & Clean 92-Shader Precision Pack:** Restored 92 clean precision shader replacements (`refused=0`), `wide_tiles`, Rain Fix, NaN protection, `ddx/ddy` derivative protection, 12 bake pixel shaders, linear-clamp fallback samplers, explicit road normal gradients (`sampleGrad`), and distant night window barriers.

### Character Hair, Faces, Fog & Frame Pacing (Waves 3 & 4A)
- **Hair & Face Fidelity:** Added `LARP_TEXTURE_BIAS=auto` (`-1.371 -> -0.791` eased secondary LOD bias), sun tiled hair shadows (`hair_tile_shadows`), recording-time hair color LUT copies (`hairtables.rs`), and high-frequency micro-detail damping in `reactive.rs` preserving multi-frame TAA on 1 px hair/beard strands.
- **Per-Thread Windows High-Resolution Waitable Timer (`LARP_FRAME_WAITABLE_TIMER=1`, default ON):** Achieves `±0.1 ms` 60 FPS cap precision (`16.5–16.9 ms`) and raises native `WorldFPS min` to `32.3 FPS` with zero FPS tax; adaptive blocking-flip pacer (`LARP_FRAME_PACING=1`) included as opt-in.
- **BTA6 Lab (`F4`) Auto-Language Sync:** Automatically follows the game's language across 10 locales (`pt-BR`, `en-US`, `es-MX`, `fr-FR`, `de-DE`, `it-IT`, `pl-PL`, `ru-RU`, `tr-TR`, `zh-CN`).

### Foolproof Biza's Launcher v2.0 Hardening (`46/46` unit tests passing)
- **Smart Game-Root Auto-Resolution (`resolve_game_dir`):** Selecting an outer game folder, `game/`/`Content/`/`bin/`, or the target executable directly resolves and syncs immediately in the UI and command builder.
- **1-Click Legacy Recomp & Proxy Quarantine (`System → Quarantine conflicts`):** Safely moves leftover legacy executables, stray proxy DLLs (`d3d12.dll`, `dxgi.dll`, `winmm.dll`), and hijacking `HKCU\Environment` variables into `_bta6_quarantine_backup\` without touching base files or saves.
- **Hardware-Safe Guardrails & 1-Click `Auto-Calibrar PC`:** Disables incompatible NVIDIA DLSS controls on AMD/Intel GPUs, marks `dlss-rr`/`dlss-int8` as `not_needed` on AMD/Intel, warns about `Series X` on `< 10.5 GB` VRAM, routes driver links per GPU vendor, and configures optimal native-FPS defaults in one click.
- **`PLAY_BTA6.ps1` Hardening:** Safe `$PSScriptRoot` fallback when pasted interactively + recursive target lookup.

## 2026-12-14 — Universal VRAM Sovereignty, T-GRAAL-10 Native FPS & Clean Unpause

### Shaders & Native Performance (`FG=off`)
- **Multi-Vendor NaN-Safe Hardware Float Intrinsics (`LARP_HOST_FLOAT`, `T-GRAAL-10`):** Enables strictly NaN-safe hardware intrinsics across AMD (`23`), NVIDIA (`63`), and Intel while keeping `amd_strict_fp()` intact against black patches.

### Universal VRAM Management (6–24+ GB GPUs)
- **Universal DXGI Auto-Headroom (`LARP_AUTO_CARD_HEADROOM=1`):** Automatically reserves anti-paging VRAM headroom when `--card-budget` is omitted.
- **3-Tier `texheap` Block Sizing (`32 / 64 / 128 MiB`):** Selects `64 MiB` D3D12MA blocks on 8 GB GPUs (`-399 MB` peak VRAM vs. `128 MiB`).
- **Idle Command Allocator Trimming (`LARP_ALLOCATOR_TRIM=1`)** and **Cold `Pool::Copies` VRAM LRU Eviction (`LARP_COPIES_LRU_EVICT=1`)**.

### Visual Quality & Pause/Unpause Stability
- **Clean Unpause Without White Exposure Flash (`fsr.rs`):** Preserves FSR 3.1 internal auto-exposure history (`title.reset`) on menu exit while retaining the `PAUSE_EPOCH` static BLAS rehydration bump.
- **Series S Visual Guardrails (`dlss.rs`, `settings.rs`):** Raises `upscaler_mode = native` fallback on `series-s` to `0.77` (`ultra quality`) and lowers default `upscaler_sharpening` to `0.1`.
