//! Shared plumbing for every larp crate and tool.
//!
//! * [`config`]: where the user's files live (never inside the repository).
//! * [`policy`]: the runtime half of rule #1, refusing to write
//!   game-derived data into the source tree.
//! * [`logging`]: one tracing setup for all binaries.

pub mod config;
pub mod logging;
pub mod pad;
pub mod policy;
pub mod switch;

pub use config::Config;
pub use policy::{PolicyError, ensure_outside_repo};

/// Effective logical CPU count available to this process.
///
/// On Windows, `std::thread::available_parallelism()` queries system-wide
/// processor counts and can ignore `SetProcessAffinityMask` (used by Process
/// Lasso, hybrid-core pinning, or 4/6-core tests). Querying
/// `GetProcessAffinityMask` first ensures worker pools size to the cores this
/// process is actually permitted to run on.
pub fn logical_cpus() -> usize {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn GetProcessAffinityMask(
                process: isize,
                process_affinity_mask: *mut usize,
                system_affinity_mask: *mut usize,
            ) -> i32;
        }
        let mut proc_mask: usize = 0;
        let mut sys_mask: usize = 0;
        // SAFETY: valid pseudo-handle and stack out-pointers.
        if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut proc_mask, &mut sys_mask) } != 0
            && proc_mask != 0
        {
            return proc_mask.count_ones() as usize;
        }
    }
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_cpus_returns_positive_count() {
        let n = logical_cpus();
        assert!(n >= 1, "expected at least 1 logical CPU, got {n}");
    }
}
