//! The small host copies of `crate::shadow` packed into heaps they share.
//! Ported from the jaxe / vodka-rdna lineage (GPL-3.0-or-later) and extended
//! with BTA6's sovereign out-of-lock adaptive slab policy
//! (`bta6_hydration::copy_slab`).
//!
//! A buffer object's copy (`Shadow`'s `uploaded_copy`), and a copy of memory
//! the GPU owns that `crate::ownedslab` did not place, is a buffer of its
//! bytes on 64 KiB, most of them 64 KiB. Made committed, each takes an
//! allocation of its own on an AMD card of at least [`SLAB`] bytes: a Radeon
//! Memory Visualizer trace of a 6-minute drive (RX 6600 XT, 8 GB) had 5,770
//! such copies alive in 256 KiB allocations each, 1.4 GB of the card's
//! memory for 361 MB of copies.
//!
//! Here a copy of up to [`MOST`] bytes is placed monotonically once in a fresh
//! zeroed default heap (`1 MiB` under healthy `Open`/`OnDemand` headroom when
//! `kept <= 1.5 * live + 16 MiB`, stepping down to `256 KiB` under `Tight`/
//! `Drain` or opt-out `LARP_BTA6_COPY_SLAB_ADAPTIVE=0`). `CreateHeap` and old
//! heap release run **outside** the pool mutex so parallel translator threads
//! never convoy on kernel heap allocation.
//!
//! Lock order: [`POOL`] is taken with no lock of `crate::shadow`'s held, and
//! the host device is called only outside [`POOL`].

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use bta6_hydration::copy_slab::{self, SlabCutter};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, ID3D12Heap, ID3D12Resource,
};
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// Base AMD committed-buffer padding unit (`256 KiB`).
pub(crate) const SLAB: u64 = copy_slab::BASE_SLAB_BYTES;
/// Largest copy packed (`192 KiB`).
pub(crate) const MOST: u64 = copy_slab::MAX_PACKED_BYTES;

/// Live copy bytes and live heap bytes kept by active copy heaps.
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
}

static COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
};

struct Book {
    counts: &'static Counts,
    slab_bytes: u64,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(self.slab_bytes, Ordering::Relaxed);
    }
}

struct Filling<H> {
    heap: H,
    cutter: SlabCutter,
    book: Arc<Book>,
}

struct PoolState<H> {
    counts: &'static Counts,
    filling: Option<Filling<H>>,
    creating: bool,
}

enum TakeStep<H> {
    Taken(H, u64, Arc<Book>, u64),
    Create(Option<Filling<H>>),
    Wait,
}

impl<H: Clone> PoolState<H> {
    fn try_take(&mut self, size: u64) -> TakeStep<H> {
        if let Some(f) = self.filling.as_mut()
            && let Some((offset, aligned)) = f.cutter.cut(size)
        {
            self.counts.live.fetch_add(aligned, Ordering::Relaxed);
            return TakeStep::Taken(f.heap.clone(), offset, f.book.clone(), aligned);
        }
        if self.creating {
            return TakeStep::Wait;
        }
        let old = self.filling.take();
        self.creating = true;
        TakeStep::Create(old)
    }

    fn install_heap(
        &mut self,
        heap: H,
        slab_bytes: u64,
        size: u64,
    ) -> Result<(H, u64, Arc<Book>, u64), H> {
        if let Some(f) = self.filling.as_mut()
            && let Some((offset, aligned)) = f.cutter.cut(size)
        {
            self.counts.live.fetch_add(aligned, Ordering::Relaxed);
            return Ok((f.heap.clone(), offset, f.book.clone(), aligned));
        }
        let mut cutter = SlabCutter::new(slab_bytes);
        let Some((offset, aligned)) = cutter.cut(size) else {
            return Err(heap);
        };
        self.counts.kept.fetch_add(slab_bytes, Ordering::Relaxed);
        let book = Arc::new(Book {
            counts: self.counts,
            slab_bytes,
        });
        self.counts.live.fetch_add(aligned, Ordering::Relaxed);
        self.filling = Some(Filling {
            heap: heap.clone(),
            cutter,
            book: book.clone(),
        });
        Ok((heap, offset, book, aligned))
    }
}

