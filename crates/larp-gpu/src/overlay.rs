//! Panels of text the layer draws over the frame it presents: the settings
//! menu (`larp_hle::settings`) in the middle, the performance panel
//! ([`perf`]) in the top left corner, and the pipelines' progress
//! (`crate::pipeline`) in the middle of the top, each shown and hidden on
//! its own.
//! Drawn on the host side, at the output size, after the title's frame is
//! copied into the swap chain's buffer.
//!
//! A panel is opaque. It is drawn into pixels on the processor once per
//! change of its content, into an upload buffer of its own, and each
//! present while it shows copies that buffer into the back buffer
//! (`CopyTextureRegion`), on either path a picture reaches the swap chain
//! by (`Host::present`, and frame generation's own presents). With none
//! shown, the present reads one flag and nothing else is done; nothing runs
//! on the recording threads. The performance panel is rasterized and
//! uploaded by its own worker, so a present only records the copy.

mod blend;
mod font;
pub mod perf;

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The colour of a span of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Heading,
    Text,
    Dim,
    /// A value as it stands.
    Value,
    /// A value fixed elsewhere (by the environment).
    Fixed,
    /// "Takes effect at once".
    Now,
    /// "Takes effect at the next start".
    Later,
    /// A colour of its own (the performance panel's memory pools).
    Rgb([u8; 3]),
}

/// Visual draggable slider rendered inline inside an interactive menu row.
#[derive(Debug, Clone, PartialEq)]
pub struct SliderBar {
    /// Normalized knob position `in [0.0, 1.0]`.
    pub fraction: f32,
    /// Left column where the slider track begins.
    pub col: u16,
    /// Width of the slider track in character columns.
    pub cols: u16,
    /// Optional accent RGB override (`None` uses theme emerald neon).
    pub accent: Option<[u8; 3]>,
}

/// What a row is, which sets its height and its background.
#[derive(Debug, Clone, PartialEq)]
pub enum Band {
    Plain,
    /// The panel's title row (with optional right-aligned Dock & Close buttons for F10).
    Title,
    /// Clickable top tab bar (`tabs`: label per tab, `active`: selected tab, `hovered`: mouse-over tab).
    Tabs { tabs: Vec<String>, active: usize, hovered: Option<usize> },
    /// Interactive menu row with mouse hover, selection, row index (for hit-testing), and optional live slider.
    Item { selected: bool, hovered: bool, row_idx: usize, slider: Option<SliderBar> },
    /// The row the cursor is on.
    Selected,
    /// A thin row with a line across.
    Rule,
    /// A bar graph across the row, oldest bar first, the newest against
    /// the right margin: each bar's height (255 the row's) and colour.
    /// Its spans are not drawn.
    Bars(Vec<(u8, Tone)>),
    /// A row of two lines' height whose first span is drawn at twice the
    /// size (each of its characters takes two columns); the other spans
    /// stand on its baseline.
    Head,
    /// A thin bar across the row, `thick` pixels high before scaling, a
    /// pixel below the row's top: a dim track, the parts laid on it from
    /// the left (each's length in 65,535ths of the track, and its colour),
    /// and a light mark across the row's height at `mark` (the same
    /// scale). The row is three pixels higher than the bar. Its spans are
    /// not drawn.
    Meter { parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8 },
}

/// Text at a column of the panel's grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub column: u16,
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub band: Band,
    pub spans: Vec<Span>,
}

/// A panel: rows of spans on a grid `columns` characters wide (what is
/// past the edge is cut).
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub columns: u16,
    pub rows: Vec<Row>,
}

/// A place a panel is drawn at, each with a panel of its own: the middle
/// of the output (the menu's, [`show`]), its top left corner
/// ([`show_in_corner`]) and the middle of its top ([`show_at_top`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Middle = 0,
    Corner = 1,
    Top = 2,
    Toast = 3,
    Bottom = 4,
}

const PLACES: [Place; 5] = [Place::Middle, Place::Corner, Place::Top, Place::Toast, Place::Bottom];

/// A place's panel: whether it shows, and the panel with its number (one
/// more at each show, over all places).
struct Slot {
    shown: AtomicBool,
    panel: Mutex<Option<(u64, Panel)>>,
}

static SLOTS: [Slot; 5] = [const { Slot { shown: AtomicBool::new(false), panel: Mutex::new(None) } }; 5];
/// Expiry timestamp (ms since process start) for `Place::Toast`.
static TOAST_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

fn toast_now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}
/// Whether any panel shows: the one thing the present reads while none does.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Held while a place's flag and [`SHOWN`] change together, so that one
/// place hiding does not clear [`SHOWN`] while the other is being shown.
static CHANGING: Mutex<()> = Mutex::new(());
static NUMBER: AtomicU64 = AtomicU64::new(0);

fn put(place: Place, panel: Panel) {
    let slot = &SLOTS[place as usize];
    let number = NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
    *slot.panel.lock().unwrap_or_else(|e| e.into_inner()) = Some((number, panel));
    mark_shown(place);
}

fn mark_shown(place: Place) {
    let slot = &SLOTS[place as usize];
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    slot.shown.store(true, Ordering::Release);
    SHOWN.store(true, Ordering::Release);
}

fn take_away(place: Place) {
    let _changing = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    SLOTS[place as usize].shown.store(false, Ordering::Release);
    SHOWN.store(SLOTS.iter().any(|s| s.shown.load(Ordering::Acquire)), Ordering::Release);
}

/// Shows `panel` in the middle from the next present on, in place of the
/// one shown there.
pub fn show(panel: Panel) {
    put(Place::Middle, panel);
}

/// Shows no panel in the middle from the next present on.
pub fn hide() {
    take_away(Place::Middle);
}

/// Shows `panel` in the top left corner from the next present on, in place
/// of the one shown there.
pub(crate) fn show_in_corner(panel: Panel) {
    put(Place::Corner, panel);
}

/// Shows no panel in the corner from the next present on.
pub(crate) fn hide_corner() {
    take_away(Place::Corner);
}

/// Shows `panel` in the middle of the top from the next present on, in
/// place of the one shown there.
pub(crate) fn show_at_top(panel: Panel) {
    put(Place::Top, panel);
}

/// Shows no panel at the top from the next present on.
pub(crate) fn hide_top() {
    take_away(Place::Top);
}

static ESC_MOUSE_HINT_SHOWN: AtomicBool = AtomicBool::new(false);

/// Shows or hides a minimal bottom-center `F1` shortcut pill while the native
/// `Esc` Pause/Options menu is open (`Place::Bottom` — completely separated
/// from `Place::Top` shader compilation banners).
pub fn set_esc_mouse_hint(active: bool) {
    let prev = ESC_MOUSE_HINT_SHOWN.swap(active, Ordering::AcqRel);
    if active == prev {
        return;
    }
    if !active {
        take_away(Place::Bottom);
        return;
    }
    let tag = " BTA6 ";
    let body = " Pressione F1 para atalhos ";
    let cols = (tag.chars().count() + body.chars().count() + 2) as u16;
    put(
        Place::Bottom,
        Panel {
            columns: cols,
            rows: vec![Row {
                band: Band::Plain,
                spans: vec![
                    Span { column: 1, text: tag.to_owned(), tone: Tone::Now },
                    Span { column: 1 + tag.chars().count() as u16, text: body.to_owned(), tone: Tone::Text },
                ],
            }],
        },
    );
}

