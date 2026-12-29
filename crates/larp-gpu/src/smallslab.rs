//! Monotonic single-use 64 KiB slab allocator for small device-local UAV
//! buffers (`<= 64 KiB`) in `Host::uav_buffer`.
//!
//! On AMD D3D12 drivers, every small `CreateCommittedResource` buffer pads up
//! to a 256 KiB kernel allocation (and incurs a WDDM `CreateAllocation` call).
//! Packing up to 32 small buffers (`<= 64 KiB`) into a fresh zeroed 2 MiB
//! `D3D12_HEAP_TYPE_DEFAULT` heap cuts VRAM waste by up to 4x and eliminates
//! 97% of kernel allocations while preserving exact zero-initialized semantics
//! (slots are never reused).
//!
//! Controlled by `LARP_SMALL_UAV_SLAB` (`0` = off, `1` = on, unset = auto on
//! AMD or tight-budget `< 10 GiB` cards).

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER,
    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON,
    D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ID3D12Heap, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

use crate::hostmem::Pool;

/// Size of each slab heap (32 slots of 64 KiB).
const HEAP: u64 = 2 << 20;
/// Maximum buffer size eligible for slab packing.
const LARGEST: u64 = 64 << 10;
/// D3D12 placed buffer alignment.
const ALIGN: u64 = 64 << 10;
/// Allowed heap slack past `2 * live` before falling back to committed buffers.
const SLACK: u64 = 8 << 20;

const POOL_COUNT: usize = 3;

fn pool_slot(pool: Pool) -> Option<usize> {
    match pool {
        Pool::Copies => Some(0),
        Pool::Bind => Some(1),
        Pool::Geometry => Some(2),
        _ => None,
    }
}

fn enabled(host: &crate::host::Host) -> bool {
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    let asked = *ASKED.get_or_init(|| match std::env::var("LARP_SMALL_UAV_SLAB").as_deref().map(str::trim) {
        Ok("0") => {
            tracing::info!("small uav slab: disabled (LARP_SMALL_UAV_SLAB=0)");
            Some(false)
        }
        Ok("1") => {
            tracing::info!("small uav slab: forced on (LARP_SMALL_UAV_SLAB=1)");
            Some(true)
        }
        _ => None,
    });
    asked.unwrap_or_else(|| host.is_amd() || crate::cardmem::tight_budget())
}

#[derive(Default)]
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
    placed: AtomicU64,
    heaps_made: AtomicU64,
}

static COUNTS: [Counts; POOL_COUNT] = [
    Counts {
        live: AtomicU64::new(0),
        kept: AtomicU64::new(0),
        placed: AtomicU64::new(0),
        heaps_made: AtomicU64::new(0),
    },
    Counts {
        live: AtomicU64::new(0),
        kept: AtomicU64::new(0),
        placed: AtomicU64::new(0),
        heaps_made: AtomicU64::new(0),
    },
    Counts {
        live: AtomicU64::new(0),
        kept: AtomicU64::new(0),
        placed: AtomicU64::new(0),
        heaps_made: AtomicU64::new(0),
    },
];

struct Book {
    counts: &'static Counts,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(HEAP, Ordering::Relaxed);
    }
}

struct Now<H> {
    heap: H,
    next: u64,
    book: Arc<Book>,
}

struct Slabs<H> {
    counts: &'static Counts,
    now: Option<Now<H>>,
    creating: bool,
}

enum TakeStep<H> {
    Taken(H, u64, Arc<Book>, u64),
    Create(Option<Now<H>>),
    Wait,
    Fallback(Option<Now<H>>),
}

fn fit(next: u64, size: u64) -> Option<(u64, u64)> {
    let at = next.checked_next_multiple_of(ALIGN)?;
    let end = at.checked_add(size.checked_next_multiple_of(ALIGN)?)?;
    (end <= HEAP).then_some((at, end))
}

fn may_grow(live: u64, kept: u64, size: u64) -> bool {
    kept.saturating_add(HEAP) <= live.saturating_add(size).saturating_mul(2).saturating_add(SLACK)
}

