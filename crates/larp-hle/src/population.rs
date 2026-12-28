//! Live crowd/traffic population scaling (`larp_game::hooks::Population`) +
//! native zero-overhead 3-tier Adaptive FPS Hydration controller.
//!
//! Population density getters in the title return a `f32` multiplier in `xmm0`.
//! Multiplying those return values live scales ambient pedestrian counts,
//! scenario peds, active traffic vehicles, and parked vehicles with a single
//! RIP-relative `vmulss` (0 overhead when idle).
//!
//! When FPS has headroom, all 5 channels stay at 100% of the user's configured
//! density (zero visual downgrade). When dense city scenes, storms, or VRAM
//! pressure (`VramState::Drain`) push frame times above target (`~31.25 ms` with
//! 2x FG for 64+ shown FPS, or `~16.95 ms` for 60 native FPS), an asymmetric
//! hysteresis controller sheds density in 3 visual-priority tiers:
//! - Tier 1 (shed first, pressure 0.0..0.60): parked curbside vehicles and idle
//!   scenario bystanders (`100% -> 25%` of user baseline).
//! - Tier 2 (gentle trim, pressure 0.35..1.00): active road traffic (`-> 55%`)
//!   and main sidewalk peds (`-> 60%`).
//! - Tier 3 (protected floor + smooth recovery after 2.5 s hold): never empties
//!   streets and ramps smoothly back to 100% once headroom returns.

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

const MAX_DENSITY_SCALE: f32 = 1.5;

const MIN_VALID_FRAME_MS: f32 = 2.0;
const MAX_VALID_FRAME_MS: f32 = 180.0;
const EVAL_INTERVAL_S: f32 = 0.25;
const ATTACK_RATE: f32 = 1.25;
const RECOVERY_RATE: f32 = 0.16;
const HOLD_SEC: f32 = 2.5;
const TIER1_PARKED_FLOOR: f32 = 0.25;
const TIER1_SCENARIO_FLOOR: f32 = 0.25;
const TIER2_TRAFFIC_FLOOR: f32 = 0.55;
const TIER2_CROWD_FLOOR: f32 = 0.60;
const DRAIN_MIN_PRESSURE: f32 = 0.45;

struct HookTargets {
    crowd_cap: &'static AtomicU32,
    crowd: &'static AtomicU32,
    crowd_scenario: &'static AtomicU32,
    traffic: &'static AtomicU32,
    traffic_parked: &'static AtomicU32,
}

#[derive(Clone, Copy, Debug)]
struct AdaptiveScales {
    crowd_cap: f32,
    crowd: f32,
    crowd_scenario: f32,
    traffic: f32,
    traffic_parked: f32,
}

impl Default for AdaptiveScales {
    fn default() -> Self {
        Self {
            crowd_cap: 1.0,
            crowd: 1.0,
            crowd_scenario: 1.0,
            traffic: 1.0,
            traffic_parked: 1.0,
        }
    }
}

fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Computes per-tier multipliers (`0.0..=1.0`) from normalized `pressure ∈ [0, 1]`.
/// Tier 1 (parked cars & idle scenario peds) sheds first (`0.0..0.60`), leaving
/// live road traffic and main sidewalk peds untouched under light load.
fn scales_for_pressure(pressure: f32) -> AdaptiveScales {
    let p = pressure.clamp(0.0, 1.0);
    if p <= 0.001 {
        return AdaptiveScales::default();
    }
    let t1 = smoothstep(p / 0.60);
    let t2 = smoothstep((p - 0.35) / 0.65);
    let crowd = lerp(1.0, TIER2_CROWD_FLOOR, t2);
    let traffic = lerp(1.0, TIER2_TRAFFIC_FLOOR, t2);
    AdaptiveScales {
        crowd_cap: crowd,
        crowd,
        crowd_scenario: lerp(1.0, TIER1_SCENARIO_FLOOR, t1),
        traffic,
        traffic_parked: lerp(1.0, TIER1_PARKED_FLOOR, t1),
    }
}

struct Hydrator {
    last_frame: Option<Instant>,
    accum_ms: f32,
    accum_frames: u32,
    accum_s: f32,
    ema_ms: f32,
    pressure: f32,
    hold_left_s: f32,
    active_logged: bool,
}

impl Hydrator {
    const fn new() -> Self {
        Self {
            last_frame: None,
            accum_ms: 0.0,
            accum_frames: 0,
            accum_s: 0.0,
            ema_ms: 0.0,
            pressure: 0.0,
            hold_left_s: 0.0,
            active_logged: false,
        }
    }

