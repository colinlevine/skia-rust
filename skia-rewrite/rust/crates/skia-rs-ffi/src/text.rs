//! FFI exports for `skia-rs-text` (Phase 1 Layer 5.1).

use skia_rs_geometry::{IPoint, IRect, Matrix, Point, Rect, SkiaRsPoint};
use skia_rs_text::{
    font::{self, FontSerialPackResult, FontSerialUnpackResult, SetupForAsPathsResult},
    font_descriptor::{self, DescriptorStyleAxes, SerializeBehavior, VariationCoordinate},
    glyph::{
        self, GlyphPositionRoundingSpec, PackedGlyphMetrics, PathSegment, UnpackedGlyphMetrics,
    },
    scaler_context::{
        self, MakeRecParams, PathMaskRasterPlan, PreMatrixScale, SaturatedGlyphBounds,
        ScalerContextRec,
    },
    sfnt::{self, TableRangeResult},
    strike::{self, StrikePurgeTargets},
    text_blob::{self, DirectMaskQuantized, InterceptSetup, RunDeserialSizes},
    AxisAlignment, FontMetrics, GlyphPositioning, MaskFormat, TextAlign, TextEncoding,
    TextFontStyle,
};
use std::slice;

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SfntHeaderProbeResult {
    pub ok: bool,
    pub is_collection: bool,
    pub ttc_count: u32,
    pub ttc_offset0: u32,
    pub single_num_tables: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct DescriptorStylePackResult {
    pub style_bits: u32,
    pub axes: DescriptorStyleAxes,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct GlyphUnpackResult {
    pub ok: bool,
    pub metrics: UnpackedGlyphMetrics,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct TextPathSegment {
    pub verb: u8,
    pub _pad: [u8; 3],
    pub pts: [SkiaRsPoint; 4],
}

const _: () = {
    assert!(std::mem::size_of::<SkiaRsPoint>() == std::mem::size_of::<Point>());
    assert!(std::mem::size_of::<TextPathSegment>() == std::mem::size_of::<PathSegment>());
};

#[inline]
unsafe fn opt_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn opt_lut<'a>(ptr: *const u8) -> Option<&'a [u8; 256]> {
    if ptr.is_null() {
        None
    } else {
        slice::from_raw_parts(ptr, 256).try_into().ok()
    }
}

// ============================================================================
// SkFont / SkFont_serial / SkFontMetricsPriv / SkFontPriv
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_valid_size(size: f32) -> f32 {
    font::valid_size(size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_set_clear_mask(bits: u8, cond: bool, mask: u8) -> u8 {
    font::set_clear_mask(bits, cond, mask)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_has_some_aa(edging: u8) -> bool {
    font::has_some_anti_aliasing(edging)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_setup_for_as_paths(
    flags: u8,
    edging: u8,
    size: f32,
) -> SetupForAsPathsResult {
    font::setup_for_as_paths(flags, edging, size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_get_bounds(
    size: f32,
    scale_x: f32,
    skew_x: f32,
    typeface_bounds: *const Rect,
    out: *mut Rect,
) {
    if !typeface_bounds.is_null() && !out.is_null() {
        *out = font::get_font_bounds(size, scale_x, skew_x, *typeface_bounds);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_approx_transformed_size(
    font_size: f32,
    matrix: *const Matrix,
    text_location: *const SkiaRsPoint,
) -> f32 {
    if matrix.is_null() || text_location.is_null() {
        return 0.0;
    }
    font::approximate_transformed_text_size(font_size, &*matrix, (*text_location).into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_count_elements(
    text: *const u8,
    byte_length: usize,
    encoding: i32,
) -> usize {
    let Some(enc) = TextEncoding::from_i32(encoding) else {
        return 0;
    };
    if text.is_null() {
        return match enc {
            TextEncoding::Utf8 | TextEncoding::Utf16 => (-1isize) as usize,
            TextEncoding::Utf32 => byte_length >> 2,
            TextEncoding::GlyphId => byte_length >> 1,
        };
    }
    font::count_text_elements(
        slice::from_raw_parts(text, byte_length),
        enc,
        ((text as usize) & 1) == 0,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_decode_to_utf32(
    text: *const u8,
    byte_length: usize,
    encoding: i32,
    out: *mut i32,
    out_len: usize,
) -> usize {
    let Some(enc) = TextEncoding::from_i32(encoding) else {
        return 0;
    };
    if text.is_null() || out.is_null() || byte_length == 0 || out_len == 0 {
        return 0;
    }
    font::decode_text_to_utf32(
        slice::from_raw_parts(text, byte_length),
        enc,
        slice::from_raw_parts_mut(out, out_len),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_measure_glyphs(
    advances_x: *const f32,
    rects: *const Rect,
    count: usize,
    strike_to_source_scale: f32,
    out_bounds: *mut Rect,
) -> f32 {
    if count == 0 || advances_x.is_null() {
        if !out_bounds.is_null() {
            *out_bounds = Rect::make_empty();
        }
        return 0.0;
    }
    let adv = slice::from_raw_parts(advances_x, count);
    let rect_slice = (!rects.is_null() && !out_bounds.is_null())
        .then(|| slice::from_raw_parts(rects, count));
    let bounds_opt = (!out_bounds.is_null()).then(|| &mut *out_bounds);
    font::measure_glyphs(adv, rect_slice, strike_to_source_scale, bounds_opt)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scale_rects(rects: *mut Rect, count: usize, s: f32) {
    if !rects.is_null() && count != 0 {
        font::scale_rects_in_place(slice::from_raw_parts_mut(rects, count), s);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_accumulate_positions(
    advances: *const SkiaRsPoint,
    count: usize,
    scale: f32,
    origin: *const SkiaRsPoint,
    out_pos: *mut SkiaRsPoint,
) {
    if count == 0 || advances.is_null() || origin.is_null() || out_pos.is_null() {
        return;
    }
    font::accumulate_positions(
        slice::from_raw_parts(advances as *const Point, count),
        scale,
        (*origin).into(),
        slice::from_raw_parts_mut(out_pos as *mut Point, count),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_accumulate_x_positions(
    advances_x: *const f32,
    count: usize,
    scale: f32,
    origin: f32,
    out_xpos: *mut f32,
) {
    if count == 0 || advances_x.is_null() || out_xpos.is_null() {
        return;
    }
    font::accumulate_x_positions(
        slice::from_raw_parts(advances_x, count),
        scale,
        origin,
        slice::from_raw_parts_mut(out_xpos, count),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyphs_to_unichars(
    glyphs: *const u16,
    count: usize,
    glyph_to_unicode: *const i32,
    num_glyphs_in_typeface: usize,
    out_unichars: *mut i32,
) {
    if count == 0 || glyphs.is_null() || out_unichars.is_null() {
        return;
    }
    font::glyphs_to_unichars(
        slice::from_raw_parts(glyphs, count),
        opt_slice(glyph_to_unicode, num_glyphs_in_typeface),
        slice::from_raw_parts_mut(out_unichars, count),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scale_font_metrics(metrics: *mut FontMetrics, scale: f32) {
    if !metrics.is_null() {
        font::scale_font_metrics(&mut *metrics, scale);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_metrics_spacing(metrics: *const FontMetrics) -> f32 {
    if metrics.is_null() { 0.0 } else { (*metrics).spacing() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_pack_serial(
    size: f32,
    scale_x: f32,
    skew_x: f32,
    flags: u8,
    edging: u8,
    hinting: u8,
    has_typeface: bool,
) -> FontSerialPackResult {
    font::pack_font_serial(size, scale_x, skew_x, flags, edging, hinting, has_typeface)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_unpack_serial(packed: u32) -> FontSerialUnpackResult {
    font::unpack_font_serial(packed)
}

// ============================================================================
// SkFontStream (SFNT / TTC)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_sfnt_count_ttc_entries(
    header_bytes: *const u8,
    len: usize,
) -> i32 {
    if header_bytes.is_null() {
        return 0;
    }
    sfnt::count_ttc_entries(slice::from_raw_parts(header_bytes, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_sfnt_probe_shared_header(
    header_bytes: *const u8,
    len: usize,
) -> SfntHeaderProbeResult {
    if header_bytes.is_null() {
        return SfntHeaderProbeResult::default();
    }
    match sfnt::probe_shared_header(slice::from_raw_parts(header_bytes, len)) {
        Some(p) => SfntHeaderProbeResult {
            ok: true,
            is_collection: p.is_collection,
            ttc_count: p.ttc_count,
            ttc_offset0: p.ttc_offset0,
            single_num_tables: p.single_num_tables,
        },
        None => SfntHeaderProbeResult::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_sfnt_parse_num_tables(
    sfnt_header_bytes: *const u8,
    len: usize,
    out_count: *mut u16,
) -> bool {
    if sfnt_header_bytes.is_null() || out_count.is_null() {
        return false;
    }
    match sfnt::parse_sfnt_num_tables(slice::from_raw_parts(sfnt_header_bytes, len)) {
        Some(n) => {
            *out_count = n;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_sfnt_parse_ttc_offset(
    ttc_header_bytes: *const u8,
    len: usize,
    ttc_index: usize,
    out_offset: *mut u32,
) -> bool {
    if ttc_header_bytes.is_null() || out_offset.is_null() {
        return false;
    }
    match sfnt::parse_ttc_entry_offset(slice::from_raw_parts(ttc_header_bytes, len), ttc_index) {
        Some(off) => {
            *out_offset = off;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_sfnt_extract_tags(
    dir_bytes: *const u8,
    dir_len: usize,
    count: usize,
    out_tags: *mut u32,
    out_len: usize,
) -> usize {
    if dir_bytes.is_null() || count == 0 {
        return count;
    }
    let tags = if out_tags.is_null() || out_len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(out_tags, out_len)
    };
    sfnt::extract_table_tags(slice::from_raw_parts(dir_bytes, dir_len), count, tags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_sfnt_find_table_range(
    dir_bytes: *const u8,
    dir_len: usize,
    count: usize,
    tag: u32,
    offset: usize,
    length: usize,
) -> TableRangeResult {
    if dir_bytes.is_null() || count == 0 {
        return TableRangeResult::default();
    }
    sfnt::find_table_range(slice::from_raw_parts(dir_bytes, dir_len), count, tag, offset, length)
}

// ============================================================================
// SkFontDescriptor / SkFontMgr / SkTypeface / SkTypefaceCache
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_style_width_for_axis(width: f32) -> i32 {
    font_descriptor::font_style_width_for_width_axis_value(width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_width_axis_for_style(width: i32) -> f32 {
    font_descriptor::font_width_axis_value_for_style_width(width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_descriptor_unpack_style_bits(
    style_bits: usize,
) -> DescriptorStyleAxes {
    font_descriptor::unpack_descriptor_style_bits(style_bits)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_descriptor_pack_style(
    weight: i32,
    width: i32,
    slant: u8,
) -> DescriptorStylePackResult {
    let (style_bits, axes) = font_descriptor::pack_descriptor_style(TextFontStyle {
        weight,
        width,
        slant,
    });
    DescriptorStylePackResult { style_bits, axes }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_style_from_axes(
    axes: DescriptorStyleAxes,
) -> TextFontStyle {
    font_descriptor::font_style_from_axes(axes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_font_style_from_model(
    coords: *const VariationCoordinate,
    count: usize,
) -> TextFontStyle {
    font_descriptor::font_style_from_model(opt_slice(coords, count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_set_model_from_style(
    weight: i32,
    width: i32,
    slant: u8,
    out_model: *mut VariationCoordinate,
) {
    if !out_model.is_null() {
        let model = font_descriptor::set_model_from_font_style(TextFontStyle {
            weight,
            width,
            slant,
        });
        slice::from_raw_parts_mut(out_model, 4).copy_from_slice(&model);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_css3_match_best_index(
    pattern_weight: i32,
    pattern_width: i32,
    pattern_slant: u8,
    candidates: *const TextFontStyle,
    count: usize,
) -> usize {
    if candidates.is_null() || count == 0 {
        return 0;
    }
    font_descriptor::match_style_css3_best_index(
        TextFontStyle {
            weight: pattern_weight,
            width: pattern_width,
            slant: pattern_slant,
        },
        slice::from_raw_parts(candidates, count),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_should_serialize_typeface_data(
    behavior: i32,
    is_local_data: bool,
) -> bool {
    SerializeBehavior::from_i32(behavior)
        .map(|b| b.should_serialize_data(is_local_data))
        .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_os2_fstype_to_advanced_flags(b0: u8, b1: u8) -> u8 {
    font_descriptor::os2_fstype_to_advanced_flags([b0, b1])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_next_typeface_id_checked(
    id: u64,
    out_id: *mut u32,
) -> bool {
    match font_descriptor::next_typeface_id_checked(id) {
        Some(v) => {
            if !out_id.is_null() {
                *out_id = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_typeface_cache_purge_count(
    current_size: i32,
    limit: i32,
) -> i32 {
    font_descriptor::typeface_cache_purge_count(current_size, limit)
}

// ============================================================================
// SkGlyph / SkGlyphDigest / SkGlyphPositionRoundingSpec
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_format_alignment(format: u8) -> usize {
    MaskFormat::from_u8(format).map(glyph::format_alignment).unwrap_or(1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_row_bytes(width: i32, format: u8) -> usize {
    MaskFormat::from_u8(format).map(|f| glyph::format_row_bytes(width, f)).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_image_size(
    width: u16,
    height: u16,
    format: u8,
) -> usize {
    MaskFormat::from_u8(format).map(|f| glyph::glyph_image_size(width, height, f)).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_pack_metrics(
    packed_id: u32,
    advance_x: f32,
    advance_y: f32,
    width: u16,
    height: u16,
    left: i16,
    top: i16,
    mask_format: u8,
) -> PackedGlyphMetrics {
    glyph::pack_glyph_metrics(packed_id, advance_x, advance_y, width, height, left, top, mask_format)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_unpack_metrics(
    packed: PackedGlyphMetrics,
) -> GlyphUnpackResult {
    match glyph::unpack_glyph_metrics(packed) {
        Some(metrics) => GlyphUnpackResult { ok: true, metrics },
        None => GlyphUnpackResult::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_drawable_tag_allowed(tag: u32) -> bool {
    glyph::is_allowed_glyph_drawable_tag(tag)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_digest_init_actions(is_empty: bool) -> u32 {
    glyph::init_digest_actions(is_empty)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_fits_in_atlas(width: u16, height: u16) -> bool {
    glyph::fits_in_atlas(width, height)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_rounding_spec(
    is_subpixel: bool,
    axis_alignment: u32,
) -> GlyphPositionRoundingSpec {
    GlyphPositionRoundingSpec::new(
        is_subpixel,
        AxisAlignment::from_u32(axis_alignment).unwrap_or(AxisAlignment::None),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyph_calculate_path_gap(
    top_offset: f32,
    bottom_offset: f32,
    segments: *const TextPathSegment,
    count: usize,
    out_interval: *mut f32,
) {
    if out_interval.is_null() {
        return;
    }
    let segs = opt_slice(segments as *const PathSegment, count);
    let [l, r] = glyph::calculate_path_gap(top_offset, bottom_offset, segs);
    *out_interval = l;
    *out_interval.add(1) = r;
}

// ============================================================================
// SkScalerContext / SkScalerContextRec
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_preprocess_post_filter(
    rec: *mut ScalerContextRec,
    has_mask_filter: bool,
) {
    if !rec.is_null() {
        (*rec).preprocess_post_filter(has_mask_filter);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_make(
    params: MakeRecParams,
    device_matrix: *const Matrix,
    out_rec: *mut ScalerContextRec,
) {
    if !device_matrix.is_null() && !out_rec.is_null() {
        *out_rec = scaler_context::make_scaler_context_rec(&params, &*device_matrix);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_get_matrix_from_2x2(
    rec: *const ScalerContextRec,
    out: *mut Matrix,
) {
    if !rec.is_null() && !out.is_null() {
        *out = (*rec).get_matrix_from_2x2();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_get_local_matrix(
    rec: *const ScalerContextRec,
    out: *mut Matrix,
) {
    if !rec.is_null() && !out.is_null() {
        *out = (*rec).get_local_matrix();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_get_single_matrix(
    rec: *const ScalerContextRec,
    out: *mut Matrix,
) {
    if !rec.is_null() && !out.is_null() {
        *out = (*rec).get_single_matrix();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_compute_matrices(
    rec: *const ScalerContextRec,
    pre_matrix_scale: i32,
    out_s: *mut SkiaRsPoint,
    out_s_a: *mut Matrix,
    out_gs_a: *mut Matrix,
    out_g_inv: *mut Matrix,
    out_a: *mut Matrix,
) -> bool {
    if rec.is_null() || out_s.is_null() || out_s_a.is_null() {
        return false;
    }
    let pms = PreMatrixScale::from_i32(pre_matrix_scale).unwrap_or(PreMatrixScale::Full);
    (*rec).compute_matrices(
        pms,
        &mut *(out_s as *mut Point),
        &mut *out_s_a,
        (!out_gs_a.is_null()).then(|| &mut *out_gs_a),
        (!out_g_inv.is_null()).then(|| &mut *out_g_inv),
        (!out_a.is_null()).then(|| &mut *out_a),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_axis_alignment(
    rec: *const ScalerContextRec,
) -> u32 {
    if rec.is_null() {
        AxisAlignment::None as u32
    } else {
        (*rec).compute_axis_alignment_for_h_text() as u32
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_set_luminance_color(
    rec: *mut ScalerContextRec,
    color: u32,
) {
    if !rec.is_null() {
        (*rec).set_luminance_color(color);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_rec_use_stroke_for_fake_bold(
    rec: *mut ScalerContextRec,
) {
    if !rec.is_null() {
        (*rec).use_stroke_for_fake_bold();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_saturate_bounds_rect(
    rect: *const Rect,
) -> SaturatedGlyphBounds {
    if rect.is_null() {
        SaturatedGlyphBounds::default()
    } else {
        scaler_context::saturate_glyph_bounds_rect(*rect)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_saturate_bounds_irect(
    irect: *const IRect,
) -> SaturatedGlyphBounds {
    if irect.is_null() {
        SaturatedGlyphBounds::default()
    } else {
        scaler_context::saturate_glyph_bounds_irect(*irect)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_generate_metrics_from_path_bounds(
    mask_format: u8,
    bounds: *const Rect,
    vertical_lcd: bool,
    a8_from_lcd: bool,
    hairline: bool,
) -> SaturatedGlyphBounds {
    if bounds.is_null() {
        return SaturatedGlyphBounds::default();
    }
    scaler_context::generate_metrics_from_path_bounds(
        mask_format,
        *bounds,
        vertical_lcd,
        a8_from_lcd,
        hairline,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_plan_image_from_path(
    bounds: *const IRect,
    format: u8,
    vertical_lcd: bool,
    a8_from_lcd: bool,
    samples_per_pixel: i32,
) -> PathMaskRasterPlan {
    let b = if bounds.is_null() { IRect::make_empty() } else { *bounds };
    scaler_context::plan_generate_image_from_path(
        b,
        format,
        vertical_lcd,
        a8_from_lcd,
        samples_per_pixel,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_apply_lut_a8(
    dst: *mut u8,
    row_bytes: usize,
    width: usize,
    height: usize,
    lut: *const u8,
) {
    if dst.is_null() || width == 0 || height == 0 {
        return;
    }
    if let Some(lut_arr) = opt_lut(lut) {
        let dst_slice = slice::from_raw_parts_mut(dst, row_bytes.saturating_mul(height));
        scaler_context::apply_lut_to_a8_mask(dst_slice, row_bytes, width, height, lut_arr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_pack_a8_to_a1(
    dst: *mut u8,
    dst_rb: usize,
    src: *const u8,
    src_rb: usize,
    width: usize,
    height: usize,
) {
    if dst.is_null() || src.is_null() || width == 0 || height == 0 {
        return;
    }
    scaler_context::pack_a8_to_a1(
        slice::from_raw_parts_mut(dst, dst_rb.saturating_mul(height)),
        dst_rb,
        slice::from_raw_parts(src, src_rb.saturating_mul(height)),
        src_rb,
        width,
        height,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_pack_4xh_to_mask(
    src: *const u8,
    src_width: usize,
    src_height: usize,
    src_rb: usize,
    dst: *mut u8,
    dst_rb: usize,
    dst_byte_size: usize,
    to_a8: bool,
    preblend_r: *const u8,
    preblend_g: *const u8,
    preblend_b: *const u8,
    do_bgr: bool,
    do_vert: bool,
) {
    if src.is_null() || dst.is_null() || src_height == 0 {
        return;
    }
    scaler_context::pack_4xh_to_mask(
        slice::from_raw_parts(src, src_rb.saturating_mul(src_height)),
        src_width,
        src_height,
        src_rb,
        slice::from_raw_parts_mut(dst, dst_byte_size),
        dst_rb,
        to_a8,
        opt_lut(preblend_r),
        opt_lut(preblend_g),
        opt_lut(preblend_b),
        do_bgr,
        do_vert,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_pack_3xh_to_mask(
    src: *const u8,
    src_width: usize,
    src_height: usize,
    src_rb: usize,
    dst: *mut u8,
    dst_rb: usize,
    dst_byte_size: usize,
    preblend_r: *const u8,
    preblend_g: *const u8,
    preblend_b: *const u8,
    do_bgr: bool,
    do_vert: bool,
) {
    if src.is_null() || dst.is_null() || src_height == 0 {
        return;
    }
    scaler_context::pack_3xh_to_mask(
        slice::from_raw_parts(src, src_rb.saturating_mul(src_height)),
        src_width,
        src_height,
        src_rb,
        slice::from_raw_parts_mut(dst, dst_byte_size),
        dst_rb,
        opt_lut(preblend_r),
        opt_lut(preblend_g),
        opt_lut(preblend_b),
        do_bgr,
        do_vert,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_scaler_clip_copy_filtered_mask(
    src: *const u8,
    src_total_bytes: usize,
    src_bounds: *const IRect,
    src_rb: usize,
    src_format: u8,
    src_plane_bytes: usize,
    dst: *mut u8,
    dst_total_bytes: usize,
    dst_bounds: *const IRect,
    dst_rb: usize,
    dst_format: u8,
    dst_plane_bytes: usize,
) {
    if src.is_null() || dst.is_null() || src_bounds.is_null() || dst_bounds.is_null() {
        return;
    }
    scaler_context::clip_and_copy_filtered_mask(
        slice::from_raw_parts(src, src_total_bytes),
        *src_bounds,
        src_rb,
        src_format,
        src_plane_bytes,
        slice::from_raw_parts_mut(dst, dst_total_bytes),
        *dst_bounds,
        dst_rb,
        dst_format,
        dst_plane_bytes,
    );
}

// ============================================================================
// SkStrike / SkStrikeCache / SkStrikeSpec / SkStrikeRef
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_strike_should_draw_as_path(
    paint_style: u8,
    stroke_width: f32,
    font_size: f32,
    font_scale_x: f32,
    font_skew_x: f32,
    view_matrix: *const Matrix,
) -> bool {
    if view_matrix.is_null() {
        return false;
    }
    strike::should_draw_as_path(
        paint_style,
        stroke_width,
        font_size,
        font_scale_x,
        font_skew_x,
        &*view_matrix,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_strike_purge_targets(
    total_memory_used: usize,
    cache_size_limit: usize,
    min_bytes_needed: usize,
    cache_count: i32,
    cache_count_limit: i32,
    pinner_count: i32,
    check_pinners: bool,
) -> StrikePurgeTargets {
    strike::compute_strike_purge_targets(
        total_memory_used,
        cache_size_limit,
        min_bytes_needed,
        cache_count,
        cache_count_limit,
        pinner_count,
        check_pinners,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_strike_sanitize_font_name(bytes: *mut u8, len: usize) {
    if !bytes.is_null() && len != 0 {
        strike::sanitize_font_name_for_dump(slice::from_raw_parts_mut(bytes, len));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_strike_strided_span_len(count: u32, stride_32: u32) -> usize {
    strike::strided_span_len(count, stride_32)
}

// ============================================================================
// SkTextBlob / GlyphRun / SkGlyphRunPainter / SkTextUtils
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_blob_scalars_per_glyph(positioning: u8) -> u32 {
    GlyphPositioning::from_u8(positioning)
        .map(text_blob::scalars_per_glyph)
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_blob_run_pos_count(
    glyph_count: u32,
    positioning: u8,
    out_ok: *mut bool,
) -> usize {
    let pos = GlyphPositioning::from_u8(positioning).unwrap_or(GlyphPositioning::Default);
    let res = text_blob::run_record_pos_count(glyph_count, pos);
    if !out_ok.is_null() {
        *out_ok = res.is_some();
    }
    res.unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_blob_run_storage_size(
    run_record_size: usize,
    ptr_size: usize,
    glyph_count: u32,
    text_size: u32,
    positioning: u8,
    out_ok: *mut bool,
) -> usize {
    let pos = GlyphPositioning::from_u8(positioning).unwrap_or(GlyphPositioning::Default);
    let res =
        text_blob::run_record_storage_size(run_record_size, ptr_size, glyph_count, text_size, pos);
    if !out_ok.is_null() {
        *out_ok = res.is_some();
    }
    res.unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_blob_tight_run_bounds(
    positioning: u8,
    glyph_bounds: *const Rect,
    glyph_count: usize,
    scalars: *const f32,
    offset: *const SkiaRsPoint,
    out: *mut Rect,
) {
    if out.is_null() || offset.is_null() {
        return;
    }
    let Some(pos) = GlyphPositioning::from_u8(positioning) else {
        *out = Rect::make_empty();
        return;
    };
    let off: Point = (*offset).into();
    if glyph_count == 0 || glyph_bounds.is_null() || scalars.is_null() {
        *out = Rect::make_empty().make_offset(off.x, off.y);
        return;
    }
    let spg = text_blob::scalars_per_glyph(pos) as usize;
    *out = text_blob::tight_run_bounds(
        pos,
        slice::from_raw_parts(glyph_bounds, glyph_count),
        slice::from_raw_parts(scalars, glyph_count * spg),
        off,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_blob_conservative_run_bounds(
    positioning: u8,
    glyph_count: usize,
    scalars: *const f32,
    font_bounds: *const Rect,
    offset: *const SkiaRsPoint,
    out: *mut Rect,
) {
    if out.is_null()
        || font_bounds.is_null()
        || offset.is_null()
        || scalars.is_null()
        || glyph_count == 0
    {
        return;
    }
    let Some(pos) = GlyphPositioning::from_u8(positioning) else {
        *out = Rect::make_empty();
        return;
    };
    let spg = text_blob::scalars_per_glyph(pos) as usize;
    *out = text_blob::conservative_run_bounds(
        pos,
        glyph_count,
        slice::from_raw_parts(scalars, glyph_count * spg),
        *font_bounds,
        (*offset).into(),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_blob_validate_deserial_run_sizes(
    glyph_count: i32,
    positioning: u8,
    extended: bool,
    text_size: i32,
    available_bytes: usize,
) -> RunDeserialSizes {
    match GlyphPositioning::from_u8(positioning) {
        Some(pos) => text_blob::validate_deserialized_run_sizes(
            glyph_count,
            pos,
            extended,
            text_size,
            available_bytes,
        ),
        None => RunDeserialSizes::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_blob_validate_clusters(
    clusters: *const u32,
    count: usize,
    text_size: u32,
) -> bool {
    if clusters.is_null() || count == 0 {
        return true;
    }
    text_blob::validate_clusters(slice::from_raw_parts(clusters, count), text_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyphrun_conservative_bounds(
    font_bounds: *const Rect,
    positions: *const SkiaRsPoint,
    pos_count: usize,
    scaled_rotations: *const SkiaRsPoint,
    sr_count: usize,
    out: *mut Rect,
) {
    if font_bounds.is_null() || positions.is_null() || out.is_null() {
        return;
    }
    *out = text_blob::glyphrun_conservative_bounds(
        *font_bounds,
        slice::from_raw_parts(positions as *const Point, pos_count),
        opt_slice(scaled_rotations as *const Point, sr_count),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_glyphrun_tight_bounds(
    glyph_rects: *const Rect,
    positions: *const SkiaRsPoint,
    count: usize,
    scaled_rotations: *const SkiaRsPoint,
    sr_count: usize,
    strike_to_source_scale: f32,
    out: *mut Rect,
) {
    if glyph_rects.is_null() || positions.is_null() || out.is_null() {
        return;
    }
    *out = text_blob::glyphrun_tight_bounds(
        slice::from_raw_parts(glyph_rects, count),
        slice::from_raw_parts(positions as *const Point, count),
        opt_slice(scaled_rotations as *const Point, sr_count),
        strike_to_source_scale,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_painter_scaler_flags(gamma_is_linear: bool) -> u32 {
    text_blob::compute_scaler_context_flags(gamma_is_linear)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_painter_quantize_direct_mask(
    glyph_id: u16,
    pos: *const SkiaRsPoint,
    pos_matrix_with_rounding: *const Matrix,
    ignore_pos_field_mask: *const IPoint,
) -> DirectMaskQuantized {
    if pos.is_null() || pos_matrix_with_rounding.is_null() || ignore_pos_field_mask.is_null() {
        return DirectMaskQuantized::default();
    }
    text_blob::quantize_direct_mask_glyph(
        glyph_id,
        (*pos).into(),
        &*pos_matrix_with_rounding,
        *ignore_pos_field_mask,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_painter_quantize_direct_mask_batch(
    glyph_ids: *const u16,
    positions: *const SkiaRsPoint,
    count: usize,
    pos_matrix_with_rounding: *const Matrix,
    ignore_pos_field_mask: *const IPoint,
    out: *mut DirectMaskQuantized,
) {
    if count == 0
        || glyph_ids.is_null()
        || positions.is_null()
        || pos_matrix_with_rounding.is_null()
        || ignore_pos_field_mask.is_null()
        || out.is_null()
    {
        return;
    }
    text_blob::quantize_direct_mask_batch(
        slice::from_raw_parts(glyph_ids, count),
        slice::from_raw_parts(positions as *const Point, count),
        &*pos_matrix_with_rounding,
        *ignore_pos_field_mask,
        slice::from_raw_parts_mut(out, count),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_painter_perspective_max_scale(
    glyph_rects: *const Rect,
    positions: *const SkiaRsPoint,
    count: usize,
    draw_origin: *const SkiaRsPoint,
    position_matrix: *const Matrix,
    font_size: f32,
) -> f32 {
    if glyph_rects.is_null()
        || positions.is_null()
        || draw_origin.is_null()
        || position_matrix.is_null()
        || count == 0
    {
        return -f32::MAX;
    }
    text_blob::compute_perspective_bitmap_max_scale(
        slice::from_raw_parts(glyph_rects, count),
        slice::from_raw_parts(positions as *const Point, count),
        (*draw_origin).into(),
        &*position_matrix,
        font_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_intercept_setup(
    has_path_effect: bool,
    font_size: f32,
    paint_style: u8,
    stroke_width: f32,
) -> InterceptSetup {
    text_blob::compute_intercept_setup(has_path_effect, font_size, paint_style, stroke_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_text_utils_align_x(x: f32, width: f32, align: i32) -> f32 {
    text_blob::align_text_x(x, width, TextAlign::from_i32(align).unwrap_or(TextAlign::Left))
}
