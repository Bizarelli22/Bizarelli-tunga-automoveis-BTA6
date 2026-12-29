//! Native 1:1 mouse aiming for retail b99f876b, ported from Darner's
//! `mousehook.rs` (v2026.12.04.01; RVAs from the preferred base
//! `0x140000000`).
//!
//! `look_pull` (`0x140e4e3d0`) fills the `LookInputBlock` both cameras read
//! (`camOrbitAimRigNode::Update`, `camFirstPersonOrFreeCam::Update`) with
//! their heading and pitch deltas in radians. Its entry is hooked
//! (`larp_loader::callhook`) to take its return; when it returns, the raw
//! mouse counts gathered since (`WM_INPUT`) are scaled by the sensitivity
//! and the camera's own zoom scale (`+0x30`, `+0x34`) and added to its
//! heading (`+0x00`) and pitch (`+0x04`).
//!
//! The mouse is captured (hidden, held in the client area, its counts
//! taken) while the window has the focus, F10 is closed and the title is
//! in the world and not on a pause, frontend, shop or modal screen (its
//! globals, as Darner reads them). The weapon wheel gives the mouse back to
//! the right stick (`gameinput::mnk`).
//!
//! On the title's menus and map the cursor shows and points (Darner's map
//! and fwui hooks, below; the input side is `gameinput::menumouse`): the
//! menu item under it is selected, and the map's cursor follows it, a drag
//! pans the map and the wheel zooms about it. Not ported: the vehicle
//! camera's auto-centre.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use bta6_ui::esc_rig::{
    self, fallback_header_tab_delta, mem_readable, obj_ptr_ok, rect_area_at, rect_center_inside_y,
    rect_inside, reset_mem_cache, resolve_top_tab_hit, settings_row_stepper_zone,
    should_filter_by_highlight,
};
use larp_loader::callhook::{self, Regs};

/// The build these offsets are of.
pub const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const PREFERRED: usize = 0x1_4000_0000;
const LOOK_PULL: usize = 0x00e4_e3d0;
const LOOK_PULL_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
/// The engine's millisecond clock (u32), as `look_pull` reads it.
const ENGINE_TIME_MS: usize = 0x0abb_ef40;
const UI_FRONTEND_ACTIVE: usize = 0x0984_8c01;
const USER_PAUSE: usize = 0x0abb_e2e0;
const MENU_PAUSE: usize = 0x0abb_e2e1;
const SYS_PAUSE: usize = 0x0744_6278;
const EXTRA_PAUSE: usize = 0x0745_3ed0;
const UI_MODAL_MGR: usize = 0x09e2_4df8;
const LOCAL_PLAYER: usize = 0x0ab5_6e38;
const UI_HUD_MGR: usize = 0x0999_abd8;
const HUD_STD_STATE_VFN: usize = 0x04df_8430;
/// `joaat` hashes of HUD components.
const HUD_QUICK_SELECT: u32 = 0x2c79_0e9c;
const HUD_PAUSE_MENU: u32 = 0x01c4_6ad2;
const HUD_SHOP_MENU: u32 = 0x4ce0_2008;

/// Radians per mouse count at a zoom scale of 1 (Darner's default).
const DEFAULT_SENS: f32 = 0.0015;
/// Counts older than this when the look runs again are dropped: the
/// cameras did not run (a map, a cut-scene), and the camera must not jump.
const STALE_US: u64 = 100_000;
/// If `look_pull` has not run for this long while captured in-world, the title
/// has locked the gameplay camera (e.g. hotwiring, lockpicking, fishing).
const MINIGAME_LOCK_US: u64 = 250_000;

/// Two `i32` mouse counters packed into one `AtomicU64` so `(dx, dy)` are
/// always accumulated and drained as an indivisible pair without diagonal tearing.
struct AtomicPair(AtomicU64);

impl AtomicPair {
    const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    #[inline]
    fn pack(dx: i32, dy: i32) -> u64 {
        u64::from(dx as u32) | (u64::from(dy as u32) << 32)
    }

    #[inline]
    fn unpack(bits: u64) -> (i32, i32) {
        (bits as u32 as i32, (bits >> 32) as u32 as i32)
    }

    fn add(&self, dx: i32, dy: i32) {
        if dx == 0 && dy == 0 {
            return;
        }
        let mut cur = self.0.load(Ordering::Relaxed);
        loop {
            let (cx, cy) = Self::unpack(cur);
            let next = Self::pack(cx.wrapping_add(dx), cy.wrapping_add(dy));
            match self.0.compare_exchange_weak(cur, next, Ordering::Release, Ordering::Relaxed) {
                Ok(_) => return,
                Err(actual) => cur = actual,
            }
        }
    }

    fn take(&self) -> (i32, i32) {
        Self::unpack(self.0.swap(0, Ordering::AcqRel))
    }

    fn clear(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static AFTER: AtomicUsize = AtomicUsize::new(0);
static SENS_BITS: AtomicU32 = AtomicU32::new(0);
static ADS_SCALE_BITS: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static VEHICLE_SCALE_BITS: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static FP_SCALE_BITS: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static INVERT_Y: AtomicBool = AtomicBool::new(false);
static CAPTURED: AtomicBool = AtomicBool::new(false);
static RIGHT_STICK_OVERRIDE: AtomicBool = AtomicBool::new(false);
static STICK_ROUTED: AtomicBool = AtomicBool::new(false);
/// True when `look_pull` ran with camera look disabled on the `LookInputBlock`
/// itself (`[block + 0x34c] == 0` or zero look scale `[block + 0x20/+0x30]`),
/// meaning the game is running a camera-locked interaction/minigame while still
/// calling `look_pull` every frame.
static LOOK_LOCKED_BY_BLOCK: AtomicBool = AtomicBool::new(false);
static RAW_DELTA: AtomicPair = AtomicPair::new();
static STICK_DELTA: AtomicPair = AtomicPair::new();
/// When the look last ran (µs since start), and the block, engine tick (ms),
/// and counts it took: a second camera blending in during the same engine tick
/// (or within 1.5 ms) gets the same counts.
static LAST_LOOK_US: AtomicU64 = AtomicU64::new(0);
static LAST_LOCAL_PLAYER: AtomicU64 = AtomicU64::new(0);
static LATCH: std::sync::Mutex<(usize, u64, u32, i32, i32)> = std::sync::Mutex::new((0, 0, 0, 0, 0));
/// The window raw input was registered for (fallback path when dedicated raw thread is off).
static RAW_WINDOW: AtomicUsize = AtomicUsize::new(0);
/// True once the dedicated `HWND_MESSAGE` raw-input thread has registered mouse
/// `WM_INPUT` (`RIDEV_INPUTSINK`), decoupling mouse sampling from the title's
/// once-per-frame `PeekMessageA` pump.
static RAW_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Active `look_pull` calls on this thread: (real return, block).
    static LOOK_CALLS: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
}

fn now_us() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64 + 1
}

fn ptr_ok(at: u64) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0 && (at & 3) == 0
}

/// The look hook is in: the mouse aims 1:1.
pub fn installed() -> bool {
    BASE.load(Ordering::Acquire) != 0
}

/// Installs the look hook if mouse and keyboard is on (`bindings.ini`), its
/// `NativeAim` not off and the image (`blake3_hex`) is [`BUILD`]. Call
/// before the title runs.
pub fn install_for(blake3_hex: &str, base: usize) {
    let Some(aim) = crate::modules::gameinput::aim_settings() else { return };
    if !aim.native {
        tracing::info!("mouse aiming: through the right stick (NativeAim = 0)");
        return;
    }
    if blake3_hex != BUILD {
        tracing::info!("mouse aiming: through the right stick (no look hook for this build)");
        return;
    }
    // SAFETY: the image of [`BUILD`] at `base`, before the title runs.
    set_mode_scales(aim.ads_scale, aim.vehicle_scale, aim.first_person_scale);
    unsafe { install(base, aim.sensitivity, aim.invert_y, aim.menus) };
}

/// Installs the look hook: `base` the title's image, of [`BUILD`];
/// `sensitivity` radians per count (`None`: the default), `invert_y` up and
/// down swapped.
///
/// # Safety
/// `base` is the mapped title image of [`BUILD`], and no title thread runs.
pub unsafe fn install(base: usize, sensitivity: Option<f32>, invert_y: bool, menus: bool) {
    let sens = sensitivity.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(DEFAULT_SENS).clamp(0.00005, 0.05);
    SENS_BITS.store(sens.to_bits(), Ordering::Relaxed);
    INVERT_Y.store(invert_y, Ordering::Relaxed);
    let stub = match callhook::after_stub(look_returned) {
        Ok(stub) => stub,
        Err(e) => {
            tracing::warn!("mouse aiming: not in, its return stub was not made: {e}");
            return;
        }
    };
    AFTER.store(stub, Ordering::Relaxed);
    BASE.store(base, Ordering::Release);
    // SAFETY: the caller's promise; `hook_entry` compares the prologue first.
    match unsafe { callhook::hook_entry(base + LOOK_PULL, &LOOK_PULL_PROLOGUE, look_entered) } {
        Ok(()) => {
            tracing::info!(
                at = format_args!("{:#x}", PREFERRED + LOOK_PULL),
                sensitivity = sens,
                invert_y,
                "mouse aiming: 1:1 through the title's look (released on its menus, F10 and the weapon wheel)"
            );
            start_raw_input_thread();
            // SAFETY: as this function.
            if menus {
                unsafe { install_menus(base) };
            }
        }
        Err(e) => {
            BASE.store(0, Ordering::Release);
            tracing::warn!("mouse aiming: not in, the look's entry is not the code expected: {e}");
        }
    }
}

unsafe extern "C" fn look_entered(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved registers and return slot.
    let regs = unsafe { &mut *regs };
    let block = regs.rcx;
    if !ptr_ok(block) {
        return;
    }
    LOOK_CALLS.with(|c| c.borrow_mut().push((regs.ret, block)));
    regs.ret = AFTER.load(Ordering::Relaxed) as u64;
}

unsafe extern "C" fn look_returned(_rax: u64, slot: *mut u64) {
    let Some((ret, block)) = LOOK_CALLS.with(|c| c.borrow_mut().pop()) else {
        std::process::abort();
    };
    // SAFETY: the stub's return-address slot.
    unsafe { *slot = ret };
    // Check if the title's own `look_pull` disabled camera look on this block:
    // `0x140a050a6` zeroes heading/pitch when `[block + 0x34c] == 0`, and
    // `0x140e4e51a`/`0x140e4e52c` multiply heading/pitch by `[block + 0x20..+0x28]`
    // and `[block + 0x30..+0x38]`. When disabled, never inject 1:1 mouse deltas
    // and signal `camera_locked_for_minigame()` so mouse routes to the right stick.
    let block_locked = unsafe {
        let count = (block as *const u8).add(0x34c).cast::<u32>().read_unaligned();
        let s20 = (block as *const u8).add(0x20).cast::<f32>().read_unaligned();
        let s24 = (block as *const u8).add(0x24).cast::<f32>().read_unaligned();
        let s30 = (block as *const u8).add(0x30).cast::<f32>().read_unaligned();
        let s34 = (block as *const u8).add(0x34).cast::<f32>().read_unaligned();
        count == 0 || (s20 == 0.0 && s24 == 0.0) || (s30 == 0.0 && s34 == 0.0)
    };
    let was_locked = LOOK_LOCKED_BY_BLOCK.swap(block_locked, Ordering::Relaxed);
    if block_locked != was_locked {
        larp_gpu::framewarp::set_look_locked(block_locked);
        tracing::info!(
            locked = block_locked,
            "mouse aiming: LookInputBlock camera-look lock state changed"
        );
    }
    if block_locked {
        discard_raw();
        return;
    }
    LAST_LOOK_US.store(now_us(), Ordering::Relaxed);

    let base = BASE.load(Ordering::Relaxed);
    // SAFETY: `ENGINE_TIME_MS` lies in the mapped title image when `base != 0`.
    let now_ms = if base != 0 {
        unsafe { ((base + ENGINE_TIME_MS) as *const u32).read_unaligned() }
    } else {
        0
    };
    let base_sens = f32::from_bits(SENS_BITS.load(Ordering::Relaxed));
    // SAFETY: these are the two look scales in the live LookInputBlock.
    let zoom = |at: usize| {
        let z = unsafe { (block as *const u8).add(at).cast::<f32>().read_unaligned() };
        if z.is_finite() && (0.02..=2.0).contains(&z) { z } else { 1.0 }
    };
    let (sx, sy) = (zoom(0x30), zoom(0x34));
    let sens = effective_sensitivity(
        base_sens,
        sx,
        sy,
        f32::from_bits(ADS_SCALE_BITS.load(Ordering::Relaxed)),
        f32::from_bits(VEHICLE_SCALE_BITS.load(Ordering::Relaxed)),
        f32::from_bits(FP_SCALE_BITS.load(Ordering::Relaxed)),
        crate::vehicle::seat() != crate::vehicle::Seat::None,
        crate::firstperson::on(),
    );
    let inv_y = INVERT_Y.load(Ordering::Relaxed);
    let scale = [sens * sx, if inv_y { sens * sy } else { -sens * sy }];
    let (dx, dy) = take_delta(block as usize, now_ms, scale);
    if dx == 0 && dy == 0 {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: `block` is the live `LookInputBlock` the look just filled.
        unsafe {
            // RAGE axes: mouse right turns clockwise (heading down), mouse
            // up (dy < 0) raises the pitch.
            let dh = -(dx as f32) * sens * sx;
            let dp = if inv_y { dy as f32 } else { -(dy as f32) } * sens * sy;
            let heading = (block as *mut u8).cast::<f32>();
            let pitch = (block as *mut u8).add(0x04).cast::<f32>();
            let (h, p) = (heading.read_unaligned(), pitch.read_unaligned());
            heading.write_unaligned(if h.is_finite() { h + dh } else { dh });
            pitch.write_unaligned(if p.is_finite() { p + dp } else { dp });
            // As a pad's look would leave it: the input fresh, now.
            (block as *mut u8).add(0x8c).cast::<f32>().write_unaligned(1.0);
            (block as *mut u8).add(0x90).cast::<u32>().write_unaligned(now_ms);
            (block as *mut u8).add(0x94).write(1);
        }
    });
}

/// Decides whether a secondary camera block should reuse the latched delta from
/// the same engine tick (or within 1.5 ms if `engine_ms` is unavailable).
#[inline]
fn share_latched(
    last_block: usize,
    block: usize,
    last_us: u64,
    now: u64,
    last_ms: u32,
    engine_ms: u32,
) -> bool {
    if last_block == 0 || block == last_block {
        return false;
    }
    let dt = now.saturating_sub(last_us);
    dt < 1_500 || (engine_ms != 0 && engine_ms == last_ms && dt < 50_000)
}

