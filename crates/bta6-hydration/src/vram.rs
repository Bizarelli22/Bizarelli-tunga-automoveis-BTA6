//! 4-state Windows WDDM VRAM hysteresis, planned-PC shared-memory filter,
//! DXGI anti-paging headroom, and elastic streaming-heap reserves.

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// Streaming-heap reserve bounds (`Figures::reserve`).
pub const RESERVE_LEAST: u64 = 256 * MIB;
pub const RESERVE_ONDEMAND_LEAST: u64 = 128 * MIB;
pub const RESERVE_TIGHT: u64 = 64 * MIB;
pub const RESERVE_MOST: u64 = GIB;

/// Sovereign tile-heap & texture-block sizing for `<= 8 GB` GPUs (`LARP_BTA6_TIGHT_TILE_HEAPS`).
pub const FIXED_TILE_HEAP_DEFAULT: u64 = 4 * MIB;
pub const FIXED_TILE_HEAP_TIGHT: u64 = 2 * MIB;
pub const BIND_SCRATCH_HEAP_DEFAULT: u64 = 2 * MIB;
pub const BIND_SCRATCH_HEAP_TIGHT: u64 = MIB;
pub const GEOM_TILE_HEAP_DEFAULT: u64 = 8 * MIB;
pub const GEOM_TILE_HEAP_TIGHT: u64 = 4 * MIB;
pub const TEX_BLOCK_TIGHT_8GB: u64 = 16 * MIB;
pub const TEX_BLOCK_COMPACT: u64 = 32 * MIB;
pub const TEX_BLOCK_DEFAULT: u64 = 64 * MIB;
pub const TEX_BLOCK_STREAMING: u64 = 128 * MIB;

/// Idle unmap grace window for sparse RT/Geometry chunks (`sparse.rs`) in microseconds:
/// - `Open` / `OnDemand`: `2,000 ms` (avoids queue unmap churn during reuse)
/// - `Tight` / `Drain`: `500 ms` (`4x` faster neighborhood tile reclamation under VRAM pressure)
pub const SPARSE_IDLE_OPEN_US: u64 = 2_000_000;
pub const SPARSE_IDLE_PRESSURE_US: u64 = 500_000;

/// Opt-out toggle (`LARP_BTA6_BIND_SCRATCH_ISOLATE`, default ON) isolating immortal
/// per-list `Pool::Bind` indirect-scratch buffers (`64 KiB`) into dedicated `1 MiB`
/// `Kind::CardBindScratch` heaps so they never pin `2 MiB` biome-scoped RT BLAS heaps
/// (`Kind::CardTilesFixed`) into Swiss-cheese holes across travel.
#[inline]
pub fn bind_scratch_isolate_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_BTA6_BIND_SCRATCH_ISOLATE")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

/// Heap size for `Kind::CardBindScratch`: `1 MiB` on `<= 8 GB` cards (`16 x 64 KiB`
/// immortal indirect-scratch buffers densely packed), else `2 MiB`.
#[inline]
pub const fn bind_scratch_heap_bytes_with(tight_budget: bool) -> u64 {
    if tight_budget { BIND_SCRATCH_HEAP_TIGHT } else { BIND_SCRATCH_HEAP_DEFAULT }
}

/// Opt-out toggle (`LARP_BTA6_SPARSE_FAST_UNMAP`, default ON) tightening `sparse.rs`
/// idle tile unmap from `2,000 ms` down to `500 ms` under `Tight` / `Drain` VRAM pressure.
#[inline]
pub fn sparse_fast_unmap_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_BTA6_SPARSE_FAST_UNMAP")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

/// Effective idle unmap grace window (us) for sparse RT/Geometry tiles by WDDM pressure.
#[inline]
pub const fn sparse_idle_unmap_us(vstate: VramState, fast_enabled: bool) -> u64 {
    if fast_enabled && matches!(vstate, VramState::Tight | VramState::Drain) {
        SPARSE_IDLE_PRESSURE_US
    } else {
        SPARSE_IDLE_OPEN_US
    }
}