/// Shows a discreet auto-hiding BTA6 toast pill in the top-right corner for `duration_ms`.
pub fn toast(tag: &str, message: &str, duration_ms: u64) {
    let tag_text = format!(" {tag} ");
    let msg_text = format!(" {message} ");
    let cols = (tag_text.chars().count() + msg_text.chars().count() + 2).clamp(24, 68) as u16;
    let panel = Panel {
        columns: cols,
        rows: vec![Row {
            band: Band::Plain,
            spans: vec![
                Span { column: 1, text: tag_text.clone(), tone: Tone::Now },
                Span { column: 1 + tag_text.chars().count() as u16, text: msg_text, tone: Tone::Heading },
            ],
        }],
    };
    TOAST_UNTIL_MS.store(toast_now_ms().saturating_add(duration_ms.max(400)), Ordering::Release);
    put(Place::Toast, panel);
}

/// Whether a panel is to be drawn.
pub(crate) fn shown() -> bool {
    if SLOTS[Place::Toast as usize].shown.load(Ordering::Relaxed)
        && toast_now_ms() >= TOAST_UNTIL_MS.load(Ordering::Acquire)
    {
        take_away(Place::Toast);
    }
    SHOWN.load(Ordering::Acquire)
}

/// A cell of the grid before scaling: the smoothed glyph (10 x 18) and a
/// pixel of space on either side and below it.
const CELL_W: u32 = 12;
const GLYPH_H: u32 = 18;
/// Rows' heights before scaling, and the panel's margin.
const ROW_H: u32 = 26;
const TITLE_H: u32 = 34;
const RULE_H: u32 = 12;
const MARGIN: u32 = 20;

/// How a panel is drawn: the scale of its pixels, and its spacing before
/// scaling.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    /// Pixels of the picture for one before scaling; need not be whole.
    scale: f32,
    /// Around the rows, and between the panel's sides and its text.
    margin: u32,
    /// A plain row's height.
    row: u32,
    /// A line around the panel.
    border: bool,
}

impl Look {
    /// The settings menu's, at a whole scale.
    fn menu(scale: u32) -> Look {
        Look { scale: scale as f32, margin: MARGIN, row: ROW_H, border: true }
    }

    /// The corner and top banner panels: closer set, with a crisp launcher card border.
    fn corner(scale: f32) -> Look {
        Look { scale, margin: 12, row: 22, border: true }
    }

    /// A length before scaling, in the picture's pixels.
    fn px(&self, v: u32) -> u32 {
        (v as f32 * self.scale).round() as u32
    }
}

/// Theme palette for all in-game overlays (F9 performance HUD, F10 settings
/// menu, and pipeline compilation banner). Mirrors Biza's Launcher CSS design
/// tokens (`launcher/src/palette.ts`), defaulting to **Biza's Neon** (midnight
/// obsidian, Emerald Neon `#10e88a`, and Royal Gold `#f5c542`) and overridable
/// via `LARP_OVERLAY_THEME`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OverlayPalette {
    bg: [u8; 3],
    bg_elevated: [u8; 3],
    surface: [u8; 3],
    surface_hover: [u8; 3],
    border: [u8; 3],
    border_strong: [u8; 3],
    fg: [u8; 3],
    fg_muted: [u8; 3],
    fg_subtle: [u8; 3],
    accent: [u8; 3],
    ok: [u8; 3],
    warn: [u8; 3],
    danger: [u8; 3],
}

fn blend(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round().clamp(0.0, 255.0) as u8)
}

fn parse_hex_rgb(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().strip_prefix('#').unwrap_or(value.trim());
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

impl OverlayPalette {
    /// BTA6 Biza's Neon palette (default — 1:1 token parity with Biza's Launcher):
    /// deep midnight obsidian glass, Emerald Neon `#10e88a` accent, Royal Gold
    /// `#f5c542` warnings, and cool steel borders.
    const BIZA: Self = Self {
        bg: [0x07, 0x0a, 0x11],
        bg_elevated: [0x0c, 0x11, 0x1c],
        surface: [0x13, 0x1a, 0x29],
        surface_hover: [0x1b, 0x25, 0x3a],
        border: [0x20, 0x2b, 0x42],
        border_strong: [0x33, 0x45, 0x69],
        fg: [0xf3, 0xf6, 0xfc],
        fg_muted: [0x9f, 0xb0, 0xcc],
        fg_subtle: [0x64, 0x74, 0x94],
        accent: [0x10, 0xe8, 0x8a],
        ok: [0x10, 0xe8, 0x8a],
        warn: [0xf5, 0xc5, 0x42],
        danger: [0xfb, 0x71, 0x85],
    };

    const EMBER: Self = Self {
        bg: [0x0c, 0x0b, 0x0a],
        bg_elevated: [0x14, 0x12, 0x10],
        surface: [0x1c, 0x19, 0x17],
        surface_hover: [0x26, 0x22, 0x1f],
        border: [0x2a, 0x25, 0x22],
        border_strong: [0x43, 0x3b, 0x35],
        fg: [0xf5, 0xf2, 0xee],
        fg_muted: [0xa8, 0x9f, 0x96],
        fg_subtle: [0x73, 0x6a, 0x62],
        accent: [0xf9, 0x73, 0x16],
        ok: [0x4a, 0xde, 0x80],
        warn: [0xfb, 0xbf, 0x24],
        danger: [0xf8, 0x71, 0x71],
    };

    const OBSIDIAN: Self = Self {
        bg: [0x0c, 0x0c, 0x0c],
        bg_elevated: [0x12, 0x12, 0x12],
        surface: [0x18, 0x18, 0x18],
        surface_hover: [0x22, 0x22, 0x22],
        border: [0x26, 0x26, 0x26],
        border_strong: [0x3e, 0x3e, 0x3e],
        fg: [0xf2, 0xf2, 0xf2],
        fg_muted: [0xa3, 0xa3, 0xa3],
        fg_subtle: [0x6e, 0x6e, 0x6e],
        accent: [0xf5, 0xf5, 0xf5],
        ok: [0x7f, 0xa6, 0x8a],
        warn: [0xbf, 0xa0, 0x6c],
        danger: [0xbf, 0x75, 0x75],
    };

    const PAPER: Self = Self {
        bg: [0xf7, 0xf6, 0xf3],
        bg_elevated: [0xfd, 0xfd, 0xfc],
        surface: [0xef, 0xed, 0xe8],
        surface_hover: [0xe5, 0xe2, 0xdb],
        border: [0xde, 0xdb, 0xd4],
        border_strong: [0xb5, 0xb0, 0xa6],
        fg: [0x14, 0x14, 0x13],
        fg_muted: [0x52, 0x50, 0x4c],
        fg_subtle: [0x82, 0x7f, 0x78],
        accent: [0x14, 0x14, 0x13],
        ok: [0x3f, 0x6b, 0x4b],
        warn: [0x8f, 0x6c, 0x2e],
        danger: [0x94, 0x3d, 0x3d],
    };

    const ZINC: Self = Self {
        bg: [0x18, 0x18, 0x1b],
        bg_elevated: [0x1f, 0x1f, 0x23],
        surface: [0x27, 0x27, 0x2c],
        surface_hover: [0x31, 0x31, 0x38],
        border: [0x32, 0x32, 0x3a],
        border_strong: [0x4d, 0x4d, 0x59],
        fg: [0xf4, 0xf4, 0xf6],
        fg_muted: [0xa1, 0xa1, 0xaa],
        fg_subtle: [0x71, 0x71, 0x7a],
        accent: [0xf4, 0xf4, 0xf6],
        ok: [0x7e, 0xa6, 0x8d],
        warn: [0xc2, 0xa4, 0x6e],
        danger: [0xc2, 0x78, 0x7c],
    };

    const CHALK: Self = Self {
        bg: [0xe6, 0xe6, 0xe4],
        bg_elevated: [0xf0, 0xf0, 0xee],
        surface: [0xdc, 0xdc, 0xd9],
        surface_hover: [0xd0, 0xd0, 0xcc],
        border: [0xc4, 0xc4, 0xc0],
        border_strong: [0x92, 0x92, 0x8d],
        fg: [0x17, 0x17, 0x17],
        fg_muted: [0x4a, 0x4a, 0x48],
        fg_subtle: [0x72, 0x72, 0x6f],
        accent: [0x1a, 0x1a, 0x1a],
        ok: [0x38, 0x61, 0x44],
        warn: [0x87, 0x64, 0x28],
        danger: [0x8c, 0x38, 0x38],
    };

    const INK: Self = Self {
        bg: [0x00, 0x00, 0x00],
        bg_elevated: [0x08, 0x08, 0x08],
        surface: [0x11, 0x11, 0x11],
        surface_hover: [0x1d, 0x1d, 0x1d],
        border: [0x2c, 0x2c, 0x2c],
        border_strong: [0x68, 0x68, 0x68],
        fg: [0xff, 0xff, 0xff],
        fg_muted: [0xc2, 0xc2, 0xc2],
        fg_subtle: [0x80, 0x80, 0x80],
        accent: [0xff, 0xff, 0xff],
        ok: [0xff, 0xff, 0xff],
        warn: [0xb8, 0xb8, 0xb8],
        danger: [0xff, 0xff, 0xff],
    };

    fn from_preset(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "biza" | "bta6" => Some(Self::BIZA),
            "ember" => Some(Self::EMBER),
            "obsidian" => Some(Self::OBSIDIAN),
            "paper" => Some(Self::PAPER),
            "zinc" => Some(Self::ZINC),
            "chalk" => Some(Self::CHALK),
            "ink" => Some(Self::INK),
            _ => None,
        }
    }

    fn parse(spec: &str) -> Self {
        let mut p = Self::BIZA;
        for part in spec.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            if let Some((key, val)) = part.split_once('=') {
                if key.eq_ignore_ascii_case("preset") {
                    if let Some(preset) = Self::from_preset(val) {
                        p = preset;
                    }
                    continue;
                }
                let Some(rgb) = parse_hex_rgb(val) else { continue };
                match key.trim().to_ascii_lowercase().as_str() {
                    "bg" => p.bg = rgb,
                    "bg-elevated" => p.bg_elevated = rgb,
                    "surface" => p.surface = rgb,
                    "surface-hover" => p.surface_hover = rgb,
                    "border" => p.border = rgb,
                    "border-strong" => p.border_strong = rgb,
                    "fg" => p.fg = rgb,
                    "fg-muted" => p.fg_muted = rgb,
                    "fg-subtle" => p.fg_subtle = rgb,
                    "accent" => p.accent = rgb,
                    "ok" => p.ok = rgb,
                    "warn" => p.warn = rgb,
                    "danger" => p.danger = rgb,
                    _ => {}
                }
            } else if let Some(preset) = Self::from_preset(part) {
                p = preset;
            }
        }
        p
    }

    fn selected_band(&self) -> [u8; 3] {
        blend(self.surface, self.accent, 0.20)
    }

    fn text(&self) -> [u8; 3] {
        blend(self.fg, self.fg_muted, 0.12)
    }
}

