//! Load-time race and sentinel fixes for the title's 16-bit-indexed range
//! allocator (build 1.0.2.1): prevents the long-session / high-speed streaming
//! hang caused by concurrent workers corrupting the doubly linked free list
//! into an infinite cycle or dangling `0xFFFF` (-1) link.
//!
//! - `+0xbc0380` (`slot_ensure`): checks a slot's A/B sizes without holding the
//!   allocator's recursive `sysCriticalSectionToken` (`+0x76b8e70`, taken via
//!   `+0x4b40` and released via `+0x4d9dab0`), allowing two concurrent workers
//!   to overwrite a live node in place and form a cycle. Wrapping `+0xbc0380`
//!   with `+0x76b8e70` serializes the whole ensure/resize sequence.
//! - `+0xad52db` (`is_free_node`): checks `cx != [+0x908f030]` (`je`, `0x74`),
//!   allowing `0xFFFF` (-1) to pass. Patching `0x74` -> `0x76` (`jbe`) rejects
//!   any index `>= [+0x908f030]`.
//!
//! Enabled by default on matching code bytes; set `LARP_RANGE_ALLOC_FIX=0` to
//! opt out.

use std::sync::atomic::{AtomicUsize, Ordering};

/// `slot_ensure` entry point (15-byte prologue, zero RIP-relative operands).
const SLOT_ENSURE_RVA: usize = 0xbc_0380;
const SLOT_ENSURE_PROLOGUE: [u8; 15] = [
    0x56, // push rsi
    0x57, // push rdi
    0x55, // push rbp
    0x53, // push rbx
    0x48, 0x83, 0xec, 0x28, // sub rsp, 0x28
    0x41, 0x8b, 0x68, 0x04, // mov ebp, dword ptr [r8+4]
    0x4c, 0x89, 0xc7, // mov rdi, r8
];

/// Recursive `sysCriticalSectionToken` guarding the 16-bit range allocator.
const LOCK_OBJ_RVA: usize = 0x76b_8e70;
const LOCK_FN_RVA: usize = 0x4b40;
const UNLOCK_FN_RVA: usize = 0x4d9_dab0;

/// `cmp word ptr [rip+0x85b9d4e], cx; je +0xa` inside `is_free_node` (`+0xad52d0`).
const IS_FREE_NODE_RVA: usize = 0xad_52db;
const IS_FREE_NODE_OLD: [u8; 9] = [0x66, 0x39, 0x0d, 0x4e, 0x9d, 0x5b, 0x08, 0x74, 0x0a];
const IS_FREE_NODE_NEW: [u8; 9] = [0x66, 0x39, 0x0d, 0x4e, 0x9d, 0x5b, 0x08, 0x76, 0x0a];

type SlotEnsureFn = unsafe extern "system" fn(usize, u32, usize) -> usize;
type LockFn = unsafe extern "system" fn(usize);

static IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);
static SLOT_ENSURE_ORIG: AtomicUsize = AtomicUsize::new(0);

fn enabled_value(v: Option<&str>) -> bool {
    !matches!(v.map(str::trim), Some("0" | "off" | "false" | "no" | "OFF" | "FALSE" | "NO"))
}

fn enabled() -> bool {
    enabled_value(std::env::var("LARP_RANGE_ALLOC_FIX").ok().as_deref())
}

unsafe extern "system" fn wrapped_slot_ensure(this: usize, size: u32, slot: usize) -> usize {
    let base = IMAGE_BASE.load(Ordering::Relaxed);
    // SAFETY: `IMAGE_BASE` and `SLOT_ENSURE_ORIG` are initialized before the
    // detour is placed, and the lock/unlock RVAs match the verified build.
    unsafe {
        let lock: LockFn = std::mem::transmute(base + LOCK_FN_RVA);
        let unlock: LockFn = std::mem::transmute(base + UNLOCK_FN_RVA);
        let orig: SlotEnsureFn = std::mem::transmute(SLOT_ENSURE_ORIG.load(Ordering::Acquire));
        let lock_obj = base + LOCK_OBJ_RVA;
        lock(lock_obj);
        let ret = orig(this, size, slot);
        unlock(lock_obj);
        ret
    }
}

/// Applies the 16-bit range-allocator race serialization and `-1` sentinel
/// guard to the mapped title image before any title thread starts.
///
/// # Safety
/// `base` is the mapped image of the verified build and no title thread is
/// executing its code yet.
pub unsafe fn install(base: usize) {
    if !enabled() {
        tracing::info!("range allocator: fix disabled by LARP_RANGE_ALLOC_FIX=0");
        return;
    }
    IMAGE_BASE.store(base, Ordering::Release);

    // SAFETY: caller guarantees mapped verified build and no concurrent title threads.
    match unsafe {
        crate::detour(
            base + SLOT_ENSURE_RVA,
            &SLOT_ENSURE_PROLOGUE,
            &[],
            wrapped_slot_ensure as *const () as usize,
            &SLOT_ENSURE_ORIG,
        )
    } {
        Ok(()) => tracing::info!(
            site = format_args!("{:#x}", SLOT_ENSURE_RVA),
            "range allocator: slot_ensure wrapped with recursive lock (anti-cycle hang fix)"
        ),
        Err(error) => tracing::warn!(
            site = format_args!("{:#x}", SLOT_ENSURE_RVA),
            %error,
            "range allocator: slot_ensure not hooked"
        ),
    }

    // SAFETY: caller guarantees mapped verified build and no concurrent title threads.
    match unsafe { crate::patch(base + IS_FREE_NODE_RVA, &IS_FREE_NODE_OLD, &IS_FREE_NODE_NEW) } {
        Ok(()) => tracing::info!(
            site = format_args!("{:#x}", IS_FREE_NODE_RVA),
            "range allocator: is_free_node sentinel check patched (je -> jbe)"
        ),
        Err(error) => tracing::warn!(
            site = format_args!("{:#x}", IS_FREE_NODE_RVA),
            %error,
            "range allocator: is_free_node not patched"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_free_node_patch_only_changes_je_to_jbe() {
        assert_eq!(IS_FREE_NODE_OLD.len(), IS_FREE_NODE_NEW.len());
        assert_eq!(&IS_FREE_NODE_OLD[..7], &IS_FREE_NODE_NEW[..7]);
        assert_eq!(IS_FREE_NODE_OLD[7], 0x74);
        assert_eq!(IS_FREE_NODE_NEW[7], 0x76);
        assert_eq!(IS_FREE_NODE_OLD[8], IS_FREE_NODE_NEW[8]);
    }

    #[test]
    fn slot_ensure_prologue_fits_detour_bounds() {
        assert!((5..=19).contains(&SLOT_ENSURE_PROLOGUE.len()));
    }

    #[test]
    fn opt_out_parsing_defaults_on_and_honors_zero() {
        assert!(enabled_value(None));
        assert!(enabled_value(Some("1")));
        assert!(enabled_value(Some("on")));
        assert!(!enabled_value(Some("0")));
        assert!(!enabled_value(Some("off")));
        assert!(!enabled_value(Some("false")));
    }
}