    /// Advances the asymmetric PI hysteresis controller by `window_s` seconds
    /// given the measured mean frame time `avg_ms`, `target_ms`, and VRAM
    /// pressure tier (`3 == Drain`). Returns the new pressure `∈ [0.0, 1.0]`.
    fn step(&mut self, avg_ms: f32, window_s: f32, target_ms: f32, vram_tier: u8) -> f32 {
        self.ema_ms = if self.ema_ms <= 0.0 {
            avg_ms
        } else if avg_ms > self.ema_ms {
            // Fast asymmetric attack so sudden city/storm spikes are caught within 250 ms.
            self.ema_ms * 0.45 + avg_ms * 0.55
        } else {
            // Smooth recovery filter to prevent oscillation from a single fast frame.
            self.ema_ms * 0.75 + avg_ms * 0.25
        };
        let draining = vram_tier >= 3;
        let over_ratio = (self.ema_ms - target_ms) / target_ms.max(8.0);
        if over_ratio > 0.03 {
            let rate = ATTACK_RATE * (0.5 + over_ratio.min(1.5));
            self.pressure = (self.pressure + rate * window_s).min(1.0);
            self.hold_left_s = HOLD_SEC;
        } else if draining {
            self.pressure = self.pressure.max(DRAIN_MIN_PRESSURE);
            self.hold_left_s = HOLD_SEC;
        } else if self.ema_ms <= target_ms * 0.97 {
            if self.hold_left_s > 0.0 {
                self.hold_left_s = (self.hold_left_s - window_s).max(0.0);
            } else if self.pressure > 0.0 {
                self.pressure = (self.pressure - RECOVERY_RATE * window_s).max(0.0);
            }
        }
        self.pressure
    }
}

struct PopulationState {
    crowd_scale_bits: AtomicU32,
    crowd_cap_scale_bits: AtomicU32,
    traffic_scale_bits: AtomicU32,
    adapt_pressure_bits: AtomicU32,
    fg_active: AtomicBool,
    target_fps_cap: AtomicU32,
    crowd_hooked: AtomicBool,
    traffic_hooked: AtomicBool,
    targets: OnceLock<HookTargets>,
    hydrator: Mutex<Hydrator>,
}

static STATE: PopulationState = PopulationState::new();

fn adaptive_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("LARP_ADAPTIVE_FPS")
                .ok()
                .as_deref()
                .map(str::trim),
            Some("0" | "off" | "OFF" | "false" | "FALSE" | "no" | "NO")
        )
    })
}

fn clamp_scale(scale: Option<f32>) -> f32 {
    match scale {
        Some(v) if v.is_finite() => v.clamp(0.0, MAX_DENSITY_SCALE),
        _ => 1.0,
    }
}

impl PopulationState {
    const fn new() -> Self {
        Self {
            crowd_scale_bits: AtomicU32::new(1.0_f32.to_bits()),
            crowd_cap_scale_bits: AtomicU32::new(1.0_f32.to_bits()),
            traffic_scale_bits: AtomicU32::new(1.0_f32.to_bits()),
            adapt_pressure_bits: AtomicU32::new(0.0_f32.to_bits()),
            fg_active: AtomicBool::new(false),
            target_fps_cap: AtomicU32::new(60),
            crowd_hooked: AtomicBool::new(false),
            traffic_hooked: AtomicBool::new(false),
            targets: OnceLock::new(),
            hydrator: Mutex::new(Hydrator::new()),
        }
    }

    fn set_hook_targets(
        &self,
        crowd_cap: &'static AtomicU32,
        crowd: &'static AtomicU32,
        crowd_scenario: &'static AtomicU32,
        traffic: &'static AtomicU32,
        traffic_parked: &'static AtomicU32,
    ) {
        let _ = self.targets.set(HookTargets {
            crowd_cap,
            crowd,
            crowd_scenario,
            traffic,
            traffic_parked,
        });
        self.sync_targets();
    }

    fn mark_hooked(&self, crowd: bool, traffic: bool) {
        self.crowd_hooked.store(crowd, Ordering::Release);
        self.traffic_hooked.store(traffic, Ordering::Release);
        self.sync_targets();
    }

    fn adaptive_scales(&self) -> AdaptiveScales {
        scales_for_pressure(f32::from_bits(self.adapt_pressure_bits.load(Ordering::Acquire)))
    }