fn palette() -> &'static OverlayPalette {
    static PALETTE: OnceLock<OverlayPalette> = OnceLock::new();
    PALETTE.get_or_init(|| {
        std::env::var("LARP_OVERLAY_THEME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| OverlayPalette::parse(&s))
            .unwrap_or(OverlayPalette::BIZA)
    })
}

pub(crate) fn accent_rgb() -> [u8; 3] {
    palette().accent
}

pub(crate) fn ok_rgb() -> [u8; 3] {
    palette().ok
}

pub(crate) fn danger_rgb() -> [u8; 3] {
    palette().danger
}

pub(crate) fn free_rgb() -> [u8; 3] {
    palette().border_strong
}

pub(crate) fn other_rgb() -> [u8; 3] {
    palette().fg_subtle
}

pub(crate) fn unnamed_rgb() -> [u8; 3] {
    palette().surface_hover
}

fn tone(t: Tone) -> [u8; 3] {
    let p = palette();
    match t {
        Tone::Heading => p.fg,
        Tone::Text => p.text(),
        Tone::Dim => p.fg_muted,
        Tone::Value => p.accent,
        Tone::Fixed => p.warn,
        Tone::Now => p.ok,
        Tone::Later => p.warn,
        Tone::Rgb(colour) => colour,
    }
}

fn row_height(band: &Band, look: &Look) -> u32 {
    match band {
        Band::Title => TITLE_H,
        Band::Tabs { .. } => 30,
        Band::Rule => RULE_H,
        Band::Bars(_) | Band::Head => 2 * look.row,
        Band::Meter { thick, .. } => u32::from(*thick) + 3,
        Band::Plain | Band::Selected | Band::Item { .. } => look.row,
    }
}

/// Where the first row starts before scaling: a title row against the
/// border, any other a margin below it.
fn top(panel: &Panel, look: &Look) -> u32 {
    if panel.rows.first().is_some_and(|r| r.band == Band::Title) { 1 } else { look.margin }
}

/// The panel's size in pixels before scaling.
fn size(panel: &Panel, look: &Look) -> (u32, u32) {
    let width = 2 * look.margin + u32::from(panel.columns) * CELL_W;
    let height = top(panel, look) + look.margin + panel.rows.iter().map(|r| row_height(&r.band, look)).sum::<u32>();
    (width, height)
}

/// The largest whole scale at which the menu's panel fits the output, from
/// one for each 1080 rows of it; 0 if it does not fit at 1.
fn scale(panel: &Panel, width: u32, height: u32) -> u32 {
    let (w, h) = size(panel, &Look::menu(1));
    let mut s = (height / 1080).max(1);
    while s > 0 && (w * s > width || h * s > height) {
        s -= 1;
    }
    s
}

/// A panel drawn: `width` x `height` pixels, RGB + alpha, rows top to bottom,
/// plus local-space interactive hit targets (translated to screen coordinates
/// once positioned on the backbuffer).
pub(crate) struct Picture {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<[u8; 3]>,
    pub(crate) alpha: Vec<u8>,
    pub(crate) local_hits: Vec<(bta6_ui::layout::HitRect, bta6_ui::layout::HitTarget)>,
}

const BG_ALPHA: u8 = 214;
const CARD_ALPHA: u8 = 232;
const SOLID_ALPHA: u8 = 255;

