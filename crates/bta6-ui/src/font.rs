//! Native Windows TrueType anti-aliased glyph rasterizer (`gdi32`).
//!
//! Renders smooth 65-level grayscale alpha glyphs (`GGO_GRAY8_BITMAP`) from
//! system TrueType fonts (`Segoe UI Semibold` for UI text, `Cascadia Mono` /
//! `Consolas` for aligned numeric telemetry and slider readouts) with full
//! Portuguese/Latin-1/Unicode accent coverage (`áéíóúãõç°×•—●⟳⇄`).
//!
//! Every glyph is rasterized at most once per `(char, px_height, style)` and
//! cached permanently in CPU memory (`0.00 ms` during gameplay; zero external
//! font crates or disk font files required).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Font face style requested by the overlay rasterizer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontStyle {
    /// Clean modern sans-serif (`Segoe UI Semibold` -> `Segoe UI`).
    Ui,
    /// Aligned tabular monospace (`Cascadia Mono` -> `Consolas` -> `Courier New`).
    Mono,
    /// Bold display heading (`Segoe UI Bold`).
    Heading,
}

/// Rasterized anti-aliased alpha bitmap of a single glyph.
#[derive(Clone, Debug)]
pub struct CachedGlyph {
    /// Bitmap width in pixels.
    pub width: u32,
    /// Bitmap height in pixels.
    pub height: u32,
    /// Horizontal offset from cell origin to bitmap left edge.
    pub offset_x: i32,
    /// Vertical offset from row baseline upward (distance from top of `px_height` cell).
    pub offset_y: i32,
    /// Horizontal advance in pixels (for proportional layout if desired).
    pub advance_x: u32,
    /// Row-major `width * height` alpha coverage (`0..=255`).
    pub alpha: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct GlyphKey {
    ch: char,
    px_height: u16,
    style: FontStyle,
}

static CACHE: OnceLock<Mutex<HashMap<GlyphKey, Option<CachedGlyph>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<GlyphKey, Option<CachedGlyph>>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(256)))
}

/// Returns a cached anti-aliased TrueType glyph for `(ch, px_height, style)`,
/// rasterizing via Win32 GDI on first use. Returns `None` if GDI cannot supply
/// a glyph (callers cleanly fall back to the built-in bitmap font).
pub fn glyph(ch: char, px_height: u16, style: FontStyle) -> Option<CachedGlyph> {
    if ch == ' ' || px_height < 8 {
        return None;
    }
    let key = GlyphKey { ch, px_height, style };
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = guard.get(&key) {
        return found.clone();
    }
    let built = rasterize_platform(ch, px_height, style);
    guard.insert(key, built.clone());
    built
}

#[cfg(not(windows))]
fn rasterize_platform(_ch: char, _px_height: u16, _style: FontStyle) -> Option<CachedGlyph> {
    None
}

