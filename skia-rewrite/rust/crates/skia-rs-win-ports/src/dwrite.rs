//! DirectWrite FontMgr & Typeface logic: style mapping, variation axis resolution,
//! simulation filtering & distance tables, CPAL palette resolution, scaler rec filtering,
//! and OpenType advanced metrics parsing.
//!
//! Ports logic from:
//! - `src/ports/SkFontMgr_win_dw.cpp`
//! - `src/ports/SkTypeface_win_dw.cpp`

use crate::gdi_font::{
    ADV_STYLE_FIXED_PITCH, ADV_STYLE_ITALIC, ADV_STYLE_SCRIPT, ADV_STYLE_SERIF,
    FLAG_EMBOLDEN, FLAG_FORCE_AUTOHINTING, FLAG_GEN_A8_FROM_LCD, FLAG_LCD_VERTICAL,
    SK_HINTING_NONE, SK_HINTING_NORMAL, SK_MASK_A8,
};

// DirectWrite enum constants
pub const DWRITE_FONT_WEIGHT_REGULAR: i32 = 400;

pub const DWRITE_FONT_STYLE_NORMAL: i32 = 0;
pub const DWRITE_FONT_STYLE_OBLIQUE: i32 = 1;
pub const DWRITE_FONT_STYLE_ITALIC: i32 = 2;

pub const DWRITE_FONT_SIMULATIONS_NONE: u32 = 0x0000;
pub const DWRITE_FONT_SIMULATIONS_BOLD: u32 = 0x0001;
pub const DWRITE_FONT_SIMULATIONS_OBLIQUE: u32 = 0x0002;
pub const DWRITE_DEFAULT_SIMULATIONS: u32 =
    DWRITE_FONT_SIMULATIONS_BOLD | DWRITE_FONT_SIMULATIONS_OBLIQUE;

pub const DWRITE_FONT_AXIS_ATTRIBUTES_VARIABLE: u32 = 0x0001;
pub const DWRITE_FONT_AXIS_ATTRIBUTES_HIDDEN: u32 = 0x0002;

// Little-endian DWRITE_FONT_AXIS_TAG values (`DWRITE_MAKE_OPENTYPE_TAG`)
pub const DWRITE_AXIS_TAG_WEIGHT: u32 = u32::from_le_bytes(*b"wght");
pub const DWRITE_AXIS_TAG_WIDTH: u32 = u32::from_le_bytes(*b"wdth");
pub const DWRITE_AXIS_TAG_SLANT: u32 = u32::from_le_bytes(*b"slnt");
pub const DWRITE_AXIS_TAG_ITALIC: u32 = u32::from_le_bytes(*b"ital");

// `DWRITE_FONT_FACE_TYPE` constants
pub const DWRITE_FACE_TYPE_CFF: u32 = 0;
pub const DWRITE_FACE_TYPE_TRUETYPE: u32 = 1;
pub const DWRITE_FACE_TYPE_OPENTYPE_COLLECTION: u32 = 2;
pub const DWRITE_FACE_TYPE_TRUETYPE_COLLECTION: u32 = 2; // alias in DirectWrite

// `SkFontStyle::Slant` constants
pub const SK_SLANT_UPRIGHT: i32 = 0;
pub const SK_SLANT_ITALIC: i32 = 1;
pub const SK_SLANT_OBLIQUE: i32 = 2;

// `SkAdvancedTypefaceMetrics::FontType` constants
pub const ADV_FONT_TYPE_CFF: u8 = 2;
pub const ADV_FONT_TYPE_TRUETYPE: u8 = 3;
pub const ADV_FONT_TYPE_OTHER: u8 = 4;
pub const ADV_FLAG_VARIABLE: u8 = 1 << 0;

/// Raw DirectWrite style triple `(DWRITE_FONT_WEIGHT, DWRITE_FONT_STRETCH, DWRITE_FONT_STYLE)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DWriteStyleRaw {
    pub weight: i32,
    pub stretch: i32,
    pub style: i32,
}