    fn sync_targets(&self) {
        if let Some(t) = self.targets.get() {
            let ad = self.adaptive_scales();
            let c_ok = self.is_crowd_hooked();
            let t_ok = self.is_traffic_hooked();
            let c_base = if c_ok { self.crowd() } else { 1.0 };
            let c_cap = if c_ok { self.crowd_cap() } else { 1.0 };
            let tr_base = if t_ok { self.traffic() } else { 1.0 };

            t.crowd_cap
                .store((c_cap * if c_ok { ad.crowd_cap } else { 1.0 }).to_bits(), Ordering::Release);
            t.crowd
                .store((c_base * if c_ok { ad.crowd } else { 1.0 }).to_bits(), Ordering::Release);
            t.crowd_scenario.store(
                (c_base * if c_ok { ad.crowd_scenario } else { 1.0 }).to_bits(),
                Ordering::Release,
            );
            t.traffic
                .store((tr_base * if t_ok { ad.traffic } else { 1.0 }).to_bits(), Ordering::Release);
            t.traffic_parked.store(
                (tr_base * if t_ok { ad.traffic_parked } else { 1.0 }).to_bits(),
                Ordering::Release,
            );
        }
    }

    fn target_frame_ms(&self) -> f32 {
        let cap = self.target_fps_cap.load(Ordering::Acquire).clamp(20, 144);
        if self.fg_active.load(Ordering::Acquire) {
            // With post-FG display cap (60 FPS displayed = 33.33 ms native),
            // give a tiny margin (34.0 ms = ~58.8 FPS shown) so locked 60 FPS
            // keeps 100% density while still shedding on real Vice City dips.
            if cap <= 60 {
                34.0
            } else {
                (2000.0 / cap as f32).clamp(13.8, 31.25)
            }
        } else {
            match cap {
                0..=30 => 33.8,
                31..=45 => 25.0,
                _ => 16.95,
            }
        }
    }

    fn tick_frame(&self) {
        if !adaptive_enabled() || (!self.is_crowd_hooked() && !self.is_traffic_hooked()) {
            return;
        }
        let now = Instant::now();
        let Ok(mut h) = self.hydrator.try_lock() else {
            return;
        };
        let Some(prev) = h.last_frame.replace(now) else {
            return;
        };
        let dt_ms = prev.elapsed().as_secs_f32() * 1000.0;
        if !(MIN_VALID_FRAME_MS..=MAX_VALID_FRAME_MS).contains(&dt_ms) {
            return;
        }
        h.accum_ms += dt_ms;
        h.accum_frames += 1;
        h.accum_s += dt_ms * 0.001;
        if h.accum_s < EVAL_INTERVAL_S || h.accum_frames == 0 {
            return;
        }
        let avg_ms = h.accum_ms / h.accum_frames as f32;
        let window_s = h.accum_s;
        h.accum_ms = 0.0;
        h.accum_frames = 0;
        h.accum_s = 0.0;

        let target_ms = self.target_frame_ms();
        let vram_tier = larp_gpu::cardmem::vram_pressure_tier();
        let prev_p = h.pressure;
        let next_p = h.step(avg_ms, window_s, target_ms, vram_tier);
        let active_now = next_p >= 0.15;
        if active_now && !h.active_logged {
            h.active_logged = true;
            let sc = scales_for_pressure(next_p);
            tracing::info!(
                avg_ms = format_args!("{avg_ms:.1}"),
                target_ms = format_args!("{target_ms:.1}"),
                vram_tier,
                parked_pct = (sc.traffic_parked * 100.0).round() as u32,
                traffic_pct = (sc.traffic * 100.0).round() as u32,
                "adaptive fps hydration: shedding parked/scenario density to protect 60+ FPS"
            );
        } else if !active_now && h.active_logged && next_p <= 0.01 {
            h.active_logged = false;
            tracing::info!(
                avg_ms = format_args!("{avg_ms:.1}"),
                "adaptive fps hydration: headroom restored, full user density active (100%)"
            );
        }
        drop(h);

        if (next_p - prev_p).abs() >= 0.005 || (next_p == 0.0 && prev_p > 0.0) {
            self.adapt_pressure_bits
                .store(next_p.to_bits(), Ordering::Release);
            self.sync_targets();
        }
    }