struct CreatingGuard<'a, H> {
    mutex: &'a Mutex<PoolState<H>>,
    cv: &'a Condvar,
    armed: bool,
}

impl<H> Drop for CreatingGuard<'_, H> {
    fn drop(&mut self) {
        if self.armed {
            let mut g = self.mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            g.creating = false;
            drop(g);
            self.cv.notify_all();
        }
    }
}

fn reserve_slot<H: Clone>(
    mutex: &Mutex<PoolState<H>>,
    cv: &Condvar,
    size: u64,
    select_slab: impl Fn(u64, u64, u64) -> u64,
    mut make_heap: impl FnMut(u64) -> Option<H>,
) -> Option<(H, u64, Arc<Book>, u64)> {
    let aligned = copy_slab::aligned_copy_bytes(size)?;
    loop {
        let step = {
            let mut g = mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let step = g.try_take(size);
            if matches!(step, TakeStep::Wait) {
                let _g = cv.wait(g).unwrap_or_else(std::sync::PoisonError::into_inner);
                continue;
            }
            step
        };
        match step {
            TakeStep::Taken(h, off, book, b) => return Some((h, off, book, b)),
            TakeStep::Create(old) => {
                // Drop exhausted heap outside mutex so COM Release never blocks waiters.
                drop(old);
                let mut guard = CreatingGuard { mutex, cv, armed: true };
                let (live, kept) = {
                    let g = mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    (
                        g.counts.live.load(Ordering::Relaxed),
                        g.counts.kept.load(Ordering::Relaxed),
                    )
                };
                let slab_bytes = select_slab(live, kept, aligned);
                let made = make_heap(slab_bytes);
                let (result, unused_heap) = {
                    let mut g = mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    g.creating = false;
                    guard.armed = false;
                    match made {
                        Some(heap) => match g.install_heap(heap, slab_bytes, size) {
                            Ok(slot) => (Some(slot), None),
                            Err(unused) => (None, Some(unused)),
                        },
                        None => (None, None),
                    }
                };
                cv.notify_all();
                drop(unused_heap);
                return result;
            }
            TakeStep::Wait => unreachable!(),
        }
    }
}

static POOL: Mutex<PoolState<ID3D12Heap>> = Mutex::new(PoolState {
    counts: &COUNTS,
    filling: None,
    creating: false,
});
static POOL_CV: Condvar = Condvar::new();

/// Copies placed in heaps here, heaps made, cumulative heap bytes created, and
/// copies made committed for a place refused.
static PLACED: AtomicU64 = AtomicU64::new(0);
static HEAPS: AtomicU64 = AtomicU64::new(0);
static CREATED_BYTES: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// A new zeroed default heap of `slab_bytes` in card memory, for buffers.
fn make(slab_bytes: u64) -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: slab_bytes,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation; default flags guarantee zero-initialized memory.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = ?made.err(), "host copies: no small heap to pack copies in: each is made on its own (said once)")
        });
        return None;
    };
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    crate::residency::prioritize_heap_elevated(&host.device, &heap);
    crate::host::name(&heap, || "small host copies, a heap of them".to_owned());
    CREATED_BYTES.fetch_add(slab_bytes, Ordering::Relaxed);
    if HEAPS.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!(
            slab = slab_bytes,
            base_slab = SLAB,
            most = MOST,
            adaptive = copy_slab::adaptive_enabled(),
            "host copies: copies of up to {} KiB packed into zeroed shared heaps ({} KiB initial / {} KiB tight floor, out-of-lock CreateHeap)",
            MOST >> 10,
            slab_bytes >> 10,
            SLAB >> 10
        );
    }
    Some(heap)
}

