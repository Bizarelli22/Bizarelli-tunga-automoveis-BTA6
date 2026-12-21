# Changelog — BTA6 Runtime & Biza's Launcher

All notable engineering optimizations and stability changes introduced in this project (licensed under GPL-3.0-or-later).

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
