//! CoreText font style interpolation, matching, variation axis resolution,
//! scaler rec filtering, SFNT stream synthesis, and character-set glyph mapping
//! (`SkFontMgr_mac_ct.cpp`, `SkTypeface_mac_ct.cpp`).

use crate::ct_font::SmoothBehavior;

/// SkFontStyle slant values (matches `include/core/SkFontStyle.h`).
pub const SLANT_UPRIGHT: u8 = 0;
pub const SLANT_ITALIC: u8 = 1;
pub const SLANT_OBLIQUE: u8 = 2;

/// Bold weight threshold (`SkFontStyle::kBold_Weight`).
pub const WEIGHT_BOLD: i32 = 700;

/// WebKit italic slope used for `kCTFontSlantTrait`.
pub const SYSTEM_FONT_ITALIC_SLOPE: f64 = 0.07;

/// FourCC tag for the optical size variation axis `'opsz'`.
pub const OPSZ_TAG: u32 = u32::from_be_bytes(*b"opsz");

/// Font format tags (stored in big-endian/wire order matching `SkSFNTHeader`).
pub const SFNT_TAG_WINDOWS_TRUETYPE: u32 = u32::from_ne_bytes([0x00, 0x01, 0x00, 0x00]);
pub const SFNT_TAG_MAC_TRUETYPE: u32 = u32::from_ne_bytes(*b"true");
pub const SFNT_TAG_OPENTYPE_CFF: u32 = u32::from_ne_bytes(*b"OTTO");
pub const SFNT_TAG_POSTSCRIPT: u32 = u32::from_ne_bytes(*b"typ1");

/// CoreText `CTFontFormat` enum values (matches `<CoreText/CTFontDescriptor.h>`).
pub const CT_FONT_FORMAT_UNRECOGNIZED: i32 = 0;
pub const CT_FONT_FORMAT_OPENTYPE_POSTSCRIPT: i32 = 1;
pub const CT_FONT_FORMAT_OPENTYPE_TRUETYPE: i32 = 2;
pub const CT_FONT_FORMAT_TRUETYPE: i32 = 3;
pub const CT_FONT_FORMAT_POSTSCRIPT: i32 = 4;
pub const CT_FONT_FORMAT_BITMAP: i32 = 5;

/// `SkMask::Format` constants (matches `src/core/SkMask.h`).
pub const MASK_FORMAT_BW: u8 = 0;
pub const MASK_FORMAT_A8: u8 = 1;
pub const MASK_FORMAT_ARGB32: u8 = 3;
pub const MASK_FORMAT_LCD16: u8 = 4;

/// `SkFontHinting` constants (matches `include/core/SkFontTypes.h`).
pub const HINTING_NONE: u8 = 0;
pub const HINTING_SLIGHT: u8 = 1;
pub const HINTING_NORMAL: u8 = 2;
pub const HINTING_FULL: u8 = 3;

/// `SkScalerContext::Flags` bit constants (matches `src/core/SkScalerContext.h`).
pub const SCALER_FLAG_FORCE_AUTOHINTING: u32 = 0x0020;
pub const SCALER_FLAG_LCD_VERTICAL: u32 = 0x0200;
pub const SCALER_FLAG_LCD_BGR_ORDER: u32 = 0x0400;

/// Plain-value representation of `SkFontStyle`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AppleFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl Default for AppleFontStyle {
    fn default() -> Self {
        Self {
            weight: 400,
            width: 5,
            slant: SLANT_UPRIGHT,
        }
    }
}

/// Convert `[0, 1000]` CSS weight to `[-1, 1]` CoreText descriptor weight using
/// piecewise linear interpolation over the 11-entry `ns_weights` table.
pub fn ct_weight_for_css_weight(css_weight: i32, ns_weights: &[f64; 11]) -> f64 {
    if css_weight < 0 {
        return ns_weights[0];
    }
    for i in 0..10 {
        let next_css = (i as i32 + 1) * 100;
        if css_weight < next_css {
            let src_min = (i as i32) * 100;
            let src_max = next_css;
            let dst_min = ns_weights[i];
            let dst_max = ns_weights[i + 1];
            return dst_min
                + (((css_weight - src_min) as f64 * (dst_max - dst_min))
                    / (src_max - src_min) as f64);
        }
    }
    ns_weights[10]
}