/// The buffer of a copy of `size` bytes, placed by `make_buf` in a heap shared
/// with other copies at the offset given, where copies are packed
/// (`crate::cardmem::pack_copies`) and it is small enough. `None` where it
/// is not packed: the caller makes it committed.
pub(crate) fn buffer(
    size: u64,
    make_buf: impl FnOnce(&ID3D12Heap, u64) -> Option<ID3D12Resource>,
) -> Option<ID3D12Resource> {
    if !copy_slab::is_packable(size) || !crate::cardmem::pack_copies() {
        return None;
    }
    let adaptive = copy_slab::adaptive_enabled();
    let placed = reserve_slot(
        &POOL,
        &POOL_CV,
        size,
        |live, kept, req| {
            copy_slab::select_slab_bytes(crate::cardmem::vram_state(), live, kept, req, adaptive)
        },
        make,
    )
    .and_then(|(heap, offset, book, aligned)| {
        let Some(buf) = make_buf(&heap, offset) else {
            book.counts.live.fetch_sub(aligned, Ordering::Relaxed);
            return None;
        };
        if !hold_slot(&buf, heap, book, aligned) {
            return None;
        }
        Some(buf)
    });
    match placed {
        Some(_) => PLACED.fetch_add(1, Ordering::Relaxed),
        None => REFUSED.fetch_add(1, Ordering::Relaxed),
    };
    placed
}

/// Copies placed, heaps made and places refused, since the start (for the
/// copies' lines).
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn counts() -> [u64; 3] {
    [
        PLACED.load(Ordering::Relaxed),
        HEAPS.load(Ordering::Relaxed),
        REFUSED.load(Ordering::Relaxed),
    ]
}

/// Cumulative bytes created across all shared copy heaps since start.
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn created_bytes() -> u64 {
    CREATED_BYTES.load(Ordering::Relaxed)
}

/// Private-data key for [`CopySlotGuard`].
// {3C7B1E52-9A40-4F0D-8B6E-2D5A91C0F7A3}
const KEY: GUID = GUID::from_u128(0x3c7b1e52_9a40_4f0d_8b6e_2d5a91c0f7a3);

/// Minimal COM object attached to each placed copy buffer so its backing heap
/// and `LIVE`/`KEPT` accounting stay exact until D3D12 destroys the buffer.
#[repr(C)]
struct CopySlotGuard {
    methods: &'static Methods,
    refs: AtomicU32,
    heap: ID3D12Heap,
    book: Arc<Book>,
    bytes: u64,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods {
    query: CopySlotGuard::query,
    add_ref: CopySlotGuard::add_ref,
    release: CopySlotGuard::release,
};

/// `buffer`, placed in `heap`, holds `heap` and its accounting `book` until
/// D3D12 destroys it. On error, `unknown` drops immediately and decrements
/// `LIVE` once cleanly.
fn hold_slot(buffer: &ID3D12Resource, heap: ID3D12Heap, book: Arc<Book>, bytes: u64) -> bool {
    let raw = Box::into_raw(Box::new(CopySlotGuard {
        methods: &METHODS,
        refs: AtomicU32::new(1),
        heap,
        book,
        bytes,
    }));
    // SAFETY: `CopySlotGuard` starts with its `IUnknown` vtable and holds 1 ref.
    let unknown = unsafe { IUnknown::from_raw(raw.cast()) };
    // SAFETY: plain call on a live D3D12 object.
    match unsafe { buffer.SetPrivateDataInterface(&KEY, &unknown) } {
        Ok(()) => true,
        Err(e) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(error = %e, "host copies: a copy placed in a shared heap could not be made to hold it: made committed (said once)")
            });
            false
        }
    }
}