/// Draws `panel` as `look` has it. An edge is its place before scaling
/// times the look's scale, rounded to a pixel. A glyph's pixels are laid
/// over the picture by how much of each of the picture's they cover, so
/// text keeps its shape at a scale that is not whole; at a whole scale
/// every pixel is covered wholly or not at all.
fn raster(panel: &Panel, look: Look) -> Picture {
    let p = palette();
    let (w, h) = size(panel, &look);
    let px = |v: u32| look.px(v);
    let (width, height) = (px(w).max(1), px(h).max(1));
    let one = px(1).max(1);
    let mut pixels = vec![p.bg; (width * height) as usize];
    let mut alpha = vec![BG_ALPHA; (width * height) as usize];
    let mut fill_a = |x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 3], a: u8| {
        let (x0, x1) = (x0.min(width), x1.min(width));
        for y in y0..y1.min(height) {
            let row = (y * width) as usize;
            if x0 < x1 {
                pixels[row + x0 as usize..row + x1 as usize].fill(colour);
                alpha[row + x0 as usize..row + x1 as usize].fill(a);
            }
        }
    };
    if look.border {
        fill_a(0, 0, width, one, p.border_strong, SOLID_ALPHA);
        fill_a(0, height - one, width, height, p.border_strong, SOLID_ALPHA);
        fill_a(0, 0, one, height, p.border_strong, SOLID_ALPHA);
        fill_a(width - one, 0, width, height, p.border_strong, SOLID_ALPHA);
    }
    let mut y = top(panel, &look);
    // Text, drawn once the bands are down: column, top before scaling, the
    // glyphs' size (1, or 2 for a head row's first span), text, colour, font style.
    let mut texts: Vec<(u32, u32, u32, String, [u8; 3], bta6_ui::font::FontStyle)> = Vec::new();
    let mut local_hits: Vec<(bta6_ui::layout::HitRect, bta6_ui::layout::HitTarget)> = Vec::new();
    let mut plain_idx = 0u32;
    for row in &panel.rows {
        let rh = row_height(&row.band, &look);
        let (y0, y1) = (px(y), px(y + rh));
        match &row.band {
            Band::Title => {
                // BTA6 São Gonçalo Neon header: subtle midnight-to-deep-ocean gradient band.
                let span_h = y1.saturating_sub(y0).max(1);
                let top_c = blend(p.bg_elevated, p.border_strong, 0.22);
                let bot_c = p.bg_elevated;
                for yy in y0..y1.min(height) {
                    let t = (yy - y0) as f32 / span_h as f32;
                    fill_a(one, yy, width.saturating_sub(one), yy + 1, blend(top_c, bot_c, t), CARD_ALPHA);
                }
                fill_a(one, y1.saturating_sub(one), width - one, y1, p.border_strong, SOLID_ALPHA);
                // Register clickable [Dock] and [X] buttons when title spans include them.
                for span in &row.spans {
                    if span.text.contains('[') && (span.text.contains("Centro") || span.text.contains("Direita") || span.text.contains("Esquerda")) {
                        let bx0 = px(look.margin + u32::from(span.column) * CELL_W).saturating_sub(px(4));
                        let bx1 = px(look.margin + (u32::from(span.column) + span.text.chars().count() as u32) * CELL_W + 4);
                        fill_a(bx0, y0 + px(5), bx1.min(width - one), y1.saturating_sub(px(5)), p.surface, CARD_ALPHA);
                        local_hits.push((
                            bta6_ui::layout::HitRect::new(bx0 as i32, y0 as i32, bx1 as i32, y1 as i32),
                            bta6_ui::layout::HitTarget::DockToggle,
                        ));
                    } else if span.text.trim() == "[X]" {
                        let bx0 = px(look.margin + u32::from(span.column) * CELL_W).saturating_sub(px(4));
                        let bx1 = px(look.margin + (u32::from(span.column) + 3) * CELL_W + 4);
                        fill_a(bx0, y0 + px(5), bx1.min(width - one), y1.saturating_sub(px(5)), blend(p.surface, p.danger, 0.25), CARD_ALPHA);
                        local_hits.push((
                            bta6_ui::layout::HitRect::new(bx0 as i32, y0 as i32, bx1 as i32, y1 as i32),
                            bta6_ui::layout::HitTarget::CloseButton,
                        ));
                    }
                }
            }
            Band::Tabs { tabs, active, hovered } => {
                fill_a(one, y0, width.saturating_sub(one), y1, blend(p.bg, p.bg_elevated, 0.65), CARD_ALPHA);
                let mut col = 1u32;
                let text_top = y + rh.saturating_sub(GLYPH_H) / 2;
                for (ti, label) in tabs.iter().enumerate() {
                    let pill_chars = (label.chars().count() as u32) + 2;
                    let tx0 = px(look.margin + col * CELL_W).saturating_sub(px(4));
                    let tx1 = px(look.margin + (col + pill_chars) * CELL_W + 2).min(width.saturating_sub(one));
                    let is_act = ti == *active;
                    let is_hov = *hovered == Some(ti);
                    let py0 = y0 + px(3);
                    let py1 = y1.saturating_sub(px(3));
                    if is_act {
                        fill_a(tx0, py0, tx1, py1, blend(p.surface, p.accent, 0.22), SOLID_ALPHA);
                        fill_a(tx0, py1.saturating_sub(px(2).max(1)), tx1, py1, p.accent, SOLID_ALPHA);
                    } else if is_hov {
                        fill_a(tx0, py0, tx1, py1, p.surface_hover, CARD_ALPHA);
                        fill_a(tx0, py1.saturating_sub(one), tx1, py1, p.border_strong, SOLID_ALPHA);
                    } else {
                        fill_a(tx0, py0, tx1, py1, p.surface, BG_ALPHA.saturating_add(14));
                    }
                    let fg = if is_act { p.accent } else if is_hov { p.fg } else { p.fg_muted };
                    texts.push((col + 1, text_top, 1, label.clone(), fg, if is_act { bta6_ui::font::FontStyle::Heading } else { bta6_ui::font::FontStyle::Ui }));
                    local_hits.push((
                        bta6_ui::layout::HitRect::new(tx0 as i32, y0 as i32, tx1 as i32, y1 as i32),
                        bta6_ui::layout::HitTarget::Tab(ti),
                    ));
                    col += pill_chars + 1;
                }
                fill_a(one, y1.saturating_sub(one), width.saturating_sub(one), y1, p.border, SOLID_ALPHA);
                y += rh;
                plain_idx = 0;
                continue;
            }
            Band::Item { selected, hovered, row_idx, slider } => {
                let left = px(look.margin / 2);
                let right = width.saturating_sub(left);
                let pad_y = px(1).min(y1.saturating_sub(y0) / 4);
                let sy0 = y0 + pad_y;
                let sy1 = y1.saturating_sub(pad_y);
                if *selected {
                    fill_a(left, sy0, right, sy1, p.selected_band(), CARD_ALPHA);
                    fill_a(left, sy0, right, (sy0 + one).min(sy1), blend(p.selected_band(), p.accent, 0.35), SOLID_ALPHA);
                    fill_a(left, sy1.saturating_sub(one), right, sy1, blend(p.selected_band(), p.border_strong, 0.30), SOLID_ALPHA);
                    fill_a(left, sy0, left + px(4).max(1), sy1, p.accent, SOLID_ALPHA);
                } else if *hovered {
                    fill_a(left, sy0, right, sy1, p.surface_hover, CARD_ALPHA);
                    fill_a(left, sy0, left + px(2).max(1), sy1, blend(p.accent, p.border_strong, 0.5), SOLID_ALPHA);
                } else if (plain_idx & 1) == 1 {
                    fill_a(left, y0, right, y1, blend(p.bg, p.bg_elevated, 0.42), BG_ALPHA.saturating_add(10));
                }
                if let Some(sl) = slider {
                    let tx0 = px(look.margin + u32::from(sl.col) * CELL_W);
                    let tx1 = px(look.margin + (u32::from(sl.col) + u32::from(sl.cols)) * CELL_W).min(right.saturating_sub(px(6)));
                    if tx1 > tx0 + px(8) {
                        let mid_y = (sy0 + sy1) / 2;
                        let half_t = px(3).max(2);
                        let ty0 = mid_y.saturating_sub(half_t);
                        let ty1 = (mid_y + half_t).min(sy1);
                        let frac = sl.fraction.clamp(0.0, 1.0);
                        let knob_x = tx0 + ((tx1 - tx0) as f32 * frac).round() as u32;
                        let fill_c = sl.accent.unwrap_or(p.accent);
                        // Recessed slider track
                        fill_a(tx0, ty0, tx1, ty1, p.surface, SOLID_ALPHA);
                        fill_a(tx0, ty0, tx1, ty0 + one, p.border_strong, SOLID_ALPHA);
                        // Active neon fill
                        fill_a(tx0, ty0, knob_x.max(tx0 + one), ty1, fill_c, SOLID_ALPHA);
                        // Draggable glowing thumb knob
                        let kw = px(5).max(3);
                        let kh = px(7).max(4);
                        let kx0 = knob_x.saturating_sub(kw).max(tx0);
                        let kx1 = (knob_x + kw).min(tx1);
                        let ky0 = mid_y.saturating_sub(kh).max(sy0);
                        let ky1 = (mid_y + kh).min(sy1);
                        let knob_col = if *selected || *hovered { p.fg } else { blend(p.fg, fill_c, 0.25) };
                        fill_a(kx0, ky0, kx1, ky1, knob_col, SOLID_ALPHA);
                        fill_a(kx0 + one, ky0 + one, kx1.saturating_sub(one), ky1.saturating_sub(one), fill_c, SOLID_ALPHA);
                        // Higher priority hit target for the slider track (with generous vertical/horizontal padding)
                        local_hits.push((
                            bta6_ui::layout::HitRect::new(
                                tx0.saturating_sub(px(8)) as i32,
                                y0 as i32,
                                (tx1 + px(8)).min(right) as i32,
                                y1 as i32,
                            ),
                            bta6_ui::layout::HitTarget::Slider {
                                row: *row_idx,
                                track_x0: tx0 as i32,
                                track_x1: tx1 as i32,
                            },
                        ));
                    }
                }
                local_hits.push((
                    bta6_ui::layout::HitRect::new(left as i32, y0 as i32, right as i32, y1 as i32),
                    bta6_ui::layout::HitTarget::Row(*row_idx),
                ));
                plain_idx = plain_idx.wrapping_add(1);
            }
            Band::Selected => {
                let left = px(look.margin / 2);
                let right = width.saturating_sub(left);
                let pad_y = px(1).min(y1.saturating_sub(y0) / 4);
                let sy0 = y0 + pad_y;
                let sy1 = y1.saturating_sub(pad_y);
                fill_a(left, sy0, right, sy1, p.selected_band(), CARD_ALPHA);
                // Subtle top/bottom neon hairline framing the active card row.
                fill_a(left, sy0, right, (sy0 + one).min(sy1), blend(p.selected_band(), p.accent, 0.35), SOLID_ALPHA);
                fill_a(left, sy1.saturating_sub(one), right, sy1, blend(p.selected_band(), p.border_strong, 0.30), SOLID_ALPHA);
                fill_a(left, sy0, left + px(4).max(1), sy1, p.accent, SOLID_ALPHA);
                fill_a(right.saturating_sub(px(3).max(1)), sy0, right, sy1, p.ok, SOLID_ALPHA);
                plain_idx = plain_idx.wrapping_add(1);
            }
            Band::Rule => {
                let line = px(y + rh / 2);
                let left = px(look.margin);
                let right = width.saturating_sub(left);
                fill_a(left, line, right, line + one, blend(p.border, p.border_strong, 0.25), SOLID_ALPHA);
                plain_idx = 0;
            }
            Band::Bars(bars) => {
                // A baseline, and the bars standing on it in slots of three
                // (two of bar, one of gap) before scaling.
                let (left, right) = (look.margin, w - look.margin);
                let base = y + rh - 1;
                fill_a(px(left), px(base), px(right), y1, p.border, SOLID_ALPHA);
                let shown = bars.len().min(((right - left) / 3) as usize);
                let mut x = right - shown as u32 * 3;
                for &(tall, tone_of) in &bars[bars.len() - shown..] {
                    let bar = (u32::from(tall) * (rh - 2) / 255).max(u32::from(tall > 0));
                    fill_a(px(x), px(base - bar), px(x + 2), px(base), tone(tone_of), SOLID_ALPHA);
                    x += 3;
                }
                y += rh;
                continue;
            }
            Band::Meter { parts, mark, thick } => {
                let (left, right) = (px(look.margin), px(w - look.margin));
                let (top, bottom) = (px(y + 1), px(y + 1 + u32::from(*thick)));
                let bottom = bottom.max(top + 1);
                fill_a(left, top, right, bottom, p.surface, CARD_ALPHA);
                let along = |at: u64| left + (at * u64::from(right - left) / u64::from(u16::MAX)) as u32;
                let mut at = 0u64;
                for &(len, colour) in parts {
                    let next = (at + u64::from(len)).min(u64::from(u16::MAX));
                    fill_a(along(at), top, along(next), bottom, colour, SOLID_ALPHA);
                    at = next;
                }
                if let Some(mark) = mark {
                    let x = along(u64::from(*mark)).min(right - one);
                    fill_a(x, y0, x + one, y1, p.fg, SOLID_ALPHA);
                }
                y += rh;
                continue;
            }
            Band::Plain => {
                // Subtle zebra card tint on multi-column rows to separate items cleanly.
                if row.spans.len() >= 2 && (plain_idx & 1) == 1 {
                    let left = px(look.margin / 2);
                    let right = width.saturating_sub(left);
                    fill_a(left, y0, right, y1, blend(p.bg, p.bg_elevated, 0.42), BG_ALPHA.saturating_add(10));
                }
                plain_idx = plain_idx.wrapping_add(1);
            }
            Band::Head => {}
        }
        // Glyphs sit in the middle of their row. In a head row the first
        // span's are twice the size and the others stand on its baseline (a
        // glyph's is 14 of its 18 rows down).
        let head = row.band == Band::Head;
        let first = y + rh.saturating_sub(GLYPH_H * if head { 2 } else { 1 }) / 2;
        for (n, span) in row.spans.iter().enumerate() {
            let (big, at) = match (head, n) {
                (true, 0) => (2, first),
                (true, _) => (1, first + 14),
                (false, _) => (1, first),
            };
            let style = match (&row.band, span.tone, head, n) {
                (Band::Title, _, _, _) | (_, Tone::Heading, _, _) => bta6_ui::font::FontStyle::Heading,
                (_, _, true, 0) => bta6_ui::font::FontStyle::Mono,
                (_, Tone::Value | Tone::Fixed | Tone::Now | Tone::Later, _, _) => bta6_ui::font::FontStyle::Mono,
                _ => bta6_ui::font::FontStyle::Ui,
            };
            texts.push((u32::from(span.column), at, big, span.text.clone(), tone(span.tone), style));
        }
        y += rh;
    }
    if look.border {
        // Horizontal São Gonçalo Neon top accent gradient: Solar Amber -> Gold -> Tropical Emerald -> Neon Cyan.
        let stripe = px(3).max(1);
        let x0 = one.min(width);
        let x1 = width.saturating_sub(one);
        let span_w = x1.saturating_sub(x0).max(1) as f32;
        for yy in one..(one + stripe).min(height) {
            let row_off = (yy * width) as usize;
            for xx in x0..x1 {
                let t = (xx - x0) as f32 / span_w;
                let c = if t < 0.35 {
                    blend(p.accent, p.warn, t / 0.35)
                } else if t < 0.70 {
                    blend(p.warn, p.ok, (t - 0.35) / 0.35)
                } else {
                    blend(p.ok, p.border_strong, (t - 0.70) / 0.30)
                };
                pixels[row_off + xx as usize] = c;
                alpha[row_off + xx as usize] = SOLID_ALPHA;
            }
        }
    }
    let tt_enabled = !matches!(
        std::env::var("LARP_OVERLAY_TRUETYPE").ok().as_deref().map(str::trim),
        Some("0" | "off" | "false")
    );
    for (column, top, big, text, colour, style) in texts {
        let cell_px = px(CELL_W * big).max(1);
        let glyph_px_h = (GLYPH_H as f32 * look.scale * big as f32).round().clamp(10.0, 72.0) as u16;
        let max_right_px = px(look.margin + u32::from(panel.columns) * CELL_W).min(width);
        let mut cursor_x = px(look.margin + column * CELL_W) as i32;
        let row_y0 = px(top) as i32;
        let proportional = tt_enabled && matches!(style, bta6_ui::font::FontStyle::Ui | bta6_ui::font::FontStyle::Heading);
        for (i, c) in text.chars().enumerate() {
            let col_pos = column + i as u32 * big;
            if !proportional && col_pos + big > u32::from(panel.columns) {
                break;
            }
            if cursor_x >= max_right_px as i32 {
                break;
            }
            if c == ' ' {
                cursor_x += if proportional { (cell_px as i32 * 2) / 3 } else { cell_px as i32 };
                continue;
            }
            if tt_enabled
                && let Some(tg) = bta6_ui::font::glyph(c, glyph_px_h, style)
            {
                let draw_x0 = if proportional {
                    cursor_x + tg.offset_x
                } else {
                    let centered = ((cell_px as i32 - tg.width as i32) / 2).max(0);
                    cursor_x + centered
                };
                let draw_y0 = row_y0 + tg.offset_y;
                for gy in 0..tg.height as usize {
                    let dy = draw_y0 + gy as i32;
                    if dy < 0 || dy >= height as i32 {
                        continue;
                    }
                    let dst_row = (dy as u32 * width) as usize;
                    let src_row = gy * tg.width as usize;
                    for gx in 0..tg.width as usize {
                        let dx = draw_x0 + gx as i32;
                        if dx < 0 || dx >= max_right_px as i32 {
                            continue;
                        }
                        let a = tg.alpha[src_row + gx];
                        if a == 0 {
                            continue;
                        }
                        let cover = f32::from(a) / 255.0;
                        let at = dst_row + dx as usize;
                        let under = pixels[at];
                        pixels[at] = std::array::from_fn(|n| {
                            (f32::from(under[n]) + (f32::from(colour[n]) - f32::from(under[n])) * cover).round() as u8
                        });
                        let ua = f32::from(alpha[at]);
                        alpha[at] = (ua + (255.0 - ua) * cover).round() as u8;
                    }
                }
                cursor_x += if proportional {
                    (tg.advance_x as i32).max((cell_px as i32) / 2)
                } else {
                    cell_px as i32
                };
                continue;
            }
            // Fallback: built-in Scale2x bitmap glyph.
            let glyph = font::glyph(c);
            let left = look.margin + col_pos * CELL_W + big;
            let k = look.scale * big as f32;
            let (x0, y0) = (px(left), px(top));
            let x1 = px(left + glyph[0].len() as u32 * big).min(max_right_px);
            let y1 = px(top + GLYPH_H * big).min(height);
            for y in y0..y1 {
                let (v0, v1) = ((y - y0) as f32 / k, (y + 1 - y0) as f32 / k);
                for x in x0..x1 {
                    let (u0, u1) = ((x - x0) as f32 / k, (x + 1 - x0) as f32 / k);
                    let mut cover = 0.0f32;
                    for gy in (v0 as usize)..glyph.len().min(v1.ceil() as usize) {
                        let tall = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                        for gx in (u0 as usize)..glyph[gy].len().min(u1.ceil() as usize) {
                            if glyph[gy][gx] {
                                cover += tall * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                            }
                        }
                    }
                    let cover = (cover / ((u1 - u0) * (v1 - v0))).clamp(0.0, 1.0);
                    if cover > 0.0 {
                        let at = (y * width + x) as usize;
                        let under = pixels[at];
                        pixels[at] = std::array::from_fn(|n| {
                            (f32::from(under[n]) + (f32::from(colour[n]) - f32::from(under[n])) * cover).round() as u8
                        });
                        let ua = f32::from(alpha[at]);
                        alpha[at] = (ua + (255.0 - ua) * cover).round() as u8;
                    }
                }
            }
            cursor_x += cell_px as i32;
        }
    }
    Picture {
        width,
        height,
        pixels,
        alpha,
        local_hits,
    }
}

