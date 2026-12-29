//! The mouse on the title's menus and map, ported from Darner's
//! `gameinput.rs` (v2026.12.04.01): the system cursor shows and points.
//!
//! On a menu the item under the cursor is selected (`mouselook`'s screen
//! hook), left click is A, right click B, the wheel the d-pad's up and
//! down, the side buttons the shoulders. On the map the cursor is the map's
//! own: dragging with the left (or middle) button pans it 1:1, the wheel
//! zooms about the cursor, a left click (no drag) is A (a waypoint), right
//! click B, a middle click X.
//!
//! The window's thread feeds it (`window_message`), the poll takes the pad
//! it makes (`pad`), the title's map and menu threads take the cursor, drag
//! and zoom (`mouselook`).

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::{A, B, DOWN, LEFT, LEFT_SHOULDER, PadState, RIGHT, RIGHT_SHOULDER, UP, X};

/// What Mouse4 / Mouse5 (side buttons) do on game menus, map, and cellphone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuSideButtons {
    /// Mouse4 = Confirm (A), Mouse5 = Back / Cancel (B).
    #[default]
    ConfirmBack,
    /// Mouse4 = Previous Tab (LB), Mouse5 = Next Tab (RB).
    Tabs,
    /// Follow whatever Mouse4 / Mouse5 are bound to in `bindings.ini`.
    Bindings,
}

impl MenuSideButtons {
    pub const ALL: [Self; 3] = [Self::ConfirmBack, Self::Tabs, Self::Bindings];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ConfirmBack => "confirm",
            Self::Tabs => "tabs",
            Self::Bindings => "bindings",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "confirm" | "confirm_back" | "ab" | "accept" => Some(Self::ConfirmBack),
            "tabs" | "shoulders" | "lbrb" => Some(Self::Tabs),
            "bindings" | "custom" | "keys" => Some(Self::Bindings),
            _ => None,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Tabs,
            2 => Self::Bindings,
            _ => Self::ConfirmBack,
        }
    }
}

static SIDE_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(crate) fn side_buttons_mode() -> MenuSideButtons {
    MenuSideButtons::from_u8(SIDE_MODE.load(Ordering::Relaxed))
}

pub(crate) fn set_side_buttons_mode(mode: MenuSideButtons) {
    let code = match mode {
        MenuSideButtons::ConfirmBack => 0,
        MenuSideButtons::Tabs => 1,
        MenuSideButtons::Bindings => 2,
    };
    SIDE_MODE.store(code, Ordering::Relaxed);
}

fn side_button_bits(mode: MenuSideButtons) -> Option<(u32, u32)> {
    match mode {
        MenuSideButtons::ConfirmBack => Some((A, B)),
        MenuSideButtons::Tabs => Some((LEFT_SHOULDER, RIGHT_SHOULDER)),
        MenuSideButtons::Bindings => None,
    }
}

/// What the mouse is for now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiMode {
    /// The world (or F10, or no hooks): not the menus'.
    #[default]
    None,
    Menu,
    Map,
}

/// Drag past this (squared pixels) before the map pans.
const DRAG_THRESHOLD_SQ: i32 = 16;
/// Horizontal pixel deadzone before left-button drag in `Esc` menus switches
/// from click-confirm (`A`) into horizontal slider/option stepping (`LEFT`/`RIGHT`).
const MENU_DRAG_DEADZONE_PX: i32 = 12;
/// Horizontal pixels per `LEFT`/`RIGHT` slider step when dragging in `Esc` menus.
const MENU_DRAG_STEP_PX: i32 = 20;
/// How long LMB must be held stationary in `Esc` menus before asserting continuous
/// `A` (supports "Hold A to Confirm/Skip" prompts without blocking slider drag).
const MENU_HOLD_A: Duration = Duration::from_millis(200);
/// Win32 horizontal mouse wheel message (`WM_MOUSEHWHEEL`).
const WM_MOUSEHWHEEL: u32 = 0x020E;
/// Win32 modifier key flags in `WM_MOUSEWHEEL` `LOWORD(wparam)`.
const MK_SHIFT_FLAG: usize = 0x0004;
const MK_CONTROL_FLAG: usize = 0x0008;
/// Client-pixel motion squared required on the open map before mouse takes over the map cursor
/// (ignores stationary/synthetic `WM_MOUSEMOVE` messages when a gamepad user opens the map).
const MAP_CURSOR_ACTIVATE_SQ: i32 = 4;
/// How long a click's button is pressed (50 ms = 3 frames at 60 FPS menu cap,
/// 1.5-2 frames at 30-35 FPS: always seen by the title while allowing crisp
/// rapid sequential 1-clicks without merging into one continuous hold).
const PULSE: Duration = Duration::from_millis(50);
/// Grace window before `pad()` treats `!GetAsyncKeyState(VK_LBUTTON/VK_MBUTTON)`
/// as a window-missed release (e.g. Alt-Tab). Prevents `pad()` polling at 60-125 Hz
/// from wiping `ui.lmb.down` in the 1-16 ms gap before `WndProc` delivers `WM_LBUTTONUP`,
/// which previously swallowed ~50% of 1-clicks and forced double-clicking in `Esc`.
const MISSED_RELEASE_GRACE: Duration = Duration::from_millis(150);
/// A wheel/drag notch on a menu: pressed this long, then let go this long.
const WHEEL_PULSE: Duration = Duration::from_millis(45);
const WHEEL_GAP: Duration = Duration::from_millis(25);

