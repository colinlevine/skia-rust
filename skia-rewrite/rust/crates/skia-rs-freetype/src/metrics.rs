#![forbid(unsafe_code)]

//! Font metrics (`generateFontMetrics`), advanced typeface metrics
//! (`onGetAdvancedMetrics`), UPEM lookup, font format classification, and SFNT
//! standard-header checks matching `src/ports/SkFontHost_FreeType.cpp`.

use crate::flags::{FT_FACE_FLAG_MULTIPLE_MASTERS, FT_FACE_FLAG_SCALABLE, FT_FACE_FLAG_SVG};
use skia_rs_sfnt::ot_utils::{
    FS_TYPE_BITMAP_BIT, FS_TYPE_NO_SUBSETTING_BIT, FS_TYPE_RESTRICTED_BIT,
};

// ============================================================================
// SkFontMetrics flags (matching include/core/SkFontMetrics.h)
// ============================================================================

pub const FONT_METRICS_UNDERLINE_THICKNESS_VALID: u32 = 1 << 0;
pub const FONT_METRICS_UNDERLINE_POSITION_VALID: u32 = 1 << 1;
pub const FONT_METRICS_STRIKEOUT_THICKNESS_VALID: u32 = 1 << 2;
pub const FONT_METRICS_STRIKEOUT_POSITION_VALID: u32 = 1 << 3;
pub const FONT_METRICS_BOUNDS_INVALID: u32 = 1 << 4;

// ============================================================================
// SkAdvancedTypefaceMetrics constants (matching src/core/SkAdvancedTypefaceMetrics.h)
// ============================================================================

pub const ADV_FONT_TYPE_TYPE1: u8 = 0;
pub const ADV_FONT_TYPE_TYPE1_CID: u8 = 1;
pub const ADV_FONT_TYPE_CFF: u8 = 2;
pub const ADV_FONT_TYPE_TRUETYPE: u8 = 3;
pub const ADV_FONT_TYPE_OTHER: u8 = 4;

pub const ADV_FONT_FLAG_VARIABLE: u8 = 1 << 0;
pub const ADV_FONT_FLAG_NOT_EMBEDDABLE: u8 = 1 << 1;
pub const ADV_FONT_FLAG_NOT_SUBSETTABLE: u8 = 1 << 2;
pub const ADV_FONT_FLAG_ALT_DATA_FORMAT: u8 = 1 << 3;

pub const ADV_STYLE_FIXED_PITCH: u32 = 0x0000_0001;
pub const ADV_STYLE_SERIF: u32 = 0x0000_0002;
pub const ADV_STYLE_SCRIPT: u32 = 0x0000_0008;
pub const ADV_STYLE_ITALIC: u32 = 0x0000_0040;

pub const FT_FSTYPE_RESTRICTED_LICENSE_EMBEDDING: u16 = FS_TYPE_RESTRICTED_BIT;
pub const FT_FSTYPE_NO_SUBSETTING: u16 = FS_TYPE_NO_SUBSETTING_BIT;
pub const FT_FSTYPE_BITMAP_EMBEDDING_ONLY: u16 = FS_TYPE_BITMAP_BIT;

/// Exact match for `SkTypeface_FreeType::GetUnitsPerEm`.
#[inline]
pub fn compute_units_per_em(face_upem: u16, head_table_upem: Option<u16>) -> i32 {
    if face_upem != 0 {
        face_upem as i32
    } else {
        head_table_upem.unwrap_or(0) as i32
    }
}

/// Exact match for `canEmbed(FT_Face)`.
#[inline]
pub fn can_embed(fs_type: u16) -> bool {
    (fs_type & (FT_FSTYPE_RESTRICTED_LICENSE_EMBEDDING | FT_FSTYPE_BITMAP_EMBEDDING_ONLY)) == 0
}

/// Exact match for `canSubset(FT_Face)`.
#[inline]
pub fn can_subset(fs_type: u16) -> bool {
    (fs_type & FT_FSTYPE_NO_SUBSETTING) == 0
}

