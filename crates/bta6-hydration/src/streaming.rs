//! Express DirectStorage streaming worker policy (`LARP_DSTORAGE_EXPRESS_WORKER`)
//! and pressure-triggered TLS bounce / zlib buffer reclamation policy
//! (`LARP_DSTORAGE_ZLIB_RECLAIM`).

/// Minimum DirectStorage priority class (`2 = High`, `3 = Realtime`) served by
/// the express streaming lane before ordinary round-robin scheduling.
pub const EXPRESS_MIN_CLASS: usize = 2;

/// Maximum plain read size eligible for per-thread TLS bounce reuse (`4 MiB`).
pub const TLS_BOUNCE_MAX: usize = 4 << 20;

/// Default TLS bounce retained capacity under calm memory pressure (`512 KiB`).
pub const TLS_BOUNCE_TRIM_OPEN: usize = 512 << 10;

/// Tightened TLS bounce retained capacity under `Tight` VRAM/WDDM pressure (`128 KiB`).
pub const TLS_BOUNCE_TRIM_TIGHT: usize = 128 << 10;

/// Aggressive TLS bounce reclamation under `Drain` pressure (`0 B` retained).
pub const TLS_BOUNCE_TRIM_DRAIN: usize = 0;

/// Returns `true` when worker `worker_index` out of `total_workers` should run
/// in express-priority mode (worker `0` whenever `total_workers >= 2` and the
/// toggle is enabled).
#[inline]
pub const fn is_express_worker(worker_index: usize, total_workers: usize, enabled: bool) -> bool {
    enabled && total_workers >= 2 && worker_index == 0
}

/// Returns `true` for `High` (`2`) and `Realtime` (`3`) DirectStorage lanes.
#[inline]
pub const fn is_express_priority_class(class: usize) -> bool {
    class >= EXPRESS_MIN_CLASS
}

/// Returns the retained capacity ceiling (in bytes) for DirectStorage worker
/// TLS bounce buffers based on the live 4-state WDDM VRAM pressure tier
/// (`0 = Open`, `1 = OnDemand`, `2 = Tight`, `3 = Drain`).
///
/// When `reclaim_enabled` is `false` (`LARP_DSTORAGE_ZLIB_RECLAIM=0`), retains
/// the classic `512 KiB` steady cap regardless of memory pressure.
#[inline]
pub const fn tls_bounce_trim_bytes(vram_tier: u8, reclaim_enabled: bool) -> usize {
    if !reclaim_enabled {
        return TLS_BOUNCE_TRIM_OPEN;
    }
    match vram_tier {
        0 | 1 => TLS_BOUNCE_TRIM_OPEN,
        2 => TLS_BOUNCE_TRIM_TIGHT,
        _ => TLS_BOUNCE_TRIM_DRAIN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn express_worker_only_activates_on_worker_zero_with_two_or_more_workers() {
        assert!(!is_express_worker(0, 1, true));
        assert!(is_express_worker(0, 2, true));
        assert!(!is_express_worker(1, 2, true));
        assert!(!is_express_worker(0, 4, false));
        assert!(!is_express_priority_class(0));
        assert!(!is_express_priority_class(1));
        assert!(is_express_priority_class(2));
        assert!(is_express_priority_class(3));
    }

    #[test]
    fn zlib_reclaim_tightens_tls_bounce_under_tight_and_drain() {
        assert_eq!(tls_bounce_trim_bytes(0, true), TLS_BOUNCE_TRIM_OPEN);
        assert_eq!(tls_bounce_trim_bytes(1, true), TLS_BOUNCE_TRIM_OPEN);
        assert_eq!(tls_bounce_trim_bytes(2, true), TLS_BOUNCE_TRIM_TIGHT);
        assert_eq!(tls_bounce_trim_bytes(3, true), TLS_BOUNCE_TRIM_DRAIN);
        assert_eq!(tls_bounce_trim_bytes(3, false), TLS_BOUNCE_TRIM_OPEN);
    }
}
