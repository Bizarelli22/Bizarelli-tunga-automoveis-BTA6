//! Sovereign BTA6 runtime hydration & pacing governors (`crates/bta6-hydration`).
//!
//! Pure, deterministic, zero-allocation state machines and policies wired into
//! the D3D12/HLE runtime via `#[inline]` thin hooks:
//! - [`vram`]: 4-state Windows WDDM VRAM hysteresis (`Open / OnDemand / Tight / Drain`),
//!   planned `Place::Pc` subtraction (preventing false `Drain` lock-in on ReBAR/SAM),
//!   elastic streaming-heap reserve (`256 -> 128 -> 64 MiB`), and DXGI auto-headroom.
//! - [`pacing`]: Post-FG display cap interval scaling (`LARP_FG_DISPLAY_CAP`),
//!   frozen Pause/Menu 60 FPS cap state machine (`LARP_MENU_CAP`), and XeLL FG
//!   safety ceiling helpers (`LARP_FG_MAX_FPS`).
//! - [`adaptive`]: 3-tier 5-channel Adaptive FPS Hydration asymmetric PI controller
//!   coupled to [`vram::VramState::Drain`].
//! - [`streaming`]: Express DirectStorage streaming worker priority policy
//!   (`LARP_DSTORAGE_EXPRESS_WORKER`) and pressure-aware TLS bounce reclamation
//!   (`LARP_DSTORAGE_ZLIB_RECLAIM`).

pub mod adaptive;
pub mod copy_slab;
pub mod diagnostics;
pub mod owned_slab;
pub mod pacing;
pub mod residency;
pub mod streaming;
pub mod temporal;
pub mod vram;