/// Converts `SkFontStyle(weight, width, slant)` to `DWriteStyle`.
pub fn sk_font_style_to_dwrite(weight: i32, width: i32, slant: i32) -> DWriteStyleRaw {
    let style = match slant {
        SK_SLANT_UPRIGHT => DWRITE_FONT_STYLE_NORMAL,
        SK_SLANT_ITALIC => DWRITE_FONT_STYLE_ITALIC,
        SK_SLANT_OBLIQUE => DWRITE_FONT_STYLE_OBLIQUE,
        _ => DWRITE_FONT_STYLE_NORMAL,
    };
    DWriteStyleRaw {
        weight,
        stretch: width,
        style,
    }
}

/// Exact port of `SkFontDescriptor::SkFontStyleWidthForWidthAxisValue`.
///
/// Piecewise linear interpolation of OpenType `wdth` percentage to `OS/2::usWidthClass` `[1..=9]`.
pub fn font_style_width_for_width_axis_value(width: f32) -> i32 {
    const WIDTHS: [f32; 9] = [50.0, 62.5, 75.0, 87.5, 100.0, 112.5, 125.0, 150.0, 200.0];
    const US_WIDTHS: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];

    if width <= WIDTHS[0] {
        return 1;
    }
    if width >= WIDTHS[8] {
        return 9;
    }
    for i in 0..8 {
        if width <= WIDTHS[i + 1] {
            let t = (width - WIDTHS[i]) / (WIDTHS[i + 1] - WIDTHS[i]);
            let val = US_WIDTHS[i] + t * (US_WIDTHS[i + 1] - US_WIDTHS[i]);
            return (val + 0.5).floor() as i32;
        }
    }
    9
}

/// Converts DirectWrite weight/stretch/style + optional variable axis values to
/// `(weight, width, slant)` for `SkFontStyle`.
///
/// Exact port of `DWriteFontTypeface::GetStyle`.
pub fn dwrite_to_sk_font_style(
    mut weight: i32,
    mut width: i32,
    dw_style: i32,
    variation_axes: &[(u32, f32)],
) -> (i32, i32, i32) {
    let mut slant = match dw_style {
        DWRITE_FONT_STYLE_NORMAL => SK_SLANT_UPRIGHT,
        DWRITE_FONT_STYLE_OBLIQUE => SK_SLANT_OBLIQUE,
        DWRITE_FONT_STYLE_ITALIC => SK_SLANT_ITALIC,
        _ => SK_SLANT_UPRIGHT,
    };

    for &(axis_tag, value) in variation_axes {
        if axis_tag == DWRITE_AXIS_TAG_WEIGHT {
            weight = value as i32;
        }
        if axis_tag == DWRITE_AXIS_TAG_WIDTH {
            width = font_style_width_for_width_axis_value(value);
        }
        if axis_tag == DWRITE_AXIS_TAG_SLANT && slant != SK_SLANT_ITALIC {
            slant = if value == 0.0 {
                SK_SLANT_UPRIGHT
            } else {
                SK_SLANT_OBLIQUE
            };
        }
    }

    (weight, width, slant)
}

/// Swaps a 4-byte OpenType axis/table tag between Skia big-endian and DirectWrite little-endian.
#[inline]
pub fn swap_ot_tag(tag: u32) -> u32 {
    tag.swap_bytes()
}

/// Converts Skia big-endian `(axis, value)` model coordinates to DirectWrite little-endian
/// `(axis_tag, value)` pairs and detects whether `ital > 0.5` was requested.
pub fn convert_request_model_to_dwrite(model: &[(u32, f32)]) -> (Vec<(u32, f32)>, bool) {
    let mut out = Vec::with_capacity(model.len());
    let mut italic_requested = false;
    for &(axis, value) in model {
        let dw_tag = swap_ot_tag(axis);
        if dw_tag == DWRITE_AXIS_TAG_ITALIC {
            italic_requested = 0.5 < value;
        }
        out.push((dw_tag, value));
    }
    (out, italic_requested)
}

