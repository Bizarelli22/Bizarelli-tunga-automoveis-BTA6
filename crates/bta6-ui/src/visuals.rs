//! Live zero-restart visual grading, reactive-masked sharpening, stipple
//! damping, and FSR 3.1.x temporal smoothing parameters (`F10 -> Visual & Sombras`).
//!
//! Every parameter here updates atomically and takes effect on the **very next
//! rendered frame** with zero restart, zero extra D3D12 passes (fused into the
//! single `sharpen.rs` compute pass), and automatic `visual_tuning.ini`
//! persistence.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Snapshot of all live visual & temporal sliders consumed by `sharpen.rs` and `fsr.rs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisualTuning {
    /// Reactive-masked sharpening falloff (`0.0 = unmasked`, `2.85 = BTA6 default`, `4.0 = max hair/water shield`).
    pub mask_falloff: f32,
    /// Single-pixel checkerboard/stipple damper inside RCAS (`0.0 = off`, `0.88 = BTA6 default`, `1.0 = max`).
    pub stipple_damp: f32,
    /// Live FSR 3.1.x `KEY_REACTIVENESS_SCALE` (`0.05..=1.00`, default `0.20`).
    pub fsr_reactive_scale: f32,
    /// Live FSR 3.1.x `KEY_SHADING_CHANGE_SCALE` (`0.20..=1.50`, default `0.45`).
    pub fsr_shading_scale: f32,
    /// Subtle post-upscale exposure trim in EV (`-1.00..=+1.00`, default `0.00`).
    pub exposure_ev: f32,
    /// Subtle contrast multiplier (`0.75..=1.25`, default `1.00`).
    pub contrast: f32,
    /// Subtle color saturation multiplier (`0.70..=1.35`, default `1.00`).
    pub saturation: f32,
    /// Shadow lift / dark-tone gamma nudge (`-0.12..=+0.12`, default `0.00`).
    pub shadow_lift: f32,
    /// Hold/toggle bypass to compare tuned look vs stock output instantly.
    pub bypass_compare: bool,
}

impl Default for VisualTuning {
    #[inline]
    fn default() -> Self {
        Self {
            mask_falloff: 2.85,
            stipple_damp: 0.88,
            fsr_reactive_scale: 0.20,
            fsr_shading_scale: 0.45,
            exposure_ev: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            shadow_lift: 0.0,
            bypass_compare: false,
        }
    }
}

impl VisualTuning {
    /// True when any color/exposure/contrast/saturation/shadow-lift slider is
    /// non-neutral (so the fused `sharpen.rs` compute pass runs even if
    /// `upscaler_sharpening == 0.0`).
    #[inline]
    pub fn has_live_grade(&self) -> bool {
        !self.bypass_compare
            && (self.exposure_ev.abs() > 1e-4
                || (self.contrast - 1.0).abs() > 1e-4
                || (self.saturation - 1.0).abs() > 1e-4
                || self.shadow_lift.abs() > 1e-4)
    }
}

static MASK_FALLOFF: AtomicU32 = AtomicU32::new(2.85_f32.to_bits());
static STIPPLE_DAMP: AtomicU32 = AtomicU32::new(0.88_f32.to_bits());
static FSR_REACTIVE: AtomicU32 = AtomicU32::new(0.20_f32.to_bits());
static FSR_SHADING: AtomicU32 = AtomicU32::new(0.45_f32.to_bits());
static EXPOSURE_EV: AtomicU32 = AtomicU32::new(0.0_f32.to_bits());
static CONTRAST: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static SATURATION: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static SHADOW_LIFT: AtomicU32 = AtomicU32::new(0.0_f32.to_bits());
static BYPASS_COMPARE: AtomicBool = AtomicBool::new(false);
/// Monotonic generation bumped whenever `fsr_reactive_scale` or `fsr_shading_scale` changes
/// so `fsr.rs` pushes the new KeyValues live via `ffxConfigure` on the very next frame!
static FSR_GEN: AtomicU64 = AtomicU64::new(0);

