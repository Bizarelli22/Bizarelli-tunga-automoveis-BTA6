//! Host buffers cut from heaps of ours, for the buffers a frame makes and
//! lets go.
//!
//! A committed buffer is an allocation of the graphics kernel's on
//! Microsoft's runtime (`crate::made`): made and freed every frame by the
//! hundred, they keep the card at paging work. A placed buffer is a piece of
//! a heap that stays: making one maps nothing, and letting it go gives its
//! piece back for the next. vkd3d-proton cuts its buffers so by itself.
//!
//! A piece is whole multiples of 64 KiB, the alignment D3D12 places a
//! buffer on; it is given back when the host destroys the buffer, by a
//! private-data object of the buffer's that the host releases then (as
//! `crate::host`'s `Gone`). The layer lets a buffer go only once the
//! submissions that name it have finished (`crate::host::retire`, a list's
//! reset), so a piece is never taken again while the card may use it.
//!
//! What a piece holds when it is taken again is what the buffer before it
//! held: a committed buffer starts zeroed, a placed one does not. So only
//! buffers whose taker writes every byte it reads later are cut here: upload
//! memory the CPU fills, read-back buffers a copy fills, ray tracing's
//! structures, scratch, decoded inputs, instance arrays and compacted sizes
//! (zeroed by their maker), and a list's indirect arguments. Host copies of
//! title memory, which are read where nothing was written, stay committed
//! (the fed graphics heap's is placed over a heap of its own, new and
//! zeroed: `Host::uav_buffer_in_heap`).
//!
//! A piece may also be taken with no buffer in it ([`Tiles`]): the memory
//! that tiles of a reserved buffer are mapped to, ray tracing's structure
//! memory and positions' pool (`crate::sparse`), whose takers write every
//! byte before it is read too. Those two never move and lie in small card
//! heaps of their own ([`Kind::CardTilesFixed`], [`FIXED_TILE_HEAP`]).
//!
//! **Heaps go back.** A piece is taken from the fullest heap that has room
//! for it, so that pieces gather in few heaps and the others empty. A heap
//! with every piece free is released, but for one spare of each kind kept
//! empty for the next buffers (uploads keep a bounded burst reserve): made and let go every frame, they would
//! otherwise make and release a heap at the boundary. When memory use
//! reaches the target on a tight-budget card, the sweep can release a card
//! spare that has stayed empty for several seconds. A heap's number stays
//! its own while it lives (pieces name it); a released
//! one's number is taken by the next heap made. Releasing is safe once every
//! piece is free: a buffer's piece is given back when the host destroys the
//! buffer, and a [`Tiles`] only once no tile is mapped to it and no
//! submission may use it.
//!
//! **The lock.** `POOLS` protects the table of heaps and their free pieces.
//! The driver call that makes a heap is made outside the pool lock; the heap is
//! installed under the lock afterwards, its number looked for again there
//! ([`take`]). A heap is released after the lock is let go ([`put_back`]).

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// A heap's size, and the largest buffer cut from one (larger ones are
/// committed, as before).
const HEAP: u64 = 128 << 20;
const MOST: u64 = 32 << 20;
/// What a buffer is placed on (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`).
const STEP: u64 = 64 << 10;
/// Let buffers made every frame keep reusing the spare under normal pressure.
const SPARE_IDLE_MS: u64 = 5_000;
/// Faster release hysteresis when card memory is actively over target (prevents
/// `free_in_layer_heaps_mb` from stranding 400–700 MB across the WDDM cliff).
const SPARE_IDLE_OVER_MS: u64 = 1_000;

/// A heap's size for [`Kind::CardTilesFixed`]. Port of the standalone
/// fixed-heap sizing of Upstream PR #5692 (commit `15e0c686`), without the
/// PR's chunk moves. Its chunks are the ray tracing structures' single
/// tiles (`crate::rt` `BLOCK_CHUNK`, 64 KiB) and the positions' pool's
/// 1 MiB (`crate::rt` `POOL_CHUNK`), let go in no order and never moved, so
/// a heap goes back only once its last chunk does. Among the frame's
/// buffers in the card's [`HEAP`]s they kept those from emptying; in heaps
/// of 16 MiB of their own a 6 GB card still kept 13 of them with 125-145 MB
/// free after the world loaded. In 4 MiB heaps: 39 heaps holding 15-38 MB
/// free, about 90 MB back to the texture streamer, fps unchanged (#5692).
const FIXED_TILE_HEAP: u64 = 4 << 20;
/// A heap's size for [`Kind::CardGeometryTiles`]. Streamed-geometry chunks
/// (`crate::pieces`, 2 MiB on <= 8 GB cards) stay live for minutes to hours;
/// placing them in the 64 MiB [`Kind::Card`] heaps beside per-frame RT scratch
/// pinned hundreds of MiB of stranded free space in partially occupied heaps.
/// Isolated 8 MiB heaps hold 4 geometry chunks each with zero alignment waste
/// and release cleanly as neighborhoods unload (`LARP_GEOM_FIXED_HEAP=0` opts out).
const GEOM_TILE_HEAP: u64 = 8 << 20;

fn geom_fixed_heap_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::perf_flags::env_bool(&ON, "LARP_GEOM_FIXED_HEAP", "isolated 8 MiB card heaps for streamed geometry tiles")
}