/// Convert `[-1, 1]` CoreText descriptor weight to `[0, 1000]` CSS weight using
/// piecewise linear interpolation and `+ 0.5` truncation matching `RoundCGFloatToInt`.
pub fn css_weight_for_ct_weight(ct_weight: f64, weights: &[f64; 11]) -> i32 {
    if ct_weight < weights[0] {
        return 0;
    }
    for i in 0..10 {
        if ct_weight < weights[i + 1] {
            let src_min = weights[i];
            let src_max = weights[i + 1];
            let dst_min = (i as i32 * 100) as f64;
            let dst_max = ((i as i32 + 1) * 100) as f64;
            let mapped = dst_min + (((ct_weight - src_min) * (dst_max - dst_min)) / (src_max - src_min));
            return (mapped + 0.5) as i32;
        }
    }
    1000
}

/// Convert `[0, 10]` CSS width to `[-0.5, 0.5]` CoreText descriptor width.
pub fn ct_width_for_css_width(css_width: i32) -> f64 {
    if css_width < 0 {
        return -0.5;
    }
    if css_width < 10 {
        return -0.5 + ((css_width as f64) * 1.0 / 10.0);
    }
    0.5
}

/// Convert `[-0.5, 0.5]` CoreText descriptor width to `[0, 10]` CSS width.
pub fn css_width_for_ct_width(ct_width: f64) -> i32 {
    if ct_width < -0.5 {
        return 0;
    }
    if ct_width < 0.5 {
        let mapped = ((ct_width - (-0.5)) * 10.0) / 1.0;
        return (mapped + 0.5) as i32;
    }
    10
}

/// Convert Skia slant enum to CoreText `kCTFontSlantTrait` float.
pub fn ct_slant_for_sk_slant(slant: u8) -> f64 {
    if slant == SLANT_UPRIGHT {
        0.0
    } else {
        SYSTEM_FONT_ITALIC_SLOPE
    }
}

/// Convert CoreText descriptor traits `(weight, width, slant)` to `AppleFontStyle`.
pub fn style_from_ct_traits(
    ct_weight: f64,
    ct_width: f64,
    ct_slant: f64,
    weights: &[f64; 11],
) -> AppleFontStyle {
    AppleFontStyle {
        weight: css_weight_for_ct_weight(ct_weight, weights),
        width: css_width_for_ct_width(ct_width),
        slant: if ct_slant != 0.0 {
            SLANT_ITALIC
        } else {
            SLANT_UPRIGHT
        },
    }
}

/// Map CSS generic family names to macOS canonical family names (`map_css_names`).
pub fn map_css_family_name(name: &str) -> &str {
    match name {
        "sans-serif" => "Helvetica",
        "serif" => "Times",
        "monospace" => "Courier",
        other => other,
    }
}

/// Base-900 squared Euclidean style distance metric (`compute_metric` in `SkFontMgr_mac_ct.cpp`).
pub fn compute_style_metric(a: AppleFontStyle, b: AppleFontStyle) -> i32 {
    let dw = a.weight - b.weight;
    let dwidth = (a.width - b.width) * 100;
    let dslant: i32 = if a.slant != b.slant { 900 } else { 0 };
    dw.saturating_mul(dw)
        .saturating_add(dwidth.saturating_mul(dwidth))
        .saturating_add(dslant.saturating_mul(dslant))
}

/// Find the index of the best matching candidate style for `pattern`.
pub fn find_best_matching_style(
    pattern: AppleFontStyle,
    candidates: &[AppleFontStyle],
) -> Option<usize> {
    let mut best_metric = i32::MAX;
    let mut best_idx = None;
    for (i, &cand) in candidates.iter().enumerate() {
        let metric = compute_style_metric(pattern, cand);
        if metric == 0 {
            return Some(i);
        }
        if metric < best_metric {
            best_metric = metric;
            best_idx = Some(i);
        }
    }
    best_idx
}