/// The counts for one run of the look on `block`.
fn take_delta(block: usize, engine_ms: u32, scale: [f32; 2]) -> (i32, i32) {
    let now = now_us();
    let last = LAST_LOOK_US.swap(now, Ordering::Relaxed);
    if !CAPTURED.load(Ordering::Relaxed)
        || RIGHT_STICK_OVERRIDE.load(Ordering::Relaxed)
        || STICK_ROUTED.load(Ordering::Relaxed)
        || radial_wheel_active()
        || now.saturating_sub(last) > STALE_US
    {
        discard_raw();
        return (0, 0);
    }
    let mut latch = LATCH.lock().unwrap_or_else(|e| e.into_inner());
    let (last_block, last_us, last_ms, last_dx, last_dy) = *latch;
    if share_latched(last_block, block, last_us, now, last_ms, engine_ms) {
        return (last_dx, last_dy);
    }
    let (dx, dy) = RAW_DELTA.take();
    // Only a fresh drain advances the watermark. A second camera can reuse
    // this latch while new raw packets are already queued for the next tick.
    larp_gpu::framewarp::mark_input_consumed(scale);
    *latch = (block, now, engine_ms, dx, dy);
    (dx, dy)
}

/// Temporarily yields 1:1 mouse camera look to the analog right stick
/// (e.g. while holding `RightStickMouse` for carjacking/lockpicking/fishing).
pub(crate) fn set_right_stick_override(on: bool) {
    if RIGHT_STICK_OVERRIDE.swap(on, Ordering::Relaxed) != on {
        clear_motion();
    }
}

/// Routes raw `WM_INPUT` mouse deltas to the positional right stick (Weapon Wheel,
/// `Alt` RightStickMouse, or locked-camera minigames) instead of 1:1 camera look.
pub(crate) fn set_stick_routed(on: bool) {
    if STICK_ROUTED.swap(on, Ordering::Relaxed) != on {
        clear_motion();
    }
}

/// Returns and clears raw mouse deltas accumulated while [`set_stick_routed`] is active.
pub(crate) fn take_stick_delta() -> [i32; 2] {
    let (dx, dy) = STICK_DELTA.take();
    [dx, dy]
}

/// True when the gameplay look camera (`look_pull`) has gone idle or had its
/// look inputs locked on `LookInputBlock` while the mouse is captured in-world,
/// indicating a locked-camera minigame (hotwiring, car hijack, lockpicking, fishing).
pub(crate) fn camera_locked_for_minigame() -> bool {
    if !installed() || !CAPTURED.load(Ordering::Relaxed) {
        return false;
    }
    if LOOK_LOCKED_BY_BLOCK.load(Ordering::Relaxed) {
        return true;
    }
    let last = LAST_LOOK_US.load(Ordering::Relaxed);
    last != 0 && now_us().saturating_sub(last) >= MINIGAME_LOCK_US
}

fn discard_raw() {
    let mut latch = LATCH.lock().unwrap_or_else(|e| e.into_inner());
    *latch = (0, 0, 0, 0, 0);
    RAW_DELTA.clear();
    larp_gpu::framewarp::discard_mouse();
}

/// Discards accumulated raw mouse counts so camera transitions do not jump.
pub(crate) fn clear_motion() {
    discard_raw();
    STICK_DELTA.clear();
}

/// Returns the current live 1:1 `AimSensitivity` (radians per mouse count).
pub(crate) fn sensitivity() -> f32 {
    let bits = SENS_BITS.load(Ordering::Relaxed);
    if bits == 0 { DEFAULT_SENS } else { f32::from_bits(bits) }
}

/// Sets the live 1:1 `AimSensitivity` (clamped to `0.00005..=0.05` rad/count).
pub(crate) fn set_sensitivity(rad: f32) -> f32 {
    let clamped = if rad.is_finite() { rad } else { DEFAULT_SENS }.clamp(0.00005, 0.05);
    SENS_BITS.store(clamped.to_bits(), Ordering::Relaxed);
    clamped
}

/// Updates live vertical look inversion (`InvertY`).
pub(crate) fn set_invert_y(on: bool) {
    INVERT_Y.store(on, Ordering::Relaxed);
}

/// Updates live per-mode mouse sensitivity multipliers (`AimAdsScale`,
/// `VehicleSensScale`, `FirstPersonSensScale`), clamped to `0.2..=3.0`.
pub(crate) fn set_mode_scales(ads: f32, vehicle: f32, first_person: f32) {
    let clamp = |v: f32| if v.is_finite() { v.clamp(0.2, 3.0) } else { 1.0 };
    ADS_SCALE_BITS.store(clamp(ads).to_bits(), Ordering::Relaxed);
    VEHICLE_SCALE_BITS.store(clamp(vehicle).to_bits(), Ordering::Relaxed);
    FP_SCALE_BITS.store(clamp(first_person).to_bits(), Ordering::Relaxed);
}

/// Computes effective 1:1 mouse sensitivity for the active camera context.
#[inline]
#[allow(clippy::too_many_arguments)]
fn effective_sensitivity(
    base: f32,
    sx: f32,
    sy: f32,
    ads_scale: f32,
    vehicle_scale: f32,
    first_person_scale: f32,
    in_vehicle: bool,
    first_person: bool,
) -> f32 {
    let mut mult = 1.0f32;
    if sx < 0.95 || sy < 0.95 {
        mult *= ads_scale;
    }
    if in_vehicle {
        mult *= vehicle_scale;
    }
    if first_person {
        mult *= first_person_scale;
    }
    (base * mult).clamp(0.00002, 0.15)
}

#[cfg(test)]
mod mode_scale_tests {
    use super::*;

    #[test]
    fn effective_sensitivity_applies_ads_vehicle_and_first_person_scales() {
        let base = 0.0020;
        // Normal on-foot hipfire -> unchanged
        assert!((effective_sensitivity(base, 1.0, 1.0, 0.5, 1.5, 1.25, false, false) - base).abs() < 1e-6);
        // ADS zoom (sx < 0.95) -> 0.5x
        assert!((effective_sensitivity(base, 0.6, 0.6, 0.5, 1.5, 1.25, false, false) - 0.0010).abs() < 1e-6);
        // Vehicle + first-person -> 1.5 * 1.25 = 1.875x
        assert!((effective_sensitivity(base, 1.0, 1.0, 0.5, 1.5, 1.25, true, true) - 0.00375).abs() < 1e-6);
    }
}

/// Scales the live 1:1 `AimSensitivity` multiplier by `factor` (clamped to
/// `0.00005..=0.05` radians/count) and returns the new value.
pub(crate) fn adjust_sensitivity(factor: f32) -> f32 {
    let mut cur = SENS_BITS.load(Ordering::Relaxed);
    loop {
        let base = if cur == 0 { DEFAULT_SENS } else { f32::from_bits(cur) };
        let next = (base * factor).clamp(0.00005, 0.05);
        match SENS_BITS.compare_exchange_weak(
            cur,
            next.to_bits(),
            Ordering::AcqRel,
            Ordering::Relaxed,
        ) {
            Ok(_) => return next,
            Err(observed) => cur = observed,
        }
    }
}

/// Whether the mouse is captured for the look now.
pub fn captured() -> bool {
    CAPTURED.load(Ordering::Relaxed)
}

/// Captures the mouse (`on`) for the look in `hwnd`, or lets it go: held in
/// the client area while captured. Called every poll; the counts gathered
/// while not captured are dropped.
pub fn set_captured(hwnd: *mut std::ffi::c_void, on: bool) {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ClipCursor, GetClientRect};
    let was = CAPTURED.swap(on, Ordering::Relaxed);
    if !on {
        discard_raw();
        STICK_DELTA.clear();
        if was {
            // SAFETY: releases the clip.
            unsafe { ClipCursor(std::ptr::null()) };
        }
        return;
    }
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a window of this process; plain queries and a clip.
    unsafe {
        if GetClientRect(hwnd, &mut rect) == 0 {
            return;
        }
        let mut tl = POINT { x: rect.left, y: rect.top };
        let mut br = POINT { x: rect.right, y: rect.bottom };
        if ClientToScreen(hwnd, &mut tl) == 0 || ClientToScreen(hwnd, &mut br) == 0 || br.x - tl.x <= 4 || br.y - tl.y <= 4 {
            return;
        }
        let clip = RECT { left: tl.x + 1, top: tl.y + 1, right: br.x - 1, bottom: br.y - 1 };
        ClipCursor(&clip);
    }
}

fn raw_thread_enabled() -> bool {
    !matches!(
        std::env::var("LARP_MOUSE_RAW_THREAD").ok().as_deref().map(str::trim),
        Some("0" | "off" | "OFF" | "false" | "FALSE" | "no" | "NO")
    )
}

unsafe extern "system" fn raw_wndproc(
    hwnd: *mut std::ffi::c_void,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_INPUT};
    if msg == WM_INPUT && CAPTURED.load(Ordering::Relaxed) {
        raw_input(lparam);
    }
    // SAFETY: Win32 requires DefWindowProcW on WM_INPUT so the system frees the input buffer.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Spawns a dedicated `HWND_MESSAGE` thread receiving mouse `WM_INPUT` via
/// `RIDEV_INPUTSINK` so raw mouse reports accumulate in real time (1000 Hz+)
/// instead of being batched behind the title's once-per-frame `PeekMessageA`
/// pump (which caused periodic zero-delta stalls and double-delta camera jumps
/// at locked frame rates).
fn start_raw_input_thread() {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if !raw_thread_enabled() {
        tracing::info!("mouse aiming: dedicated raw-input thread disabled (LARP_MOUSE_RAW_THREAD=0); using game window pump");
        return;
    }
    STARTED.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        let spawned = std::thread::Builder::new()
            .name("vodka-raw-mouse".into())
            .spawn(move || {
                use windows_sys::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS;
                use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
                use windows_sys::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
                };
                use windows_sys::Win32::UI::Input::{
                    RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices,
                };
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    CreateWindowExW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
                    RegisterClassExW, WNDCLASSEXW,
                };
                // SAFETY: raising this lightweight I/O thread avoids mouse jitter under heavy CPU load.
                unsafe {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                }
                let class_name: Vec<u16> = "VodkaRawMouseInput\0".encode_utf16().collect();
                // SAFETY: null requests the current executable's HMODULE.
                let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: Some(raw_wndproc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinstance,
                    hIcon: std::ptr::null_mut(),
                    hCursor: std::ptr::null_mut(),
                    hbrBackground: std::ptr::null_mut(),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                    hIconSm: std::ptr::null_mut(),
                };
                // SAFETY: valid WNDCLASSEXW with static wndproc and NUL-terminated class name.
                if unsafe { RegisterClassExW(&wc) } == 0 {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS as i32) {
                        let _ = tx.send(Err(format!("RegisterClassExW failed: {err}")));
                        return;
                    }
                }
                // SAFETY: creates a hidden message-only window owned by this thread.
                let hwnd = unsafe {
                    CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        std::ptr::null(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        std::ptr::null_mut(),
                        hinstance,
                        std::ptr::null(),
                    )
                };
                if hwnd.is_null() {
                    let err = std::io::Error::last_os_error();
                    let _ = tx.send(Err(format!("CreateWindowExW(HWND_MESSAGE) failed: {err}")));
                    return;
                }
                let rid = RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x02,
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                };
                // SAFETY: registers mouse raw input for this thread's message-only window.
                if unsafe { RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
                    let err = std::io::Error::last_os_error();
                    let _ = tx.send(Err(format!("RegisterRawInputDevices failed: {err}")));
                    return;
                }
                RAW_THREAD_ACTIVE.store(true, Ordering::Release);
                let _ = tx.send(Ok(()));
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                // SAFETY: blocking message loop dedicated solely to our hidden raw-input window.
                while unsafe { GetMessageW(&mut msg, hwnd, 0, 0) } > 0 {
                    unsafe { DispatchMessageW(&msg) };
                }
                RAW_THREAD_ACTIVE.store(false, Ordering::Release);
            });
        match spawned {
            Ok(_) => match rx.recv_timeout(std::time::Duration::from_millis(500)) {
                Ok(Ok(())) => {
                    tracing::info!(
                        "mouse aiming: dedicated raw-input thread active (decoupled from game window pump)"
                    );
                }
                Ok(Err(why)) => {
                    tracing::warn!(
                        why,
                        "mouse aiming: dedicated raw-input thread unavailable; falling back to game window pump"
                    );
                }
                Err(_) => {
                    tracing::warn!(
                        "mouse aiming: dedicated raw-input thread timed out starting; falling back to game window pump"
                    );
                }
            },
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "mouse aiming: could not spawn raw-input thread; falling back to game window pump"
                );
            }
        }
    });
}

/// A window message for the look: when the dedicated raw-input thread is not
/// active, raw input is registered on the game window and `WM_INPUT` counts are
/// gathered while captured. Every message goes on to the window.
pub fn window_message(hwnd: *mut std::ffi::c_void, message: u32, lparam: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_INPUT;
    if !installed() || hwnd.is_null() || RAW_THREAD_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    // The window with the focus (the title's or the one shown in), on its
    // own thread; again only when the focus moves to another of ours.
    // SAFETY: a plain query.
    let foreground = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    if foreground == hwnd && RAW_WINDOW.swap(hwnd as usize, Ordering::Relaxed) != hwnd as usize {
        register_raw(hwnd);
    }
    if message == WM_INPUT && CAPTURED.load(Ordering::Relaxed) {
        raw_input(lparam);
    }
}

fn register_raw(hwnd: *mut std::ffi::c_void) {
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RegisterRawInputDevices};
    // The mouse (generic desktop page, usage 2), its messages to `hwnd`.
    let rid = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: 0, hwndTarget: hwnd };
    // SAFETY: one device entry for a window of this process, on its thread.
    if unsafe { RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        tracing::warn!(error = %std::io::Error::last_os_error(), "mouse aiming: raw mouse input not registered");
    } else {
        tracing::info!("mouse aiming: raw mouse input registered on the game window");
    }
}