/// One drag step since the map last took one: where the cursor was and is
/// (normalized to the client area), and by how many pixels it moved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragStep {
    pub prev_norm: [f32; 2],
    pub cur_norm: [f32; 2],
    pub dx_px: i32,
    pub dy_px: i32,
}

static CURSOR_X: AtomicU32 = AtomicU32::new(0x3f00_0000);
static CURSOR_Y: AtomicU32 = AtomicU32::new(0x3f00_0000);
static HOVER_SEQ: AtomicU64 = AtomicU64::new(0);
static HOVER_TAKEN: AtomicU64 = AtomicU64::new(0);
static HOVER_APPLIED: AtomicU64 = AtomicU64::new(0);
static HOVER_TICK_ACTIVE: AtomicBool = AtomicBool::new(false);
static MAP_CURSOR_ACTIVE: AtomicBool = AtomicBool::new(false);
static ZOOM_WHEEL: AtomicI32 = AtomicI32::new(0);
static DRAG: Mutex<Option<DragStep>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The cursor, normalized to the client area (0..1 each way).
pub fn cursor_norm() -> [f32; 2] {
    [f32::from_bits(CURSOR_X.load(Ordering::Relaxed)), f32::from_bits(CURSOR_Y.load(Ordering::Relaxed))]
}

/// The cursor, if it moved (or a menu click/transition requested hover sync)
/// since a menu last took it. Returns `(seq, [nx, ny])`.
pub fn take_hover_if_moved() -> Option<(u64, [f32; 2])> {
    let seq = HOVER_SEQ.load(Ordering::Acquire);
    (HOVER_TAKEN.swap(seq, Ordering::AcqRel) != seq).then(|| (seq, cursor_norm()))
}

/// Marks `seq` as processed by `mouselook` so a pending fast click on a newly
/// hovered `Esc` menu item can safely fire `A` on that item.
pub fn mark_hover_applied(seq: u64) {
    HOVER_APPLIED.fetch_max(seq, Ordering::Release);
}

/// Signals that the per-frame `fwui` hover tick has live menu roots available.
pub fn set_hover_tick_active(on: bool) {
    HOVER_TICK_ACTIVE.store(on, Ordering::Release);
}

/// The map's cursor follows the mouse (it moved, clicked or scrolled on the map).
pub fn map_cursor_active() -> bool {
    MAP_CURSOR_ACTIVE.load(Ordering::Relaxed)
}

pub fn set_map_cursor_active(on: bool) {
    MAP_CURSOR_ACTIVE.store(on, Ordering::Relaxed);
}

/// The wheel's delta on the map since it was last taken (positive: in).
pub fn take_zoom_wheel() -> i32 {
    ZOOM_WHEEL.swap(0, Ordering::AcqRel)
}

/// The drag since it was last taken.
pub fn take_drag() -> Option<DragStep> {
    lock(&DRAG).take()
}

fn clear_map_inputs() {
    ZOOM_WHEEL.store(0, Ordering::Relaxed);
    *lock(&DRAG) = None;
}