/// Compute expected CoreText symbolic traits for `create_from_desc_and_style`.
pub fn compute_expected_symbolic_traits(
    current_traits: u32,
    style: AppleFontStyle,
    bold_bit: u32,
    italic_bit: u32,
) -> u32 {
    let mut expected = current_traits;
    if style.slant != SLANT_UPRIGHT {
        expected |= italic_bit;
    }
    if style.weight >= WEIGHT_BOLD {
        expected |= bold_bit;
    }
    expected
}

/// Returns `true` if a fallback font's family name is non-empty and does not start with `'.'`
/// (private system UI font prefix).
pub fn should_retry_fallback_family(len: usize, first_utf16_unit: u16) -> bool {
    len > 0 && first_utf16_unit != b'.' as u16
}

/// Input parameters for `SkTypeface_Mac::onFilterRec`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FilterRecInput {
    pub flags: u32,
    pub mask_format: u8,
    pub hinting: u8,
    pub luminance_color: u32,
    pub smooth_behavior: SmoothBehavior,
    pub has_color_glyphs: bool,
    pub gamma_apply_to_a8: bool,
}

/// Output updates for `SkTypeface_Mac::onFilterRec`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FilterRecOutput {
    pub flags: u32,
    pub mask_format: u8,
    pub hinting: u8,
    pub ignore_pre_blend: bool,
    pub set_luminance_and_zero_contrast: bool,
    pub luminance_color: u32,
}

/// Exact port of `SkTypeface_Mac::onFilterRec` (after `rec->useStrokeForFakeBold()`).
pub fn filter_scaler_rec(input: FilterRecInput) -> FilterRecOutput {
    let mut flags = input.flags;
    let mut mask_format = input.mask_format;
    let mut hinting = input.hinting;

    if (flags & SCALER_FLAG_LCD_BGR_ORDER) != 0 || (flags & SCALER_FLAG_LCD_VERTICAL) != 0 {
        mask_format = MASK_FORMAT_A8;
        hinting = HINTING_NORMAL;
    }

    let flags_we_dont_support =
        SCALER_FLAG_FORCE_AUTOHINTING | SCALER_FLAG_LCD_BGR_ORDER | SCALER_FLAG_LCD_VERTICAL;
    flags &= !flags_we_dont_support;

    if hinting != HINTING_NONE {
        hinting = HINTING_NORMAL;
    }
    if input.smooth_behavior == SmoothBehavior::None {
        hinting = HINTING_NONE;
    }

    if mask_format == MASK_FORMAT_LCD16 {
        if input.smooth_behavior == SmoothBehavior::Subpixel {
            mask_format = MASK_FORMAT_LCD16;
            hinting = HINTING_NORMAL;
        } else {
            mask_format = MASK_FORMAT_A8;
            if input.smooth_behavior != SmoothBehavior::None {
                hinting = HINTING_NORMAL;
            }
        }
    }

    if input.has_color_glyphs {
        mask_format = MASK_FORMAT_ARGB32;
    }

    let mut ignore_pre_blend = false;
    let mut set_luminance_and_zero_contrast = false;
    let mut luminance_color = input.luminance_color;

    if mask_format == MASK_FORMAT_A8 && hinting == HINTING_NONE {
        if !input.gamma_apply_to_a8 {
            ignore_pre_blend = true;
        }
    } else {
        let r = (luminance_color >> 16) & 0xFF;
        let g = (luminance_color >> 8) & 0xFF;
        let b = luminance_color & 0xFF;
        let (nr, ng, nb) = match input.smooth_behavior {
            SmoothBehavior::Some => (r / 2, g / 2, b / 2),
            SmoothBehavior::Subpixel => ((r * 3) / 4, (g * 3) / 4, (b * 3) / 4),
            SmoothBehavior::None => (r, g, b),
        };
        luminance_color = (0xFFu32 << 24) | (nr << 16) | (ng << 8) | nb;
        set_luminance_and_zero_contrast = true;
    }

    FilterRecOutput {
        flags,
        mask_format,
        hinting,
        ignore_pre_blend,
        set_luminance_and_zero_contrast,
        luminance_color,
    }
}