/// Adaptive texheap compaction cooldown (in frames) after hitting `no_room`
/// refusals, preventing per-frame `MIPS.lock()` slot scans when VRAM is saturated:
/// - `moved == 0 && refused >= max_refused`: `60` frames
/// - `moved == 0 && refused > 0`: `30` frames
/// - `moved > 0 && refused >= max_refused`: `20` frames
/// - otherwise: `0` frames
#[inline]
pub const fn compaction_backoff_frames(moved: usize, refused: u32, max_refused: u32) -> u64 {
    if refused == 0 {
        0
    } else if moved == 0 && refused >= max_refused {
        60
    } else if moved == 0 {
        30
    } else if refused >= max_refused {
        20
    } else {
        0
    }
}

/// Opt-out toggle (`LARP_BTA6_TIGHT_TILE_HEAPS`, default ON) for halved tile/texture
/// heap quanta (`Fixed 2 MiB`, `Geom 4 MiB`, `TexBlock 16 MiB`) on `<= 8 GB` cards,
/// cutting stranded Swiss-cheese free holes by ~50% with zero visual impact.
#[inline]
pub fn tight_tile_heaps_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_BTA6_TIGHT_TILE_HEAPS")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

/// Heap size for `Kind::CardTilesFixed` (RT BLAS chunks): `2 MiB` on `<= 8 GB` cards
/// when tight tile heaps are enabled, else `4 MiB`.
#[inline]
pub const fn fixed_tile_heap_bytes_with(tight_budget: bool, enabled: bool) -> u64 {
    if tight_budget && enabled { FIXED_TILE_HEAP_TIGHT } else { FIXED_TILE_HEAP_DEFAULT }
}

/// Heap size for `Kind::CardGeometryTiles` (2 MiB geometry chunks): `4 MiB` (`2x2 MiB`)
/// on `<= 8 GB` cards when tight tile heaps are enabled, else `8 MiB`.
#[inline]
pub const fn geom_tile_heap_bytes_with(tight_budget: bool, enabled: bool) -> u64 {
    if tight_budget && enabled { GEOM_TILE_HEAP_TIGHT } else { GEOM_TILE_HEAP_DEFAULT }
}

/// Streamed texture block size (`texheap.rs` D3D12MA pool block):
/// - `<= 8 GB` tight cards (`budget < 7.5 GiB` and tight mode on): `16 MiB` (cuts `heaps_mb - taken_mb` slack in half)
/// - `7.5..10 GiB` or low free headroom (`< 4 GiB`): `32 MiB`
/// - `> 12 GiB`: `128 MiB`
/// - otherwise: `64 MiB`
#[inline]
pub const fn select_tex_block_bytes(budget: u64, free_headroom: u64, tight_enabled: bool) -> u64 {
    if tight_enabled && budget > 0 && budget < (75 * GIB) / 10 {
        TEX_BLOCK_TIGHT_8GB
    } else if (budget > 0 && budget < 10 * GIB) || free_headroom < 4 * GIB {
        TEX_BLOCK_COMPACT
    } else if budget > 12 * GIB {
        TEX_BLOCK_STREAMING
    } else {
        TEX_BLOCK_DEFAULT
    }
}

/// Shared (non-local PCIe) surge above steady baseline that triggers `Drain`
/// once local VRAM is already above 82% of effective budget.
pub const SHARED_SURGE: u64 = 384 * MIB;

/// Shared-memory cool-down threshold required before exiting `Drain` back to `Tight`.
pub const SHARED_COOL: u64 = 192 * MIB;

/// Wave 26 (`LARP_BTA6_VRAM_HYSTERESIS_V2`) shared-memory cool-down threshold
/// paired with a 3D-world-anchored `SHARED_BASELINE` (preventing loading-screen
/// baseline poisoning from locking `VramState::Drain` permanently).
pub const SHARED_COOL_V2: u64 = 256 * MIB;

/// Settled 3D-world frame delay before sampling `SHARED_BASELINE` (prevents
/// latching `~99-108 MiB` during 2D loading/menu screens before DXR/FSR/XeSS-FG
/// allocate their steady non-local driver buffers).
pub const SHARED_BASELINE_WORLD_DELAY_FRAMES: u64 = 120;

