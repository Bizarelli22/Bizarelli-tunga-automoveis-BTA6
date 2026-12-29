//! Sovereign BTA6 hardware calibration & settings-audit Single Source of Truth
//! (`crates/bta6-calibration`).
//!
//! Shared cleanly between the runtime workspace and Biza's Launcher so hardware
//! auto-calibration matrices, valid `settings.ini` enum steps, and anti-inversion
//! safety rules never drift between the frontend and the D3D12/HLE engine.

pub mod audit;
pub mod hardware;
