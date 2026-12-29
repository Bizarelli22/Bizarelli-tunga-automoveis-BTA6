//! Sovereign BTA6 WDDM Residency Governor (`crates/bta6-hydration::residency`).
//!
//! Prevents 8 GB VRAM WDDM budget collapse (`budget_mb` shrinking from ~6.6 GB
//! down to ~5.4 GB under heavy residency pinning):
//! - Suppresses `D3D12_RESIDENCY_PRIORITY` elevation on high-churn 256 KiB
//!   `copyheaps` slabs on tight-budget (`<= 8 GB`) GPUs while preserving 4x
//!   AMD slab packing intact.
//! - Caps general `D3D12_RESIDENCY_PRIORITY_HIGH` resource tags at
//!   [`HIGH_PRIO_CAP_8GB`] (`384`) on tight-budget GPUs, reserving a dedicated
//!   headroom band (`384..=448`) exclusively for critical DXR acceleration
//!   structures so ray-tracing surfaces never get starved.
//!
//! Controlled via `LARP_BTA6_RESIDENCY_GOVERNOR` (default ON; set `0` / `off`
//! for clean A/B falsification against stock residency tagging).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Safe WDDM `HIGH` residency cap for general RTV/DSV/UAV textures on `<= 8 GB` cards.
pub const HIGH_PRIO_CAP_8GB: u64 = 384;
/// Reserved upper ceiling for critical DXR acceleration structures on `<= 8 GB` cards.
pub const HIGH_PRIO_RT_CAP_8GB: u64 = 448;

static SUPPRESSED_HIGH: AtomicU64 = AtomicU64::new(0);
static SUPPRESSED_COPYHEAP: AtomicU64 = AtomicU64::new(0);

/// Returns whether the BTA6 WDDM Residency Governor is active (`LARP_BTA6_RESIDENCY_GOVERNOR`, default ON).
#[inline]
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_BTA6_RESIDENCY_GOVERNOR")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

/// Pure policy check for whether a `copyheaps` 256 KiB slab should receive elevated WDDM priority.
#[inline]
pub const fn policy_allow_copyheap_elevated(governor_on: bool, tight_budget: bool) -> bool {
    !(governor_on && tight_budget)
}

/// Pure policy check for whether a resource should receive `D3D12_RESIDENCY_PRIORITY_HIGH`.
#[inline]
pub const fn policy_allow_high_priority(
    governor_on: bool,
    tight_budget: bool,
    current_high: u64,
    is_rt_critical: bool,
) -> bool {
    if !governor_on || !tight_budget {
        return true;
    }
    let cap = if is_rt_critical {
        HIGH_PRIO_RT_CAP_8GB
    } else {
        HIGH_PRIO_CAP_8GB
    };
    current_high < cap
}

/// Live gate for `copyheaps` elevated priority, tracking suppressed calls atomically.
#[inline]
pub fn allow_copyheap_elevated(tight_budget: bool) -> bool {
    let ok = policy_allow_copyheap_elevated(enabled(), tight_budget);
    if !ok {
        SUPPRESSED_COPYHEAP.fetch_add(1, Relaxed);
    }
    ok
}

/// Live gate for `D3D12_RESIDENCY_PRIORITY_HIGH`, tracking suppressed calls atomically.
#[inline]
pub fn allow_high_priority(tight_budget: bool, current_high: u64, is_rt_critical: bool) -> bool {
    let ok = policy_allow_high_priority(enabled(), tight_budget, current_high, is_rt_critical);
    if !ok {
        SUPPRESSED_HIGH.fetch_add(1, Relaxed);
    }
    ok
}

/// Diagnostic snapshot `(suppressed_high, suppressed_copyheap)` for the 30 s summary line.
#[inline]
pub fn suppressed_counts() -> (u64, u64) {
    (SUPPRESSED_HIGH.load(Relaxed), SUPPRESSED_COPYHEAP.load(Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn residency_governor_preserves_high_vram_cards() {
        assert!(policy_allow_copyheap_elevated(true, false));
        assert!(policy_allow_high_priority(true, false, 2000, false));
        assert!(policy_allow_copyheap_elevated(false, true));
        assert!(policy_allow_high_priority(false, true, 2000, false));
    }

    #[test]
    fn residency_governor_caps_8gb_high_prio_and_reserves_rt_band() {
        assert!(!policy_allow_copyheap_elevated(true, true));
        assert!(policy_allow_high_priority(true, true, 0, false));
        assert!(policy_allow_high_priority(true, true, HIGH_PRIO_CAP_8GB - 1, false));
        assert!(!policy_allow_high_priority(true, true, HIGH_PRIO_CAP_8GB, false));
        // RT acceleration structures keep a dedicated headroom band above general RTVs
        assert!(policy_allow_high_priority(true, true, HIGH_PRIO_CAP_8GB, true));
        assert!(policy_allow_high_priority(true, true, HIGH_PRIO_RT_CAP_8GB - 1, true));
        assert!(!policy_allow_high_priority(true, true, HIGH_PRIO_RT_CAP_8GB, true));
    }
}
