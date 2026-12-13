//! Trims cold GPU driver shader-cache mappings (NVIDIA DXCache and AMD
//! DxcCache, including redirected/junctioned directories) from the Windows
//! working set.

use std::sync::Once;
use std::time::{Duration, Instant};

/// Fast startup looks (`every` s apart), followed by low-overhead steady
/// maintenance (`STEADY_EVERY` s apart) so newly mapped AMD/NVIDIA shader-cache
/// views in long sessions are also trimmed without leaking working set.
const FAST_LOOKS: u32 = 6;
const STEADY_EVERY: u64 = 120;
const PIECE: usize = 64 << 20;
const PAGE: usize = 4096;

/// Seconds between looks and whether views are taken out; `None` off.
fn switch() -> Option<(u64, bool)> {
    let v = std::env::var("LARP_DRIVER_CACHE_TRIM").unwrap_or_else(|_| "1".to_owned());
    match v.trim() {
        "report" => Some((30, false)),
        "1" => Some((30, true)),
        s => s.parse::<u64>().ok().filter(|&n| n >= 2).map(|n| (n, true)),
    }
}

/// Whether a mapped file is a cold driver shader-cache blob, by its NT device
/// path (`\Device\HarddiskVolumeN\...\NVIDIA\DXCache\x.nvph`,
/// `\...\AMD\DxcCache\x.parc`, or redirected `\...\AMD_DxcCache\x.parc`).
/// Excludes active shared-memory / WAL control files (`-shm`, `-wal`).
fn is_driver_cache(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with("-shm") || lower.ends_with("-wal") {
        return false;
    }
    if lower.contains("\\nvidia\\dxcache\\") {
        return true;
    }
    let in_amd_cache = lower.contains("\\amd\\dxccache\\")
        || lower.contains("\\amd\\dxcache\\")
        || lower.contains("\\amd_dxccache\\");
    if !in_amd_cache {
        return false;
    }
    lower.ends_with(".parc")
        || lower.ends_with(".bin")
        || lower.ends_with(".cache")
        || lower.ends_with(".db")
        || lower.ends_with(".dxcache")
}

/// Called from periodic host maintenance. Scans and trims on its own worker.
pub(crate) fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let Some((every, trim)) = switch() else {
            return;
        };
        if let Err(error) = std::thread::Builder::new()
            .name("larp-driver-cache".into())
            .spawn(move || run(every, trim))
        {
            tracing::warn!(%error, "could not start the driver cache trimmer");
        }
    });
}

#[derive(Clone, PartialEq, Eq)]
struct CacheView {
    base: usize,
    len: usize,
    path: String,
}

fn run(every: u64, trim: bool) {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE,
    };
    // SAFETY: sets the priority of this background maintenance worker to IDLE
    // so VirtualQuery / VirtualUnlock address-space walks never preempt title
    // or D3D12 threads on 6C/12T CPUs.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE);
    }
    let mut done: Vec<CacheView> = Vec::new();
    let mut look: u64 = 0;
    loop {
        look += 1;
        let sleep_s = if look <= FAST_LOOKS as u64 {
            every
        } else {
            STEADY_EVERY.max(every)
        };
        std::thread::sleep(Duration::from_secs(sleep_s));
        let t0 = Instant::now();
        let views = find();
        done.retain(|view| views.contains(view));
        let mapped: u64 = views.iter().map(|v| v.len as u64).sum();
        let fresh: Vec<_> = views.iter().filter(|v| !done.contains(v)).collect();
        // `resident()` issues hundreds of `K32QueryWorkingSetEx` syscalls across
        // gigabytes of DXCache mappings, holding the process working-set lock
        // for ~15-19 seconds per look. Only query working-set residency in
        // diagnostic `report` mode where no trimming occurs.
        let back: u64 = if !trim {
            done.iter().map(|v| resident(v.base, v.len)).sum()
        } else {
            0
        };
        let before: u64 = if !trim {
            fresh.iter().map(|v| resident(v.base, v.len)).sum()
        } else {
            0
        };
        let mut skipped = 0;
        if trim && !fresh.is_empty() {
            for &view in &fresh {
                let missed = take_out(view);
                skipped += missed;
                if missed == 0 {
                    done.push(view.clone());
                }
            }
        }
        // Always log fast startup looks and any steady look that trimmed new views
        // (or report mode); keep quiet during steady-state no-op scans.
        if look <= FAST_LOOKS as u64 || !fresh.is_empty() || !trim {
            let mb = |b: u64| b >> 20;
            tracing::info!(
                "driver shader cache (LARP_DRIVER_CACHE_TRIM), look {look}: {} views of {} MB mapped; new views {} \
                 {}; pieces skipped as the range was no longer that view {} (must be 0); {} ms",
                views.len(),
                mb(mapped),
                fresh.len(),
                if trim {
                    if fresh.is_empty() {
                        "already trimmed".to_owned()
                    } else {
                        "trimmed from working set".to_owned()
                    }
                } else {
                    format!(
                        "with {} MB in the working set (report: left in); earlier views {} MB resident",
                        mb(before),
                        mb(back),
                    )
                },
                skipped,
                t0.elapsed().as_millis(),
            );
        }
    }
}