/// Merges requested variation coordinates (Skia big-endian tags) into DirectWrite axis values
/// (little-endian tags).
///
/// When `last_wins` is true (matching both `onMakeClone` forward loop and
/// `apply_fontargument_variation` reverse loop), the last matching coordinate wins.
pub fn merge_variation_axes(base_dw_axes: &mut [(u32, f32)], req_sk_coords: &[(u32, f32)]) {
    for (dw_tag, val) in base_dw_axes.iter_mut() {
        let sk_tag = swap_ot_tag(*dw_tag);
        for &(req_axis, req_val) in req_sk_coords.iter().rev() {
            if sk_tag == req_axis {
                *val = req_val;
                break;
            }
        }
    }
}

/// Returns `true` if `actual` simulations are a subset of `allowed`.
#[inline]
pub fn has_only_allowed_simulations(actual: u32, allowed: u32) -> bool {
    (actual & !allowed) == 0
}

/// Computes allowed `DWRITE_FONT_SIMULATIONS` bitmask from tri-state options
/// (`-1` = unspecified, `0` = false, `1` = true).
pub fn compute_allowed_simulations(bold_opt: i8, oblique_opt: i8, default_val: bool) -> u32 {
    let mut sims = DWRITE_FONT_SIMULATIONS_NONE;
    let allow_bold = match bold_opt {
        0 => false,
        1 => true,
        _ => default_val,
    };
    let allow_oblique = match oblique_opt {
        0 => false,
        1 => true,
        _ => default_val,
    };
    if allow_bold {
        sims |= DWRITE_FONT_SIMULATIONS_BOLD;
    }
    if allow_oblique {
        sims |= DWRITE_FONT_SIMULATIONS_OBLIQUE;
    }
    sims
}

/// Applies optional synthetic bold/oblique overrides to an existing `DWRITE_FONT_SIMULATIONS`.
pub fn apply_simulation_overrides(original: u32, bold_opt: i8, oblique_opt: i8) -> u32 {
    let mut sims = original;
    match bold_opt {
        1 => sims |= DWRITE_FONT_SIMULATIONS_BOLD,
        0 => sims &= !DWRITE_FONT_SIMULATIONS_BOLD,
        _ => {}
    }
    match oblique_opt {
        1 => sims |= DWRITE_FONT_SIMULATIONS_OBLIQUE,
        0 => sims &= !DWRITE_FONT_SIMULATIONS_OBLIQUE,
        _ => {}
    }
    sims
}

/// Computes whether `fallback1` needs to recreate the font face with adjusted simulations.
///
/// Returns `(needs_recreate, final_simulations)`.
pub fn compute_fallback1_simulations(
    actual_simulations: u32,
    allowed_simulations: u32,
    dw_style: i32,
    italic_requested: bool,
) -> (bool, u32) {
    let remove_simulations = !has_only_allowed_simulations(actual_simulations, allowed_simulations);
    let synthetic_oblique_allowed = (allowed_simulations & DWRITE_FONT_SIMULATIONS_OBLIQUE) != 0;
    let is_normal_style = dw_style == DWRITE_FONT_STYLE_NORMAL;
    let add_oblique_simulation = italic_requested && is_normal_style && synthetic_oblique_allowed;

    if !remove_simulations && !add_oblique_simulation {
        return (false, actual_simulations);
    }

    let final_sims = (actual_simulations & allowed_simulations)
        | if add_oblique_simulation {
            DWRITE_FONT_SIMULATIONS_OBLIQUE
        } else {
            DWRITE_FONT_SIMULATIONS_NONE
        };
    (true, final_sims)
}

/// Determines the next retry `(weight, slant)` for DirectWrite simulation-stripping loops
/// (`FirstMatchingFontWithoutSimulations` and `SkFontMgr_DirectWrite::fallback`).
///
/// Returns `None` when the current match should be accepted, or `Some((next_weight, next_slant))`.
pub fn next_simulation_retry_style(
    weight: i32,
    slant: i32,
    actual_simulations: u32,
    allowed_simulations: u32,
    has_bitmap_strikes: bool,
) -> Option<(i32, i32)> {
    if has_only_allowed_simulations(actual_simulations, allowed_simulations)
        || (weight == DWRITE_FONT_WEIGHT_REGULAR && slant == DWRITE_FONT_STYLE_NORMAL)
        || has_bitmap_strikes
    {
        return None;
    }
    if (actual_simulations & DWRITE_FONT_SIMULATIONS_BOLD) != 0
        && weight != DWRITE_FONT_WEIGHT_REGULAR
    {
        return Some((DWRITE_FONT_WEIGHT_REGULAR, slant));
    }
    if (actual_simulations & DWRITE_FONT_SIMULATIONS_OBLIQUE) != 0
        && slant != DWRITE_FONT_STYLE_NORMAL
    {
        return Some((weight, DWRITE_FONT_STYLE_NORMAL));
    }
    None
}