/// Opt-out toggle (`LARP_BTA6_VRAM_HYSTERESIS_V2`, default ON) for 3D-world-anchored
/// `SHARED_BASELINE` and realistic 8 GB `Drain -> Tight` exit hysteresis (`<= 90%`).
#[inline]
pub fn hysteresis_v2_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_BTA6_VRAM_HYSTERESIS_V2")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

/// Decides whether `unplanned_shared` is safe to fold into `SHARED_BASELINE` (`fetch_min`):
/// - In `v2`: requires settled 3D world (`world_entered && world_frames >= 120`) AND
///   calm local VRAM (`< 92%` of budget) so neither 2D loading screens nor active
///   PCIe spillover surges poison the steady-state baseline.
/// - In legacy (`v2 == false`): preserves `frame >= 180 && shared_used > 0`.
#[inline]
pub const fn should_sample_shared_baseline(
    frame: u64,
    world_entered: bool,
    world_frames: u64,
    local_used: u64,
    budget: u64,
    shared_used: u64,
    v2_enabled: bool,
) -> bool {
    if shared_used == 0 {
        return false;
    }
    if !v2_enabled {
        return frame >= 180;
    }
    world_entered
        && world_frames >= SHARED_BASELINE_WORLD_DELAY_FRAMES
        && (budget == 0 || local_used < (budget / 100) * 92)
}

/// Cooldown (ms) after leaving `Drain` before elastic streaming growth may resume.
pub const POST_DRAIN_GROWTH_HOLD_MS: u64 = 1_500;

/// 4-state Windows DXGI WDDM VRAM pressure machine (`LOCAL` + `NON_LOCAL` segments).
///
/// Prevents binary drain-lock oscillation where WDDM demotes hot surfaces to
/// PCIe shared memory and elastic growth immediately re-consumes freed headroom
/// before demoted pages can re-promote back into local VRAM.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VramState {
    Open = 0,
    OnDemand = 1,
    Tight = 2,
    Drain = 3,
}

impl VramState {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Open,
            1 => Self::OnDemand,
            2 => Self::Tight,
            _ => Self::Drain,
        }
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::OnDemand => "OnDemand",
            Self::Tight => "Tight",
            Self::Drain => "Drain",
        }
    }
}

/// Elastic streaming-heap reserve by 4-state WDDM VRAM pressure:
/// - `Open`: `budget / 16` clamped to `[256 MiB, 1 GiB]`
/// - `OnDemand`: `budget / 24` clamped to `[128 MiB, 512 MiB]`
/// - `Tight` / `Drain`: `64 MiB` (returns idle empty heaps before PCIe paging)
#[inline]
pub fn reserve_for_state(budget: u64, state: VramState) -> u64 {
    match state {
        VramState::Open => (budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST),
        VramState::OnDemand => (budget / 24).clamp(RESERVE_ONDEMAND_LEAST, RESERVE_MOST / 2),
        VramState::Tight | VramState::Drain => RESERVE_TIGHT,
    }
}

/// Computes a safe effective VRAM budget from the OS-reported DXGI budget
/// when no explicit `--card-budget` override was provided:
/// - `< 6.4 GiB` (8 GB card where Windows/desktop apps already claimed `> 1 GB`):
///   reserves `384 MiB` instead of `640 MiB` to avoid double-penalizing into premature `level=2` blur
/// - `6.4..=8.5 GiB` (6–8 GB cards with clean desktop): reserves `max(10%, 640 MiB)` (floored at `4 GiB`)
/// - `8.5..=13 GiB` (10–12 GB cards): reserves `512 MiB`
/// - `> 13 GiB` (16–24+ GB cards): reserves `256 MiB`
#[inline]
pub fn auto_effective_budget(system: u64, headroom_enabled: bool) -> u64 {
    if !headroom_enabled || system == 0 {
        return system;
    }
    if system < 6_400 * MIB {
        let floor = system.min(4096 * MIB);
        system.saturating_sub(384 * MIB).max(floor)
    } else if system <= (85 * GIB) / 10 {
        let by_pct = (system / 100) * 90;
        let by_fixed = system.saturating_sub(640 * MIB);
        let floor = system.min(4096 * MIB);
        by_pct.min(by_fixed).max(floor)
    } else if system <= 13 * GIB {
        system.saturating_sub(512 * MIB)
    } else {
        system.saturating_sub(256 * MIB)
    }
}

