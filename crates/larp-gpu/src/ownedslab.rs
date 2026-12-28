//! Host copies of memory the GPU owns outside the title's alias pool
//! (`crate::shadow`'s owned copies), placed in heaps shared by many.
//!
//! Each such copy was a committed buffer of its own. Making one is a call
//! into the kernel, 1 to 3 ms on an RTX 5060, on the title's render thread
//! that binds the view asking for it. A frame reset made about 210 of them
//! in one frame (190 to 370 ms of the reset's stall), and the world's entry
//! 2,320 (640 ms). Placing a buffer in a heap made already takes
//! microseconds.
//!
//! A copy is placed at the next free offset of the heap made last, and a
//! range is never placed twice: a heap is zeroed when it is made, so a copy
//! starts with zeroed bytes, as a committed buffer did. When a copy does not
//! fit, a new heap is made and the last one is let go here: each placed copy
//! holds its heap (`crate::poolheap::hold`), so a heap goes with the last
//! copy in it, after the card is done with that copy. A copy larger than
//! [`LARGEST`] is committed as before, and so is one whose heap or placement
//! the host refuses.
//!
//! **What heaps keep.** A copy that lives on keeps its whole heap, with the
//! ranges of copies gone before it. So the bytes of the copies alive
//! (`Counts::live`) and of the heaps they keep (`Counts::kept`) are
//! counted, and a heap is made only while the heaps kept, with it, stay
//! within twice the copies alive and [`SLACK`] ([`may_grow`]). Past that a
//! copy is committed on its own until copies are let go. So the heaps
//! kept never pass twice the most bytes of copies alive at once, the slack
//! and the heap being filled; a committed buffer each kept the bytes alive.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, ID3D12Heap,
};

/// The bytes of a heap under normal VRAM headroom (`card_mb <= target_mb`).
const HEAP: u64 = 16 << 20;
/// Smaller heap used ONLY on tight-budget (`<= 8 GB`) cards once `card_mb`
/// exceeds `target_mb`, avoiding extra `CreateHeap`/committed fallbacks during
/// world load while still halving slab pinning under sustained VRAM pressure.
const HEAP_PRESSURE: u64 = 8 << 20;
/// The largest copy placed: one heap holds at least 8 copies even under pressure.
const LARGEST: u64 = 1 << 20;
/// A buffer's placement alignment.
const ALIGN: u64 = 1 << 16;
/// What the heaps kept may hold past the live-copy multiplier.
const SLACK: u64 = 64 << 20;
const SLACK_PRESSURE: u64 = 32 << 20;

/// The bytes of copies placed and alive, and of the heaps that hold them
/// (with the one placed in now).
#[derive(Default)]
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
}

static COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
};

/// A heap's share of `Counts::kept`, given back when the last copy in it
/// and the heap's turn as the one placed in are over.
struct Book {
    counts: &'static Counts,
    heap_bytes: u64,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(self.heap_bytes, Relaxed);
    }
}

/// A copy's place: kept with the copy, it counts the copy's bytes as alive
/// and its heap as kept until the copy is let go.
pub(crate) struct Placed {
    book: Arc<Book>,
    bytes: u64,
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.book.counts.live.fetch_sub(self.bytes, Relaxed);
    }
}

/// Where in a heap of `heap_bytes` whose next free offset is `next` a buffer of
/// `size` bytes goes (the offset, and the next free one after it); `None` if it
/// does not fit.
fn fit_in(next: u64, size: u64, heap_bytes: u64) -> Option<(u64, u64)> {
    let at = next.checked_next_multiple_of(ALIGN)?;
    let end = at.checked_add(size.checked_next_multiple_of(ALIGN)?)?;
    (end <= heap_bytes).then_some((at, end))
}

#[cfg(test)]
fn fit(next: u64, size: u64) -> Option<(u64, u64)> {
    fit_in(next, size, HEAP)
}

