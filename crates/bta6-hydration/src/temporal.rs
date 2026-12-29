//! Sovereign BTA6 selective stochastic temporal reconstruction & reactive-masked
//! sharpening policy (`crates/bta6-hydration::temporal`).
//!
//! Solves stochastic stippling on hair, hair-cast shadows, water reflections, and
//! sub-pixel power lines **without** blurring opaque faces, eyes, silhouettes, or
//! distant horizons:
//! - `DEFAULT_FSR31_REACTIVE_SCALE = 0.55`: balanced multiplier on the title's
//!   native per-pixel reactive mask `R(x, y)`. Preserves crisp disocclusion on
//!   moving character/vehicle silhouettes while Reactive-Masked RCAS (`sharpen.rs`)
//!   handles spatial hair/water stipple protection with zero temporal trails.
//! - `DEFAULT_FSR31_SHADING_CHANGE_SCALE = 1.00`: keeps AMD's official global
//!   shading-change disocclusion sensitivity so moving contours never leave
//!   ghosting trails against contrasting backgrounds (previous `0.45` caused
//!   contour ghosting on disoccluded pixels).
//! - `velocity_factor` and `accumulation_per_frame` intentionally stay at AMD's
//!   official defaults (`None` override) so moving faces and camera pans never
//!   experience global temporal blur.

/// Default `KEY_REACTIVENESS_SCALE` for analytical FSR 3.1.x (`0.00 ms` GPU).
pub const DEFAULT_FSR31_REACTIVE_SCALE: f32 = 0.55;

/// Default `KEY_SHADING_CHANGE_SCALE` for analytical FSR 3.1.x (`0.00 ms` GPU).
pub const DEFAULT_FSR31_SHADING_CHANGE_SCALE: f32 = 1.00;

/// Steepness of the quadratic reactive-mask falloff applied inside Masked RCAS/CAS:
/// `R = 0.0` -> `1.0` (100% sharpening on faces/silos/horizon);
/// `R >= 0.35` -> `0.0` (0% sharpening on hair/reflections/alpha borders).
pub const MASKED_SHARPEN_FALLOFF: f32 = 2.85;

/// Single-pixel checkerboard/stipple damping coefficient in RCAS (`0.88` vs stock `0.50`):
/// clean edges (`nz ~ 0`) keep `100%` sharpening; isolated 1px dither dots (`nz ~ 1`)
/// are damped to `12%` even on opaque surfaces where `R = 0`.
pub const RCAS_STIPPLE_DAMP: f32 = 0.88;

/// Computes the effective per-pixel sharpening strength given user `base_strength`
/// and dilated reactive mask value `reactive in [0, 1]`.
#[inline]
pub fn masked_sharpen_strength(base_strength: f32, reactive: f32) -> f32 {
    let s = base_strength.clamp(0.0, 1.0);
    let r = reactive.clamp(0.0, 1.0);
    let damp = (1.0 - r * MASKED_SHARPEN_FALLOFF).clamp(0.0, 1.0);
    s * damp * damp
}

/// Returns whether `LARP_MASKED_SHARPEN` (reactive-masked RCAS/CAS) is enabled
/// for a given optional environment variable string (default `true`).
#[inline]
pub fn parse_masked_sharpen_env(raw: Option<&str>) -> bool {
    !matches!(
        raw.map(str::trim),
        Some("0" | "off" | "false" | "no" | "OFF" | "FALSE" | "NO")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_face_and_horizon_receive_full_sharpening_while_reactive_edges_drop_to_zero() {
        // Opaque face / eyes / silos / horizon (R = 0.0) -> 100% exact base strength.
        assert!((masked_sharpen_strength(0.15, 0.0) - 0.15).abs() < 1e-6);
        // Subtle translucent edge (R = 0.15) -> smoothly attenuated.
        let mid = masked_sharpen_strength(0.15, 0.15);
        assert!(mid > 0.0 && mid < 0.06, "mid={mid}");
        // Stochastic hair / water reflection / alpha border (R >= 0.36) -> 0.0 (zero stipple amplification).
        assert_eq!(masked_sharpen_strength(0.15, 0.36), 0.0);
        assert_eq!(masked_sharpen_strength(1.0, 0.80), 0.0);
    }

    #[test]
    fn fsr31_defaults_stay_within_anti_ghosting_and_anti_smear_guardrails() {
        const {
            assert!(DEFAULT_FSR31_REACTIVE_SCALE >= 0.40 && DEFAULT_FSR31_REACTIVE_SCALE <= 0.85);
            assert!(
                DEFAULT_FSR31_SHADING_CHANGE_SCALE >= 0.85
                    && DEFAULT_FSR31_SHADING_CHANGE_SCALE <= 1.25
            );
        }
        assert!(parse_masked_sharpen_env(None));
        assert!(parse_masked_sharpen_env(Some("1")));
        assert!(!parse_masked_sharpen_env(Some("0")));
        assert!(!parse_masked_sharpen_env(Some("off")));
    }
}