fn raw_input(lparam: isize) {
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTHEADER, RID_INPUT, RIM_TYPEMOUSE,
    };
    let mut buf = [0u64; 8];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: a buffer as large as a mouse's RAWINPUT (48 bytes on x64).
    let read = unsafe {
        GetRawInputData(lparam as HRAWINPUT, RID_INPUT, buf.as_mut_ptr().cast(), &mut size, size_of::<RAWINPUTHEADER>() as u32)
    };
    if read == u32::MAX || (read as usize) < size_of::<RAWINPUTHEADER>() {
        return;
    }
    // SAFETY: aligned, and at least the header was read.
    let raw = unsafe { &*(buf.as_ptr() as *const RAWINPUT) };
    if raw.header.dwType != RIM_TYPEMOUSE {
        return;
    }
    // SAFETY: a mouse's input.
    let mouse = unsafe { &raw.data.mouse };
    // Relative motion only (a tablet's absolute positions are left out).
    if mouse.usFlags & MOUSE_MOVE_ABSOLUTE as u16 == 0 {
        if mouse.lLastX != 0 || mouse.lLastY != 0 {
            crate::vehicle::note_mouse_motion();
        }
        // Require at least 4 raw counts in a single packet so nudging the desk
        // does not switch live prompts back to keyboard/mouse.
        if mouse.lLastX.saturating_abs().saturating_add(mouse.lLastY.saturating_abs()) >= 4 {
            crate::modules::gameinput::note_input(crate::modules::gameinput::LastInput::KeyboardMouse);
        }
        if STICK_ROUTED.load(Ordering::Relaxed) {
            STICK_DELTA.add(mouse.lLastX, mouse.lLastY);
        } else {
            // Serialize the pair of writes with the drain in take_delta.
            let _guard = larp_gpu::framewarp::active()
                .then(|| LATCH.lock().unwrap_or_else(|e| e.into_inner()));
            RAW_DELTA.add(mouse.lLastX, mouse.lLastY);
            larp_gpu::framewarp::record_mouse_counts(mouse.lLastX, mouse.lLastY);
        }
    }
}

/// Whether a HUD component of `hash` shows, in the HUD manager's sorted
/// table (`entries`, `count` 16-byte entries), as the title's
/// `0x1452295a0` judges it.
///
/// # Safety
/// `entries` points at `count` entries of the live table.
unsafe fn hud_comp_visible(base: usize, entries: u64, count: usize, hash: u32) -> bool {
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let entry = entries + (mid * 16) as u64;
        // SAFETY: inside the table (the caller).
        let entry_hash = unsafe { (entry as *const u32).read_unaligned() };
        match entry_hash.cmp(&hash) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                // SAFETY: pointers checked before each read.
                unsafe {
                    let comp = ((entry + 8) as *const u64).read_unaligned();
                    if !ptr_ok(comp) {
                        return false;
                    }
                    let vtbl = (comp as *const u64).read_unaligned();
                    if !ptr_ok(vtbl) || ((vtbl + 0x28) as *const u64).read_unaligned() != (base + HUD_STD_STATE_VFN) as u64 {
                        return false;
                    }
                    if ((comp + 0x3a) as *const u8).read() != 2 || ((comp + 0x38) as *const u16).read_unaligned() != 0 {
                        return false;
                    }
                    let vis = ((comp + 0x34) as *const u32).read_unaligned();
                    return (vis & 2) != 0 || (vis & 1) == 0;
                }
            }
        }
    }
    false
}

/// The HUD manager's table: (entries, count), where it reads.
///
/// # Safety
/// `base` is the title's image of [`BUILD`].
unsafe fn hud_table(base: usize) -> Option<(u64, usize)> {
    // SAFETY: the image's data (the caller), pointers checked.
    unsafe {
        let mgr = ((base + UI_HUD_MGR) as *const u64).read_unaligned();
        if !ptr_ok(mgr) {
            return None;
        }
        let entries = ((mgr + 0x20) as *const u64).read_unaligned();
        let count = ((mgr + 0x28) as *const u16).read_unaligned() as usize;
        ((1..=4096).contains(&count) && ptr_ok(entries)).then_some((entries, count))
    }
}

/// The weapon / equipment / radio wheel shows (and no pause or shop menu).
pub fn radial_wheel_active() -> bool {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || map_active() {
        return false;
    }
    // SAFETY: `BASE` is set only for the image of [`BUILD`].
    unsafe {
        let byte = |rva: usize| *((base + rva) as *const u8);
        if byte(UI_FRONTEND_ACTIVE) != 0
            || byte(USER_PAUSE) != 0
            || byte(MENU_PAUSE) != 0
            || byte(SYS_PAUSE) != 0
            || ((base + LOCAL_PLAYER) as *const u64).read_unaligned() == 0
        {
            return false;
        }
        let Some((entries, count)) = hud_table(base) else { return false };
        if hud_comp_visible(base, entries, count, HUD_PAUSE_MENU) || hud_comp_visible(base, entries, count, HUD_SHOP_MENU) {
            return false;
        }
        hud_comp_visible(base, entries, count, HUD_QUICK_SELECT)
    }
}

/// Why the mouse is not the look's now, of the title's screens: frontend,
/// pause, no player yet, the pause or shop menu, a modal; `None` in the
/// world (the weapon wheel included).
pub fn menu_or_paused() -> Option<&'static str> {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    if map_active() {
        return Some("map");
    }
    // SAFETY: `BASE` is set only for the image of [`BUILD`].
    unsafe {
        let byte = |rva: usize| *((base + rva) as *const u8);
        if byte(UI_FRONTEND_ACTIVE) != 0 {
            return Some("frontend");
        }
        if byte(USER_PAUSE) != 0 {
            return Some("user_pause");
        }
        if byte(MENU_PAUSE) != 0 {
            return Some("menu_pause");
        }
        if byte(SYS_PAUSE) != 0 {
            return Some("sys_pause");
        }
        let local_player = ((base + LOCAL_PLAYER) as *const u64).read_unaligned();
        if local_player == 0 {
            return Some("no_local_player");
        }
        let prev_player = LAST_LOCAL_PLAYER.swap(local_player, Ordering::Relaxed);
        if prev_player != 0 && prev_player != local_player {
            // Character switch (Jason <-> Lucia or ped swap): clear stale minigame/camera locks
            // so 1:1 mouse aiming binds cleanly to the new protagonist's camera immediately.
            LOOK_LOCKED_BY_BLOCK.store(false, Ordering::Relaxed);
            STICK_ROUTED.store(false, Ordering::Relaxed);
            RIGHT_STICK_OVERRIDE.store(false, Ordering::Relaxed);
            LAST_LOOK_US.store(now_us(), Ordering::Relaxed);
            clear_motion();
            tracing::info!(prev_player, local_player, "mouse aiming: local player changed; reset camera-lock state");
        }
        if let Some((entries, count)) = hud_table(base) {
            if hud_comp_visible(base, entries, count, HUD_PAUSE_MENU) {
                return Some("pause_menu");
            }
            if hud_comp_visible(base, entries, count, HUD_SHOP_MENU) {
                return Some("shop_menu");
            }
            if hud_comp_visible(base, entries, count, HUD_QUICK_SELECT) {
                return None;
            }
        }
        if ((base + EXTRA_PAUSE) as *const u32).read_unaligned() != 0 {
            return Some("extra_pause");
        }
        let modal = ((base + UI_MODAL_MGR) as *const u64).read_unaligned();
        if ptr_ok(modal) && ((modal + 0x14) as *const u32).read_unaligned() != 0 {
            return Some("modal");
        }
    }
    None
}

// ---- The map and the menus (Darner's map and fwui hooks) ----

const MAP_MGR: usize = 0x074f_c260;
const MAP_INPUT_HANDLER_VTABLE: usize = 0x061b_ae50;
const MAP_UPDATE_ENTRY: usize = 0x0232_2ea0;
const MAP_UPDATE_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
const MAP_BIND_INPUT: usize = 0x0232_3df0;
const MAP_BIND_PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40];
const MAP_UNBIND_INPUT: usize = 0x0232_2a20;
const MAP_UNBIND_PROLOGUE: [u8; 5] = [0x56, 0x48, 0x83, 0xec, 0x20];
const MAP_UNBIND_CHECK: [u8; 10] = [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x83, 0x79, 0x48, 0x00];
const MAP_DTOR_ENTRY: usize = 0x0232_2dc0;
const MAP_DTOR_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28];
const MAP_GET_CAM_SITE: usize = 0x0232_2ec3;
const MAP_GET_CAM_TARGET: usize = 0x0232_4020;
const MAP_CENTER_CURSOR_SITE: usize = 0x0232_3392;
const MAP_ADD_TARGET_DELTA: usize = 0x022d_aac0;
const MAP_ADD_TARGET_DELTA_PROLOGUE: [u8; 5] = [0x56, 0x48, 0x83, 0xec, 0x60];
const MAP_ZOOM_STEP_PIVOT: usize = 0x022d_af20;
const MAP_ZOOM_STEP_PIVOT_PROLOGUE: [u8; 12] = [0x48, 0x83, 0xec, 0x28, 0x48, 0x83, 0xb9, 0xc0, 0x01, 0x00, 0x00, 0x00];
const MAP_SCREEN_NORM_TO_WORLD: usize = 0x022d_a8c0;
const MAP_SCREEN_NORM_TO_WORLD_PROLOGUE: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xce];
const MAP_SET_INTERIOR_MODE: usize = 0x022d_a980;
const MAP_SET_INTERIOR_MODE_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48];
const MAP_ON_DRAG_POST: usize = 0x022c_9be0;
const MAP_ON_DRAG_POST_PROLOGUE: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x40, 0xc4, 0xe2, 0x79];
const MAP_SET_CURSOR_NORM: usize = 0x0232_46d0;
const MAP_SET_CURSOR_NORM_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x50, 0xc5];
const MAP_INIT_CURSOR: usize = 0x0232_4060;
const MAP_INIT_CURSOR_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x48, 0x89];
const MAP_SET_CURSOR_ACTIVE: usize = 0x0232_40c0;
const MAP_SET_CURSOR_ACTIVE_PROLOGUE: [u8; 8] = [0x48, 0x81, 0xc1, 0x59, 0x01, 0x00, 0x00, 0x45];
const MAP_MARK_PANNED: usize = 0x0232_4120;
const MAP_MARK_PANNED_PROLOGUE: [u8; 8] = [0x38, 0x91, 0x5b, 0x01, 0x00, 0x00, 0x75, 0x01];
const MAP_MGR_RESET_IDLE: usize = 0x022d_dfc0;
const MAP_MGR_RESET_IDLE_PROLOGUE: [u8; 8] = [0xc7, 0x81, 0xb8, 0x04, 0x00, 0x00, 0x00, 0x00];
/// The map counts as open this long after its handler last updated.
const MAP_UPDATE_STALE_US: u64 = 250_000;
/// Map drag: Darner's default 2.5, at which the map follows the cursor 1:1.
const MAP_DRAG_SENS: f32 = 2.5;

const UI_SCREENS_LOOP: usize = 0x022b_f310;
const UI_SCREENS_LOOP_PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20];
/// Per-frame `ui_subsystem::Update(ui_subsys, dt)` called from both the pause/frontend
/// tick (`0x0cab1c5`) and the main game tick (`0x22afbc5`) on the UI thread.
const UI_SUBSYSTEM_UPDATE: usize = 0x00ca_b2f0;
const UI_SUBSYSTEM_UPDATE_PROLOGUE: [u8; 11] = [0x56, 0x48, 0x83, 0xec, 0x30, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x20];
/// `fwuiFocusService::OnEvent` (`VTABLE_619e180 + 0x20`) and `fwuiFocusService::~fwuiFocusService`:
/// captures every live `fwuiFocusService*` instance (across all 4 constructors in the binary,
/// including Pause/Settings menus) and clears it deterministically on destruction.
const FWUI_FOCUS_SVC_ON_EVENT: usize = 0x0583_f9b0;
const FWUI_FOCUS_SVC_ON_EVENT_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
const FWUI_FOCUS_SVC_DTOR: usize = 0x022b_c100;
const FWUI_FOCUS_SVC_DTOR_PROLOGUE: [u8; 9] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28];
const UI_MGR_OFFSET: u64 = 0x2c8;
const UI_MGR_FOCUS_SVC_OFF: u64 = 0x1118;
/// Set to `1` at `0x1423bfa06` after `fwuiFocusService` is constructed and cleared
/// to `0` at `0x1423bf67b` during shutdown (`0x1423bf550`).
const UI_MGR_INITIALIZED_OFF: u64 = 0x113a;
const FWUI_FOCUS_SVC_VTABLE: usize = 0x0619_e180;
const FOCUS_CONTROLLER_VTABLE: usize = 0x061b_9f10;
const FOCUS_MANAGER_VTABLE: usize = 0x0631_4eb0;
/// `.rdata` virtual address bounds of `game_scarlett_master.exe` (build `b99f876b`):
/// every legitimate `fwuiWidget` / `fwuiBehavior` vtable lives inside this range.
const RDATA_START: usize = 0x05f4_1000;
const RDATA_END: usize = 0x067e_1e00;
/// `fwuiWidget::AsContainer(fwuiWidget*)` — exact engine RTTI check guarding
/// `m_childrenCount (+0x16c)` and `m_children (+0x170)` (leaf widgets overlap
/// `+0x16c/+0x170` with non-pointer fields).
const FWUI_AS_CONTAINER: usize = 0x0059_3240;
const FWUI_AS_CONTAINER_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8d];
const FWUI_GET_BOUNDS: usize = 0x0108_abf0;
const FWUI_GET_BOUNDS_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0x48];
/// `fwuiWidget::IsFocusable(fwuiWidget*)` — checked by `CTRL_SET_TARGET` (`0x232f334`)
/// and `MGR_SET_TARGET` (`0x2a28852`). Takes `fwuiWidget*`, never a focus behavior.
const FWUI_WIDGET_IS_FOCUSABLE: usize = 0x00c8_0b90;
const FWUI_WIDGET_IS_FOCUSABLE_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x48];
const FWUI_DYN_LIST_WIDGET: usize = 0x008e_84e0;
const FWUI_DYN_LIST_WIDGET_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8d];
const FWUI_LIST_ITEM_ID0: usize = 0x02a2_bc50;
const FWUI_LIST_ITEM_ID0_PROLOGUE: [u8; 8] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd6];
const FWUI_CTRL_PROCESS_FOCUS: usize = 0x0232_e580;
const FWUI_CTRL_PROCESS_FOCUS_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57];
const FWUI_CTRL_SET_TARGET: usize = 0x0232_f300;
const FWUI_CTRL_SET_TARGET_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
const FWUI_MGR_PROCESS_FOCUS: usize = 0x02a2_8670;
const FWUI_MGR_PROCESS_FOCUS_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
const FWUI_MGR_SET_TARGET: usize = 0x02a2_8820;
const FWUI_MGR_SET_TARGET_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57];

