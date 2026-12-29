# Changelog — BTA6 Runtime & Biza's Launcher

All notable engineering optimizations and stability changes introduced in this project (licensed under GPL-3.0-or-later).

## 2026-12-29 — v2.9.0 (Waves 22–26.2): Sovereign WDDM Residency & Slab Governors (`bta6-hydration`), Immortal-Pin `CardBindScratch` Isolation (`8/8` Biomes Faster, `-237 MB` Peak VRAM), Crash-Proof 1-Click `Esc` Mouse Rigging (`bta6-ui::esc_rig`) & Biza's Launcher v2.9.0

### Sovereign VRAM, Slab & WDDM Stability Engine (`crates/bta6-hydration`, Waves 22–26.2)
- **WDDM Residency Governor & Compact 8 GB Tile/Texture Quanta (`residency.rs`, `vram.rs`, Wave 22):** Caps general `HIGH` WDDM residency pinning (`LARP_BTA6_RESIDENCY_GOVERNOR`) while preserving RT/TLAS priority, halves 8 GB heap quanta (`CardTilesFixed 4 → 2 MiB`, `CardGeometryTiles 8 → 4 MiB`, `texheap 32 → 16 MiB`, `LARP_BTA6_TIGHT_TILE_HEAPS`), and eliminates the double-penalty budget curve on contended desktops — cutting `stutter_time_pct` by **`-46.1%`**, `spikes >100 ms` by **`-60.0%`**, and `max_ms` by **`-47.4%`**.
- **Adaptive `copy_slab` & Out-of-Lock `CreateHeap` (`copy_slab.rs`, `copyheaps.rs`, Wave 23.1):** Packs small copies into `1 MiB` slabs under `Open/OnDemand` headroom and steps down seamlessly to `256 KiB` under `Tight/Drain` with `CreateHeap` + drop executed 100% outside `POOL.lock()` (`Condvar` + `CreatingGuard`) — cutting `NoRoom` by `-68.1%`, `CopyH` kernel allocations by `-29.6%`, and Peak VRAM across 7/7 biomes.
- **Adaptive Compaction Backoff (`vram.rs`, `mips.rs`, Wave 24):** `compaction_backoff_frames` backs off `20 / 30 / 60` frames on `no_room` saturation, cutting `NoRoom` by a further **`-63.8%`** with zero regressions.
- **3D-World-Anchored VRAM Hysteresis v2, Sovereign `owned_slab` & Warm Staging (`owned_slab.rs`, `vram.rs`, `ownedslab.rs`, `staging.rs`, Wave 26.1):** Prevents 2D loading-screen `SHARED_BASELINE` poisoning (`planes::world_entered() && world_frames >= 120`, `LARP_BTA6_VRAM_HYSTERESIS_V2`), steps `ownedslab` down smoothly (`16 → 8 → 4 MiB` under `Drain` instead of falling off the `CreateCommittedResource` cliff, `LARP_BTA6_OWNED_SLAB_V2`) with out-of-lock `CreateHeap`, and keeps `1` warm reusable arena in `staging.rs` — delivering **`+14.2%` avg FPS**, **`+21.3%` median FPS**, **`+27.2%` A→B→A FPS retention**, **`-75.2%` VRAM drift**, and **`-30.9%` `SlowThin` stalls**.
- **Immortal-Pin `CardBindScratch` Isolation & Fast Sparse Unmap (`heaps.rs`, `host.rs`, `sparse.rs`, Wave 26.2):** Isolates immortal per-list `Pool::Bind` indirect-scratch buffers (`64 KiB`, `42 MB` packed at `100%` density `BindS=0/42MB`) into dedicated `1 MiB` `Kind::CardBindScratch` heaps (`LARP_BTA6_BIND_SCRATCH_ISOLATE`) so they never pin biome-scoped `2 MiB` RT BLAS heaps, and tightens `sparse.rs` idle unmap (`2.0 s → 500 ms` under `Tight/Drain`, `LARP_BTA6_SPARSE_FAST_UNMAP`). Verified **`PASS_7_GATES | Alertas: NENHUM`**: **`8/8` biomes `SIGNIFICANT_FASTER` (`+3.76` to `+10.60` native FPS)**, **`7/8` lower VRAM (`-36` to `-1,174 MB`)**, **`PeakVRAM -237 MB`**, **`FreeLayerMax 337 → 259 MB`**, **`TexFreeMax 109 → 86 MB`**, **`SlowC = 0` in `8/8` biomes**.

