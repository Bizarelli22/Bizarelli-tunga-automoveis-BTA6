//! Sovereign BTA6 adaptive slab policy for GPU-owned buffer copies
//! (`crates/bta6-hydration::owned_slab`, `LARP_BTA6_OWNED_SLAB_V2`).
//!
//! Previously, `ownedslab` disabled new slab creation (`allow_new_heap = false`)
//! whenever `VramState::Drain` was active, pushing every `<= 1 MiB` GPU-owned
//! copy (especially `192 KiB..1 MiB` copies outside `copyheaps`) onto individual
//! `CreateCommittedResource` kernel syscalls (`1-3 ms` each on translator threads
//! + `256 KiB` AMD alignment padding).
//!
//! Policy (`LARP_BTA6_OWNED_SLAB_V2`, default ON, opt-out `=0`):
//! - `Open` / `OnDemand`: `16 MiB` slabs, growth cap `2.0x live + 64 MiB`.
//! - `Tight`: `8 MiB` slabs, growth cap `1.5x live + 32 MiB`.
//! - `Drain`: step down to compact **`4 MiB`** slabs (4..64 copies per heap),
//!   growth cap `1.35x live + 16 MiB`, refusing new slabs only under extreme
//!   oversubscription (`local_used > target + 512 MiB`) — keeping sub-microsecond
//!   placed allocations alive without falling off the `CreateCommittedResource` cliff.

use crate::vram::VramState;

const MIB: u64 = 1 << 20;

/// Normal-headroom owned-copy slab size (`16 MiB`).
pub const OWNED_HEAP_OPEN: u64 = 16 * MIB;
/// Tight-pressure owned-copy slab size (`8 MiB`).
pub const OWNED_HEAP_TIGHT: u64 = 8 * MIB;
/// Compact Drain-pressure owned-copy slab size (`4 MiB`).
pub const OWNED_HEAP_DRAIN: u64 = 4 * MIB;

/// Extra slack above live-copy multiplier per pressure tier.
pub const OWNED_SLACK_OPEN: u64 = 64 * MIB;
pub const OWNED_SLACK_TIGHT: u64 = 32 * MIB;
pub const OWNED_SLACK_DRAIN: u64 = 16 * MIB;

/// Extreme over-target margin (`+512 MiB`) past which new slabs pause in `Drain`.
pub const OWNED_DRAIN_HARD_OVER_TARGET: u64 = 512 * MIB;
/// Over-target margin (`+256 MiB`) past which the active partial slab is dropped.
pub const OWNED_DROP_PARTIAL_OVER_TARGET: u64 = 256 * MIB;

/// Resolved slab sizing and growth-cap policy for a single placement request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedSlabPolicy {
    pub heap_bytes: u64,
    pub slack_bytes: u64,
    /// Rational live multiplier (`live * live_num / live_den + slack_bytes`).
    pub live_num: u64,
    pub live_den: u64,
    pub allow_new_heap: bool,
}

/// Opt-out toggle (`LARP_BTA6_OWNED_SLAB_V2`, default ON).
#[inline]
pub fn owned_slab_v2_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_BTA6_OWNED_SLAB_V2")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

/// Selects slab size, growth ceiling, and new-heap permission for `ownedslab`.
#[inline]
pub const fn select_owned_slab_policy(
    vstate: VramState,
    local_used: u64,
    target: u64,
    v2_enabled: bool,
) -> OwnedSlabPolicy {
    let over_target = target > 0 && local_used > target;
    let hard_over = target > 0 && local_used > target.saturating_add(OWNED_DRAIN_HARD_OVER_TARGET);
    let legacy_hard_over =
        target > 0 && local_used > target.saturating_add(OWNED_DROP_PARTIAL_OVER_TARGET);

    if !v2_enabled {
        let under_pressure = matches!(vstate, VramState::Tight | VramState::Drain) || over_target;
        return OwnedSlabPolicy {
            heap_bytes: if under_pressure { OWNED_HEAP_TIGHT } else { OWNED_HEAP_OPEN },
            slack_bytes: if under_pressure { OWNED_SLACK_TIGHT } else { OWNED_SLACK_OPEN },
            live_num: if under_pressure { 3 } else { 2 },
            live_den: if under_pressure { 2 } else { 1 },
            allow_new_heap: !matches!(vstate, VramState::Drain) && !legacy_hard_over,
        };
    }

    match vstate {
        VramState::Drain => OwnedSlabPolicy {
            heap_bytes: OWNED_HEAP_DRAIN,
            slack_bytes: OWNED_SLACK_DRAIN,
            live_num: 27, // 1.35x live
            live_den: 20,
            allow_new_heap: !hard_over,
        },
        VramState::Tight => OwnedSlabPolicy {
            heap_bytes: OWNED_HEAP_TIGHT,
            slack_bytes: OWNED_SLACK_TIGHT,
            live_num: 3, // 1.5x live
            live_den: 2,
            allow_new_heap: !hard_over,
        },
        VramState::Open | VramState::OnDemand => {
            if over_target {
                OwnedSlabPolicy {
                    heap_bytes: OWNED_HEAP_TIGHT,
                    slack_bytes: OWNED_SLACK_TIGHT,
                    live_num: 3,
                    live_den: 2,
                    allow_new_heap: !hard_over,
                }
            } else {
                OwnedSlabPolicy {
                    heap_bytes: OWNED_HEAP_OPEN,
                    slack_bytes: OWNED_SLACK_OPEN,
                    live_num: 2,
                    live_den: 1,
                    allow_new_heap: true,
                }
            }
        }
    }
}

