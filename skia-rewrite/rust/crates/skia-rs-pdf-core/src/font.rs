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

/// Scaled values for `SkPDFFont::PopulateCommonFontDescriptorMetrics`.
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
    out.extend_from_slice(b" 0 ");
    crate::types::write_int(out, left);
    out.push(b' ');
    crate::types::write_int(out, top);
    out.push(b' ');
    crate::types::write_int(out, right);
    out.push(b' ');
    crate::types::write_int(out, bottom);
    out.extend_from_slice(b" d1\n");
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

/// Populates common `/FontDescriptor` entries onto `dict` matching
/// `SkPDFFont::PopulateCommonFontDescriptorMetrics` byte-for-byte.
pub fn populate_common_font_descriptor(
    dict: &mut crate::pdf_obj::PdfDict,
    postscript_name: &[u8],
    d: &CommonFontDescriptorMetrics,
) {
    use crate::pdf_obj::PdfArray;
    dict.insert_name_escaped("FontName", postscript_name);
    dict.insert_int("Flags", d.flags as i32);
    dict.insert_scalar("Ascent", d.ascent);
    dict.insert_scalar("Descent", d.descent);
    dict.insert_scalar("StemV", d.stem_v);
    dict.insert_scalar("CapHeight", d.cap_height);
    dict.insert_int("ItalicAngle", d.italic_angle as i32);
    let mut bbox = PdfArray::with_capacity(4);
    bbox.push_scalar(d.bbox_left);
    bbox.push_scalar(d.bbox_bottom);
    bbox.push_scalar(d.bbox_right);
    bbox.push_scalar(d.bbox_top);
    dict.insert_array("FontBBox", bbox);
    if d.has_missing_width {
        dict.insert_scalar("MissingWidth", d.missing_width);
    }
}

/// Serializes a `/FontDescriptor` dictionary with optional embedded font file ref
/// (`font_file_key`: `"FontFile"`, `"FontFile2"`, or `"FontFile3"`).
pub fn serialize_font_descriptor_dict(
    has_info: bool,
    postscript_name: &[u8],
    d: &CommonFontDescriptorMetrics,
    font_file_key: Option<&'static str>,
    font_file_ref: i32,
) -> Vec<u8> {
    use crate::pdf_obj::PdfDict;
    let mut dict = PdfDict::with_type("FontDescriptor");
    if has_info {
        populate_common_font_descriptor(&mut dict, postscript_name, d);
        if let Some(key) = font_file_key {
            if font_file_ref >= 0 {
                dict.insert_ref(key, font_file_ref);
            }
        }
    }
    dict.to_bytes()
}

/// Serializes the descendant CIDFont dictionary for Type0 fonts (TrueType / Type1CID),
/// computing `/W` and `/DW` directly in safe Rust.
pub fn serialize_type0_cid_font_dict(
    font_type: u8,
    descriptor_ref: i32,
    postscript_name: &[u8],
    gids: &[u16],
    raw_advances: &[f32],
    em_size: u16,
) -> Vec<u8> {
    use crate::cid_widths::{compute_cid_glyph_widths, CidWidthEntry};
    use crate::pdf_obj::{PdfArray, PdfDict};

    let mut cid = PdfDict::with_type("Font");
    cid.insert_ref("FontDescriptor", descriptor_ref);
    cid.insert_name_escaped("BaseFont", postscript_name);
    match font_type {
        FONT_TYPE_TYPE1_CID => cid.insert_name("Subtype", "CIDFontType0"),
        FONT_TYPE_TRUETYPE => {
            cid.insert_name("Subtype", "CIDFontType2");
            cid.insert_name("CIDToGIDMap", "Identity");
        }
        _ => {}
    }
    let mut sys_info = PdfDict::with_capacity(3);
    sys_info.insert_byte_string("Registry", b"Adobe");
    sys_info.insert_byte_string("Ordering", b"Identity");
    sys_info.insert_int("Supplement", 0);
    cid.insert_dict("CIDSystemInfo", sys_info);

    let widths_res = compute_cid_glyph_widths(gids, raw_advances, em_size);
    if !widths_res.entries.is_empty() {
        let mut w_arr = PdfArray::new();
        for entry in widths_res.entries {
            match entry {
                CidWidthEntry::Run {
                    first_gid,
                    last_gid,
                    advance,
                } => {
                    w_arr.push_int(first_gid as i32);
                    w_arr.push_int(last_gid as i32);
                    w_arr.push_scalar(advance);
                }
                CidWidthEntry::Range { first_gid, widths } => {
                    w_arr.push_int(first_gid as i32);
                    let mut sub = PdfArray::with_capacity(widths.len());
                    for w in widths {
                        sub.push_scalar(w);
                    }
                    w_arr.push_array(sub);
                }
            }
        }
        cid.insert_array("W", w_arr);
    }
    cid.insert_int("DW", widths_res.default_advance);
    cid.to_bytes()
}

