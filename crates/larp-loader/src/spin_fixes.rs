//! Spin, contention, and frame-heap allocator fixes for retail build `1.0.2.1`.
//!
//! Each patch compares its exact anchor bytes before writing and is skipped
//! cleanly if the binary differs. Opt out globally via `LARP_SPIN_FIXES=0`.
//!
//! 1. **`sysCriticalSectionToken::Lock` (`+0x4B8A..+0x4BAB`):** replaces the
//!    blind `lock cmpxchg` spin phase with a test-and-test-and-set (TTAS) loop
//!    that reads the owner word before attempting an exclusive atomic exchange,
//!    pauses inline (`rep nop`), and caps spinning at [`CRITICAL_SPIN_CAP`]
//!    iterations before falling into the title's slow wait (`+0x4BAB`).
//!    Preserves the `+0x4B40` entry prologue untouched so native input hooks
//!    (`native_actions.rs`) and ASI mods stay 100% compatible.
//! 2. **2048-slot MPMC job queue pop (`+0x4D9_DA60`):** rewrites the 80-byte
//!    leaf in place (body + `int3` padding) to execute `pause` before retrying
//!    on an unready slot or lost CAS.
//! 3. **`g_frameheap` bump allocator (`+0x3_1E30`):** replaces two 64-bit `div`
//!    loops per allocation with power-of-two / `0x30` fast-path LCM arithmetic,
//!    per-thread 8 KiB bump pieces for small (`<= 1024 B`) allocations (reset
//!    via [`notify_frameheap_flip`] from BTA6's existing `heap_events` flip
//!    hook without double-detouring `+0x267_84B0`), and an atomic bump loop
//!    falling back cleanly to the original allocator when full or unusual.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Maximum TTAS spin iterations before falling back to the title's slow wait.
pub const CRITICAL_SPIN_CAP: u32 = 1024;

/// Owner word of an unlocked `sysCriticalSectionToken`.
const CS_FREE: u64 = 0xFFFF_FFFF_0000_0000;

const CRITICAL_SPIN_AT: usize = 0x4B8A;
/// `test ebp, ebp; je slow; movabs r14, FREE; spin: mov rax, r14;
///  lock cmpxchg [rsi], r15; je acquired; call pause; dec ebp; jne spin`.
const CRITICAL_SPIN: [u8; 33] = [
    0x85, 0xED, 0x74, 0x1D, 0x49, 0xBE, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x4C,
    0x89, 0xF0, 0xF0, 0x4C, 0x0F, 0xB1, 0x3E, 0x74, 0x3D, 0xE8, 0x79, 0x6A, 0xF4, 0x04, 0xFF,
    0xCD, 0x75, 0xED,
];
const CRITICAL_SLOW: usize = 0x4BAB;
const CRITICAL_ACQUIRED: usize = 0x4BDF;
const CRITICAL_SLOW_HEAD: [u8; 13] = [
    0x49, 0xBE, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x4C, 0x39, 0xF3,
];
const CRITICAL_ACQUIRED_CODE: [u8; 7] = [0xC7, 0x46, 0x10, 0x01, 0x00, 0x00, 0x00];