    fn set_crowd(&self, scale: Option<f32>) {
        let s = clamp_scale(scale);
        let cap = s.min(1.0).to_bits();
        let dens = s.to_bits();
        self.crowd_cap_scale_bits.store(cap, Ordering::Release);
        self.crowd_scale_bits.store(dens, Ordering::Release);
        self.sync_targets();
    }

    fn crowd(&self) -> f32 {
        f32::from_bits(self.crowd_scale_bits.load(Ordering::Acquire))
    }

    fn crowd_cap(&self) -> f32 {
        f32::from_bits(self.crowd_cap_scale_bits.load(Ordering::Acquire))
    }

    fn is_crowd_hooked(&self) -> bool {
        self.crowd_hooked.load(Ordering::Acquire)
    }

    fn set_traffic(&self, scale: Option<f32>) {
        let dens = clamp_scale(scale).to_bits();
        self.traffic_scale_bits.store(dens, Ordering::Release);
        self.sync_targets();
    }

    fn traffic(&self) -> f32 {
        f32::from_bits(self.traffic_scale_bits.load(Ordering::Acquire))
    }

    fn is_traffic_hooked(&self) -> bool {
        self.traffic_hooked.load(Ordering::Acquire)
    }

    fn crowd_status(&self) -> String {
        if self.is_crowd_hooked() {
            String::new()
        } else {
            "Crowd density hooks are unavailable for this build.".to_owned()
        }
    }

    fn traffic_status(&self) -> String {
        if self.is_traffic_hooked() {
            String::new()
        } else {
            "Traffic density hooks are unavailable for this build.".to_owned()
        }
    }
}

/// Registers local hook atomics in the binary crate so naked detours can
/// load per-channel scale factors with a single local RIP-relative `vmulss`.
pub fn set_hook_targets(
    crowd_cap: &'static AtomicU32,
    crowd: &'static AtomicU32,
    crowd_scenario: &'static AtomicU32,
    traffic: &'static AtomicU32,
    traffic_parked: &'static AtomicU32,
) {
    STATE.set_hook_targets(crowd_cap, crowd, crowd_scenario, traffic, traffic_parked);
}

/// Marks whether crowd (`ped_desired_scale`, `ped_density`, `ped_scenario_density`)
/// and traffic (`vehicle_density`, `vehicle_parked_density`) hook groups were all
/// placed cleanly for this executable build. Incomplete groups stay locked at `1.0`.
pub fn mark_hooked(crowd: bool, traffic: bool) {
    STATE.mark_hooked(crowd, traffic);
}

/// Updates whether Frame Generation is active so the adaptive hydration budget
/// targets >=32 base FPS (64+ shown FPS) under 2x FG or native cap otherwise.
pub fn set_fg_active(active: bool) {
    STATE.fg_active.store(active, Ordering::Release);
}

/// Updates the active frame-rate cap for native (non-FG) adaptive hydration.
pub fn set_target_fps(cap: Option<u32>) {
    STATE
        .target_fps_cap
        .store(cap.unwrap_or(60), Ordering::Release);
}

/// Called once per frame on the title's main loop (`settings::asking`) to
/// evaluate adaptive 3-tier population hydration at 4 Hz (0 overhead when calm).
pub fn tick_frame() {
    STATE.tick_frame();
}

/// Sets the live ambient pedestrian & scenario crowd density multiplier (`0.0..=1.5`, `None` -> `1.0`).
pub fn set_crowd(scale: Option<f32>) {
    STATE.set_crowd(scale);
}

pub fn crowd() -> f32 {
    STATE.crowd()
}

pub fn crowd_cap() -> f32 {
    STATE.crowd_cap()
}

/// Sets the live road & parked traffic density multiplier (`0.0..=1.5`, `None` -> `1.0`).
pub fn set_traffic(scale: Option<f32>) {
    STATE.set_traffic(scale);
}

pub fn traffic() -> f32 {
    STATE.traffic()
}

pub fn crowd_status() -> String {
    STATE.crowd_status()
}