/// Requested variation coordinate (`SkFontArguments::VariationPosition::Coordinate`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VariationCoord {
    pub axis: u32,
    pub value: f32,
}

/// Resolution result for a single CoreText variation axis.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ResolvedVariationAxis {
    pub value: f64,
    pub is_opsz: bool,
    pub opsz_is_set: bool,
    pub needs_wrong_opsz: bool,
    pub wrong_opsz_value: f64,
}

/// Resolve a single CoreText variation axis value (CSS Fonts 4 last-specified wins,
/// pinned to `[min_val, max_val]`, plus macOS 11 `wrongOpszDouble` workaround).
pub fn resolve_variation_axis(
    tag: u32,
    min_val: f64,
    max_val: f64,
    def_val: f64,
    has_current: bool,
    current_val: f64,
    requested: &[VariationCoord],
) -> ResolvedVariationAxis {
    let mut value = if has_current { current_val } else { def_val };
    let is_opsz = tag == OPSZ_TAG;
    let mut opsz_is_set = false;

    for coord in requested.iter().rev() {
        if coord.axis == tag {
            let v = coord.value as f64;
            value = v.clamp(min_val, max_val);
            if is_opsz {
                opsz_is_set = true;
            }
            break;
        }
    }

    let mut needs_wrong_opsz = false;
    let mut wrong_opsz_value = 0.0;
    if is_opsz && has_current && value == current_val {
        let mut wrong = ((max_val - min_val) / 2.0) + min_val;
        if wrong == current_val {
            wrong = ((max_val - min_val) / 4.0) + min_val;
        }
        needs_wrong_opsz = true;
        wrong_opsz_value = wrong;
    }

    ResolvedVariationAxis {
        value,
        is_opsz,
        opsz_is_set,
        needs_wrong_opsz,
        wrong_opsz_value,
    }
}

/// Resolve the 4-byte SFNT `fontType` field (in wire/header byte order) from
/// `kCTFontFormatAttribute` and available table tags (`SkTypeface_Mac::onOpenStream`).
pub fn resolve_sfnt_font_type(ct_font_format: i32, table_tags: &[u32]) -> u32 {
    let mut font_type = match ct_font_format {
        CT_FONT_FORMAT_OPENTYPE_POSTSCRIPT => SFNT_TAG_OPENTYPE_CFF,
        CT_FONT_FORMAT_OPENTYPE_TRUETYPE => SFNT_TAG_WINDOWS_TRUETYPE,
        CT_FONT_FORMAT_TRUETYPE | CT_FONT_FORMAT_BITMAP => SFNT_TAG_MAC_TRUETYPE,
        CT_FONT_FORMAT_POSTSCRIPT => SFNT_TAG_POSTSCRIPT,
        _ => 0,
    };

    if font_type == 0 {
        font_type = SFNT_TAG_WINDOWS_TRUETYPE;
        let cff_tag = u32::from_be_bytes(*b"CFF ");
        let cff2_tag = u32::from_be_bytes(*b"CFF2");
        if table_tags.iter().any(|&t| t == cff_tag || t == cff2_tag) {
            font_type = SFNT_TAG_OPENTYPE_CFF;
        }
    }

    if font_type == SFNT_TAG_POSTSCRIPT {
        let typ1_tag = u32::from_be_bytes(*b"TYP1");
        let cid_tag = u32::from_be_bytes(*b"CID ");
        let could_be_typ1 = table_tags.iter().any(|&t| t == typ1_tag || t == cid_tag);
        if !could_be_typ1 {
            font_type = SFNT_TAG_OPENTYPE_CFF;
        }
    }

    font_type
}

/// Computed SFNT header search parameters and total serialized byte size.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SfntHeaderLayout {
    pub total_size: usize,
    pub num_tables: u16,
    pub search_range: u16,
    pub entry_selector: u16,
    pub range_shift: u16,
}

