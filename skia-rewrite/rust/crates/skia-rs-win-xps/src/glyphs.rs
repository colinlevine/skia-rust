//! XPS glyph run layout, centem offset calculation, text transform/clip planning,
//! TTC header detection, and post-subsetting TTC/SFNT binary rewriting.

use crate::types::{
    matrix_as_xps_affine, matrix_is_translate_only, XpsMatrix, XpsPoint, XpsStyleSimulation,
};

/// Size of `SkTTCFHeader` in bytes (`ttcTag[4] + version[4] + numOffsets[4] = 12`).
pub const TTCF_HEADER_SIZE: usize = 12;

/// Size of `SkSFNTHeader` in bytes (`12`).
pub const SFNT_HEADER_SIZE: usize = 12;

/// Size of `SkSFNTHeader::TableDirectoryEntry` in bytes (`tag + checksum + offset + length = 16`).
pub const SFNT_TABLE_ENTRY_SIZE: usize = 16;

/// Big-endian TTC tag `"ttcf"`.
pub const TTCF_TAG: [u8; 4] = *b"ttcf";

/// Big-endian TTC version 1.0 (`0x00010000`).
pub const TTCF_VERSION_1: [u8; 4] = [0x00, 0x01, 0x00, 0x00];

/// Positioned glyph entry matching Win32 `XPS_GLYPH_INDEX`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsGlyphIndex {
    pub index: u16,
    pub advance_width: f32,
    pub horizontal_offset: f32,
    pub vertical_offset: f32,
}

/// Transform and clipping plan for `SkXPSDevice::AddGlyphs`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsAddGlyphsPlan {
    pub origin: XpsPoint,
    pub use_canvas_for_clip: bool,
    pub has_affine_transform: bool,
    pub affine_transform: XpsMatrix,
    pub pass_transform_to_brush: bool,
}

/// Computes the adjusted origin, optional affine transform, and clip-canvas strategy for `AddGlyphs`.
///
/// Mirrors `SkXPSDevice::AddGlyphs` lines 1795-1832:
/// - If `transform` is translate-only: shifts `origin` by `(tx, ty)`, `use_canvas_for_clip = false`,
///   and passes `&transform` to `createXpsBrush`.
/// - Else if `transform` is affine: sets local transform on `IXpsOMGlyphs`, wraps in a glyph canvas
///   for clipping (`use_canvas_for_clip = true`), and passes `nullptr` to `createXpsBrush`.
/// - Else (perspective): `use_canvas_for_clip = false`, `has_affine_transform = false`.
pub fn plan_add_glyphs(origin: XpsPoint, transform: &[f32; 9]) -> XpsAddGlyphsPlan {
    if matrix_is_translate_only(transform) {
        XpsAddGlyphsPlan {
            origin: XpsPoint::new(origin.x + transform[2], origin.y + transform[5]),
            use_canvas_for_clip: false,
            has_affine_transform: false,
            affine_transform: XpsMatrix::identity(),
            pass_transform_to_brush: true,
        }
    } else if let Some(affine) = matrix_as_xps_affine(transform) {
        XpsAddGlyphsPlan {
            origin,
            use_canvas_for_clip: true,
            has_affine_transform: true,
            affine_transform: affine,
            pass_transform_to_brush: false,
        }
    } else {
        XpsAddGlyphsPlan {
            origin,
            use_canvas_for_clip: false,
            has_affine_transform: false,
            affine_transform: XpsMatrix::identity(),
            pass_transform_to_brush: true,
        }
    }
}

/// Converts a Skia glyph run `(glyph_ids, positions)` into XPS centem-scaled `XpsGlyphIndex`
/// entries (XPS Spec 5.1.3: hundredths of the font em size).
///
/// Filters out any glyph ID `>= num_font_glyphs`, matching `SkXPSDevice::onDrawGlyphRunList`.
pub fn layout_glyph_run(
    glyph_ids: &[u16],
    positions_xy: &[f32],
    num_font_glyphs: usize,
    font_size: f32,
) -> Vec<XpsGlyphIndex> {
    if glyph_ids.is_empty() || font_size <= 0.0 || !font_size.is_finite() {
        return Vec::new();
    }
    let count = glyph_ids.len().min(positions_xy.len() / 2);
    let centem_per_unit = 100.0 / font_size;
    let mut out = Vec::with_capacity(count);

    for i in 0..count {
        let gid = glyph_ids[i];
        if (gid as usize) >= num_font_glyphs {
            continue;
        }
        let px = positions_xy[i * 2];
        let py = positions_xy[i * 2 + 1];
        out.push(XpsGlyphIndex {
            index: gid,
            advance_width: 0.0,
            horizontal_offset: px * centem_per_unit,
            vertical_offset: py * -centem_per_unit,
        });
    }
    out
}