fn query(at: usize) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION> {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    (unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } != 0).then_some(m)
}

fn mapped_path(at: usize) -> Option<String> {
    use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut name = [0u16; 1024];
    // SAFETY: queries a mapping in this process and writes at most name.len() words.
    let n = unsafe {
        K32GetMappedFileNameW(
            GetCurrentProcess(),
            at as *const _,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    (n > 0 && (n as usize) < name.len()).then(|| String::from_utf16_lossy(&name[..n as usize]))
}

/// Jumps to the end of the contiguous allocation sharing `alloc_base` starting
/// at `from` in O(log N) `VirtualQuery` calls via galloping + binary search.
/// Avoids walking tens of thousands of 4KB/64KB sub-regions inside fragmented
/// `MEM_PRIVATE` game arenas or 16 GB DXCache `MEM_MAPPED` views (cut `find()`
/// from ~80,000 ms / 35% kernel CPU down to <50 ms).
fn skip_allocation(alloc_base: usize, from: usize) -> usize {
    let mut lo = from;
    let mut step = 64usize << 10; // start at 64 KiB
    let mut hi: Option<usize> = None;
    while let Some(probe) = lo.checked_add(step) {
        if let Some(m) = query(probe)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            step = step.saturating_mul(2).min(1usize << 30);
        } else {
            hi = Some(probe);
            break;
        }
    }
    let Some(mut hi) = hi else {
        return lo;
    };
    while lo < hi {
        let mid = lo + ((hi - lo) / 2);
        let aligned = mid & !(PAGE - 1);
        if aligned <= lo {
            if let Some(m) = query(lo)
                && m.AllocationBase as usize == alloc_base
            {
                lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            }
            break;
        }
        if let Some(m) = query(aligned)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
        } else {
            hi = aligned;
        }
    }
    lo
}

/// The views of the driver's shader cache in the process.
fn find() -> Vec<CacheView> {
    use windows_sys::Win32::System::Memory::MEM_MAPPED;
    const MIN_CACHE_REGION: usize = 4 << 20;
    let mut views = Vec::new();
    let mut at = 0usize;
    let mut steps = 0u32;
    while let Some(m) = query(at) {
        let base = m.BaseAddress as usize;
        let mut next = base.checked_add(m.RegionSize);
        if m.Type == MEM_MAPPED {
            // One entry per view: its first region (a view's regions share its allocation base).
            // Compute the full view span in O(log N) before invoking `K32GetMappedFileNameW`
            // (kernel path lookup), so even if a large DXCache view's first page has a distinct
            // protection (<4 MiB first region) we still detect the full multi-GB view.
            let alloc = m.AllocationBase as usize;
            if alloc == base {
                let len = view_len(base);
                if len >= MIN_CACHE_REGION
                    && let Some(path) = mapped_path(base).filter(|p| is_driver_cache(p))
                {
                    views.push(CacheView { base, len, path });
                }
                if len > 0 {
                    next = base.checked_add(len);
                }
            } else if alloc != 0 {
                let end = skip_allocation(alloc, base.saturating_add(m.RegionSize));
                if end > base {
                    next = Some(end);
                }
            }
        } else if !m.AllocationBase.is_null() {
            // Skip entire MEM_PRIVATE / MEM_IMAGE reservations in O(log N) instead
            // of stepping through every 4KB/64KB guarded sub-region of game memory.
            let end = skip_allocation(m.AllocationBase as usize, base.saturating_add(m.RegionSize));
            if end > base {
                next = Some(end);
            }
        }
        steps = steps.wrapping_add(1);
        if steps.is_multiple_of(128) {
            std::thread::sleep(Duration::from_millis(1));
        }
        match next {
            Some(n) if n > at => at = n,
            _ => break,
        }
    }
    views
}