### Crash-Proof Native 1-Click `Esc` Menu Rigging & PC QoL (`crates/bta6-ui::esc_rig`, `mouselook.rs`, `menumouse.rs`, Waves 23.4–25.5 + 26.2)
- **Sovereign Memory-Safe `Esc` Rigging (`crates/bta6-ui/src/esc_rig.rs`):** Eliminates `0xC0000005` leaf-widget crashes via triple shielding — native RTTI `FWUI_AS_CONTAINER` check before reading child arrays, thread-local 16-region cached `VirtualQuery` (`mem_readable`), and strict `.rdata` vtable validation — combined with global `fwuiFocusService` discovery (`OnEvent` + `dtor` + per-frame `ui_subsystem::Update`).
- **True 1-Click Confirmation, Top Tab Bar & Inline `< >` Steppers (`menumouse.rs`, `esc_rig.rs`):** Eliminates the `pad()` async-key release race (`MISSED_RELEASE_GRACE = 150 ms`) that previously swallowed fast single clicks, handles `WM_LBUTTONDBLCLK`, fires top tab jumps (`LB`/`RB` exact delta, `[Tab]`/`[Q]` zones, RMB step-back) and inline `< >` steppers on `WM_LBUTTONDOWN` (`0 ms` delay), supports horizontal LMB slider drag (`12/20 px`), `Shift+Wheel`/`HWheel`, `Ctrl+Wheel`, and `MMB = X`.
- **Engine QoL & `BTA6_Lab.asi` Polish:** Uncollided `F6`/`F8` (diagnostics moved to `Ctrl+Shift+F6/F8`), TrueType `F1` quick shortcut guide, discreet `ESC MOUSE` bar, opt-in background `Alt+Tab` FPS cap (`LARP_BG_CAP`), `F12` Spooner isolation, and `BTA6 LAB` branding with simultaneous `WASD` + Mouse + Gamepad navigation in `F4`.

### Biza's Launcher v2.9.0 & Calibration Guardrails (`crates/bta6-calibration`, `launcher/`)
- **VRAM-Free WebView2 Compositor (`--disable-gpu --disable-gpu-compositing`, opt-out `BTA6_LAUNCHER_GPU=1`):** Frees **`~324 MB` of dedicated GPU VRAM** on 8 GB cards for `bta6.exe`.
- **Bidirectional `visual_tuning.ini` SSoT Sync:** Shares `bta6-ui::visuals` directly with Biza's Launcher (`Upscaling -> Visual & Shadows — Bidirectional F10 Sync`) with 8 live sliders, reset, and post-play auto-reload.
- **DXGI VRAM Pre-Flight, 1-Click Save Snapshots & `Alt+Tab` Cap:** Native `IDXGIAdapter3` VRAM status on the Play screen, safe versioned save snapshots/restore under `backups/saves/`, `Alt+Tab` background cap selector (`Free / 20 / 30 FPS`), and 7 new compound-effect/particle/reflection/streaming SSoT audit guards in `bta6-calibration::audit`.

## 2026-12-28 — v2.8.0 (Waves 19–21): Sovereign `bta6-ui` & `bta6-lab`, TrueType AA `F10`/`F9`, Full Native PC Mouse (`F10` / `F4` / `Esc`), Live `Visual & Shadows` Sliders, Reactive-Masked Sharpening & `BTA6_Lab v0.15.0` + `ViceHook v0.36.0`

### Sovereign Native PC UI Engine (`crates/bta6-ui`, Wave 20)
- **Native Windows TrueType Anti-Aliased Typography (`bta6-ui::font`):** Replaces pixelated bitmap HUD text across both the **`F10` Control Center** and **`F9` Telemetry HUD** with cached GDI `GetGlyphOutlineW(GGO_GRAY8_BITMAP)` TrueType glyphs (`Segoe UI Semibold`/`Bold` + `Cascadia Mono`/`Consolas`), full accented Unicode coverage, and `0.00 ms` gameplay overhead.
- **Full Native PC Mouse + Side-Dock + Explicit Live/Restart Badges (`bta6-ui::layout`, `bta6-ui::mouse`):** Clickable tabs, non-invasive hover highlight, draggable sliders, mouse wheel scrolling, **`[⇄ Center / Right / Left]` Side-Dock** toggle so live visual adjustments stay unobstructed beside the 3D viewport, explicit **`● LIVE` / `⟳ RESTART`** indicators on every option, and 100% simultaneous keyboard + gamepad support.
- **New `Visual & Shadows` Live Tab (`bta6-ui::visuals` + `visual_tuning.ini`):** 9 real-time zero-restart draggable sliders (`Sharpness`, `Anti-Stipple Mask`, `1px Stipple Damper`, `FSR Hair/Water Softening`, `FSR RT Shadow Softening`, `Exposure EV`, `Contrast`, `Saturation`, `Shadow Lift`) + 1-click `Compare Original (Bypass)` toggle and instant persistence.
- **`Esc` Pause Menu Mouse Precision (`menumouse.rs`):** Adds `20 ms` hover-settle accuracy so clicking Pause Menu items lands reliably on the hovered row.