/// Where a buffer's memory is and how it is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Kind {
    /// The card's memory; shaders may write it.
    Card = 0,
    /// Upload memory, mapped for writing.
    Upload = 1,
    /// Read-back memory.
    ReadBack = 2,
    /// System memory the CPU maps (write-back) and shaders read and write
    /// (`Host::shared_buffer`'s).
    Shared = 3,
    /// The card's memory for [`Tiles`] of chunks that never move: ray
    /// tracing's structures and positions' pool (`crate::sparse`), in heaps
    /// of [`FIXED_TILE_HEAP`] apart from the buffers a frame makes (upstream
    /// #5692). Chosen by [`tiles`] only; callers ask for [`Kind::Card`].
    CardTilesFixed = 4,
    /// The card's memory for [`Tiles`] of long-lived streamed geometry chunks
    /// (`crate::pieces`), isolated from short-lived per-frame buffers in
    /// [`GEOM_TILE_HEAP`] heaps. Chosen by [`tiles`] only.
    CardGeometryTiles = 5,
    /// The card's memory for transient uncompacted ray-tracing BLAS slabs
    /// (`crate::rt` `SLABS`). Sized 1:1 with the regular RT slab size (2 MiB on
    /// `< 10 GiB` GPUs, 4 MiB on `>= 10 GiB`) so compacting and freeing a
    /// transient slab releases its entire D3D12 heap back to DXGI immediately,
    /// never pinned by permanent `COMPACTED_SLABS` or 64 KiB `BLOCK_CHUNK`s in
    /// [`Kind::CardTilesFixed`].
    CardRtTransient = 6,
    /// Dedicated small-quantum card pool (`1 MiB` on `<= 8 GB` cards, `2 MiB` else)
    /// for immortal per-list `Pool::Bind` indirect-scratch buffers (`64 KiB`), isolating
    /// session-long allocations from biome-scoped RT BLAS heaps in [`Kind::CardTilesFixed`]
    /// so immortal pins never strand `2 MiB` Swiss-cheese holes across travel (Wave 26 `T-W26-4`).
    CardBindScratch = 7,
}

/// How many [`Kind`]s there are.
const KINDS: usize = 8;

/// A heap's size on a card with under [`SMALL_CARD`] of its own memory. A
/// heap goes back only when every piece of it is free, and the buffers a
/// frame makes come and go a few megabytes at a time: half the size lets a
/// heap empty sooner, and the spare kept empty is half as large.
/// (Upstream PR #5691.)
const SMALL_CARD_HEAP: u64 = 64 << 20;
/// `Kind::Card` (DEFAULT VRAM) heap size on `< 10 GiB` GPUs: 32 MiB still
/// fits every placed buffer up to `MOST` (32 MiB) while halving stranded
/// `free_in_layer_heaps_mb` tail waste compared to 64 MiB slabs.
/// Overridable via `LARP_CARD_HEAP_MB` (16..=128, power of two).
const SMALL_CARD_DEFAULT_HEAP: u64 = 32 << 20;
const SMALL_CARD: u64 = 10 << 30;

/// The heap size for a card of `dedicated` bytes of its own memory (0:
/// unknown).
/// (Upstream PR #5691.)
fn heap_size_for(dedicated: u64) -> u64 {
    if dedicated != 0 && dedicated < SMALL_CARD { SMALL_CARD_HEAP } else { HEAP }
}

/// The `Kind::Card` (DEFAULT VRAM) heap size for a card of `dedicated` bytes
/// of its own memory (0: unknown). Must stay `>= MOST` (32 MiB) so per-frame
/// RT scratch buffers stay placed instead of spilling to committed WDDM paging.
fn card_heap_size_for(dedicated: u64) -> u64 {
    if dedicated != 0 && dedicated < SMALL_CARD { SMALL_CARD_DEFAULT_HEAP } else { HEAP }
}

/// The heaps' size for the run, by the adapter's memory at the first heap.
/// (Upstream PR #5691.)
fn heap_size() -> u64 {
    static SIZE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    if let Some(&size) = SIZE.get() {
        return size;
    }
    // Before the host is made the default, not kept: each heap keeps its own size.
    let Some(host) = crate::host::host() else { return HEAP };
    *SIZE.get_or_init(|| heap_size_for(host.adapter_memory()))
}

/// The `Kind::Card` (DEFAULT VRAM) heap size for the run.
fn card_heap_size() -> u64 {
    static SIZE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    if let Some(&size) = SIZE.get() {
        return size;
    }
    if let Ok(raw) = std::env::var("LARP_CARD_HEAP_MB")
        && let Ok(mb) = raw.trim().parse::<u64>()
        && (16..=128).contains(&mb)
        && mb.is_power_of_two()
    {
        return *SIZE.get_or_init(|| {
            tracing::info!(heap_mb = mb, "heaps: Kind::Card heap size from LARP_CARD_HEAP_MB");
            mb << 20
        });
    }
    let Some(host) = crate::host::host() else { return HEAP };
    *SIZE.get_or_init(|| {
        let dedicated = host.adapter_memory();
        let bytes = card_heap_size_for(dedicated);
        tracing::info!(
            heap_mb = bytes >> 20,
            dedicated_mb = dedicated >> 20,
            "heaps: Kind::Card heap size selected"
        );
        bytes
    })
}

/// The `Kind::CardRtTransient` heap size for a card of `dedicated` bytes
/// (2 MiB on `< 10 GiB` GPUs matching `rt::TIGHT_SLAB`, else 4 MiB matching
/// `rt::SLAB`).
fn rt_transient_heap_size_for(dedicated: u64) -> u64 {
    if dedicated != 0 && dedicated < SMALL_CARD { 2 << 20 } else { FIXED_TILE_HEAP }
}

