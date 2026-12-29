//! WDDM residency priority hints for idle, individually committed read-only textures.
//! Active automatically on `< 10 GiB` GPUs (or explicitly via `LARP_RESIDENCY_IDLE_LOW=1`;
//! `LARP_RESIDENCY_IDLE_LOW=0` opts out). The frame thread is the only writer of device
//! residency priorities, keeping recording threads lock-free.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::HostTexture;

const IDLE_MS: u64 = 60_000;
const SWEEP_MS: u64 = 5_000;
const BATCH: usize = 512;
const AUTO_ENABLE_UNDER_BYTES: u64 = 10 << 30;

fn parse_env(raw: Option<&str>, budget_bytes: Option<u64>) -> bool {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true") => true,
        Some("0" | "off" | "false") => false,
        _ => budget_bytes.is_some_and(|b| b > 0 && b < AUTO_ENABLE_UNDER_BYTES),
    }
}

#[inline]
pub(crate) fn idle_low() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let env = std::env::var("LARP_RESIDENCY_IDLE_LOW").ok();
        let budget = crate::cardmem::figures().map(|f| f.budget);
        let on = parse_env(env.as_deref(), budget);
        if on {
            tracing::info!(
                budget_mb = budget.map(|b| b >> 20),
                "residency: WDDM idle committed texture priority lowering enabled (LARP_RESIDENCY_IDLE_LOW)"
            );
        }
        on
    })
}

pub(super) fn eligible(committed: bool, flags: u32, rest: Option<u32>) -> bool {
    committed && flags & 7 == 0 && rest.is_none()
}

static RAISE: Mutex<VecDeque<Weak<HostTexture>>> = Mutex::new(VecDeque::new());
static RAISE_PENDING: AtomicBool = AtomicBool::new(false);
static LOWERED: AtomicU64 = AtomicU64::new(0);
static RAISED: AtomicU64 = AtomicU64::new(0);
static MAX_US: AtomicU64 = AtomicU64::new(0);

#[allow(dead_code)]
pub(crate) fn priority_counts() -> [u64; 3] {
    [
        LOWERED.load(Relaxed),
        RAISED.load(Relaxed),
        MAX_US.load(Relaxed),
    ]
}

// Use the host's coarse clock on recording threads, without the frame bits.
fn now_ms() -> u64 {
    (crate::host::moment() & 0xffff_ffff) * 100
}

impl HostTexture {
    #[inline]
    pub(crate) fn note_drawn(self: &Arc<Self>) {
        if !self.idle_ok || !idle_low() {
            return;
        }
        let now = now_ms();
        if self.drawn.load(Relaxed) < now {
            self.drawn.fetch_max(now, SeqCst);
        }
        if !self.noted.load(Relaxed) {
            self.noted.store(true, Release);
        }
        if self.low.load(SeqCst) && self.low.swap(false, SeqCst) {
            let mut queue = RAISE.lock().unwrap_or_else(|e| e.into_inner());
            queue.push_back(Arc::downgrade(self));
            RAISE_PENDING.store(true, Release);
        }
    }

    fn mark_idle(&self, now: u64) -> bool {
        if !self.idle_ok || !self.noted.load(Acquire) || self.low.load(Relaxed) {
            return false;
        }
        let last = self.drawn.load(SeqCst);
        if now.saturating_sub(last) < IDLE_MS {
            return false;
        }
        self.low.store(true, SeqCst);
        if self.drawn.load(SeqCst) != last {
            self.low.store(false, SeqCst);
            return false;
        }
        true
    }
}

fn set_priority(batch: &[Arc<HostTexture>], priority: D3D12_RESIDENCY_PRIORITY) -> bool {
    let Some(host) = crate::host::host() else {
        return false;
    };
    let Ok(device) = host.device.cast::<ID3D12Device1>() else {
        return false;
    };
    let objects: Result<Vec<_>, _> = batch
        .iter()
        .map(|copy| {
            debug_assert!(copy.idle_ok);
            copy.texture.cast::<ID3D12Pageable>().map(Some)
        })
        .collect();
    let Ok(objects) = objects else { return false };
    let priorities = vec![priority; objects.len()];
    let start = Instant::now();
    // SAFETY: each entry owns a committed allocation held alive across the call.
    let result = unsafe {
        device.SetResidencyPriority(objects.len() as u32, objects.as_ptr(), priorities.as_ptr())
    };
    MAX_US.fetch_max(start.elapsed().as_micros() as u64, Relaxed);
    if let Err(error) = result {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(%error, "idle texture priority update failed"));
        return false;
    }
    true
}

fn raise_pending() {
    let pending: Vec<_> = {
        let mut queue = RAISE.lock().unwrap_or_else(|e| e.into_inner());
        let count = queue.len().min(BATCH);
        let pending = queue.drain(..count).collect();
        RAISE_PENDING.store(!queue.is_empty(), Release);
        pending
    };
    let raised: Vec<_> = pending.iter().filter_map(Weak::upgrade).collect();
    if raised.is_empty() {
        return;
    }
    if set_priority(&raised, D3D12_RESIDENCY_PRIORITY_NORMAL) {
        RAISED.fetch_add(raised.len() as u64, Relaxed);
    } else {
        let mut queue = RAISE.lock().unwrap_or_else(|e| e.into_inner());
        queue.extend(pending);
        RAISE_PENDING.store(true, Release);
    }
}

fn lower_idle(now: u64) {
    let batch: Vec<_> = {
        let all = super::textures();
        all.iter()
            .filter_map(|&at| {
                let (copy, _) = super::resource(at as crate::object::This).host.made.get()?;
                copy.mark_idle(now).then(|| copy.clone())
            })
            .take(BATCH)
            .collect()
    };
    if batch.is_empty() {
        return;
    }
    if set_priority(&batch, D3D12_RESIDENCY_PRIORITY_LOW) {
        let total = LOWERED.fetch_add(batch.len() as u64, Relaxed) + batch.len() as u64;
        if total == batch.len() as u64 || total % 512 == 0 {
            tracing::info!(
                lowered = total,
                raised = RAISED.load(Relaxed),
                max_us = MAX_US.load(Relaxed),
                "residency: lowered WDDM priority of idle committed textures"
            );
        }
    } else {
        for copy in batch {
            copy.low.store(false, SeqCst);
        }
    }
}

/// Called from the frame thread when `idle_low()` is active.
pub(crate) fn residency_tick() {
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = now_ms();
    if !RAISE_PENDING.load(Acquire) && now.saturating_sub(LAST.load(Relaxed)) < SWEEP_MS {
        return;
    }
    if ACTIVE.swap(true, Acquire) {
        return;
    }
    if RAISE_PENDING.load(Acquire) {
        raise_pending();
    } else if now.saturating_sub(LAST.load(Relaxed)) >= SWEEP_MS {
        LAST.store(now, Relaxed);
        lower_idle(now);
    }
    ACTIVE.store(false, Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_committed_read_only_title_copies_are_eligible() {
        assert!(eligible(true, 0, None));
        assert!(!eligible(false, 0, None));
        for flags in 1..=7 {
            assert!(!eligible(true, flags, None));
        }
        assert!(!eligible(true, 0, Some(0)));
    }

    #[test]
    fn env_and_auto_budget_policy_work() {
        assert!(parse_env(None, Some(6 << 30)));
        assert!(!parse_env(None, Some(12 << 30)));
        assert!(!parse_env(None, None));
        assert!(!parse_env(Some("0"), Some(6 << 30)));
        assert!(parse_env(Some("1"), Some(16 << 30)));
    }
}