### Selective Edge Softening & Reactive-Masked RCAS/CAS (`bta6-hydration::temporal`, Wave 19)
- **5-Tap Dilated Reactive-Masked RCAS/CAS (`sharpen.rs`, `fsr.rs`, `xess.rs`, `dlss.rs`):** Dilates the title's native `R8_UNORM` reactive mask (`5-tap`) and applies a `0.88` 1-pixel stipple damper across FSR 3.1, XeSS 2.0, and DLSS — softening micro-dithered hair strands, RT shadows, and water reflections while keeping faces, buildings, wires, and distant horizons crisp (`0 B` VRAM extra).
- **Live `ffxConfigure` FSR 3.1.x Temporal Smoothing:** Calibrates `LARP_FSR_REACTIVE_SCALE=0.20` and `LARP_FSR_SHADING_CHANGE_SCALE=0.45` with live slider control and `shadow_soft_shadows=high`.

### Sovereign `F4` Trainer Extensions (`mods/bta6-lab`, Wave 21)
- **Upgraded `BTA6_Lab.asi` (`v0.15.0-alpha`) & `ViceHook.dll` (`v0.36.0`):** Brings 6,820 bound natives and all `v0.15.0` features (KERO Radio, Handling Tuner, Surface Grip, Police Siren, Clear Heat fix, Skip Cutscenes, Open Nearest Vault, 12 Body Presets, Training Levels, Never Hungry, Always Clean Vehicle, expanded localization) while preserving existing user `mods/BTA6_Lab/settings.ini`.
- **Direct Native PC Mouse & Live Slider Engine (`mods/bta6-lab/src/bta6_mouse.h` + `bta6_take_panel_pointer`):** Direct PE pointer bridge (`bta6_set_panel_open` + `bta6_take_panel_pointer` explicitly exported via `apps/larp/build.rs`), immune to ViceHook's `GetAsyncKeyState` game-input block — delivering non-invasive hover (`> 1.5 px`), 1-click row/toggle/submenu activation, `< >` arrow stepping, smooth continuous left-drag on `Int`/`Float` sliders, 1:1 scroll wheel, right-click & breadcrumb back, and free `WASD` movement/driving while `F4` is open.
- **1-Click Waypoint Teleport on `F4` Main Menu:** Promotes **Teleport to Waypoint** (`bookmarks::waypoint()`) and **Undo Last Teleport** (`bookmarks::undo()`) directly onto `F4`'s Main Menu with safe collision-streaming ground/water landing.

## 2026-12-28 — v2.7.0 (Waves 17–18D + Sovereign Modular Architecture): `bta6-hydration` / `bta6-calibration` / `bta6-qol`, Divergent Compute `quad_lanes` Wave64 Fix, Express Streaming, Issue #5 RAM Reclamation & `4×3×2` Auto-Calibrate

### Sovereign Modular Architecture (`ARCHITECTURE.md`)
- **`crates/bta6-hydration` (`10/10` unit tests):** Extracted BTA6's pure, zero-allocation runtime governors (`vram`, `pacing`, `adaptive`, `streaming`) into a dedicated workspace crate wired via `#[inline]` thin hooks into `larp-gpu` and `larp-hle`.
- **`crates/bta6-calibration` (`3/3` unit tests):** Shared Single Source of Truth (SSoT) consumed by both the runtime workspace and **Biza's Launcher** for `4×3×2` hardware auto-calibration (`VRAM × CPU × RAM`), validated `max_tex_upgrades_per_frame` enum bounds (`1, 2, 5, 10, 20, 40`), and Zero-Placebo / Anti-Inversion `settings.ini` auditing.
- **`mods/bta6-qol` (`BTA6_QoL.asi`):** Integrated the full clean-room Rust source code (`862` lines) of the native PC Quality-of-Life plugin directly into the repository.

### Visual Fidelity, Compute Correctness & Frame Pacing (Waves 17 & 18D)
- **Divergent Compute `quad_lanes` + Unconditional AMD Wave64 Ballot Safety (`lower.rs`):** Recovers `WaveWays` (`exits_at`, `possible_writers`), `LaneLoops` (`same_rounds`), `quad_stale`, `quad_lanes_with`, `quad_sources`, and `quad_present` with unconditional `ballot.x`/`ballot.y` (`src[0] < 32`) selection protecting Wave32 console compute shaders running on AMD RDNA2 Wave64 hosts (`25,753 / 25,985` shaders translated cleanly, `refused = 0`).
- **True `frame_rate = unlimited` + Healthy `60 FPS` Pause/Menu Cap (`bta6-hydration::pacing`, `frame.rs`, `xefg.rs`):** Full `unlimited` support across `F10`, Launcher, `settings.ini`, and XeLL (`0 µs`), while automatically holding frozen/Pause/Menu screens (`draws < 350` for `8` frames) at `60.0 FPS` (`LARP_MENU_CAP=60`) and releasing instantly on the first 3D frame.
- **Unthrottled Native FPS + XeLL Post-FG Ceiling (`LARP_FG_DISPLAY_CAP=0`, `LARP_FG_MAX_FPS=120`):** Keeps native frames unthrottled by default (higher `1% low`, lower latency, cleaner motion vectors) while enforcing a safe XeLL FG ceiling (`120 FPS`) and `30`-frame FG error cooldown (`LARP_FG_DISPLAY_CAP=1` restores strict display locking).
- **Clean Hair, Wires & Alpha Shadows (`fsr.rs`):** Restored AMD's official `velocity_factor = 1.0` and calibrated `reactiveness_scale = 0.35` on `FSR 3.1.x` (`0.00 ms` GPU / `0 B` VRAM; `FSR 4.1.x` ML untouched).