/// Exact 9×4 simulation distance lookup table from `DWriteFontTypeface::MakeFromStream`.
///
/// `bold_opt` and `oblique_opt`: `-1` = don't care, `0` = false, `1` = true.
pub fn simulation_distance(bold_opt: i8, oblique_opt: i8, actual_simulations: u32) -> u8 {
    const TABLE: [[u8; 4]; 9] = [
        // R\A  ob oB Ob OB
        [0, 1, 2, 3], // --
        [0, 1, 2, 3], // -b
        [2, 0, 3, 1], // -B
        [0, 1, 2, 3], // o-
        [0, 1, 2, 3], // ob
        [1, 0, 3, 2], // oB
        [2, 3, 0, 1], // O-
        [2, 3, 0, 1], // Ob
        [3, 2, 1, 0], // OB
    ];
    let mut idx = 0usize;
    match bold_opt {
        0 => idx += 1,
        1 => idx += 2,
        _ => {}
    }
    match oblique_opt {
        0 => idx += 3,
        1 => idx += 6,
        _ => {}
    }
    TABLE[idx][(actual_simulations & 0x3) as usize]
}

/// Selects valid base palette index per CSS Fonts 4 (out of range falls back to 0).
pub fn resolve_base_palette_index(requested_index: i32, dw_palette_count: u32) -> u32 {
    if requested_index >= 0 && (requested_index as u32) < dw_palette_count {
        requested_index as u32
    } else {
        0
    }
}

/// Resolves DirectWrite `DWRITE_COLOR_F` entries + Skia palette overrides into both
/// `SkColor` (`0xAARRGGBB`) and updated `DWRITE_COLOR_F` (`[r, g, b, a]`) arrays.
pub fn resolve_palette_entries(
    base_dw_entries: &[[f32; 4]],
    overrides: &[(u16, u32)],
) -> (Vec<u32>, Vec<[f32; 4]>) {
    let count = base_dw_entries.len();
    let mut sk_palette = Vec::with_capacity(count);
    let mut dw_palette = Vec::with_capacity(count);

    for &[r, g, b, a] in base_dw_entries {
        let ia = (a * 255.0).round().clamp(0.0, 255.0) as u32;
        let ir = (r * 255.0).round().clamp(0.0, 255.0) as u32;
        let ig = (g * 255.0).round().clamp(0.0, 255.0) as u32;
        let ib = (b * 255.0).round().clamp(0.0, 255.0) as u32;
        sk_palette.push((ia << 24) | (ir << 16) | (ig << 8) | ib);
        dw_palette.push([r, g, b, a]);
    }

    for &(idx, color) in overrides {
        let i = idx as usize;
        if i < count {
            sk_palette[i] = color;
            let a = ((color >> 24) & 0xFF) as f32 * (1.0 / 255.0);
            let r = ((color >> 16) & 0xFF) as f32 * (1.0 / 255.0);
            let g = ((color >> 8) & 0xFF) as f32 * (1.0 / 255.0);
            let b = (color & 0xFF) as f32 * (1.0 / 255.0);
            dw_palette[i] = [r, g, b, a];
        }
    }

    (sk_palette, dw_palette)
}

/// Filters `SkScalerContextRec` fields for `DWriteFontTypeface::onFilterRec`.
///
/// Returns `(mask_format, flags, hinting)`.
pub fn filter_dwrite_rec(
    mut mask_format: u8,
    mut flags: u32,
    hinting: u8,
    has_factory2_and_face2: bool,
) -> (u8, u32, u8) {
    if (flags & FLAG_LCD_VERTICAL) != 0 {
        mask_format = SK_MASK_A8;
        flags |= FLAG_GEN_A8_FROM_LCD;
    }

    let unsupported = FLAG_FORCE_AUTOHINTING | FLAG_EMBOLDEN | FLAG_LCD_VERTICAL;
    flags &= !unsupported;

    let out_hinting = if hinting != SK_HINTING_NONE || !has_factory2_and_face2 {
        SK_HINTING_NORMAL
    } else {
        SK_HINTING_NONE
    };

    (mask_format, flags, out_hinting)
}

