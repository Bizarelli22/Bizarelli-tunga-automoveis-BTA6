//! Lock-free atomic mouse & drag event bridge for `F10` and external `F4` panels.

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering};

use crate::layout::{DockMode, MenuHitMap};

/// Mouse event queued from the Win32 window thread for the `F10` menu poll loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuPointerEvent {
    Move { nx: f32, ny: f32 },
    LeftDown { nx: f32, ny: f32 },
    LeftUp { nx: f32, ny: f32 },
    RightDown { nx: f32, ny: f32 },
    Wheel { steps: i32 },
}

static EVENTS: OnceLock<Mutex<Vec<MenuPointerEvent>>> = OnceLock::new();
static HIT_MAP: OnceLock<Mutex<MenuHitMap>> = OnceLock::new();
static DOCK_MODE: AtomicU8 = AtomicU8::new(0);
static LAST_NX: AtomicU32 = AtomicU32::new(0x3f00_0000);
static LAST_NY: AtomicU32 = AtomicU32::new(0x3f00_0000);
static LEFT_DOWN: AtomicBool = AtomicBool::new(false);

/// External native overlay panel (`F4` / `BTA6_Lab`) open flag, updated cleanly
/// via `bta6_set_panel_open(u8)` from `BTA6_QoL.asi` (`kerosene.menu_opened`).
static EXTERNAL_PANEL_OPEN: AtomicBool = AtomicBool::new(false);
static EXTERNAL_PANEL_WHEEL: AtomicI32 = AtomicI32::new(0);
static EXTERNAL_PANEL_NX: AtomicU32 = AtomicU32::new(0x3f00_0000);
static EXTERNAL_PANEL_NY: AtomicU32 = AtomicU32::new(0x3f00_0000);
static EXTERNAL_PANEL_BUTTONS: AtomicU32 = AtomicU32::new(0);
static EXTERNAL_PANEL_PRESSED: AtomicU32 = AtomicU32::new(0);
static EXTERNAL_PANEL_RELEASED: AtomicU32 = AtomicU32::new(0);
static EXTERNAL_PANEL_VALID: AtomicBool = AtomicBool::new(false);

/// FFI-safe snapshot returned by `bta6_take_panel_pointer` to `BTA6_Lab.asi`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExternalPointerSnapshot {
    pub nx: f32,
    pub ny: f32,
    pub buttons: u32,
    pub pressed: u32,
    pub released: u32,
    pub wheel: i32,
    pub valid: u8,
}

fn events_lock() -> &'static Mutex<Vec<MenuPointerEvent>> {
    EVENTS.get_or_init(|| Mutex::new(Vec::with_capacity(32)))
}

fn hit_map_lock() -> &'static Mutex<MenuHitMap> {
    HIT_MAP.get_or_init(|| Mutex::new(MenuHitMap::default()))
}

/// Publishes the latest `F10` screen-space hit map after panel rasterization.
pub fn publish_hit_map(map: MenuHitMap) {
    *hit_map_lock().lock().unwrap_or_else(|e| e.into_inner()) = map;
}

/// Reads a snapshot of the active `F10` hit map.
pub fn hit_map() -> MenuHitMap {
    hit_map_lock().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Active `F10` horizontal dock placement (`Center / Right / Left`).
#[inline]
pub fn dock_mode() -> DockMode {
    DockMode::from_u8(DOCK_MODE.load(Ordering::Acquire))
}

/// Sets `F10` horizontal dock placement.
#[inline]
pub fn set_dock_mode(mode: DockMode) {
    DOCK_MODE.store(mode.as_u8(), Ordering::Release);
}

/// Cycles `Center -> Right -> Left -> Center`.
#[inline]
pub fn cycle_dock_mode() -> DockMode {
    let next = dock_mode().next();
    set_dock_mode(next);
    next
}

/// Queues a pointer event from the Win32 window thread while `F10` is open.
pub fn push_event(ev: MenuPointerEvent) {
    match ev {
        MenuPointerEvent::Move { nx, ny } => {
            LAST_NX.store(nx.to_bits(), Ordering::Relaxed);
            LAST_NY.store(ny.to_bits(), Ordering::Relaxed);
        }
        MenuPointerEvent::LeftDown { nx, ny } => {
            LAST_NX.store(nx.to_bits(), Ordering::Relaxed);
            LAST_NY.store(ny.to_bits(), Ordering::Relaxed);
            LEFT_DOWN.store(true, Ordering::Release);
        }
        MenuPointerEvent::LeftUp { nx, ny } => {
            LAST_NX.store(nx.to_bits(), Ordering::Relaxed);
            LAST_NY.store(ny.to_bits(), Ordering::Relaxed);
            LEFT_DOWN.store(false, Ordering::Release);
        }
        MenuPointerEvent::RightDown { nx, ny } => {
            LAST_NX.store(nx.to_bits(), Ordering::Relaxed);
            LAST_NY.store(ny.to_bits(), Ordering::Relaxed);
        }
        MenuPointerEvent::Wheel { .. } => {}
    }
    let mut q = events_lock().lock().unwrap_or_else(|e| e.into_inner());
    // Coalesce consecutive Move events so dragging sliders stays silky at 1000 Hz mice.
    if let MenuPointerEvent::Move { .. } = ev
        && matches!(q.last(), Some(MenuPointerEvent::Move { .. }))
    {
        *q.last_mut().unwrap() = ev;
        return;
    }
    if q.len() < 128 {
        q.push(ev);
    }
}

/// Drains all queued `F10` mouse events for the current poll tick.
pub fn drain_events() -> Vec<MenuPointerEvent> {
    let mut q = events_lock().lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *q)
}