/// Whether one more heap of `heap_bytes` may be made for a copy of `size` bytes,
/// with `live` bytes of copies alive and `kept` bytes of heaps kept.
fn may_grow_with(live: u64, kept: u64, size: u64, heap_bytes: u64, under_pressure: bool) -> bool {
    let total_live = live.saturating_add(size);
    if under_pressure {
        // Under active VRAM pressure on <=8 GB cards, cap slab overhead to 1.5x live + 32 MiB.
        let cap = total_live.saturating_add(total_live / 2).saturating_add(SLACK_PRESSURE);
        kept.saturating_add(heap_bytes) <= cap
    } else {
        kept.saturating_add(heap_bytes) <= total_live.saturating_mul(2).saturating_add(SLACK)
    }
}

#[cfg(test)]
fn may_grow(live: u64, kept: u64, size: u64) -> bool {
    may_grow_with(live, kept, size, HEAP, false)
}

/// The heap placed in now, its size, and its next free offset.
struct Now<H> {
    heap: H,
    size: u64,
    next: u64,
    book: Arc<Book>,
}

/// Returned from [`Slabs::place_with_gone`]: the placement plus any replaced
/// heap to drop **outside** the `SLABS` mutex (vodka-rdna #78 / larp #6276).
struct Placing<H> {
    placed: Option<(H, u64, Placed)>,
    gone: Option<H>,
}

/// The heaps copies are placed in, of `H` (a host heap; a stand-in in the
/// tests).
struct Slabs<H> {
    counts: &'static Counts,
    now: Option<Now<H>>,
}

impl<H: Clone> Slabs<H> {
    /// A heap and an offset in it, never placed before, for a buffer of
    /// `size` bytes, made by `make` if the last does not hold it; `None`
    /// for a copy to commit on its own.
    fn place_with_gone(
        &mut self,
        size: u64,
        heap_bytes: u64,
        tight: bool,
        allow_new_heap: bool,
        make: impl FnOnce(u64) -> Option<H>,
    ) -> Placing<H> {
        let mut out = Placing { placed: None, gone: None };
        if size == 0 || size > LARGEST {
            return out;
        }
        let bytes = size.next_multiple_of(ALIGN);
        let counts = self.counts;
        if let Some(n) = self.now.as_mut()
            && let Some((at, end)) = fit_in(n.next, bytes, n.size)
        {
            n.next = end;
            counts.live.fetch_add(bytes, Relaxed);
            let placed = Placed {
                book: n.book.clone(),
                bytes,
            };
            out.placed = Some((n.heap.clone(), at, placed));
            return out;
        }
        // The last heap is let go outside the lock: the copies in it still hold it.
        out.gone = self.now.take().map(|n| n.heap);
        if !allow_new_heap || !may_grow_with(counts.live.load(Relaxed), counts.kept.load(Relaxed), bytes, heap_bytes, tight) {
            return out;
        }
        let Some(heap) = make(heap_bytes) else {
            return out;
        };
        counts.kept.fetch_add(heap_bytes, Relaxed);
        let book = Arc::new(Book { counts, heap_bytes });
        let Some((at, end)) = fit_in(0, bytes, heap_bytes) else {
            return out;
        };
        counts.live.fetch_add(bytes, Relaxed);
        let placed = Placed {
            book: book.clone(),
            bytes,
        };
        self.now = Some(Now {
            heap: heap.clone(),
            size: heap_bytes,
            next: end,
            book,
        });
        out.placed = Some((heap, at, placed));
        out
    }

    #[cfg(test)]
    fn place(&mut self, size: u64, make: impl FnOnce() -> Option<H>) -> Option<(H, u64, Placed)> {
        self.place_with_gone(size, HEAP, false, true, |_| make()).placed
    }
}

static SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    counts: &COUNTS,
    now: None,
});

/// Whether owned-copy slab placement is enabled (`LARP_COPY_SLAB`, default on).
fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::perf_flags::env_bool(&ON, "LARP_COPY_SLAB", "owned-copy slab heaps")
}

/// Releases the currently active partial slab handle under heavy VRAM pressure
/// so once its remaining live copies expire, its entire D3D12Heap is freed.
pub(crate) fn drop_current_under_pressure() {
    let gone = SLABS.lock().unwrap_or_else(|e| e.into_inner()).now.take().map(|n| n.heap);
    drop(gone);
}