/// Checks whether allocating one more slab of `policy.heap_bytes` stays within
/// the live-copy multiplier + slack ceiling.
#[inline]
pub const fn may_grow_owned(live: u64, kept: u64, req_aligned: u64, policy: OwnedSlabPolicy) -> bool {
    if !policy.allow_new_heap {
        return false;
    }
    let total_live = live.saturating_add(req_aligned);
    let cap = ((total_live as u128 * policy.live_num as u128) / policy.live_den as u128) as u64;
    kept.saturating_add(policy.heap_bytes) <= cap.saturating_add(policy.slack_bytes)
}

/// Decides whether the current partial `ownedslab` should be proactively dropped
/// during pressure sweeps. Avoids dropping a nearly-full active slab every 30 frames
/// unless local VRAM actually crossed `target + 256 MiB`.
#[inline]
pub const fn should_drop_partial_slab(local_used: u64, target: u64, v2_enabled: bool) -> bool {
    if !v2_enabled {
        return true;
    }
    target > 0 && local_used > target.saturating_add(OWNED_DROP_PARTIAL_OVER_TARGET)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_policy_steps_down_to_4mib_under_drain_instead_of_committed_cliff() {
        let target = 5_950 * MIB;
        let p_open = select_owned_slab_policy(VramState::Open, 5_000 * MIB, target, true);
        assert_eq!(p_open.heap_bytes, OWNED_HEAP_OPEN);
        assert!(p_open.allow_new_heap);

        let p_tight = select_owned_slab_policy(VramState::Tight, 5_800 * MIB, target, true);
        assert_eq!(p_tight.heap_bytes, OWNED_HEAP_TIGHT);
        assert!(p_tight.allow_new_heap);

        // Typical 8 GB Drain (6,100 MB vs 5,950 MB target): 4 MiB compact slabs STAY ENABLED!
        let p_drain = select_owned_slab_policy(VramState::Drain, 6_100 * MIB, target, true);
        assert_eq!(p_drain.heap_bytes, OWNED_HEAP_DRAIN);
        assert!(p_drain.allow_new_heap);
        assert!(may_grow_owned(219 * MIB, 224 * MIB, 64 << 10, p_drain));

        // Legacy mode (opt-out) disables new heaps in Drain.
        let p_legacy = select_owned_slab_policy(VramState::Drain, 6_100 * MIB, target, false);
        assert!(!p_legacy.allow_new_heap);
        assert!(!may_grow_owned(219 * MIB, 224 * MIB, 64 << 10, p_legacy));

        // Extreme oversubscription (> target + 512 MiB) pauses new heaps even in v2.
        let p_extreme = select_owned_slab_policy(VramState::Drain, 6_500 * MIB, target, true);
        assert!(!p_extreme.allow_new_heap);
    }

    #[test]
    fn drop_partial_slab_only_fires_under_severe_over_target_in_v2() {
        let target = 5_950 * MIB;
        assert!(!should_drop_partial_slab(6_100 * MIB, target, true));
        assert!(should_drop_partial_slab(6_250 * MIB, target, true));
        assert!(should_drop_partial_slab(5_000 * MIB, target, false));
    }
}