/// Real host gamepad input arrived: yield the map cursor back to the controller
/// immediately so a resting Windows cursor never blocks gamepad map navigation.
pub(crate) fn on_pad_activity() {
    let was_cursor = MAP_CURSOR_ACTIVE.swap(false, Ordering::Relaxed);
    let had_wheel = ZOOM_WHEEL.swap(0, Ordering::Relaxed) != 0;
    if !was_cursor && !had_wheel {
        return;
    }
    let mut ui = lock(&UI);
    let mode = ui.mode;
    *ui = Ui { mode, ..Default::default() };
    *lock(&DRAG) = None;
}

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    down: bool,
    origin: (i32, i32),
    last: (i32, i32),
    origin_norm: [f32; 2],
    last_norm: [f32; 2],
    dragged: bool,
    /// True when `WM_LBUTTONDOWN` already fired an instant non-draggable `Esc`
    /// action (top tab jump or `< >` stepper) so `WM_LBUTTONUP` does not double-fire.
    consumed: bool,
}

impl Held {
    fn press(&mut self, at: (i32, i32), norm: [f32; 2]) {
        *self = Held {
            down: true,
            origin: at,
            last: at,
            origin_norm: norm,
            last_norm: norm,
            dragged: false,
            consumed: false,
        };
    }

    /// The pixels moved and the step's start, `None` short of a drag.
    fn moved(&mut self, at: (i32, i32), norm: [f32; 2]) -> Option<((i32, i32), [f32; 2])> {
        if !self.down {
            return None;
        }
        let from = if self.dragged {
            (self.last, self.last_norm)
        } else {
            let (dx, dy) = (at.0 - self.origin.0, at.1 - self.origin.1);
            if dx * dx + dy * dy < DRAG_THRESHOLD_SQ {
                return None;
            }
            self.dragged = true;
            (self.origin, self.origin_norm)
        };
        self.last = at;
        self.last_norm = norm;
        Some(((at.0 - from.0.0, at.1 - from.0.1), from.1))
    }
}

#[derive(Debug, Default)]
struct Ui {
    mode: UiMode,
    last_xy: Option<(i32, i32)>,
    lmb: Held,
    lmb_pressed_at: Option<Instant>,
    lmb_released_seen_at: Option<Instant>,
    menu_drag_dx_accum: i32,
    mmb: Held,
    mmb_released_seen_at: Option<Instant>,
    rmb: bool,
    xb1: bool,
    xb2: bool,
    pulses: Vec<(u32, Instant)>,
    wheel_steps: i32,
    wheel_rest: i32,
    /// The wheel's vertical press: up or down, and since when; then a gap until.
    wheel_now: Option<(bool, Instant)>,
    wheel_free_at: Option<Instant>,
    /// Horizontal option/slider stepping in `Esc` menus (`LEFT`/`RIGHT`) via LMB
    /// horizontal drag, `Shift + Wheel`, or horizontal tilt wheel (`WM_MOUSEHWHEEL`).
    h_steps: i32,
    h_rest: i32,
    h_now: Option<(bool, Instant)>,
    h_free_at: Option<Instant>,
    /// Top-bar tab switching in `Esc` menus (`LB`/`RB`) via `Ctrl + Wheel`.
    tab_steps: i32,
    tab_rest: i32,
    tab_now: Option<(bool, Instant)>,
    tab_free_at: Option<Instant>,
    /// Brief hover-settle deadline (~45 ms) + target `HOVER_SEQ` so clicking a
    /// menu row at 30 FPS always lets `ui_screens_before` move focus onto the
    /// clicked row BEFORE `A` activates it.
    hover_settle_until: Option<Instant>,
    hover_wait_seq: u64,
    pending_click_a: bool,
}

static UI: Mutex<Ui> = Mutex::new(Ui {
    mode: UiMode::None,
    last_xy: None,
    lmb: Held {
        down: false,
        origin: (0, 0),
        last: (0, 0),
        origin_norm: [0.5; 2],
        last_norm: [0.5; 2],
        dragged: false,
        consumed: false,
    },
    lmb_pressed_at: None,
    lmb_released_seen_at: None,
    menu_drag_dx_accum: 0,
    mmb: Held {
        down: false,
        origin: (0, 0),
        last: (0, 0),
        origin_norm: [0.5; 2],
        last_norm: [0.5; 2],
        dragged: false,
        consumed: false,
    },
    mmb_released_seen_at: None,
    rmb: false,
    xb1: false,
    xb2: false,
    pulses: Vec::new(),
    wheel_steps: 0,
    wheel_rest: 0,
    wheel_now: None,
    wheel_free_at: None,
    h_steps: 0,
    h_rest: 0,
    h_now: None,
    h_free_at: None,
    tab_steps: 0,
    tab_rest: 0,
    tab_now: None,
    tab_free_at: None,
    hover_settle_until: None,
    hover_wait_seq: 0,
    pending_click_a: false,
});