#[inline]
fn load_f32(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

#[inline]
fn store_clamped(a: &AtomicU32, v: f32, min: f32, max: f32) -> f32 {
    let c = if v.is_finite() { v.clamp(min, max) } else { min };
    a.store(c.to_bits(), Ordering::Relaxed);
    c
}

#[inline]
pub fn current() -> VisualTuning {
    VisualTuning {
        mask_falloff: load_f32(&MASK_FALLOFF),
        stipple_damp: load_f32(&STIPPLE_DAMP),
        fsr_reactive_scale: load_f32(&FSR_REACTIVE),
        fsr_shading_scale: load_f32(&FSR_SHADING),
        exposure_ev: load_f32(&EXPOSURE_EV),
        contrast: load_f32(&CONTRAST),
        saturation: load_f32(&SATURATION),
        shadow_lift: load_f32(&SHADOW_LIFT),
        bypass_compare: BYPASS_COMPARE.load(Ordering::Relaxed),
    }
}

#[inline]
pub fn fsr_tuning_generation() -> u64 {
    FSR_GEN.load(Ordering::Acquire)
}

#[inline]
pub fn set_mask_falloff(v: f32) -> f32 {
    store_clamped(&MASK_FALLOFF, v, 0.0, 4.0)
}

#[inline]
pub fn set_stipple_damp(v: f32) -> f32 {
    store_clamped(&STIPPLE_DAMP, v, 0.0, 1.0)
}

#[inline]
pub fn set_fsr_reactive_scale(v: f32) -> f32 {
    let c = store_clamped(&FSR_REACTIVE, v, 0.05, 1.0);
    FSR_GEN.fetch_add(1, Ordering::Release);
    c
}

#[inline]
pub fn set_fsr_shading_scale(v: f32) -> f32 {
    let c = store_clamped(&FSR_SHADING, v, 0.20, 1.50);
    FSR_GEN.fetch_add(1, Ordering::Release);
    c
}

#[inline]
pub fn set_exposure_ev(v: f32) -> f32 {
    store_clamped(&EXPOSURE_EV, v, -1.0, 1.0)
}

#[inline]
pub fn set_contrast(v: f32) -> f32 {
    store_clamped(&CONTRAST, v, 0.75, 1.25)
}

#[inline]
pub fn set_saturation(v: f32) -> f32 {
    store_clamped(&SATURATION, v, 0.70, 1.35)
}

#[inline]
pub fn set_shadow_lift(v: f32) -> f32 {
    store_clamped(&SHADOW_LIFT, v, -0.12, 0.12)
}

#[inline]
pub fn set_bypass_compare(on: bool) {
    BYPASS_COMPARE.store(on, Ordering::Relaxed);
}

/// Restores all live visual & temporal sliders to verified BTA6 defaults.
pub fn reset_defaults() {
    let d = VisualTuning::default();
    set_mask_falloff(d.mask_falloff);
    set_stipple_damp(d.stipple_damp);
    set_fsr_reactive_scale(d.fsr_reactive_scale);
    set_fsr_shading_scale(d.fsr_shading_scale);
    set_exposure_ev(d.exposure_ev);
    set_contrast(d.contrast);
    set_saturation(d.saturation);
    set_shadow_lift(d.shadow_lift);
    set_bypass_compare(false);
}

/// Loads persisted visual slider values from `path` (if present).
pub fn load_ini(path: &Path) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(['#', ';', '[']) {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let Ok(val) = v.trim().parse::<f32>() else { continue };
        match k.trim() {
            "mask_falloff" => { set_mask_falloff(val); }
            "stipple_damp" => { set_stipple_damp(val); }
            "fsr_reactive_scale" => { set_fsr_reactive_scale(val); }
            "fsr_shading_scale" => { set_fsr_shading_scale(val); }
            "exposure_ev" => { set_exposure_ev(val); }
            "contrast" => { set_contrast(val); }
            "saturation" => { set_saturation(val); }
            "shadow_lift" => { set_shadow_lift(val); }
            _ => {}
        }
    }
}

/// Saves current live visual slider values atomically to `path`.
pub fn save_ini(path: &Path) -> std::io::Result<()> {
    let v = current();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let body = format!(
        "# BTA6 Live Visual & Shadow Tuning (auto-saved by F10 -> Visual & Sombras)\r\n\
         [visual]\r\n\
         mask_falloff = {:.2}\r\n\
         stipple_damp = {:.2}\r\n\
         fsr_reactive_scale = {:.2}\r\n\
         fsr_shading_scale = {:.2}\r\n\
         exposure_ev = {:.2}\r\n\
         contrast = {:.2}\r\n\
         saturation = {:.2}\r\n\
         shadow_lift = {:.2}\r\n",
        v.mask_falloff,
        v.stipple_damp,
        v.fsr_reactive_scale,
        v.fsr_shading_scale,
        v.exposure_ev,
        v.contrast,
        v.saturation,
        v.shadow_lift,
    );
    fs::write(path, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visual_tuning_clamps_tracks_fsr_generation_and_persists_ini() {
        reset_defaults();
        assert!(!current().has_live_grade());
        let g0 = fsr_tuning_generation();
        assert!((set_fsr_reactive_scale(0.18) - 0.18).abs() < 1e-6);
        assert!(fsr_tuning_generation() > g0);
        assert!((set_exposure_ev(0.25) - 0.25).abs() < 1e-6);
        assert!(current().has_live_grade());
        set_bypass_compare(true);
        assert!(!current().has_live_grade());
        set_bypass_compare(false);

        let dir = std::env::temp_dir();
        let p = dir.join("bta6_ui_visual_tuning_test.ini");
        save_ini(&p).unwrap();
        reset_defaults();
        load_ini(&p);
        let _ = fs::remove_file(&p);
        assert!((current().fsr_reactive_scale - 0.18).abs() < 1e-4);
        assert!((current().exposure_ev - 0.25).abs() < 1e-4);
        reset_defaults();
    }
}
