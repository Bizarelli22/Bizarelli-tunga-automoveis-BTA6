//! Deterministic screen-space hit-test geometry for interactive `F10` panels,
//! clickable tab pills, hover rows, draggable sliders, and Side-Dock layout.

/// Axis-aligned rectangle in backbuffer / client pixel coordinates (`[x0, x1) x [y0, y1)`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HitRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl HitRect {
    #[inline]
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self { x0, y0, x1, y1 }
    }

    #[inline]
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }

    #[inline]
    pub const fn width(&self) -> i32 {
        self.x1 - self.x0
    }
}

/// Interactive element hit by the mouse pointer inside the `F10` overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    /// Clickable top tab pill (`0..page_count`).
    Tab(usize),
    /// Clickable / hoverable list row (`0..visible_rows`).
    Row(usize),
    /// Draggable horizontal slider track belonging to a visible row.
    Slider {
        row: usize,
        track_x0: i32,
        track_x1: i32,
    },
    /// Toggle `Center` vs `Side-Dock` placement so 70% of the 3D scene stays open.
    DockToggle,
    /// Close `F10` button (`[X]`).
    CloseButton,
}

/// Horizontal placement of the `F10` panel on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DockMode {
    /// Centered over the game frame (classic full overview).
    #[default]
    Center,
    /// Docked to the right side so character hair, shadows, and reflections stay visible live.
    Right,
    /// Docked to the left side.
    Left,
}

impl DockMode {
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Center => Self::Right,
            Self::Right => Self::Left,
            Self::Left => Self::Center,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Center => "Centro",
            Self::Right => "Direita",
            Self::Left => "Esquerda",
        }
    }

    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Right,
            2 => Self::Left,
            _ => Self::Center,
        }
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Center => 0,
            Self::Right => 1,
            Self::Left => 2,
        }
    }
}

/// Computes the top-left `(x, y)` offset of the `F10` panel for a given
/// backbuffer size `(out_w, out_h)`, panel pixel size `(panel_w, panel_h)`, and
/// [`DockMode`].
#[inline]
pub const fn panel_origin(
    out_w: u32,
    out_h: u32,
    panel_w: u32,
    panel_h: u32,
    dock: DockMode,
    inset: u32,
) -> [u32; 2] {
    let y = out_h.saturating_sub(panel_h) / 2;
    let x = match dock {
        DockMode::Center => out_w.saturating_sub(panel_w) / 2,
        DockMode::Left => {
            let avail = out_w.saturating_sub(panel_w);
            if inset < avail { inset } else { avail }
        }
        DockMode::Right => out_w.saturating_sub(panel_w.saturating_add(inset)),
    };
    [x, y]
}

/// Complete hit-test snapshot published by the overlay renderer whenever the
/// `F10` panel rasterizes, queried by the input loop on every mouse event.
#[derive(Clone, Debug, Default)]
pub struct MenuHitMap {
    /// Backbuffer pixel size the rects were computed against.
    pub output_w: u32,
    pub output_h: u32,
    /// Outer bounding box of the `F10` panel.
    pub panel_rect: HitRect,
    /// Interactive targets ordered from highest priority (sliders, buttons, tabs) to rows.
    pub targets: Vec<(HitRect, HitTarget)>,
}

impl MenuHitMap {
    /// Maps normalized client coordinates `norm in [0, 1]^2` into backbuffer
    /// pixel coordinates and returns the highest-priority hit target.
    pub fn hit_test_norm(&self, nx: f32, ny: f32) -> Option<(i32, i32, HitTarget)> {
        if self.output_w == 0 || self.output_h == 0 {
            return None;
        }
        let px = (nx.clamp(0.0, 1.0) * self.output_w as f32).round() as i32;
        let py = (ny.clamp(0.0, 1.0) * self.output_h as f32).round() as i32;
        for &(rect, target) in &self.targets {
            if rect.contains(px, py) {
                return Some((px, py, target));
            }
        }
        None
    }

    /// Maps normalized `nx` to a backbuffer X coordinate.
    #[inline]
    pub fn norm_to_px_x(&self, nx: f32) -> i32 {
        (nx.clamp(0.0, 1.0) * self.output_w as f32).round() as i32
    }
}

/// Converts a horizontal pointer position `px` along `[track_x0, track_x1]`
/// into a normalized slider fraction `in [0.0, 1.0]`.
#[inline]
pub fn slider_fraction(px: i32, track_x0: i32, track_x1: i32) -> f32 {
    let span = (track_x1 - track_x0).max(1) as f32;
    ((px - track_x0) as f32 / span).clamp(0.0, 1.0)
}

/// Maps a slider fraction `t in [0, 1]` onto `[min, max]` snapped to `step`.
#[inline]
pub fn slider_snap(t: f32, min: f32, max: f32, step: f32) -> f32 {
    let raw = min + (max - min) * t.clamp(0.0, 1.0);
    if step <= 0.0 {
        return raw.clamp(min, max);
    }
    let snapped = ((raw - min) / step).round() * step + min;
    snapped.clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_fraction_and_snap_clamp_cleanly() {
        assert_eq!(slider_fraction(100, 100, 300), 0.0);
        assert_eq!(slider_fraction(200, 100, 300), 0.5);
        assert_eq!(slider_fraction(500, 100, 300), 1.0);
        assert!((slider_snap(0.5, 0.0, 1.0, 0.05) - 0.50).abs() < 1e-6);
        assert!((slider_snap(0.24, 0.0, 1.0, 0.05) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn hit_test_prioritizes_slider_over_parent_row() {
        let map = MenuHitMap {
            output_w: 1920,
            output_h: 1080,
            panel_rect: HitRect::new(400, 100, 1520, 980),
            targets: vec![
                (HitRect::new(900, 300, 1300, 330), HitTarget::Slider { row: 2, track_x0: 900, track_x1: 1300 }),
                (HitRect::new(420, 300, 1500, 330), HitTarget::Row(2)),
            ],
        };
        let (_, _, hit) = map.hit_test_norm(1100.0 / 1920.0, 315.0 / 1080.0).unwrap();
        assert_eq!(hit, HitTarget::Slider { row: 2, track_x0: 900, track_x1: 1300 });
        let (_, _, row_hit) = map.hit_test_norm(500.0 / 1920.0, 315.0 / 1080.0).unwrap();
        assert_eq!(row_hit, HitTarget::Row(2));
    }

    #[test]
    fn dock_origins_position_panel_at_center_left_and_right() {
        assert_eq!(panel_origin(1920, 1080, 900, 600, DockMode::Center, 24), [510, 240]);
        assert_eq!(panel_origin(1920, 1080, 900, 600, DockMode::Left, 24), [24, 240]);
        assert_eq!(panel_origin(1920, 1080, 900, 600, DockMode::Right, 24), [996, 240]);
    }
}