fn rt_transient_heap_size() -> u64 {
    static SIZE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    if let Some(&size) = SIZE.get() {
        return size;
    }
    let Some(host) = crate::host::host() else { return FIXED_TILE_HEAP };
    *SIZE.get_or_init(|| rt_transient_heap_size_for(host.adapter_memory()))
}

fn fixed_tile_heap_size() -> u64 {
    static SIZE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    if let Some(&size) = SIZE.get() {
        return size;
    }
    let Some(host) = crate::host::host() else { return FIXED_TILE_HEAP };
    let tight = host.adapter_memory() != 0 && host.adapter_memory() < SMALL_CARD;
    *SIZE.get_or_init(|| {
        bta6_hydration::vram::fixed_tile_heap_bytes_with(tight, bta6_hydration::vram::tight_tile_heaps_enabled())
    })
}

fn geom_tile_heap_size() -> u64 {
    static SIZE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    if let Some(&size) = SIZE.get() {
        return size;
    }
    let Some(host) = crate::host::host() else { return GEOM_TILE_HEAP };
    let tight = host.adapter_memory() != 0 && host.adapter_memory() < SMALL_CARD;
    *SIZE.get_or_init(|| {
        bta6_hydration::vram::geom_tile_heap_bytes_with(tight, bta6_hydration::vram::tight_tile_heaps_enabled())
    })
}

fn bind_scratch_heap_size() -> u64 {
    static SIZE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    if let Some(&size) = SIZE.get() {
        return size;
    }
    let Some(host) = crate::host::host() else {
        return bta6_hydration::vram::BIND_SCRATCH_HEAP_DEFAULT;
    };
    let tight = host.adapter_memory() != 0 && host.adapter_memory() < SMALL_CARD;
    *SIZE.get_or_init(|| bta6_hydration::vram::bind_scratch_heap_bytes_with(tight))
}

/// The size of a new heap of `kind`: [`fixed_tile_heap_size`] for RT tiles
/// (`2 MiB` on `<= 8 GB` cards, else `4 MiB`), [`geom_tile_heap_size`] for
/// geometry tiles (`4 MiB` on `<= 8 GB` cards, else `8 MiB`),
/// [`rt_transient_heap_size`] for transient RT BLAS slabs, [`bind_scratch_heap_size`]
/// for immortal per-list indirect scratch (`1 MiB` on `<= 8 GB`), [`card_heap_size`]
/// for `Kind::Card` (32 MiB on `< 10 GiB` GPUs), else [`heap_size`].
fn heap_size_of(kind: Kind) -> u64 {
    match kind {
        Kind::CardTilesFixed => fixed_tile_heap_size(),
        Kind::CardGeometryTiles => geom_tile_heap_size(),
        Kind::CardRtTransient => rt_transient_heap_size(),
        Kind::CardBindScratch => bind_scratch_heap_size(),
        Kind::Card => card_heap_size(),
        _ => heap_size(),
    }
}

impl Kind {
    /// Where its heaps lie, for `crate::hostmem`.
    fn place(self) -> crate::hostmem::Place {
        if self.on_card() { crate::hostmem::Place::Card } else { crate::hostmem::Place::Pc }
    }

    /// Whether its heaps are in the card's own memory.
    fn on_card(self) -> bool {
        matches!(
            self,
            Kind::Card
                | Kind::CardTilesFixed
                | Kind::CardGeometryTiles
                | Kind::CardRtTransient
                | Kind::CardBindScratch
        )
    }
}

struct Heap {
    heap: ID3D12Heap,
    /// Its size ([`heap_size_of`] its kind).
    size: u64,
    /// Free pieces: offset to length, none touching another.
    free: BTreeMap<u64, u64>,
    /// Their bytes.
    free_bytes: u64,
    /// When a DEFAULT or upload heap became completely free, cleared on reuse.
    empty_since: Option<u64>,
}

impl Heap {
    fn empty(&self) -> bool {
        self.free_bytes == self.size
    }
}

#[derive(Default)]
struct Pool {
    /// By number; `None`: released, the number free for the next heap made.
    heaps: Vec<Option<Heap>>,
    growth: Growth,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum Growth {
    #[default]
    Ready,
    RetryAfter(u64),
    Unsupported,
}

impl Growth {
    fn allowed(self, now: u64) -> bool {
        match self {
            Self::Ready => true,
            Self::RetryAfter(deadline) => now >= deadline,
            Self::Unsupported => false,
        }
    }

    fn failed(self, error: Option<HRESULT>, now: u64) -> Self {
        if self != Self::Unsupported && error == Some(HRESULT(crate::object::E_OUTOFMEMORY)) {
            Self::RetryAfter(now.saturating_add(1_000))
        } else {
            Self::Unsupported
        }
    }
}

// SAFETY: D3D12 heaps are free-threaded.
unsafe impl Send for Pool {}

static POOLS: Mutex<[Pool; KINDS]> = Mutex::new([const { Pool { heaps: Vec::new(), growth: Growth::Ready } }; KINDS]);

/// Buffers placed, buffers given back, pieces lost (a buffer that took no
/// private data), heaps released.
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn pools() -> std::sync::MutexGuard<'static, [Pool; KINDS]> {
    POOLS.lock().unwrap_or_else(|e| e.into_inner())
}

