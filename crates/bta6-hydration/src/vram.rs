//! 4-state Windows WDDM VRAM hysteresis, planned-PC shared-memory filter,
//! DXGI anti-paging headroom, and elastic streaming-heap reserves.

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// Streaming-heap reserve bounds (`Figures::reserve`).
pub const RESERVE_LEAST: u64 = 256 * MIB;
pub const RESERVE_ONDEMAND_LEAST: u64 = 128 * MIB;
pub const RESERVE_TIGHT: u64 = 64 * MIB;
pub const RESERVE_MOST: u64 = GIB;

/// Shared (non-local PCIe) surge above steady baseline that triggers `Drain`
/// once local VRAM is already above 82% of effective budget.
pub const SHARED_SURGE: u64 = 384 * MIB;

/// Shared-memory cool-down threshold required before exiting `Drain` back to `Tight`.
pub const SHARED_COOL: u64 = 192 * MIB;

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
/// - `<= 8.5 GiB` (6–8 GB cards): reserves `max(10%, 640 MiB)` (floored at `4 GiB`)
/// - `8.5..=13 GiB` (10–12 GB cards): reserves `512 MiB`
/// - `> 13 GiB` (16–24+ GB cards): reserves `256 MiB`
#[inline]
pub fn auto_effective_budget(system: u64, headroom_enabled: bool) -> u64 {
    if !headroom_enabled || system == 0 {
        return system;
    }
    if system <= (85 * GIB) / 10 {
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
        assert_eq!(auto_effective_budget(7_000 * MIB, true), 6_300 * MIB);
        assert_eq!(auto_effective_budget(12 * GIB, true), 12 * GIB - 512 * MIB);
        assert_eq!(auto_effective_budget(16 * GIB, true), 16 * GIB - 256 * MIB);
    }
}