### Streaming, Memory Stability & Issue #5 Resolution (Waves 17, 18B & 18C)
- **False WDDM `Drain` Lock-In Fix (`bta6-hydration::vram`, `cardmem.rs`):** Subtracts intentional host allocations (`Place::Pc` under `UPSCALER_ROOM` / SAM-ReBAR) from DXGI `NON_LOCAL` memory before evaluating `SHARED_SURGE`, plus fixes `upscaler_on()` to account for `xefg::on()` (`512 MB` VRAM reserve) and elastic streaming-heap reserves (`256 → 128 → 64 MiB`).
- **Express DirectStorage Streaming Worker (`bta6-hydration::streaming`, `dstorage.rs`):** `LARP_DSTORAGE_EXPRESS_WORKER=1` (default ON, `0` extra threads, `0 MB` VRAM/RAM) lets worker `0` drain `Realtime`/`High` (`class >= 2`) requests ahead of low-priority texture bursts to keep high-speed road/world streaming responsive on 4–6 core CPUs.
- **Issue #5 — Pressure-Triggered Bounce/Zlib RAM Reclamation (`LARP_DSTORAGE_ZLIB_RECLAIM=1`):** Dynamically tightens per-thread DirectStorage bounce buffer retention from `512 KiB` (`Open/OnDemand`) down to `128 KiB` (`Tight`) and `0 B` (`Drain`) under WDDM memory pressure.
- **Clean-Room Pre-Warmed PSO Metadata (`pipelines-list/created-pipelines.bin`):** Bundled inside `bta6-win64.zip` (`~678 KB` compressed, hashes + render state only, zero assets) so fresh installs avoid first-corner pipeline compilation stutters while keeping `lazyPipelines = true`.

### Biza's Launcher v2.7.0
- **`4×3×2` Hardware-Mastered Auto-Calibrate & Downtown VRAM-Safe Preset:** Scales `subrenderWorkers` (`4/6/8`), `max_tex_upgrades_per_frame` (`2/5/10` — valid `larp-game` enum steps, `0` warnings), `streamBudget` (`1000/1350/2400/auto`), `keptMipsMb` (`32/64/384/1024`), and `<= 8T` CPU crowd/traffic guardrails; Downtown VRAM-Safe Medium cuts peak VRAM by `-1.4 GB` while keeping full texture/hair/wire sharpness.
- **Zero-Placebo & Anti-Inversion Audit (`bta6-calibration::audit`):** Honest VRAM impact badges (`bvh_quality: VeryHigh`, `imposter_quality: High`), automatic audit/fix of `shadow_alpha_shadow_quality = ultra → high` and `series-s bvh_quality → low`, and explicit **Restart required** badges + key list on `Apply`.

## 2026-12-28 — v2.6.0 (Waves 15–16.9): Auto Native FSR 3.1 on Non-RDNA4, Locked Post-FG Display Cap, Zero-Rainbow Re-Armable RT Veil, AMD TDR Hardening & Adaptive FPS Hydration

### Rendering Fidelity, Smart Upscaling & Locked Post-FG Frame Pacing
- **Auto-Select Native `FSR 3.1.6` on Non-RDNA4 GPUs (`fsr.rs`, `LARP_FSR_VERSION`):** Prevents FidelityFX from loading slow emulated `FSR 4.1.2` on RDNA2/RDNA3/NVIDIA/Intel cards while keeping hardware `FSR 4.1.2` on RDNA4 (`RX 90xx`) — delivering **`+6` to `+9` native FPS (`+12` to `+18` FG 2×)**, **`-174 MB` VRAM**, **`-18 ms` max frame-time spikes**, built-in RCAS (`-8 MB` scratch VRAM), and full native reactive + transparency masks (`39.5–39.7 FPS` native / `78.9 FPS` FG in Quality; `34.9–35.8 FPS` native / `69.7–71.2 FPS` FG in Ultra Quality `1472×832`).
- **Locked Post-FG Display FPS Cap (`frame.rs`, `xefg.rs`, `population.rs`, `LARP_FG_DISPLAY_CAP`):** Automatically paces native frames by the active Frame Generation multiplier when FG is generating so `frame_rate = 60` locks **displayed** FPS at `60.0 FPS` (`30.0 native × 2`) without 40 FPS VBlank quantization — keeping menus at `60 FPS`, cutting open-world GPU load/heat/VRAM (`-107 MB` VRAM), and seamlessly supporting `120`/`144 Hz` display caps.
- **Native Title Reactive Mask Forwarding for Intel XeSS & HDR-Safe RCAS/CAS (`dlss.rs`, `xess.rs`, `sharpen.rs`):** Forwards the title's own `R8_UNORM` reactive mask (`0xD8`) to XeSS at `0 ms` GPU / `0 B` VRAM (`LARP_XESS_NATIVE_REACTIVE=0` opts out), restores XeSS's native ML temporal denoiser by making synthetic masks opt-in (`LARP_XESS_AUTO_RESPONSIVE=1`), and wires HDR-safe AMD RCAS/CAS (`upscaler_sharpening = 0.1`).
- **Re-Armable Zero-VRAM RT Convergence Veil (`planes.rs`):** Raises `WORLD_DRAW_THRESHOLD` (`50 → 250`) and extends post-`LARP_RT_HOLD_FRAMES` convergence by `36` frames on both initial world entry and subsequent save/world reloads (`0 B` VRAM in gameplay), eliminating colored RTGI denoiser blotches when characters first appear.

