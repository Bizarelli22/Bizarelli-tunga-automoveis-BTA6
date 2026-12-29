//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

mod framepace;

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Only this event is the blocking flip before Present.
const FLIP: u32 = 2;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);
/// Final spin-wait margin before a frame-wait deadline (`1.5 ms`), absorbing
/// Windows `sleep()` timer overshoot (~0.5–1.5 ms) for smooth 30/40/60 FPS cap
/// frame pacing.
const SPIN_MARGIN: Duration = Duration::from_micros(1500);
/// Final spin when reusing a Windows high-resolution waitable timer (`600 us`).
const TIMER_MARGIN: Duration = Duration::from_micros(600);

#[cfg(any(windows, test))]
fn timer_request(coarse: Duration) -> Option<(i64, u32)> {
    let ticks = i64::try_from(coarse.as_nanos().div_ceil(100)).ok()?;
    let timeout = u32::try_from(coarse.as_millis()).ok()?.checked_add(50)?;
    (ticks != 0 && timeout != u32::MAX).then_some((-ticks, timeout))
}

#[cfg(windows)]
mod waitable {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW,
        SYNCHRONIZATION_SYNCHRONIZE, SetWaitableTimer, TIMER_MODIFY_STATE, WaitForSingleObject,
    };

    thread_local! {
        static TIMER: Option<OwnedHandle> = open();
    }

    pub(super) fn enabled() -> bool {
        static ENABLED: OnceLock<bool> = OnceLock::new();
        *ENABLED.get_or_init(|| {
            let on = !matches!(
                std::env::var("LARP_FRAME_WAITABLE_TIMER").ok().as_deref().map(str::trim),
                Some("0" | "off" | "false" | "OFF" | "FALSE")
            );
            if on {
                tracing::info!(
                    spin_us = TIMER_MARGIN.as_micros() as u64,
                    "frame pacing: per-thread high-res waitable timers enabled (LARP_FRAME_WAITABLE_TIMER)"
                );
            }
            on
        })
    }

    fn open() -> Option<OwnedHandle> {
        // SAFETY: unnamed, auto-reset high-resolution waitable timer.
        let raw = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(),
                std::ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
            )
        };
        if raw.is_null() {
            return None;
        }
        // SAFETY: unique owner, closed at TLS teardown.
        Some(unsafe { OwnedHandle::from_raw_handle(raw) })
    }

    pub(super) fn sleep_until(wake: Instant) -> bool {
        let result = TIMER
            .try_with(|timer| {
                let Some(timer) = timer else {
                    return WAIT_FAILED;
                };
                let coarse = wake.saturating_duration_since(Instant::now());
                if coarse.is_zero() {
                    return WAIT_OBJECT_0;
                }
                let Some((due, timeout)) = timer_request(coarse) else {
                    return WAIT_FAILED;
                };
                let handle = timer.as_raw_handle();
                // SAFETY: private thread-local handle; kernel copies `due` synchronously.
                unsafe {
                    if SetWaitableTimer(handle, &due, 0, None, std::ptr::null(), 0) == 0 {
                        return WAIT_FAILED;
                    }
                    WaitForSingleObject(handle, timeout)
                }
            })
            .unwrap_or(WAIT_FAILED);
        if result == WAIT_TIMEOUT {
            static WARN: std::sync::Once = std::sync::Once::new();
            WARN.call_once(|| {
                tracing::warn!("frame pacing: waitable timer timed out, using fallback wait")
            });
        }
        result == WAIT_OBJECT_0
    }
}

/// Splits a wait duration into `(coarse_sleep, spin_tail)`: sleeps up to
/// [`SPIN_MARGIN`] before the deadline and spins the remaining tail.
fn sleep_spin_split(wait: Duration) -> (Duration, Duration) {
    if wait.is_zero() {
        return (Duration::ZERO, Duration::ZERO);
    }
    if wait > SPIN_MARGIN {
        (wait - SPIN_MARGIN, SPIN_MARGIN)
    } else {
        (Duration::ZERO, wait)
    }
}

