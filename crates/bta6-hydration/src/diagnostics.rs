//! Sovereign BTA6 runtime telemetry & causal diagnostics (`crates/bta6-hydration::diagnostics`).
//!
//! Zero-overhead formatting and classification helpers invoked only on the
//! periodic 30 s memory summary or when a translator chunk crosses the hitch
//! threshold (`>= 15 ms`). Keeps allocator attribution, heap-fragmentation
//! breakdown, and tail-latency classification inside BTA6's own crate so the
//! GPU layer stays connected via thin `#[inline]` hooks.

/// Slow translator chunk threshold in microseconds (`15 ms`).
pub const SLOW_THIN_CHUNK_US: u64 = 15_000;

/// Snapshot of `Pool::Copies` sub-allocators and WDDM high-priority residency count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopiesBreakdown {
    pub owned_live_mb: u64,
    pub owned_kept_mb: u64,
    pub small_live_mb: u64,
    pub small_kept_mb: u64,
    pub copyheap_count: u64,
    pub copyheap_slab_bytes: u64,
    pub copyheap_created_bytes: u64,
    pub copyheap_placed: u64,
    pub high_prio_count: u64,
    pub gov_skip_high: u64,
    pub gov_skip_copyheap: u64,
}

impl CopiesBreakdown {
    /// Total MB created across `copyheaps` (exact cumulative bytes when provided,
    /// falling back to `copyheap_count * copyheap_slab_bytes`).
    #[inline]
    pub const fn copyheap_created_mb(&self) -> u64 {
        let bytes = if self.copyheap_created_bytes > 0 {
            self.copyheap_created_bytes
        } else {
            self.copyheap_count.saturating_mul(self.copyheap_slab_bytes)
        };
        bytes >> 20
    }

    /// Formats the compact `copies_src=...` field for the 30 s summary line.
    pub fn format_summary(&self) -> String {
        format!(
            "owned={}/{}MB small={}/{}MB copyh={}h({}MB,p={}) high_prio={} gov_skip=hi:{}/ch:{}",
            self.owned_live_mb,
            self.owned_kept_mb,
            self.small_live_mb,
            self.small_kept_mb,
            self.copyheap_count,
            self.copyheap_created_mb(),
            self.copyheap_placed,
            self.high_prio_count,
            self.gov_skip_high,
            self.gov_skip_copyheap,
        )
    }
}

/// Formats non-empty card-side layer heap buckets `(label, live_heaps, total_mb, free_mb)`
/// and appends the dominant fragmented bucket when any bucket holds `>= 64 MB` free.
pub fn format_free_heaps(buckets: &[(&str, usize, u64, u64)]) -> String {
    let mut parts = Vec::with_capacity(buckets.len() + 1);
    let mut worst: Option<(&str, u64)> = None;
    for &(label, count, total_mb, free_mb) in buckets {
        if count == 0 {
            continue;
        }
        parts.push(format!("{label}={free_mb}/{total_mb}MB({count}h)"));
        if free_mb >= 64 && worst.is_none_or(|(_, best)| free_mb > best) {
            worst = Some((label, free_mb));
        }
    }
    if let Some((label, free_mb)) = worst {
        parts.push(format!("top={label}({free_mb}MB)"));
    }
    parts.join(" ")
}

/// Returns `true` when a single command-list translation chunk exceeded the hitch gate.
#[inline]
pub const fn is_slow_thin_chunk(chunk_us: u64) -> bool {
    chunk_us >= SLOW_THIN_CHUNK_US
}

/// Classifies a slow `thin` translator chunk (`>= 15 ms`) by call count and WDDM state
/// so logs separate synchronous PSO/resource stalls from heavy draw batches or Drain stalls.
#[inline]
pub fn classify_slow_thin_chunk(calls: u64, vram_state: &str) -> &'static str {
    if calls <= 128 {
        if vram_state.eq_ignore_ascii_case("Drain") {
            "low_call_drain_stall"
        } else {
            "low_call_sync_stall"
        }
    } else if vram_state.eq_ignore_ascii_case("Drain") {
        "batch_under_drain"
    } else {
        "heavy_batch_tail"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_breakdown_formats_compact_summary() {
        let b = CopiesBreakdown {
            owned_live_mb: 120,
            owned_kept_mb: 148,
            small_live_mb: 18,
            small_kept_mb: 24,
            copyheap_count: 1024,
            copyheap_slab_bytes: 256 << 10,
            copyheap_created_bytes: 0,
            copyheap_placed: 3900,
            high_prio_count: 969,
            gov_skip_high: 42,
            gov_skip_copyheap: 1024,
        };
        assert_eq!(b.copyheap_created_mb(), 256);
        assert_eq!(
            b.format_summary(),
            "owned=120/148MB small=18/24MB copyh=1024h(256MB,p=3900) high_prio=969 gov_skip=hi:42/ch:1024"
        );
    }

    #[test]
    fn free_heaps_highlights_dominant_fragmented_bucket() {
        let s = format_free_heaps(&[
            ("Card", 8, 512, 310),
            ("Fixed", 2, 128, 40),
            ("Geom", 4, 256, 180),
            ("RtTrans", 0, 0, 0),
        ]);
        assert_eq!(s, "Card=310/512MB(8h) Fixed=40/128MB(2h) Geom=180/256MB(4h) top=Card(310MB)");
    }

    #[test]
    fn slow_thin_chunk_classifies_sync_vs_drain_vs_batch() {
        assert!(!is_slow_thin_chunk(14_999));
        assert!(is_slow_thin_chunk(15_000));
        assert_eq!(classify_slow_thin_chunk(26, "Open"), "low_call_sync_stall");
        assert_eq!(classify_slow_thin_chunk(48, "Drain"), "low_call_drain_stall");
        assert_eq!(classify_slow_thin_chunk(1200, "Drain"), "batch_under_drain");
        assert_eq!(classify_slow_thin_chunk(1200, "Tight"), "heavy_batch_tail");
    }
}