/// Clears transient mouse button/queue state (e.g. on `F10` close or focus loss).
pub fn clear_f10_mouse() {
    LEFT_DOWN.store(false, Ordering::Release);
    events_lock().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Last known normalized cursor position inside the window.
#[inline]
pub fn last_cursor_norm() -> [f32; 2] {
    [
        f32::from_bits(LAST_NX.load(Ordering::Relaxed)),
        f32::from_bits(LAST_NY.load(Ordering::Relaxed)),
    ]
}

#[inline]
pub fn left_button_down() -> bool {
    LEFT_DOWN.load(Ordering::Acquire)
}

/// Updates whether an external native trainer panel (`F4` / `BTA6_Lab`) is open.
#[inline]
pub fn set_external_panel_open(open: bool) {
    EXTERNAL_PANEL_OPEN.store(open, Ordering::Release);
    clear_external_panel_transient();
}

#[inline]
pub fn clear_external_panel_transient() {
    EXTERNAL_PANEL_WHEEL.store(0, Ordering::Relaxed);
    EXTERNAL_PANEL_BUTTONS.store(0, Ordering::Release);
    EXTERNAL_PANEL_PRESSED.store(0, Ordering::Release);
    EXTERNAL_PANEL_RELEASED.store(0, Ordering::Release);
}

#[inline]
pub fn external_panel_open() -> bool {
    EXTERNAL_PANEL_OPEN.load(Ordering::Acquire)
}

#[inline]
pub fn push_external_panel_move(nx: f32, ny: f32) {
    EXTERNAL_PANEL_NX.store(nx.to_bits(), Ordering::Relaxed);
    EXTERNAL_PANEL_NY.store(ny.to_bits(), Ordering::Relaxed);
    EXTERNAL_PANEL_VALID.store(true, Ordering::Release);
}

/// Records a mouse button edge for the external panel (`bit`: `1` = LMB, `2` = RMB).
#[inline]
pub fn push_external_panel_button(nx: f32, ny: f32, bit: u32, down: bool) {
    push_external_panel_move(nx, ny);
    if down {
        EXTERNAL_PANEL_BUTTONS.fetch_or(bit, Ordering::AcqRel);
        EXTERNAL_PANEL_PRESSED.fetch_or(bit, Ordering::AcqRel);
    } else {
        EXTERNAL_PANEL_BUTTONS.fetch_and(!bit, Ordering::AcqRel);
        EXTERNAL_PANEL_RELEASED.fetch_or(bit, Ordering::AcqRel);
    }
}

#[inline]
pub fn push_external_panel_wheel(steps: i32) {
    EXTERNAL_PANEL_WHEEL.fetch_add(steps, Ordering::Relaxed);
}

/// Atomically drains transient edges & wheel steps while returning current pointer state.
#[inline]
pub fn take_external_panel_pointer() -> ExternalPointerSnapshot {
    ExternalPointerSnapshot {
        nx: f32::from_bits(EXTERNAL_PANEL_NX.load(Ordering::Relaxed)),
        ny: f32::from_bits(EXTERNAL_PANEL_NY.load(Ordering::Relaxed)),
        buttons: EXTERNAL_PANEL_BUTTONS.load(Ordering::Acquire),
        pressed: EXTERNAL_PANEL_PRESSED.swap(0, Ordering::AcqRel),
        released: EXTERNAL_PANEL_RELEASED.swap(0, Ordering::AcqRel),
        wheel: EXTERNAL_PANEL_WHEEL.swap(0, Ordering::AcqRel),
        valid: u8::from(EXTERNAL_PANEL_VALID.load(Ordering::Acquire)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_events_coalesce_without_losing_clicks() {
        clear_f10_mouse();
        push_event(MenuPointerEvent::Move { nx: 0.1, ny: 0.2 });
        push_event(MenuPointerEvent::Move { nx: 0.3, ny: 0.4 });
        push_event(MenuPointerEvent::LeftDown { nx: 0.3, ny: 0.4 });
        push_event(MenuPointerEvent::Move { nx: 0.5, ny: 0.4 });
        push_event(MenuPointerEvent::Move { nx: 0.6, ny: 0.4 });
        let drained = drain_events();
        assert_eq!(drained.len(), 3);
        assert_eq!(drained[0], MenuPointerEvent::Move { nx: 0.3, ny: 0.4 });
        assert_eq!(drained[1], MenuPointerEvent::LeftDown { nx: 0.3, ny: 0.4 });
        assert_eq!(drained[2], MenuPointerEvent::Move { nx: 0.6, ny: 0.4 });
    }
}