/// How a back buffer's texel is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Texel {
    Rgba8,
    Bgra8,
    Rgb10a2,
    /// Four half floats; the colours are made linear.
    Rgba16f,
}

impl Texel {
    pub(crate) fn bytes(self) -> usize {
        if self == Texel::Rgba16f { 8 } else { 4 }
    }
}

/// An f32 in [0, 1] as an IEEE half (normal values and zero only).
fn half(v: f32) -> u16 {
    if v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    if exp <= 0 {
        return 0;
    }
    ((exp as u16) << 10) | ((bits >> 13) & 0x3FF) as u16
}

/// Writes `picture` into `to`, rows `pitch` bytes apart, as `texel`s.
/// The colours are display values: stored as they are in the eight- and
/// ten-bit formats (which the title's frame fills with display values),
/// made linear for the float one.
///
/// # Safety
/// `to` must be writable for `pitch * picture.height` bytes, and `pitch`
/// at least `picture.width * texel.bytes()`.
pub(crate) unsafe fn encode(picture: &Picture, texel: Texel, to: *mut u8, pitch: usize) {
    let pq = (texel == Texel::Rgb10a2 && crate::hdr::hdr_active()).then(crate::hdr::paper_white);
    let mut pq_cache: std::collections::HashMap<[u8; 3], u32> = std::collections::HashMap::new();
    let linear = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    for y in 0..picture.height as usize {
        let row = &picture.pixels[y * picture.width as usize..(y + 1) * picture.width as usize];
        // SAFETY: inside the caller's rows.
        let out = unsafe { to.add(y * pitch) };
        for (x, &[r, g, b]) in row.iter().enumerate() {
            // SAFETY: as above; `x` is below the width.
            unsafe {
                match texel {
                    Texel::Rgba8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([r, g, b, 255]),
                    Texel::Bgra8 => out
                        .add(4 * x)
                        .cast::<[u8; 4]>()
                        .write_unaligned([b, g, r, 255]),
                    Texel::Rgb10a2 => {
                        let ten = |v: u8| u32::from(v) * 1023 / 255;
                        let v = match pq {
                            Some(white) => *pq_cache
                                .entry([r, g, b])
                                .or_insert_with(|| crate::hdr::pq_word([r, g, b], white)),
                            None => ten(r) | ten(g) << 10 | ten(b) << 20 | 3 << 30,
                        };
                        out.add(4 * x).cast::<u32>().write_unaligned(v);
                    }
                    Texel::Rgba16f => {
                        let v = [half(linear(r)), half(linear(g)), half(linear(b)), half(1.0)];
                        out.add(8 * x).cast::<[u16; 4]>().write_unaligned(v);
                    }
                }
            }
        }
    }
}