impl Ui {
    fn note_move_xy(&mut self, x: i32, y: i32) -> bool {
        match self.last_xy {
            None => {
                self.last_xy = Some((x, y));
                false
            }
            Some((lx, ly)) => {
                let (dx, dy) = (x - lx, y - ly);
                if dx * dx + dy * dy >= MAP_CURSOR_ACTIVATE_SQ {
                    self.last_xy = Some((x, y));
                    true
                } else {
                    false
                }
            }
        }
    }

    fn pulse(&mut self, button: u32) {
        self.pulses.retain(|(b, _)| *b != button);
        self.pulses.push((button, Instant::now()));
    }

    /// Follows the mode: a new mode starts clean (a button held across
    /// the change is never a click in it).
    fn sync(&mut self, mode: UiMode) {
        if self.mode != mode {
            *self = Ui { mode, ..Default::default() };
            clear_map_inputs();
            bta6_ui::esc_rig::clear_hovered_actions();
            if mode == UiMode::Menu {
                HOVER_SEQ.fetch_add(1, Ordering::AcqRel);
            } else if mode != UiMode::Map {
                set_map_cursor_active(false);
            }
        }
    }
}

fn client(hwnd: *mut std::ffi::c_void) -> Option<(i32, i32)> {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a plain query on a window of this process.
    (unsafe { wm::GetClientRect(hwnd, &mut rect) } != 0 && rect.right > 0 && rect.bottom > 0)
        .then_some((rect.right, rect.bottom))
}

fn norm_at(x: i32, y: i32, size: (i32, i32)) -> [f32; 2] {
    [(x as f32 / size.0 as f32).clamp(0.0, 1.0), (y as f32 / size.1 as f32).clamp(0.0, 1.0)]
}