static MAP_CAM_AFTER: AtomicUsize = AtomicUsize::new(0);
static LIVE_MAP_HANDLER: AtomicUsize = AtomicUsize::new(0);
static LIVE_MAP_CAM: AtomicUsize = AtomicUsize::new(0);
static LAST_MAP_UPDATE_US: AtomicU64 = AtomicU64::new(0);
static MAP_HOOKED: AtomicBool = AtomicBool::new(false);
static MAP_ZOOM_HOOKED: AtomicBool = AtomicBool::new(false);
static MAP_HELPERS_OK: AtomicBool = AtomicBool::new(false);
static MAP_RAYCAST_OK: AtomicBool = AtomicBool::new(false);
static LOGGED_MAP: AtomicBool = AtomicBool::new(false);
/// Re-entrancy guard around `apply_menu_hover_on_roots`.
static HOVER_BUSY: AtomicBool = AtomicBool::new(false);
/// Registry of live `fwuiFocusService*` instances captured via `OnEvent` and cleared in `dtor`.
static LIVE_FOCUS_SVCS: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
/// The menus' and the map's mouse is on (`MenuMouse`, its hooks tried).
static MENUS_ON: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Active `get_map_cam` calls from the map's update on this thread: the real return.
    static MAP_CAM_CALLS: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

#[inline]
fn rdata_vtable_ok(base: usize, vtbl: u64) -> bool {
    esc_rig::rdata_vtable_ok(base, RDATA_START, RDATA_END, vtbl)
}

use crate::modules::gameinput::menumouse::{self as mm, UiMode};

/// What the mouse is for now: the map, a menu, or the world (also with F10
/// open, or without the hooks).
pub fn ui_mode() -> UiMode {
    if !MENUS_ON.load(Ordering::Relaxed) || crate::modules::gameinput::f10_open() {
        return UiMode::None;
    }
    if map_active() {
        return UiMode::Map;
    }
    if menu_or_paused().is_some() { UiMode::Menu } else { UiMode::None }
}

/// The wheel zooms the map about the cursor (else the triggers zoom it).
pub fn map_zoom_hooked() -> bool {
    MAP_ZOOM_HOOKED.load(Ordering::Relaxed)
}

fn image_bytes(base: usize, rva: usize, n: usize) -> &'static [u8] {
    // SAFETY: inside the image of [`BUILD`] (its offsets).
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, n) }
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct Vec4([f32; 4]);

#[repr(C)]
struct HitTarget {
    widget: u64,
    slot_idx: i32,
    sub_idx: i32,
    item_id0: i32,
    item_id1: i32,
}

impl HitTarget {
    fn widget(widget: u64) -> Self {
        Self { widget, slot_idx: -1, sub_idx: -1, item_id0: -1, item_id1: -1 }
    }
}

unsafe fn widget_from_holder(holder: u64) -> Option<u64> {
    if !ptr_ok(holder) || !mem_readable(holder, 0x18) {
        return None;
    }
    // SAFETY: a widget holder (`0x14530dc70` reads `+0x10`), memory range verified readable.
    let w = unsafe { ((holder + 0x10) as *const u64).read_unaligned() };
    ptr_ok(w).then_some(w)
}

unsafe fn widget_visible(w: u64) -> bool {
    if !ptr_ok(w) {
        return false;
    }
    // SAFETY: an `fwuiWidget`; as `0x14530e200` reads its visibility.
    unsafe {
        ptr_ok((w as *const u64).read_unaligned())
            && ((w + 0x148) as *const u32).read_unaligned() & 0x400 == 0
            && ((w + 0x153) as *const u8).read() == 1
            && ((w + 0x155) as *const u8).read() == 1
    }
}

unsafe fn map_handler_bound(base: usize, handler: u64) -> bool {
    if base == 0 || !ptr_ok(handler) {
        return false;
    }
    // SAFETY: checked pointer; the handler's vtable, its behaviour active
    // (`+0x3c`) and its input bound (`+0x48`).
    unsafe {
        (handler as *const u64).read_unaligned() == (base + MAP_INPUT_HANDLER_VTABLE) as u64
            && ((handler + 0x3c) as *const u8).read() != 0
            && ptr_ok(((handler + 0x48) as *const u64).read_unaligned())
    }
}

unsafe fn map_active_at(base: usize, handler: u64, cam: u64, recent: bool) -> bool {
    // SAFETY: the handler checked first; the camera a visible widget with a viewport.
    unsafe {
        if !recent || !map_handler_bound(base, handler) {
            return false;
        }
        let cam = if ptr_ok(cam) && cam & 0x0f == 0 {
            cam
        } else {
            match widget_from_holder(((handler + 0x30) as *const u64).read_unaligned()) {
                Some(c) => c,
                None => return false,
            }
        };
        widget_visible(cam) && ptr_ok(((cam + 0x1c0) as *const u64).read_unaligned())
    }
}

/// The title's map is open and updating.
pub fn map_active() -> bool {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !MAP_HOOKED.load(Ordering::Relaxed) {
        return false;
    }
    let last = LAST_MAP_UPDATE_US.load(Ordering::Acquire);
    let recent = last != 0 && now_us().saturating_sub(last) <= MAP_UPDATE_STALE_US;
    // SAFETY: the image of [`BUILD`].
    unsafe {
        map_active_at(
            base,
            LIVE_MAP_HANDLER.load(Ordering::Acquire) as u64,
            LIVE_MAP_CAM.load(Ordering::Acquire) as u64,
            recent,
        )
    }
}

fn forget_map() {
    LIVE_MAP_HANDLER.store(0, Ordering::Release);
    LIVE_MAP_CAM.store(0, Ordering::Release);
    LAST_MAP_UPDATE_US.store(0, Ordering::Release);
    mm::set_map_cursor_active(false);
}

unsafe extern "C" fn map_update_entered(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved registers.
    let handler = unsafe { (*regs).rcx };
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: checked pointers.
    unsafe {
        if base == 0
            || !ptr_ok(handler)
            || (handler as *const u64).read_unaligned() != (base + MAP_INPUT_HANDLER_VTABLE) as u64
        {
            return;
        }
        if map_handler_bound(base, handler) {
            LIVE_MAP_HANDLER.store(handler as usize, Ordering::Release);
            LAST_MAP_UPDATE_US.store(now_us().max(1), Ordering::Release);
        } else if LIVE_MAP_HANDLER.load(Ordering::Relaxed) == handler as usize {
            forget_map();
        }
    }
}

unsafe extern "C" fn map_bind_entered(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved registers.
    let handler = unsafe { (*regs).rcx };
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: checked pointers.
    unsafe {
        if !map_handler_bound(base, handler) {
            return;
        }
        LIVE_MAP_HANDLER.store(handler as usize, Ordering::Release);
        LAST_MAP_UPDATE_US.store(now_us().max(1), Ordering::Release);
        if let Some(cam) = widget_from_holder(((handler + 0x30) as *const u64).read_unaligned())
            && cam & 0x0f == 0
        {
            LIVE_MAP_CAM.store(cam as usize, Ordering::Release);
        }
    }
}

unsafe extern "C" fn map_unbound(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved registers.
    let handler = unsafe { (*regs).rcx as usize };
    if handler != 0 && LIVE_MAP_HANDLER.load(Ordering::Acquire) == handler {
        forget_map();
    }
}

/// The map re-centres its cursor (`call MAP_SET_CURSOR_NORM` at
/// `0x142323392`): to the mouse's, while the mouse has the map.
unsafe extern "C" fn map_center_cursor_before(regs: *mut Regs) {
    if ui_mode() != UiMode::Map || !mm::map_cursor_active() {
        return;
    }
    // SAFETY: `callhook`'s saved registers.
    let regs = unsafe { &*regs };
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !ptr_ok(regs.rcx) || !ptr_ok(regs.rdx) {
        return;
    }
    // SAFETY: `rdx` the call's cursor buffer (`[f32; 4]` on its stack).
    unsafe {
        (regs.rdx as *mut [f32; 2]).write_unaligned(mm::cursor_norm());
        if MAP_HELPERS_OK.load(Ordering::Relaxed) && ((regs.rcx + 0x159) as *const u8).read() == 0 {
            let set_active: unsafe extern "C" fn(u64, u8) = std::mem::transmute(base + MAP_SET_CURSOR_ACTIVE);
            set_active(regs.rcx, 1);
        }
    }
}

unsafe extern "C" fn map_get_cam_before(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved registers and return slot.
    let regs = unsafe { &mut *regs };
    MAP_CAM_CALLS.with(|c| c.borrow_mut().push(regs.ret));
    regs.ret = MAP_CAM_AFTER.load(Ordering::Relaxed) as u64;
}

unsafe fn ensure_map_cursor(base: usize, handler: u64) {
    if !MAP_HELPERS_OK.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: a live handler on the map's thread; as `0x1423237a6` starts its cursor.
    unsafe {
        if ((handler + 0x159) as *const u8).read() == 0 {
            let init: unsafe extern "C" fn(u64) = std::mem::transmute(base + MAP_INIT_CURSOR);
            let set_active: unsafe extern "C" fn(u64, u8) = std::mem::transmute(base + MAP_SET_CURSOR_ACTIVE);
            init(handler);
            set_active(handler, 1);
        }
    }
}

unsafe fn after_pan_or_zoom(base: usize, handler: u64, cam: u64) {
    if !MAP_HELPERS_OK.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: live handler and camera; the helpers' prologues checked.
    unsafe {
        ((cam + 0x48b) as *mut u8).write(2);
        let on_drag_post: unsafe extern "C" fn(u64) = std::mem::transmute(base + MAP_ON_DRAG_POST);
        on_drag_post(cam);
        let mgr = ((base + MAP_MGR) as *const u64).read_unaligned();
        if ptr_ok(mgr) {
            let reset_idle: unsafe extern "C" fn(u64) = std::mem::transmute(base + MAP_MGR_RESET_IDLE);
            reset_idle(mgr);
        }
        let mark_panned: unsafe extern "C" fn(u64, u8) = std::mem::transmute(base + MAP_MARK_PANNED);
        mark_panned(handler, 1);
    }
}

unsafe fn cancel_pan_lerp(cam: u64) {
    // SAFETY: a live camera.
    unsafe {
        if ((cam + 0x350) as *const u32).read_unaligned() != 0 {
            ((cam + 0x350) as *mut u32).write_unaligned(0);
            ((cam + 0x478) as *mut u32).write_unaligned(0);
        }
    }
}

/// A drag as the world's motion under the cursor: both cursor points cast
/// onto the map's plane.
unsafe fn drag_world_delta(base: usize, cam: u64, step: mm::DragStep) -> Option<[f32; 2]> {
    if !MAP_RAYCAST_OK.load(Ordering::Relaxed) || step.prev_norm == step.cur_norm {
        return None;
    }
    let safe = |p: [f32; 2]| (0.02..=0.98).contains(&p[0]) && (0.12..=0.98).contains(&p[1]);
    let (a, b) = if safe(step.prev_norm) && safe(step.cur_norm) {
        (step.prev_norm, step.cur_norm)
    } else {
        let dx = (step.cur_norm[0] - step.prev_norm[0]).clamp(-0.8, 0.8);
        let dy = (step.cur_norm[1] - step.prev_norm[1]).clamp(-0.7, 0.7);
        ([0.5 - 0.5 * dx, 0.5 - 0.5 * dy], [0.5 + 0.5 * dx, 0.5 + 0.5 * dy])
    };
    // SAFETY: a live camera; the cast's prologue checked.
    unsafe {
        let viewport = ((cam + 0x1c0) as *const u64).read_unaligned();
        let plane = ((cam + 0x308) as *const f32).read_unaligned();
        if !ptr_ok(viewport) || !plane.is_finite() {
            return None;
        }
        let to_world: unsafe extern "C" fn(u64, *const [f32; 4], f32, *mut [f32; 4]) -> u8 =
            std::mem::transmute(base + MAP_SCREEN_NORM_TO_WORLD);
        let (pa, pb) = (Vec4([a[0], a[1], 0.0, 0.0]), Vec4([b[0], b[1], 0.0, 0.0]));
        let (mut wa, mut wb) = (Vec4([f32::NAN; 4]), Vec4([f32::NAN; 4]));
        if to_world(viewport, &pa.0, plane, &mut wa.0) == 0 || to_world(viewport, &pb.0, plane, &mut wb.0) == 0 {
            return None;
        }
        let k = MAP_DRAG_SENS / 2.5;
        let (dx, dy) = ((wa.0[0] - wb.0[0]) * k, (wa.0[1] - wb.0[1]) * k);
        (dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0) && dx.hypot(dy) <= 8_000.0).then_some([dx, dy])
    }
}

/// Without the cast: pixels rotated by the map's heading over its zoom.
fn drag_pixels_delta(dx: i32, dy: i32, heading_deg: f32, zoom: f32) -> [f32; 2] {
    let (u, v) = (-(dx as f32), dy as f32);
    let zoom = if zoom.is_finite() && zoom > 0.05 { zoom } else { 1.0 };
    let (s, c) = if heading_deg.is_finite() { heading_deg.to_radians().sin_cos() } else { (0.0, 1.0) };
    let k = MAP_DRAG_SENS / zoom;
    [(u * c + v * s) * k, (v * c - u * s) * k]
}