### Crash Hardening, VRAM Stability & Vice City Driving Optimization
- **AMD Windows TDR Fix (`code.rs`, `mips.rs`):** Neutralizes the 20-byte LOD crossfade dither sequence in 4 pixel shaders causing `0x887A0006` device resets on AMD Windows without discarding geometry or alpha cutouts, and adds `COMPACT_NO_ROOM_COOLDOWN_FRAMES = 60`.
- **DirectStorage `libdeflate → zlib-rs` Fallback (`dstorage.rs`):** Eliminates `54×` silent `core_bvh4.rpf` decompression failures where `libdeflate 1.27` rejected valid RFC 1950 streams with trailing bytes.
- **4-State WDDM VRAM Hysteresis & 5-Channel Adaptive FPS Hydration (`cardmem.rs`, `population.rs`, `settings.rs`):** Adds 4-state VRAM pressure hysteresis + empty-pages RAM trimmer, native 3-tier crowd/traffic hydration shedding parked curbside vehicles first under load, facial rig & `PedSkinning` exact F16 precision, monotonic `Low → Ultra` presets with fixed `SLOD2..4` distances (`8/16/32`), Vice City Medium draw/VRAM tuning (`small_cull_threshold=0.5`, `max_tex_upgrades_per_frame=5`, `water_reflection_res=512×512`, `vrs_enabled=off`), and `BTA6_Lab` auto-outfit-guard disabled (`repair_auto=0`, `lucia_guard=0`) to preserve mission outfits.

### Biza's Launcher v2.6.0
- **F10 ↔ Launcher Deduplicated Sync & Batch Apply:** Full bidirectional sync with `settings.ini`, 4-tier `1080p / 1440p / 4K` `Auto-Calibrate PC` (`FSR 3.1` + `Ultra Quality` + `XeSS-FG 2×` on AMD), explicit **Safe Start** banner on Play screen with one-click dismiss, automatic `10 MiB` `launcher.log` rotation, and transparent local-build vs GitHub SHA-256 updater status with anti-downgrade guard.

## 2026-12-25 — v2.5.0 (Waves 9–14.3): Native FidelityFX Masks, 6-Biome PGO + Zero-Alloc Submit, Dota 2 PC Controls & Live Prompts, Clean Frame Generation & `BTA6_QoL.asi` Pack

### Native FPS Records, Visual Fidelity & CPU Submit Optimization (Waves 9–12)
- **Native Engine FidelityFX Masks (`fsr_native_masks`, opt-out `LARP_NATIVE_FSR_MASKS=0`):** Enables the title's built-in `reactive` and `transparency_and_composition` masks with FSR-only `pre_exposure` compensation (`9.6 / 1024.0`), restoring crisp native falling rain/screen effects while saving `-0.08 ms` GPU by skipping synthetic auto-reactive generation.
- **4 KiB Write-in-Place Heap Feed & Zero-Alloc Submission (`direct.rs`, `host.rs`, `barriers.rs`):** Reduces `direct.rs` span from `16 KiB → 4 KiB` (`70–98.2%` write-in-place), converts `SUBMIT_BATCH` (`host.rs`) and `COMPUTE_SCRATCH` (`barriers.rs`) to zero-alloc `thread_local!` buffers with `FastMap` (`SplitMix64`) + MRU cache, cutting `prep_ms_max` by **`-27.4%`** (`13.5 → 9.8 ms`) and `display_latency_p99` (`65.71 → 61.44 ms`).
- **6-Biome PGO (`x86-64-v3 + Fat LTO + CGU=1`) & 6-Core Guardrail:** New 6-biome PGO profile achieves all-time native (`FG=off`) records on RX 6600 8 GB (`45.93 FPS` Urban Day, `57.23 FPS` Night Storm, `51.75 FPS` Bay Water, `43.58 FPS` Dense Rain with `35.43–36.33 FPS` 1% low, `36.30 FPS` Dense Foliage, `99.97% Independent Flip`, `Errors=0`); `Auto-Calibrar PC` automatically disables blocking frame pacing on `<= 8` logical threads (`-54%` hitches on 6-core CPUs).