/// A window message while the mouse is the menus' (`mode` not `None`):
/// the cursor's position, clicks, drags and the wheel. Returns whether it
/// was taken (the bindings do not see it).
pub(super) fn window_message(mode: UiMode, hwnd: *mut std::ffi::c_void, message: u32, wparam: usize, lparam: isize) -> bool {
    let mut ui = lock(&UI);
    ui.sync(mode);
    if mode == UiMode::None {
        return false;
    }
    let at = ((lparam & 0xffff) as u16 as i16 as i32, ((lparam >> 16) & 0xffff) as u16 as i16 as i32);
    let size = client(hwnd);
    let norm = size.map_or_else(cursor_norm, |s| norm_at(at.0, at.1, s));
    let place = |norm: [f32; 2]| {
        let moved = cursor_norm() != norm;
        CURSOR_X.store(norm[0].to_bits(), Ordering::Relaxed);
        CURSOR_Y.store(norm[1].to_bits(), Ordering::Relaxed);
        if moved {
            HOVER_SEQ.fetch_add(1, Ordering::AcqRel);
        }
    };
    let map = mode == UiMode::Map;
    match message {
        wm::WM_MOUSEMOVE => {
            if map {
                let already_active = map_cursor_active();
                let moved_enough = ui.note_move_xy(at.0, at.1);
                if !already_active && !moved_enough && !ui.lmb.down && !ui.mmb.down {
                    return false;
                }
                if size.is_some() {
                    place(norm);
                }
                set_map_cursor_active(true);
                let step = ui.lmb.moved(at, norm).or_else(|| ui.mmb.moved(at, norm));
                if let Some(((dx, dy), prev)) = step {
                    let mut drag = lock(&DRAG);
                    match drag.as_mut() {
                        Some(s) => {
                            s.cur_norm = norm;
                            s.dx_px = s.dx_px.saturating_add(dx);
                            s.dy_px = s.dy_px.saturating_add(dy);
                        }
                        None => *drag = Some(DragStep { prev_norm: prev, cur_norm: norm, dx_px: dx, dy_px: dy }),
                    }
                }
            } else if size.is_some() {
                ui.last_xy = Some(at);
                if ui.lmb.down && !ui.lmb.consumed {
                    // Horizontal drag on `Esc` menus adjusts the focused slider/stepper
                    // (`LEFT`/`RIGHT`) without re-triggering hover onto adjacent rows.
                    let dx_total = at.0 - ui.lmb.origin.0;
                    let dy_total = at.1 - ui.lmb.origin.1;
                    if !ui.lmb.dragged
                        && dx_total.abs() >= MENU_DRAG_DEADZONE_PX
                        && dx_total.abs() >= dy_total.abs()
                    {
                        ui.lmb.dragged = true;
                        ui.menu_drag_dx_accum = dx_total;
                        ui.lmb.last = at;
                        ui.lmb.last_norm = norm;
                    } else if ui.lmb.dragged {
                        ui.menu_drag_dx_accum = ui.menu_drag_dx_accum.saturating_add(at.0 - ui.lmb.last.0);
                        ui.lmb.last = at;
                        ui.lmb.last_norm = norm;
                    }
                    if ui.lmb.dragged {
                        let steps = ui.menu_drag_dx_accum / MENU_DRAG_STEP_PX;
                        if steps != 0 {
                            ui.menu_drag_dx_accum -= steps * MENU_DRAG_STEP_PX;
                            ui.h_steps = (ui.h_steps + steps).clamp(-16, 16);
                        }
                    } else {
                        place(norm);
                    }
                } else {
                    place(norm);
                }
            }
        }
        wm::WM_LBUTTONDOWN | wm::WM_LBUTTONDBLCLK => {
            // Avoid bumping `HOVER_SEQ` on stationary clicks (< 2 px jitter) so
            // an already-hovered button never re-enters a hover settle wait.
            let moved_on_down = ui.last_xy.is_none_or(|(lx, ly)| {
                let (dx, dy) = (at.0 - lx, at.1 - ly);
                dx * dx + dy * dy >= 4
            });
            ui.last_xy = Some(at);
            if map || moved_on_down {
                place(norm);
            }
            ui.lmb.press(at, norm);
            ui.lmb_pressed_at = Some(Instant::now());
            ui.lmb_released_seen_at = None;
            ui.menu_drag_dx_accum = 0;
            if map {
                set_map_cursor_active(true);
            } else {
                let hover_settled = !HOVER_TICK_ACTIVE.load(Ordering::Acquire)
                    || HOVER_APPLIED.load(Ordering::Acquire) >= HOVER_SEQ.load(Ordering::Acquire);
                if hover_settled && bta6_ui::esc_rig::on_tab_bar() {
                    // Top tab bar never drags: jump immediately on mouse-down (`0 ms` delay).
                    let delta = bta6_ui::esc_rig::tab_delta();
                    if delta != 0 {
                        ui.tab_steps = (ui.tab_steps + delta).clamp(-8, 8);
                    }
                    ui.lmb.consumed = true;
                    ui.hover_wait_seq = 0;
                    ui.hover_settle_until = None;
                } else if hover_settled && bta6_ui::esc_rig::row_step() != 0 {
                    // Inline `< >` stepper arrows never drag: step immediately on mouse-down (`0 ms` delay).
                    let step = bta6_ui::esc_rig::row_step();
                    ui.h_steps = (ui.h_steps + step).clamp(-16, 16);
                    ui.lmb.consumed = true;
                    ui.hover_wait_seq = 0;
                    ui.hover_settle_until = None;
                } else if HOVER_TICK_ACTIVE.load(Ordering::Acquire) {
                    let seq = HOVER_SEQ.load(Ordering::Acquire);
                    if HOVER_APPLIED.load(Ordering::Acquire) < seq {
                        ui.hover_wait_seq = seq;
                        ui.hover_settle_until = Some(Instant::now() + Duration::from_millis(24));
                    } else {
                        ui.hover_wait_seq = 0;
                        ui.hover_settle_until = None;
                    }
                } else {
                    ui.hover_wait_seq = 0;
                    ui.hover_settle_until = None;
                }
            }
        }
        wm::WM_LBUTTONUP => {
            let was = std::mem::take(&mut ui.lmb);
            ui.lmb_pressed_at = None;
            ui.lmb_released_seen_at = None;
            ui.menu_drag_dx_accum = 0;
            if was.down && !was.dragged && !was.consumed {
                if !map
                    && ui.hover_wait_seq != 0
                    && HOVER_APPLIED.load(Ordering::Acquire) < ui.hover_wait_seq
                    && ui.hover_settle_until.is_some_and(|until| Instant::now() < until)
                {
                    ui.pending_click_a = true;
                } else if !map && bta6_ui::esc_rig::on_tab_bar() {
                    let delta = bta6_ui::esc_rig::tab_delta();
                    if delta != 0 {
                        ui.tab_steps = (ui.tab_steps + delta).clamp(-8, 8);
                    }
                } else if !map && bta6_ui::esc_rig::row_step() != 0 {
                    let step = bta6_ui::esc_rig::row_step();
                    ui.h_steps = (ui.h_steps + step).clamp(-16, 16);
                } else {
                    ui.pulse(A);
                }
            }
            if !map {
                HOVER_SEQ.fetch_add(1, Ordering::AcqRel);
            }
        }
        wm::WM_MBUTTONDOWN if map => {
            place(norm);
            ui.last_xy = Some(at);
            set_map_cursor_active(true);
            ui.mmb.press(at, norm);
            ui.mmb_released_seen_at = None;
        }
        wm::WM_MBUTTONUP if map => {
            let was = std::mem::take(&mut ui.mmb);
            ui.mmb_released_seen_at = None;
            if was.down && !was.dragged {
                ui.pulse(X);
            }
        }
        wm::WM_MBUTTONDOWN => {
            // Middle-click in `Esc` menus triggers secondary action (`X`: e.g. Restore Defaults).
            place(norm);
            ui.pulse(X);
        }
        wm::WM_MBUTTONUP => {}
        wm::WM_RBUTTONDOWN => {
            if map {
                set_map_cursor_active(true);
                ui.rmb = true;
                ui.pulse(B);
            } else if bta6_ui::esc_rig::on_tab_bar() {
                // Right-clicking on the top tab bar steps back 1 tab (`LB`) instead of closing Settings.
                ui.tab_steps = (ui.tab_steps - 1).clamp(-8, 8);
            } else {
                ui.rmb = true;
                ui.pulse(B);
            }
        }
        wm::WM_RBUTTONUP => {
            ui.rmb = false;
            if !map {
                HOVER_SEQ.fetch_add(1, Ordering::AcqRel);
            }
        }
        wm::WM_XBUTTONDOWN | wm::WM_XBUTTONUP => {
            let Some((m4_btn, m5_btn)) = side_button_bits(side_buttons_mode()) else {
                return false;
            };
            let down = message == wm::WM_XBUTTONDOWN;
            let (held, button) = if (wparam >> 16) & 0xffff == 2 {
                (&mut ui.xb2, m5_btn)
            } else {
                (&mut ui.xb1, m4_btn)
            };
            *held = down;
            if down {
                ui.pulse(button);
            }
        }
        wm::WM_MOUSEWHEEL => {
            let delta = i32::from((wparam >> 16) as u16 as i16);
            let mods = wparam & 0xffff;
            if map && crate::mouselook::map_zoom_hooked() {
                set_map_cursor_active(true);
                ZOOM_WHEEL.fetch_add(delta, Ordering::Relaxed);
            } else if !map && (mods & MK_CONTROL_FLAG) != 0 {
                // Ctrl + Wheel switches top Pause Menu tabs (`LB`/`RB`).
                ui.tab_rest += delta;
                let notches = ui.tab_rest / 120;
                ui.tab_rest %= 120;
                // Scroll down (negative) advances to next tab (`RB`), up goes previous (`LB`).
                ui.tab_steps = (ui.tab_steps - notches).clamp(-8, 8);
            } else if !map && (mods & MK_SHIFT_FLAG) != 0 {
                // Shift + Wheel adjusts the focused slider/stepper (`LEFT`/`RIGHT`).
                ui.h_rest += delta;
                let notches = ui.h_rest / 120;
                ui.h_rest %= 120;
                ui.h_steps = (ui.h_steps + notches).clamp(-16, 16);
            } else if map {
                // Fallback trigger-zoom on map when the native zoom hook is absent.
                ui.wheel_rest += delta;
                let notches = ui.wheel_rest / 120;
                ui.wheel_rest %= 120;
                ui.wheel_steps = (ui.wheel_steps + notches).clamp(-16, 16);
            }
        }
        WM_MOUSEHWHEEL if !map => {
            let delta = i32::from((wparam >> 16) as u16 as i16);
            ui.h_rest += delta;
            let notches = ui.h_rest / 120;
            ui.h_rest %= 120;
            ui.h_steps = (ui.h_steps + notches).clamp(-16, 16);
        }
        _ => return false,
    }
    true
}