/// The panel to draw at `place`: its number, its picture and the look it
/// was drawn with (`look_of` gives it, or none if the panel does not fit),
/// unless it is the one numbered `drawn`. Drawn outside the place's lock,
/// which [`show`] takes.
fn picture(place: Place, drawn: u64, look_of: impl FnOnce(&Panel) -> Option<Look>) -> Option<(u64, Picture, Look)> {
    let (number, panel) = {
        let panel = SLOTS[place as usize].panel.lock().unwrap_or_else(|e| e.into_inner());
        let (number, panel) = panel.as_ref()?;
        if *number == drawn {
            return None;
        }
        (*number, panel.clone())
    };
    let look = look_of(&panel)?;
    Some((number, raster(&panel, look), look))
}

pub(crate) use copy::{PreparedPanels, prepare, record};
use copy::{CornerOutput, Prepared, prepare_corner};

/// The copy of the drawn panel into the back buffer (D3D12).
mod copy {
    use std::sync::Mutex;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    use super::{Look, PLACES, Panel, Picture, Place, SLOTS, Texel, encode, perf, picture, raster, scale, size};

    /// A place's drawn panel: an upload buffer laid out as a texture of the
    /// back buffer's format, for one output, and the number of the panel in
    /// it. A changed panel is drawn into a new buffer; the one before lives
    /// on with the lists that copy from it.
    struct Drawn {
        output: (u32, u32, i32),
        panel: Option<Prepared>,
        number: u64,
    }

