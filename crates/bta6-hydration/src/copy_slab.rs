//! Sovereign adaptive slab policy for small device-local buffer copies
//! (`crates/bta6-hydration::copy_slab`, `LARP_BTA6_COPY_SLAB_ADAPTIVE`).
//!
//! On AMD RDNA/RDNA2/RDNA3 drivers, every committed 64 KiB buffer pads to a
//! 256 KiB kernel allocation. Packing `<= 192 KiB` copies into shared zeroed
//! `D3D12_HEAP_TYPE_DEFAULT` heaps prevents that 4x padding waste, but fixed
//! 256 KiB heaps hold only 4 copies each — triggering 1,700–4,600 kernel
//! `CreateHeap` syscalls per session.
//!
//! Policy:
//! - Under `Open` / `OnDemand` VRAM headroom and while `kept <= 1.5 * live + 16 MiB`,
//!   use `1 MiB` slabs (16 copies of 64 KiB = **4x fewer `CreateHeap` syscalls**).
//! - Under `Tight` / `Drain` pressure, opt-out (`=0`), or whenever `kept` reaches
//!   the slack bound, step down seamlessly to `256 KiB` slabs (4 copies) —
//!   preserving exact D3D12 zero-init semantics and **never** falling back to
//!   4x-wasting committed buffers.

use crate::vram::VramState;

/// Base AMD committed-buffer padding floor (4 slots of 64 KiB).
pub const BASE_SLAB_BYTES: u64 = 256 << 10;
/// Adaptive low-churn slab size under healthy VRAM headroom (16 slots of 64 KiB).
pub const ADAPTIVE_SLAB_BYTES: u64 = 1 << 20;
/// D3D12 placed-buffer alignment (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`).
pub const STEP_BYTES: u64 = 64 << 10;
/// Largest copy packed into shared heaps (`192 KiB`, unchanged from base packing).
pub const MAX_PACKED_BYTES: u64 = BASE_SLAB_BYTES - STEP_BYTES;
/// Additional slack above `1.5 * live` allowed before stepping down from `1 MiB` to `256 KiB`.
pub const ADAPTIVE_SLACK_BYTES: u64 = 16 << 20;

const _: () = assert!(MAX_PACKED_BYTES.is_multiple_of(STEP_BYTES));
const _: () = assert!(ADAPTIVE_SLAB_BYTES.is_multiple_of(STEP_BYTES));
const _: () = assert!(ADAPTIVE_SLAB_BYTES >= BASE_SLAB_BYTES);

/// Opt-out toggle (`LARP_BTA6_COPY_SLAB_ADAPTIVE`, default ON).
#[inline]
pub fn adaptive_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_BTA6_COPY_SLAB_ADAPTIVE")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
    })
}

/// Whether `size` bytes is eligible for shared-heap copy packing.
#[inline]
pub const fn is_packable(size: u64) -> bool {
    size <= MAX_PACKED_BYTES
}

/// Rounds a packable copy size up to the 64 KiB D3D12 placement step; returns
/// `None` if `size > MAX_PACKED_BYTES` (preventing overflow near `u64::MAX`).
#[inline]
pub const fn aligned_copy_bytes(size: u64) -> Option<u64> {
    if size > MAX_PACKED_BYTES {
        return None;
    }
    let nonzero = if size == 0 { 1 } else { size };
    Some(nonzero.next_multiple_of(STEP_BYTES))
}

/// Pure deterministic slab-size selector:
/// returns `ADAPTIVE_SLAB_BYTES` (`1 MiB`) when enabled, VRAM is not under
/// `Tight`/`Drain` pressure, and `kept + 1 MiB <= 1.5 * (live + req) + 16 MiB`;
/// otherwise returns `BASE_SLAB_BYTES` (`256 KiB`).
#[inline]
pub const fn select_slab_bytes(
    vram_state: VramState,
    live_bytes: u64,
    kept_bytes: u64,
    request_bytes: u64,
    adaptive_on: bool,
) -> u64 {
    if !adaptive_on {
        return BASE_SLAB_BYTES;
    }
    let under_pressure = matches!(vram_state, VramState::Tight | VramState::Drain);
    if under_pressure {
        return BASE_SLAB_BYTES;
    }
    let next_live = live_bytes.saturating_add(request_bytes);
    let cap = next_live
        .saturating_add(next_live / 2)
        .saturating_add(ADAPTIVE_SLACK_BYTES);
    if kept_bytes.saturating_add(ADAPTIVE_SLAB_BYTES) <= cap {
        ADAPTIVE_SLAB_BYTES
    } else {
        BASE_SLAB_BYTES
    }
}