const MPMC_POP_AT: usize = 0x4D9_DA60;
const MPMC_POP: [u8; 80] = [
    0x8B, 0x41, 0x04, 0x41, 0x89, 0xC0, 0x89, 0xC2, 0x41, 0x81, 0xE0, 0xFF, 0x07, 0x00, 0x00, 0x8D,
    0x42, 0x01, 0x46, 0x8B, 0x4C, 0x81, 0x08, 0x41, 0x39, 0xC1, 0x75, 0x20, 0x89, 0xD0, 0xF0, 0x44,
    0x0F, 0xB1, 0x49, 0x04, 0x39, 0xC2, 0x75, 0xDB, 0x4A, 0x8B, 0x84, 0xC1, 0x08, 0x20, 0x00, 0x00,
    0x81, 0xC2, 0x00, 0x08, 0x00, 0x00, 0x42, 0x89, 0x54, 0x81, 0x08, 0xC3, 0x79, 0xC2, 0x31, 0xC0,
    0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
];
const MPMC_POP_PAUSED: [u8; 80] = [
    0x8B, 0x41, 0x04, 0x41, 0x89, 0xC0, 0x89, 0xC2, 0x41, 0x81, 0xE0, 0xFF, 0x07, 0x00, 0x00, 0x8D,
    0x42, 0x01, 0x46, 0x8B, 0x4C, 0x81, 0x08, 0x41, 0x39, 0xC1, 0x75, 0x20, 0x89, 0xD0, 0xF0, 0x44,
    0x0F, 0xB1, 0x49, 0x04, 0x39, 0xC2, 0x75, 0x1A, 0x4A, 0x8B, 0x84, 0xC1, 0x08, 0x20, 0x00, 0x00,
    0x81, 0xC2, 0x00, 0x08, 0x00, 0x00, 0x42, 0x89, 0x54, 0x81, 0x08, 0xC3, 0x78, 0x08, 0xF3, 0x90,
    0xEB, 0xBE, 0xF3, 0x90, 0xEB, 0xBD, 0x31, 0xC0, 0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
];

const FRAMEHEAP_AT: usize = 0x3_1E30;
const FRAMEHEAP_ENTRY: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38,
];
const FRAMEHEAP_LEAS: [(usize, [u8; 7], usize); 5] = [
    (0x3_1E45, [0x48, 0x8D, 0x15, 0x74, 0x67, 0x1D, 0x06], 0x620_85C0),
    (0x3_1EB2, [0x48, 0x8D, 0x0D, 0xE7, 0xC3, 0x77, 0x07], 0x77A_E2A0),
    (0x3_1EB9, [0x48, 0x8D, 0x35, 0x50, 0xC4, 0x77, 0x07], 0x77A_E310),
    (0x3_1ECE, [0x48, 0x8D, 0x0D, 0xFB, 0xC2, 0x77, 0x07], 0x77A_E1D0),
    (0x3_1EE0, [0x48, 0x8D, 0x05, 0x59, 0xC4, 0x77, 0x07], 0x77A_E340),
];
const FRAMEHEAP_BUFFER_STRIDE: usize = 0x18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Placed,
    Differs,
    Failed(&'static str),
}

/// Global kill-switch (`LARP_SPIN_FIXES=0` disables all spin fixes).
fn enabled_from(raw: Option<&str>) -> bool {
    !matches!(
        raw.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("0" | "off" | "false" | "no")
    )
}

fn opt_in_from(raw: Option<&str>) -> bool {
    matches!(
        raw.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("1" | "on" | "true" | "yes")
    )
}

fn enabled() -> bool {
    enabled_from(std::env::var("LARP_SPIN_FIXES").ok().as_deref())
}

/// Opt-in (`LARP_SPIN_TTAS=1`, default OFF on Windows): empirical 16t A/B on
/// Windows 11 (`w9b2_16t` vs `w9b2_spin0`) showed clamping Xbox spin counts to
/// 1024 pushes hot RAGE locks into Windows kernel waits (-4.6 FPS vs stock),
/// unlike Linux/Wine futexes. Keep opt-in for Wine/Proton or targeted testing.
fn ttas_enabled() -> bool {
    opt_in_from(std::env::var("LARP_SPIN_TTAS").ok().as_deref())
}

fn mpmc_enabled() -> bool {
    enabled_from(std::env::var("LARP_SPIN_MPMC").ok().as_deref())
}

fn frameheap_enabled() -> bool {
    enabled_from(std::env::var("LARP_SPIN_FRAMEHEAP").ok().as_deref())
}

/// Opt-in (`LARP_SPIN_FRAMEHEAP_SLABS=1`, default OFF): 8 KiB per-thread slabs
/// fragment `g_frameheap` across 2x as many 64 KiB `LARP_HEAP_DIRECT` stripes
/// (raising in-flight stripe fallbacks from ~10 MB to ~23 MB/frame). Leaving
/// slabs off keeps the div-free LCM + atomic bump speedup with zero stripe bloat.
fn frameheap_slabs_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| opt_in_from(std::env::var("LARP_SPIN_FRAMEHEAP_SLABS").ok().as_deref()))
}