unsafe extern "C" fn map_cam_returned(rax: u64, slot: *mut u64) {
    let Some(ret) = MAP_CAM_CALLS.with(|c| c.borrow_mut().pop()) else {
        std::process::abort();
    };
    // SAFETY: the stub's return-address slot.
    unsafe { *slot = ret };
    let base = BASE.load(Ordering::Acquire);
    let handler = LIVE_MAP_HANDLER.load(Ordering::Acquire) as u64;
    let cam = rax;
    // SAFETY: pointers checked before the map's state is read.
    if base == 0 || !ptr_ok(cam) || cam & 0x0f != 0 || !unsafe { map_active_at(base, handler, cam, true) } {
        let _ = (mm::take_drag(), mm::take_zoom_wheel());
        return;
    }
    LIVE_MAP_CAM.store(cam as usize, Ordering::Release);
    LAST_MAP_UPDATE_US.store(now_us().max(1), Ordering::Release);
    if !LOGGED_MAP.swap(true, Ordering::Relaxed) {
        tracing::info!("menu mouse: the map is open, its cursor follows the mouse");
    }
    if ui_mode() != UiMode::Map {
        let _ = (mm::take_drag(), mm::take_zoom_wheel());
        return;
    }
    // Opening: what is queued waits.
    // SAFETY: a live camera.
    if unsafe { ((cam + 0x450) as *const u32).read_unaligned() } != 0 {
        return;
    }
    let drag = mm::take_drag();
    let wheel = mm::take_zoom_wheel();
    let follow = mm::map_cursor_active();
    if !follow && drag.is_none() && wheel == 0 {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: handler and camera live on this, the map's, thread; every
        // function called had its prologue checked at install.
        unsafe {
            if follow && MAP_HELPERS_OK.load(Ordering::Relaxed) {
                ensure_map_cursor(base, handler);
                // Not locked onto a blip or pulled toward one while the mouse points.
                ((cam + 0x48b) as *mut u8).write(2);
                let norm = mm::cursor_norm();
                let set_norm: unsafe extern "C" fn(u64, *const [f32; 2]) =
                    std::mem::transmute(base + MAP_SET_CURSOR_NORM);
                let set_active: unsafe extern "C" fn(u64, u8) = std::mem::transmute(base + MAP_SET_CURSOR_ACTIVE);
                set_norm(handler, &norm);
                set_active(handler, 1);
            }
            if let Some(step) = drag {
                ensure_map_cursor(base, handler);
                cancel_pan_lerp(cam);
                let delta = drag_world_delta(base, cam, step).unwrap_or_else(|| {
                    let heading = ((cam + 0x238) as *const f32).read_unaligned();
                    let zoom = ((cam + 0x314) as *const f32).read_unaligned();
                    drag_pixels_delta(step.dx_px, step.dy_px, heading, zoom)
                });
                if delta.iter().all(|d| d.is_finite()) && delta != [0.0, 0.0] {
                    let d = Vec4([delta[0], delta[1], 0.0, 0.0]);
                    let add: unsafe extern "C" fn(u64, *const [f32; 4]) -> u8 =
                        std::mem::transmute(base + MAP_ADD_TARGET_DELTA);
                    let _ = add(cam, &d.0);
                    after_pan_or_zoom(base, handler, cam);
                }
            }
            if wheel != 0 && MAP_ZOOM_HOOKED.load(Ordering::Relaxed) {
                ensure_map_cursor(base, handler);
                cancel_pan_lerp(cam);
                if ((cam + 0x3cc) as *const u8).read() != 0 {
                    // An interior's map: out of it on a wheel down (unless the title locks it).
                    let mgr = ((base + MAP_MGR) as *const u64).read_unaligned();
                    let locked = ptr_ok(mgr) && ((mgr + 0x486) as *const u8).read() != 0;
                    if wheel < 0 && !locked && MAP_HELPERS_OK.load(Ordering::Relaxed) {
                        let set_interior: unsafe extern "C" fn(u64, u8, u8) =
                            std::mem::transmute(base + MAP_SET_INTERIOR_MODE);
                        let set_active: unsafe extern "C" fn(u64, u8) =
                            std::mem::transmute(base + MAP_SET_CURSOR_ACTIVE);
                        set_interior(cam, 0, 1);
                        set_active(handler, 1);
                        after_pan_or_zoom(base, handler, cam);
                    }
                } else {
                    let factor = 1.24_f32.powf((wheel as f32 / 120.0).clamp(-12.0, 12.0));
                    if factor.is_finite() && factor > 0.0 {
                        let [x, y] = mm::cursor_norm();
                        let pivot = Vec4([x, y, 0.0, 0.0]);
                        let zoom: unsafe extern "C" fn(u64, f32, *const [f32; 4]) -> u8 =
                            std::mem::transmute(base + MAP_ZOOM_STEP_PIVOT);
                        let _ = zoom(cam, factor, &pivot.0);
                        after_pan_or_zoom(base, handler, cam);
                    }
                }
            }
        }
    });
}

unsafe fn focus_input_active(node: u64) -> bool {
    // SAFETY: checked pointers + committed memory; as `0x14232f2f0`.
    unsafe {
        obj_ptr_ok(node) && mem_readable(node, 0x50) && {
            let p = ((node + 0x48) as *const u64).read_unaligned();
            ptr_ok(p) && mem_readable(p, 0x24) && ((p + 0x20) as *const u8).read() != 0
        }
    }
}

unsafe fn top_root_widget(base: usize, mut w: u64) -> u64 {
    for _ in 0..16 {
        if !mem_readable(w, 0x78) {
            break;
        }
        // SAFETY: checked committed memory; the parent at `+0x70`.
        let parent = unsafe { ((w + 0x70) as *const u64).read_unaligned() };
        if !obj_ptr_ok(parent) || parent == w || !mem_readable(parent, 0x78) {
            break;
        }
        let vtbl = unsafe { (parent as *const u64).read_unaligned() };
        if !rdata_vtable_ok(base, vtbl) {
            break;
        }
        w = parent;
    }
    w
}

/// Menu-safe widget visibility check: verifies committed readable memory AND
/// exact `.rdata` vtable range before dereferencing widget visibility flags.
unsafe fn menu_widget_visible(base: usize, w: u64) -> bool {
    if !obj_ptr_ok(w) || !mem_readable(w, 0x160) {
        return false;
    }
    // SAFETY: committed readable `fwuiWidget*` verified via `.rdata` vtable range.
    unsafe {
        let vtbl = (w as *const u64).read_unaligned();
        rdata_vtable_ok(base, vtbl)
            && ((w + 0x148) as *const u32).read_unaligned() & 0x400 == 0
            && ((w + 0x153) as *const u8).read() == 1
            && ((w + 0x155) as *const u8).read() == 1
    }
}

/// Validates that `w` is a live `fwuiContainerWidget` (via engine RTTI `0x140593240`)
/// and returns its readable child pointer array `(children, count)`. Leaf widgets
/// overlap `+0x16c/+0x170` with non-pointer subclass data and return `None`.
unsafe fn container_children(base: usize, w: u64) -> Option<(u64, usize)> {
    if !unsafe { menu_widget_visible(base, w) } || !mem_readable(w, 0x178) {
        return None;
    }
    // SAFETY: live visible `fwuiWidget*` with `.rdata` vtable; `FWUI_AS_CONTAINER` prologue checked.
    unsafe {
        let as_container: unsafe extern "C" fn(u64) -> u64 = std::mem::transmute(base + FWUI_AS_CONTAINER);
        if as_container(w) == 0 {
            return None;
        }
        let count = ((w + 0x16c) as *const i32).read_unaligned();
        let children = ((w + 0x170) as *const u64).read_unaligned();
        if !(1..=512).contains(&count) || !obj_ptr_ok(children) {
            return None;
        }
        let n = count as usize;
        mem_readable(children, n * 8).then_some((children, n))
    }
}

unsafe fn widget_bounds(base: usize, w: u64) -> Option<[f32; 4]> {
    if !unsafe { menu_widget_visible(base, w) } {
        return None;
    }
    let mut rect = Vec4::default();
    // SAFETY: live readable `fwuiWidget*`; the prologue checked.
    unsafe {
        let get: unsafe extern "C" fn(u64, *mut [f32; 4]) = std::mem::transmute(base + FWUI_GET_BOUNDS);
        get(w, &mut rect.0);
    }
    (rect.0.iter().all(|v| v.is_finite()) && rect.0[2] > 1e-4 && rect.0[3] > 1e-4).then_some(rect.0)
}

#[derive(Clone, Copy)]
enum Hover {
    /// A focus controller's (`mgr == false`) or a focus manager's widget.
    Widget { mgr: bool, root: u64, widget: u64 },
    /// An item of a list, with optional inline `<` / `>` stepper click direction (`-1`, `0`, `+1`)
    /// when hovering the right-edge stepper arrows on a Settings row.
    ListItem { mgr: bool, root: u64, list: u64, list_widget: u64, id0: i32, row_step: i32 },
}

/// The smallest under the cursor wins.
fn consider(best: &mut Option<(f32, Hover)>, area: f32, hover: Hover) {
    if area > 0.0 && best.is_none_or(|(a, _)| area < a) {
        *best = Some((area, hover));
    }
}

/// Highlight background vtable present as a direct child of selectable Pause and
/// Settings list rows on build `1.0.2.1` (Settings group headers and separators
/// omit it; focusing a header snaps list selection back to item 0).
const ROW_HIGHLIGHT_VTABLE: u64 = 0x061a_0f90;

unsafe fn row_has_highlight(base: usize, row: u64) -> bool {
    let Some((children, count)) = (unsafe { container_children(base, row) }) else {
        return false;
    };
    let target = (base as u64).wrapping_add(ROW_HIGHLIGHT_VTABLE);
    // SAFETY: `container_children` validated RTTI + readable `[children .. children + count*8)`.
    unsafe {
        for i in 0..count.min(64) {
            let child = ((children + (i * 8) as u64) as *const u64).read_unaligned();
            if obj_ptr_ok(child)
                && mem_readable(child, 8)
                && (child as *const u64).read_unaligned() == target
            {
                return true;
            }
        }
        false
    }
}

unsafe fn hovered_list_item(
    base: usize,
    root: u64,
    px: f32,
    py: f32,
    depth: usize,
    clip: Option<[f32; 4]>,
    root_w: f32,
) -> Option<(i32, f32, i32)> {
    // SAFETY: `container_children` verifies RTTI `FWUI_AS_CONTAINER` + readable child array.
    unsafe {
        if depth > 5 {
            return None;
        }
        let Some((children, count)) = container_children(base, root) else {
            return None;
        };
        let dyn_list: unsafe extern "C" fn(u64) -> u64 = std::mem::transmute(base + FWUI_DYN_LIST_WIDGET);
        let item_id0: unsafe extern "C" fn(u64, i32) -> i32 = std::mem::transmute(base + FWUI_LIST_ITEM_ID0);
        let is_list = dyn_list(root) != 0;
        let mut visible_rows = 0usize;
        let mut highlight_rows = 0usize;
        if is_list {
            for i in 0..count {
                let c = ((children + (i * 8) as u64) as *const u64).read_unaligned();
                if menu_widget_visible(base, c) {
                    visible_rows += 1;
                    if row_has_highlight(base, c) {
                        highlight_rows += 1;
                    }
                }
            }
        }
        let filter_highlight = is_list && should_filter_by_highlight(highlight_rows, visible_rows);
        let mut best: Option<(i32, f32, i32)> = None;
        let mut fallback: Option<(i32, f32, i32)> = None;
        for i in 0..count {
            let child = ((children + (i * 8) as u64) as *const u64).read_unaligned();
            if !menu_widget_visible(base, child) {
                continue;
            }
            if let Some((id, area, step)) = hovered_list_item(base, child, px, py, depth + 1, clip, root_w)
                && best.is_none_or(|(_, a, _)| area < a)
            {
                best = Some((id, area, step));
            }
            if is_list
                && (!filter_highlight || row_has_highlight(base, child))
                && let Some(bounds) = widget_bounds(base, child)
                && let Some(area) = rect_area_at(bounds, px, py)
            {
                let id = item_id0(root, i as i32);
                if id != -1 {
                    let step = settings_row_stepper_zone(bounds, root_w, px, is_list && highlight_rows >= 2);
                    if rect_inside(bounds, clip) {
                        if best.is_none_or(|(_, a, _)| area < a) {
                            best = Some((id, area, step));
                        }
                    } else if rect_center_inside_y(bounds, clip) && fallback.is_none_or(|(_, a, _)| area < a) {
                        fallback = Some((id, area, step));
                    }
                }
            }
        }
        best.or(fallback)
    }
}

#[inline]
unsafe fn node_vtable_ok(base: usize, node: u64, mgr: bool) -> bool {
    if !obj_ptr_ok(node) || !mem_readable(node, 0x1b0) {
        return false;
    }
    let expected = (base + if mgr { FOCUS_MANAGER_VTABLE } else { FOCUS_CONTROLLER_VTABLE }) as u64;
    // SAFETY: `node` passed `mem_readable(node, 0x1b0)` in committed user memory.
    unsafe { (node as *const u64).read_unaligned() == expected }
}

/// Validates a `fwuiWidget`'s `m_behaviors` pointer chain (`[w + 0x78]` -> `{ data, u16 count }`)
/// before invoking any game helper that iterates `0x140c80c30` / `0x14230a660`.
unsafe fn widget_behaviors_ok(w: u64) -> bool {
    if !obj_ptr_ok(w) || !mem_readable(w, 0x80) {
        return false;
    }
    // SAFETY: `w` passed `mem_readable(w, 0x80)`.
    unsafe {
        let beh = ((w + 0x78) as *const u64).read_unaligned();
        if beh == 0 {
            return true;
        }
        if !obj_ptr_ok(beh) || !mem_readable(beh, 0x10) {
            return false;
        }
        let data = (beh as *const u64).read_unaligned();
        let count = ((beh + 0x8) as *const u16).read_unaligned();
        count == 0 || (count <= 256 && obj_ptr_ok(data) && mem_readable(data, (count as usize) * 8))
    }
}

/// Safe wrapper around `fwuiWidget::IsFocusable` (`0x140c80b90`), guarding `[w + 0x78]`
/// so malformed or non-widget pointers can never dereference invalid memory in `0x14230a660`.
unsafe fn widget_is_focusable(base: usize, w: u64) -> bool {
    if !unsafe { menu_widget_visible(base, w) && widget_behaviors_ok(w) } {
        return false;
    }
    // SAFETY: `w` is a live visible `fwuiWidget*` with a valid behavior array; prologue checked.
    unsafe {
        let f: unsafe extern "C" fn(u64) -> u8 = std::mem::transmute(base + FWUI_WIDGET_IS_FOCUSABLE);
        f(w) != 0
    }
}

/// Pure-Rust, vtable- and bounds-checked equivalent of the game's recursive leaf check
/// (`0x14232f2a0` for `FocusController`, `0x142a29660` for `FocusManager`) without invoking
/// `0x14230a660` on a focus behavior pointer.
unsafe fn node_has_focusable_leaf(expected_vtbl: u64, node: u64, mgr: bool, depth: usize) -> bool {
    if depth > 6 || !obj_ptr_ok(node) || !mem_readable(node, 0x1b0) {
        return false;
    }
    let (children_at, count_at, list_at) = if mgr { (0x58, 0x60, 0x198) } else { (0x60, 0x68, 0x1a8) };
    // SAFETY: `node` passed `mem_readable(node, 0x1b0)`; vtable verified before field reads.
    unsafe {
        if (node as *const u64).read_unaligned() != expected_vtbl {
            return false;
        }
        let count = ((node + count_at) as *const u16).read_unaligned() as usize;
        if count == 0 {
            return ((node + list_at) as *const u32).read_unaligned() != 0;
        }
        if count > 256 {
            return false;
        }
        let children = ((node + children_at) as *const u64).read_unaligned();
        if !obj_ptr_ok(children) || !mem_readable(children, count * 8) {
            return false;
        }
        for i in 0..count {
            let child = ((children + (i * 8) as u64) as *const u64).read_unaligned();
            if node_has_focusable_leaf(expected_vtbl, child, mgr, depth + 1) {
                return true;
            }
        }
        false
    }
}