/// Computes XPS style simulation flags from fake-bold / fake-italic attributes.
pub fn compute_style_simulation(fake_bold: bool, fake_italic: bool) -> XpsStyleSimulation {
    match (fake_bold, fake_italic) {
        (false, false) => XpsStyleSimulation::None,
        (true, false) => XpsStyleSimulation::Bold,
        (false, true) => XpsStyleSimulation::Italic,
        (true, true) => XpsStyleSimulation::BoldItalic,
    }
}

/// Computes the XPS `BidiLevel` attribute (`0` for LTR, `1` for RTL per XPS Spec 5.1.2).
#[inline]
pub fn compute_bidi_level(is_rtl: bool) -> u32 {
    if is_rtl {
        1
    } else {
        0
    }
}

/// Returns `true` if `font_data` begins with a valid TrueType Collection (`"ttcf"`) header.
///
/// Mirrors `SkXPSDevice::CreateTypefaceUse`:
/// `data && len >= sizeof(SkTTCFHeader) && header->ttcTag == SkTTCFHeader::TAG`.
pub fn is_ttc_font_data(font_data: &[u8]) -> bool {
    font_data.len() >= TTCF_HEADER_SIZE && font_data[0..4] == TTCF_TAG
}

/// Returns the normalized TTC index stored on `TypefaceUse` (`ttc_index` if TTC, `-1` otherwise).
#[inline]
pub fn normalize_ttc_index(font_data: &[u8], raw_ttc_index: i32) -> i32 {
    if is_ttc_font_data(font_data) {
        raw_ttc_index
    } else {
        -1
    }
}

/// Returns `true` if `CreateFontPackage` needs `TTFCFP_FLAGS_TTC` (`ttc_index + 1 > 0`).
#[inline]
pub fn subset_needs_ttc_flag(ttc_index: i32) -> bool {
    ttc_index.saturating_add(1) > 0
}

/// Post-processes a `CreateFontPackage` subsetted SFNT buffer, wrapping it in a TTC v1 header
/// and fixing up SFNT table directory offsets if `ttc_index + 1 > 0`.
///
/// Exact safe-Rust port of `subset_typeface` (`SkXPSDevice.cpp:377-409`).
/// Returns `None` if `ttc_index >= 0` and the SFNT header/table directory is truncated.
pub fn finalize_subset_font_package(subset_sfnt: &[u8], ttc_index: i32) -> Option<Vec<u8>> {
    let ttc_count = ttc_index.saturating_add(1);
    if ttc_count <= 0 {
        return Some(subset_sfnt.to_vec());
    }

    if subset_sfnt.len() < SFNT_HEADER_SIZE {
        return None;
    }

    let num_tables = u16::from_be_bytes([subset_sfnt[4], subset_sfnt[5]]) as usize;
    let table_dir_end = SFNT_HEADER_SIZE.checked_add(num_tables.checked_mul(SFNT_TABLE_ENTRY_SIZE)?)?;
    if subset_sfnt.len() < table_dir_end {
        return None;
    }

    let ttc_count_usize = ttc_count as usize;
    let extra = TTCF_HEADER_SIZE.checked_add(ttc_count_usize.checked_mul(4)?)?;
    let total_len = extra.checked_add(subset_sfnt.len())?;
    let extra_u32 = u32::try_from(extra).ok()?;

    let mut out = Vec::with_capacity(total_len);
    // Write SkTTCFHeader
    out.extend_from_slice(&TTCF_TAG);
    out.extend_from_slice(&TTCF_VERSION_1);
    out.extend_from_slice(&(ttc_count as u32).to_be_bytes());
    // Write offset table (all pointing to the single subsetted SFNT at offset `extra`)
    for _ in 0..ttc_count_usize {
        out.extend_from_slice(&extra_u32.to_be_bytes());
    }
    // Copy SFNT payload
    out.extend_from_slice(subset_sfnt);

    // Fix up SFNT table directory offsets (+= extra)
    for i in 0..num_tables {
        let off_pos = extra + SFNT_HEADER_SIZE + i * SFNT_TABLE_ENTRY_SIZE + 8;
        let orig_off = u32::from_be_bytes([
            out[off_pos],
            out[off_pos + 1],
            out[off_pos + 2],
            out[off_pos + 3],
        ]);
        let new_off = orig_off.wrapping_add(extra_u32);
        out[off_pos..off_pos + 4].copy_from_slice(&new_off.to_be_bytes());
    }

    Some(out)
}