fn critical_spin_stub(base: usize) -> Vec<u8> {
    let mut code = vec![0x85, 0xED, 0x74, 0x00]; // test ebp, ebp; jz exhausted
    let to_exhausted = code.len() - 1;
    code.push(0xB8); // mov eax, CAP
    code.extend(CRITICAL_SPIN_CAP.to_le_bytes());
    code.extend([0x39, 0xC5, 0x0F, 0x47, 0xE8]); // cmp ebp, eax; cmova ebp, eax
    code.extend([0x49, 0xBE]); // movabs r14, FREE
    code.extend(CS_FREE.to_le_bytes());
    let spin = code.len();
    code.extend([0x48, 0x8B, 0x06]); // mov rax, [rsi]
    code.extend([0x4C, 0x39, 0xF0, 0x75, 0x07]); // cmp rax, r14; jne pause
    code.extend([0xF0, 0x4C, 0x0F, 0xB1, 0x3E]); // lock cmpxchg [rsi], r15
    code.extend([0x74, 0x00]); // je acquired
    let to_acquired = code.len() - 1;
    code.extend([0xF3, 0x90, 0xFF, 0xCD, 0x75]); // pause; dec ebp; jnz spin
    code.push((spin as isize - (code.len() + 1) as isize) as i8 as u8);
    let exhausted = code.len();
    code.extend(crate::absolute_jump(base + CRITICAL_SLOW));
    let acquired = code.len();
    code.extend(crate::absolute_jump(base + CRITICAL_ACQUIRED));
    code[to_exhausted] = (exhausted - (to_exhausted + 1)) as u8;
    code[to_acquired] = (acquired - (to_acquired + 1)) as u8;
    code
}

fn lea_target(at: usize, lea: &[u8; 7]) -> usize {
    let displacement = i32::from_le_bytes([lea[3], lea[4], lea[5], lea[6]]);
    (at + lea.len()).wrapping_add_signed(displacement as isize)
}

/// # Safety
/// `base..base + size` must be readable mapped image memory.
unsafe fn holds(base: usize, size: usize, rva: usize, expected: &[u8]) -> bool {
    rva.checked_add(expected.len()).is_some_and(|end| end <= size)
        // SAFETY: checked within mapped `[base, base + size)`.
        && unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) } == expected
}

/// Advances the per-thread `g_frameheap` slab epoch when the title flips its
/// frame heaps. Called from `apps/larp/src/heap_events.rs::flipping` so BTA6
/// keeps a single detour on `+0x267_84B0`.
#[inline]
pub fn notify_frameheap_flip() {
    frameheap::notify_flip();
}