### Dota 2 Style PC Controls, Live Dynamic On-Screen Prompts & Vehicle Ergonomics (Waves 13–14.2)
- **Live Dynamic Stacked Keycap Prompts (`prompts.rs`, `prompts/hook.rs`, `mnk.rs`):** Full key label coverage (`WheelUp/Down`, `Num0..9`, `M4/M5`, punctuation), stacked Primary + Alternate keycaps (`ShowAltPrompt=1`, e.g., `Shift / ↵`, `J / Q`), live `RwLock + AtomicU64` prompt redraw on rebind without restart, and live `PromptStyle` switching.
- **Customizable Primary + Alternate Keys Including Right Stick (`I/J/K/L`):** Both `F10 -> Controles` and `Biza's Launcher -> Keybinds` expose Primary + Alternate slots across all actions — including `LookUp`/`LookDown`/`LookLeft`/`LookRight` (`I/K/J/L`) — with live on-screen prompt updates, category filters, 1-click presets (`BTA6 PC Padrao` / `PC Classico` / `FPS Tatico`), single-row reset (`Backspace`), conflict detection, scroll/M4/M5 navigation in `F10`, and discreet top-right Toast HUD (`Place::Toast`).
- **Vehicle Controls & Conflict-Free `WASD` Navigation:** Fixed 4-wheel car horn (`Ctrl` lean restricted to 2-wheelers via `vehicle::is_two_wheeler()`), added dedicated left-hand native vehicle bindings (`VehicleHorn = E`, `Headlights = H`, `ConvertibleRoof = T`, `VehicleMenu = Z`, `VehicleDuck = X`), `VehicleShiftConfirm = auto`, `MenuSideButtons = confirm` (`M4=A` / `M5=B`), and strict `WASD -> D-Pad` gating to Pause/Menus (`UiMode::Menu`), `F10`, and physical cellphone-in-hand (`bta6_set_phone_active` PE bridge from `PED::IS_PED_RUNNING_MOBILE_PHONE_TASK`).

### `BTA6_QoL.asi` Native ViceHook Mod, Clean Frame Generation & Biza's Launcher v2.5.0 (Waves 14.2–14.3)
- **Bundled `BTA6_QoL.asi` (`mods/BTA6_QoL/settings.ini`, ~500 ms hot-reload):** Automatic Phone Auto-Pilot when picking up the cellphone with a GPS waypoint set (hardened with active voice-call `IS_SCRIPTED_CONVERSATION_PLAYING`, combat/wanted-level, and `400 ms` hands-off `WASD` guards so it never hijacks mission calls or chases), manual Auto-Pilot (`B`, `Tap`/`Hold`/`Double-Tap`, Normal/Fast/Cautious, Wander fallback), Cruise Control (`K`), 1-tap Door Lock (`G`), 1-tap Windows (`N`), Keep Engine On Exit (`F` Tap vs Hold), Turn Signals/Hazards (`,` / `.` / `/`), Personal Vehicle Anti-Despawn, and optional Walk Toggle.
- **Clean Frame Generation, VSync Tearing Guard & F9 FG-Headline HUD (`host.rs`, `overlay/perf.rs`, `main.ts`, `runtimes.rs`):**
  - Automatically disables `DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING` whenever `VSync = On` (`!vsync_requested()` in `host.rs`), guaranteeing clean `tearing=false vsync=true sync_interval=1` presentation.
  - `Auto-Calibrar PC` now defaults `dark_edges`, `vignette`, and `aim_vignette` to `off`, eliminating the high-speed bottom-edge horizontal luminance seam under Frame Generation (`4.30 → 0.91` luma step, matching native `FG=off` `0.91`) with zero VRAM cost.
  - Verified **Intel XeSS-FG 3.0.2 Neural (DP4a)** cross-vendor on AMD Radeon (`88–102 FPS` at `5.4–5.8 GB` VRAM, `-41 MB` vs FSR FG, cleanest vehicle silhouette anti-ghosting) and updated the Runtimes package hint accordingly.
  - Updated the `F9` performance overlay so Frame Generation output FPS takes the primary headline with `native` in the sub-row when FG is active (and native headline with `frame gen · 0 fps` when FG is off).
- **Biza's Launcher v2.5.0:** Live `BTA6 Quality of Life Pack` configuration card inside the `Mods` tab, uncollapsed Right Stick (`I/J/K/L`) keybind section with live `Tela:` preview, `HoldThresholdMs` slider, and `v2.5.0` SHA-256 updater metadata.

## 2026-12-21 — v2.4.0 (Waves 7C & 8A–8E): D3D12 Root-Signature Binding Promotion (`LARP_PROMOTE_BINDINGS`), Top-4 Compute Shaders `cs_6_6`, `ViewShadow`, `PLACED_SHARDS` 64-Way & `Pool::Bind` Spare Cap