/// Pure-Rust glyph-usage bitset tracking which glyph IDs of a typeface are referenced on pages.
#[derive(Clone, Debug)]
pub struct XpsGlyphUsageSet {
    num_glyphs: usize,
    words: Vec<u64>,
}

impl XpsGlyphUsageSet {
    pub fn new(num_glyphs: usize) -> Self {
        let word_count = (num_glyphs + 63) / 64;
        Self {
            num_glyphs,
            words: vec![0u64; word_count],
        }
    }

    pub fn num_glyphs(&self) -> usize {
        self.num_glyphs
    }

    pub fn mark_used(&mut self, glyph_id: u16) -> bool {
        let idx = glyph_id as usize;
        if idx >= self.num_glyphs {
            return false;
        }
        self.words[idx / 64] |= 1u64 << (idx % 64);
        true
    }

    pub fn is_used(&self, glyph_id: u16) -> bool {
        let idx = glyph_id as usize;
        if idx >= self.num_glyphs {
            return false;
        }
        (self.words[idx / 64] & (1u64 << (idx % 64))) != 0
    }

    /// Collects all marked glyph IDs in ascending order (for `CreateFontPackage` keep-list).
    pub fn used_glyph_ids(&self) -> Vec<u16> {
        let mut out = Vec::new();
        for (word_idx, &word) in self.words.iter().enumerate() {
            let mut w = word;
            while w != 0 {
                let tz = w.trailing_zeros() as usize;
                let gid = word_idx * 64 + tz;
                if gid < self.num_glyphs && gid <= u16::MAX as usize {
                    out.push(gid as u16);
                }
                w &= w - 1;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_run_centem_conversion_and_bounds_filter() {
        let gids = [10u16, 500, 25];
        let pos = [12.0f32, 24.0, 30.0, 40.0, 6.0, -12.0];
        // font_size = 12.0 -> centem_per_unit = 100/12
        let run = layout_glyph_run(&gids, &pos, 256, 12.0);
        assert_eq!(run.len(), 2);
        assert_eq!(run[0].index, 10);
        assert_eq!(run[0].advance_width, 0.0);
        assert!((run[0].horizontal_offset - 100.0).abs() < 1e-4);
        assert!((run[0].vertical_offset - (-200.0)).abs() < 1e-4);

        assert_eq!(run[1].index, 25);
        assert!((run[1].horizontal_offset - 50.0).abs() < 1e-4);
        assert!((run[1].vertical_offset - 100.0).abs() < 1e-4);
    }

    #[test]
    fn add_glyphs_translate_vs_affine_vs_perspective() {
        let origin = XpsPoint::new(10.0, 20.0);

        let trans = [1.0, 0.0, 5.0, 0.0, 1.0, -3.0, 0.0, 0.0, 1.0];
        let p_trans = plan_add_glyphs(origin, &trans);
        assert_eq!(p_trans.origin, XpsPoint::new(15.0, 17.0));
        assert!(!p_trans.use_canvas_for_clip);
        assert!(!p_trans.has_affine_transform);
        assert!(p_trans.pass_transform_to_brush);

        let scale = [2.0, 0.0, 5.0, 0.0, 2.0, -3.0, 0.0, 0.0, 1.0];
        let p_scale = plan_add_glyphs(origin, &scale);
        assert_eq!(p_scale.origin, origin);
        assert!(p_scale.use_canvas_for_clip);
        assert!(p_scale.has_affine_transform);
        assert!(!p_scale.pass_transform_to_brush);
        assert_eq!(p_scale.affine_transform.m11, 2.0);

        let persp = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.01, 0.0, 1.0];
        let p_persp = plan_add_glyphs(origin, &persp);
        assert!(!p_persp.use_canvas_for_clip);
        assert!(!p_persp.has_affine_transform);
    }

    #[test]
    fn ttc_detection_and_subset_sfnt_rewriting() {
        let mut fake_ttc = vec![0u8; 16];
        fake_ttc[0..4].copy_from_slice(b"ttcf");
        assert!(is_ttc_font_data(&fake_ttc));
        assert_eq!(normalize_ttc_index(&fake_ttc, 2), 2);
        assert!(!is_ttc_font_data(b"\x00\x01\x00\x00short"));
        assert_eq!(normalize_ttc_index(b"\x00\x01\x00\x000123456789", 2), -1);

        // Construct a minimal SFNT with 2 table directory entries (12 + 2*16 + 8 = 52 bytes)
        let mut sfnt = vec![0u8; 52];
        // sfntVersion = 0x00010000, numTables = 2
        sfnt[1] = 1;
        sfnt[4..6].copy_from_slice(&2u16.to_be_bytes());
        // Table 0: tag="head", offset=44
        sfnt[12..16].copy_from_slice(b"head");
        sfnt[20..24].copy_from_slice(&44u32.to_be_bytes());
        // Table 1: tag="glyf", offset=48
        sfnt[28..32].copy_from_slice(b"glyf");
        sfnt[36..40].copy_from_slice(&48u32.to_be_bytes());

        // Non-TTC (ttc_index = -1): returns exact copy
        let plain = finalize_subset_font_package(&sfnt, -1).unwrap();
        assert_eq!(plain, sfnt);
        assert!(!subset_needs_ttc_flag(-1));

        // TTC index 1 -> ttc_count = 2 -> extra = 12 + 2*4 = 20 bytes
        assert!(subset_needs_ttc_flag(1));
        let wrapped = finalize_subset_font_package(&sfnt, 1).unwrap();
        assert_eq!(wrapped.len(), 20 + sfnt.len());
        assert_eq!(&wrapped[0..4], b"ttcf");
        assert_eq!(&wrapped[4..8], &[0x00, 0x01, 0x00, 0x00]);
        assert_eq!(u32::from_be_bytes(wrapped[8..12].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(wrapped[12..16].try_into().unwrap()), 20);
        assert_eq!(u32::from_be_bytes(wrapped[16..20].try_into().unwrap()), 20);

        // Check adjusted table offsets: 44 + 20 = 64, 48 + 20 = 68
        let off0 = u32::from_be_bytes(wrapped[20 + 20..20 + 24].try_into().unwrap());
        let off1 = u32::from_be_bytes(wrapped[20 + 36..20 + 40].try_into().unwrap());
        assert_eq!(off0, 64);
        assert_eq!(off1, 68);
    }

    #[test]
    fn glyph_usage_set_tracks_and_sorts() {
        let mut set = XpsGlyphUsageSet::new(150);
        assert!(set.mark_used(100));
        assert!(set.mark_used(3));
        assert!(set.mark_used(64));
        assert!(!set.mark_used(150));
        assert!(set.is_used(64));
        assert!(!set.is_used(65));
        assert_eq!(set.used_glyph_ids(), vec![3, 64, 100]);
    }

    #[test]
    fn style_simulation_and_bidi() {
        assert_eq!(compute_style_simulation(false, false), XpsStyleSimulation::None);
        assert_eq!(compute_style_simulation(true, false), XpsStyleSimulation::Bold);
        assert_eq!(compute_style_simulation(false, true), XpsStyleSimulation::Italic);
        assert_eq!(compute_style_simulation(true, true), XpsStyleSimulation::BoldItalic);
        assert_eq!(compute_bidi_level(false), 0);
        assert_eq!(compute_bidi_level(true), 1);
    }

    #[test]
    fn truncated_sfnt_and_invalid_font_size_handled_safely() {
        assert!(finalize_subset_font_package(&[0u8; 4], 0).is_none());
        // SFNT header claiming 10 tables but only 12 bytes long
        let mut bad = [0u8; 12];
        bad[4..6].copy_from_slice(&10u16.to_be_bytes());
        assert!(finalize_subset_font_package(&bad, 0).is_none());

        // Zero / negative / NaN font size yields empty run
        assert!(layout_glyph_run(&[1], &[0.0, 0.0], 10, 0.0).is_empty());
        assert!(layout_glyph_run(&[1], &[0.0, 0.0], 10, -12.0).is_empty());
        assert!(layout_glyph_run(&[1], &[0.0, 0.0], 10, f32::NAN).is_empty());
    }
}