/// Exact match for `get_font_type(FT_Face)`.
pub fn classify_font_type(x11_font_format: Option<&str>) -> u8 {
    match x11_font_format {
        Some("Type 1") => ADV_FONT_TYPE_TYPE1,
        Some("CID Type 1") => ADV_FONT_TYPE_TYPE1_CID,
        Some("CFF") => ADV_FONT_TYPE_CFF,
        Some("TrueType") => ADV_FONT_TYPE_TRUETYPE,
        _ => ADV_FONT_TYPE_OTHER,
    }
}

/// Exact match for `is_opentype_font_data_standard_format` header magic check.
/// Accepts standard TrueType (`\0\1\0\0`), Mac TrueType (`true`), PostScript (`typ1`),
/// OpenType CFF (`OTTO`), and TrueType Collection (`ttcf`).
#[inline]
pub fn is_standard_opentype_header(header: [u8; 4]) -> bool {
    matches!(
        &header,
        [0x00, 0x01, 0x00, 0x00] | b"true" | b"typ1" | b"OTTO" | b"ttcf"
    )
}

/// Computes `SkAdvancedTypefaceMetrics::fFlags` matching `onGetAdvancedMetrics`.
#[inline]
pub fn compute_advanced_metrics_flags(
    has_multiple_masters: bool,
    fs_type: u16,
    font_type: u8,
    is_standard_ot_data: bool,
) -> u8 {
    let mut flags = 0u8;
    if has_multiple_masters {
        flags |= ADV_FONT_FLAG_VARIABLE;
    }
    if !can_embed(fs_type) {
        flags |= ADV_FONT_FLAG_NOT_EMBEDDABLE;
    }
    if !can_subset(fs_type) {
        flags |= ADV_FONT_FLAG_NOT_SUBSETTABLE;
    }
    if (font_type == ADV_FONT_TYPE_TRUETYPE || font_type == ADV_FONT_TYPE_CFF)
        && !is_standard_ot_data
    {
        flags |= ADV_FONT_FLAG_ALT_DATA_FORMAT;
    }
    flags
}

/// Computes `SkAdvancedTypefaceMetrics::fStyle` matching `onGetAdvancedMetrics`.
#[inline]
pub fn compute_advanced_metrics_style(
    is_fixed_width: bool,
    is_italic: bool,
    pclt_serif_style: Option<u8>,
) -> u32 {
    let mut style = 0u32;
    if is_fixed_width {
        style |= ADV_STYLE_FIXED_PITCH;
    }
    if is_italic {
        style |= ADV_STYLE_ITALIC;
    }
    if let Some(raw) = pclt_serif_style {
        let serif = raw & 0x3F;
        if (2..=6).contains(&serif) {
            style |= ADV_STYLE_SERIF;
        } else if (9..=12).contains(&serif) {
            style |= ADV_STYLE_SCRIPT;
        }
    }
    style
}