// Adapted from iPixzl/larp's upload burst handling. Keep VODKA's
// five independent heap kinds, variable sizes and card pressure policy.
static GROWTH: [Mutex<()>; KINDS] = [const { Mutex::new(()) }; KINDS];
const UPLOAD_LIMIT: usize = 3;
const UPLOAD_IDLE_MS: u64 = 4_000;
static PRESSURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn needs_room(pool: &Pool) -> bool {
    pool.growth == Growth::Ready && !PRESSURE.load(Ordering::Relaxed)
        && pool.heaps.iter().flatten().flat_map(|h| h.free.values()).map(|n| n / MOST).sum::<u64>() < 2
}

fn request_growth(device: &ID3D12Device) {
    use std::sync::{OnceLock, mpsc};
    static WORKER: OnceLock<Option<mpsc::SyncSender<()>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(1);
        let device = device.clone();
        let work = move || {
            while rx.recv().is_ok() {
                let _growth = GROWTH[Kind::Upload as usize].lock().unwrap_or_else(|e| e.into_inner());
                let needed = needs_room(&pools()[Kind::Upload as usize]);
                if needed {
                    let _ = grow(&device, Kind::Upload, 0);
                }
            }
        };
        std::thread::Builder::new().name("larp-upload-heaps".into()).spawn(work).ok().map(|_| tx)
    });
    if let Some(tx) = worker {
        let _ = tx.try_send(());
    }
}

fn trim_upload(empty: usize, since: Option<u64>, now: u64, pressure: bool) -> bool {
    pressure || (empty > 1 && since.is_some_and(|t| now.saturating_sub(t) >= UPLOAD_IDLE_MS))
}

/// Trim one cold spare per tick, or all empty uploads under memory pressure.
/// Freeing a heap can enter the driver, so release after unlocking the table.
pub(crate) fn second() {
    crate::emptypages::second(crate::host::available_physical_ram());
    if !crate::perf_flags::upload_heap_retain() && !crate::perf_flags::heap_grow_one() {
        return;
    }
    let pressure = crate::host::host().and_then(|h| h.video_memory())
        .is_some_and(|[_, _, budget, used]| budget > 0 && used > budget / 4 * 3);
    PRESSURE.store(pressure, Ordering::Relaxed);
    if !crate::perf_flags::upload_heap_retain() {
        return;
    }
    let now = crate::host::now_ms();
    let mut retired = Vec::new();
    {
        let mut pools = pools();
        let pool = &mut pools[Kind::Upload as usize];
        let empty = pool.heaps.iter().flatten().filter(|h| h.empty()).count();
        for slot in &mut pool.heaps {
            if slot.as_ref().is_some_and(|h| h.empty() && trim_upload(empty, h.empty_since, now, pressure)) {
                retired.extend(slot.take());
                if !pressure {
                    break;
                }
            }
        }
    }
    if !retired.is_empty() {
        retire_uploads(retired);
    }
}

/// Releasing a 128 MiB heap may block in the driver. Keep the sweep off the
/// presentation thread, with a bounded backlog and a synchronous fallback.
fn retire_uploads(heaps: Vec<Heap>) {
    use std::sync::{OnceLock, mpsc};
    static REAPER: OnceLock<Option<mpsc::SyncSender<Vec<Heap>>>> = OnceLock::new();
    let release_all = |batch: Vec<Heap>| {
        for heap in batch {
            release(Kind::Upload, Some(heap));
        }
    };
    let worker = REAPER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("larp-upload-release".into())
            .spawn(move || rx.into_iter().for_each(release_all)).ok().map(|_| tx)
    });
    match worker {
        Some(tx) => match tx.try_send(heaps) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(batch) | mpsc::TrySendError::Disconnected(batch)) => release_all(batch),
        },
        None => release_all(heaps),
    }
}

/// A piece of `len` bytes of a heap of `kind`: the heap, its number and the
/// offset. Taken from the fullest heap with a free piece that long (module
/// comment, "Heaps go back"), first fit within it; a heap is made when none
/// has room.
///
/// `POOLS` protects the table only: the heap is made outside the pool lock, so
/// that a creation (a driver call of 128 MiB) never holds up the buffers the
/// host gives back ([`put_back`]) or another take that finds room. The made
/// heap is then installed under the lock, in a free number looked for again
/// (one may have been released meanwhile), with its first piece cut from it.
/// A heap is in `POOLS` only once installed, so nothing cuts from it or
/// releases it before. Only misses serialize, and only within the same kind.
#[track_caller]
fn take(device: &ID3D12Device, kind: Kind, len: u64) -> Option<(ID3D12Heap, usize, u64)> {
    let one = crate::perf_flags::heap_grow_one();
    let mut growth = None;
    loop {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        let fullest = pool
            .heaps
            .iter()
            .enumerate()
            .filter_map(|(i, h)| {
                let h = h.as_ref()?;
                let (&at, &n) = h.free.iter().find(|&(_, &n)| n >= len)?;
                Some((h.free_bytes, i, at, n))
            })
            .min_by_key(|&(free, ..)| free);
        if let Some((_, i, at, n)) = fullest
            && let Some(h) = pool.heaps[i].as_mut()
        {
            h.free.remove(&at);
            if n > len {
                h.free.insert(at + len, n - len);
            }
            h.free_bytes -= len;
            h.empty_since = None;
            let result = (h.heap.clone(), i, at);
            let ahead = one && kind == Kind::Upload && len >= MOST / 2 && needs_room(pool);
            drop(pools);
            if ahead {
                request_growth(device);
            }
            return Some(result);
        }
        if pool.growth != Growth::Ready && !pool.growth.allowed(crate::host::now_ms()) {
            return None;
        }
        if !one || growth.is_some() {
            break;
        }
        // Recheck after waiting. Another allocator may have installed a
        // heap or the GPU may have finished using a piece in the meantime.
        drop(pools);
        growth = Some(GROWTH[kind as usize].lock().unwrap_or_else(|e| e.into_inner()));
    }
    let made = grow(device, kind, len)?;
    drop(growth);
    if one && kind == Kind::Upload && len >= MOST / 2 && heap_size_of(kind) - len < 2 * MOST {
        request_growth(device);
    }
    Some(made)
}

