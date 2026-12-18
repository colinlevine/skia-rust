//! C++/Obj-C++/Rust FFI bindings for `skia-rs-apple-ports` (`P6B.9`:
//! Apple macOS / iOS CoreText, CoreGraphics, Utils, Shaper, Unicode, Audio & GL ports).

use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::slice;

use skia_rs_apple_ports::{
    cg_utils::{self, CgFormatPlan},
    ct_font::{self, SmoothBehavior},
    font_style::{
        self, AppleFontStyle, FilterRecInput, FilterRecOutput, ResolvedVariationAxis,
        SfntHeaderLayout, VariationCoord,
    },
    image_cg::{self, ImageCgHeaderPlan},
    platform_misc::{self, AppleAudioState},
    scaler_ct::{self, Os2FontMetricsPatch, PathGeometrySink, PathSinkVerb},
    shaper_ct::{self, Utf16ToUtf8Map, WordBreakStep},
    unicode_apple::{self, AppleBreakIteratorState, ClampedUtf16ToUtf8Mapper},
};

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

// ============================================================================
// 1. CoreText font smoothing, weight tables, OS/2 probing & exact copy
//    (`src/utils/mac/SkCTFont.cpp`, `src/utils/mac/SkCTFontCreateExactCopy.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_spider_font_data(
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) {
    if !out_ptr.is_null() {
        *out_ptr = ct_font::SPIDER_SYMBOL_TTF.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = ct_font::SPIDER_SYMBOL_TTF.len();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_classify_smooth_behavior(
    no_smooth: *const u32,
    smooth: *const u32,
    pixel_count: usize,
) -> u32 {
    let a = slice_from_raw(no_smooth, pixel_count);
    let b = slice_from_raw(smooth, pixel_count);
    ct_font::classify_smooth_behavior(a, b) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_default_ns_font_weights(out_weights: *mut f64) {
    if !out_weights.is_null() {
        let dst = slice::from_raw_parts_mut(out_weights, 11);
        dst.copy_from_slice(&ct_font::DEFAULT_NS_FONT_WEIGHTS);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_default_data_font_weights(out_weights: *mut f64) {
    if !out_weights.is_null() {
        let dst = slice::from_raw_parts_mut(out_weights, 11);
        dst.copy_from_slice(&ct_font::DEFAULT_DATA_FONT_WEIGHTS);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_find_os2_table_offset(
    sfnt: *const u8,
    sfnt_len: usize,
    out_offset: *mut usize,
) -> bool {
    let bytes = slice_from_raw(sfnt, sfnt_len);
    match ct_font::find_os2_table_offset(bytes) {
        Some(off) => {
            if !out_offset.is_null() {
                *out_offset = off;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_patch_os2_weight_class(
    sfnt: *mut u8,
    sfnt_len: usize,
    os2_offset: usize,
    index: usize,
) -> bool {
    let bytes = slice_from_raw_mut(sfnt, sfnt_len);
    ct_font::patch_os2_weight_class(bytes, os2_offset, index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_finalize_data_font_weights(
    weights: *mut f64,
) -> bool {
    if weights.is_null() {
        return false;
    }
    let slice = slice::from_raw_parts_mut(weights, 11);
    let mut arr = [0.0f64; 11];
    arr.copy_from_slice(slice);
    if ct_font::finalize_data_font_weights(&mut arr) {
        slice.copy_from_slice(&arr);
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_resolve_exact_copy_opsz(
    variation_is_set: bool,
    variation_value: f64,
    has_base_attr: bool,
    base_attr_value: f64,
    base_font_size: f64,
) -> f64 {
    ct_font::resolve_exact_copy_opsz(
        variation_is_set,
        variation_value,
        has_base_attr,
        base_attr_value,
        base_font_size,
    )
}

// ============================================================================
// 2. CoreGraphics bitmap/image utilities (`src/utils/mac/SkCreateCGImageRef.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsCgFormatPlan {
    pub valid: bool,
    pub bits_per_component: u32,
    pub byte_order: u8,
    pub alpha_info: u8,
    pub upscale_to_32: bool,
}

impl From<CgFormatPlan> for ApplePortsCgFormatPlan {
    fn from(p: CgFormatPlan) -> Self {
        Self {
            valid: p.valid,
            bits_per_component: p.bits_per_component,
            byte_order: p.byte_order as u8,
            alpha_info: p.alpha_info as u8,
            upscale_to_32: p.upscale_to_32,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_plan_cg_image_format(
    color_type: i32,
    alpha_type: i32,
) -> ApplePortsCgFormatPlan {
    cg_utils::plan_cg_image_format(color_type, alpha_type).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_plan_cg_context_format(
    color_type: i32,
    alpha_type: i32,
) -> ApplePortsCgFormatPlan {
    cg_utils::plan_cg_context_format(color_type, alpha_type).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_cg_alpha_info_is_known_opaque(
    cg_alpha_info: u32,
) -> bool {
    cg_utils::cg_alpha_info_is_known_opaque(cg_alpha_info)
}

// ============================================================================
// 3. ImageIO / CoreGraphics image generator (`src/ports/SkImageGeneratorCG.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsImageCgHeaderPlan {
    pub width: i32,
    pub height: i32,
    pub alpha_type: i32,
    pub origin: i32,
    pub swaps_width_height: bool,
}

impl From<ImageCgHeaderPlan> for ApplePortsImageCgHeaderPlan {
    fn from(p: ImageCgHeaderPlan) -> Self {
        Self {
            width: p.width,
            height: p.height,
            alpha_type: p.alpha_type,
            origin: p.origin,
            swaps_width_height: p.swaps_width_height,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_plan_image_cg_header(
    raw_width: i32,
    raw_height: i32,
    has_alpha: bool,
    has_orientation: bool,
    raw_orientation: i32,
) -> ApplePortsImageCgHeaderPlan {
    image_cg::plan_image_cg_header(
        raw_width,
        raw_height,
        has_alpha,
        has_orientation,
        raw_orientation,
    )
    .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_validate_image_cg_get_pixels(
    dst_is_n32: bool,
    dst_alpha_type: i32,
    src_alpha_type: i32,
) -> bool {
    image_cg::validate_image_cg_get_pixels(dst_is_n32, dst_alpha_type, src_alpha_type)
}

// ============================================================================
// 4. CoreText FontMgr & Typeface (`SkFontMgr_mac_ct.cpp`, `SkTypeface_mac_ct.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl From<ApplePortsFontStyle> for AppleFontStyle {
    fn from(s: ApplePortsFontStyle) -> Self {
        Self {
            weight: s.weight,
            width: s.width,
            slant: s.slant,
        }
    }
}

impl From<AppleFontStyle> for ApplePortsFontStyle {
    fn from(s: AppleFontStyle) -> Self {
        Self {
            weight: s.weight,
            width: s.width,
            slant: s.slant,
        }
    }
}

#[inline]
unsafe fn read_weight_table(ptr: *const f64) -> [f64; 11] {
    if ptr.is_null() {
        ct_font::DEFAULT_NS_FONT_WEIGHTS
    } else {
        let mut out = [0.0f64; 11];
        out.copy_from_slice(slice::from_raw_parts(ptr, 11));
        out
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_ct_weight_for_css_weight(
    css_weight: i32,
    ns_weights: *const f64,
) -> f64 {
    let table = read_weight_table(ns_weights);
    font_style::ct_weight_for_css_weight(css_weight, &table)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_css_weight_for_ct_weight(
    ct_weight: f64,
    weights: *const f64,
) -> i32 {
    let table = read_weight_table(weights);
    font_style::css_weight_for_ct_weight(ct_weight, &table)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_ct_width_for_css_width(css_width: i32) -> f64 {
    font_style::ct_width_for_css_width(css_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_css_width_for_ct_width(ct_width: f64) -> i32 {
    font_style::css_width_for_ct_width(ct_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_ct_slant_for_sk_slant(slant: u8) -> f64 {
    font_style::ct_slant_for_sk_slant(slant)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_style_from_ct_traits(
    ct_weight: f64,
    ct_width: f64,
    ct_slant: f64,
    weights: *const f64,
) -> ApplePortsFontStyle {
    let table = read_weight_table(weights);
    font_style::style_from_ct_traits(ct_weight, ct_width, ct_slant, &table).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_map_css_family_name(
    name: *const c_char,
) -> *const c_char {
    if name.is_null() {
        return ptr::null();
    }
    let Ok(s) = CStr::from_ptr(name).to_str() else {
        return name;
    };
    match font_style::map_css_family_name(s) {
        "Helvetica" if s != "Helvetica" => b"Helvetica\0".as_ptr() as *const c_char,
        "Times" if s != "Times" => b"Times\0".as_ptr() as *const c_char,
        "Courier" if s != "Courier" => b"Courier\0".as_ptr() as *const c_char,
        _ => name,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compute_style_metric(
    a: ApplePortsFontStyle,
    b: ApplePortsFontStyle,
) -> i32 {
    font_style::compute_style_metric(a.into(), b.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_find_best_matching_style(
    pattern: ApplePortsFontStyle,
    candidates: *const ApplePortsFontStyle,
    count: usize,
) -> i32 {
    let raw = slice_from_raw(candidates, count);
    let converted: Vec<AppleFontStyle> = raw.iter().copied().map(Into::into).collect();
    match font_style::find_best_matching_style(pattern.into(), &converted) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_expected_symbolic_traits(
    current_traits: u32,
    style: ApplePortsFontStyle,
    bold_bit: u32,
    italic_bit: u32,
) -> u32 {
    font_style::compute_expected_symbolic_traits(current_traits, style.into(), bold_bit, italic_bit)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_should_retry_fallback_family(
    len: usize,
    first_utf16_unit: u16,
) -> bool {
    font_style::should_retry_fallback_family(len, first_utf16_unit)
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsFilterRecIn {
    pub flags: u32,
    pub mask_format: u8,
    pub hinting: u8,
    pub luminance_color: u32,
    pub smooth_behavior: u32,
    pub has_color_glyphs: bool,
    pub gamma_apply_to_a8: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsFilterRecOut {
    pub flags: u32,
    pub mask_format: u8,
    pub hinting: u8,
    pub ignore_pre_blend: bool,
    pub set_luminance_and_zero_contrast: bool,
    pub luminance_color: u32,
}

impl From<FilterRecOutput> for ApplePortsFilterRecOut {
    fn from(o: FilterRecOutput) -> Self {
        Self {
            flags: o.flags,
            mask_format: o.mask_format,
            hinting: o.hinting,
            ignore_pre_blend: o.ignore_pre_blend,
            set_luminance_and_zero_contrast: o.set_luminance_and_zero_contrast,
            luminance_color: o.luminance_color,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_filter_scaler_rec(
    input: ApplePortsFilterRecIn,
) -> ApplePortsFilterRecOut {
    let res = font_style::filter_scaler_rec(FilterRecInput {
        flags: input.flags,
        mask_format: input.mask_format,
        hinting: input.hinting,
        luminance_color: input.luminance_color,
        smooth_behavior: SmoothBehavior::from_u32(input.smooth_behavior),
        has_color_glyphs: input.has_color_glyphs,
        gamma_apply_to_a8: input.gamma_apply_to_a8,
    });
    res.into()
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsVariationCoord {
    pub axis: u32,
    pub value: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsResolvedVariationAxis {
    pub value: f64,
    pub is_opsz: bool,
    pub opsz_is_set: bool,
    pub needs_wrong_opsz: bool,
    pub wrong_opsz_value: f64,
}

impl From<ResolvedVariationAxis> for ApplePortsResolvedVariationAxis {
    fn from(r: ResolvedVariationAxis) -> Self {
        Self {
            value: r.value,
            is_opsz: r.is_opsz,
            opsz_is_set: r.opsz_is_set,
            needs_wrong_opsz: r.needs_wrong_opsz,
            wrong_opsz_value: r.wrong_opsz_value,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_resolve_variation_axis(
    tag: u32,
    min_val: f64,
    max_val: f64,
    def_val: f64,
    has_current: bool,
    current_val: f64,
    coords: *const ApplePortsVariationCoord,
    coord_count: usize,
) -> ApplePortsResolvedVariationAxis {
    let raw = slice_from_raw(coords, coord_count);
    let converted: Vec<VariationCoord> = raw
        .iter()
        .map(|c| VariationCoord {
            axis: c.axis,
            value: c.value,
        })
        .collect();
    font_style::resolve_variation_axis(
        tag,
        min_val,
        max_val,
        def_val,
        has_current,
        current_val,
        &converted,
    )
    .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_resolve_sfnt_font_type(
    ct_font_format: i32,
    table_tags: *const u32,
    tag_count: usize,
) -> u32 {
    let tags = slice_from_raw(table_tags, tag_count);
    font_style::resolve_sfnt_font_type(ct_font_format, tags)
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsSfntHeaderLayout {
    pub total_size: usize,
    pub num_tables: u16,
    pub search_range: u16,
    pub entry_selector: u16,
    pub range_shift: u16,
}

impl From<SfntHeaderLayout> for ApplePortsSfntHeaderLayout {
    fn from(l: SfntHeaderLayout) -> Self {
        Self {
            total_size: l.total_size,
            num_tables: l.num_tables,
            search_range: l.search_range,
            entry_selector: l.entry_selector,
            range_shift: l.range_shift,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compute_sfnt_header_layout(
    table_sizes: *const usize,
    count: usize,
) -> ApplePortsSfntHeaderLayout {
    let sizes = slice_from_raw(table_sizes, count);
    font_style::compute_sfnt_header_layout(sizes).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_calc_sfnt_table_checksum(
    padded_data: *const u8,
    padded_len: usize,
    logical_len: usize,
) -> u32 {
    let bytes = slice_from_raw(padded_data, padded_len);
    font_style::calc_sfnt_table_checksum(bytes, logical_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_classify_advanced_font_type(
    has_glyf: bool,
    has_loca: bool,
    has_cff: bool,
) -> u8 {
    font_style::classify_advanced_font_type(has_glyf, has_loca, has_cff)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compute_stem_v(
    widths: *const f64,
    count: usize,
) -> i16 {
    let w = slice_from_raw(widths, count);
    font_style::compute_stem_v(w)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_utf32_to_utf16(
    unicodes: *const i32,
    count: usize,
    out_utf16: *mut u16,
    out_cap: usize,
) -> usize {
    let src = slice_from_raw(unicodes, count);
    let dst = slice_from_raw_mut(out_utf16, out_cap);
    font_style::utf32_to_utf16(src, dst)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compact_surrogate_glyphs(
    utf16_src: *const u16,
    utf16_len: usize,
    mac_glyphs: *const u16,
    mac_glyph_len: usize,
    out_glyphs: *mut u16,
    out_count: usize,
) {
    let src = slice_from_raw(utf16_src, utf16_len);
    let mac = slice_from_raw(mac_glyphs, mac_glyph_len);
    let dst = slice_from_raw_mut(out_glyphs, out_count);
    font_style::compact_surrogate_glyphs(src, mac, dst);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_charset_extra_plane_count(data_len: usize) -> usize {
    font_style::charset_extra_plane_count(data_len)
}

pub type ApplePortsPlaneCodepointFn = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        codepoint: i32,
        u16_0: u16,
        u16_1: u16,
        u16_count: usize,
    ),
>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_for_each_plane_codepoint(
    bits: *const u8,
    bits_len: usize,
    plane_index: u8,
    ctx: *mut c_void,
    cb: ApplePortsPlaneCodepointFn,
) {
    let Some(f) = cb else {
        return;
    };
    let slice = slice_from_raw(bits, bits_len);
    font_style::for_each_plane_codepoint(slice, plane_index, |cp, u16s, count| {
        f(ctx, cp, u16s[0], u16s[1], count);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_should_overwrite_glyph_unicode(existing: i32) -> bool {
    font_style::should_overwrite_glyph_unicode(existing)
}

// ============================================================================
// 5. CoreText scaler context (`src/ports/SkScalerContext_mac_ct.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_matrix_to_cg_affine(
    m9: *const f32,
    out_affine6: *mut f64,
) {
    if m9.is_null() || out_affine6.is_null() {
        return;
    }
    let mut m = [0.0f32; 9];
    m.copy_from_slice(slice::from_raw_parts(m9, 9));
    let affine = scaler_ct::matrix_to_cg_affine(&m);
    slice::from_raw_parts_mut(out_affine6, 6).copy_from_slice(&affine);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_round_offscreen_size(dimension: i32) -> i32 {
    scaler_ct::round_offscreen_size(dimension)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_cg_color_from_skcolor(
    argb: u32,
    out_rgba4: *mut f64,
) {
    if out_rgba4.is_null() {
        return;
    }
    let rgba = scaler_ct::cg_color_components_from_skcolor(argb);
    slice::from_raw_parts_mut(out_rgba4, 4).copy_from_slice(&rgba);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_decide_offscreen_aa_lcd(
    mask_format: u8,
    gen_a8_from_lcd: bool,
    out_aa: *mut bool,
    out_lcd: *mut bool,
) {
    let (aa, lcd) = scaler_ct::decide_offscreen_aa_lcd(mask_format, gen_a8_from_lcd);
    if !out_aa.is_null() {
        *out_aa = aa;
    }
    if !out_lcd.is_null() {
        *out_lcd = lcd;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compute_glyph_draw_point(
    glyph_left: i32,
    glyph_top: i32,
    glyph_height: i32,
    do_sub_pos: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    inv_xform6: *const f64,
    out_x: *mut f64,
    out_y: *mut f64,
) {
    if inv_xform6.is_null() {
        return;
    }
    let mut inv = [0.0f64; 6];
    inv.copy_from_slice(slice::from_raw_parts(inv_xform6, 6));
    let (x, y) = scaler_ct::compute_glyph_draw_point(
        glyph_left,
        glyph_top,
        glyph_height,
        do_sub_pos,
        sub_x_fixed,
        sub_y_fixed,
        &inv,
    );
    if !out_x.is_null() {
        *out_x = x;
    }
    if !out_y.is_null() {
        *out_y = y;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compute_glyph_metrics_bounds(
    origin_x: f64,
    origin_y: f64,
    width: f64,
    height: f64,
    do_sub_pos: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    out_ltrb: *mut i32,
) -> bool {
    match scaler_ct::compute_glyph_metrics_bounds(
        origin_x,
        origin_y,
        width,
        height,
        do_sub_pos,
        sub_x_fixed,
        sub_y_fixed,
    ) {
        Some(b) => {
            if !out_ltrb.is_null() {
                slice::from_raw_parts_mut(out_ltrb, 4).copy_from_slice(&b);
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_should_linearize_cg_pixels(
    mask_format: u8,
    request_smooth: bool,
    smooth_behavior: u32,
) -> bool {
    scaler_ct::should_linearize_cg_pixels(
        mask_format,
        request_smooth,
        SmoothBehavior::from_u32(smooth_behavior),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_linearize_cg_pixels(
    pixels: *mut u32,
    width: usize,
    height: usize,
    row_stride_u32: usize,
) {
    if pixels.is_null() || width == 0 || height == 0 {
        return;
    }
    let total = height.saturating_mul(row_stride_u32);
    let buf = slice::from_raw_parts_mut(pixels, total);
    scaler_ct::linearize_cg_pixels(buf, width, height, row_stride_u32);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_convert_cg_rgb_to_a8(
    src: *const u32,
    src_stride_u32: usize,
    dst: *mut u8,
    dst_row_bytes: usize,
    width: usize,
    height: usize,
    preblend_g: *const u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let src_buf = slice::from_raw_parts(src, height.saturating_mul(src_stride_u32));
    let dst_buf = slice::from_raw_parts_mut(dst, height.saturating_mul(dst_row_bytes));
    let lut = if preblend_g.is_null() {
        None
    } else {
        let mut arr = [0u8; 256];
        arr.copy_from_slice(slice::from_raw_parts(preblend_g, 256));
        Some(arr)
    };
    scaler_ct::convert_cg_rgb_to_a8(
        src_buf,
        src_stride_u32,
        dst_buf,
        dst_row_bytes,
        width,
        height,
        lut.as_ref(),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_convert_cg_rgb_to_lcd16(
    src: *const u32,
    src_stride_u32: usize,
    dst: *mut u16,
    dst_stride_u16: usize,
    width: usize,
    height: usize,
    preblend_r: *const u8,
    preblend_g: *const u8,
    preblend_b: *const u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let src_buf = slice::from_raw_parts(src, height.saturating_mul(src_stride_u32));
    let dst_buf = slice::from_raw_parts_mut(dst, height.saturating_mul(dst_stride_u16));
    let luts = if !preblend_r.is_null() && !preblend_g.is_null() && !preblend_b.is_null() {
        let mut lr = [0u8; 256];
        let mut lg = [0u8; 256];
        let mut lb = [0u8; 256];
        lr.copy_from_slice(slice::from_raw_parts(preblend_r, 256));
        lg.copy_from_slice(slice::from_raw_parts(preblend_g, 256));
        lb.copy_from_slice(slice::from_raw_parts(preblend_b, 256));
        Some((lr, lg, lb))
    } else {
        None
    };
    let lut_refs = luts.as_ref().map(|(r, g, b)| (r, g, b));
    scaler_ct::convert_cg_rgb_to_lcd16(
        src_buf,
        src_stride_u32,
        dst_buf,
        dst_stride_u16,
        width,
        height,
        lut_refs,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_convert_cg_rgb_to_bw(
    src: *const u32,
    src_stride_u32: usize,
    dst: *mut u8,
    dst_row_bytes: usize,
    width: usize,
    height: usize,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let src_buf = slice::from_raw_parts(src, height.saturating_mul(src_stride_u32));
    let dst_buf = slice::from_raw_parts_mut(dst, height.saturating_mul(dst_row_bytes));
    scaler_ct::convert_cg_rgb_to_bw(src_buf, src_stride_u32, dst_buf, dst_row_bytes, width, height);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_convert_cg_rgb_to_argb32(
    src: *const u32,
    src_stride_u32: usize,
    dst: *mut u32,
    dst_stride_u32: usize,
    width: usize,
    height: usize,
    a_shift: u8,
    r_shift: u8,
    g_shift: u8,
    b_shift: u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let src_buf = slice::from_raw_parts(src, height.saturating_mul(src_stride_u32));
    let dst_buf = slice::from_raw_parts_mut(dst, height.saturating_mul(dst_stride_u32));
    scaler_ct::convert_cg_rgb_to_argb32(
        src_buf,
        src_stride_u32,
        dst_buf,
        dst_stride_u32,
        width,
        height,
        [a_shift, r_shift, g_shift, b_shift],
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compute_path_subpixel_scale(
    do_sub_pos: bool,
    axis_alignment: u8,
    out_sx: *mut f32,
    out_sy: *mut f32,
) {
    let (sx, sy) = scaler_ct::compute_path_subpixel_scale(do_sub_pos, axis_alignment);
    if !out_sx.is_null() {
        *out_sx = sx;
    }
    if !out_sy.is_null() {
        *out_sy = sy;
    }
}

pub struct ApplePortsPathSink {
    inner: PathGeometrySink,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsPathVerb {
    pub kind: u8, // 0=Move, 1=Line, 2=Quad, 3=Cubic, 4=Close
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_path_sink_create() -> *mut ApplePortsPathSink {
    Box::into_raw(Box::new(ApplePortsPathSink {
        inner: PathGeometrySink::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_path_sink_destroy(sink: *mut ApplePortsPathSink) {
    if !sink.is_null() {
        drop(Box::from_raw(sink));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_path_sink_apply(
    sink: *mut ApplePortsPathSink,
    elem_type: u32,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
) {
    if let Some(s) = sink.as_mut() {
        s.inner.apply_element(elem_type, [(x0, y0), (x1, y1), (x2, y2)]);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_path_sink_verb_count(
    sink: *const ApplePortsPathSink,
) -> usize {
    sink.as_ref().map(|s| s.inner.verbs().len()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_path_sink_get_verb(
    sink: *const ApplePortsPathSink,
    index: usize,
    out_verb: *mut ApplePortsPathVerb,
) -> bool {
    let (Some(s), false) = (sink.as_ref(), out_verb.is_null()) else {
        return false;
    };
    let Some(&v) = s.inner.verbs().get(index) else {
        return false;
    };
    *out_verb = match v {
        PathSinkVerb::MoveTo(x0, y0) => ApplePortsPathVerb {
            kind: 0,
            x0,
            y0,
            x1: 0.0,
            y1: 0.0,
            x2: 0.0,
            y2: 0.0,
        },
        PathSinkVerb::LineTo(x0, y0) => ApplePortsPathVerb {
            kind: 1,
            x0,
            y0,
            x1: 0.0,
            y1: 0.0,
            x2: 0.0,
            y2: 0.0,
        },
        PathSinkVerb::QuadTo(x0, y0, x1, y1) => ApplePortsPathVerb {
            kind: 2,
            x0,
            y0,
            x1,
            y1,
            x2: 0.0,
            y2: 0.0,
        },
        PathSinkVerb::CubicTo(x0, y0, x1, y1, x2, y2) => ApplePortsPathVerb {
            kind: 3,
            x0,
            y0,
            x1,
            y1,
            x2,
            y2,
        },
        PathSinkVerb::Close => ApplePortsPathVerb {
            kind: 4,
            x0: 0.0,
            y0: 0.0,
            x1: 0.0,
            y1: 0.0,
            x2: 0.0,
            y2: 0.0,
        },
    };
    true
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsOs2MetricsPatch {
    pub has_x_height: bool,
    pub x_height: f32,
    pub has_cap_height: bool,
    pub cap_height: f32,
    pub has_strikeout_thickness: bool,
    pub strikeout_thickness: f32,
    pub has_strikeout_position: bool,
    pub strikeout_position: f32,
}

impl From<Os2FontMetricsPatch> for ApplePortsOs2MetricsPatch {
    fn from(p: Os2FontMetricsPatch) -> Self {
        Self {
            has_x_height: p.has_x_height,
            x_height: p.x_height,
            has_cap_height: p.has_cap_height,
            cap_height: p.cap_height,
            has_strikeout_thickness: p.has_strikeout_thickness,
            strikeout_thickness: p.strikeout_thickness,
            has_strikeout_position: p.has_strikeout_position,
            strikeout_position: p.strikeout_position,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_parse_os2_font_metrics(
    os2_bytes: *const u8,
    os2_len: usize,
    font_size: f64,
    upem: u32,
) -> ApplePortsOs2MetricsPatch {
    let bytes = slice_from_raw(os2_bytes, os2_len);
    scaler_ct::parse_os2_font_metrics(bytes, font_size, upem).into()
}

// ============================================================================
// 6. CoreText shaper (`modules/skshaper/src/SkShaper_coretext.cpp`)
// ============================================================================

pub struct ApplePortsUtf16Map {
    inner: Utf16ToUtf8Map,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_utf16_map_create(
    utf8: *const u8,
    len: usize,
) -> *mut ApplePortsUtf16Map {
    if utf8.is_null() && len > 0 {
        return ptr::null_mut();
    }
    let bytes = slice_from_raw(utf8, len);
    match Utf16ToUtf8Map::from_utf8_bytes(bytes) {
        Some(inner) => Box::into_raw(Box::new(ApplePortsUtf16Map { inner })),
        None => ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_utf16_map_destroy(map: *mut ApplePortsUtf16Map) {
    if !map.is_null() {
        drop(Box::from_raw(map));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_utf16_map_index(
    map: *const ApplePortsUtf16Map,
    u16_index: usize,
) -> usize {
    map.as_ref().map(|m| m.inner.map_index(u16_index)).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_utf16_map_range(
    map: *const ApplePortsUtf16Map,
    start_u16: usize,
    len_u16: usize,
    out_start: *mut usize,
    out_len: *mut usize,
) {
    let (s, l) = map
        .as_ref()
        .map(|m| m.inner.map_range(start_u16, len_u16))
        .unwrap_or((0, 0));
    if !out_start.is_null() {
        *out_start = s;
    }
    if !out_len.is_null() {
        *out_len = l;
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ApplePortsWordBreakResult {
    pub action: u8, // 0 = NoPadding, 1 = Pad, 2 = AdvanceTokenizer
    pub padding: isize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_eval_word_break(
    line_loc: isize,
    line_len: isize,
    word_loc: isize,
    word_len: isize,
) -> ApplePortsWordBreakResult {
    match shaper_ct::evaluate_word_break_step(line_loc, line_len, word_loc, word_len) {
        WordBreakStep::NoPadding => ApplePortsWordBreakResult {
            action: 0,
            padding: 0,
        },
        WordBreakStep::Pad(p) => ApplePortsWordBreakResult {
            action: 1,
            padding: p,
        },
        WordBreakStep::AdvanceTokenizer => ApplePortsWordBreakResult {
            action: 2,
            padding: 0,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_sum_run_advances(
    widths: *const f64,
    count: usize,
) -> f32 {
    let w = slice_from_raw(widths, count);
    shaper_ct::sum_run_advances(w)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_compute_run_positions(
    ct_pos_x: *const f64,
    count: usize,
    buf_pt_x: f32,
    buf_pt_y: f32,
    line_advance: f32,
    out_xy: *mut f32,
) {
    let xs = slice_from_raw(ct_pos_x, count);
    let dst = slice_from_raw_mut(out_xy, count.saturating_mul(2));
    shaper_ct::compute_run_positions(xs, buf_pt_x, buf_pt_y, line_advance, dst);
}

// ============================================================================
// 7. Apple Unicode (`modules/skunicode/src/SkUnicode_apple.cpp`)
// ============================================================================

pub struct ApplePortsBreakIter {
    inner: AppleBreakIteratorState,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_create() -> *mut ApplePortsBreakIter {
    Box::into_raw(Box::new(ApplePortsBreakIter {
        inner: AppleBreakIteratorState::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_destroy(iter: *mut ApplePortsBreakIter) {
    if !iter.is_null() {
        drop(Box::from_raw(iter));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_reset(iter: *mut ApplePortsBreakIter) {
    if let Some(it) = iter.as_mut() {
        it.inner.reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_first(
    iter: *mut ApplePortsBreakIter,
) -> i32 {
    iter.as_mut().map(|it| it.inner.first()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_current(
    iter: *const ApplePortsBreakIter,
) -> i32 {
    iter.as_ref().map(|it| it.inner.current()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_next(
    iter: *mut ApplePortsBreakIter,
) -> i32 {
    iter.as_mut().map(|it| it.inner.next()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_status(
    iter: *const ApplePortsBreakIter,
) -> i32 {
    iter.as_ref().map(|it| it.inner.status()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_is_done(
    iter: *const ApplePortsBreakIter,
) -> bool {
    iter.as_ref().map(|it| it.inner.is_done()).unwrap_or(true)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_add_break(
    iter: *mut ApplePortsBreakIter,
    pos: i32,
    status: i32,
) {
    if let Some(it) = iter.as_mut() {
        it.inner.add_break(pos, status);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_break_iter_add_hard_break(
    iter: *mut ApplePortsBreakIter,
    pos: i32,
) {
    if let Some(it) = iter.as_mut() {
        it.inner.add_hard_break(pos);
    }
}

pub struct ApplePortsClampedUtf16Mapper {
    inner: ClampedUtf16ToUtf8Mapper,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_clamped_utf16_mapper_create(
    utf8: *const u8,
    len: usize,
) -> *mut ApplePortsClampedUtf16Mapper {
    let bytes = slice_from_raw(utf8, len);
    Box::into_raw(Box::new(ApplePortsClampedUtf16Mapper {
        inner: ClampedUtf16ToUtf8Mapper::from_utf8(bytes),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_clamped_utf16_mapper_destroy(
    mapper: *mut ApplePortsClampedUtf16Mapper,
) {
    if !mapper.is_null() {
        drop(Box::from_raw(mapper));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_clamped_utf16_mapper_map(
    mapper: *const ApplePortsClampedUtf16Mapper,
    pos16: isize,
) -> usize {
    mapper.as_ref().map(|m| m.inner.map(pos16)).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_tokenizer_max_steps(len16: isize) -> isize {
    unicode_apple::tokenizer_max_steps(len16)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_advance_grapheme_index(
    idx: isize,
    range_loc: isize,
    range_len: isize,
    len16: isize,
    char_at_idx: u16,
    char_at_next: u16,
) -> isize {
    unicode_apple::advance_grapheme_index(
        idx,
        range_loc,
        range_len,
        len16,
        char_at_idx,
        char_at_next,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_combine_codepoint_flags(
    is_space: bool,
    is_whitespace: bool,
    is_control: bool,
    is_ideographic: bool,
    is_default_ignorable: bool,
) -> u32 {
    unicode_apple::combine_codepoint_flags(
        is_space,
        is_whitespace,
        is_control,
        is_ideographic,
        is_default_ignorable,
    )
}

// ============================================================================
// 8. Platform misc: ExecutablePath, AudioPlayer, macOS & iOS GL interfaces
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_resolve_dyld_exec_path_len(
    ns_status: i32,
    buf_len: usize,
) -> usize {
    platform_misc::resolve_dyld_executable_path_len(ns_status, buf_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_opengl_dylib_path() -> *const c_char {
    concat!(
        "/System/Library/Frameworks/OpenGL.framework/Versions/A/Libraries/libGL.dylib",
        "\0"
    )
    .as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_is_valid_gl_symbol(name: *const c_char) -> bool {
    if name.is_null() {
        return false;
    }
    let bytes = CStr::from_ptr(name).to_bytes();
    platform_misc::is_valid_gl_symbol_name(bytes)
}

pub struct ApplePortsAudioState {
    inner: AppleAudioState,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_audio_state_create() -> *mut ApplePortsAudioState {
    Box::into_raw(Box::new(ApplePortsAudioState {
        inner: AppleAudioState::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_audio_state_destroy(
    state: *mut ApplePortsAudioState,
) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_audio_state_set_state(
    state: *mut ApplePortsAudioState,
    state_u8: u8,
) -> u8 {
    state
        .as_mut()
        .map(|s| s.inner.set_state(state_u8) as u8)
        .unwrap_or(1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_audio_state_should_pause_around_seek(
    state: *const ApplePortsAudioState,
    is_playing: bool,
) -> bool {
    state
        .as_ref()
        .map(|s| s.inner.should_pause_around_seek(is_playing))
        .unwrap_or(is_playing)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_audio_state_set_rate(
    state: *mut ApplePortsAudioState,
    rate: f32,
) -> f32 {
    state.as_mut().map(|s| s.inner.set_rate(rate)).unwrap_or(rate)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_apple_ports_audio_state_set_volume(
    state: *mut ApplePortsAudioState,
    volume: f32,
) -> f32 {
    state
        .as_mut()
        .map(|s| s.inner.set_volume(volume))
        .unwrap_or(volume)
}