/// Fallback static-button hit-test for non-dynamic-list containers (e.g. pause/modal buttons
/// or horizontal tab bars) whose child `fwuiWidget`s satisfy `fwuiWidget::IsFocusable`.
unsafe fn hovered_focusable_widget(
    base: usize,
    root: u64,
    px: f32,
    py: f32,
    depth: usize,
    clip: Option<[f32; 4]>,
    targets_seen: &mut usize,
) -> Option<(u64, f32)> {
    if depth > 5 || !unsafe { menu_widget_visible(base, root) } {
        return None;
    }
    // SAFETY: `container_children` verifies `FWUI_AS_CONTAINER` + readable memory.
    unsafe {
        let mut best: Option<(u64, f32)> = None;
        if let Some((children, count)) = container_children(base, root) {
            for i in 0..count.min(256) {
                let child = ((children + (i * 8) as u64) as *const u64).read_unaligned();
                if !menu_widget_visible(base, child) {
                    continue;
                }
                if let Some((w, area)) = hovered_focusable_widget(base, child, px, py, depth + 1, clip, targets_seen)
                    && best.is_none_or(|(_, a)| area < a)
                {
                    best = Some((w, area));
                }
            }
        }
        if depth > 0 && widget_is_focusable(base, root) {
            *targets_seen += 1;
            if let Some(bounds) = widget_bounds(base, root)
                && (rect_inside(bounds, clip) || rect_center_inside_y(bounds, clip))
                && let Some(area) = rect_area_at(bounds, px, py)
                && best.is_none_or(|(_, a)| area < a)
            {
                best = Some((root, area));
            }
        }
        best
    }
}

/// Counts direct visible children of a container widget (used to identify the active tab
/// pill whose white selection background child is visible only on the selected tab).
unsafe fn visible_child_count(base: usize, w: u64) -> usize {
    let Some((children, count)) = (unsafe { container_children(base, w) }) else {
        return 0;
    };
    let mut vis = 0usize;
    // SAFETY: `container_children` validated readable `[children .. children + count*8)`.
    unsafe {
        for i in 0..count.min(32) {
            let c = ((children + (i * 8) as u64) as *const u64).read_unaligned();
            if menu_widget_visible(base, c) {
                vis += 1;
            }
        }
    }
    vis
}

/// Safely scans `top_root_widget` (strictly via `container_children`) for a horizontal
/// top tab bar (`ESQUEMA DE CONTROLE | CONTROLE | JOGABILIDADE | TELA | ...`) and returns
/// `(on_tab_bar, tab_delta, tab_count, active_idx)`.
unsafe fn scan_top_tab_bar(
    base: usize,
    w: u64,
    root_b: [f32; 4],
    px: f32,
    py: f32,
    depth: usize,
    budget: &mut usize,
) -> Option<(bool, i32, usize, Option<usize>)> {
    if depth > 6 || *budget == 0 || !unsafe { menu_widget_visible(base, w) } {
        return None;
    }
    *budget -= 1;
    if depth > 0
        && let Some(wb) = unsafe { widget_bounds(base, w) }
        && wb[1] > root_b[1] + root_b[3] * 0.24
    {
        return None;
    }
    let Some((children, count)) = (unsafe { container_children(base, w) }) else {
        return None;
    };
    if (2..=32).contains(&count) {
        let mut cands: [([f32; 4], bool, usize); 32] = [([0.0; 4], false, 0); 32];
        let mut n = 0usize;
        // SAFETY: `container_children` validated readable `[children .. children + count*8)`.
        unsafe {
            for i in 0..count {
                let c = ((children + (i * 8) as u64) as *const u64).read_unaligned();
                if !menu_widget_visible(base, c) {
                    continue;
                }
                if let Some(b) = widget_bounds(base, c)
                    && n < cands.len()
                {
                    let hl = row_has_highlight(base, c);
                    let vis = visible_child_count(base, c);
                    cands[n] = (b, hl, vis);
                    n += 1;
                }
            }
        }
        if let Some((on_bar, delta, active)) = resolve_top_tab_hit(&cands[..n], root_b, px, py) {
            return Some((on_bar, delta, n, active));
        }
    }
    // SAFETY: `container_children` validated readable child pointers.
    unsafe {
        for i in 0..count.min(64) {
            let c = ((children + (i * 8) as u64) as *const u64).read_unaligned();
            if !menu_widget_visible(base, c) {
                continue;
            }
            if let Some(res) = scan_top_tab_bar(base, c, root_b, px, py, depth + 1, budget) {
                return Some(res);
            }
        }
    }
    None
}

/// Walks a focus controller's (`mgr == false`) or a sibling focus
/// manager's tree for what is under the cursor; their layouts differ by a
/// few offsets.
#[allow(clippy::too_many_arguments)]
unsafe fn walk_focus(
    base: usize,
    mgr: bool,
    root: u64,
    node: u64,
    px: f32,
    py: f32,
    root_w: f32,
    depth: usize,
    best: &mut Option<(f32, Hover)>,
    targets_seen: &mut usize,
) {
    let (children_at, count_at, list_at) = if mgr { (0x58, 0x60, 0x198) } else { (0x60, 0x68, 0x1a8) };
    let expected_vtbl = (base + if mgr { FOCUS_MANAGER_VTABLE } else { FOCUS_CONTROLLER_VTABLE }) as u64;
    // SAFETY: live focus nodes verified via `mem_readable` + exact vtable + `m_active` + `focus_input_active`.
    unsafe {
        if depth > 6
            || !node_vtable_ok(base, node, mgr)
            || ((node + 0x3c) as *const u8).read() == 0
            || !focus_input_active(node)
        {
            return;
        }
        let count = ((node + count_at) as *const u16).read_unaligned() as usize;
        let children = ((node + children_at) as *const u64).read_unaligned();
        if (1..=256).contains(&count) && obj_ptr_ok(children) && mem_readable(children, count * 8) {
            for i in 0..count {
                let child = ((children + (i * 8) as u64) as *const u64).read_unaligned();
                if !node_vtable_ok(base, child, mgr)
                    || ((child + 0x3c) as *const u8).read() == 0
                    || !focus_input_active(child)
                {
                    continue;
                }
                let Some(w) = widget_from_holder(((child + 0x30) as *const u64).read_unaligned()) else { continue };
                if !menu_widget_visible(base, w) {
                    continue;
                }
                let sub = ((child + count_at) as *const u16).read_unaligned();
                let mut sub_best: Option<(f32, Hover)> = None;
                if sub > 0 {
                    walk_focus(base, mgr, root, child, px, py, root_w, depth + 1, &mut sub_best, targets_seen);
                    if let Some((area, hover)) = sub_best {
                        consider(best, area, hover);
                    }
                }
                if ((child + list_at) as *const u32).read_unaligned() != 0
                    && node_has_focusable_leaf(expected_vtbl, child, mgr, 0)
                {
                    *targets_seen += 1;
                    let clip = widget_bounds(base, w);
                    if let Some((id0, area, row_step)) = hovered_list_item(base, w, px, py, 0, clip, root_w) {
                        consider(best, area, Hover::ListItem { mgr, root, list: child, list_widget: w, id0, row_step });
                    } else if let Some((cw, area)) = hovered_focusable_widget(base, w, px, py, 0, clip, targets_seen) {
                        consider(best, area, Hover::Widget { mgr, root: child, widget: cw });
                    }
                } else if (sub == 0 || sub_best.is_none()) && widget_is_focusable(base, w) {
                    *targets_seen += 1;
                    if let Some(bounds) = widget_bounds(base, w)
                        && let Some(area) = rect_area_at(bounds, px, py)
                    {
                        consider(best, area, Hover::Widget { mgr, root, widget: w });
                    }
                }
            }
        } else if let Some(w) = widget_from_holder(((node + 0x30) as *const u64).read_unaligned())
            && menu_widget_visible(base, w)
        {
            if ((node + list_at) as *const u32).read_unaligned() != 0
                && node_has_focusable_leaf(expected_vtbl, node, mgr, 0)
            {
                *targets_seen += 1;
                let clip = widget_bounds(base, w);
                if let Some((id0, area, row_step)) = hovered_list_item(base, w, px, py, 0, clip, root_w) {
                    consider(best, area, Hover::ListItem { mgr, root, list: node, list_widget: w, id0, row_step });
                } else if let Some((cw, area)) = hovered_focusable_widget(base, w, px, py, 0, clip, targets_seen) {
                    consider(best, area, Hover::Widget { mgr, root, widget: cw });
                }
            } else if widget_is_focusable(base, w) {
                *targets_seen += 1;
                if let Some(bounds) = widget_bounds(base, w)
                    && let Some(area) = rect_area_at(bounds, px, py)
                {
                    consider(best, area, Hover::Widget { mgr, root, widget: w });
                }
            }
        }
    }
}

struct HoverBusyGuard;

impl HoverBusyGuard {
    fn acquire() -> Option<Self> {
        (!HOVER_BUSY.swap(true, Ordering::AcqRel)).then_some(Self)
    }
}

impl Drop for HoverBusyGuard {
    fn drop(&mut self) {
        HOVER_BUSY.store(false, Ordering::Release);
    }
}

fn push_unique_root(roots: &mut [(bool, u64); 64], len: &mut usize, mgr: bool, obj: u64) {
    if *len >= roots.len() {
        return;
    }
    if roots[..*len].iter().any(|&(_, existing)| existing == obj) {
        return;
    }
    roots[*len] = (mgr, obj);
    *len += 1;
}

/// Validates and appends a single 16-byte `fwui` wrapper (`{ obj: u64, kind: u8 }`).
unsafe fn collect_wrapper(base: usize, wrapper: u64, roots: &mut [(bool, u64); 64], len: &mut usize) {
    if !obj_ptr_ok(wrapper) || !mem_readable(wrapper, 16) {
        return;
    }
    // SAFETY: live wrapper entry checked via `mem_readable` + exact target vtable.
    unsafe {
        let kind = ((wrapper + 8) as *const u8).read();
        if kind > 1 {
            return;
        }
        let mgr = kind == 1;
        let obj = (wrapper as *const u64).read_unaligned();
        if node_vtable_ok(base, obj, mgr)
            && ((obj + 0x3c) as *const u8).read() != 0
            && focus_input_active(obj)
        {
            push_unique_root(roots, len, mgr, obj);
        }
    }
}

fn register_live_focus_svc(svc: usize) -> Option<usize> {
    if svc == 0 {
        return None;
    }
    for (idx, slot) in LIVE_FOCUS_SVCS.iter().enumerate() {
        let cur = slot.load(Ordering::Acquire);
        if cur == svc {
            return None;
        }
        if cur == 0
            && slot
                .compare_exchange(0, svc, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            return Some(idx);
        }
    }
    None
}

fn unregister_live_focus_svc(svc: usize) {
    if svc == 0 {
        return;
    }
    for slot in &LIVE_FOCUS_SVCS {
        if slot.load(Ordering::Acquire) == svc {
            let _ = slot.compare_exchange(svc, 0, Ordering::AcqRel, Ordering::Relaxed);
        }
    }
}

unsafe extern "C" fn focus_svc_on_event_before(regs: *mut Regs) {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: `callhook`'s saved registers.
    let svc = unsafe { (*regs).rcx };
    if base == 0 || !obj_ptr_ok(svc) {
        return;
    }
    // SAFETY: `rcx` is `this` of `fwuiFocusService::OnEvent`; verify exact vtable.
    let vtbl_ok = unsafe { (svc as *const u64).read_unaligned() == (base + FWUI_FOCUS_SVC_VTABLE) as u64 };
    if vtbl_ok && let Some(slot) = register_live_focus_svc(svc as usize) {
        // SAFETY: vtable matched `fwuiFocusService`.
        let stack_count = unsafe { ((svc + 0x5c) as *const u32).read_unaligned() };
        tracing::info!(
            slot,
            svc = format_args!("{svc:#x}"),
            stack_count,
            "menu mouse: captured live fwuiFocusService via OnEvent"
        );
    }
}

unsafe extern "C" fn focus_svc_dtor_before(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved registers.
    let svc = unsafe { (*regs).rcx as usize };
    unregister_live_focus_svc(svc);
}

unsafe fn collect_roots_from_svc(base: usize, svc: u64, roots: &mut [(bool, u64); 64], len: &mut usize) -> usize {
    if !obj_ptr_ok(svc) || !mem_readable(svc, 0x70) {
        return 0;
    }
    // SAFETY: `svc` verified committed readable + exact `fwuiFocusService` vtable.
    unsafe {
        if (svc as *const u64).read_unaligned() != (base + FWUI_FOCUS_SVC_VTABLE) as u64 {
            return 0;
        }
        let stack_count = ((svc + 0x5c) as *const u32).read_unaligned() as usize;
        let stack = ((svc + 0x60) as *const u64).read_unaligned();
        if !(1..=64).contains(&stack_count) || !obj_ptr_ok(stack) || !mem_readable(stack, stack_count * 8) {
            return stack_count;
        }
        let before = *len;
        // Inspect the top screen first; if a non-focusable overlay sits on top, fall back
        // down the screen stack (mirroring `0x1422beda0`) until active focus roots are found.
        for s_idx in (0..stack_count).rev() {
            let screen = ((stack + (s_idx * 8) as u64) as *const u64).read_unaligned();
            if !obj_ptr_ok(screen) || !mem_readable(screen, 0x38) {
                continue;
            }
            let p_count = ((screen + 0x2c) as *const u32).read_unaligned() as usize;
            let p_arr = ((screen + 0x30) as *const u64).read_unaligned();
            if (1..=64).contains(&p_count) && obj_ptr_ok(p_arr) && mem_readable(p_arr, p_count * 8) {
                for i in 0..p_count {
                    let wrapper = ((p_arr + (i * 8) as u64) as *const u64).read_unaligned();
                    collect_wrapper(base, wrapper, roots, len);
                }
            }
            for (c_off, a_off) in [(0x0cu64, 0x10u64), (0x1cu64, 0x20u64)] {
                let i_count = ((screen + c_off) as *const u32).read_unaligned() as usize;
                let i_arr = ((screen + a_off) as *const u64).read_unaligned();
                if (1..=64).contains(&i_count) && obj_ptr_ok(i_arr) && mem_readable(i_arr, i_count * 16) {
                    for i in 0..i_count {
                        collect_wrapper(base, i_arr + (i * 16) as u64, roots, len);
                    }
                }
            }
            if *len > before {
                break;
            }
        }
        stack_count
    }
}

