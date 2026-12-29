//! Native 3-tier 5-channel Adaptive FPS Hydration asymmetric PI hysteresis
//! controller coupled to [`crate::vram::VramState`].
//!
//! Sheds scene density in visual-priority order when frame times exceed target
//! or WDDM enters `Drain`:
//! - Tier 1 (pressure `0.00..0.60`): parked curbside vehicles (`-> 25%`) and idle
//!   scenario bystanders (`-> 25%`), keeping active road traffic untouched.
//! - Tier 2 (pressure `0.35..1.00`): active road traffic (`-> 55%`) and main
//!   sidewalk crowds (`-> 60%`).
//! - Tier 3 (protected floor + smooth recovery after `2.5 s` hold): never empties
//!   streets and ramps smoothly back to `100%` once headroom returns.

pub const MIN_VALID_FRAME_MS: f32 = 2.0;
pub const MAX_VALID_FRAME_MS: f32 = 180.0;
pub const EVAL_INTERVAL_S: f32 = 0.25;
pub const ATTACK_RATE: f32 = 1.25;
pub const RECOVERY_RATE: f32 = 0.16;
pub const HOLD_SEC: f32 = 2.5;
pub const TIER1_PARKED_FLOOR: f32 = 0.25;
pub const TIER1_SCENARIO_FLOOR: f32 = 0.25;
pub const TIER2_TRAFFIC_FLOOR: f32 = 0.55;
pub const TIER2_CROWD_FLOOR: f32 = 0.60;
pub const DRAIN_MIN_PRESSURE: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdaptiveScales {
    pub crowd_cap: f32,
    pub crowd: f32,
    pub crowd_scenario: f32,
    pub traffic: f32,
    pub traffic_parked: f32,
}

impl Default for AdaptiveScales {
    #[inline]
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

#[inline]
fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Computes per-tier multipliers (`0.0..=1.0`) from normalized `pressure in [0, 1]`.
#[inline]
pub fn scales_for_pressure(pressure: f32) -> AdaptiveScales {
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

/// Pure asymmetric PI hysteresis filter tracking normalized pressure `in [0, 1]`.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdaptiveFilter {
    pub ema_ms: f32,
    pub pressure: f32,
    pub hold_left_s: f32,
}

impl AdaptiveFilter {
    #[inline]
    pub const fn new() -> Self {
        Self {
            ema_ms: 0.0,
            pressure: 0.0,
            hold_left_s: 0.0,
        }
    }

    /// Advances the filter by `window_s` seconds given measured mean frame time
    /// `avg_ms`, `target_ms`, and VRAM pressure tier (`3 == Drain`).
    #[inline]
    pub fn step(&mut self, avg_ms: f32, window_s: f32, target_ms: f32, vram_tier: u8) -> f32 {
        self.ema_ms = if self.ema_ms <= 0.0 {
            avg_ms
        } else if avg_ms > self.ema_ms {
            self.ema_ms * 0.45 + avg_ms * 0.55
        } else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier1_sheds_before_tier2_and_floors_are_protected() {
        let idle = scales_for_pressure(0.0);
        assert_eq!(idle, AdaptiveScales::default());

        let light = scales_for_pressure(0.30);
        assert!(light.traffic_parked < 0.85);
        assert_eq!(light.traffic, 1.0);
        assert_eq!(light.crowd, 1.0);

        let full = scales_for_pressure(1.0);
        assert!((full.traffic_parked - TIER1_PARKED_FLOOR).abs() < 1e-5);
        assert!((full.traffic - TIER2_TRAFFIC_FLOOR).abs() < 1e-5);
        assert!((full.crowd - TIER2_CROWD_FLOOR).abs() < 1e-5);
    }

    #[test]
    fn asymmetric_attack_drain_coupling_and_smooth_recovery() {
        let mut f = AdaptiveFilter::new();
        // Heavy frame spike builds pressure quickly.
        for _ in 0..4 {
            f.step(40.0, 0.25, 31.25, 1);
        }
        assert!(f.pressure > 0.35);
        // Drain locks floor at >= DRAIN_MIN_PRESSURE even when frames recover.
        f.step(20.0, 0.25, 31.25, 3);
        assert!(f.pressure >= DRAIN_MIN_PRESSURE);
        // After Drain clears and hold expires, pressure decays smoothly back to 0.
        for _ in 0..40 {
            f.step(20.0, 0.25, 31.25, 0);
        }
        assert_eq!(f.pressure, 0.0);
    }
}
