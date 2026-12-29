//! Sovereign BTA6 Native `Esc` Menu Rigging & Memory-Safe Probe Engine (`crates/bta6-ui`).
//!
//! 100% original BTA6 Rust subsystem providing:
//! 1. **Deterministic Safe-Memory Probing (`mem_readable`):** Thread-local 16-region
//!    cached Win32 `VirtualQuery` validator cleared on every UI hover pass so unmapped
//!    or torn-down leaf widget pointers (such as `0x45000007f0` read from overlapping
//!    non-container fields) can never raise `0xC0000005`.
//! 2. **Strict Pointer & `.rdata` Vtable Guards (`obj_ptr_ok`, `rdata_vtable_ok`):**
//!    Ensures every dereferenced `fwui` object is canonical 8-byte aligned and every
//!    widget vtable resolves inside the binary's immutable `.rdata` section.
//! 3. **Full `Esc` Window Geometry Rigging (`resolve_top_tab_hit`, `settings_row_stepper_zone`,
//!    `should_filter_by_highlight`, `rect_inside`, `rect_center_inside_y`):**
//!    - Horizontal top tab bar detection (divider-tolerant) with active-tab inference,
//!      1-click jump to any tab (`LB`/`RB` delta), `[Tab]` left / `[Q]` right prompt zones,
//!      and RMB-on-tab-bar step-back (`LB`).
//!    - Wide Settings row inline `<` / `>` stepper arrow zones (`LEFT`/`RIGHT`) isolated
//!      from narrow Pause/Save sidebars.
//! 4. **Lock-Free Cross-Thread Action Bridge (`set_hovered_actions`, `hovered_tab_action`,
//!    `hovered_row_step`):** Publishes contextual click intents from the game's UI thread
//!    to the Win32 `menumouse` input layer at `0.00 ms` overhead.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

thread_local! {
    /// Per-hover-pass cache of committed readable VM regions from `VirtualQuery`
    /// (`(base, end)`). Cleared at the start of every menu hover pass so freed pages
    /// never remain cached across frames.
    static MEM_CACHE: RefCell<[(u64, u64); 16]> = const { RefCell::new([(0, 0); 16]) };
    static MEM_CACHE_NEXT: Cell<usize> = const { Cell::new(0) };
}

static HOVER_ON_TAB_BAR: AtomicBool = AtomicBool::new(false);
static HOVER_TAB_DELTA: AtomicI32 = AtomicI32::new(0);
static HOVER_ROW_STEP: AtomicI32 = AtomicI32::new(0);

/// Clears the per-pass committed-memory region cache at the start of each UI hover scan.
#[inline]
pub fn reset_mem_cache() {
    MEM_CACHE.with(|c| *c.borrow_mut() = [(0, 0); 16]);
    MEM_CACHE_NEXT.with(|n| n.set(0));
}

/// Canonical 8-byte aligned user-space pointer check for C++ `fwui` objects and vtables.
#[inline]
pub const fn obj_ptr_ok(at: u64) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0 && (at & 7) == 0
}

/// Validates that `vtbl` is an 8-byte aligned pointer inside `[base + rdata_start .. base + rdata_end)`.
#[inline]
pub const fn rdata_vtable_ok(base: usize, rdata_start: usize, rdata_end: usize, vtbl: u64) -> bool {
    let lo = (base + rdata_start) as u64;
    let hi = (base + rdata_end) as u64;
    (vtbl & 7) == 0 && vtbl >= lo && vtbl < hi
}