/// Subtracts memory deliberately placed in system RAM by the runtime (`Place::Pc`,
/// e.g. upload heaps / upscaler scratch / ReBAR-spilled readback buffers) from
/// DXGI's `NON_LOCAL` usage so intentional host allocations never trigger a false
/// WDDM PCIe spillover `Drain`.
#[inline]
pub const fn unplanned_shared_bytes(raw_shared_used: u64, planned_pc_bytes: u64) -> u64 {
    raw_shared_used.saturating_sub(planned_pc_bytes)
}

/// Pure decision function for WDDM drain/recovery entry: triggers when local VRAM
/// crosses 94% of effective budget, or when unplanned shared (PCIe) usage surges
/// by `>= 384 MiB` above steady baseline while local VRAM is above 82% of budget.
#[inline]
pub const fn should_drain_vram(
    local_used: u64,
    budget: u64,
    shared_used: u64,
    shared_baseline: u64,
) -> bool {
    if budget == 0 {
        return false;
    }
    if local_used >= (budget / 100) * 94 {
        return true;
    }
    shared_baseline != u64::MAX
        && shared_used > shared_baseline.saturating_add(SHARED_SURGE)
        && local_used >= (budget / 100) * 82
}

/// Pure 4-state hysteresis transition for Windows WDDM VRAM pressure.
/// - Enters `Drain` immediately on local cliff (`>= 94%`) or unplanned PCIe surge.
/// - Exits `Drain -> Tight` only once local drops `<= 86%` AND shared cools below
///   `+192 MiB` (leaving genuine room for WDDM re-promotion).
/// - Holds `Tight` above `86%` local or `+192 MiB` shared; `OnDemand` at `78..86%`;
///   `Open` below `78%` with calm shared usage.
#[inline]
pub const fn next_vram_state(
    prev: VramState,
    local_used: u64,
    budget: u64,
    shared_used: u64,
    shared_baseline: u64,
) -> VramState {
    if budget == 0 {
        return VramState::Open;
    }
    if should_drain_vram(local_used, budget, shared_used, shared_baseline) {
        return VramState::Drain;
    }
    let shared_elevated =
        shared_baseline != u64::MAX && shared_used > shared_baseline.saturating_add(SHARED_COOL);
    let local_pct = ((local_used as u128 * 100) / budget as u128) as u64;
    if matches!(prev, VramState::Drain) {
        if local_pct > 86 || shared_elevated {
            return VramState::Drain;
        }
        return VramState::Tight;
    }
    if local_pct >= 86 || shared_elevated {
        VramState::Tight
    } else if local_pct >= 78 {
        VramState::OnDemand
    } else {
        VramState::Open
    }
}