/// Hybrid high-resolution waitable timer (or coarse sleep fallback) + spin tail.
fn sleep_then_spin(wait: Duration) {
    if wait.is_zero() {
        return;
    }
    let Some(deadline) = Instant::now().checked_add(wait) else {
        return;
    };
    #[cfg(windows)]
    {
        if waitable::enabled() && wait > TIMER_MARGIN {
            let wake = deadline - TIMER_MARGIN;
            if !waitable::sleep_until(wake) {
                let rem = deadline.saturating_duration_since(Instant::now());
                let (coarse, _) = sleep_spin_split(rem);
                if !coarse.is_zero() {
                    std::thread::sleep(coarse);
                }
            }
            while Instant::now() < deadline {
                std::hint::spin_loop();
            }
            return;
        }
    }
    let (coarse, _) = sleep_spin_split(wait);
    if !coarse.is_zero() {
        std::thread::sleep(coarse);
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

static PACER: Mutex<Option<framepace::Pacer>> = Mutex::new(None);

/// Turn adaptive blocking-flip pacing on or off live (`LARP_FRAME_PACING`).
pub fn set_frame_pacing(on: bool) {
    framepace::set(on);
    if !on {
        *PACER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Whether adaptive blocking-flip pacing is currently enabled.
pub fn frame_pacing() -> bool {
    framepace::enabled()
}

struct Clock {
    start: Instant,
    /// Base title interval requested by `SetFrameIntervalX` (e.g. 16.67 ms for 60 FPS).
    interval: Duration,
    /// Active Frame Generation multiplier applied to this clock epoch (`1` = native/menu,
    /// `2..=4` = post-FG display cap so `frame_rate = 60` locks displayed FPS to 60).
    applied_mult: u32,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

/// Opt-in toggle (`LARP_FG_DISPLAY_CAP=1`, default OFF): when enabled and Frame
/// Generation is actively generating (`mult > 1`), paces native frames at
/// `interval * mult` so `frame_rate = 60` locks displayed FPS to 60 (30 native).
/// Default OFF keeps native frames unthrottled (better 1% low, lower input
/// latency, cleaner motion vectors) while `xefg.rs` enforces the post-FG safety
/// ceiling natively inside XeLL (`LARP_FG_MAX_FPS`).
fn fg_display_cap_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(
            std::env::var("LARP_FG_DISPLAY_CAP").ok().as_deref().map(str::trim),
            Some("1" | "on" | "true" | "yes" | "ON" | "TRUE" | "YES")
        );
        if on {
            tracing::info!("frame pacing: strict post-FG display FPS cap enabled (LARP_FG_DISPLAY_CAP=1)");
        }
        on
    })
}

fn live_fg_display_multiplier() -> u32 {
    let xefg = crate::xefg::live_shown_each();
    if xefg > 1 {
        return xefg;
    }
    let extra = crate::dlssfg::generated_each();
    if extra > 0 {
        return extra + 1;
    }
    1
}

use bta6_hydration::pacing::{
    effective_clock_interval, parse_bg_cap_env, parse_menu_cap_env, update_menu_state,
};

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);
// Port of upstream d61fde2856d0 / Zelbrad VIda-LARP 6426a77.
static LAST_BEGIN: Mutex<Option<Instant>> = Mutex::new(None);

pub(crate) fn even_pacing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_EVEN_PACING").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("even frame pacing enabled; FSR 2x uses GPU fence timing");
        }
        on
    })
}

fn paced_start(previous: Option<Instant>, interval: Duration, now: Instant) -> Instant {
    let target = previous.map_or(now, |t| t + interval);
    // Keep tiny wake-up errors off the next tick, but rebase on real stalls.
    if now.saturating_duration_since(target) < Duration::from_millis(2) { target } else { now }
}