/// Serializes the top-level Type0 `/Font` dictionary.
pub fn serialize_type0_font_dict(
    postscript_name: &[u8],
    cid_font_ref: i32,
    to_unicode_ref: i32,
) -> Vec<u8> {
    use crate::pdf_obj::{PdfArray, PdfDict};
    let mut font = PdfDict::with_type("Font");
    font.insert_name("Subtype", "Type0");
    font.insert_name_escaped("BaseFont", postscript_name);
    font.insert_name("Encoding", "Identity-H");
    let mut descendants = PdfArray::with_capacity(1);
    descendants.push_ref(cid_font_ref);
    font.insert_array("DescendantFonts", descendants);
    font.insert_ref("ToUnicode", to_unicode_ref);
    font.to_bytes()
}

/// Serializes a Type1 `/Font` dictionary matching `SkPDFEmitType1Font`.
pub fn serialize_type1_font_dict(
    descriptor_ref: i32,
    postscript_name: Option<&[u8]>,
    em_size: u16,
    raw_advances: &[f32],
    glyph_names: &[&[u8]],
) -> Vec<u8> {
    use crate::pdf_obj::{PdfArray, PdfDict};
    let mut font = PdfDict::with_type("Font");
    font.insert_ref("FontDescriptor", descriptor_ref);
    font.insert_name("Subtype", "Type1");
    if let Some(ps) = postscript_name {
        font.insert_name_escaped("BaseFont", ps);
    }
    let glyph_count = raw_advances.len().saturating_sub(1);
    font.insert_int("FirstChar", 0);
    font.insert_int("LastChar", glyph_count as i32);

    let mut widths = PdfArray::with_capacity(raw_advances.len());
    for &adv in raw_advances {
        widths.push_scalar(from_font_units(adv, em_size));
    }
    font.insert_array("Widths", widths);

    let mut enc_diffs = PdfArray::with_capacity(glyph_names.len() + 1);
    enc_diffs.push_int(0);
    for &name in glyph_names {
        if name.is_empty() {
            enc_diffs.push_name_escaped(b"UNKNOWN");
        } else {
            enc_diffs.push_name_escaped(name);
        }
    }
    let mut encoding = PdfDict::with_type("Encoding");
    encoding.insert_array("Differences", enc_diffs);
    font.insert_dict("Encoding", encoding);
    font.to_bytes()
}

/// Serializes a Type3 `/FontDescriptor` dictionary matching `type3_descriptor`.
#[allow(clippy::too_many_arguments)]
pub fn serialize_type3_descriptor_dict(
    family_name: &[u8],
    font_style_width: i32,
    font_style_weight: i32,
    has_metrics: bool,
    postscript_name: &[u8],
    italic_angle: i16,
    style_flags: u32,
    cap_height: i16,
    stem_v: i16,
    x_height: f32,
) -> Vec<u8> {
    use crate::pdf_obj::PdfDict;
    let mut descriptor = PdfDict::with_type("FontDescriptor");
    let mut flags: i32 = PDF_SYMBOLIC_FLAG as i32;
    if !family_name.is_empty() {
        descriptor.insert_byte_string("FontFamily", family_name);
    }
    descriptor.insert_name("FontStretch", type3_stretch_name(font_style_width));
    descriptor.insert_int("FontWeight", type3_font_weight(font_style_weight));
    if has_metrics {
        descriptor.insert_name_escaped("FontName", postscript_name);
        descriptor.insert_int("ItalicAngle", italic_angle as i32);
        flags |= style_flags as i32;
        if cap_height != 0 {
            descriptor.insert_int("CapHeight", cap_height as i32);
        }
        if stem_v != 0 {
            descriptor.insert_int("StemV", stem_v as i32);
        }
        if x_height != 0.0 {
            descriptor.insert_scalar("XHeight", x_height);
        }
    }
    descriptor.insert_int("Flags", flags);
    descriptor.to_bytes()
}