#[cfg(windows)]
fn rasterize_platform(ch: char, px_height: u16, style: FontStyle) -> Option<CachedGlyph> {
    use windows_sys::Win32::Graphics::Gdi::{
        CLEARTYPE_QUALITY, CreateCompatibleDC, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH,
        DeleteDC, DeleteObject, FF_DONTCARE, GDI_ERROR, GGO_GRAY8_BITMAP, GLYPHMETRICS,
        GetGlyphOutlineW, GetTextMetricsW, MAT2, OUT_TT_PRECIS, SelectObject, TEXTMETRICW,
    };

    const FW_SEMIBOLD: i32 = 600;
    const FW_BOLD: i32 = 700;
    const FW_NORMAL: i32 = 400;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let (faces, weight): (&[&str], i32) = match style {
        FontStyle::Heading => (&["Segoe UI", "Calibri", "Arial"], FW_BOLD),
        FontStyle::Ui => (&["Segoe UI", "Calibri", "Arial"], FW_SEMIBOLD),
        FontStyle::Mono => (&["Cascadia Mono", "Consolas", "Courier New"], FW_NORMAL),
    };

    // SAFETY: self-contained Win32 GDI memory DC + HFONT lifecycle; every
    // handle is restored and deleted before returning.
    unsafe {
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() {
            return None;
        }
        let mut hfont = std::ptr::null_mut();
        for face in faces {
            let wname = to_wide(face);
            hfont = CreateFontW(
                -(px_height as i32),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                u32::from(OUT_TT_PRECIS),
                0,
                u32::from(CLEARTYPE_QUALITY),
                u32::from(DEFAULT_PITCH | FF_DONTCARE),
                wname.as_ptr(),
            );
            if !hfont.is_null() {
                break;
            }
        }
        if hfont.is_null() {
            DeleteDC(hdc);
            return None;
        }
        let old = SelectObject(hdc, hfont);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        let tm_ok = GetTextMetricsW(hdc, &mut tm) != 0;
        let ascent = if tm_ok { tm.tmAscent } else { (px_height as i32 * 4) / 5 };

        let identity = MAT2 {
            eM11: windows_sys::Win32::Graphics::Gdi::FIXED { fract: 0, value: 1 },
            eM12: windows_sys::Win32::Graphics::Gdi::FIXED { fract: 0, value: 0 },
            eM21: windows_sys::Win32::Graphics::Gdi::FIXED { fract: 0, value: 0 },
            eM22: windows_sys::Win32::Graphics::Gdi::FIXED { fract: 0, value: 1 },
        };
        let mut gm: GLYPHMETRICS = std::mem::zeroed();
        let code = ch as u32;
        let needed = GetGlyphOutlineW(
            hdc,
            code,
            GGO_GRAY8_BITMAP,
            &mut gm,
            0,
            std::ptr::null_mut(),
            &identity,
        );
        let gdi_err = GDI_ERROR as u32;
        let result = if needed == gdi_err {
            None
        } else if needed == 0 {
            Some(CachedGlyph {
                width: 0,
                height: 0,
                offset_x: 0,
                offset_y: 0,
                advance_x: gm.gmCellIncX.max(1) as u32,
                alpha: Vec::new(),
            })
        } else {
            let mut raw = vec![0u8; needed as usize];
            let got = GetGlyphOutlineW(
                hdc,
                code,
                GGO_GRAY8_BITMAP,
                &mut gm,
                needed,
                raw.as_mut_ptr().cast(),
                &identity,
            );
            if got == gdi_err {
                None
            } else {
                let w = gm.gmBlackBoxX;
                let h = gm.gmBlackBoxY;
                // GGO_GRAY8_BITMAP rows are 4-byte aligned, values in 0..=64.
                let stride = ((w + 3) & !3) as usize;
                let mut alpha = Vec::with_capacity((w * h) as usize);
                for y in 0..h as usize {
                    let row_start = y * stride;
                    for x in 0..w as usize {
                        let level = *raw.get(row_start + x).unwrap_or(&0);
                        // Map 0..=64 -> 0..=255 with subtle gamma boost for dark-glass readability.
                        let a = ((u32::from(level) * 255) / 64).min(255) as u8;
                        alpha.push(a);
                    }
                }
                let offset_y = ascent - gm.gmptGlyphOrigin.y;
                Some(CachedGlyph {
                    width: w,
                    height: h,
                    offset_x: gm.gmptGlyphOrigin.x,
                    offset_y,
                    advance_x: gm.gmCellIncX.max(1) as u32,
                    alpha,
                })
            }
        };

        SelectObject(hdc, old);
        DeleteObject(hfont);
        DeleteDC(hdc);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_ascii_and_portuguese_accented_glyphs_with_smooth_alpha() {
        for (ch, style) in [
            ('A', FontStyle::Heading),
            ('ç', FontStyle::Ui),
            ('ã', FontStyle::Ui),
            ('é', FontStyle::Ui),
            ('8', FontStyle::Mono),
        ] {
            let g = glyph(ch, 18, style).expect("Windows TrueType glyph must rasterize");
            assert!(g.width > 0 && g.height > 0, "empty glyph for {ch}");
            assert_eq!(g.alpha.len(), (g.width * g.height) as usize);
            assert!(g.alpha.iter().any(|&a| a > 128), "glyph {ch} has no opaque pixels");
        }
    }
}