// A zero reservation installs a whole spare. Failure to make a speculative
// heap must never blacklist normal allocations.
fn grow(device: &ID3D12Device, kind: Kind, len: u64) -> Option<(ID3D12Heap, usize, u64)> {
    let size = heap_size_of(kind);
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: size,
        Properties: match kind {
            Kind::Card
            | Kind::CardTilesFixed
            | Kind::CardGeometryTiles
            | Kind::CardRtTransient
            | Kind::CardBindScratch => {
                D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }
            }
            Kind::Upload => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() },
            Kind::ReadBack => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
            Kind::Shared => D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_CUSTOM,
                CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
                MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                ..Default::default()
            },
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { device.CreateHeap(&desc, &mut heap) };
    let error = made.as_ref().err().map(|e| e.code());
    let Some(heap) = made.ok().and(heap) else {
        if len == 0 {
            return None;
        }
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        let previous = pool.growth;
        pool.growth = previous.failed(error, crate::host::now_ms());
        let state = pool.growth;
        drop(pools);
        if previous == Growth::Ready || (previous != state && state == Growth::Unsupported) {
            tracing::warn!(kind = kind as usize, ?error, ?state, "heap growth failed, falling back to committed buffers");
        }
        return None;
    };
    crate::made::at("heap of placed buffers", size);
    crate::hostmem::heap_of_pieces(kind.place(), size);
    crate::host::name(&heap, || "a heap of placed buffers".into());
    let mut free = BTreeMap::new();
    if size > len {
        free.insert(len, size - len);
    }
    let made = Heap { heap: heap.clone(), size, free, free_bytes: size - len, empty_since: (len == 0).then(crate::host::now_ms) };
    let mut pools = pools();
    let pool = &mut pools[kind as usize];
    if len != 0 && matches!(pool.growth, Growth::RetryAfter(_)) {
        pool.growth = Growth::Ready;
    }
    let number = match pool.heaps.iter().position(Option::is_none) {
        Some(i) => {
            pool.heaps[i] = Some(made);
            i
        }
        None => {
            pool.heaps.push(Some(made));
            pool.heaps.len() - 1
        }
    };
    Some((heap, number, 0))
}

/// Gives a placed buffer's piece back ([`put_back`]), counted.
fn give(kind: Kind, heap: usize, at: u64, len: u64) {
    put_back(kind, heap, at, len);
    COUNT[1].fetch_add(1, Ordering::Relaxed);
}

/// A piece free again: joined with the free pieces beside it. A heap it
/// leaves empty is released unless it is its kind's spare (module comment,
/// "Heaps go back").
fn put_back(kind: Kind, heap: usize, mut at: u64, mut len: u64) {
    let retain = kind == Kind::Upload && crate::perf_flags::upload_heap_retain();
    let released = {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        let Some(Some(h)) = pool.heaps.get_mut(heap) else { return };
        h.free_bytes += len;
        if let Some((&before, &n)) = h.free.range(..at).next_back()
            && before + n == at
        {
            h.free.remove(&before);
            at = before;
            len += n;
        }
        if let Some(&n) = h.free.get(&(at + len)) {
            h.free.remove(&(at + len));
            len += n;
        }
        h.free.insert(at, len);
        if !h.empty() {
            return;
        }
        if kind.on_card() || retain {
            h.empty_since = Some(crate::host::now_ms());
        }
        if retain && pool.heaps.iter().flatten().filter(|h| h.empty()).count() <= UPLOAD_LIMIT {
            return;
        }
        if pool.heaps.iter().enumerate().any(|(i, h)| i != heap && h.as_ref().is_some_and(Heap::empty)) {
            pool.heaps[heap].take()
        } else {
            None
        }
    };
    // Dropped outside the lock: the host's release of the heap.
    release(kind, released);
}

fn release(kind: Kind, released: Option<Heap>) {
    if let Some(h) = released {
        crate::hostmem::heap_of_pieces_gone(kind.place(), h.size);
        COUNT[3].fetch_add(1, Ordering::Relaxed);
        drop(h);
    }
}

fn spare_idle_for(empty_since: Option<u64>, now: u64, idle_ms: u64) -> bool {
    empty_since.is_some_and(|since| now.saturating_sub(since) >= idle_ms)
}

#[cfg(test)]
fn spare_idle(empty_since: Option<u64>, now: u64) -> bool {
    spare_idle_for(empty_since, now, SPARE_IDLE_MS)
}