impl<H: Clone> Slabs<H> {
    fn try_take(&mut self, bytes: u64) -> TakeStep<H> {
        let counts = self.counts;
        if let Some(n) = self.now.as_mut()
            && let Some((at, end)) = fit(n.next, bytes)
        {
            n.next = end;
            counts.live.fetch_add(bytes, Ordering::Relaxed);
            counts.placed.fetch_add(1, Ordering::Relaxed);
            return TakeStep::Taken(n.heap.clone(), at, n.book.clone(), bytes);
        }
        let old = self.now.take();
        if !may_grow(
            counts.live.load(Ordering::Relaxed),
            counts.kept.load(Ordering::Relaxed),
            bytes,
        ) {
            return TakeStep::Fallback(old);
        }
        if self.creating {
            return TakeStep::Wait;
        }
        self.creating = true;
        TakeStep::Create(old)
    }

    fn install_heap(
        &mut self,
        heap: H,
        bytes: u64,
    ) -> Result<(H, u64, Arc<Book>, u64), H> {
        let counts = self.counts;
        // Defensive fast-path if another heap appeared while unlocked.
        if let Some(n) = self.now.as_mut()
            && let Some((at, end)) = fit(n.next, bytes)
        {
            n.next = end;
            counts.live.fetch_add(bytes, Ordering::Relaxed);
            counts.placed.fetch_add(1, Ordering::Relaxed);
            return Ok((n.heap.clone(), at, n.book.clone(), bytes));
        }
        if !may_grow(
            counts.live.load(Ordering::Relaxed),
            counts.kept.load(Ordering::Relaxed),
            bytes,
        ) {
            return Err(heap);
        }
        let Some((at, end)) = fit(0, bytes) else {
            return Err(heap);
        };
        counts.kept.fetch_add(HEAP, Ordering::Relaxed);
        counts.heaps_made.fetch_add(1, Ordering::Relaxed);
        let book = Arc::new(Book { counts });
        counts.live.fetch_add(bytes, Ordering::Relaxed);
        counts.placed.fetch_add(1, Ordering::Relaxed);
        self.now = Some(Now {
            heap: heap.clone(),
            next: end,
            book: book.clone(),
        });
        Ok((heap, at, book, bytes))
    }
}

struct CreatingGuard<'a, H> {
    mutex: &'a Mutex<Slabs<H>>,
    cv: &'a Condvar,
    armed: bool,
}

impl<H> Drop for CreatingGuard<'_, H> {
    fn drop(&mut self) {
        if self.armed {
            let mut g = self.mutex.lock().unwrap_or_else(|e| e.into_inner());
            g.creating = false;
            drop(g);
            self.cv.notify_all();
        }
    }
}