/// Wave 26 (`v2_enabled = true`) dual-segment hysteresis with realistic 8 GB
/// recovery band (`Drain` entry `>= 95%` local or `+384 MiB` shared at `>= 84%` local;
/// `Drain -> Tight` exit at `<= 90%` local AND `<= +256 MiB` shared), eliminating
/// permanent `Drain` lock-in when leaving dense zones while keeping full PCIe cliff safety.
#[inline]
pub const fn next_vram_state_with(
    prev: VramState,
    local_used: u64,
    budget: u64,
    shared_used: u64,
    shared_baseline: u64,
    v2_enabled: bool,
) -> VramState {
    if !v2_enabled {
        return next_vram_state(prev, local_used, budget, shared_used, shared_baseline);
    }
    if budget == 0 {
        return VramState::Open;
    }
    let drain_local = local_used >= (budget / 100) * 95;
    let drain_shared = shared_baseline != u64::MAX
        && shared_used > shared_baseline.saturating_add(SHARED_SURGE)
        && local_used >= (budget / 100) * 84;
    if drain_local || drain_shared {
        return VramState::Drain;
    }
    let shared_elevated =
        shared_baseline != u64::MAX && shared_used > shared_baseline.saturating_add(SHARED_COOL_V2);
    let local_pct = ((local_used as u128 * 100) / budget as u128) as u64;
    if matches!(prev, VramState::Drain) {
        if local_pct > 90 || shared_elevated {
            return VramState::Drain;
        }
        return VramState::Tight;
    }
    if local_pct >= 86 || shared_elevated {
        VramState::Tight
    } else if local_pct >= 78 {
        VramState::OnDemand
    } else {
        VramState::Open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_state_hysteresis_transitions_and_planned_pc_exclusion() {
        let budget = 6_400 * MIB;
        let base = 360 * MIB;
        assert_eq!(next_vram_state(VramState::Open, 4_500 * MIB, budget, 400 * MIB, base), VramState::Open);
        assert_eq!(next_vram_state(VramState::Open, 5_120 * MIB, budget, 400 * MIB, base), VramState::OnDemand);
        assert_eq!(next_vram_state(VramState::OnDemand, 5_632 * MIB, budget, 400 * MIB, base), VramState::Tight);
        assert_eq!(next_vram_state(VramState::Tight, 6_020 * MIB, budget, 400 * MIB, base), VramState::Drain);
        assert_eq!(next_vram_state(VramState::Drain, 5_760 * MIB, budget, 400 * MIB, base), VramState::Drain);
        assert_eq!(next_vram_state(VramState::Drain, 5_376 * MIB, budget, 610 * MIB, base), VramState::Drain);
        assert_eq!(next_vram_state(VramState::Drain, 5_376 * MIB, budget, 500 * MIB, base), VramState::Tight);

        let local_healthy = 5_550 * MIB;
        let unplanned = unplanned_shared_bytes(910 * MIB, 550 * MIB);
        assert_eq!(next_vram_state(VramState::Tight, local_healthy, budget, unplanned, base), VramState::Tight);
        let spilled = unplanned_shared_bytes(1_400 * MIB, 550 * MIB);
        assert_eq!(next_vram_state(VramState::Tight, local_healthy, budget, spilled, base), VramState::Drain);
    }

    #[test]
    fn elastic_reserve_scales_down_under_pressure() {
        let budget = 6_600 * MIB;
        assert_eq!(reserve_for_state(budget, VramState::Open), budget / 16);
        assert_eq!(reserve_for_state(budget, VramState::OnDemand), budget / 24);
        assert_eq!(reserve_for_state(budget, VramState::Tight), RESERVE_TIGHT);
        assert_eq!(reserve_for_state(budget, VramState::Drain), RESERVE_TIGHT);
    }

    #[test]
    fn auto_effective_budget_respects_card_tiers() {
        assert_eq!(auto_effective_budget(7 * GIB, false), 7 * GIB);
        // Contended 8 GB desktop (`system_mb = 6172`): avoids -640 MiB double penalty
        assert_eq!(auto_effective_budget(6_172 * MIB, true), 5_788 * MIB);
        assert_eq!(auto_effective_budget(7_000 * MIB, true), 6_300 * MIB);
        assert_eq!(auto_effective_budget(12 * GIB, true), 12 * GIB - 512 * MIB);
        assert_eq!(auto_effective_budget(16 * GIB, true), 16 * GIB - 256 * MIB);
    }

    #[test]
    fn tight_tile_heaps_and_tex_blocks_halve_8gb_tail_waste() {
        assert_eq!(fixed_tile_heap_bytes_with(true, true), FIXED_TILE_HEAP_TIGHT);
        assert_eq!(fixed_tile_heap_bytes_with(true, false), FIXED_TILE_HEAP_DEFAULT);
        assert_eq!(fixed_tile_heap_bytes_with(false, true), FIXED_TILE_HEAP_DEFAULT);
        assert_eq!(geom_tile_heap_bytes_with(true, true), GEOM_TILE_HEAP_TIGHT);
        assert_eq!(geom_tile_heap_bytes_with(false, true), GEOM_TILE_HEAP_DEFAULT);
        assert_eq!(select_tex_block_bytes(6 * GIB, 4 * GIB, true), TEX_BLOCK_TIGHT_8GB);
        assert_eq!(select_tex_block_bytes(6 * GIB, 4 * GIB, false), TEX_BLOCK_COMPACT);
        assert_eq!(select_tex_block_bytes(11 * GIB, 8 * GIB, true), TEX_BLOCK_DEFAULT);
        assert_eq!(select_tex_block_bytes(14 * GIB, 10 * GIB, true), TEX_BLOCK_STREAMING);
    }

    #[test]
    fn compaction_backoff_stops_partial_move_no_room_thrashing() {
        assert_eq!(compaction_backoff_frames(4, 0, 8), 0);
        assert_eq!(compaction_backoff_frames(2, 3, 8), 0);
        assert_eq!(compaction_backoff_frames(1, 8, 8), 20);
        assert_eq!(compaction_backoff_frames(0, 2, 8), 30);
        assert_eq!(compaction_backoff_frames(0, 8, 8), 60);
    }

    #[test]
    fn hysteresis_v2_blocks_loading_screen_baseline_poisoning_and_exits_drain_cleanly() {
        let budget = 6_130 * MIB;
        // 2D loading screen at frame 180 (`99-108 MiB` shared) MUST NOT poison SHARED_BASELINE in v2!
        assert!(!should_sample_shared_baseline(180, false, 0, 2_274 * MIB, budget, 444 * MIB, true));
        assert!(!should_sample_shared_baseline(300, true, 60, 5_400 * MIB, budget, 900 * MIB, true));
        // Over-pressure frame (>= 92% local) must not distort baseline either.
        assert!(!should_sample_shared_baseline(500, true, 150, 5_780 * MIB, budget, 1_100 * MIB, true));
        // Settled 3D world (>= 120 world frames, < 92% local) samples real steady-state baseline!
        assert!(should_sample_shared_baseline(500, true, 120, 5_400 * MIB, budget, 950 * MIB, true));

        // Real 8 GB RX 6600 gameplay scenario (`budget=6130 MiB`, settled 3D `base=280 MiB`):
        let base = 280 * MIB;
        // 94.3% local (`5781 MiB`) stays `Tight` in v2 instead of premature `Drain` (entry at >= 95% = 5823 MiB).
        assert_eq!(next_vram_state_with(VramState::Tight, 5_781 * MIB, budget, 343 * MIB, base, true), VramState::Tight);
        // True cliff (>= 95% local) enters `Drain`.
        assert_eq!(next_vram_state_with(VramState::Tight, 5_850 * MIB, budget, 343 * MIB, base, true), VramState::Drain);
        // Stays `Drain` at 92% local (prevents oscillation).
        assert_eq!(next_vram_state_with(VramState::Drain, 5_650 * MIB, budget, 343 * MIB, base, true), VramState::Drain);
        // Exits `Drain -> Tight` cleanly once local cools to <= 90% (`5500 MiB`) and shared <= base + 256 MiB!
        assert_eq!(next_vram_state_with(VramState::Drain, 5_500 * MIB, budget, 343 * MIB, base, true), VramState::Tight);
        // Still holds `Drain` if real PCIe surge (> base + 256 MiB) persists.
        assert_eq!(next_vram_state_with(VramState::Drain, 5_500 * MIB, budget, 600 * MIB, base, true), VramState::Drain);
    }

    #[test]
    fn bind_scratch_isolation_and_sparse_fast_unmap_obey_pressure_tiers() {
        assert_eq!(bind_scratch_heap_bytes_with(true), BIND_SCRATCH_HEAP_TIGHT);
        assert_eq!(bind_scratch_heap_bytes_with(false), BIND_SCRATCH_HEAP_DEFAULT);
        assert_eq!(sparse_idle_unmap_us(VramState::Open, true), SPARSE_IDLE_OPEN_US);
        assert_eq!(sparse_idle_unmap_us(VramState::OnDemand, true), SPARSE_IDLE_OPEN_US);
        assert_eq!(sparse_idle_unmap_us(VramState::Tight, true), SPARSE_IDLE_PRESSURE_US);
        assert_eq!(sparse_idle_unmap_us(VramState::Drain, true), SPARSE_IDLE_PRESSURE_US);
        assert_eq!(sparse_idle_unmap_us(VramState::Drain, false), SPARSE_IDLE_OPEN_US);
    }
}