unsafe fn apply_menu_hover_on_roots(
    base: usize,
    roots: &[(bool, u64)],
    hover_seq: u64,
    [nx, ny]: [f32; 2],
    source: &'static str,
) {
    if roots.is_empty() {
        esc_rig::clear_hovered_actions();
        mm::mark_hover_applied(hover_seq);
        return;
    }
    mm::set_hover_tick_active(true);
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: every `(mgr, obj)` in `roots` was `mem_readable` + vtable-verified on the UI thread.
        unsafe {
            // Prefer the widest full-screen root bounds across all active screens so
            // narrow vertical sidebars never compress cursor X coordinates.
            let mut full_root: Option<[f32; 4]> = None;
            let mut full_top_widget: u64 = 0;
            for &(_, obj) in roots {
                let Some(root_w) = widget_from_holder(((obj + 0x30) as *const u64).read_unaligned()) else {
                    continue;
                };
                if !menu_widget_visible(base, root_w) {
                    continue;
                }
                let top_w = top_root_widget(base, root_w);
                if let Some(b) = widget_bounds(base, top_w)
                    && full_root.is_none_or(|cur| b[2] * b[3] > cur[2] * cur[3])
                {
                    full_root = Some(b);
                    full_top_widget = top_w;
                }
            }
            let mut best = None;
            let mut targets_seen = 0usize;
            for &(mgr, obj) in roots {
                let Some(root_w) = widget_from_holder(((obj + 0x30) as *const u64).read_unaligned()) else {
                    continue;
                };
                if !menu_widget_visible(base, root_w) {
                    continue;
                }
                let root_b = full_root.or_else(|| widget_bounds(base, top_root_widget(base, root_w)));
                let (px, py, rw) = match root_b {
                    Some([rx, ry, rw, rh]) => (rx + nx * rw, ry + ny * rh, rw),
                    None => (nx, ny, 0.0),
                };
                walk_focus(base, mgr, obj, obj, px, py, rw, 0, &mut best, &mut targets_seen);
            }
            // Scan top tab bar (`ESQUEMA DE CONTROLE | CONTROLE | JOGABILIDADE | TELA | ...`)
            // only when the cursor is in the upper header strip and not over a regular menu row.
            let mut on_tab_bar = false;
            let mut tab_delta = 0i32;
            if best.is_none()
                && ny <= 0.175
                && let Some(rb) = full_root
            {
                let px = rb[0] + nx * rb[2];
                let py = rb[1] + ny * rb[3];
                if full_top_widget != 0 {
                    let mut budget = 384usize;
                    if let Some((on_bar, delta, tab_count, active_idx)) =
                        scan_top_tab_bar(base, full_top_widget, rb, px, py, 0, &mut budget)
                    {
                        static LOGGED_TOP_TABS: AtomicBool = AtomicBool::new(false);
                        if !LOGGED_TOP_TABS.swap(true, Ordering::Relaxed) {
                            tracing::info!(
                                tab_count,
                                active_idx = ?active_idx,
                                on_bar,
                                delta,
                                "menu mouse: top tab bar detected in fwui tree"
                            );
                        }
                        on_tab_bar = on_bar;
                        tab_delta = delta;
                    }
                }
                // Tight fallback for `[Tab]` (left icon) and `[Q / M5]` (right icon) prompts
                // in the upper header strip when a screen uses a non-container tab header.
                if !on_tab_bar && let Some(delta) = fallback_header_tab_delta(nx, ny) {
                    on_tab_bar = true;
                    tab_delta = delta;
                }
            }
            let row_step = match best {
                Some((_, Hover::ListItem { row_step, .. })) => row_step,
                _ => 0,
            };
            esc_rig::set_hovered_actions(on_tab_bar, tab_delta, row_step);

            static LOGGED_FIRST_MENU_HOVER: AtomicBool = AtomicBool::new(false);
            static LOGGED_FIRST_MENU_HIT: AtomicBool = AtomicBool::new(false);
            let describe = |b: Option<(f32, Hover)>| match b {
                Some((_, Hover::ListItem { id0, mgr, row_step, .. })) => {
                    format!("ListItem(id0={id0},mgr={mgr},step={row_step})")
                }
                Some((_, Hover::Widget { mgr, .. })) => format!("Widget(mgr={mgr})"),
                None => "None".to_owned(),
            };
            if !LOGGED_FIRST_MENU_HOVER.swap(true, Ordering::Relaxed) {
                tracing::info!(
                    source,
                    roots = roots.len(),
                    targets = targets_seen,
                    nx = format_args!("{nx:.3}"),
                    ny = format_args!("{ny:.3}"),
                    root = ?full_root,
                    hit = describe(best),
                    "menu mouse: first Esc menu hover probe"
                );
            }
            let Some((_, hover)) = best else {
                mm::mark_hover_applied(hover_seq);
                return;
            };
            if !LOGGED_FIRST_MENU_HIT.swap(true, Ordering::Relaxed) {
                tracing::info!(
                    source,
                    roots = roots.len(),
                    targets = targets_seen,
                    nx = format_args!("{nx:.3}"),
                    ny = format_args!("{ny:.3}"),
                    hit = describe(best),
                    "menu mouse: first Esc menu button/item hit"
                );
            }
            let set_target = |mgr: bool, root: u64, widget: u64| {
                if !node_vtable_ok(base, root, mgr)
                    || !menu_widget_visible(base, widget)
                    || !widget_behaviors_ok(widget)
                {
                    return;
                }
                let (at, how) = if mgr { (FWUI_MGR_SET_TARGET, 2) } else { (FWUI_CTRL_SET_TARGET, 3) };
                let f: unsafe extern "C" fn(u64, *const HitTarget, u32) = std::mem::transmute(base + at);
                let target = HitTarget::widget(widget);
                f(root, &target, how);
            };
            match hover {
                Hover::Widget { mgr, root, widget } => set_target(mgr, root, widget),
                Hover::ListItem { mgr, root, list, list_widget, id0, .. } => {
                    if list != root {
                        set_target(mgr, root, list_widget);
                    }
                    if !node_vtable_ok(base, list, mgr) {
                        mm::mark_hover_applied(hover_seq);
                        return;
                    }
                    let (current, wanted, how, process) =
                        if mgr { (0x190, 0x178, 2, FWUI_MGR_PROCESS_FOCUS) } else { (0x19c, 0x180, 3, FWUI_CTRL_PROCESS_FOCUS) };
                    if ((list + current) as *const i32).read_unaligned() != id0 {
                        ((list + wanted) as *mut u32).write_unaligned(id0 as u32);
                        ((list + wanted + 4) as *mut u32).write_unaligned(u32::MAX);
                        let f: unsafe extern "C" fn(u64, u32, u8) = std::mem::transmute(base + process);
                        f(list, how, 1);
                    }
                }
            }
            mm::mark_hover_applied(hover_seq);
        }
    });
}

/// Per-frame `ui_subsystem::Update` (`0x140cab2f0`, `rcx = ui_subsystem*`):
/// walks all live `fwuiFocusService` instances captured via `OnEvent` (plus
/// `[ui_subsystem + 0x2c8 + 0x1118]` when initialized) and updates hover focus
/// smoothly on every Esc/Pause/Options frame.
unsafe extern "C" fn ui_subsystem_update_before(regs: *mut Regs) {
    if ui_mode() != UiMode::Menu {
        return;
    }
    let Some(_guard) = HoverBusyGuard::acquire() else { return };
    let Some((hover_seq, norm)) = mm::take_hover_if_moved() else { return };
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: `callhook`'s saved registers.
    let subsys = unsafe { (*regs).rcx };
    if base == 0 {
        mm::mark_hover_applied(hover_seq);
        return;
    }
    reset_mem_cache();
    let mut roots = [(false, 0u64); 64];
    let mut len = 0usize;
    let mut svcs_checked = 0usize;
    let mut max_stack = 0usize;
    // SAFETY: every service pointer is `mem_readable` + vtable-verified against `FWUI_FOCUS_SVC_VTABLE`.
    unsafe {
        for slot in &LIVE_FOCUS_SVCS {
            let svc = slot.load(Ordering::Acquire) as u64;
            if svc != 0 {
                svcs_checked += 1;
                max_stack = max_stack.max(collect_roots_from_svc(base, svc, &mut roots, &mut len));
            }
        }
        if obj_ptr_ok(subsys) && mem_readable(subsys.wrapping_add(UI_MGR_OFFSET), 0x1140) {
            let ui_mgr = subsys.wrapping_add(UI_MGR_OFFSET);
            if ((ui_mgr + UI_MGR_INITIALIZED_OFF) as *const u8).read() == 1 {
                let svc = ((ui_mgr + UI_MGR_FOCUS_SVC_OFF) as *const u64).read_unaligned();
                if svc != 0 {
                    svcs_checked += 1;
                    max_stack = max_stack.max(collect_roots_from_svc(base, svc, &mut roots, &mut len));
                }
            }
        }
        static LOGGED_FIRST_TICK: AtomicBool = AtomicBool::new(false);
        if !LOGGED_FIRST_TICK.swap(true, Ordering::Relaxed) {
            tracing::info!(
                svcs_checked,
                max_stack,
                roots = len,
                "menu mouse: first ui_subsystem::Update tick in UiMode::Menu"
            );
        }
        static LOGGED_FIRST_NONEMPTY_STACK: AtomicBool = AtomicBool::new(false);
        if max_stack > 0 && !LOGGED_FIRST_NONEMPTY_STACK.swap(true, Ordering::Relaxed) {
            // If a screen is on the stack but `roots == 0`, inspect raw screen header once.
            let mut diag = String::new();
            if len == 0 {
                for slot in &LIVE_FOCUS_SVCS {
                    let svc = slot.load(Ordering::Acquire) as u64;
                    if !obj_ptr_ok(svc) || (svc as *const u64).read_unaligned() != (base + FWUI_FOCUS_SVC_VTABLE) as u64 {
                        continue;
                    }
                    let sc = ((svc + 0x5c) as *const u32).read_unaligned() as usize;
                    let st = ((svc + 0x60) as *const u64).read_unaligned();
                    if (1..=64).contains(&sc) && obj_ptr_ok(st) {
                        let scr = ((st + ((sc - 1) * 8) as u64) as *const u64).read_unaligned();
                        if obj_ptr_ok(scr) {
                            let pc = ((scr + 0x2c) as *const u32).read_unaligned();
                            let pa = ((scr + 0x30) as *const u64).read_unaligned();
                            let c0 = ((scr + 0x0c) as *const u32).read_unaligned();
                            let c1 = ((scr + 0x1c) as *const u32).read_unaligned();
                            let mut first = String::from("none");
                            if pc > 0 && obj_ptr_ok(pa) {
                                let w0 = (pa as *const u64).read_unaligned();
                                if obj_ptr_ok(w0) {
                                    let o0 = (w0 as *const u64).read_unaligned();
                                    let k0 = ((w0 + 8) as *const u8).read();
                                    let vt = if obj_ptr_ok(o0) { (o0 as *const u64).read_unaligned().wrapping_sub(base as u64) } else { 0 };
                                    let act = if obj_ptr_ok(o0) { ((o0 + 0x3c) as *const u8).read() } else { 0 };
                                    let inp = focus_input_active(o0);
                                    first = format!("kind={k0},vtbl=+{vt:#x},act={act},inp={inp}");
                                }
                            }
                            diag = format!("pc={pc},c0={c0},c1={c1},first=({first})");
                            break;
                        }
                    }
                }
            }
            tracing::info!(
                svcs_checked,
                max_stack,
                roots = len,
                diag,
                "menu mouse: first active screen stack observed in ui_subsystem::Update"
            );
        }
        apply_menu_hover_on_roots(base, &roots[..len], hover_seq, norm, "tick");
    }
}

/// Screen-activation focus pass (`0x1422bf310`, `ecx` the count, `rdx` the screens):
/// syncs hover immediately when a screen activates with `bl != 0`.
unsafe extern "C" fn ui_screens_before(regs: *mut Regs) {
    if ui_mode() != UiMode::Menu {
        return;
    }
    let Some(_guard) = HoverBusyGuard::acquire() else { return };
    let Some((hover_seq, norm)) = mm::take_hover_if_moved() else { return };
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: `callhook`'s saved registers.
    let regs = unsafe { &*regs };
    let count = regs.rcx as u32 as usize;
    let screens = regs.rdx;
    if base == 0 || !(1..=64).contains(&count) || !obj_ptr_ok(screens) {
        mm::mark_hover_applied(hover_seq);
        return;
    }
    reset_mem_cache();
    if !mem_readable(screens, count * 8) {
        mm::mark_hover_applied(hover_seq);
        return;
    }
    let mut roots = [(false, 0u64); 64];
    let mut len = 0usize;
    // SAFETY: live wrapper pointer array validated per element by `collect_wrapper`.
    unsafe {
        for i in 0..count {
            let wrapper = ((screens + (i * 8) as u64) as *const u64).read_unaligned();
            collect_wrapper(base, wrapper, &mut roots, &mut len);
        }
        apply_menu_hover_on_roots(base, &roots[..len], hover_seq, norm, "push");
    }
}