impl CopySlotGuard {
    unsafe extern "system" fn query(
        this: *mut c_void,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: valid out pointer and live `CopySlotGuard`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                CopySlotGuard::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: live `CopySlotGuard`.
        unsafe { &*this.cast::<CopySlotGuard>() }
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: live `CopySlotGuard`.
        let left = unsafe { &*this.cast::<CopySlotGuard>() }
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if left == 0 {
            // SAFETY: last reference allocated by `Box::into_raw` in `hold_slot`.
            let guard = unsafe { Box::from_raw(this.cast::<CopySlotGuard>()) };
            guard.book.counts.live.fetch_sub(guard.bytes, Ordering::Relaxed);
            drop(guard);
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bta6_hydration::vram::VramState;

    const K64: u64 = 64 << 10;

    fn test_counts() -> &'static Counts {
        Box::leak(Box::new(Counts {
            live: AtomicU64::new(0),
            kept: AtomicU64::new(0),
        }))
    }

    #[test]
    fn four_copies_of_64_kib_fill_a_256k_heap_and_a_fifth_needs_another() {
        let mut c = SlabCutter::new(SLAB);
        assert_eq!(c.cut(K64), Some((0, K64)));
        assert_eq!(c.cut(K64), Some((K64, K64)));
        assert_eq!(c.cut(K64), Some((2 * K64, K64)));
        assert_eq!(c.cut(K64), Some((3 * K64, K64)));
        assert_eq!(c.cut(K64), None);
    }

    #[test]
    fn copies_are_placed_on_64_kib_and_never_past_the_heap() {
        let mut c = SlabCutter::new(SLAB);
        assert_eq!(c.cut(1), Some((0, K64)));
        assert_eq!(c.cut(K64 + 1), Some((K64, 2 * K64)));
        assert_eq!(c.cut(K64), Some((3 * K64, K64)));
        assert_eq!(c.cut(1), None);

        let mut c = SlabCutter::new(SLAB);
        assert_eq!(c.cut(3 * K64), Some((0, 3 * K64)));
        assert_eq!(c.cut(2 * K64), None, "no room left: a new heap");
        assert_eq!(c.cut(K64), Some((3 * K64, K64)), "what fits still goes in");
        assert_eq!(c.cut(K64), None);
    }

    #[test]
    fn only_copies_smaller_than_a_heap_are_packed() {
        assert!(copy_slab::is_packable(0));
        assert!(copy_slab::is_packable(K64));
        assert!(copy_slab::is_packable(MOST));
        assert!(!copy_slab::is_packable(MOST + 1));
        assert!(!copy_slab::is_packable(SLAB));
        assert!(!copy_slab::is_packable(16 << 20));
        assert_eq!(SlabCutter::new(SLAB).cut(SLAB), None);
    }

    #[test]
    fn sizes_near_the_largest_u64_are_refused_without_overflow() {
        for size in [u64::MAX, u64::MAX - K64 + 2, u64::MAX - K64 + 1] {
            assert!(!copy_slab::is_packable(size), "{size:#x}");
            assert_eq!(SlabCutter::new(SLAB).cut(size), None, "{size:#x}");
            let mut c = SlabCutter::new(SLAB);
            assert_eq!(c.cut(K64), Some((0, K64)));
            assert_eq!(c.cut(size), None, "{size:#x}");
            assert_eq!(c.cut(K64), Some((K64, K64)), "a refused size leaves the heap as it was");
        }
    }

    #[test]
    fn reserve_slot_batches_16_copies_into_1mib_out_of_lock_and_tracks_kept() {
        let counts = test_counts();
        let m = Mutex::new(PoolState::<u32> {
            counts,
            filling: None,
            creating: false,
        });
        let cv = Condvar::new();
        let mut made = 0u32;
        let mut slots = Vec::new();
        for i in 0..16u64 {
            let (h, off, book, aligned) = reserve_slot(
                &m,
                &cv,
                K64,
                |live, kept, req| copy_slab::select_slab_bytes(VramState::Open, live, kept, req, true),
                |slab| {
                    assert_eq!(slab, copy_slab::ADAPTIVE_SLAB_BYTES);
                    // Must not hold `m` during heap creation.
                    assert!(m.try_lock().is_ok(), "mutex must be unlocked during CreateHeap");
                    made += 1;
                    Some(made)
                },
            )
            .expect("slot");
            assert_eq!(h, 1);
            assert_eq!(off, i * K64);
            assert_eq!(aligned, K64);
            slots.push(book);
        }
        assert_eq!(made, 1);
        assert_eq!(counts.live.load(Ordering::Relaxed), 16 * K64);
        assert_eq!(counts.kept.load(Ordering::Relaxed), copy_slab::ADAPTIVE_SLAB_BYTES);
        // 17th copy under Drain must step down to 256 KiB cleanly.
        let (h2, off2, _b2, _) = reserve_slot(
            &m,
            &cv,
            K64,
            |live, kept, req| copy_slab::select_slab_bytes(VramState::Drain, live, kept, req, true),
            |slab| {
                assert_eq!(slab, SLAB);
                made += 1;
                Some(made)
            },
        )
        .expect("drain slot");
        assert_eq!(h2, 2);
        assert_eq!(off2, 0);
        assert_eq!(made, 2);
        // Dropping first heap's books releases its 1 MiB from `kept`.
        drop(slots);
        assert_eq!(counts.kept.load(Ordering::Relaxed), SLAB);
    }
}