### Root-Signature Binding Promotion & Top-4 Compute Shaders (Issue #1 — Waves 8A–8C)
- **D3D12 Root-Signature Binding Promotion (`LARP_PROMOTE_BINDINGS=1`, default ON, reversible via `=0`):** Promotes static CBVs, constant-offset read-only SRVs, 1-DWORD descriptor-table views, contiguous descriptor bundles, and sampler tables directly into D3D12 Root Signatures with dual `VSH1`/`VSH2` cache codec (`shader_cache.rs`), NVIDIA `#3894` guard (`unknown_row`), and sun-tile lean fallback guard (`2f03a2df`, `9991e29f`).
- **Top-4 Promoted Compute Shaders (`cs_6_6`, `96` usable / `0` refused):** Compiled and bundled `2dc364df5d3278b8`, `34fb51b8a0312e82`, `940c2635dc1312f4`, and `f0c91b4d2578f5bf` alongside their 16 `.cbvs/.srvs/.tsrvs/.tuavs` sidecars.
- **Spec-Compliant `ViewShadow` & ABI Soundness:** Added a CPU-only descriptor shadow heap (`descriptor/host.rs`, `stage.rs`) so `CopyDescriptors` bundle assembly never reads from shader-visible heaps on AMD, NVIDIA, Intel, or VKD3D-Proton; packed `SHIFT_PACK_SHIFT` bits for `LARP_PACKED_SHIFTS` (`draw.rs`); preserved unpromoted `user_data` base ABI for replaced shaders (`pipeline.rs`).

### CPU Hot-Path, `2D → 2DArray` Adaptation & `Pool::Bind` VRAM Cap (Waves 7C, 8D & 8E)
- **64-Way `PLACED_SHARDS` & Pure-Texture Barrier Isolation (Wave 7C):** Replaced global `PLACED_TEXTURES` mutex with 64-way page-sharded locks (`(addr >> 16) & 63`) in `resource.rs` and restricted `bump_indirect_epoch()` in `barriers.rs` to buffer/indirect barriers.
- **Zero-Alloc Promoted Draw Path (`draw.rs`):** Replaced per-draw heap `Vec` keys with stack `[u32; 48]` + `FlatBundleCache`, added 256-set 2-way `StagedMemo`, `Seen::sync_now` + `ready_synced`, `CachedCbv` cross-epoch revalidation for CPU-only CBVs, `fed_srv_pad_cache`/`const_raw_srv`, and `array_view()` 1-slice `Texture2D → Texture2DArray` adaptation (`514/514` `larp-gpu` unit tests passing).
- **Tight-Budget `Pool::Bind` Spare Cap (`host.rs`):** Reduced `SPARE_MOST` from `128 MiB` to `64 MiB` (`32 MiB` on `<= 8 GB` GPUs), `CARD_CONSTANT_SPARE_MOST_TIGHT = 16 MiB`, and added `trim_idle_bind_spares()` under VRAM pressure — cutting `Pool::Bind` from `241–245 MB` down to **`130–159 MB`** (`-16` to `-30 MB` below `v2.3.0`) and `no_room` from `3,821` down to **`509`**.

### Verified 5-Biome 6-Gate Benchmark (RX 6600 8 GB, `FG=off`, Zero Manual Overrides)
- **Downtown Day (`415 peds / 679 vehs`):** **`40.11 FPS`** (`1% low 29.93 FPS`, `6,112 MB` VRAM) — first time breaking 40 FPS natively (`+1.24 FPS` vs `v2.3.0`).
- **Downtown Night Storm:** **`45.73 FPS`** (`1% low 37.74 FPS`), VRAM **`6,217 MB`** (`-28 MB` vs `v2.3.0`), **`FLIP = 0.0162` (`PERCEPTUALLY_SAFE`)**.
- **Bay Water:** **`39.55 FPS`** (`1% low 34.18 FPS` — new all-time record in both avg & 1% low), VRAM **`5,641 MB`** (`Bind 146 MB`).
- **Post-7-Hop Stress (`416 peds / 610 vehs`):** **`34.94 FPS`**, **`Bind 148 MB` (`-16 MB` vs `v2.3.0`)**, **`FLIP = 0.0349`**, `Errors=0 | DevRemoved=0 | OverTarget=0`.

### Biza's Launcher v2.4.0
- Bumped to `v2.4.0` so `check_version_change()` clears pre-`VSH2` `shaders/` + `pipelines/` caches once on upgrade from `v2.3.0` (preserving `dstorage/` and saves) for immediate `LARP_PROMOTE_BINDINGS=1` acceleration.

## 2026-12-21 — v2.3.0 (Waves 6A–6D-2): Native SM 6.2 FP16, D3D12 Tight Alignment Tier 1, WDDM Idle Residency, 3× BLAS Compaction & Lock-Free Hot Paths

### Native FPS & Shader Math (Waves 6A & 6B)
- **Native SM 6.2 16-Bit Shader Math (`LARP_NATIVE_F16=2`, auto-enabled when GPU reports `Native16BitShaderOpsSupported`):** Translates eligible 16-bit console shader math directly to native SM 6.2 `half` ALU ops validated via `dxil.dll`, delivering **`+7%` to `+14%` native FPS** (`+2.2` to `+4.8 FPS`, `FG=off`) with perceptually identical output (`NVIDIA FLIP = 0.0155` on static scenes) and lower VRAM footprint.
- **4096 Coarse Descriptor Stripes, AVX2 Shadow Diff & Radeon Full-TLAS (Wave 6A):** Cuts CPU descriptor-table lock contention with 4096 stripes + `WaitOnAddress`, accelerates shadow-heap dirty diffing with AVX2, enables full TLAS updates on Radeon, and guards upscaler TAA jitter.