#[derive(Copy, Clone, Debug, Default)]
pub struct Os2MetricsInfo {
    pub version: u16,
    pub x_avg_char_width: i16,
    pub y_strikeout_size: i16,
    pub y_strikeout_position: i16,
    pub fs_selection: u16,
    pub s_typo_ascender: i16,
    pub s_typo_descender: i16,
    pub s_typo_line_gap: i16,
    pub s_x_height: i16,
    pub s_cap_height: i16,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct BitmapStrikeMetricsInfo {
    pub x_ppem: u16,
    pub y_ppem: u16,
    pub ascender: i64,
    pub descender: i64,
    pub height: i64,
    pub strike_width: i16,
    pub post_underline_thickness: Option<i16>,
    pub post_underline_position: Option<i16>,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct FontMetricsInput {
    pub face_flags: i64,
    pub upem: i32,
    pub scale_y: f32,
    pub ascender: i16,
    pub descender: i16,
    pub height: i16,
    pub bbox_x_min: i64,
    pub bbox_y_min: i64,
    pub bbox_x_max: i64,
    pub bbox_y_max: i64,
    pub underline_position: i16,
    pub underline_thickness: i16,
    pub os2: Option<Os2MetricsInfo>,
    pub cbox_x_ymax: Option<i64>,
    pub cbox_h_ymax: Option<i64>,
    pub bitmap_strike: Option<BitmapStrikeMetricsInfo>,
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FontMetricsOutput {
    pub flags: u32,
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
    pub avg_char_width: f32,
    pub max_char_width: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub underline_thickness: f32,
    pub underline_position: f32,
    pub strikeout_thickness: f32,
    pub strikeout_position: f32,
}

/// Exact port of `SkScalerContext_FreeType::generateFontMetrics` (lines 1672-1810).
pub fn compute_font_metrics(input: &FontMetricsInput) -> FontMetricsOutput {
    let mut flags = 0u32;
    let upem = input.upem as f32;
    let scale_y = input.scale_y;

    let mut x_height = 0.0_f32;
    let mut avg_char_width = 0.0_f32;
    let mut cap_height = 0.0_f32;
    let mut strikeout_thickness = 0.0_f32;
    let mut strikeout_position = 0.0_f32;

    if let Some(os2) = input.os2 {
        x_height = (os2.s_x_height as f32) / upem * scale_y;
        avg_char_width = (os2.x_avg_char_width as f32) / upem;
        strikeout_thickness = (os2.y_strikeout_size as f32) / upem;
        strikeout_position = -(os2.y_strikeout_position as f32) / upem;
        flags |= FONT_METRICS_STRIKEOUT_THICKNESS_VALID | FONT_METRICS_STRIKEOUT_POSITION_VALID;
        if os2.version != 0xFFFF && os2.version >= 2 {
            cap_height = (os2.s_cap_height as f32) / upem * scale_y;
        }
    }

    let ascent: f32;
    let descent: f32;
    let mut leading: f32;
    let xmin: f32;
    let xmax: f32;
    let ymin: f32;
    let ymax: f32;
    let mut underline_thickness: f32;
    let mut underline_position: f32;

    if (input.face_flags & FT_FACE_FLAG_SCALABLE) != 0 {
        const USE_TYPO_METRICS_MASK: u16 = 1 << 7;
        if let Some(os2) = input
            .os2
            .filter(|o| o.version != 0xFFFF && (o.fs_selection & USE_TYPO_METRICS_MASK) != 0)
        {
            ascent = -(os2.s_typo_ascender as f32) / upem;
            descent = -(os2.s_typo_descender as f32) / upem;
            leading = (os2.s_typo_line_gap as f32) / upem;
        } else {
            ascent = -(input.ascender as f32) / upem;
            descent = -(input.descender as f32) / upem;
            let raw_leading =
                (input.height as i32) + ((input.descender as i32) - (input.ascender as i32));
            leading = (raw_leading as f32) / upem;
        }
        xmin = (input.bbox_x_min as f32) / upem;
        xmax = (input.bbox_x_max as f32) / upem;
        ymin = -(input.bbox_y_min as f32) / upem;
        ymax = -(input.bbox_y_max as f32) / upem;
        underline_thickness = (input.underline_thickness as f32) / upem;
        let ul_pos_raw = (input.underline_position as i32) + (input.underline_thickness as i32) / 2;
        underline_position = -(ul_pos_raw as f32) / upem;

        flags |= FONT_METRICS_UNDERLINE_THICKNESS_VALID | FONT_METRICS_UNDERLINE_POSITION_VALID;

        if x_height == 0.0 {
            if let Some(y_max) = input.cbox_x_ymax {
                x_height = (y_max as f32) / 64.0_f32;
            }
        }
        if cap_height == 0.0 {
            if let Some(y_max) = input.cbox_h_ymax {
                cap_height = (y_max as f32) / 64.0_f32;
            }
        }
    } else if let Some(bs) = input.bitmap_strike {
        let xppem = bs.x_ppem as f32;
        let yppem = bs.y_ppem as f32;
        ascent = -(bs.ascender as f32) / (yppem * 64.0_f32);
        descent = -(bs.descender as f32) / (yppem * 64.0_f32);
        leading = ((bs.height as f32) / (yppem * 64.0_f32)) + ascent - descent;

        xmin = 0.0;
        xmax = (bs.strike_width as f32) / xppem;
        ymin = descent;
        ymax = ascent;
        flags |= FONT_METRICS_BOUNDS_INVALID;

        underline_thickness = 0.0;
        underline_position = 0.0;
        flags &= !(FONT_METRICS_UNDERLINE_THICKNESS_VALID | FONT_METRICS_UNDERLINE_POSITION_VALID);

        if let (Some(ut), Some(up)) = (bs.post_underline_thickness, bs.post_underline_position) {
            underline_thickness = (ut as f32) / upem;
            underline_position = -(up as f32) / upem;
            flags |= FONT_METRICS_UNDERLINE_THICKNESS_VALID | FONT_METRICS_UNDERLINE_POSITION_VALID;
        }
    } else {
        return FontMetricsOutput::default();
    }

    if x_height == 0.0 {
        x_height = -ascent * scale_y;
    }
    if avg_char_width == 0.0 {
        avg_char_width = xmax - xmin;
    }
    if cap_height == 0.0 {
        cap_height = -ascent * scale_y;
    }

    if leading < 0.0 {
        leading = 0.0;
    }

    let x_min_scaled = xmin * scale_y;
    let x_max_scaled = xmax * scale_y;

    if (input.face_flags & (FT_FACE_FLAG_MULTIPLE_MASTERS | FT_FACE_FLAG_SVG)) != 0 {
        flags |= FONT_METRICS_BOUNDS_INVALID;
    }

    FontMetricsOutput {
        flags,
        top: ymax * scale_y,
        ascent: ascent * scale_y,
        descent: descent * scale_y,
        bottom: ymin * scale_y,
        leading: leading * scale_y,
        avg_char_width: avg_char_width * scale_y,
        max_char_width: x_max_scaled - x_min_scaled,
        x_min: x_min_scaled,
        x_max: x_max_scaled,
        x_height,
        cap_height,
        underline_thickness: underline_thickness * scale_y,
        underline_position: underline_position * scale_y,
        strikeout_thickness: strikeout_thickness * scale_y,
        strikeout_position: strikeout_position * scale_y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalable_font_metrics_hhea_and_typo() {
        let mut inp = FontMetricsInput {
            face_flags: FT_FACE_FLAG_SCALABLE,
            upem: 1000,
            scale_y: 20.0,
            ascender: 800,
            descender: -200,
            height: 1100,
            bbox_x_min: -100,
            bbox_y_min: -250,
            bbox_x_max: 900,
            bbox_y_max: 950,
            underline_position: -100,
            underline_thickness: 50,
            os2: Some(Os2MetricsInfo {
                version: 4,
                x_avg_char_width: 500,
                y_strikeout_size: 50,
                y_strikeout_position: 300,
                fs_selection: 0,
                s_typo_ascender: 750,
                s_typo_descender: -250,
                s_typo_line_gap: 200,
                s_x_height: 500,
                s_cap_height: 700,
            }),
            ..Default::default()
        };
        let out = compute_font_metrics(&inp);
        assert_eq!(out.ascent, -16.0);
        assert_eq!(out.descent, 4.0);
        assert_eq!(out.leading, 2.0);
        assert_eq!(out.top, -19.0);
        assert_eq!(out.bottom, 5.0);
        assert_eq!(out.x_height, 10.0);
        assert_eq!(out.cap_height, 14.0);
        assert_eq!(out.underline_thickness, 1.0);
        assert_eq!(out.underline_position, 1.5);
        assert_eq!(out.strikeout_thickness, 1.0);
        assert_eq!(out.strikeout_position, -6.0);
        assert_eq!(out.flags & FONT_METRICS_BOUNDS_INVALID, 0);

        // Enable UseTypoMetrics bit (1 << 7) + variable font flag
        inp.os2.as_mut().unwrap().fs_selection = 1 << 7;
        inp.face_flags |= FT_FACE_FLAG_MULTIPLE_MASTERS;
        let out2 = compute_font_metrics(&inp);
        assert_eq!(out2.ascent, -15.0);
        assert_eq!(out2.descent, 5.0);
        assert_eq!(out2.leading, 4.0);
        assert_ne!(out2.flags & FONT_METRICS_BOUNDS_INVALID, 0);
    }

    #[test]
    fn standard_ot_header_and_font_type_classification() {
        assert!(is_standard_opentype_header([0, 1, 0, 0]));
        assert!(is_standard_opentype_header(*b"OTTO"));
        assert!(is_standard_opentype_header(*b"ttcf"));
        assert!(is_standard_opentype_header(*b"true"));
        assert!(is_standard_opentype_header(*b"typ1"));
        assert!(!is_standard_opentype_header(*b"wOFF"));
        assert!(!is_standard_opentype_header(*b"wOF2"));

        assert_eq!(classify_font_type(Some("TrueType")), ADV_FONT_TYPE_TRUETYPE);
        assert_eq!(classify_font_type(Some("CFF")), ADV_FONT_TYPE_CFF);
        assert_eq!(classify_font_type(Some("Type 1")), ADV_FONT_TYPE_TYPE1);
        assert_eq!(
            classify_font_type(Some("CID Type 1")),
            ADV_FONT_TYPE_TYPE1_CID
        );
        assert_eq!(classify_font_type(Some("BDF")), ADV_FONT_TYPE_OTHER);
        assert_eq!(classify_font_type(None), ADV_FONT_TYPE_OTHER);
    }

    #[test]
    fn bitmap_strike_metrics_and_cbox_fallback() {
        let bm_inp = FontMetricsInput {
            face_flags: 0, // bitmap-only
            upem: 1000,
            scale_y: 16.0,
            bitmap_strike: Some(BitmapStrikeMetricsInfo {
                x_ppem: 16,
                y_ppem: 16,
                ascender: 12 * 64,
                descender: -4 * 64,
                height: 18 * 64,
                strike_width: 12,
                post_underline_thickness: Some(50),
                post_underline_position: Some(-100),
            }),
            ..Default::default()
        };
        let out = compute_font_metrics(&bm_inp);
        assert_eq!(out.ascent, -12.0);
        assert_eq!(out.descent, 4.0);
        assert_eq!(out.leading, 2.0);
        assert_eq!(out.x_max, 12.0);
        assert_eq!(out.underline_thickness, 0.8);
        assert_eq!(out.underline_position, 1.6);
        assert_ne!(out.flags & FONT_METRICS_BOUNDS_INVALID, 0);
        assert_ne!(out.flags & FONT_METRICS_UNDERLINE_THICKNESS_VALID, 0);

        // Scalable without OS/2 uses CBox for 'x' and 'H' and clamps negative leading.
        let sc_inp = FontMetricsInput {
            face_flags: FT_FACE_FLAG_SCALABLE,
            upem: 1000,
            scale_y: 10.0,
            ascender: 900,
            descender: -200,
            height: 1000, // 1000 + (-200 - 900) = -100 -> clamped to 0
            cbox_x_ymax: Some(5 * 64),
            cbox_h_ymax: Some(7 * 64),
            ..Default::default()
        };
        let sc_out = compute_font_metrics(&sc_inp);
        assert_eq!(sc_out.leading, 0.0);
        assert_eq!(sc_out.x_height, 5.0);
        assert_eq!(sc_out.cap_height, 7.0);

        assert_eq!(compute_units_per_em(0, Some(2048)), 2048);
        assert_eq!(compute_units_per_em(1000, Some(2048)), 1000);
        assert_eq!(
            compute_advanced_metrics_style(true, true, Some(4)),
            ADV_STYLE_FIXED_PITCH | ADV_STYLE_ITALIC | ADV_STYLE_SERIF
        );
        assert_eq!(
            compute_advanced_metrics_style(false, false, Some(10)),
            ADV_STYLE_SCRIPT
        );
    }
}
