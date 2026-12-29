//! Post-Frame-Generation display pacing, static Pause/Menu 60 FPS cap under
//! `unlimited` mode, and XeLL Frame Generation safety ceiling helpers.

use std::time::Duration;

/// Nominal 60 Hz frame interval (`16.667 ms`).
pub const SIXTIETH: Duration = Duration::from_micros(16_667);

/// Default minimum draw calls per frame distinguishing live 3D gameplay from
/// frozen Pause/Map/Title menus.
pub const MENU_LOW_DRAWS: u64 = 350;

/// Consecutive low-draw frames required before activating the static menu cap.
pub const MENU_STREAK_MIN: u64 = 8;

/// Default XeLL post-FG safety ceiling (`120 FPS`) when `frame_rate` is capped
/// and native frames run unthrottled (`LARP_FG_DISPLAY_CAP=0`).
pub const DEFAULT_FG_MAX_FPS: u32 = 120;

/// Cooldown frames after a transient Frame Generation error before re-arming.
pub const FG_ERROR_COOLDOWN_FRAMES: u64 = 30;

/// Computes the effective native pacing interval when strict post-FG display
/// capping (`LARP_FG_DISPLAY_CAP=1`) is enabled.
///
/// Returns `(effective_interval, applied_multiplier)`.
#[inline]
pub fn effective_clock_interval(base: Duration, fg_mult: u32, cap_enabled: bool) -> (Duration, u32) {
    if cap_enabled && fg_mult > 1 {
        (base.saturating_mul(fg_mult), fg_mult)
    } else {
        (base, 1)
    }
}

/// Parses `LARP_MENU_CAP` into an optional frame interval (`Some(16.667 ms)` by
/// default; `None` when disabled via `0`/`off`/`false`/`no`; clamped `30..=144`
/// FPS when given an explicit integer).
#[inline]
pub fn parse_menu_cap_env(raw: Option<&str>) -> Option<Duration> {
    match raw.map(str::trim) {
        Some("0" | "off" | "false" | "no" | "OFF" | "FALSE" | "NO") => None,
        Some(v) if !v.is_empty() => v
            .parse::<u32>()
            .ok()
            .filter(|&n| n > 0)
            .map(|n| Duration::from_micros(1_000_000 / u64::from(n.clamp(30, 144)))),
        _ => Some(SIXTIETH),
    }
}

/// Pure state step classifying static Pause/Menu screens (`draws < 350` for
/// `>= 8` consecutive frames) vs. live 3D gameplay (instant release on the very
/// first frame with `draws >= 350`).
#[inline]
pub fn update_menu_state(prev_drawn: u64, drawn_now: u64, streak: &mut u64) -> bool {
    let frame_draws = drawn_now.saturating_sub(prev_drawn);
    if frame_draws < MENU_LOW_DRAWS {
        *streak = streak.saturating_add(1);
        *streak >= MENU_STREAK_MIN
    } else {
        *streak = 0;
        false
    }
}

/// Parses opt-in `LARP_BG_CAP` (unfocused Alt+Tab background FPS cap):
/// `None` by default (so automated background QA never throttles), or clamped
/// `10..=60` FPS when explicitly requested (e.g. `LARP_BG_CAP=20` or `30`).
#[inline]
pub fn parse_bg_cap_env(raw: Option<&str>) -> Option<Duration> {
    match raw.map(str::trim) {
        None | Some("" | "0" | "off" | "false" | "no" | "OFF" | "FALSE" | "NO") => None,
        Some(v) => v
            .parse::<u32>()
            .ok()
            .filter(|&n| n > 0)
            .map(|n| Duration::from_micros(1_000_000 / u64::from(n.clamp(10, 60)))),
    }
}

/// Converts an optional post-FG FPS ceiling into XeLL microseconds (`0` = unlocked).
#[inline]
pub const fn fg_ceiling_us(max_fps: Option<u32>) -> u32 {
    match max_fps {
        Some(fps) if fps > 0 => 1_000_000 / fps,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_fg_display_cap_scales_only_when_enabled_and_active() {
        let base = Duration::from_micros(16_667);
        assert_eq!(effective_clock_interval(base, 2, true), (base * 2, 2));
        assert_eq!(effective_clock_interval(base, 2, false), (base, 1));
        assert_eq!(effective_clock_interval(base, 1, true), (base, 1));
    }

    #[test]
    fn menu_cap_enters_after_streak_and_releases_on_first_3d_frame() {
        let mut streak = 0u64;
        let mut drawn = 10_000u64;
        for _ in 0..(MENU_STREAK_MIN - 1) {
            let next = drawn + 12;
            assert!(!update_menu_state(drawn, next, &mut streak));
            drawn = next;
        }
        let next = drawn + 12;
        assert!(update_menu_state(drawn, next, &mut streak));
        drawn = next;
        // First real 3D frame releases immediately.
        assert!(!update_menu_state(drawn, drawn + 6_500, &mut streak));
        assert_eq!(streak, 0);
    }

    #[test]
    fn parse_menu_cap_env_defaults_clamps_and_disables() {
        assert_eq!(parse_menu_cap_env(None), Some(SIXTIETH));
        assert_eq!(parse_menu_cap_env(Some("0")), None);
        assert_eq!(parse_menu_cap_env(Some("off")), None);
        assert_eq!(parse_menu_cap_env(Some("120")), Some(Duration::from_micros(8_333)));
        assert_eq!(parse_menu_cap_env(Some("10")), Some(Duration::from_micros(33_333)));
        assert_eq!(parse_menu_cap_env(Some("500")), Some(Duration::from_micros(6_944)));
    }

    #[test]
    fn parse_bg_cap_env_is_opt_in_and_clamped() {
        assert_eq!(parse_bg_cap_env(None), None);
        assert_eq!(parse_bg_cap_env(Some("0")), None);
        assert_eq!(parse_bg_cap_env(Some("off")), None);
        assert_eq!(parse_bg_cap_env(Some("20")), Some(Duration::from_micros(50_000)));
        assert_eq!(parse_bg_cap_env(Some("30")), Some(Duration::from_micros(33_333)));
        assert_eq!(parse_bg_cap_env(Some("5")), Some(Duration::from_micros(100_000)));
        assert_eq!(parse_bg_cap_env(Some("240")), Some(Duration::from_micros(16_666)));
    }
}