### Universal VRAM & RAM Sovereignty (Waves 6C-1 & 6C-2A)
- **D3D12 Tight Alignment Tier 1 (`LARP_POOL_TIGHT`, auto via Agility SDK `1.620+`) & `32 MiB` Blocks (`< 10 GiB`):** Packs placed textures on 4 KiB alignment boundaries instead of 64 KiB, saving **`757–1,182 MB`** of alignment padding during world streaming (`92.4%` heap packing efficiency, `0 MB` in single-texture heaps) alongside paged sparse compaction.
- **WDDM Idle Committed Texture Residency Lowering (`resource/idle.rs`, auto `< 10 GiB`):** Lowers WDDM residency priority on cold committed textures under memory pressure to prevent PCIe 8-FPS paging cliffs on 8 GB GPUs.
- **3× Pressure-Adaptive Static BLAS Compaction (`rt.rs`):** Scales static BLAS compaction throughput (`16/8 MiB/64` → `48/24 MiB/160`) when card memory exceeds budget, compacting `7,424` static BLASes (`2,676 → 1,038 MB`, saving **`1,637 MB`**) and cutting Peak RSS by **`-550 MB`**.

### Streaming, Command-List & Multi-GPU Hot Paths (Waves 6D-1, 6D-2, 7A & 7B)
- **Texevent Upload Budget Refund (`#4678`), `SplitMix64` Sharding, Background Texture Workers & `draw::stand` L1 Prefetch (Wave 6D-1):** Refunds cancelled texevent upload budgets on `READ_RELEASED`, moves `larp-textures-*` workers to background priority with `catch_unwind`, hashes shards with `SplitMix64`, and prefetches 2 entries ahead in `draw::stand`.
- **Lock-Free COM Private/Name Fast-Path (`#4696` + `NAMED_COUNT`) & Release `texevents::left` No-Op (`#3592`) (Wave 6D-2):** Eliminates global `PRIVATE` and `NAMED` mutex acquisitions on COM `Release`/`GetPrivateData`/`title_name` via atomic counters + $O(\log N)$ `BTreeMap::range` cleanup, and compiles `texevents::left` out of release builds.
- **High-Speed Driving Streaming & DirectStorage Tail Protection (Wave 7A):** Adds per-address blocked-read deferral in `texevents.rs` (`LARP_TEXEVENTS_DEFER_BLOCKED=1`, `#2796`) with `ReadBy::DrainOnly` ordering and >2 s drain stall diagnostics (`LARP_TEXEVENTS_WAIT_LOG=1`, `#4608`), plus DirectStorage polled realtime barrier tail priority (`LARP_DSTORAGE_BARRIER_PRIO=1`, `#3791`).
- **Zero-Refcount Indirect Draw Pinning & Ray Reconstruction Hygiene (Wave 7B):** Moves indirect argument/count `Arc<Shadow>` spans into `State::indirect_args_pin` / `indirect_count_pin` (`IndirectPin`) to eliminate multi-core atomic refcount ping-pong on thousands of `execute_indirect` calls per frame, converts `rr::Map::slots()` to a zero-alloc iterator, and adds camera freshness gating (`LARP_RR_FRESH_FRAMES`).

### Verified 5-Biome 6-Gate Benchmark (RX 6600 8 GB, `FG=off`, Zero Manual Overrides)
- **Downtown Night Storm:** **`45.91 FPS`** (`1% low 38.06 FPS`, `0.1% 22.46 FPS`), VRAM **`6,245 MB`** (`-74 MB` vs 6A).
- **Dense Foliage Benchmark:** **`29.41 FPS`** (`1% low 26.25 FPS`, `82 peds`), `+0.98 FPS` vs 6A.
- **Bay Water:** **`39.24 FPS`** (`+5.36 FPS`, `1% low 34.11 FPS` [`+15.78 FPS`!]), VRAM **`5,606 MB`** (`-224 MB` vs 6A).
- **Coastal District / Beach Hops:** **`34.05 FPS`** / **`34.93 FPS`** (`+3.46` / `+3.57 FPS` vs 6A).
- **Post-7-Hop Stress + 12-Vehicle Sweep (`412 peds / 620 vehs`):** **`34.86 FPS`** (`+13.3%`, `1% low 31.03 FPS`), **`PeakRSS = 9,538.8 MB`**, `Errors=0 | DevRemoved=0 | OverTarget=0`.

### Biza's Launcher v2.3.0
- Bumped to `v2.3.0` so `check_version_change()` automatically clears legacy `f32` `shaders/` + `pipelines/` caches once on upgrade from `v2.2.0` (preserving `dstorage/` and saves) to take immediate advantage of native SM 6.2 FP16 shaders.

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