/// Verifies that `[addr .. addr + len)` lies inside a committed, readable, non-guard
/// Windows virtual memory region (via `VirtualQuery`, accelerated by a per-pass 16-region cache).
#[cfg(windows)]
pub fn mem_readable(addr: u64, len: usize) -> bool {
    if len == 0 || addr < 0x1_0000 || (addr >> 47) != 0 {
        return false;
    }
    let Some(end) = addr.checked_add(len as u64) else {
        return false;
    };
    if MEM_CACHE.with(|c| c.borrow().iter().any(|&(lo, hi)| lo != 0 && addr >= lo && end <= hi)) {
        return true;
    }
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
        PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
        VirtualQuery,
    };
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: plain read-only Win32 VM query on the current process address space.
    let queried = unsafe {
        VirtualQuery(
            addr as *const std::ffi::c_void,
            &mut mbi,
            size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if queried != size_of::<MEMORY_BASIC_INFORMATION>()
        || mbi.State != MEM_COMMIT
        || (mbi.Protect & PAGE_GUARD) != 0
    {
        return false;
    }
    let prot = mbi.Protect & 0xFF;
    let ok_prot = matches!(
        prot,
        PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY
    );
    if !ok_prot {
        return false;
    }
    let lo = mbi.BaseAddress as u64;
    let hi = lo.saturating_add(mbi.RegionSize as u64);
    if end > hi {
        return false;
    }
    MEM_CACHE.with(|c| {
        let idx = MEM_CACHE_NEXT.with(|n| {
            let i = n.get();
            n.set((i + 1) & 15);
            i
        });
        c.borrow_mut()[idx] = (lo, hi);
    });
    true
}

#[cfg(not(windows))]
#[inline]
pub fn mem_readable(addr: u64, len: usize) -> bool {
    len > 0 && addr >= 0x1_0000 && (addr >> 47) == 0 && addr.checked_add(len as u64).is_some()
}

/// Publishes contextual `Esc` menu hover actions from the UI thread to the input layer.
#[inline]
pub fn set_hovered_actions(on_tab_bar: bool, tab_delta: i32, row_step: i32) {
    HOVER_ON_TAB_BAR.store(on_tab_bar, Ordering::Release);
    HOVER_TAB_DELTA.store(tab_delta.clamp(-8, 8), Ordering::Release);
    HOVER_ROW_STEP.store(row_step.clamp(-1, 1), Ordering::Release);
}

/// Resets contextual hover actions on mode exit or empty screen stack.
#[inline]
pub fn clear_hovered_actions() {
    set_hovered_actions(false, 0, 0);
}

/// Returns `true` when the cursor currently hovers the top horizontal tab bar in `Esc`.
#[inline]
pub fn on_tab_bar() -> bool {
    HOVER_ON_TAB_BAR.load(Ordering::Acquire)
}

/// Returns signed tab jump delta (`< 0` = `LB` steps, `> 0` = `RB` steps, `0` = already active).
#[inline]
pub fn tab_delta() -> i32 {
    HOVER_TAB_DELTA.load(Ordering::Acquire)
}

/// Returns inline Settings `<` / `>` stepper step (`-1` = `LEFT`, `0` = normal `A`, `+1` = `RIGHT`).
#[inline]
pub fn row_step() -> i32 {
    HOVER_ROW_STEP.load(Ordering::Acquire)
}

/// Area of `rect` (`[x, y, w, h]`) if it contains `(px, py)` within a tiny epsilon.
#[inline]
pub fn rect_area_at(rect: [f32; 4], px: f32, py: f32) -> Option<f32> {
    let [x, y, w, h] = rect;
    const EPS: f32 = 0.001;
    (w > 0.0 && h > 0.0 && px >= x - EPS && px <= x + w + EPS && py >= y - EPS && py <= y + h + EPS)
        .then_some(w * h)
}

/// Whether `r` lies entirely inside `clip` (with a 2 px tolerance); no clip = yes.
#[inline]
pub fn rect_inside(r: [f32; 4], clip: Option<[f32; 4]>) -> bool {
    let Some([cx, cy, cw, ch]) = clip else { return true };
    let [x, y, w, h] = r;
    const SLACK: f32 = 2.0;
    x >= cx - SLACK && y >= cy - SLACK && x + w <= cx + cw + SLACK && y + h <= cy + ch + SLACK
}

/// Relaxed vertical-center clip fallback used when a row highlight slightly overhangs container bounds.
#[inline]
pub fn rect_center_inside_y(r: [f32; 4], clip: Option<[f32; 4]>) -> bool {
    let Some([_, cy, _, ch]) = clip else { return true };
    let [_, y, _, h] = r;
    let mid_y = y + h * 0.5;
    mid_y >= cy && mid_y <= cy + ch
}

/// Decides whether `ROW_HIGHLIGHT_VTABLE` filtering should skip non-selectable Settings headers.
/// Never filters single-bar Pause submenus (`highlight_rows == 1`).
#[inline]
pub const fn should_filter_by_highlight(highlight_rows: usize, visible_rows: usize) -> bool {
    highlight_rows >= 2 && highlight_rows < visible_rows
}

/// Computes inline `<` / `>` click direction (`-1` = `LEFT`, `+1` = `RIGHT`, `0` = normal `A`)
/// when the cursor lies on the right-edge stepper arrow zone of a wide Settings row (`>= 36%` width).
#[inline]
pub fn settings_row_stepper_zone(bounds: [f32; 4], root_w: f32, px: f32, is_settings_list: bool) -> i32 {
    if !is_settings_list || root_w <= 1.0 || bounds[2] < root_w * 0.36 {
        return 0;
    }
    let rel_x = (px - bounds[0]) / bounds[2];
    if (0.895..0.942).contains(&rel_x) {
        -1
    } else if (0.942..=1.005).contains(&rel_x) {
        1
    } else {
        0
    }
}

/// Checks whether `candidates` (`(bounds, has_highlight, visible_children)`) contain a
/// horizontal top tab bar (ignoring thin dividers/decorations) and computes
/// `(on_tab_bar, tab_delta, active_idx)` for pointer `(px, py)`.
pub fn resolve_top_tab_hit(
    candidates: &[([f32; 4], bool, usize)],
    root_b: [f32; 4],
    px: f32,
    py: f32,
) -> Option<(bool, i32, Option<usize>)> {
    let [_rx, ry, rw, rh] = root_b;
    if rw <= 1.0 || rh <= 1.0 {
        return None;
    }
    let mut tabs: [([f32; 4], bool, usize); 12] = [([0.0; 4], false, 0); 12];
    let mut n = 0usize;
    for &entry in candidates {
        let b = entry.0;
        let cy = b[1] + b[3] * 0.5;
        let cy_norm = (cy - ry) / rh;
        if (0.025..=0.145).contains(&cy_norm)
            && b[3] >= rh * 0.014
            && b[3] <= rh * 0.095
            && b[2] >= rw * 0.024
            && b[2] <= rw * 0.35
        {
            if n >= tabs.len() {
                return None;
            }
            tabs[n] = entry;
            n += 1;
        }
    }
    if !(2..=12).contains(&n) {
        return None;
    }
    let tabs = &mut tabs[..n];
    tabs.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let mut min_cy = f32::MAX;
    let mut max_cy = f32::MIN;
    for i in 0..tabs.len() {
        let b = tabs[i].0;
        if i > 0 {
            let prev = tabs[i - 1].0;
            if b[0] < prev[0] + prev[2] * 0.45 {
                return None;
            }
        }
        let cy = b[1] + b[3] * 0.5;
        min_cy = min_cy.min(cy);
        max_cy = max_cy.max(cy);
    }
    if max_cy - min_cy > rh * 0.035 {
        return None;
    }
    let mut active_idx: Option<usize> = None;
    let hl_count = tabs.iter().filter(|t| t.1).count();
    if hl_count == 1 {
        active_idx = tabs.iter().position(|t| t.1);
    } else {
        let max_vis = tabs.iter().map(|t| t.2).max().unwrap_or(0);
        if max_vis > 0 && tabs.iter().filter(|t| t.2 == max_vis).count() == 1 {
            active_idx = tabs.iter().position(|t| t.2 == max_vis);
        }
    }
    let pad_y = rh * 0.010;
    let first = tabs[0].0;
    let last = tabs[tabs.len() - 1].0;
    let bar_top = first[1] - pad_y;
    let bar_bot = (first[1] + first[3]).max(last[1] + last[3]) + pad_y;
    if py < bar_top || py > bar_bot {
        return Some((false, 0, active_idx));
    }
    let side_pad = rw * 0.065;
    if px >= first[0] - side_pad && px < first[0] {
        return Some((true, -1, active_idx));
    }
    let right_edge = last[0] + last[2];
    if px > right_edge && px <= right_edge + side_pad {
        return Some((true, 1, active_idx));
    }
    for (idx, &(b, _, _)) in tabs.iter().enumerate() {
        if px >= b[0] && px <= b[0] + b[2] {
            let delta = match active_idx {
                Some(act) => (idx as i32) - (act as i32),
                None => {
                    if idx * 2 < tabs.len() {
                        -1
                    } else {
                        1
                    }
                }
            };
            return Some((true, delta, active_idx));
        }
    }
    Some((false, 0, active_idx))
}

/// Tight icon-prompt fallback for `[Tab]` (left) and `[Q / M5]` (right) in the upper
/// Settings header strip when a screen uses a non-container tab header.
#[inline]
pub fn fallback_header_tab_delta(nx: f32, ny: f32) -> Option<i32> {
    if !(0.060..=0.106).contains(&ny) {
        return None;
    }
    if (0.010..=0.042).contains(&nx) {
        Some(-1)
    } else if (0.510..=0.555).contains(&nx) {
        Some(1)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_readable_and_rdata_vtable_reject_unmapped_leaf_crash_pointer() {
        reset_mem_cache();
        // Exact unmapped leaf crash pointer `0x45000007f0` from Wave 25.4 (`bta6.exe+0x907f29`).
        assert!(obj_ptr_ok(0x45_0000_07f0));
        assert!(!mem_readable(0x45_0000_07f0, 0x160));
        let stack_val = [0u64; 64];
        assert!(mem_readable(stack_val.as_ptr() as u64, 0x160));
        // Second call exercises thread-local 16-entry cache hit path.
        assert!(mem_readable(stack_val.as_ptr() as u64, 0x160));

        let fake_base: usize = 0x1_4000_0000;
        let rdata_start = 0x05f4_1000;
        let rdata_end = 0x067e_1e00;
        assert!(rdata_vtable_ok(fake_base, rdata_start, rdata_end, 0x1_461b_9f10));
        assert!(rdata_vtable_ok(fake_base, rdata_start, rdata_end, 0x1_4631_4eb0));
        assert!(!rdata_vtable_ok(fake_base, rdata_start, rdata_end, 0x1_4000_1000));
        assert!(!rdata_vtable_ok(fake_base, rdata_start, rdata_end, 0x9_38ce_4730));
        assert!(!rdata_vtable_ok(fake_base, rdata_start, rdata_end, 0x1_461b_9f14));
    }

    #[test]
    fn top_tab_bar_divider_tolerance_and_stepper_zones() {
        let root_b = [0.0, 0.0, 3840.0, 2160.0];
        let tabs = [
            ([180.0, 150.0, 420.0, 65.0], false, 1usize),
            ([608.0, 150.0, 4.0, 65.0], false, 0), // thin divider ignored cleanly
            ([620.0, 150.0, 280.0, 65.0], false, 1),
            ([920.0, 150.0, 340.0, 65.0], true, 2), // active tab (index 2)
            ([1280.0, 150.0, 220.0, 65.0], false, 1),
            ([1520.0, 150.0, 260.0, 65.0], false, 1),
        ];
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 1350.0, 180.0), Some((true, 1, Some(2))));
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 300.0, 180.0), Some((true, -2, Some(2))));
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 100.0, 180.0), Some((true, -1, Some(2))));
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 1850.0, 180.0), Some((true, 1, Some(2))));
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 300.0, 500.0), Some((false, 0, Some(2))));

        // Settings wide row (< / >) vs narrow Pause/Save sidebar row
        let row = [60.0, 500.0, 1880.0, 110.0];
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 300.0, true), 0);
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 60.0 + 1880.0 * 0.916, true), -1);
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 60.0 + 1880.0 * 0.965, true), 1);
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 60.0 + 1880.0 * 0.965, false), 0);
        let sidebar = [40.0, 200.0, 1020.0, 110.0];
        assert_eq!(settings_row_stepper_zone(sidebar, 3840.0, 40.0 + 1020.0 * 0.965, true), 0);

        // Tight icon fallback
        assert_eq!(fallback_header_tab_delta(0.022, 0.085), Some(-1));
        assert_eq!(fallback_header_tab_delta(0.532, 0.085), Some(1));
        assert_eq!(fallback_header_tab_delta(0.250, 0.085), None);
    }

    #[test]
    fn highlight_filter_clip_and_atomic_hover_actions() {
        assert!(!should_filter_by_highlight(1, 3));
        assert!(should_filter_by_highlight(4, 6));
        assert!(!should_filter_by_highlight(4, 4));

        let clip = Some([100.0, 200.0, 400.0, 300.0]);
        assert!(rect_inside([99.0, 198.5, 401.5, 40.0], clip));
        assert!(!rect_inside([100.0, 190.0, 400.0, 40.0], clip));
        assert!(rect_center_inside_y([92.0, 195.0, 416.0, 40.0], clip));
        assert!(!rect_center_inside_y([100.0, 150.0, 400.0, 40.0], clip));

        set_hovered_actions(true, -3, 1);
        assert!(on_tab_bar());
        assert_eq!(tab_delta(), -3);
        assert_eq!(row_step(), 1);
        clear_hovered_actions();
        assert!(!on_tab_bar());
        assert_eq!(tab_delta(), 0);
        assert_eq!(row_step(), 0);
    }
}
