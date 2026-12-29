//! Sovereign BTA6 Native PC UI Engine (`crates/bta6-ui`).
//!
//! 100% original BTA6 Rust crate powering the in-game `F10` Control Center,
//! `F9` Performance Telemetry HUD, live visual/shadow/lighting sliders, and
//! native mouse accessibility across `F10` and `F4` panels:
//! - [`font`]: Native Windows TrueType anti-aliased glyph rasterizer
//!   (`Segoe UI Semibold` + `Cascadia Mono` / `Consolas`) via GDI
//!   `GetGlyphOutlineW(GGO_GRAY8_BITMAP)` with full PT-BR/Unicode support and
//!   permanent in-RAM caching (`0.00 ms` gameplay cost, zero external crates).
//! - [`layout`]: Deterministic screen-space hit-test map (`MenuHitMap`),
//!   tab pills, interactive rows, draggable slider tracks, and Side-Dock toggle.
//! - [`mouse`]: Lock-free atomic mouse event & drag state bridge for `F10` and
//!   external `F4` panels (`bta6_set_panel_open`).
//! - [`visuals`]: Live zero-restart visual grading, reactive-masked sharpening,
//!   stipple damping, and FSR 3.1.x temporal smoothing parameters with atomic
//!   dirty generation tracking and `.ini` persistence.

//! - [`esc_rig`]: Memory-safe `VirtualQuery` probe, `.rdata` vtable guard, top tab bar
//!   geometry resolver, inline Settings `< >` stepper hit-zones, and lock-free `Esc` hover
//!   action bridge (`0.00 ms` overhead).

pub mod esc_rig;
pub mod font;
pub mod layout;
pub mod mouse;
pub mod visuals;
