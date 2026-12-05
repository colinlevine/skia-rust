//! Safe Rust port of core logic from `src/pdf/SkPDFFont.cpp` and `src/pdf/SkPDFSubsetFont.cpp`.
//!
//! Handles font type classification, single-byte glyph encoding/ranges,
//! FontDescriptor metric scaling & flags, Type3 glyph charproc stream formatting,
//! monochrome glyph mask unpacking, and HarfBuzz subsetter configuration logic.

use std::fmt::Write as _;

use crate::cid_widths::from_font_units;
use crate::utils;

/// PDF FontDescriptor Symbolic flag (PDF 1.4 spec, section 5.7.1).
pub const PDF_SYMBOLIC_FLAG: i32 = 4;

/// Discriminants matching `SkAdvancedTypefaceMetrics::FontType`.
pub const FONT_TYPE_TYPE1: u8 = 0;
pub const FONT_TYPE_TYPE1_CID: u8 = 1;
pub const FONT_TYPE_CFF: u8 = 2;
pub const FONT_TYPE_TRUETYPE: u8 = 3;
pub const FONT_TYPE_OTHER: u8 = 4;

/// Bitflags matching `SkAdvancedTypefaceMetrics::FontFlags`.
pub const FONT_FLAG_VARIABLE: u8 = 1 << 0;
pub const FONT_FLAG_NOT_EMBEDDABLE: u8 = 1 << 1;
pub const FONT_FLAG_NOT_SUBSETTABLE: u8 = 1 << 2;
pub const FONT_FLAG_ALT_DATA_FORMAT: u8 = 1 << 3;

/// HarfBuzz subset flags matching `hb-subset.h`.
pub const HB_SUBSET_FLAG_RETAIN_GIDS: u32 = 0x0000_0002;
pub const HB_SUBSET_FLAG_NOTDEF_OUTLINE: u32 = 0x0000_0040;

#[inline]
pub fn can_embed(metrics_flags: u8) -> bool {
    (metrics_flags & FONT_FLAG_NOT_EMBEDDABLE) == 0
}

#[inline]
pub fn can_subset(metrics_flags: u8) -> bool {
    (metrics_flags & FONT_FLAG_NOT_SUBSETTABLE) == 0
}

#[inline]
pub fn is_multi_byte(font_type: u8) -> bool {
    matches!(font_type, FONT_TYPE_TYPE1_CID | FONT_TYPE_TRUETYPE | FONT_TYPE_CFF)
}

#[inline]
pub fn scale_from_font_units(val: i16, em_size: u16) -> f32 {
    from_font_units(val as f32, em_size)
}

/// Exact port of `SkPDFFont::FontType`.
pub fn resolve_font_type(
    metrics_flags: u8,
    metrics_font_type: u8,
    has_mask_filter: bool,
    can_subset_table_based: bool,
) -> u8 {
    if (metrics_flags & FONT_FLAG_VARIABLE) != 0
        || ((metrics_flags & FONT_FLAG_ALT_DATA_FORMAT) != 0 && !can_subset_table_based)
        || (metrics_flags & FONT_FLAG_NOT_EMBEDDABLE) != 0
        || metrics_font_type == FONT_TYPE_CFF
        || has_mask_filter
    {
        FONT_TYPE_OTHER
    } else {
        metrics_font_type
    }
}

/// Exact port of `first_nonzero_glyph_for_single_byte_encoding`.
#[inline]
pub fn first_nonzero_glyph_for_single_byte_encoding(gid: u16) -> u16 {
    if gid != 0 {
        gid - (gid - 1) % 255
    } else {
        1
    }
}

/// Result of resolving which `SkPDFFont` bucket a glyph belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontResourceRange {
    pub effective_type: u8,
    pub subset_code: u16,
    pub first_nonzero_glyph: u16,
    pub last_glyph: u16,
}