/// The map's and the menus' hooks, after the look's.
///
/// # Safety
/// As [`install`].
unsafe fn install_menus(base: usize) {
    MENUS_ON.store(true, Ordering::Release);
    let same = |rva: usize, bytes: &[u8]| image_bytes(base, rva, bytes.len()) == bytes;
    // SAFETY (each hook below): the image of [`BUILD`] before the title
    // runs; each entry's prologue (or call site's target) is compared first.
    match unsafe { callhook::hook_entry(base + MAP_UPDATE_ENTRY, &MAP_UPDATE_PROLOGUE, map_update_entered) } {
        Ok(()) => {
            let bind = unsafe { callhook::hook_entry(base + MAP_BIND_INPUT, &MAP_BIND_PROLOGUE, map_bind_entered) };
            let unbind = if same(MAP_UNBIND_INPUT, &MAP_UNBIND_CHECK) {
                unsafe { callhook::hook_entry(base + MAP_UNBIND_INPUT, &MAP_UNBIND_PROLOGUE, map_unbound) }
            } else {
                Ok(())
            };
            let dtor = unsafe { callhook::hook_entry(base + MAP_DTOR_ENTRY, &MAP_DTOR_PROLOGUE, map_unbound) };
            if let Err(e) = bind.and(unbind).and(dtor) {
                tracing::warn!("menu mouse: a map hook is not in ({e}); the map may keep the mouse a moment longer");
            }
            MAP_HOOKED.store(true, Ordering::Release);
        }
        Err(e) => tracing::warn!("menu mouse: no map (its update is not the code expected: {e})"),
    }
    if MAP_HOOKED.load(Ordering::Relaxed) && same(MAP_ADD_TARGET_DELTA, &MAP_ADD_TARGET_DELTA_PROLOGUE) {
        match callhook::after_stub(map_cam_returned) {
            Ok(stub) => {
                MAP_CAM_AFTER.store(stub, Ordering::Relaxed);
                match unsafe {
                    callhook::redirect_call(base + MAP_GET_CAM_SITE, base + MAP_GET_CAM_TARGET, map_get_cam_before)
                } {
                    Ok(()) => {
                        MAP_ZOOM_HOOKED
                            .store(same(MAP_ZOOM_STEP_PIVOT, &MAP_ZOOM_STEP_PIVOT_PROLOGUE), Ordering::Release);
                        MAP_RAYCAST_OK.store(
                            same(MAP_SCREEN_NORM_TO_WORLD, &MAP_SCREEN_NORM_TO_WORLD_PROLOGUE),
                            Ordering::Release,
                        );
                        let helpers = same(MAP_SET_INTERIOR_MODE, &MAP_SET_INTERIOR_MODE_PROLOGUE)
                            && same(MAP_ON_DRAG_POST, &MAP_ON_DRAG_POST_PROLOGUE)
                            && same(MAP_SET_CURSOR_NORM, &MAP_SET_CURSOR_NORM_PROLOGUE)
                            && same(MAP_INIT_CURSOR, &MAP_INIT_CURSOR_PROLOGUE)
                            && same(MAP_SET_CURSOR_ACTIVE, &MAP_SET_CURSOR_ACTIVE_PROLOGUE)
                            && same(MAP_MARK_PANNED, &MAP_MARK_PANNED_PROLOGUE)
                            && same(MAP_MGR_RESET_IDLE, &MAP_MGR_RESET_IDLE_PROLOGUE);
                        MAP_HELPERS_OK.store(helpers, Ordering::Release);
                        if helpers
                            && let Err(e) = unsafe {
                                callhook::redirect_call(
                                    base + MAP_CENTER_CURSOR_SITE,
                                    base + MAP_SET_CURSOR_NORM,
                                    map_center_cursor_before,
                                )
                            }
                        {
                            tracing::warn!("menu mouse: the map's cursor re-centring is not hooked ({e})");
                        }
                        tracing::info!(
                            zoom = map_zoom_hooked(),
                            raycast = MAP_RAYCAST_OK.load(Ordering::Relaxed),
                            helpers,
                            "menu mouse: map cursor, drag and wheel zoom hooked"
                        );
                    }
                    Err(e) => tracing::warn!("menu mouse: no map drag (its call is not the code expected: {e})"),
                }
            }
            Err(e) => tracing::warn!("menu mouse: no map drag (no return stub: {e})"),
        }
    }
    let fwui = same(FWUI_AS_CONTAINER, &FWUI_AS_CONTAINER_PROLOGUE)
        && same(FWUI_GET_BOUNDS, &FWUI_GET_BOUNDS_PROLOGUE)
        && same(FWUI_WIDGET_IS_FOCUSABLE, &FWUI_WIDGET_IS_FOCUSABLE_PROLOGUE)
        && same(FWUI_DYN_LIST_WIDGET, &FWUI_DYN_LIST_WIDGET_PROLOGUE)
        && same(FWUI_LIST_ITEM_ID0, &FWUI_LIST_ITEM_ID0_PROLOGUE)
        && same(FWUI_CTRL_PROCESS_FOCUS, &FWUI_CTRL_PROCESS_FOCUS_PROLOGUE)
        && same(FWUI_CTRL_SET_TARGET, &FWUI_CTRL_SET_TARGET_PROLOGUE)
        && same(FWUI_MGR_PROCESS_FOCUS, &FWUI_MGR_PROCESS_FOCUS_PROLOGUE)
        && same(FWUI_MGR_SET_TARGET, &FWUI_MGR_SET_TARGET_PROLOGUE);
    if !fwui {
        tracing::warn!("menu mouse: no hover-to-select (the menus' code is not as expected)");
    } else {
        let tick = unsafe {
            callhook::hook_entry(
                base + UI_SUBSYSTEM_UPDATE,
                &UI_SUBSYSTEM_UPDATE_PROLOGUE,
                ui_subsystem_update_before,
            )
        };
        let on_event = unsafe {
            callhook::hook_entry(
                base + FWUI_FOCUS_SVC_ON_EVENT,
                &FWUI_FOCUS_SVC_ON_EVENT_PROLOGUE,
                focus_svc_on_event_before,
            )
        };
        let dtor = unsafe {
            callhook::hook_entry(
                base + FWUI_FOCUS_SVC_DTOR,
                &FWUI_FOCUS_SVC_DTOR_PROLOGUE,
                focus_svc_dtor_before,
            )
        };
        let push = unsafe { callhook::hook_entry(base + UI_SCREENS_LOOP, &UI_SCREENS_LOOP_PROLOGUE, ui_screens_before) };
        match (tick, on_event, dtor, push) {
            (Ok(()), Ok(()), Ok(()), Ok(())) => tracing::info!(
                "menu mouse: hover-to-select on Esc menus hooked (per-frame 0xcab2f0 + svc OnEvent 0x583f9b0 / dtor 0x22bc100 + push 0x22bf310)"
            ),
            (t, ev, dt, p) => tracing::warn!(
                tick = t.is_ok(),
                on_event = ev.is_ok(),
                dtor = dt.is_ok(),
                push = p.is_ok(),
                "menu mouse: partial Esc hover hooks installed"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AtomicPair, mem_readable, node_has_focusable_leaf, obj_ptr_ok, push_unique_root, rdata_vtable_ok,
        rect_center_inside_y, rect_inside, resolve_top_tab_hit, settings_row_stepper_zone, share_latched,
        should_filter_by_highlight, widget_behaviors_ok,
    };

    #[test]
    fn mem_readable_and_rdata_vtable_reject_unmapped_leaf_crash_pointer() {
        // Reproduces exact crash pointer `0x45000007f0` from `bta6.exe+0x907f29`
        assert!(obj_ptr_ok(0x45_0000_07f0));
        assert!(!mem_readable(0x45_0000_07f0, 0x160));
        let stack_val = [0u64; 64];
        assert!(mem_readable(stack_val.as_ptr() as u64, 0x160));

        let fake_base: usize = 0x1_4000_0000;
        assert!(rdata_vtable_ok(fake_base, 0x1_461b_9f10));
        assert!(rdata_vtable_ok(fake_base, 0x1_4631_4eb0));
        assert!(!rdata_vtable_ok(fake_base, 0x1_4000_1000)); // .text, not .rdata
        assert!(!rdata_vtable_ok(fake_base, 0x9_38ce_4730)); // heap, not .rdata
        assert!(!rdata_vtable_ok(fake_base, 0x1_461b_9f14)); // unaligned
    }

    #[test]
    fn top_tab_bar_and_settings_stepper_hit_zones_compute_exact_deltas() {
        let root_b = [0.0, 0.0, 3840.0, 2160.0];
        let tabs = [
            ([180.0, 150.0, 420.0, 65.0], false, 1usize),
            ([620.0, 150.0, 280.0, 65.0], false, 1),
            ([920.0, 150.0, 340.0, 65.0], true, 2), // active tab (index 2)
            ([1280.0, 150.0, 220.0, 65.0], false, 1),
            ([1520.0, 150.0, 260.0, 65.0], false, 1),
        ];
        // Click TELA (idx 3) from JOGABILIDADE (idx 2) -> +1 RB
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 1350.0, 180.0), Some((true, 1, Some(2))));
        // Click ESQUEMA DE CONTROLE (idx 0) from idx 2 -> -2 LB
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 300.0, 180.0), Some((true, -2, Some(2))));
        // Click [Tab] left icon -> -1 LB
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 100.0, 180.0), Some((true, -1, Some(2))));
        // Click [Q / M5] right icon -> +1 RB
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 1850.0, 180.0), Some((true, 1, Some(2))));
        // Cursor below tab bar -> not on tab bar
        assert_eq!(resolve_top_tab_hit(&tabs, root_b, 300.0, 500.0), Some((false, 0, Some(2))));

        // Settings row stepper zones (< and > on right edge)
        let row = [60.0, 500.0, 1880.0, 110.0];
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 300.0, true), 0); // label -> A
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 60.0 + 1880.0 * 0.916, true), -1); // '<' -> LEFT
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 60.0 + 1880.0 * 0.965, true), 1); // '>' -> RIGHT
        // Non-settings pause row never triggers stepper zone
        assert_eq!(settings_row_stepper_zone(row, 3840.0, 60.0 + 1880.0 * 0.965, false), 0);
    }

    #[test]
    fn obj_ptr_and_behavior_array_guards_reject_corrupt_pointers() {
        assert!(!obj_ptr_ok(0));
        assert!(!obj_ptr_ok(0x1000));
        assert!(!obj_ptr_ok(0x1_0004)); // 4-byte aligned, not 8-byte aligned
        assert!(!obj_ptr_ok(0x2cae_0838_770f_1a11)); // non-canonical garbage from crash dump
        assert!(obj_ptr_ok(0x9_3510_5600));

        // Synthetic widget buffer (at least 0x80 bytes) with safe vs corrupt [w + 0x78]
        #[repr(align(16))]
        struct Buf([u64; 32]);
        let mut w = Buf([0; 32]);
        // Null m_behaviors -> safe (game lookup returns NULL immediately)
        assert!(unsafe { widget_behaviors_ok(w.0.as_ptr() as u64) });

        // Corrupt m_behaviors reproducing the exact 0xC0000005 crash pattern:
        // [node + 0x78] -> node + 0x88, where [node + 0x88] holds non-canonical garbage.
        let base_ptr = w.0.as_ptr() as u64;
        w.0[0x78 / 8] = base_ptr + 0x88;
        w.0[0x88 / 8] = 0x2cae_0838_770f_1a11;
        w.0[0x90 / 8] = 3; // non-zero count
        assert!(!unsafe { widget_behaviors_ok(w.0.as_ptr() as u64) });

        // Valid populated behavior array
        let backing = [0u64; 4];
        let beh_arr = [backing.as_ptr() as u64, 2u64];
        w.0[0x78 / 8] = beh_arr.as_ptr() as u64;
        assert!(unsafe { widget_behaviors_ok(w.0.as_ptr() as u64) });

        // Out-of-bounds count rejected
        let bad_count = [backing.as_ptr() as u64, 999u64];
        w.0[0x78 / 8] = bad_count.as_ptr() as u64;
        assert!(!unsafe { widget_behaviors_ok(w.0.as_ptr() as u64) });
    }

    #[test]
    fn node_has_focusable_leaf_validates_vtables_and_recurses_safely() {
        #[repr(align(16))]
        struct Node([u8; 0x1c0]);
        let vtbl: u64 = 0x1_461b_9f10;

        // Leaf FocusController with [node + 0x1a8] == 1 -> focusable
        let mut leaf = Node([0; 0x1c0]);
        leaf.0[0..8].copy_from_slice(&vtbl.to_le_bytes());
        leaf.0[0x1a8..0x1ac].copy_from_slice(&1u32.to_le_bytes());
        assert!(unsafe { node_has_focusable_leaf(vtbl, leaf.0.as_ptr() as u64, false, 0) });
        // Wrong vtable -> rejected cleanly
        assert!(!unsafe { node_has_focusable_leaf(vtbl + 8, leaf.0.as_ptr() as u64, false, 0) });

        // Parent FocusController with child pointing to leaf -> focusable
        let children = [leaf.0.as_ptr() as u64];
        let mut parent = Node([0; 0x1c0]);
        parent.0[0..8].copy_from_slice(&vtbl.to_le_bytes());
        parent.0[0x60..0x68].copy_from_slice(&(children.as_ptr() as u64).to_le_bytes());
        parent.0[0x68..0x6a].copy_from_slice(&1u16.to_le_bytes());
        assert!(unsafe { node_has_focusable_leaf(vtbl, parent.0.as_ptr() as u64, false, 0) });

        // Root deduplication
        let mut roots = [(false, 0u64); 64];
        let mut len = 0;
        push_unique_root(&mut roots, &mut len, false, 0x1_0000);
        push_unique_root(&mut roots, &mut len, false, 0x1_0000);
        push_unique_root(&mut roots, &mut len, true, 0x2_0000);
        assert_eq!(len, 2);
        assert_eq!(roots[0], (false, 0x1_0000));
        assert_eq!(roots[1], (true, 0x2_0000));
    }

    #[test]
    fn highlight_filter_never_locks_out_single_bar_pause_menus() {
        // Pause submenus with a single moving highlight bar (`1` of `3` rows) must NOT filter.
        assert!(!should_filter_by_highlight(1, 3));
        assert!(!should_filter_by_highlight(0, 3));
        // Settings lists where every selectable row has the highlight vtable (`4` of `6`) filter headers.
        assert!(should_filter_by_highlight(4, 6));
        // Lists where every visible row has the highlight vtable need no filtering.
        assert!(!should_filter_by_highlight(4, 4));
        // Relaxed center-Y clip accepts rows whose highlight border overhangs horizontally/vertically.
        let clip = Some([100.0, 200.0, 400.0, 300.0]);
        assert!(rect_center_inside_y([92.0, 195.0, 416.0, 40.0], clip));
        assert!(!rect_center_inside_y([100.0, 150.0, 400.0, 40.0], clip));
    }

    #[test]
    fn rect_inside_clips_partially_scrolled_rows_with_slack() {
        let clip = Some([100.0, 200.0, 400.0, 300.0]);
        assert!(rect_inside([100.0, 200.0, 400.0, 40.0], clip));
        assert!(rect_inside([99.0, 198.5, 401.5, 40.0], clip)); // within 2 px slack
        assert!(!rect_inside([100.0, 190.0, 400.0, 40.0], clip)); // clipped at top edge
        assert!(!rect_inside([100.0, 470.0, 400.0, 40.0], clip)); // clipped at bottom edge
        assert!(rect_inside([100.0, 190.0, 400.0, 40.0], None));
    }

    #[test]
    fn atomic_pair_accumulates_and_drains_signed_deltas_without_carry_leak() {
        let pair = AtomicPair::new();
        assert_eq!(pair.take(), (0, 0));
        // Negative dx must not borrow from dy, and negative dy must preserve sign.
        pair.add(-12, 7);
        pair.add(-3, -20);
        pair.add(5, 1);
        assert_eq!(pair.take(), (-10, -12));
        assert_eq!(pair.take(), (0, 0));
        pair.add(42, -99);
        pair.clear();
        assert_eq!(pair.take(), (0, 0));
    }

    #[test]
    fn share_latched_shares_across_blending_cameras_in_same_engine_tick() {
        // Same block never reuses latch (next frame of same camera drains fresh delta).
        assert!(!share_latched(0x1000, 0x1000, 10_000, 10_500, 500, 500));
        // Different block within 1.5 ms shares even without engine_ms.
        assert!(share_latched(0x1000, 0x2000, 10_000, 11_000, 0, 0));
        // Different block > 1.5 ms later in the SAME engine tick shares.
        assert!(share_latched(0x1000, 0x2000, 10_000, 18_000, 500, 500));
        // Different block in a NEW engine tick (> 1.5 ms later) drains fresh delta.
        assert!(!share_latched(0x1000, 0x2000, 10_000, 43_333, 500, 533));
        // Stale (> 50 ms) never shares even if engine clock paused.
        assert!(!share_latched(0x1000, 0x2000, 10_000, 70_000, 500, 500));
    }
}