/// Compute SFNT header parameters (`searchRange`, `entrySelector`, `rangeShift`,
/// `totalSize`) for `SkTypeface_Mac::onOpenStream`.
pub fn compute_sfnt_header_layout(table_sizes: &[usize]) -> SfntHeaderLayout {
    let num_tables = table_sizes.len() as u16;
    let mut total_size = 12usize + 16usize * table_sizes.len();
    for &sz in table_sizes {
        total_size += (sz + 3) & !3;
    }

    let mut entry_selector: u16 = 0;
    let mut search_range: u16 = 1;
    while search_range < (num_tables >> 1) {
        entry_selector += 1;
        search_range <<= 1;
    }
    search_range <<= 4;
    let range_shift = (num_tables << 4).wrapping_sub(search_range);

    SfntHeaderLayout {
        total_size,
        num_tables,
        search_range,
        entry_selector,
        range_shift,
    }
}

/// Compute SFNT table checksum over 4-byte-padded table data (matching `SkOTUtils::CalcTableChecksum`).
pub fn calc_sfnt_table_checksum(padded_data: &[u8], logical_len: usize) -> u32 {
    let n_longs = (logical_len + 3) / 4;
    let mut sum = 0u32;
    for i in 0..n_longs {
        let off = i * 4;
        if off + 4 <= padded_data.len() {
            let word = u32::from_be_bytes([
                padded_data[off],
                padded_data[off + 1],
                padded_data[off + 2],
                padded_data[off + 3],
            ]);
            sum = sum.wrapping_add(word);
        }
    }
    sum
}

/// `SkAdvancedTypefaceMetrics::FontType` values (matches `src/core/SkAdvancedTypefaceMetrics.h`).
pub const ADV_FONT_TYPE_CFF: u8 = 2;
pub const ADV_FONT_TYPE_TRUETYPE: u8 = 3;
pub const ADV_FONT_TYPE_OTHER: u8 = 4;

/// Classify OpenType outline type for `SkTypeface_Mac::onGetAdvancedMetrics`.
pub fn classify_advanced_font_type(has_glyf: bool, has_loca: bool, has_cff: bool) -> u8 {
    if has_glyf && has_loca {
        ADV_FONT_TYPE_TRUETYPE
    } else if has_cff {
        ADV_FONT_TYPE_CFF
    } else {
        ADV_FONT_TYPE_OTHER
    }
}

/// Compute `fStemV` estimate from the bounding widths of `'i'`, `'I'`, `'!'`, `'1'`.
pub fn compute_stem_v(widths: &[f64]) -> i16 {
    let mut min_width = i16::MAX;
    let mut stem_v = 0i16;
    for &w in widths {
        let iw = w as i16;
        if iw > 0 && iw < min_width {
            min_width = iw;
            stem_v = min_width;
        }
    }
    stem_v
}

/// Encode UTF-32 `SkUnichar` slice into UTF-16 `UniChar` units (exact match for `SkUTF::ToUTF16`).
pub fn utf32_to_utf16(unicodes: &[i32], out_utf16: &mut [u16]) -> usize {
    let mut pos = 0usize;
    for &uni in unicodes {
        let cp = uni as u32;
        if cp <= 0xFFFF {
            if pos < out_utf16.len() {
                out_utf16[pos] = cp as u16;
            }
            pos += 1;
        } else if cp <= 0x10_FFFF {
            let adjusted = cp - 0x1_0000;
            let hi = (0xD800 + (adjusted >> 10)) as u16;
            let lo = (0xDC00 + (adjusted & 0x3FF)) as u16;
            if pos + 1 < out_utf16.len() {
                out_utf16[pos] = hi;
                out_utf16[pos + 1] = lo;
            }
            pos += 2;
        }
    }
    pos
}

/// Compact `CTFontGetGlyphsForCharacters` results back into per-codepoint glyph IDs
/// when surrogate pairs were present (`SkTypeface_Mac::onCharsToGlyphs`).
pub fn compact_surrogate_glyphs(utf16_src: &[u16], mac_glyphs: &[u16], out_glyphs: &mut [u16]) {
    let mut extra = 0usize;
    for (i, dst) in out_glyphs.iter_mut().enumerate() {
        let idx = i + extra;
        if idx >= mac_glyphs.len() || idx >= utf16_src.len() {
            *dst = 0;
            continue;
        }
        *dst = mac_glyphs[idx];
        let unit = utf16_src[idx];
        // SkUTF::IsLeadingSurrogateUTF16: (unit & 0xFC00) == 0xD800
        if (unit & 0xFC00) == 0xD800 {
            extra += 1;
        }
    }
}