/// Exact port of `SkPDFStrike::getFontResource` classification & range logic.
pub fn compute_font_resource_range(
    base_font_type: u8,
    glyph_is_empty: bool,
    glyph_has_unmodified_path: bool,
    gid: u16,
    typeface_glyph_count: i32,
) -> FontResourceRange {
    let effective_type = if !(glyph_is_empty || glyph_has_unmodified_path) {
        FONT_TYPE_OTHER
    } else {
        base_font_type
    };
    let multibyte = is_multi_byte(effective_type);
    let subset_code = if multibyte {
        0
    } else {
        first_nonzero_glyph_for_single_byte_encoding(gid)
    };
    let mut last_glyph = (typeface_glyph_count - 1).clamp(0, u16::MAX as i32) as u16;
    let first_nonzero_glyph = if multibyte {
        1
    } else {
        last_glyph = (last_glyph as i32).min(254 + (subset_code as i32)) as u16;
        subset_code
    };
    FontResourceRange {
        effective_type,
        subset_code,
        first_nonzero_glyph,
        last_glyph,
    }
}

/// Scaled values for `SkPDFFont::PopulateCommonFontDescriptor`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CommonFontDescriptorMetrics {
    pub flags: u32,
    pub ascent: f32,
    pub descent: f32,
    pub stem_v: f32,
    pub cap_height: f32,
    pub italic_angle: i16,
    pub bbox_left: f32,
    pub bbox_bottom: f32,
    pub bbox_right: f32,
    pub bbox_top: f32,
    pub has_missing_width: bool,
    pub missing_width: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn compute_common_font_descriptor(
    style_flags: u32,
    ascent: i16,
    descent: i16,
    stem_v: i16,
    cap_height: i16,
    italic_angle: i16,
    bbox_left: i32,
    bbox_top: i32,
    bbox_right: i32,
    bbox_bottom: i32,
    em_size: u16,
    default_width: i16,
) -> CommonFontDescriptorMetrics {
    CommonFontDescriptorMetrics {
        flags: style_flags | (PDF_SYMBOLIC_FLAG as u32),
        ascent: scale_from_font_units(ascent, em_size),
        descent: scale_from_font_units(descent, em_size),
        stem_v: scale_from_font_units(stem_v, em_size),
        cap_height: scale_from_font_units(cap_height, em_size),
        italic_angle,
        bbox_left: scale_from_font_units(bbox_left as i16, em_size),
        bbox_bottom: scale_from_font_units(bbox_bottom as i16, em_size),
        bbox_right: scale_from_font_units(bbox_right as i16, em_size),
        bbox_top: scale_from_font_units(bbox_top as i16, em_size),
        has_missing_width: default_width > 0,
        missing_width: if default_width > 0 {
            scale_from_font_units(default_width, em_size)
        } else {
            0.0
        },
    }
}

/// PDF32000 FontStretch name for `SkFontStyle::width()` (`1..=9`).
pub fn type3_stretch_name(font_style_width: i32) -> &'static str {
    const STRETCH_NAMES: [&str; 9] = [
        "UltraCondensed",
        "ExtraCondensed",
        "Condensed",
        "SemiCondensed",
        "Normal",
        "SemiExpanded",
        "Expanded",
        "ExtraExpanded",
        "UltraExpanded",
    ];
    let idx = (font_style_width - 1).clamp(0, 8) as usize;
    STRETCH_NAMES[idx]
}

/// PDF32000 FontWeight (`100..=900`) from `SkFontStyle::weight()`.
#[inline]
pub fn type3_font_weight(font_style_weight: i32) -> i32 {
    let w = (font_style_weight + 50) / 100;
    w.clamp(1, 9) * 100
}

/// Formats Type3 glyph character name (`g%X`, e.g. `g0`, `g2A`).
pub fn type3_char_name(gid: u16) -> String {
    let mut s = String::with_capacity(6);
    let _ = write!(&mut s, "g{:X}", gid);
    s
}

/// Formats `setGlyphWidthAndBoundingBox`: `"{width} 0 {l} {t} {r} {b} d1\n"`.
pub fn format_glyph_width_and_bbox(
    width: f32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    out: &mut Vec<u8>,
) {
    utils::append_scalar(width, out);
    let mut tmp = String::with_capacity(48);
    let _ = write!(&mut tmp, " 0 {} {} {} {} d1\n", left, top, right, bottom);
    out.extend_from_slice(tmp.as_bytes());
}

/// Formats the Type3 CharProc stream for a drawable glyph.
pub fn format_type3_drawable_charproc(advance_x: f32, char_name: &str, out: &mut Vec<u8>) {
    utils::append_scalar(advance_x, out);
    out.extend_from_slice(b" 0 d0\n1 0 0 1 0 0 cm\n/X");
    out.extend_from_slice(char_name.as_bytes());
    out.extend_from_slice(b" Do\n");
}