    pub(super) type CornerOutput = (u32, u32, DXGI_FORMAT);

    #[derive(Clone)]
    pub(super) struct Prepared {
        buffer: ID3D12Resource,
        footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
        inset: u32,
        blend: Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, ID3D12Resource)>,
        local_hits: Vec<(bta6_ui::layout::HitRect, bta6_ui::layout::HitTarget)>,
    }

    /// Between the corner's panel and the output's edges, before scaling.
    const CORNER_INSET: u32 = 16;

    /// The scale the corner's panel is drawn at: the monitor's scale for
    /// text (its DPI over 96) times how much the picture is stretched into
    /// the window, so that the panel is as large on the screen as the
    /// system's setting asks of text. At 96 DPI it is 3/4: the font's lines
    /// are 18 pixels, a little above the system's own text. In eighths, so
    /// that the panel's edges fall the same from one drawing to the next.
    fn corner_scale(back_height: u32) -> f32 {
        const AT_96_DPI: f32 = 0.75;
        let (dpi, client_height) = crate::host::shown_dpi().unwrap_or((96, back_height));
        let stretch = if client_height > 0 { back_height as f32 / client_height as f32 } else { 1.0 };
        ((dpi as f32 / 96.0 * AT_96_DPI * stretch * 8.0).round() / 8.0).clamp(0.5, 4.0)
    }

    static DRAWN: [Mutex<Option<Drawn>>; 5] = [const { Mutex::new(None) }; 5];

    fn texel(format: DXGI_FORMAT) -> Option<Texel> {
        Some(match format {
            DXGI_FORMAT_R8G8B8A8_UNORM => Texel::Rgba8,
            DXGI_FORMAT_B8G8R8A8_UNORM => Texel::Bgra8,
            DXGI_FORMAT_R10G10B10A2_UNORM => Texel::Rgb10a2,
            DXGI_FORMAT_R16G16B16A16_FLOAT => Texel::Rgba16f,
            _ => return None,
        })
    }

    fn corner_look(panel: &Panel, width: u32, height: u32) -> Option<Look> {
        let look = Look::corner(corner_scale(height));
        let (w, h) = size(panel, &look);
        (look.px(w + 2 * CORNER_INSET) <= width && look.px(h + 2 * CORNER_INSET) <= height).then_some(look)
    }

    fn prepare_upload(
        host: &crate::host::Host,
        picture: &Picture,
        format: DXGI_FORMAT,
        texel: Texel,
        inset: u32,
    ) -> Option<Prepared> {
        let pitch = (u64::from(picture.width) * texel.bytes() as u64)
            .next_multiple_of(u64::from(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT));
        let (buffer, data) = host.upload_buffer(crate::hostmem::Pool::Upload, pitch * u64::from(picture.height))?;
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                Format: format,
                Width: picture.width,
                Height: picture.height,
                Depth: 1,
                RowPitch: pitch as u32,
            },
        };
        // SAFETY: the new mapped buffer holds pitch bytes for each row.
        unsafe { encode(picture, texel, data, pitch as usize) };
        let blend = if super::blend::enabled() {
            prepare_blend_resources(host, picture)
        } else {
            None
        };
        Some(Prepared { buffer, footprint, inset, blend, local_hits: picture.local_hits.clone() })
    }

    fn prepare_blend_resources(
        host: &crate::host::Host,
        picture: &Picture,
    ) -> Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, ID3D12Resource)> {
        let pitch = (u64::from(picture.width) * 4)
            .next_multiple_of(u64::from(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT));
        let (upload, data) = host.upload_buffer(crate::hostmem::Pool::Upload, pitch * u64::from(picture.height))?;
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: 0,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                Width: picture.width,
                Height: picture.height,
                Depth: 1,
                RowPitch: pitch as u32,
            },
        };
        for y in 0..picture.height as usize {
            let row_start = y * picture.width as usize;
            let row_rgb = &picture.pixels[row_start..row_start + picture.width as usize];
            let row_a = &picture.alpha[row_start..row_start + picture.width as usize];
            // SAFETY: within mapped upload buffer pitch * height.
            let out = unsafe { data.add(y * pitch as usize) };
            for (x, (&[r, g, b], &a)) in row_rgb.iter().zip(row_a.iter()).enumerate() {
                // SAFETY: 4 bytes per pixel within row width.
                unsafe { out.add(4 * x).cast::<[u8; 4]>().write_unaligned([r, g, b, a]) };
            }
        }
        let tex = super::blend::make_panel_texture(&host.device, picture.width, picture.height)?;
        Some((upload, footprint, tex))
    }

    pub(super) fn prepare_corner(panel: &Panel, (width, height, format): CornerOutput) -> Option<Prepared> {
        let host = crate::host::host()?;
        let look = corner_look(panel, width, height)?;
        let picture = raster(panel, look);
        prepare_upload(host, &picture, format, texel(format)?, look.px(CORNER_INSET))
    }

    #[derive(Clone)]
    struct PanelCopy {
        buffer: ID3D12Resource,
        footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
        offset: [u32; 2],
        blend: Option<(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, ID3D12Resource)>,
    }

    /// Panels for one output, with their immutable upload buffers kept alive.
    #[derive(Clone)]
    pub(crate) struct PreparedPanels(Vec<PanelCopy>);

    impl PartialEq for PreparedPanels {
        fn eq(&self, other: &Self) -> bool {
            self.0.len() == other.0.len()
                && self.0.iter().zip(&other.0).all(|(a, b)| a.buffer == b.buffer && a.offset == b.offset)
        }
    }

    impl PreparedPanels {
        /// Records the copies into the output in copy-destination state.
        /// Keep this snapshot until the list has run.
        pub(crate) fn record(&self, list: &ID3D12GraphicsCommandList, back: &ID3D12Resource) {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                // SAFETY: a borrowed pointer the location never releases.
                pResource: unsafe { std::mem::transmute_copy(back) },
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            for panel in &self.0 {
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    // SAFETY: as above.
                    pResource: unsafe { std::mem::transmute_copy(&panel.buffer) },
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: panel.footprint },
                };
                let [x, y] = panel.offset;
                // SAFETY: an open list and a copy destination matching the prepared output.
                unsafe { list.CopyTextureRegion(&to, x, y, 0, &from, None) };
            }
        }
    }

    /// Prepares the shown panels for an output without recording copies yet.
    /// Used by AMD's frame-generation swap chain so both real and interpolated
    /// frames composite the same overlay snapshot.
    pub(crate) fn prepare(
        host: &crate::host::Host,
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Option<PreparedPanels> {
        let texel = texel(format)?;
        let panels: Vec<PanelCopy> = PLACES
            .iter()
            .filter(|&&place| SLOTS[place as usize].shown.load(std::sync::atomic::Ordering::Acquire))
            .filter_map(|&place| prepare_panel_copy(host, format, texel, width, height, place))
            .collect();
        (!panels.is_empty()).then_some(PreparedPanels(panels))
    }

    fn prepare_panel_copy(
        host: &crate::host::Host,
        format: DXGI_FORMAT,
        texel: Texel,
        width: u32,
        height: u32,
        place: Place,
    ) -> Option<PanelCopy> {
        if place == Place::Corner && perf::off_present() {
            let ready = perf::drawn((width, height, format))?;
            return panel_copy_from(width, height, place, &ready);
        }
        let mut drawn = DRAWN[place as usize].lock().unwrap_or_else(|e| e.into_inner());
        let output = (width, height, format.0);
        if drawn.as_ref().is_some_and(|d| d.output != output) {
            *drawn = None;
        }
        let d = drawn.get_or_insert_with(|| Drawn { output, panel: None, number: 0 });
        let look_of = |panel: &Panel| match place {
            Place::Middle => {
                let s = scale(panel, width, height);
                (s > 0).then(|| Look::menu(s))
            }
            Place::Corner | Place::Top | Place::Toast | Place::Bottom => corner_look(panel, width, height),
        };
        if let Some((number, picture, look)) = picture(place, d.number, look_of) {
            let inset = if place == Place::Middle { 0 } else { look.px(CORNER_INSET) };
            d.panel = Some(prepare_upload(host, &picture, format, texel, inset)?);
            d.number = number;
        }
        panel_copy_from(width, height, place, d.panel.as_ref()?)
    }

    fn panel_copy_from(width: u32, height: u32, place: Place, panel: &Prepared) -> Option<PanelCopy> {
        let Prepared { buffer, footprint, inset, blend, local_hits } = panel;
        let inset = *inset;
        let f = footprint.Footprint;
        if f.Width + inset > width || f.Height + inset > height {
            return None;
        }
        let offset = match place {
            Place::Middle => {
                let dock = bta6_ui::mouse::dock_mode();
                let off = bta6_ui::layout::panel_origin(width, height, f.Width, f.Height, dock, 20);
                // Publish screen-space hit map for native F10 mouse hover/click/slider dragging.
                let ox = off[0] as i32;
                let oy = off[1] as i32;
                let targets = local_hits
                    .iter()
                    .map(|&(r, t)| {
                        let translated = bta6_ui::layout::HitRect::new(r.x0 + ox, r.y0 + oy, r.x1 + ox, r.y1 + oy);
                        let t = match t {
                            bta6_ui::layout::HitTarget::Slider { row, track_x0, track_x1 } => {
                                bta6_ui::layout::HitTarget::Slider {
                                    row,
                                    track_x0: track_x0 + ox,
                                    track_x1: track_x1 + ox,
                                }
                            }
                            other => other,
                        };
                        (translated, t)
                    })
                    .collect();
                bta6_ui::mouse::publish_hit_map(bta6_ui::layout::MenuHitMap {
                    output_w: width,
                    output_h: height,
                    panel_rect: bta6_ui::layout::HitRect::new(ox, oy, ox + f.Width as i32, oy + f.Height as i32),
                    targets,
                });
                off
            }
            Place::Corner => [inset, inset],
            Place::Top => [(width - f.Width) / 2, inset],
            Place::Toast => [width.saturating_sub(f.Width + inset), inset],
            Place::Bottom => [(width - f.Width) / 2, height.saturating_sub(f.Height + inset)],
        };
        Some(PanelCopy { buffer: buffer.clone(), footprint: *footprint, offset, blend: blend.clone() })
    }

    fn barrier(
        resource: &ID3D12Resource,
        before: D3D12_RESOURCE_STATES,
        after: D3D12_RESOURCE_STATES,
    ) -> D3D12_RESOURCE_BARRIER {
        D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    // SAFETY: borrowed for the ResourceBarrier call.
                    pResource: std::mem::ManuallyDrop::new(unsafe { std::mem::transmute_copy(resource) }),
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: before,
                    StateAfter: after,
                }),
            },
        }
    }

    /// Records into `list` the copies (or translucent D3D12 alpha-blended draws)
    /// of the panels shown into `back` (in the copy-destination state, `width` x
    /// `height` of `format`), drawing a panel first if it changed. Returns the
    /// resources to keep alive until the list has run; `None` if nothing was
    /// recorded.
    pub(crate) fn record(
        host: &crate::host::Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        format: DXGI_FORMAT,
        width: u32,
        height: u32,
    ) -> Option<Vec<ID3D12Resource>> {
        let panels = prepare(host, format, width, height)?;
        let can_blend = panels.0.iter().all(|p| p.blend.is_some());
        if can_blend
            && let Some(pass) = super::blend::pass(&host.device)
            && let Some(pipeline) = pass.pipeline(&host.device, format)
        {
            let mut keep = Vec::with_capacity(panels.0.len() * 2);
            let mut to_srv = Vec::with_capacity(panels.0.len() + 1);
            let mut to_copy = Vec::with_capacity(panels.0.len() + 1);
            for panel in &panels.0 {
                let Some((upload, fp, tex)) = &panel.blend else { continue };
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    // SAFETY: borrowed for CopyTextureRegion.
                    pResource: unsafe { std::mem::transmute_copy(tex) },
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    // SAFETY: borrowed for CopyTextureRegion.
                    pResource: unsafe { std::mem::transmute_copy(upload) },
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *fp },
                };
                // SAFETY: open list, `tex` starts in COPY_DEST.
                unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
                to_srv.push(barrier(tex, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE));
                to_copy.push(barrier(tex, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST));
                keep.push(upload.clone());
                keep.push(tex.clone());
            }
            to_srv.push(barrier(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET));
            to_copy.push(barrier(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST));
            // SAFETY: open present list; transitions prepare back and panel SRVs.
            unsafe { list.ResourceBarrier(&to_srv) };
            let paper_white = if format == DXGI_FORMAT_R10G10B10A2_UNORM && crate::hdr::hdr_active() {
                crate::hdr::paper_white()
            } else {
                0.0
            };
            let target = host.rtv(0, Some(back), None);
            pass.begin(list, target, &pipeline);
            for panel in &panels.0 {
                let Some((_, fp, tex)) = &panel.blend else { continue };
                pass.draw_panel(
                    &host.device,
                    list,
                    tex,
                    panel.offset,
                    (fp.Footprint.Width, fp.Footprint.Height),
                    format,
                    paper_white,
                );
            }
            // SAFETY: restore back to COPY_DEST and panel textures to COPY_DEST.
            unsafe { list.ResourceBarrier(&to_copy) };
            return Some(keep);
        }
        panels.record(list, back);
        Some(panels.0.into_iter().map(|p| p.buffer).collect())
    }
}

#[cfg(test)]
mod theme_tests {
    use super::OverlayPalette;

    #[test]
    fn overlay_palette_parses_presets_and_token_overrides() {
        assert_eq!(OverlayPalette::parse("biza"), OverlayPalette::BIZA);
        assert_eq!(OverlayPalette::parse("bta6"), OverlayPalette::BIZA);
        assert_eq!(OverlayPalette::parse("ember"), OverlayPalette::EMBER);
        assert_eq!(OverlayPalette::parse("paper"), OverlayPalette::PAPER);
        assert_eq!(OverlayPalette::parse("ink"), OverlayPalette::INK);
        assert_eq!(OverlayPalette::parse("unknown"), OverlayPalette::BIZA);

        let custom = OverlayPalette::parse("obsidian;accent=#ff5500;bg=#101010;ok=#00ff88");
        assert_eq!(custom.bg, [0x10, 0x10, 0x10]);
        assert_eq!(custom.accent, [0xff, 0x55, 0x00]);
        assert_eq!(custom.ok, [0x00, 0xff, 0x88]);
        assert_eq!(custom.fg, OverlayPalette::OBSIDIAN.fg);
    }
}