/// Size of one Unicode plane bitmap in `CFCharacterSetCreateBitmapRepresentation` (8 KiB).
pub const CHARSET_PLANE_SIZE: usize = 1 << 13;

/// Compute number of extra non-BMP planes in a `CFCharacterSet` bitmap representation.
pub fn charset_extra_plane_count(data_len: usize) -> usize {
    if data_len <= CHARSET_PLANE_SIZE {
        return 0;
    }
    (data_len - CHARSET_PLANE_SIZE) / (1 + CHARSET_PLANE_SIZE)
}

/// Extract all set codepoints from an 8 KiB `CFCharacterSet` plane bitmap into `(codepoint, utf16_hi, utf16_lo, utf16_len)`.
pub fn for_each_plane_codepoint<F>(bits: &[u8], plane_index: u8, mut cb: F)
where
    F: FnMut(i32, [u16; 2], usize),
{
    let limit = bits.len().min(CHARSET_PLANE_SIZE);
    let plane_origin = (plane_index as u32) << 16;
    for (i, &mask) in bits[..limit].iter().enumerate() {
        if mask == 0 {
            continue;
        }
        for j in 0..8u8 {
            if (mask & (1u8 << j)) == 0 {
                continue;
            }
            let plane_offset = ((i as u16) << 3) | (j as u16);
            let codepoint = plane_origin | (plane_offset as u32);
            let mut utf16 = [plane_offset, 0u16];
            let count = if plane_origin != 0 {
                let adjusted = codepoint - 0x1_0000;
                utf16[0] = (0xD800 + (adjusted >> 10)) as u16;
                utf16[1] = (0xDC00 + (adjusted & 0x3FF)) as u16;
                2
            } else {
                1
            };
            cb(codepoint as i32, utf16, count);
        }
    }
}