/// Formats the Type3 CharProc stream for a non-Gray8 (color/ARGB32) bitmap glyph.
#[allow(clippy::too_many_arguments)]
pub fn format_type3_color_bitmap_charproc(
    advance_x: f32,
    img_width: i32,
    img_height: i32,
    offset_x: i32,
    offset_y: i32,
    bitmap_scale: f32,
    char_name: &str,
    out: &mut Vec<u8>,
) {
    utils::append_scalar(advance_x, out);
    out.extend_from_slice(b" 0 d0\n");
    utils::append_scalar((img_width as f32) * bitmap_scale, out);
    out.extend_from_slice(b" 0 0 ");
    utils::append_scalar((-img_height as f32) * bitmap_scale, out);
    out.push(b' ');
    utils::append_scalar((offset_x as f32) * bitmap_scale, out);
    out.push(b' ');
    utils::append_scalar(((img_height + offset_y) as f32) * bitmap_scale, out);
    out.extend_from_slice(b" cm\n/X");
    out.extend_from_slice(char_name.as_bytes());
    out.extend_from_slice(b" Do\n");
}

/// Formats the Type3 CharProc stream for a Gray8 (mask) bitmap glyph.
#[allow(clippy::too_many_arguments)]
pub fn format_type3_gray_bitmap_charproc(
    advance_x: f32,
    box_left: i32,
    box_top: i32,
    box_right: i32,
    box_bottom: i32,
    bitmap_scale: f32,
    offset_x: i32,
    offset_y: i32,
    smask_gs_ref: i32,
    img_width: i32,
    img_height: i32,
    out: &mut Vec<u8>,
) {
    format_glyph_width_and_bbox(advance_x, box_left, box_top, box_right, box_bottom, out);
    utils::append_scalar(bitmap_scale, out);
    out.extend_from_slice(b" 0 0 ");
    utils::append_scalar(bitmap_scale, out);
    out.push(b' ');
    utils::append_scalar((offset_x as f32) * bitmap_scale, out);
    out.push(b' ');
    utils::append_scalar((offset_y as f32) * bitmap_scale, out);
    out.extend_from_slice(b" cm\n");
    utils::apply_graphic_state(smask_gs_ref, out);
    utils::append_rectangle(0.0, 0.0, img_width as f32, img_height as f32, out);
    utils::paint_path(0, 0, out);
}

/// Unpacks a 1-bit `SkMask::kBW_Format` bitmap into an 8-bit `kGray_8` buffer
/// matching `to_image` in `SkPDFFont.cpp` lines 606-614 identically.
pub fn expand_bw_mask_to_gray8(
    src: &[u8],
    width: usize,
    height: usize,
    src_row_bytes: usize,
) -> Vec<u8> {
    let mut dst = vec![0u8; width * height];
    for y in 0..height {
        let row_src = y * src_row_bytes;
        let row_dst = y * width;
        let mut x8 = 0usize;
        while x8 < width {
            let v = src[row_src + (x8 >> 3)];
            let e = (x8 + 8).min(width);
            for x in x8..e {
                dst[row_dst + x] = if ((v >> (x & 0x7)) & 0x1) != 0 {
                    0xFF
                } else {
                    0x00
                };
            }
            x8 += 8;
        }
    }
    dst
}

/// Returns whether HarfBuzz version `(major, minor, micro)` supports table-based
/// font subsetting (`>= 4.4.0`), matching `SkPDFCanSubsetTableBasedFonts`.
#[inline]
pub fn can_subset_table_based_version(major: u32, minor: u32, micro: u32) -> bool {
    (major, minor, micro) >= (4, 4, 0)
}