/// Monotonic single-use bump cutter inside one zeroed copy heap of `capacity` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlabCutter {
    used: u64,
    capacity: u64,
}

impl SlabCutter {
    #[inline]
    pub const fn new(capacity: u64) -> Self {
        Self { used: 0, capacity }
    }

    #[inline]
    pub const fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Cuts `size` bytes on 64 KiB alignment from the current heap; returns
    /// `(offset, aligned_bytes)` or `None` when a new heap is required.
    #[inline]
    pub fn cut(&mut self, size: u64) -> Option<(u64, u64)> {
        let aligned = aligned_copy_bytes(size)?;
        let at = self.used;
        let end = at.checked_add(aligned)?;
        if end > self.capacity {
            return None;
        }
        self.used = end;
        Some((at, aligned))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K64: u64 = 64 << 10;
    const MIB: u64 = 1 << 20;

    #[test]
    fn adaptive_slab_selects_1mib_when_open_and_within_slack() {
        assert_eq!(
            select_slab_bytes(VramState::Open, 0, 0, K64, true),
            ADAPTIVE_SLAB_BYTES
        );
        assert_eq!(
            select_slab_bytes(VramState::OnDemand, 64 * MIB, 80 * MIB, K64, true),
            ADAPTIVE_SLAB_BYTES
        );
    }

    #[test]
    fn adaptive_slab_steps_down_to_256k_under_pressure_or_slack_cap_or_opt_out() {
        assert_eq!(
            select_slab_bytes(VramState::Tight, 64 * MIB, 64 * MIB, K64, true),
            BASE_SLAB_BYTES
        );
        assert_eq!(
            select_slab_bytes(VramState::Drain, 64 * MIB, 64 * MIB, K64, true),
            BASE_SLAB_BYTES
        );
        assert_eq!(
            select_slab_bytes(VramState::Open, 64 * MIB, 64 * MIB, K64, false),
            BASE_SLAB_BYTES
        );
        // live=10 MiB -> cap = 15 + 16 = 31 MiB; kept=31 MiB + 1 MiB > 31 MiB -> 256 KiB.
        assert_eq!(
            select_slab_bytes(VramState::Open, 10 * MIB, 31 * MIB, K64, true),
            BASE_SLAB_BYTES
        );
    }

    #[test]
    fn cutter_packs_16_copies_into_1mib_and_4_into_256k() {
        let mut c1 = SlabCutter::new(ADAPTIVE_SLAB_BYTES);
        for i in 0..16 {
            assert_eq!(c1.cut(K64), Some((i * K64, K64)));
        }
        assert_eq!(c1.cut(K64), None);

        let mut c2 = SlabCutter::new(BASE_SLAB_BYTES);
        for i in 0..4 {
            assert_eq!(c2.cut(K64), Some((i * K64, K64)));
        }
        assert_eq!(c2.cut(K64), None);
    }

    #[test]
    fn refuses_oversized_and_overflow_sizes_cleanly() {
        assert!(is_packable(0));
        assert!(is_packable(MAX_PACKED_BYTES));
        assert!(!is_packable(MAX_PACKED_BYTES + 1));
        assert!(!is_packable(u64::MAX));
        let mut c = SlabCutter::new(ADAPTIVE_SLAB_BYTES);
        assert_eq!(c.cut(u64::MAX), None);
        assert_eq!(c.cut(BASE_SLAB_BYTES), None);
        assert_eq!(c.cut(1), Some((0, K64)));
    }
}