fn reserve_pool<H: Clone>(
    mutex: &Mutex<Slabs<H>>,
    cv: &Condvar,
    size: u64,
    mut make: impl FnMut() -> Option<H>,
) -> Option<(H, u64, Arc<Book>, u64)> {
    if size == 0 || size > LARGEST {
        return None;
    }
    let bytes = size.next_multiple_of(ALIGN);
    loop {
        let step = {
            let mut g = mutex.lock().unwrap_or_else(|e| e.into_inner());
            let step = g.try_take(bytes);
            if matches!(step, TakeStep::Wait) {
                let _g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            step
        };
        match step {
            TakeStep::Taken(h, at, book, b) => return Some((h, at, book, b)),
            TakeStep::Fallback(old) => {
                drop(old);
                return None;
            }
            TakeStep::Create(old) => {
                // Drop exhausted `Now` (and any final COM ref) outside the pool mutex.
                drop(old);
                let mut guard = CreatingGuard { mutex, cv, armed: true };
                let made = make();
                let (result, unused_heap) = {
                    let mut g = mutex.lock().unwrap_or_else(|e| e.into_inner());
                    g.creating = false;
                    guard.armed = false;
                    match made {
                        Some(heap) => match g.install_heap(heap, bytes) {
                            Ok(slot) => (Some(slot), None),
                            Err(unused) => (None, Some(unused)),
                        },
                        None => (None, None),
                    }
                };
                cv.notify_all();
                // Drop rejected heap outside lock so COM Release never blocks waiters.
                drop(unused_heap);
                return result;
            }
            TakeStep::Wait => unreachable!(),
        }
    }
}

static POOLS: [Mutex<Slabs<ID3D12Heap>>; POOL_COUNT] = [
    Mutex::new(Slabs {
        counts: &COUNTS[0],
        now: None,
        creating: false,
    }),
    Mutex::new(Slabs {
        counts: &COUNTS[1],
        now: None,
        creating: false,
    }),
    Mutex::new(Slabs {
        counts: &COUNTS[2],
        now: None,
        creating: false,
    }),
];

static POOL_CVS: [Condvar; POOL_COUNT] = [Condvar::new(), Condvar::new(), Condvar::new()];

/// Diagnostic snapshot `(live_mb, kept_mb)` for `Pool::Copies` small UAV slabs.
pub(crate) fn diag_copies_mb() -> (u64, u64) {
    (
        COUNTS[0].live.load(Ordering::Relaxed) >> 20,
        COUNTS[0].kept.load(Ordering::Relaxed) >> 20,
    )
}

/// Attempts to place a small device-local UAV buffer (`<= 64 KiB`) into a
/// fresh-zeroed 2 MiB slab heap for `pool`. Returns `None` to fall back to
/// `CreateCommittedResource`.
pub(crate) fn uav_buffer(
    host: &crate::host::Host,
    pool: Pool,
    size: u64,
) -> Option<ID3D12Resource> {
    if size == 0 || size > LARGEST || !enabled(host) {
        return None;
    }
    let idx = pool_slot(pool)?;
    let (heap, offset, book, bytes) =
        reserve_pool(&POOLS[idx], &POOL_CVS[idx], size, || make_heap(host, pool))?;

    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: valid device, live 2 MiB default buffer heap, 64 KiB-aligned offset.
    let made = unsafe {
        host.device.CreatePlacedResource(
            &heap,
            offset,
            &desc,
            D3D12_RESOURCE_STATE_COMMON,
            None,
            &mut buffer,
        )
    };
    let Some(buffer) = made.ok().and(buffer) else {
        book.counts.live.fetch_sub(bytes, Ordering::Relaxed);
        return None;
    };
    if !attach_guard(&buffer, heap, book, bytes) {
        return None;
    }
    Some(buffer)
}

fn make_heap(host: &crate::host::Host, pool: Pool) -> Option<ID3D12Heap> {
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain heap creation; default flags guarantee zero-initialized memory.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = ?made.err(),
                pool = pool.name(),
                "small uav slab: heap creation failed; falling back to committed buffers (said once)"
            );
        });
        return None;
    };
    crate::hostmem::heap(pool, &heap);
    crate::host::name(&heap, || format!("small uav slab ({})", pool.name()));
    Some(heap)
}

/// Private-data key for [`SlotGuard`].
const KEY: GUID = GUID::from_u128(0x6d9c_38a1_47b2_4f0e_92c5_1e7a_84b3_f502);

/// Minimal COM object attached to each placed buffer so the backing 2 MiB heap
/// and live-byte count stay alive until D3D12 destroys the buffer.
#[repr(C)]
struct SlotGuard {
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
    query: SlotGuard::query,
    add_ref: SlotGuard::add_ref,
    release: SlotGuard::release,
};

fn attach_guard(resource: &ID3D12Resource, heap: ID3D12Heap, book: Arc<Book>, bytes: u64) -> bool {
    let raw = Box::into_raw(Box::new(SlotGuard {
        methods: &METHODS,
        refs: AtomicU32::new(1),
        heap,
        book,
        bytes,
    }));
    // SAFETY: `SlotGuard` begins with its `IUnknown` vtable pointer and holds 1 ref.
    let unknown = unsafe { IUnknown::from_raw(raw.cast()) };
    // SAFETY: `resource` is a live D3D12 object; D3D12 AddRefs `unknown` on Ok
    // and releases it when `resource` is destroyed.
    unsafe { resource.SetPrivateDataInterface(&KEY, &unknown) }.is_ok()
}