/// A heap and an offset in it, never placed before, for a buffer of
/// `size` bytes, and the place to keep with the copy; `None` for a copy to
/// commit on its own.
pub(crate) fn place(size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    if !enabled() {
        return None;
    }
    let tight = crate::cardmem::tight_budget();
    let figures = if tight { crate::cardmem::figures() } else { None };
    let vstate = crate::cardmem::vram_state();
    // Tighten slab size/slack whenever card VRAM enters Tight/Drain (any VRAM tier,
    // including 12 GB in 1440p/4K) or exceeds target on <= 8 GB cards, so normal
    // gameplay keeps 16 MiB batching while pressure halves slab pinning.
    let under_pressure = matches!(
        vstate,
        crate::cardmem::VramState::Tight | crate::cardmem::VramState::Drain
    ) || figures.is_some_and(|f| f.used > f.target());
    let heap_bytes = if under_pressure { HEAP_PRESSURE } else { HEAP };
    // Under active WDDM Drain or severe VRAM oversubscription (> target + 256 MiB),
    // stop creating new multi-MiB bump slabs so surviving copies never pin idle VRAM.
    let allow_new_heap = vstate != crate::cardmem::VramState::Drain
        && !figures.is_some_and(|f| f.used > f.target().saturating_add(256 << 20));
    let out = SLABS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .place_with_gone(size, heap_bytes, under_pressure, allow_new_heap, make);
    drop(out.gone);
    out.placed
}