/// Computes the HarfBuzz subset input flags (`HB_SUBSET_FLAGS_RETAIN_GIDS` plus
/// optional `HB_SUBSET_FLAGS_NOTDEF_OUTLINE`), matching `make_subset` in `SkPDFSubsetFont.cpp`.
#[inline]
pub fn harfbuzz_subset_flags(retain_zero_glyph: bool) -> u32 {
    let mut flags = HB_SUBSET_FLAG_RETAIN_GIDS;
    if retain_zero_glyph {
        flags |= HB_SUBSET_FLAG_NOTDEF_OUTLINE;
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_font_type_resolution() {
        assert_eq!(
            resolve_font_type(0, FONT_TYPE_TRUETYPE, false, true),
            FONT_TYPE_TRUETYPE
        );
        // Variable font forces Type3
        assert_eq!(
            resolve_font_type(FONT_FLAG_VARIABLE, FONT_TYPE_TRUETYPE, false, true),
            FONT_TYPE_OTHER
        );
        // Alt data format allowed if table-based subsetting is available
        assert_eq!(
            resolve_font_type(FONT_FLAG_ALT_DATA_FORMAT, FONT_TYPE_TRUETYPE, false, true),
            FONT_TYPE_TRUETYPE
        );
        assert_eq!(
            resolve_font_type(FONT_FLAG_ALT_DATA_FORMAT, FONT_TYPE_TRUETYPE, false, false),
            FONT_TYPE_OTHER
        );
        // CFF forces Type3
        assert_eq!(
            resolve_font_type(0, FONT_TYPE_CFF, false, true),
            FONT_TYPE_OTHER
        );
        // Mask filter forces Type3
        assert_eq!(
            resolve_font_type(0, FONT_TYPE_TRUETYPE, true, true),
            FONT_TYPE_OTHER
        );
    }

    #[test]
    fn test_single_byte_glyph_ranges() {
        assert_eq!(first_nonzero_glyph_for_single_byte_encoding(0), 1);
        assert_eq!(first_nonzero_glyph_for_single_byte_encoding(1), 1);
        assert_eq!(first_nonzero_glyph_for_single_byte_encoding(255), 1);
        assert_eq!(first_nonzero_glyph_for_single_byte_encoding(256), 256);
        assert_eq!(first_nonzero_glyph_for_single_byte_encoding(510), 256);
        assert_eq!(first_nonzero_glyph_for_single_byte_encoding(511), 511);

        let r = compute_font_resource_range(FONT_TYPE_TYPE1, true, false, 300, 1000);
        assert_eq!(r.effective_type, FONT_TYPE_TYPE1);
        assert_eq!(r.subset_code, 256);
        assert_eq!(r.first_nonzero_glyph, 256);
        assert_eq!(r.last_glyph, 510);

        let r_mb = compute_font_resource_range(FONT_TYPE_TRUETYPE, false, true, 300, 1000);
        assert_eq!(r_mb.effective_type, FONT_TYPE_TRUETYPE);
        assert_eq!(r_mb.subset_code, 0);
        assert_eq!(r_mb.first_nonzero_glyph, 1);
        assert_eq!(r_mb.last_glyph, 999);
    }

    #[test]
    fn test_type3_charprocs_and_mask() {
        let mut out = Vec::new();
        format_glyph_width_and_bbox(500.0, -10, -20, 490, 700, &mut out);
        assert_eq!(out, b"500 0 -10 -20 490 700 d1\n");

        out.clear();
        format_type3_drawable_charproc(600.0, "g2A", &mut out);
        assert_eq!(out, b"600 0 d0\n1 0 0 1 0 0 cm\n/Xg2A Do\n");

        assert_eq!(type3_stretch_name(5), "Normal");
        assert_eq!(type3_font_weight(400), 400);
        assert_eq!(type3_font_weight(50), 100);
        assert_eq!(type3_font_weight(950), 900);
        assert_eq!(type3_char_name(0x2A), "g2A");

        let bw = [0b1010_0101u8];
        let gray = expand_bw_mask_to_gray8(&bw, 8, 1, 1);
        assert_eq!(gray, vec![0xFF, 0x00, 0xFF, 0x00, 0x00, 0xFF, 0x00, 0xFF]);

        assert!(can_subset_table_based_version(4, 4, 0));
        assert!(!can_subset_table_based_version(4, 3, 9));
        assert_eq!(harfbuzz_subset_flags(false), HB_SUBSET_FLAG_RETAIN_GIDS);
        assert_eq!(
            harfbuzz_subset_flags(true),
            HB_SUBSET_FLAG_RETAIN_GIDS | HB_SUBSET_FLAG_NOTDEF_OUTLINE
        );
    }
}