/// Releases cold, fully empty card DEFAULT heaps (`Kind::Card` and
/// `Kind::CardTilesFixed`) under local memory pressure, and releases the active
/// `ownedslab` tail handle when card VRAM exceeds target.
pub(crate) fn trim_idle_card_spare() {
    let Some(f) = crate::cardmem::figures() else { return };
    let draining = crate::cardmem::is_draining();
    if !draining && (!crate::cardmem::tight_budget() || f.used < f.target()) {
        return;
    }
    let severe = draining || f.used > f.target().saturating_add(128 << 20);
    let idle_ms = if draining {
        0
    } else if severe {
        SPARE_IDLE_OVER_MS
    } else {
        SPARE_IDLE_MS
    };
    let now = crate::host::now_ms();
    let mut released: Vec<(Kind, Heap)> = Vec::new();
    {
        let mut pools = pools();
        for kind in [
            Kind::Card,
            Kind::CardTilesFixed,
            Kind::CardGeometryTiles,
            Kind::CardRtTransient,
            Kind::CardBindScratch,
        ] {
            for slot in &mut pools[kind as usize].heaps {
                if slot.as_ref().is_some_and(|h| h.empty() && spare_idle_for(h.empty_since, now, idle_ms)) {
                    if let Some(h) = slot.take() {
                        released.push((kind, h));
                    }
                    if !severe {
                        break;
                    }
                }
            }
        }
    }
    for (kind, h) in released {
        release(kind, Some(h));
    }
    if severe
        && bta6_hydration::owned_slab::should_drop_partial_slab(
            f.used,
            f.target(),
            bta6_hydration::owned_slab::owned_slab_v2_enabled(),
        )
    {
        crate::ownedslab::drop_current_under_pressure();
    }
}