/// CoreText prefers mapping glyphs to codepoints >= 0x20 over control characters 0x9/0xA/0xD.
pub fn should_overwrite_glyph_unicode(existing: i32) -> bool {
    existing < 0x20
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ct_font::{DEFAULT_DATA_FONT_WEIGHTS, DEFAULT_NS_FONT_WEIGHTS};

    #[test]
    fn weight_round_trips_for_css_stops() {
        for i in 0..=10 {
            let css = (i as i32) * 100;
            let ct = ct_weight_for_css_weight(css, &DEFAULT_NS_FONT_WEIGHTS);
            assert!((ct - DEFAULT_NS_FONT_WEIGHTS[i]).abs() < 1e-9);
            assert_eq!(css_weight_for_ct_weight(ct, &DEFAULT_NS_FONT_WEIGHTS), css);
        }
        // Clamping beyond bounds.
        assert_eq!(ct_weight_for_css_weight(-50, &DEFAULT_NS_FONT_WEIGHTS), -1.0);
        assert_eq!(ct_weight_for_css_weight(1500, &DEFAULT_NS_FONT_WEIGHTS), 1.0);
        assert_eq!(css_weight_for_ct_weight(-2.0, &DEFAULT_DATA_FONT_WEIGHTS), 0);
        assert_eq!(css_weight_for_ct_weight(2.0, &DEFAULT_DATA_FONT_WEIGHTS), 1000);
    }

    #[test]
    fn width_round_trips() {
        for w in 0..=10 {
            let ct = ct_width_for_css_width(w);
            assert_eq!(css_width_for_ct_width(ct), w);
        }
        assert_eq!(ct_width_for_css_width(5), 0.0);
        assert_eq!(css_width_for_ct_width(0.0), 5);
    }

    #[test]
    fn css_generic_family_mapping() {
        assert_eq!(map_css_family_name("sans-serif"), "Helvetica");
        assert_eq!(map_css_family_name("serif"), "Times");
        assert_eq!(map_css_family_name("monospace"), "Courier");
        assert_eq!(map_css_family_name("Menlo"), "Menlo");
    }

    #[test]
    fn style_matching_prefers_exact_and_closest() {
        let candidates = [
            AppleFontStyle { weight: 400, width: 5, slant: SLANT_UPRIGHT },
            AppleFontStyle { weight: 700, width: 5, slant: SLANT_UPRIGHT },
            AppleFontStyle { weight: 700, width: 5, slant: SLANT_ITALIC },
        ];
        assert_eq!(
            find_best_matching_style(
                AppleFontStyle { weight: 650, width: 5, slant: SLANT_UPRIGHT },
                &candidates
            ),
            Some(1)
        );
        assert_eq!(
            find_best_matching_style(
                AppleFontStyle { weight: 700, width: 5, slant: SLANT_ITALIC },
                &candidates
            ),
            Some(2)
        );
    }

    #[test]
    fn filter_rec_subpixel_and_color_and_no_smooth() {
        // Subpixel LCD16 with RGB luminance scaling (3/4).
        let out = filter_scaler_rec(FilterRecInput {
            flags: SCALER_FLAG_FORCE_AUTOHINTING,
            mask_format: MASK_FORMAT_LCD16,
            hinting: HINTING_NONE,
            luminance_color: 0xFF80_4020,
            smooth_behavior: SmoothBehavior::Subpixel,
            has_color_glyphs: false,
            gamma_apply_to_a8: false,
        });
        assert_eq!(out.flags, 0);
        assert_eq!(out.mask_format, MASK_FORMAT_LCD16);
        assert_eq!(out.hinting, HINTING_NORMAL);
        assert!(out.set_luminance_and_zero_contrast);
        assert_eq!(out.luminance_color, 0xFF60_3018);

        // Color glyphs override mask format to ARGB32.
        let color_out = filter_scaler_rec(FilterRecInput {
            flags: 0,
            mask_format: MASK_FORMAT_LCD16,
            hinting: HINTING_NORMAL,
            luminance_color: 0xFF80_8080,
            smooth_behavior: SmoothBehavior::Some,
            has_color_glyphs: true,
            gamma_apply_to_a8: false,
        });
        assert_eq!(color_out.mask_format, MASK_FORMAT_ARGB32);
        assert_eq!(color_out.luminance_color, 0xFF40_4040);

        // Unhinted A8 with smooth_behavior::None ignores pre-blend when SK_GAMMA_APPLY_TO_A8 is off.
        let a8_out = filter_scaler_rec(FilterRecInput {
            flags: 0,
            mask_format: MASK_FORMAT_A8,
            hinting: HINTING_FULL,
            luminance_color: 0xFF00_0000,
            smooth_behavior: SmoothBehavior::None,
            has_color_glyphs: false,
            gamma_apply_to_a8: false,
        });
        assert_eq!(a8_out.hinting, HINTING_NONE);
        assert!(a8_out.ignore_pre_blend);
        assert!(!a8_out.set_luminance_and_zero_contrast);
    }

    #[test]
    fn resolve_variation_axis_last_wins_and_wrong_opsz() {
        let req = [
            VariationCoord { axis: OPSZ_TAG, value: 12.0 },
            VariationCoord { axis: OPSZ_TAG, value: 50.0 }, // pinned to 36.0
        ];
        let res = resolve_variation_axis(OPSZ_TAG, 8.0, 36.0, 14.0, true, 36.0, &req);
        assert_eq!(res.value, 36.0);
        assert!(res.is_opsz);
        assert!(res.opsz_is_set);
        assert!(res.needs_wrong_opsz);
        assert_eq!(res.wrong_opsz_value, 22.0); // midpoint of [8, 36]

        // If current equals midpoint, uses quarter-point.
        let res_mid = resolve_variation_axis(OPSZ_TAG, 8.0, 36.0, 14.0, true, 22.0, &[]);
        assert!(res_mid.needs_wrong_opsz);
        assert_eq!(res_mid.wrong_opsz_value, 15.0);
    }

    #[test]
    fn sfnt_font_type_and_layout() {
        let cff_tag = u32::from_be_bytes(*b"CFF ");
        assert_eq!(
            resolve_sfnt_font_type(CT_FONT_FORMAT_UNRECOGNIZED, &[cff_tag]),
            SFNT_TAG_OPENTYPE_CFF
        );
        assert_eq!(
            resolve_sfnt_font_type(CT_FONT_FORMAT_POSTSCRIPT, &[cff_tag]),
            SFNT_TAG_OPENTYPE_CFF
        );
        let typ1_tag = u32::from_be_bytes(*b"TYP1");
        assert_eq!(
            resolve_sfnt_font_type(CT_FONT_FORMAT_POSTSCRIPT, &[typ1_tag]),
            SFNT_TAG_POSTSCRIPT
        );

        let layout = compute_sfnt_header_layout(&[10, 20, 33]);
        assert_eq!(layout.num_tables, 3);
        assert_eq!(layout.total_size, 12 + 48 + 12 + 20 + 36);
        assert_eq!(layout.entry_selector, 0);
        assert_eq!(layout.search_range, 16);
        assert_eq!(layout.range_shift, 32);

        let layout4 = compute_sfnt_header_layout(&[4, 4, 4, 4]);
        assert_eq!(layout4.entry_selector, 1);
        assert_eq!(layout4.search_range, 32);
        assert_eq!(layout4.range_shift, 32);

        // Checksum over big-endian u32 words.
        let csum = calc_sfnt_table_checksum(&[0x00, 0x01, 0x02, 0x03, 0x00, 0x00, 0x00, 0x01], 5);
        assert_eq!(csum, 0x0001_0204);
    }

    #[test]
    fn charset_plane_decoding_and_advanced_metrics_helpers() {
        assert_eq!(charset_extra_plane_count(CHARSET_PLANE_SIZE), 0);
        assert_eq!(
            charset_extra_plane_count(CHARSET_PLANE_SIZE + 1 + CHARSET_PLANE_SIZE),
            1
        );

        let mut bmp = vec![0u8; CHARSET_PLANE_SIZE];
        // Set U+0041 ('A'): byte 8, bit 1
        bmp[8] |= 1 << 1;
        let mut found = Vec::new();
        for_each_plane_codepoint(&bmp, 0, |cp, u16s, n| found.push((cp, u16s, n)));
        assert_eq!(found, vec![(0x41, [0x41, 0], 1)]);

        // Plane 1, offset 0x0000 => U+10000 => surrogate pair (0xD800, 0xDC00)
        let mut p1 = vec![0u8; CHARSET_PLANE_SIZE];
        p1[0] |= 1;
        found.clear();
        for_each_plane_codepoint(&p1, 1, |cp, u16s, n| found.push((cp, u16s, n)));
        assert_eq!(found, vec![(0x10000, [0xD800, 0xDC00], 2)]);

        assert_eq!(classify_advanced_font_type(true, true, false), ADV_FONT_TYPE_TRUETYPE);
        assert_eq!(classify_advanced_font_type(false, false, true), ADV_FONT_TYPE_CFF);
        assert_eq!(classify_advanced_font_type(true, false, false), ADV_FONT_TYPE_OTHER);
        assert_eq!(compute_stem_v(&[0.0, 120.4, 85.9, 99.0]), 85);
        assert!(should_retry_fallback_family(9, b'H' as u16));
        assert!(!should_retry_fallback_family(5, b'.' as u16));
        assert!(!should_retry_fallback_family(0, 0));
    }

    #[test]
    fn utf32_to_utf16_and_surrogate_compaction() {
        let unis = [0x41i32, 0x1F600, 0x42];
        let mut utf16 = [0u16; 6];
        let count = utf32_to_utf16(&unis, &mut utf16);
        assert_eq!(count, 4);
        assert_eq!(&utf16[..4], &[0x0041, 0xD83D, 0xDE00, 0x0042]);

        let mac_glyphs = [10u16, 99, 0, 11];
        let mut compact = [0u16; 3];
        compact_surrogate_glyphs(&utf16[..4], &mac_glyphs, &mut compact);
        assert_eq!(compact, [10, 99, 11]);
    }
}