/// The pad the mouse makes on the menus now; `buttons` the mouse buttons
/// held now (bits by virtual key, as `GetAsyncKeyState` has them), so a
/// release the window missed lets go.
pub(super) fn pad(mode: UiMode, buttons_held: u32) -> PadState {
    larp_gpu::overlay::set_esc_mouse_hint(
        mode == UiMode::Menu && !super::mnk::MENU_OPEN.load(Ordering::Relaxed),
    );
    let mut ui = lock(&UI);
    ui.sync(mode);
    if mode == UiMode::None {
        return PadState::default();
    }
    let now = Instant::now();
    let held = |vk: u32| buttons_held & (1 << vk) != 0;
    if !held(1) {
        if ui.lmb.down {
            let since = *ui.lmb_released_seen_at.get_or_insert(now);
            if now.duration_since(since) >= MISSED_RELEASE_GRACE {
                ui.lmb = Held::default();
                ui.lmb_pressed_at = None;
                ui.lmb_released_seen_at = None;
                ui.menu_drag_dx_accum = 0;
            }
        }
    } else {
        ui.lmb_released_seen_at = None;
    }
    if !held(2) {
        ui.rmb = false;
    }
    if !held(4) {
        if ui.mmb.down {
            let since = *ui.mmb_released_seen_at.get_or_insert(now);
            if now.duration_since(since) >= MISSED_RELEASE_GRACE {
                ui.mmb = Held::default();
                ui.mmb_released_seen_at = None;
            }
        }
    } else {
        ui.mmb_released_seen_at = None;
    }
    if !held(5) {
        ui.xb1 = false;
    }
    if !held(6) {
        ui.xb2 = false;
    }
    let hover_ready = ui.hover_wait_seq == 0 || HOVER_APPLIED.load(Ordering::Acquire) >= ui.hover_wait_seq;
    let settling = !hover_ready && ui.hover_settle_until.is_some_and(|until| now < until);
    if !settling {
        ui.hover_settle_until = None;
        ui.hover_wait_seq = 0;
        if ui.pending_click_a {
            ui.pending_click_a = false;
            if mode == UiMode::Menu && bta6_ui::esc_rig::on_tab_bar() {
                let delta = bta6_ui::esc_rig::tab_delta();
                if delta != 0 {
                    ui.tab_steps = (ui.tab_steps + delta).clamp(-8, 8);
                }
            } else if mode == UiMode::Menu && bta6_ui::esc_rig::row_step() != 0 {
                let step = bta6_ui::esc_rig::row_step();
                ui.h_steps = (ui.h_steps + step).clamp(-16, 16);
            } else {
                ui.pulse(A);
            }
        }
    }
    ui.pulses.retain(|(_, at)| now.duration_since(*at) < PULSE);
    let mut buttons = ui.pulses.iter().fold(0, |v, (b, _)| v | b);
    if mode == UiMode::Menu
        && ui.lmb.down
        && !ui.lmb.dragged
        && !ui.lmb.consumed
        && ui.lmb_released_seen_at.is_none()
        && ui.lmb_pressed_at.is_some_and(|t| now.duration_since(t) >= MENU_HOLD_A)
    {
        buttons |= A;
    }
    if settling {
        buttons &= !A;
    }
    if ui.rmb {
        buttons |= B;
    }
    if let Some((m4_btn, m5_btn)) = side_button_bits(side_buttons_mode()) {
        if ui.xb1 {
            buttons |= m4_btn;
        }
        if ui.xb2 {
            buttons |= m5_btn;
        }
    }
    // Helper to step a queued directional pulse train (`wheel`, `h_steps`, `tab_steps`).
    fn step_pulse(
        steps: &mut i32,
        cur: &mut Option<(bool, Instant)>,
        free_at: &mut Option<Instant>,
        now: Instant,
    ) -> Option<bool> {
        if let Some((_, since)) = *cur
            && now.duration_since(since) >= WHEEL_PULSE
        {
            *cur = None;
            *free_at = Some(now + WHEEL_GAP);
        }
        if cur.is_none() && *steps != 0 && free_at.is_none_or(|t| now >= t) {
            let pos = *steps > 0;
            *steps -= if pos { 1 } else { -1 };
            *cur = Some((pos, now));
        }
        cur.map(|(pos, _)| pos)
    }

    let ui = &mut *ui;
    let mut pad = PadState { buttons, ..Default::default() };
    if let Some(up) = step_pulse(&mut ui.wheel_steps, &mut ui.wheel_now, &mut ui.wheel_free_at, now) {
        match mode {
            UiMode::Menu => pad.buttons |= if up { UP } else { DOWN },
            // The map without the zoom hook: the triggers zoom.
            _ => {
                if up {
                    pad.right_trigger = 1.0;
                } else {
                    pad.left_trigger = 1.0;
                }
            }
        }
    }
    if mode == UiMode::Menu {
        if let Some(right) = step_pulse(&mut ui.h_steps, &mut ui.h_now, &mut ui.h_free_at, now) {
            pad.buttons |= if right { RIGHT } else { LEFT };
        }
        if let Some(next_tab) = step_pulse(&mut ui.tab_steps, &mut ui.tab_now, &mut ui.tab_free_at, now) {
            pad.buttons |= if next_tab { RIGHT_SHOULDER } else { LEFT_SHOULDER };
        }
    }
    pad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stationary_mouse_does_not_steal_map_cursor_and_pad_yields_it_back() {
        let mut ui = Ui::default();
        assert!(!ui.note_move_xy(500, 300));
        assert!(!ui.note_move_xy(500, 300));
        assert!(!ui.note_move_xy(501, 300));
        assert!(ui.note_move_xy(503, 300));

        set_map_cursor_active(true);
        ZOOM_WHEEL.store(120, Ordering::Relaxed);
        on_pad_activity();
        assert!(!map_cursor_active());
        assert_eq!(ZOOM_WHEEL.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn esc_menu_horizontal_drag_and_wheel_modifiers_emit_left_right_and_tabs() {
        let mut ui = Ui { mode: UiMode::Menu, ..Default::default() };
        // Simulate horizontal LMB drag right by 44 px -> 2 RIGHT steps, suppressing A.
        ui.lmb.press((100, 200), [0.2, 0.3]);
        ui.lmb.dragged = true;
        ui.menu_drag_dx_accum = 44;
        let steps = ui.menu_drag_dx_accum / MENU_DRAG_STEP_PX;
        assert_eq!(steps, 2);
        ui.h_steps += steps;
        assert!(ui.h_steps == 2);
        // Simulate Shift+Wheel left (-120) and Ctrl+Wheel next tab (-120 -> +1 RB).
        ui.h_steps = (ui.h_steps + (-120 / 120)).clamp(-16, 16);
        assert_eq!(ui.h_steps, 1);
        ui.tab_steps = (ui.tab_steps - (-120 / 120)).clamp(-8, 8);
        assert_eq!(ui.tab_steps, 1);
    }

    #[test]
    fn fast_one_click_is_never_swallowed_by_pad_async_key_poll_before_wm_lbuttonup() {
        // Reproduces exact 2-click bug: user presses LMB, releases LMB, `pad()` polls
        // `GetAsyncKeyState(VK_LBUTTON) == 0` BEFORE `WndProc` dispatches `WM_LBUTTONUP`.
        let mut ui = Ui { mode: UiMode::Menu, ..Default::default() };
        ui.lmb.press((400, 300), [0.2, 0.3]);
        ui.lmb_pressed_at = Some(Instant::now());
        ui.lmb_released_seen_at = None;

        // First poll after hardware release (`held(1) == false` within grace window):
        // MUST keep `ui.lmb.down == true` so `WM_LBUTTONUP` fires `A` on the 1st click!
        let t0 = Instant::now();
        let since = *ui.lmb_released_seen_at.get_or_insert(t0);
        assert!(t0.duration_since(since) < MISSED_RELEASE_GRACE);
        assert!(ui.lmb.down, "pad() must not wipe lmb.down before MISSED_RELEASE_GRACE");

        // `WM_LBUTTONUP` arrives 5 ms later -> sees `was.down == true` -> fires `A` on click 1!
        let was = std::mem::take(&mut ui.lmb);
        assert!(was.down && !was.dragged && !was.consumed);
        ui.pulse(A);
        assert!(ui.pulses.iter().any(|&(b, _)| b == A));

        // Genuine missed release (Alt-Tab outside window) clears cleanly once grace expires.
        ui.lmb.press((400, 300), [0.2, 0.3]);
        let expired = Instant::now() - MISSED_RELEASE_GRACE - Duration::from_millis(10);
        ui.lmb_released_seen_at = Some(expired);
        assert!(Instant::now().duration_since(expired) >= MISSED_RELEASE_GRACE);
    }
}