pub fn traffic_status() -> String {
    STATE.traffic_status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowd_and_traffic_scales_clamp_safely() {
        set_crowd(None);
        assert_eq!(crowd(), 1.0);
        assert_eq!(crowd_cap(), 1.0);
        set_crowd(Some(-0.5));
        assert_eq!(crowd(), 0.0);
        assert_eq!(crowd_cap(), 0.0);
        set_crowd(Some(2.5));
        assert_eq!(crowd(), 1.5);
        assert_eq!(crowd_cap(), 1.0);
        set_crowd(Some(f32::NAN));
        assert_eq!(crowd(), 1.0);

        set_traffic(None);
        assert_eq!(traffic(), 1.0);
        set_traffic(Some(-1.0));
        assert_eq!(traffic(), 0.0);
        set_traffic(Some(3.0));
        assert_eq!(traffic(), 1.5);
        set_traffic(Some(f32::INFINITY));
        assert_eq!(traffic(), 1.0);

        set_crowd(None);
        set_traffic(None);
    }

    #[test]
    fn partial_hook_readiness_locks_failed_group_scales() {
        static TEST_CROWD_CAP: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
        static TEST_CROWD: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
        static TEST_CROWD_SCENARIO: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
        static TEST_TRAFFIC: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
        static TEST_TRAFFIC_PARKED: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());

        let state = PopulationState::new();
        let bits = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Acquire));

        state.set_crowd(Some(0.4));
        state.set_traffic(Some(0.6));
        state.set_hook_targets(
            &TEST_CROWD_CAP,
            &TEST_CROWD,
            &TEST_CROWD_SCENARIO,
            &TEST_TRAFFIC,
            &TEST_TRAFFIC_PARKED,
        );
        assert_eq!(bits(&TEST_CROWD_CAP), 1.0);
        assert_eq!(bits(&TEST_CROWD), 1.0);
        assert_eq!(bits(&TEST_TRAFFIC), 1.0);

        state.mark_hooked(false, true);
        assert_eq!(bits(&TEST_CROWD_CAP), 1.0);
        assert!((bits(&TEST_TRAFFIC) - 0.6).abs() < 1e-6);
        assert!((bits(&TEST_TRAFFIC_PARKED) - 0.6).abs() < 1e-6);

        state.mark_hooked(true, true);
        assert!((bits(&TEST_CROWD_CAP) - 0.4).abs() < 1e-6);
        assert!((bits(&TEST_CROWD) - 0.4).abs() < 1e-6);
        assert!((bits(&TEST_CROWD_SCENARIO) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn adaptive_hydrator_sheds_parked_and_scenario_first_then_recovers_cleanly() {
        let mut h = Hydrator::new();
        let target_ms = 31.25; // 2x FG -> 64+ shown FPS

        // Calm headroom -> zero pressure, 100% density everywhere.
        for _ in 0..8 {
            assert_eq!(h.step(24.0, 0.25, target_ms, 0), 0.0);
        }
        let calm = scales_for_pressure(h.pressure);
        assert_eq!(calm.traffic_parked, 1.0);
        assert_eq!(calm.traffic, 1.0);

        // Light-to-moderate spike -> Tier 1 (parked/scenario) drops first while core traffic stays 100%.
        let p_light = h.step(42.0, 0.25, target_ms, 0);
        assert!(p_light > 0.05 && p_light < 0.35, "p_light={p_light}");
        let sc_light = scales_for_pressure(p_light);
        assert!(sc_light.traffic_parked < 0.90, "parked must shed first: {:?}", sc_light);
        assert_eq!(sc_light.traffic, 1.0, "core traffic must stay 100% under light load");
        assert_eq!(sc_light.crowd, 1.0, "core crowd must stay 100% under light load");

        // Sustained heavy load -> reaches protected floors (never empties city).
        for _ in 0..16 {
            h.step(46.0, 0.25, target_ms, 2);
        }
        let sc_heavy = scales_for_pressure(h.pressure);
        assert!((sc_heavy.traffic_parked - TIER1_PARKED_FLOOR).abs() < 0.02);
        assert!((sc_heavy.traffic - TIER2_TRAFFIC_FLOOR).abs() < 0.02);
        assert!((sc_heavy.crowd - TIER2_CROWD_FLOOR).abs() < 0.02);

        // Recovery: holds during HOLD_SEC, then smoothly returns to 0.0 (100% density).
        let before_hold = h.pressure;
        for _ in 0..8 {
            h.step(22.0, 0.25, target_ms, 0);
        }
        assert!(h.pressure >= before_hold - 0.01, "must hold to prevent yo-yo");
        for _ in 0..40 {
            h.step(22.0, 0.25, target_ms, 0);
        }
        assert_eq!(h.pressure, 0.0, "must fully recover to 100% density");

        // VRAM Drain proactively engages Tier 1 shedding even before frame time collapses.
        let p_drain = h.step(26.0, 0.25, target_ms, 3);
        assert!(p_drain >= DRAIN_MIN_PRESSURE);
    }
}