/// The length of the view at `base`: its regions while they share it as
/// their allocation base (O(log N) via [`skip_allocation`]).
fn view_len(base: usize) -> usize {
    let Some(m) = query(base) else {
        return 0;
    };
    if m.AllocationBase as usize != base {
        return 0;
    }
    let end = skip_allocation(base, (m.BaseAddress as usize).saturating_add(m.RegionSize));
    end.saturating_sub(base)
}

/// Whether `at` still lies in a mapped view whose allocation base is `base`.
fn still_view(base: usize, at: usize) -> bool {
    query(at).is_some_and(|m| {
        m.Type == windows_sys::Win32::System::Memory::MEM_MAPPED
            && m.AllocationBase as usize == base
    })
}

/// Bytes of `[base, base + len)` in the working set, by `QueryWorkingSetEx`
/// a piece at a time with a 1 ms pause between.
fn resident(base: usize, len: usize) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::K32QueryWorkingSetEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut q: Vec<[usize; 2]> = Vec::with_capacity(PIECE / PAGE);
    let mut pages = 0u64;
    let mut at = base;
    while at < base + len {
        let n = PIECE.min(base + len - at);
        q.clear();
        q.extend((0..n / PAGE).map(|i| [at + i * PAGE, 0]));
        // SAFETY: our own process; `q` holds that many entries of two words
        // (address, attributes), as the call's structure is laid out.
        if unsafe {
            K32QueryWorkingSetEx(
                GetCurrentProcess(),
                q.as_mut_ptr().cast(),
                size_of_val(&q[..]) as u32,
            )
        } != 0
        {
            pages += q.iter().filter(|e| e[1] & 1 != 0).count() as u64;
        }
        at += n;
        std::thread::sleep(Duration::from_millis(1));
    }
    pages * PAGE as u64
}

/// Takes `[base, base + len)` out of the working set, [`PIECE`] bytes at a
/// time with 2 ms between, each piece only while the range is still that
/// view. Returns the pieces skipped (must be 0).
fn take_out(view: &CacheView) -> u64 {
    use windows_sys::Win32::System::Memory::VirtualUnlock;
    let mut at = view.base;
    let end = view.base + view.len;
    let mut skipped = 0;
    while at < end {
        let n = PIECE.min(end - at);
        if !still_view(view.base, at)
            || !still_view(view.base, at + n - 1)
            || mapped_path(at).as_deref() != Some(view.path.as_str())
        {
            skipped += (end - at).div_ceil(PIECE) as u64;
            break;
        }
        // SAFETY: a view of the process's own, checked just above; on memory
        // that is not locked the call fails with ERROR_NOT_LOCKED and has
        // taken the pages out of the working set.
        unsafe { VirtualUnlock(at as *const _, n) };
        at += n;
        std::thread::sleep(Duration::from_millis(2));
    }
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_driver_cache() {
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DXCache\408da91c99a368bd.nvph"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DxCache\0002a91c.nvph"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\AMD\DxcCache\310a8847.parc"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume5\Cache\AMD_DxcCache\f12a00bc.parc"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\AMD\DxCache\pipeline.bin"
        ));
        assert!(!is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\D3DSCache\31ef\a.dxcache-shm"
        ));
        assert!(!is_driver_cache(
            r"\Device\HarddiskVolume5\Cache\AMD_DxcCache\lock.dxcache-shm"
        ));
        assert!(!is_driver_cache(
            r"\Device\HarddiskVolume5\Game\x64a.rpf"
        ));
    }
}