/// Installs the retail `1.0.2.1` CPU spin/contention fixes unless opted out via
/// `LARP_SPIN_FIXES=0`.
///
/// # Safety
/// The title image must be mapped at `base` for `size` bytes and no title
/// thread may be executing yet.
pub unsafe fn install(base: usize, size: usize) {
    if !enabled() {
        tracing::info!("spin fixes: disabled via LARP_SPIN_FIXES=0");
        return;
    }
    let slabs = frameheap_slabs_enabled();
    // SAFETY: caller guarantees mapped image and single-threaded startup.
    let mut done: Vec<(&'static str, Outcome)> = Vec::with_capacity(3);
    if ttas_enabled() {
        done.push(("critical section TTAS spin", unsafe { critical_lock(base, size) }));
    } else {
        tracing::info!("spin fixes: critical section TTAS spin off by default on Windows (set LARP_SPIN_TTAS=1 to enable)");
    }
    if mpmc_enabled() {
        done.push(("MPMC job pop pause", unsafe { mpmc_pop(base, size) }));
    }
    if frameheap_enabled() {
        done.push(("frame heap div-free bump", unsafe { frameheap::install(base, size) }));
    }
    for (what, outcome) in done {
        match outcome {
            Outcome::Placed => tracing::info!(slabs, "spin fixes: {what} placed (LARP_SPIN_FIXES)"),
            other => tracing::warn!(?other, "spin fixes: {what} left as it is"),
        }
    }
}

/// # Safety
/// Same as [`install`].
unsafe fn critical_lock(base: usize, size: usize) -> Outcome {
    // SAFETY: caller contract.
    let ours = unsafe {
        holds(base, size, CRITICAL_SPIN_AT, &CRITICAL_SPIN)
            && holds(base, size, CRITICAL_SLOW, &CRITICAL_SLOW_HEAD)
            && holds(base, size, CRITICAL_ACQUIRED, &CRITICAL_ACQUIRED_CODE)
    };
    if !ours {
        return Outcome::Differs;
    }
    let stub = critical_spin_stub(base);
    // SAFETY: exact 33-byte spin loop body verified above; single entry point.
    match unsafe { crate::jump_stub(base + CRITICAL_SPIN_AT, &CRITICAL_SPIN, &stub) } {
        Ok(()) => Outcome::Placed,
        Err(e) => {
            tracing::warn!(error = %e, "spin fixes: critical section stub failed");
            Outcome::Failed("jump_stub failed")
        }
    }
}

/// # Safety
/// Same as [`install`].
unsafe fn mpmc_pop(base: usize, size: usize) -> Outcome {
    // SAFETY: caller contract.
    if !unsafe { holds(base, size, MPMC_POP_AT, &MPMC_POP) } {
        return Outcome::Differs;
    }
    // SAFETY: exact 80-byte leaf + padding verified above; single entry point.
    match unsafe { crate::patch(base + MPMC_POP_AT, &MPMC_POP, &MPMC_POP_PAUSED) } {
        Ok(()) => Outcome::Placed,
        Err(e) => {
            tracing::warn!(error = %e, "spin fixes: MPMC job pop patch failed");
            Outcome::Failed("patch failed")
        }
    }
}

mod frameheap {
    use super::*;
    use std::cell::Cell;

    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    static TABLES: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
    static EPOCH: AtomicU32 = AtomicU32::new(0);

    type Alloc = extern "win64" fn(u64, u64, u64, u64, u64) -> u64;

    const PIECE: u32 = 8192;
    const SMALL: u32 = 1024;
    const HEAPS: usize = 6;

    #[derive(Clone, Copy)]
    struct Piece {
        epoch: u32,
        start: u32,
        end: u32,
    }

    thread_local! {
        static PIECES: [[Cell<Piece>; 2]; HEAPS] = const {
            [const { [const { Cell::new(Piece { epoch: 0, start: 0, end: 0 }) }; 2] }; HEAPS]
        };
    }

    #[inline]
    pub(super) fn notify_flip() {
        let next = EPOCH.load(Ordering::Relaxed).wrapping_add(1).max(1);
        EPOCH.store(next, Ordering::Release);
    }

    impl Piece {
        #[inline(always)]
        fn take(&mut self, size: u32, reverse: bool, delta: u64, align: u64) -> Option<u32> {
            if reverse {
                let top = self.end.checked_sub(size)? & 0xFFFF_FF80;
                let placed = u32::try_from(align_down(u64::from(top), delta, align)).ok()?;
                if placed > top || placed < self.start {
                    return None;
                }
                self.end = placed;
                Some(placed)
            } else {
                let placed = u32::try_from(align_up(u64::from(self.start), delta, align)).ok()?;
                let end = placed.checked_add(size)?;
                if placed < self.start || end > self.end {
                    return None;
                }
                self.start = end;
                Some(placed)
            }
        }
    }

    #[inline(always)]
    fn small(
        state: &AtomicU64,
        heap: usize,
        size: u32,
        reverse: bool,
        delta: u64,
        align: u64,
    ) -> Option<u32> {
        if size == 0 || size > SMALL || align > u64::from(SMALL) || heap >= HEAPS {
            return None;
        }
        let epoch = EPOCH.load(Ordering::Acquire);
        if epoch == 0 {
            return None;
        }
        PIECES
            .try_with(|pieces| {
                let slot = &pieces[heap][usize::from(reverse)];
                let mut piece = slot.get();
                if piece.epoch == epoch
                    && let Some(placed) = piece.take(size, reverse, delta, align)
                {
                    slot.set(piece);
                    return Some(placed);
                }
                let start = bump(state, PIECE, reverse, delta, 128)?;
                piece = Piece {
                    epoch,
                    start,
                    end: start + PIECE,
                };
                let placed = piece.take(size, reverse, delta, align);
                slot.set(piece);
                placed
            })
            .ok()
            .flatten()
    }

    fn gcd(mut u: u64, mut v: u64) -> u64 {
        if u == 0 || v == 0 {
            return u | v;
        }
        let shift = (u | v).trailing_zeros();
        u >>= u.trailing_zeros();
        loop {
            v >>= v.trailing_zeros();
            if u > v {
                std::mem::swap(&mut u, &mut v);
            }
            v -= u;
            if v == 0 {
                return u << shift;
            }
        }
    }

    #[inline(always)]
    pub(super) fn lcm(table: u64, caller: u64) -> Option<u64> {
        if table == 0 || caller == 0 {
            return None;
        }
        if table.is_power_of_two()
            && caller.is_power_of_two()
            && table.trailing_zeros() + caller.trailing_zeros() < 64
        {
            return Some(table.max(caller));
        }
        if table == 0x30 && caller.is_power_of_two() && caller <= 1 << 57 {
            return Some(if caller <= 16 { 0x30 } else { caller * 3 });
        }
        let lcm = table.wrapping_mul(caller) / gcd(table, caller);
        (lcm != 0).then_some(lcm)
    }

    #[inline(always)]
    fn rem(x: u64, align: u64) -> u64 {
        if align.is_power_of_two() { x & (align - 1) } else { x % align }
    }

    #[inline(always)]
    pub(super) fn align_up(off: u64, delta: u64, align: u64) -> u64 {
        let sum = delta.wrapping_add(off);
        if rem(sum, align) == 0 {
            off
        } else {
            align
                .wrapping_add(off)
                .wrapping_sub(1)
                .wrapping_sub(rem(align.wrapping_add(sum).wrapping_sub(1), align))
        }
    }

    #[inline(always)]
    pub(super) fn align_down(off: u64, delta: u64, align: u64) -> u64 {
        off.wrapping_sub(rem(delta.wrapping_add(off), align))
    }

    pub(super) fn bump(
        state: &AtomicU64,
        size: u32,
        reverse: bool,
        delta: u64,
        align: u64,
    ) -> Option<u32> {
        const MAX_OFFSET: u32 = i32::MAX as u32;
        if size > MAX_OFFSET || align == 0 || align > u64::from(MAX_OFFSET) {
            return None;
        }
        let mut seen = state.load(Ordering::Relaxed);
        loop {
            let fwd = seen as u32;
            let rev = (seen >> 32) as u32;
            if fwd > MAX_OFFSET || rev > MAX_OFFSET || fwd > rev {
                return None;
            }
            let (placed, next) = if reverse {
                let top = rev.checked_sub(size)? & 0xFFFF_FF80;
                let aligned = align_down(u64::from(top), delta, align);
                if aligned > u64::from(top) {
                    return None;
                }
                let placed = u32::try_from(aligned).ok()?;
                if placed < fwd || placed > rev {
                    return None;
                }
                (placed, u64::from(fwd) | (u64::from(placed) << 32))
            } else {
                let aligned = align_up(u64::from(fwd), delta, align);
                if aligned < u64::from(fwd) {
                    return None;
                }
                let placed = u32::try_from(aligned).ok()?;
                let end = placed.checked_add(size)?;
                if end > MAX_OFFSET || end > rev {
                    return None;
                }
                (placed, u64::from(end) | (u64::from(rev) << 32))
            };
            match state.compare_exchange_weak(seen, next, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => return Some(placed),
                Err(now) => {
                    std::hint::spin_loop();
                    seen = now;
                }
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn original(size: u64, reverse: u64, class: u64, align: u64, heap: u64) -> u64 {
        // SAFETY: `detour` published the relocated prologue before any call can arrive.
        let original = unsafe { std::mem::transmute::<usize, Alloc>(ORIGINAL.load(Ordering::Acquire)) };
        original(size, reverse, class, align, heap)
    }

    extern "win64" fn alloc(size: u64, reverse: u64, class: u64, align: u64, heap: u64) -> u64 {
        let table = |i: usize| TABLES[i].load(Ordering::Relaxed);
        let (aligns, bias, bases, buffers, states) = (table(0), table(1), table(2), table(3), table(4));
        // SAFETY: title per-class alignment table indexed by `class`.
        let table_align = unsafe { *((aligns + (class as u32 as usize) * 8) as *const u64) };
        let Some(lcm) = lcm(table_align, align) else {
            return original(size, reverse, class, align, heap);
        };
        let heap_at = heap as u32 as usize;
        // SAFETY: title per-heap arrays indexed by `heap`, matching the title body.
        let (delta, heap_base, state) = unsafe {
            let bias_val = u64::from(*((bias + heap_at * 4) as *const u32));
            let heap_base = *((bases + heap_at * 8) as *const u64);
            let buffer = *((buffers + heap_at * FRAMEHEAP_BUFFER_STRIDE) as *const u64);
            let state = AtomicU64::from_ptr((states + heap_at * 8) as *mut u64);
            (bias_val.wrapping_add(heap_base).wrapping_sub(buffer), heap_base, state)
        };
        let Some(size32) = u32::try_from(size).ok().filter(|&s| s <= i32::MAX as u32) else {
            return original(size, reverse, class, align, heap);
        };
        let reverse_end = reverse as u8 != 0;
        if frameheap_slabs_enabled()
            && let Some(offset) = small(state, heap_at, size32, reverse_end, delta, lcm)
        {
            return u64::from(offset).wrapping_add(heap_base);
        }
        match bump(state, size32, reverse_end, delta, lcm) {
            Some(offset) => u64::from(offset).wrapping_add(heap_base),
            None => original(size, reverse, class, align, heap),
        }
    }

    /// # Safety
    /// Same as [`super::install`].
    pub(super) unsafe fn install(base: usize, size: usize) -> Outcome {
        // SAFETY: caller contract.
        let ours = unsafe {
            holds(base, size, FRAMEHEAP_AT, &FRAMEHEAP_ENTRY)
                && FRAMEHEAP_LEAS.iter().all(|(at, lea, _)| holds(base, size, *at, lea))
        };
        if !ours || FRAMEHEAP_LEAS.iter().any(|&(at, lea, to)| lea_target(at, &lea) != to) {
            return Outcome::Differs;
        }
        for (slot, &(_, _, rva)) in TABLES.iter().zip(&FRAMEHEAP_LEAS) {
            slot.store(base + rva, Ordering::Relaxed);
        }
        // SAFETY: verified 16-byte prologue without RIP-relative operands;
        // `alloc` matches the title's 5-arg Win64 ABI signature; single-threaded init.
        match unsafe {
            crate::detour(
                base + FRAMEHEAP_AT,
                &FRAMEHEAP_ENTRY,
                &[],
                alloc as *const () as usize,
                &ORIGINAL,
            )
        } {
            Ok(()) => Outcome::Placed,
            Err(e) => {
                tracing::warn!(error = %e, "spin fixes: frame heap detour failed");
                Outcome::Failed("detour failed")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn opt_out_defaults_on_and_honors_zero() {
        assert!(enabled_from(None));
        assert!(enabled_from(Some("1")));
        assert!(!enabled_from(Some("0")));
        assert!(!enabled_from(Some("off")));
        assert!(!enabled_from(Some("FALSE")));
        assert!(!opt_in_from(None));
        assert!(!opt_in_from(Some("0")));
        assert!(opt_in_from(Some("1")));
        assert!(opt_in_from(Some("on")));
    }

    #[test]
    fn critical_spin_stub_fits_cleanly_in_page_and_encodes_targets() {
        let base = 0x1_4000_0000usize;
        let stub = critical_spin_stub(base);
        assert!(stub.len() < 128, "stub unexpectedly large: {}", stub.len());
        let slow = crate::absolute_jump(base + CRITICAL_SLOW);
        let acq = crate::absolute_jump(base + CRITICAL_ACQUIRED);
        assert!(stub.windows(slow.len()).any(|w| w == slow));
        assert!(stub.ends_with(&acq));
    }

    #[test]
    fn lea_targets_resolve_to_expected_globals() {
        for &(at, lea, expected) in &FRAMEHEAP_LEAS {
            assert_eq!(lea_target(at, &lea), expected);
        }
    }

    #[test]
    fn lcm_matches_exact_formula_without_div() {
        fn gcd_exact(a: u64, b: u64) -> u64 {
            if b == 0 { a } else { gcd_exact(b, a % b) }
        }
        let aligns = [1u64, 2, 4, 8, 16, 0x20, 0x30, 0x40, 0x60, 0x80, 0xC0, 0x100, 0x1000, 3, 5, 7, 12, 1 << 40, 1 << 57];
        for &t in &aligns {
            for &c in &aligns {
                let exact = t.wrapping_mul(c) / gcd_exact(t, c);
                assert_eq!(frameheap::lcm(t, c), (exact != 0).then_some(exact), "lcm({t:#x}, {c:#x})");
            }
            assert_eq!(frameheap::lcm(t, 0), None);
            assert_eq!(frameheap::lcm(0, t), None);
        }
    }

    #[test]
    fn align_up_and_down_match_title_semantics() {
        let up_ref = |off: u64, delta: u64, a: u64| {
            let s = delta.wrapping_add(off);
            if s.is_multiple_of(a) {
                off
            } else {
                a.wrapping_add(off)
                    .wrapping_sub(1)
                    .wrapping_sub(a.wrapping_add(s).wrapping_sub(1) % a)
            }
        };
        for a in [0x10u64, 0x30, 0x60, 0x100, 7] {
            for off in (0..4000u64).step_by(37) {
                for delta in [0u64, 0x10, 0x18, 0x7FFF_0040, u64::MAX - 0x20] {
                    assert_eq!(frameheap::align_up(off, delta, a), up_ref(off, delta, a));
                    assert_eq!(
                        frameheap::align_down(off, delta, a),
                        off.wrapping_sub(delta.wrapping_add(off) % a)
                    );
                }
            }
        }
    }

    #[test]
    fn bump_handles_both_ends_boundaries_and_concurrency() {
        let state = AtomicU64::new(0x1000u64 << 32);
        assert_eq!(frameheap::bump(&state, 0x10, false, 0, 0x10), Some(0));
        assert_eq!(frameheap::bump(&state, 0x10, false, 0, 0x100), Some(0x100));
        assert_eq!(frameheap::bump(&state, 0x40, true, 0, 0x10), Some(0xF80));
        assert_eq!(frameheap::bump(&state, 0x2000, false, 0, 0x10), None);
        assert_eq!(frameheap::bump(&state, 0x8000_0000, false, 0, 0x10), None);

        let shared = Arc::new(AtomicU64::new(0x10_0000u64 << 32));
        let handles: Vec<_> = (0..4)
            .map(|n| {
                let shared = shared.clone();
                std::thread::spawn(move || {
                    (0..1500)
                        .filter_map(|_| frameheap::bump(&shared, 0x30, n % 2 == 1, 0, 0x10))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut all: Vec<u32> = handles.into_iter().flat_map(|h| h.join().unwrap()).collect();
        all.sort_unstable();
        assert_eq!(all.len(), 6000);
        for pair in all.windows(2) {
            assert!(pair[0] + 0x30 <= pair[1], "overlap: {pair:x?}");
        }
    }
}