/// Diagnostic breakdown of card-side layer heaps: `(label, live_heaps, total_mb, free_mb)`
/// for each on-card heap kind (read only on the 10-30 s `hostmem` telemetry line).
pub(crate) fn card_free_breakdown() -> [(&'static str, usize, u64, u64); 5] {
    let pools = pools();
    let stat = |label: &'static str, kind: Kind| {
        let mut count = 0usize;
        let mut total = 0u64;
        let mut free = 0u64;
        for h in pools[kind as usize].heaps.iter().flatten() {
            count += 1;
            total += h.size;
            free += h.free_bytes;
        }
        (label, count, total >> 20, free >> 20)
    };
    [
        stat("Card", Kind::Card),
        stat("Fixed", Kind::CardTilesFixed),
        stat("Geom", Kind::CardGeometryTiles),
        stat("RtTrans", Kind::CardRtTransient),
        stat("BindS", Kind::CardBindScratch),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_memory_pressure_does_not_disable_a_pool_for_the_session() {
        let oom = Some(HRESULT(crate::object::E_OUTOFMEMORY));
        let cooling = Growth::Ready.failed(oom, 100);
        assert!(!cooling.allowed(1099));
        assert!(cooling.allowed(1100));
        let unsupported = cooling.failed(None, 1100);
        assert!(!unsupported.allowed(u64::MAX));
        assert_eq!(unsupported.failed(oom, 1200), Growth::Unsupported);
    }

    #[test]
    fn upload_bursts_hold_spares_only_while_useful() {
        assert!(!trim_upload(2, Some(20), UPLOAD_IDLE_MS + 19, false));
        assert!(trim_upload(2, Some(20), UPLOAD_IDLE_MS + 20, false));
        assert!(!trim_upload(1, Some(20), UPLOAD_IDLE_MS + 20, false));
        assert!(trim_upload(1, Some(20), 20, true));
    }

    #[test]
    fn trim_requires_a_continuously_empty_spare() {
        assert!(!spare_idle(None, 20_000));
        assert!(!spare_idle(Some(1_000), 999));
        assert!(!spare_idle(Some(1_000), 1_000 + SPARE_IDLE_MS - 1));
        assert!(spare_idle(Some(1_000), 1_000 + SPARE_IDLE_MS));
        assert!(!spare_idle(Some(6_001), 6_001));
    }

    #[test]
    fn fixed_chunks_have_small_card_heaps_of_their_own() {
        assert!(
            Kind::CardTilesFixed.on_card()
                && Kind::CardGeometryTiles.on_card()
                && Kind::CardRtTransient.on_card()
                && Kind::CardBindScratch.on_card()
                && Kind::Card.on_card()
        );
        assert!(!Kind::Upload.on_card() && !Kind::ReadBack.on_card() && !Kind::Shared.on_card());
        assert!(matches!(Kind::CardTilesFixed.place(), crate::hostmem::Place::Card));
        assert!(matches!(Kind::CardGeometryTiles.place(), crate::hostmem::Place::Card));
        assert!(matches!(Kind::CardRtTransient.place(), crate::hostmem::Place::Card));
        assert!(matches!(Kind::CardBindScratch.place(), crate::hostmem::Place::Card));
        assert_eq!(Kind::CardBindScratch as usize, KINDS - 1);
        assert_eq!(heap_size_of(Kind::CardTilesFixed), fixed_tile_heap_size());
        assert_eq!(heap_size_of(Kind::CardGeometryTiles), geom_tile_heap_size());
        assert_eq!(heap_size_of(Kind::CardRtTransient), rt_transient_heap_size());
        assert_eq!(heap_size_of(Kind::CardBindScratch), bind_scratch_heap_size());
        assert_eq!(rt_transient_heap_size_for(8 << 30), 2 << 20);
        assert_eq!(rt_transient_heap_size_for(12 << 30), FIXED_TILE_HEAP);
        assert_eq!(heap_size_of(Kind::Card), card_heap_size());
        assert_eq!(heap_size_of(Kind::Upload), heap_size());
        // (Upstream PR #5691: HEAP on a large card, SMALL_CARD_HEAP under 10 GiB.)
        assert!(heap_size() == HEAP || heap_size() == SMALL_CARD_HEAP);
        assert!(card_heap_size() == HEAP || card_heap_size() == SMALL_CARD_DEFAULT_HEAP);
        // The fixed chunks (a structure's 64 KiB tile, the positions' pool's 1 MiB) fit,
        // several of the largest to a heap.
        assert!(FIXED_TILE_HEAP < HEAP && FIXED_TILE_HEAP.is_multiple_of(STEP));
        assert!(FIXED_TILE_HEAP >= 4 * (1 << 20));
        assert!(GEOM_TILE_HEAP < HEAP && GEOM_TILE_HEAP.is_multiple_of(STEP));
        assert_eq!(fixed_kind_with(Kind::Card, crate::hostmem::Pool::RayTracing, 1 << 20, true), Kind::CardTilesFixed);
        assert_eq!(fixed_kind_with(Kind::Card, crate::hostmem::Pool::RayTracing, 64 << 10, true), Kind::CardTilesFixed);
        // Geometry chunks up to GEOM_TILE_HEAP isolate into CardGeometryTiles when enabled,
        // and fall back to Kind::Card when disabled or larger than GEOM_TILE_HEAP.
        assert_eq!(fixed_kind_with(Kind::Card, crate::hostmem::Pool::Geometry, 2 << 20, true), Kind::CardGeometryTiles);
        assert_eq!(fixed_kind_with(Kind::Card, crate::hostmem::Pool::Geometry, 4 << 20, true), Kind::CardGeometryTiles);
        assert_eq!(fixed_kind_with(Kind::Card, crate::hostmem::Pool::Geometry, 2 << 20, false), Kind::Card);
        assert_eq!(fixed_kind_with(Kind::Card, crate::hostmem::Pool::Geometry, 16 << 20, true), Kind::Card);
        assert_eq!(fixed_kind_with(Kind::Card, crate::hostmem::Pool::RayTracing, 8 << 20, true), Kind::Card);
        assert_eq!(fixed_kind_with(Kind::Upload, crate::hostmem::Pool::RayTracing, 1 << 20, true), Kind::Upload);
    }

    #[test]
    fn small_cards_get_smaller_buffer_heaps_that_still_hold_the_largest_buffer() {
        // (Upstream PR #5691.)
        assert_eq!(heap_size_for(6 << 30), SMALL_CARD_HEAP);
        assert_eq!(heap_size_for(12 << 30), HEAP);
        assert_eq!(heap_size_for(0), HEAP);
        assert!(SMALL_CARD_HEAP >= 2 * MOST);
        assert_eq!(SMALL_CARD_HEAP % STEP, 0);
        // Tight-VRAM Kind::Card heaps use 32 MiB slabs (still >= MOST) to halve tail waste.
        assert_eq!(card_heap_size_for(8 << 30), SMALL_CARD_DEFAULT_HEAP);
        assert_eq!(card_heap_size_for(12 << 30), HEAP);
        assert_eq!(card_heap_size_for(0), HEAP);
        assert!(SMALL_CARD_DEFAULT_HEAP >= MOST);
        assert_eq!(SMALL_CARD_DEFAULT_HEAP % STEP, 0);
    }

    #[test]
    fn severe_pressure_trims_empty_spares_after_one_second() {
        assert!(!spare_idle_for(Some(1_000), 1_999, SPARE_IDLE_OVER_MS));
        assert!(spare_idle_for(Some(1_000), 2_000, SPARE_IDLE_OVER_MS));
        assert!(!spare_idle_for(None, 10_000, SPARE_IDLE_OVER_MS));
    }
}

/// The piece a placed buffer lies in, given back when the host destroys the
/// buffer: private data of the buffer, a minimal COM object (its first
/// field the table of `IUnknown`'s three methods). Its bytes are counted in
/// `pool` (`crate::hostmem`) while it is taken.
#[repr(C)]
struct Piece {
    methods: &'static Methods,
    refs: AtomicU32,
    pool: crate::hostmem::Pool,
    kind: Kind,
    heap: usize,
    at: u64,
    len: u64,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Piece::query, add_ref: Piece::add_ref, release: Piece::release };

/// The key of a [`Piece`] in a buffer's private data.
const KEY: GUID = GUID::from_u128(0x8f3a_2c51_6d0b_4e7a_9c14_5b2e_71d8_a6f3);

impl Piece {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: the caller's pointers; `this` is a live `Piece`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Piece::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        unsafe { &*this.cast::<Piece>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        let left = unsafe { &*this.cast::<Piece>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // SAFETY: the last reference: made by `Box::into_raw` in `buffer`.
            let piece = unsafe { Box::from_raw(this.cast::<Piece>()) };
            crate::hostmem::piece_back(piece.pool, piece.kind.place(), piece.len);
            give(piece.kind, piece.heap, piece.at, piece.len);
        }
        left
    }
}