fn make(heap_bytes: u64) -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: heap_bytes,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = ?made.err(), "host copies: no heap to place them in: each is made on its own (said once)")
        });
        return None;
    };
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    crate::host::name(&heap, || "host copies of memory the GPU owns".to_owned());
    tracing::debug!(
        live_mb = COUNTS.live.load(Relaxed) >> 20,
        kept_mb = (COUNTS.kept.load(Relaxed) + heap_bytes) >> 20,
        heap_mb = heap_bytes >> 20,
        "host copies: a heap made for copies of memory the GPU owns"
    );
    Some(heap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts() -> &'static Counts {
        Box::leak(Box::default())
    }

    #[test]
    fn copies_are_placed_one_after_another_on_64_kib() {
        assert_eq!(fit(0, 1), Some((0, ALIGN)));
        assert_eq!(fit(ALIGN, 3 * ALIGN), Some((ALIGN, 4 * ALIGN)));
        assert_eq!(fit(ALIGN + 1, ALIGN), Some((2 * ALIGN, 3 * ALIGN)));
    }

    #[test]
    fn a_copy_that_does_not_fit_asks_for_a_new_heap() {
        assert_eq!(fit(HEAP - ALIGN, ALIGN), Some((HEAP - ALIGN, HEAP)));
        assert_eq!(fit(HEAP - ALIGN, ALIGN + 1), None);
        assert_eq!(fit(HEAP, 1), None);
        assert_eq!(fit(u64::MAX - 1, ALIGN), None);
    }

    #[test]
    fn the_largest_copy_fits_a_fresh_heap_many_times() {
        const { assert!(LARGEST <= HEAP / 16) };
        assert_eq!(fit(0, LARGEST), Some((0, LARGEST)));
    }

    #[test]
    fn copies_and_heaps_are_counted_until_let_go() {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            counts: c,
            now: None,
        };
        let a = slabs.place(1, || Some(1)).unwrap();
        let b = slabs.place(ALIGN + 1, || unreachable!()).unwrap();
        assert_eq!((a.0, a.1, b.0, b.1), (1, 0, 1, ALIGN));
        assert_eq!(
            (c.live.load(Relaxed), c.kept.load(Relaxed)),
            (3 * ALIGN, HEAP)
        );
        assert!(slabs.place(LARGEST + 1, || unreachable!()).is_none());
        drop((a, b));
        assert_eq!(c.live.load(Relaxed), 0);
        // The heap placed in now is still kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        slabs.now = None;
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// Places 200,000 copies of 64 KiB, the `n`th let go `life(n)` copies
    /// later (never for `None`), and checks after each that the heaps kept
    /// stay within twice the most copies alive so far, the slack and the
    /// heap being filled. Returns the copies placed, those left to commit,
    /// and the bytes of copies alive and of heaps kept at the end.
    fn churn(life: impl Fn(u32) -> Option<u32>) -> (u32, u32, u64, u64) {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            counts: c,
            now: None,
        };
        let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
        let mut forever = Vec::new();
        let (mut placed, mut committed, mut most) = (0, 0, 0);
        for n in 0..200_000u32 {
            alive.remove(&n);
            match slabs.place(ALIGN, || Some(n)) {
                Some((_, _, p)) => {
                    placed += 1;
                    match life(n) {
                        Some(l) => alive.entry(n + l.max(1)).or_default().push(p),
                        None => forever.push(p),
                    }
                }
                None => committed += 1,
            }
            let (live, kept) = (c.live.load(Relaxed), c.kept.load(Relaxed));
            most = most.max(live);
            assert!(
                kept <= 2 * most + SLACK + HEAP,
                "kept {kept} most alive {most} at {n}"
            );
        }
        (
            placed,
            committed,
            c.live.load(Relaxed),
            c.kept.load(Relaxed),
        )
    }

    /// Copies let go after a few hundred others, as a frame's are: all are
    /// placed.
    #[test]
    fn short_lived_copies_are_all_placed() {
        let (placed, committed, _, kept) = churn(|n| Some(200 + n % 300));
        assert_eq!((placed, committed), (200_000, 0));
        // The copies of about two heaps alive at the end.
        assert!(kept <= 3 * HEAP, "kept {kept}");
    }

    /// Lifetimes from one copy to about 100,000, spread: the heaps kept stay
    /// within the bound, and every copy is placed or committed.
    #[test]
    fn staggered_lifetimes_stay_within_the_bound() {
        let (placed, committed, _, _) = churn(|n| Some(n.wrapping_mul(2_654_435_761) % 100_000));
        assert_eq!(placed + committed, 200_000);
    }

    /// One copy in seven kept for good pins every heap: past the bound the
    /// rest are committed on their own, and the heaps kept stay within it.
    #[test]
    fn copies_kept_for_good_fall_back_to_their_own_buffers() {
        let (placed, committed, _, _) = churn(|n| (n % 7 != 0).then_some(300));
        assert!(
            placed > 0 && committed > 0,
            "placed {placed} committed {committed}"
        );
    }

    #[test]
    fn pressure_mode_uses_smaller_slab_and_returns_replaced_heap_off_lock() {
        let c = counts();
        let mut slabs = Slabs::<u32> { counts: c, now: None };
        let first = slabs.place_with_gone(LARGEST, HEAP_PRESSURE, true, true, |_| Some(10));
        assert!(first.placed.is_some());
        assert_eq!(first.gone, None);
        assert_eq!(c.kept.load(Relaxed), HEAP_PRESSURE);
        // Fill remaining 7 MiB of the 8 MiB pressure slab.
        let mut live = vec![first.placed.unwrap()];
        for _ in 0..7 {
            let p = slabs.place_with_gone(LARGEST, HEAP_PRESSURE, true, true, |_| unreachable!());
            assert!(p.placed.is_some());
            assert_eq!(p.gone, None);
            live.push(p.placed.unwrap());
        }
        // Next placement overflows 8 MiB slab -> returns replaced heap `Some(10)` off-lock.
        let overflow = slabs.place_with_gone(LARGEST, HEAP_PRESSURE, true, false, |_| unreachable!());
        assert_eq!(overflow.gone, Some(10));
        assert!(overflow.placed.is_none());
        // Pressure growth cap: 1.5x live + 32 MiB slack vs 2x + 64 MiB default.
        assert!(may_grow_with(0, 24 << 20, ALIGN, HEAP_PRESSURE, true));
        assert!(!may_grow_with(0, 32 << 20, ALIGN, HEAP_PRESSURE, true));
        drop(live);
        assert_eq!(c.kept.load(Relaxed), 0);
    }
}