/// Returns `true` if `DWRITE_FONT_FACE_TYPE` is SFNT-based (CFF, TrueType, or Collection).
pub fn is_sfnt_face_type(face_type: u32) -> bool {
    matches!(
        face_type,
        DWRITE_FACE_TYPE_CFF | DWRITE_FACE_TYPE_TRUETYPE | DWRITE_FACE_TYPE_TRUETYPE_COLLECTION
    )
}

/// Computes safe `(offset, size)` slice for `DWriteFontTypeface::onGetTableData`.
pub fn clamp_table_slice(table_size: usize, offset: usize, length: usize) -> Option<usize> {
    if offset > table_size {
        return None;
    }
    Some(length.min(table_size - offset))
}

/// Parsed OpenType advanced metrics for `DWriteFontTypeface::onGetAdvancedMetrics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DWriteAdvancedMetrics {
    pub font_type: u8,
    pub is_supported_sfnt: bool,
    pub flags: u8,
    pub style: u32,
    pub italic_angle: i16,
    pub bbox_left: i32,
    pub bbox_top: i32,
    pub bbox_right: i32,
    pub bbox_bottom: i32,
    pub os2_fs_type_be: u16,
    pub has_ot_tables: bool,
}

/// Maps `DWRITE_FONT_FACE_TYPE` + simulations + raw OpenType tables (`head`, `post`, `hhea`, `OS/2`)
/// into `DWriteAdvancedMetrics`.
pub fn compute_dwrite_advanced_metrics(
    face_type: u32,
    simulations: u32,
    head: Option<&[u8]>,
    post: Option<&[u8]>,
    hhea: Option<&[u8]>,
    os2: Option<&[u8]>,
    has_fvar: bool,
) -> DWriteAdvancedMetrics {
    let mut out = DWriteAdvancedMetrics {
        font_type: ADV_FONT_TYPE_OTHER,
        is_supported_sfnt: false,
        flags: 0,
        style: 0,
        italic_angle: 0,
        bbox_left: 0,
        bbox_top: 0,
        bbox_right: 0,
        bbox_bottom: 0,
        os2_fs_type_be: 0,
        has_ot_tables: false,
    };

    if face_type == DWRITE_FACE_TYPE_TRUETYPE || face_type == DWRITE_FACE_TYPE_TRUETYPE_COLLECTION {
        out.font_type = ADV_FONT_TYPE_TRUETYPE;
        out.is_supported_sfnt = true;
    } else if face_type == DWRITE_FACE_TYPE_CFF {
        out.font_type = ADV_FONT_TYPE_CFF;
        out.is_supported_sfnt = true;
    } else {
        return out;
    }

    if simulations != DWRITE_FONT_SIMULATIONS_NONE {
        out.font_type = ADV_FONT_TYPE_OTHER;
    }

    let (Some(head), Some(post), Some(hhea), Some(os2)) = (head, post, hhea, os2) else {
        return out;
    };
    if head.len() < 44 || post.len() < 16 || hhea.len() < 36 || os2.len() < 64 {
        return out;
    }

    out.has_ot_tables = true;
    // OS/2 fsType is at byte offset 8 (big-endian uint16)
    out.os2_fs_type_be = u16::from_ne_bytes([os2[8], os2[9]]);

    if has_fvar {
        out.flags |= ADV_FLAG_VARIABLE;
    }

    // post.isFixedPitch at offset 12 (4 bytes); hhea.numberOfHMetrics at offset 34 (BE u16)
    let is_fixed_pitch_post = u32::from_be_bytes([post[12], post[13], post[14], post[15]]) != 0;
    let num_hmetrics = u16::from_be_bytes([hhea[34], hhea[35]]);
    if is_fixed_pitch_post && num_hmetrics == 1 {
        out.style |= ADV_STYLE_FIXED_PITCH;
    }

    // OS/2 fsSelection at offset 62 (BE u16); bit 0 is Italic
    let fs_selection = u16::from_be_bytes([os2[62], os2[63]]);
    if (fs_selection & 0x0001) != 0 {
        out.style |= ADV_STYLE_ITALIC;
    }

    // OS/2 panose starts at offset 32 (10 bytes): byte 0 = bFamilyType, byte 1 = bSerifStyle
    let family_type = os2[32];
    let serif_style = os2[33];
    if family_type == 2 {
        // SkPanose::FamilyType::TextAndDisplay == 2
        if matches!(serif_style, 2..=10) {
            out.style |= ADV_STYLE_SERIF;
        }
    } else if family_type == 3 {
        // SkPanose::FamilyType::Script == 3
        out.style |= ADV_STYLE_SCRIPT;
    }

    // post.italicAngle at offset 4 (BE i32 Fixed 16.16)
    let italic_angle_fixed = i32::from_be_bytes([post[4], post[5], post[6], post[7]]);
    out.italic_angle = (italic_angle_fixed >> 16) as i16;

    // head xMin(36), yMin(38), xMax(40), yMax(42) — note SkIRect::MakeLTRB(xMin, yMax, xMax, yMin)
    out.bbox_left = i16::from_be_bytes([head[36], head[37]]) as i32;
    out.bbox_bottom = i16::from_be_bytes([head[38], head[39]]) as i32;
    out.bbox_right = i16::from_be_bytes([head[40], head[41]]) as i32;
    out.bbox_top = i16::from_be_bytes([head[42], head[43]]) as i32;

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_and_variation_axis_mapping() {
        let dw = sk_font_style_to_dwrite(700, 5, SK_SLANT_ITALIC);
        assert_eq!(dw.weight, 700);
        assert_eq!(dw.stretch, 5);
        assert_eq!(dw.style, DWRITE_FONT_STYLE_ITALIC);

        assert_eq!(font_style_width_for_width_axis_value(50.0), 1);
        assert_eq!(font_style_width_for_width_axis_value(100.0), 5);
        assert_eq!(font_style_width_for_width_axis_value(200.0), 9);
        assert_eq!(font_style_width_for_width_axis_value(75.0), 3);

        let (w, wd, sl) = dwrite_to_sk_font_style(
            400,
            5,
            DWRITE_FONT_STYLE_NORMAL,
            &[
                (DWRITE_AXIS_TAG_WEIGHT, 650.0),
                (DWRITE_AXIS_TAG_WIDTH, 125.0),
                (DWRITE_AXIS_TAG_SLANT, -10.0),
            ],
        );
        assert_eq!((w, wd, sl), (650, 7, SK_SLANT_OBLIQUE));

        // Italic is preserved even when slant axis is 0
        let (_, _, sl2) = dwrite_to_sk_font_style(
            400,
            5,
            DWRITE_FONT_STYLE_ITALIC,
            &[(DWRITE_AXIS_TAG_SLANT, 0.0)],
        );
        assert_eq!(sl2, SK_SLANT_ITALIC);
    }

    #[test]
    fn simulation_tables_and_retry_logic() {
        assert_eq!(simulation_distance(-1, -1, 0), 0);
        assert_eq!(simulation_distance(1, 1, 3), 0);
        assert_eq!(simulation_distance(1, 1, 0), 3);
        assert_eq!(simulation_distance(1, 0, DWRITE_FONT_SIMULATIONS_BOLD), 0);

        let (recreate, final_sims) = compute_fallback1_simulations(
            DWRITE_FONT_SIMULATIONS_NONE,
            DWRITE_DEFAULT_SIMULATIONS,
            DWRITE_FONT_STYLE_NORMAL,
            true,
        );
        assert!(recreate);
        assert_eq!(final_sims, DWRITE_FONT_SIMULATIONS_OBLIQUE);

        assert_eq!(
            next_simulation_retry_style(
                700,
                DWRITE_FONT_STYLE_ITALIC,
                DWRITE_FONT_SIMULATIONS_BOLD,
                DWRITE_FONT_SIMULATIONS_NONE,
                false
            ),
            Some((DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_STYLE_ITALIC))
        );
        assert_eq!(
            next_simulation_retry_style(
                700,
                DWRITE_FONT_STYLE_ITALIC,
                DWRITE_FONT_SIMULATIONS_BOLD,
                DWRITE_FONT_SIMULATIONS_NONE,
                true
            ),
            None
        );
    }

    #[test]
    fn palette_resolution_and_overrides() {
        assert_eq!(resolve_base_palette_index(2, 3), 2);
        assert_eq!(resolve_base_palette_index(5, 3), 0);
        assert_eq!(resolve_base_palette_index(-1, 3), 0);

        let base = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.5]];
        let (sk, dw) = resolve_palette_entries(&base, &[(1, 0xFF00_00FF), (99, 0xFFFF_FFFF)]);
        assert_eq!(sk[0], 0xFFFF_0000);
        assert_eq!(sk[1], 0xFF00_00FF);
        assert!((dw[1][2] - 1.0).abs() < 1e-6);
        assert!((dw[1][3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn dwrite_advanced_metrics_table_parsing() {
        let mut head = [0u8; 54];
        head[36..38].copy_from_slice(&(-100i16).to_be_bytes());
        head[38..40].copy_from_slice(&(-200i16).to_be_bytes());
        head[40..42].copy_from_slice(&(900i16).to_be_bytes());
        head[42..44].copy_from_slice(&(800i16).to_be_bytes());

        let mut post = [0u8; 32];
        post[4..8].copy_from_slice(&((-12i32) << 16).to_be_bytes());
        post[12..16].copy_from_slice(&1u32.to_be_bytes());

        let mut hhea = [0u8; 36];
        hhea[34..36].copy_from_slice(&1u16.to_be_bytes());

        let mut os2 = [0u8; 78];
        os2[32] = 2; // TextAndDisplay
        os2[33] = 2; // Cove (Serif)
        os2[62..64].copy_from_slice(&1u16.to_be_bytes()); // Italic

        let m = compute_dwrite_advanced_metrics(
            DWRITE_FACE_TYPE_TRUETYPE,
            DWRITE_FONT_SIMULATIONS_NONE,
            Some(&head),
            Some(&post),
            Some(&hhea),
            Some(&os2),
            true,
        );
        assert_eq!(m.font_type, ADV_FONT_TYPE_TRUETYPE);
        assert_eq!(m.flags, ADV_FLAG_VARIABLE);
        assert_eq!(m.style, ADV_STYLE_FIXED_PITCH | ADV_STYLE_ITALIC | ADV_STYLE_SERIF);
        assert_eq!(m.italic_angle, -12);
        assert_eq!((m.bbox_left, m.bbox_top, m.bbox_right, m.bbox_bottom), (-100, 800, 900, -200));
    }

    #[test]
    fn variation_merge_and_rec_filter() {
        let mut base = [
            (DWRITE_AXIS_TAG_WEIGHT, 400.0),
            (DWRITE_AXIS_TAG_WIDTH, 100.0),
        ];
        let sk_wght = swap_ot_tag(DWRITE_AXIS_TAG_WEIGHT);
        merge_variation_axes(&mut base, &[(sk_wght, 500.0), (sk_wght, 700.0)]);
        assert_eq!(base[0].1, 700.0);
        assert_eq!(base[1].1, 100.0);

        let (fmt, flags, hint) = filter_dwrite_rec(4, FLAG_LCD_VERTICAL | FLAG_EMBOLDEN, SK_HINTING_NONE, true);
        assert_eq!(fmt, SK_MASK_A8);
        assert_eq!(flags, FLAG_GEN_A8_FROM_LCD);
        assert_eq!(hint, SK_HINTING_NONE);

        // Without Factory2/Face2, hinting kNone is forced to kNormal
        let (_, _, hint_old) = filter_dwrite_rec(SK_MASK_A8, 0, SK_HINTING_NONE, false);
        assert_eq!(hint_old, SK_HINTING_NORMAL);
    }
}