/// A buffer of `size` bytes of `kind` for `pool`, placed in a heap of ours,
/// starting in `state` with `flags`; `None` where it is too large for one
/// or no heap can be made (the caller makes a committed one, as before).
/// Its bytes are not zeroed.
#[track_caller]
pub(crate) fn buffer(
    device: &ID3D12Device,
    kind: Kind,
    pool: crate::hostmem::Pool,
    size: u64,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Option<ID3D12Resource> {
    let len = size.max(1).next_multiple_of(STEP);
    if len > MOST.min(heap_size_of(kind)) {
        return None;
    }
    let (heap, number, at) = take(device, kind, len)?;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a heap of ours and a piece of it nothing else lies in.
    let placed = unsafe { device.CreatePlacedResource(&heap, at, &desc, state, None, &mut made) };
    let Some(buffer) = placed.as_ref().ok().and(made) else {
        give(kind, number, at, len);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = ?placed.err(),
                size,
                kind = kind as usize,
                "a buffer could not be placed in a heap of ours: committed instead (said once)"
            );
        });
        return None;
    };
    let piece = Box::into_raw(Box::new(Piece {
        methods: &METHODS,
        refs: AtomicU32::new(1),
        pool,
        kind,
        heap: number,
        at,
        len,
    }));
    // SAFETY: a COM object of ours, its first field its method table; the
    // `IUnknown` made here owns the reference it was made with.
    let unknown = unsafe { IUnknown::from_raw(piece.cast()) };
    // SAFETY: a plain call on a live buffer; the host takes a reference of
    // its own, and releases it when it destroys the buffer.
    if unsafe { buffer.SetPrivateDataInterface(&KEY, &unknown) }.is_err() {
        // The piece is given back when `unknown` goes, right here: keep it
        // out of the heap instead, so that nothing else is placed in it
        // while this buffer lives.
        std::mem::forget(unknown);
        COUNT[2].fetch_add(1, Ordering::Relaxed);
    }
    // Counted while taken; a lost piece stays counted, as it stays taken.
    crate::hostmem::piece(pool, kind.place(), len);
    COUNT[0].fetch_add(1, Ordering::Relaxed);
    Some(buffer)
}

/// A piece of a heap of ours with no buffer placed in it: memory that tiles of a reserved
/// resource are mapped to (`crate::sparse`). Counted in its pool (`crate::hostmem`) while it is
/// held, and given back when it is dropped: its holder drops it only once no tile is mapped to
/// it and no submission that may use it is running, so a piece is never another buffer's while
/// the card may reach it through a mapping.
/// A piece that was one buffer's is another's only in a later submission: D3D12 needs no
/// aliasing barrier there ("the synchronization definition of ExecuteCommandLists is equivalent
/// to an aliasing barrier", `CreatePlacedResource`), and a buffer needs no initialization.
pub(crate) struct Tiles {
    heap: ID3D12Heap,
    number: usize,
    at: u64,
    len: u64,
    kind: Kind,
    pool: crate::hostmem::Pool,
}

// SAFETY: D3D12 heaps are free-threaded.
unsafe impl Send for Tiles {}
// SAFETY: as above.
unsafe impl Sync for Tiles {}

impl Tiles {
    /// The heap it lies in.
    pub(crate) fn heap(&self) -> &ID3D12Heap {
        &self.heap
    }

    /// Its offset in the heap, in bytes (on 64 KiB, a tile's size).
    pub(crate) fn at(&self) -> u64 {
        self.at
    }
}

impl Drop for Tiles {
    fn drop(&mut self) {
        crate::hostmem::piece_back(self.pool, self.kind.place(), self.len);
        put_back(self.kind, self.number, self.at, self.len);
    }
}

/// A piece of `len` bytes (whole 64 KiB tiles, at most the largest piece a buffer is cut from)
/// of a heap of `kind` for `pool`, with no buffer in it; `None` where it is larger or no heap
/// has room and none can be made.
pub(crate) fn tiles(device: &ID3D12Device, kind: Kind, pool: crate::hostmem::Pool, len: u64) -> Option<Tiles> {
    if len == 0 || !len.is_multiple_of(STEP) || len > MOST {
        return None;
    }
    let kind = fixed_kind(kind, pool, len);
    let (heap, number, at) = take(device, kind, len)?;
    crate::hostmem::piece(pool, kind.place(), len);
    Some(Tiles { heap, number, at, len, kind, pool })
}

/// The kind a chunk of `len` bytes for `pool` asked of `kind` is taken from:
/// ray tracing chunks go to [`Kind::CardTilesFixed`] ([`FIXED_TILE_HEAP`]),
/// and streamed geometry chunks go to [`Kind::CardGeometryTiles`]
/// ([`GEOM_TILE_HEAP`]) when `LARP_GEOM_FIXED_HEAP` is enabled.
fn fixed_kind_with_limits(
    kind: Kind,
    pool: crate::hostmem::Pool,
    len: u64,
    geom_isolated: bool,
    fixed_limit: u64,
    geom_limit: u64,
) -> Kind {
    match kind {
        Kind::Card if matches!(pool, crate::hostmem::Pool::RayTracing) && len <= fixed_limit => {
            Kind::CardTilesFixed
        }
        Kind::Card if geom_isolated && matches!(pool, crate::hostmem::Pool::Geometry) && len <= geom_limit => {
            Kind::CardGeometryTiles
        }
        kind => kind,
    }
}

#[cfg(test)]
fn fixed_kind_with(kind: Kind, pool: crate::hostmem::Pool, len: u64, geom_isolated: bool) -> Kind {
    fixed_kind_with_limits(kind, pool, len, geom_isolated, FIXED_TILE_HEAP, GEOM_TILE_HEAP)
}

fn fixed_kind(kind: Kind, pool: crate::hostmem::Pool, len: u64) -> Kind {
    fixed_kind_with_limits(
        kind,
        pool,
        len,
        geom_fixed_heap_enabled(),
        fixed_tile_heap_size(),
        geom_tile_heap_size(),
    )
}

/// For the line of `crate::made`: buffers placed and given back since the
/// start, pieces lost, heaps held, heaps released since the start.
pub(crate) fn counts() -> [u64; 5] {
    let heaps = pools().iter().map(|p| p.heaps.iter().flatten().count() as u64).sum();
    [
        COUNT[0].load(Ordering::Relaxed),
        COUNT[1].load(Ordering::Relaxed),
        COUNT[2].load(Ordering::Relaxed),
        heaps,
        COUNT[3].load(Ordering::Relaxed),
    ]
}