/// Live `frame_rate` override from F10 (`larp_hle::settings::asking`, issue #219):
/// `(interval_us, until_frame)`. When the title commits a live `frame_rate` change,
/// its `frame_settings_apply_display_q` reads the previous value and calls
/// `SetFrameIntervalX` with the stale interval right before committing the new
/// block. Applying the new interval immediately and correcting any stale
/// `SetFrameIntervalX` during that commit window eliminates the 1-change lag.
static LIVE_OVERRIDE_US: AtomicU64 = AtomicU64::new(0);
static LIVE_OVERRIDE_UNTIL: AtomicU64 = AtomicU64::new(0);
static UNLIMITED: AtomicBool = AtomicBool::new(false);

static LAST_ORIGIN_DRAWN: AtomicU64 = AtomicU64::new(0);
static MENU_LOW_STREAK: AtomicU64 = AtomicU64::new(0);
static IN_MENU_CAP: AtomicBool = AtomicBool::new(false);

fn menu_cap_interval() -> Option<Duration> {
    static INTERVAL: OnceLock<Option<Duration>> = OnceLock::new();
    *INTERVAL.get_or_init(|| {
        let raw = std::env::var("LARP_MENU_CAP").ok();
        parse_menu_cap_env(raw.as_deref())
    })
}

fn bg_cap_interval() -> Option<Duration> {
    static INTERVAL: OnceLock<Option<Duration>> = OnceLock::new();
    *INTERVAL.get_or_init(|| {
        let raw = std::env::var("LARP_BG_CAP").ok();
        let parsed = parse_bg_cap_env(raw.as_deref());
        if let Some(iv) = parsed {
            tracing::info!(bg_cap_fps = (1_000_000 / iv.as_micros().max(1)), "frame pacing: Alt+Tab background FPS cap enabled (LARP_BG_CAP)");
        }
        parsed
    })
}

/// True when the game window is NOT the current Win32 foreground window.
fn is_window_unfocused() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain Win32 query on the current foreground HWND.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return true;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        pid != std::process::id()
    }
}

/// True when `unlimited` mode should yield to a healthy menu cap (frozen/pause
/// screens) or opt-in `LARP_BG_CAP` (unfocused Alt+Tab) so the GPU stays cool.
fn unlimited_menu_cap_active() -> Option<Duration> {
    if let Some(bg_iv) = bg_cap_interval()
        && is_window_unfocused()
    {
        return Some(bg_iv);
    }
    if is_unlimited() && IN_MENU_CAP.load(Ordering::Acquire) {
        menu_cap_interval()
    } else {
        None
    }
}

/// Enables or disables completely unlocked frame pacing (`frame_rate = unlimited`).
/// Also synchronizes XeLL's optional FG safety ceiling via [`crate::xefg::set_unlimited`].
pub fn set_unlimited(on: bool) {
    let prev = UNLIMITED.swap(on, Ordering::Release);
    if prev != on {
        tracing::info!(unlimited = on, "frame pacing: unlimited FPS mode updated");
    }
    crate::xefg::set_unlimited(on);
}

/// True when `frame_rate = unlimited` is active (bypasses layer frame wait & pacer).
pub fn is_unlimited() -> bool {
    UNLIMITED.load(Ordering::Acquire)
}

/// Applies a live `frame_rate` cap from the layer's F10 settings menu immediately
/// and shields the clock against the title's stale `SetFrameIntervalX` calls
/// emitted during the same settings commit (#219). Passing `Some(0)` enables
/// completely unlocked `unlimited` mode.
pub fn apply_live_fps(fps: Option<u32>) {
    match fps {
        Some(0) => {
            LIVE_OVERRIDE_US.store(0, Ordering::Relaxed);
            LIVE_OVERRIDE_UNTIL.store(0, Ordering::Relaxed);
            set_unlimited(true);
            *PACER.lock().unwrap_or_else(|e| e.into_inner()) = None;
            tracing::info!("frame interval: applied live unlimited FPS (all software limiters unlocked)");
            return;
        }
        None => {
            LIVE_OVERRIDE_US.store(0, Ordering::Relaxed);
            LIVE_OVERRIDE_UNTIL.store(0, Ordering::Relaxed);
            set_unlimited(false);
            return;
        }
        Some(_) => {
            set_unlimited(false);
        }
    }
    let fps = fps.unwrap();
    let us = (1_000_000u64 + u64::from(fps) / 2) / u64::from(fps);
    let until = FRAME.load(Ordering::Relaxed).saturating_add(4);
    LIVE_OVERRIDE_US.store(us, Ordering::Relaxed);
    LIVE_OVERRIDE_UNTIL.store(until, Ordering::Release);
    let interval = Duration::from_micros(us);
    tracing::info!(fps, ?interval, "frame interval: applied live frame_rate setting");
    set_clock_interval(interval);
}