/// Serializes a Type3 `/Font` dictionary matching `emit_subset_type3`.
#[allow(clippy::too_many_arguments)]
pub fn serialize_type3_font_dict(
    em_size: f32,
    xobjects: &[(u16, i32)],
    graphic_states: &[i32],
    enc_diff_gids: &[Option<u16>],
    widths: &[f32],
    bbox: [i32; 4],
    last_char: i32,
    to_unicode_ref: i32,
    descriptor_ref: i32,
    char_procs: &[(u16, i32)],
) -> Vec<u8> {
    use crate::pdf_obj::{matrix_array, PdfArray, PdfDict, PdfVal};
    let mut font = PdfDict::with_type("Font");
    font.insert_name("Subtype", "Type3");
    let inv_em = 1.0f32 / em_size;
    let font_mat = [inv_em, 0.0, 0.0, 0.0, -inv_em, 0.0, 0.0, 0.0, 1.0];
    font.insert_array("FontMatrix", matrix_array(&font_mat));

    if !xobjects.is_empty() || !graphic_states.is_empty() {
        let mut resources = PdfDict::new();
        if !xobjects.is_empty() {
            let mut xobj_dict = PdfDict::with_capacity(xobjects.len());
            for &(gid, r) in xobjects {
                let key = format!("Xg{:X}", gid);
                xobj_dict.insert_escaped_key(key.as_bytes(), PdfVal::Ref(r));
            }
            resources.insert_dict("XObject", xobj_dict);
        }
        if !graphic_states.is_empty() {
            let mut gs_dict = PdfDict::with_capacity(graphic_states.len());
            for &r in graphic_states {
                let key = format!("G{}", r);
                gs_dict.insert_escaped_key(key.as_bytes(), PdfVal::Ref(r));
            }
            resources.insert_dict("ExtGState", gs_dict);
        }
        font.insert_dict("Resources", resources);
    }

    let mut enc_diffs = PdfArray::with_capacity(enc_diff_gids.len() + 1);
    enc_diffs.push_int(0);
    for &gid_opt in enc_diff_gids {
        match gid_opt {
            Some(gid) => enc_diffs.push_name_escaped(type3_char_name(gid).as_bytes()),
            None => enc_diffs.push_name_escaped(b"g0"),
        }
    }
    let mut encoding = PdfDict::with_type("Encoding");
    encoding.insert_array("Differences", enc_diffs);

    font.insert_int("FirstChar", 0);
    font.insert_int("LastChar", last_char);
    let mut bbox_arr = PdfArray::with_capacity(4);
    bbox_arr.push_int(bbox[0]);
    bbox_arr.push_int(bbox[3]);
    bbox_arr.push_int(bbox[2]);
    bbox_arr.push_int(bbox[1]);
    font.insert_array("FontBBox", bbox_arr);
    font.insert_name("CIDToGIDMap", "Identity");
    font.insert_ref("ToUnicode", to_unicode_ref);
    font.insert_ref("FontDescriptor", descriptor_ref);

    let mut w_arr = PdfArray::with_capacity(widths.len());
    for &w in widths {
        w_arr.push_scalar(w);
    }
    font.insert_array("Widths", w_arr);
    font.insert_dict("Encoding", encoding);

    let mut cp_dict = PdfDict::with_capacity(char_procs.len());
    for &(gid, r) in char_procs {
        cp_dict.insert_escaped_key(type3_char_name(gid).as_bytes(), PdfVal::Ref(r));
    }
    font.insert_dict("CharProcs", cp_dict);
    font.to_bytes()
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