impl SlotGuard {
    unsafe extern "system" fn query(
        this: *mut c_void,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: valid out pointer; `this` is a live `SlotGuard`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                SlotGuard::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: `this` is a live `SlotGuard`.
        unsafe { &*this.cast::<SlotGuard>() }
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: `this` is a live `SlotGuard`.
        let left = unsafe { &*this.cast::<SlotGuard>() }
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1;
        if left == 0 {
            // SAFETY: last reference; allocated via `Box::into_raw` in `attach_guard`.
            let guard = unsafe { Box::from_raw(this.cast::<SlotGuard>()) };
            guard.book.counts.live.fetch_sub(guard.bytes, Ordering::Relaxed);
            drop(guard);
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_counts() -> &'static Counts {
        Box::leak(Box::default())
    }

    #[test]
    fn packs_32_small_buffers_per_2mib_heap() {
        let c = test_counts();
        let m = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
            creating: false,
        });
        let cv = Condvar::new();
        let mut next_id = 0u32;
        let mut held = Vec::new();
        for i in 0..32u64 {
            let (id, off, book, bytes) = reserve_pool(&m, &cv, 256, || {
                next_id += 1;
                Some(next_id)
            })
            .unwrap();
            assert_eq!(id, 1);
            assert_eq!(off, i * ALIGN);
            assert_eq!(bytes, ALIGN);
            held.push(book);
        }
        assert_eq!(c.heaps_made.load(Ordering::Relaxed), 1);
        assert_eq!(c.live.load(Ordering::Relaxed), HEAP);
        assert_eq!(c.kept.load(Ordering::Relaxed), HEAP);

        // 33rd buffer starts a second heap.
        let (id2, off2, book2, _) = reserve_pool(&m, &cv, LARGEST, || {
            next_id += 1;
            Some(next_id)
        })
        .unwrap();
        assert_eq!((id2, off2), (2, 0));
        assert_eq!(c.heaps_made.load(Ordering::Relaxed), 2);
        assert_eq!(c.kept.load(Ordering::Relaxed), 2 * HEAP);

        // Buffers above LARGEST fall back to committed path.
        assert!(reserve_pool(&m, &cv, LARGEST + 1, || unreachable!()).is_none());

        drop(held);
        assert_eq!(c.kept.load(Ordering::Relaxed), HEAP);
        drop(book2);
        m.lock().unwrap().now = None;
        assert_eq!(c.kept.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn slack_bound_prevents_unbounded_heap_retention() {
        let c = test_counts();
        let m = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
            creating: false,
        });
        let cv = Condvar::new();
        let mut pinned = Vec::new();
        let mut placed = 0u32;
        let mut fallback = 0u32;
        for n in 0..500u32 {
            match reserve_pool(&m, &cv, ALIGN, || Some(n)) {
                Some((_, _, book, bytes)) => {
                    placed += 1;
                    if n % 32 == 0 {
                        // Pin 1 slot per heap forever.
                        pinned.push((book, bytes));
                    } else {
                        c.live.fetch_sub(bytes, Ordering::Relaxed);
                    }
                }
                None => fallback += 1,
            }
            let live = c.live.load(Ordering::Relaxed);
            let kept = c.kept.load(Ordering::Relaxed);
            assert!(
                kept <= 2 * live + SLACK + HEAP,
                "kept {kept} exceeded bound for live {live}"
            );
        }
        assert!(placed > 0 && fallback > 0);
        drop(pinned);
        m.lock().unwrap().now = None;
        assert_eq!(c.kept.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn heap_creation_runs_outside_pool_mutex_under_concurrency() {
        let c = test_counts();
        let m = Arc::new(Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
            creating: false,
        }));
        let cv = Arc::new(Condvar::new());
        let next_id = Arc::new(AtomicU32::new(1));

        let mut threads = Vec::new();
        for _ in 0..8 {
            let m = m.clone();
            let cv = cv.clone();
            let next_id = next_id.clone();
            threads.push(std::thread::spawn(move || {
                let mut slots = Vec::new();
                for _ in 0..16 {
                    let s = reserve_pool(&m, &cv, 4096, || {
                        // Prove mutex is NOT held while creating heap.
                        assert!(m.try_lock().is_ok(), "pool mutex must be unlocked during CreateHeap");
                        std::thread::yield_now();
                        Some(next_id.fetch_add(1, Ordering::Relaxed))
                    })
                    .unwrap();
                    slots.push(s);
                }
                slots
            }));
        }
        let mut seen = std::collections::HashSet::new();
        let mut all_books = Vec::new();
        for t in threads {
            for (hid, off, book, bytes) in t.join().unwrap() {
                assert!(seen.insert((hid, off)), "duplicate slot ({hid}, {off})");
                all_books.push((book, bytes));
            }
        }
        assert_eq!(seen.len(), 128);
        assert_eq!(c.heaps_made.load(Ordering::Relaxed), 4);
        for (book, bytes) in all_books {
            c.live.fetch_sub(bytes, Ordering::Relaxed);
            drop(book);
        }
        m.lock().unwrap().now = None;
        assert_eq!(c.kept.load(Ordering::Relaxed), 0);
    }
}