fn set_clock_interval(interval: Duration) {
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    let (_, applied_mult) = effective_clock_interval(
        interval,
        live_fg_display_multiplier(),
        fg_display_cap_enabled(),
    );
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        applied_mult,
        first,
    });
    *PACER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn effective_interval_us(asked_us: u32) -> Duration {
    let override_us = LIVE_OVERRIDE_US.load(Ordering::Relaxed);
    if override_us != 0 && FRAME.load(Ordering::Relaxed) <= LIVE_OVERRIDE_UNTIL.load(Ordering::Acquire) {
        return Duration::from_micros(override_us);
    }
    if override_us != 0 {
        LIVE_OVERRIDE_US.store(0, Ordering::Relaxed);
    }
    match asked_us {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    }
}

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let interval = effective_interval_us(length);
    tracing::info!(?interval, asked_us = length, "frame interval: asked by the title");
    set_clock_interval(interval);
    S_OK
}

/// The clock's effective interval now (a sixtieth before the title set one,
/// scaled by the live FG multiplier when `LARP_FG_DISPLAY_CAP` is enabled).
fn clock_interval() -> Duration {
    let base = clock().as_ref().map_or(SIXTIETH, |c| c.interval);
    effective_clock_interval(base, live_fg_display_multiplier(), fg_display_cap_enabled()).0
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), and how long until it.
fn next_tick(kind: u32) -> (u64, Duration) {
    let mut clock = clock();
    let mult_now = live_fg_display_multiplier();
    let cap_on = fg_display_cap_enabled();
    let c = clock.get_or_insert_with(|| {
        let (_, applied_mult) = effective_clock_interval(SIXTIETH, mult_now, cap_on);
        Clock {
            start: Instant::now(),
            interval: SIXTIETH,
            applied_mult,
            first: 0,
        }
    });
    let (eff_interval, target_mult) = effective_clock_interval(c.interval, mult_now, cap_on);
    if c.applied_mult != target_mult {
        // Rebase clock origin cleanly on menu <-> FG-world multiplier transitions
        // so ticks never jump backward or stall.
        c.first = LAST
            .iter()
            .map(|t| t.load(Ordering::Relaxed))
            .max()
            .unwrap_or(c.first);
        c.start = Instant::now();
        c.applied_mult = target_mult;
        *PACER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    let elapsed = c.start.elapsed().as_nanos();
    let interval = eff_interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
    )
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    larp_tracy::title_thread_name("title: waits for frame events");
    let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
    let origin = kind == ORIGIN;
    let menu_cap = unlimited_menu_cap_active();
    let unlimited = is_unlimited() && menu_cap.is_none();
    let (mut tick, mut wait) = if unlimited {
        (last(kind).load(Ordering::Relaxed).saturating_add(1), Duration::ZERO)
    } else if let Some(cap_iv) = menu_cap {
        // Healthy 60 FPS pace on Pause/Menu screens while `unlimited` is on.
        let now = Instant::now();
        let prev = *LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
        let w = paced_start(prev, cap_iv, now).saturating_duration_since(now);
        (last(kind).load(Ordering::Relaxed).saturating_add(1), w)
    } else {
        next_tick(kind)
    };
    let limit = Duration::from_millis(u64::from(timeout_ms));
    let interval = if unlimited {
        Duration::ZERO
    } else if let Some(cap_iv) = menu_cap {
        cap_iv
    } else {
        clock_interval()
    };
    // A poll: its time is up before the clock's next tick can come.
    let _timed = crate::framewaits::call(if !unlimited && menu_cap.is_none() && limit < interval {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (one run: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before.
    let even = !unlimited && menu_cap.is_none() && origin && even_pacing() && limit >= interval;
    if even {
        let last = *LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        wait = paced_start(last, interval, now).saturating_duration_since(now);
    } else if !unlimited
        && menu_cap.is_none()
        && limit >= wait
        && tick > last(kind).load(Ordering::Relaxed) + 1
    {
        tick -= 1;
        wait = Duration::ZERO;
    }
    // Smooth Frame Pacing (#2566, LARP_FRAME_PACING): adaptive blocking-flip
    // hold when GPU/CPU-bound below the title's cap; automatically suspends
    // while DLSS/FSR/XeSS Frame Generation or `unlimited` mode is active.
    let fg_active = crate::dlssfg::running().is_some() || crate::xefg::presents();
    let adaptive_flip = !unlimited
        && menu_cap.is_none()
        && kind == FLIP
        && limit >= interval
        && framepace::enabled()
        && !fg_active;
    let mut sampled_flip = false;
    if adaptive_flip {
        let interval_us = interval.as_micros().min(u128::from(u32::MAX)) as u32;
        let mut guard = PACER.lock().unwrap_or_else(|e| e.into_inner());
        let pacer = guard.get_or_insert_with(framepace::Pacer::default);
        if let Some(hold) = pacer.arrived(Instant::now(), interval_us) {
            wait = wait.max(hold);
        }
        sampled_flip = true;
    } else if kind == FLIP && fg_active {
        *PACER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    let wait_us = wait.min(limit).as_micros() as u64;
    crate::framewaits::slept(wait_us);
    crate::host::note_hitch_us(crate::host::HITCH_FRAME_WAIT, wait_us);
    let hr = if wait > limit {
        sleep_then_spin(limit);
        TIMEOUT
    } else {
        sleep_then_spin(wait);
        if sampled_flip {
            if let Some(pacer) = PACER.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                pacer.released(Instant::now());
            }
        }
        last(kind).fetch_max(tick, Ordering::Relaxed);
        if even || (menu_cap.is_some() && origin) {
            let mut last = LAST_BEGIN.lock().unwrap_or_else(|e| e.into_inner());
            *last = Some(paced_start(*last, interval, Instant::now()));
        }
        S_OK
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        // Track frozen/Pause/Menu screens so `unlimited` caps menus cleanly at 60 FPS
        // and releases immediately on the first 3D world frame.
        let drawn_now = crate::draw::drawn();
        let prev_drawn = LAST_ORIGIN_DRAWN.swap(drawn_now, Ordering::Relaxed);
        let mut streak = MENU_LOW_STREAK.load(Ordering::Relaxed);
        let in_menu = update_menu_state(prev_drawn, drawn_now, &mut streak);
        MENU_LOW_STREAK.store(streak, Ordering::Relaxed);
        IN_MENU_CAP.store(in_menu, Ordering::Release);
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        // The title's frame as it begins one: the origin event's new token.
        larp_tracy::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::cardmem::pressure_tick(frame);
        if crate::resource::idle_low() {
            crate::resource::residency_tick();
        }
        crate::stall::start();
        crate::reflex::submit_begin();
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_origin_resets_deadline_without_a_short_catchup_frame() {
        let t = Instant::now();
        let late = t + Duration::from_millis(24);
        assert_eq!(paced_start(None, SIXTIETH, t), t);
        assert_eq!(paced_start(Some(t), SIXTIETH, t + Duration::from_millis(17)), t + SIXTIETH);
        assert_eq!(paced_start(Some(t), SIXTIETH, late), late);
        assert_eq!(paced_start(Some(late), SIXTIETH, late), late + SIXTIETH);
    }

    #[test]
    fn sleep_spin_split_keeps_zero_overhead_and_caps_spin_tail_at_1500us() {
        assert_eq!(sleep_spin_split(Duration::ZERO), (Duration::ZERO, Duration::ZERO));
        assert_eq!(
            sleep_spin_split(Duration::from_micros(500)),
            (Duration::ZERO, Duration::from_micros(500))
        );
        assert_eq!(
            sleep_spin_split(Duration::from_micros(1500)),
            (Duration::ZERO, Duration::from_micros(1500))
        );
        assert_eq!(
            sleep_spin_split(Duration::from_micros(1501)),
            (Duration::from_micros(1), Duration::from_micros(1500))
        );
        assert_eq!(
            sleep_spin_split(SIXTIETH),
            (Duration::from_micros(16_667 - 1500), Duration::from_micros(1500))
        );

        let t0 = Instant::now();
        sleep_then_spin(Duration::ZERO);
        assert!(t0.elapsed() < Duration::from_millis(5));

        sleep_then_spin(Duration::MAX);
    }

    #[test]
    fn live_fps_override_absorbs_stale_title_set_interval_during_commit() {
        let saved_frame = FRAME.load(Ordering::Relaxed);
        FRAME.store(100, Ordering::Relaxed);

        // Live 30 -> 60 change: stale 33.333ms from the title during commit is overridden to 16.667ms.
        apply_live_fps(Some(60));
        assert_eq!(effective_interval_us(33_333), Duration::from_micros(16_667));
        // Live 60 -> 30 change: stale 16.667ms is overridden to 33.333ms.
        apply_live_fps(Some(30));
        assert_eq!(effective_interval_us(16_667), Duration::from_micros(33_333));
        // Once the commit window passes, the title's own SetFrameIntervalX takes effect normally.
        FRAME.store(105, Ordering::Relaxed);
        assert_eq!(effective_interval_us(25_000), Duration::from_micros(25_000));

        apply_live_fps(None);
        FRAME.store(saved_frame, Ordering::Relaxed);
    }

    #[test]
    fn fg_display_cap_scales_native_interval_only_while_fg_generates() {
        // 60 FPS cap with FG off/paused (mult = 1): full 60 FPS in menus and native gameplay.
        assert_eq!(effective_clock_interval(SIXTIETH, 1, true), (SIXTIETH, 1));
        // 60 FPS cap with 2x FG active: paces native to 30 FPS -> locked 60 FPS displayed.
        assert_eq!(
            effective_clock_interval(SIXTIETH, 2, true),
            (Duration::from_micros(33_334), 2)
        );
        // 120 FPS cap with 2x FG active: paces native to 60 FPS -> locked 120 FPS displayed.
        let hz120 = Duration::from_micros(8_333);
        assert_eq!(
            effective_clock_interval(hz120, 2, true),
            (Duration::from_micros(16_666), 2)
        );
        // Opt-out LARP_FG_DISPLAY_CAP=0 keeps native interval untouched.
        assert_eq!(effective_clock_interval(SIXTIETH, 2, false), (SIXTIETH, 1));
    }

    #[test]
    fn live_fps_zero_toggles_unlimited_mode_cleanly() {
        apply_live_fps(Some(0));
        assert!(is_unlimited());
        apply_live_fps(Some(60));
        assert!(!is_unlimited());
        apply_live_fps(None);
        assert!(!is_unlimited());
    }

    #[test]
    fn menu_cap_engages_after_low_draw_streak_and_releases_on_first_world_frame() {
        let mut streak = 0;
        let mut drawn = 10_000;
        for _ in 0..7 {
            let next = drawn + 11;
            assert!(!update_menu_state(drawn, next, &mut streak));
            drawn = next;
        }
        // 8th consecutive low-draw frame engages healthy 60 FPS menu cap.
        let next = drawn + 11;
        assert!(update_menu_state(drawn, next, &mut streak));
        drawn = next;
        // First 3D world frame (>= 350 draws) releases immediately to unlimited.
        assert!(!update_menu_state(drawn, drawn + 2_500, &mut streak));
        assert_eq!(streak, 0);
    }
}
