//! C++/Rust FFI bindings for `skia-rs-skottie-layers` (layers, shapelayer, text engine).

use std::ffi::c_void;
use std::mem::{align_of, size_of};
use std::slice;

use skia_rs_skottie_layers::{
    layers::{
        compute_audio_seek_time, compute_external_precomp_time, compute_footage_image_matrix,
        compute_footage_time, compute_precomp_time_mapping, font_info_matches, map_precomp_time,
        parse_font_style, parse_solid_layer_color, parse_variation_tag,
        should_prioritize_embedded_fonts, ParsedFontStyle, PrecompTimeMapping,
    },
    shapes::{
        centered_rect_bounds, compute_radial_gradient_geom, compute_repeater_instance_matrix,
        compute_repeater_render_step, compute_trim_params, find_shape_info,
        generate_polystar_points_with, opacity_percent_to_unit, pucker_bloat_amount,
        pucker_bloat_is_noop, pucker_bloat_transform, resolve_fill_type,
        resolve_gradient_stops_with, resolve_merge_mode, resolve_offset_join,
        resolve_polystar_type, resolve_repeater_composite_mode, resolve_shape_direction,
        resolve_stroke_cap, resolve_stroke_join, resolve_trim_mode, sync_repeater_params,
        GradientColorStop, PolystarType, PuckerOutCmd, PuckerPathVerb, RadialGradientGeom,
        RepeaterRenderStep, RepeaterSyncedParams, ShapeDispatchInfo, TrimParams,
    },
    text::{
        build_domain_maps, clamp_ae_text_size, compose_fragment_m44, compute_finalize_vertical,
        compute_fragment_anchor_point, compute_glyph_comp_bounds, compute_linewide_props_buf,
        compute_path_pos_tan_matrix, compute_path_query_distance, compute_path_text_params,
        compute_run_alignment_offset, compute_shaper_flags, compute_text_ascent,
        compute_trailing_ws_offset, count_trailing_whitespace, is_comp_glyph,
        is_shaper_whitespace, modulate_range_coverage_buf, modulate_text_props_buf,
        normalize_glyph_advance, parse_glyph_codepoint, parse_range_enum, range_unit_defaults,
        resolve_anchor_point_grouping, resolve_range, resolve_text_capitalization,
        resolve_text_direction, resolve_text_h_align, resolve_text_linebreak, resolve_text_resize,
        resolve_text_valign, scale_color_alpha, shaper_h_align_factor, shaper_result_fits,
        shaper_tracking_advance, shaper_tracking_em, should_clip_top_line, shuffle_domain_spans,
        split_explicit_lines_with, text_adapter_align_factor, text_blur_to_sigma,
        AnimatedTextProps, DomainSpan, FinalizeVerticalResult, FragmentMeta, IntersectBreakAction,
        IntersectingBreakState, RangeSelectorParams, ResolvedTextProps, ShapeToFitState,
        TextModulator, TextVAlignResolution,
    },
};

// Local #[repr(C)] mirrors for pointer/callback types so gen-ffi-headers emits full definitions.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiGradientColorStop {
    pub position: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiPuckerPathVerb {
    pub verb: u8,
    pub pts: [f32; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiPuckerOutCmd {
    pub cmd: u8,
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub p2: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiDomainSpan {
    pub offset: usize,
    pub count: usize,
    pub advance: f32,
    pub ascent: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiRangeSelectorParams {
    pub units: u8,
    pub shape: u8,
    pub start: f32,
    pub end: f32,
    pub offset: f32,
    pub amount: f32,
    pub ease_lo: f32,
    pub ease_hi: f32,
    pub smoothness: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiResolvedTextProps {
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub rotation: [f32; 3],
    pub opacity: f32,
    pub tracking: f32,
    pub stroke_width: f32,
    pub fill_color: u32,
    pub stroke_color: u32,
    pub blur: [f32; 2],
    pub line_spacing: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiTextModulator {
    pub props: FfiResolvedTextProps,
    pub coverage: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiAnimatedTextProps {
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub rotation: [f32; 3],
    pub fill_color: u32,
    pub stroke_color: u32,
    pub blur: [f32; 2],
    pub line_spacing: [f32; 2],
    pub opacity: f32,
    pub fill_opacity: f32,
    pub stroke_opacity: f32,
    pub tracking: f32,
    pub stroke_width: f32,
    pub has_fill_color: bool,
    pub has_stroke_color: bool,
    pub has_fill_opacity: bool,
    pub has_stroke_opacity: bool,
    pub has_opacity: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiFragmentMeta {
    pub advance: f32,
    pub ascent: f32,
    pub line_index: u32,
    pub is_whitespace: bool,
}

const _: () = {
    assert!(size_of::<FfiGradientColorStop>() == size_of::<GradientColorStop>());
    assert!(align_of::<FfiGradientColorStop>() == align_of::<GradientColorStop>());
    assert!(size_of::<FfiPuckerPathVerb>() == size_of::<PuckerPathVerb>());
    assert!(align_of::<FfiPuckerPathVerb>() == align_of::<PuckerPathVerb>());
    assert!(size_of::<FfiPuckerOutCmd>() == size_of::<PuckerOutCmd>());
    assert!(align_of::<FfiPuckerOutCmd>() == align_of::<PuckerOutCmd>());
    assert!(size_of::<FfiDomainSpan>() == size_of::<DomainSpan>());
    assert!(align_of::<FfiDomainSpan>() == align_of::<DomainSpan>());
    assert!(size_of::<FfiRangeSelectorParams>() == size_of::<RangeSelectorParams>());
    assert!(align_of::<FfiRangeSelectorParams>() == align_of::<RangeSelectorParams>());
    assert!(size_of::<FfiResolvedTextProps>() == size_of::<ResolvedTextProps>());
    assert!(align_of::<FfiResolvedTextProps>() == align_of::<ResolvedTextProps>());
    assert!(size_of::<FfiTextModulator>() == size_of::<TextModulator>());
    assert!(align_of::<FfiTextModulator>() == align_of::<TextModulator>());
    assert!(size_of::<FfiAnimatedTextProps>() == size_of::<AnimatedTextProps>());
    assert!(align_of::<FfiAnimatedTextProps>() == align_of::<AnimatedTextProps>());
    assert!(size_of::<FfiFragmentMeta>() == size_of::<FragmentMeta>());
    assert!(align_of::<FfiFragmentMeta>() == align_of::<FragmentMeta>());
};

#[inline]
unsafe fn bytes_or_empty<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 { &[] } else { slice::from_raw_parts(ptr, len) }
}

#[inline]
unsafe fn read_f32_arr<const N: usize>(ptr: *const f32, default: [f32; N]) -> [f32; N] {
    if ptr.is_null() {
        default
    } else {
        let mut out = [0.0; N];
        out.copy_from_slice(slice::from_raw_parts(ptr, N));
        out
    }
}

#[inline]
unsafe fn write_f32_arr<const N: usize>(ptr: *mut f32, val: [f32; N]) {
    if !ptr.is_null() {
        slice::from_raw_parts_mut(ptr, N).copy_from_slice(&val);
    }
}

// ============================================================================
// Layers: Audio, Footage, Precomp, Solid, TextLayer
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_audio_seek_time(
    t: f32, in_point: f32, out_point: f32, fps: f32,
) -> f32 {
    compute_audio_seek_time(t, in_point, out_point, fps)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_footage_time(
    t: f32, time_bias: f32, time_scale: f32,
) -> f32 {
    compute_footage_time(t, time_bias, time_scale)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_footage_image_matrix(
    has_image: bool, img_bounds: *const f32, dest_w: i32, dest_h: i32,
    scaling: i32, frame_matrix: *const f32, out_matrix: *mut f32,
) {
    let bounds = read_f32_arr(img_bounds, [0.0; 4]);
    let fm = read_f32_arr(frame_matrix, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    write_f32_arr(out_matrix, compute_footage_image_matrix(has_image, bounds, dest_w, dest_h, scaling, fm));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_precomp_time_mapping(
    start_time: f32, stretch_time: f32, has_remapper: bool,
) -> PrecompTimeMapping {
    compute_precomp_time_mapping(start_time, stretch_time, has_remapper)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_map_precomp_time(
    t: f32, has_remapper: bool, remapper_t: f32, remapper_scale: f32, time_bias: f32, time_scale: f32,
) -> f32 {
    map_precomp_time(t, has_remapper, remapper_t, remapper_scale, time_bias, time_scale)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_external_precomp_time(t: f32, fps: f32) -> f32 {
    compute_external_precomp_time(t, fps)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_solid_color(
    w: f32, h: f32, hex_ptr: *const u8, hex_len: usize, out_color: *mut u32,
) -> bool {
    if hex_ptr.is_null() { return false; }
    match parse_solid_layer_color(w, h, slice::from_raw_parts(hex_ptr, hex_len)) {
        Some(c) => { if !out_color.is_null() { *out_color = c; } true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_font_style(
    style_ptr: *const u8, style_len: usize,
) -> ParsedFontStyle {
    parse_font_style(bytes_or_empty(style_ptr, style_len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_variation_tag(
    tag_ptr: *const u8, tag_len: usize, out_tag: *mut u32,
) -> bool {
    if tag_ptr.is_null() { return false; }
    match parse_variation_tag(slice::from_raw_parts(tag_ptr, tag_len)) {
        Some(t) => { if !out_tag.is_null() { *out_tag = t; } true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_font_info_matches(
    fam_a: *const u8, fam_a_len: usize, sty_a: *const u8, sty_a_len: usize,
    fam_b: *const u8, fam_b_len: usize, sty_b: *const u8, sty_b_len: usize,
) -> bool {
    font_info_matches(
        bytes_or_empty(fam_a, fam_a_len), bytes_or_empty(sty_a, sty_a_len),
        bytes_or_empty(fam_b, fam_b_len), bytes_or_empty(sty_b, sty_b_len),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_prioritize_embedded_fonts(
    flags: u32, has_comp_glyphs: bool,
) -> bool {
    should_prioritize_embedded_fonts(flags, has_comp_glyphs)
}

// ============================================================================
// ShapeLayer
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shape_direction(d: i32) -> u8 {
    resolve_shape_direction(d)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_centered_rect_bounds(
    pos_x: f32, pos_y: f32, size_x: f32, size_y: f32, out_ltrb: *mut f32,
) {
    write_f32_arr(out_ltrb, centered_rect_bounds([pos_x, pos_y], [size_x, size_y]));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_stroke_join(lj: usize) -> u8 {
    resolve_stroke_join(lj)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_stroke_cap(lc: usize) -> u8 {
    resolve_stroke_cap(lc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_opacity_to_unit(opacity: f32) -> f32 {
    opacity_percent_to_unit(opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_fill_type(r: usize) -> u8 {
    resolve_fill_type(r)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_radial_gradient_geom(
    sx: f32, sy: f32, ex: f32, ey: f32, highlight_len: f32, highlight_angle: f32,
) -> RadialGradientGeom {
    compute_radial_gradient_geom([sx, sy], [ex, ey], highlight_len, highlight_angle)
}

pub type GradientStopsCb = unsafe extern "C" fn(*mut c_void, *const FfiGradientColorStop, usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_resolve_gradient_stops(
    stops: *const f32, stops_len: usize, color_stop_count: usize,
    cb: Option<GradientStopsCb>, ctx: *mut c_void,
) -> bool {
    let s = if stops.is_null() || stops_len == 0 { &[] } else { slice::from_raw_parts(stops, stops_len) };
    resolve_gradient_stops_with(s, color_stop_count, |resolved| {
        if let Some(f) = cb {
            f(ctx, resolved.as_ptr() as *const FfiGradientColorStop, resolved.len());
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_merge_mode(mm: usize) -> u8 {
    resolve_merge_mode(mm)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_offset_join(lj: i32) -> u8 {
    resolve_offset_join(lj)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_polystar_type(sy: usize, out_type: *mut u8) -> bool {
    match resolve_polystar_type(sy) {
        Some(t) => { if !out_type.is_null() { *out_type = t as u8; } true }
        None => false,
    }
}

pub type PolystarPtsCb = unsafe extern "C" fn(*mut c_void, *const f32, usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_generate_polystar(
    star_type: u8, point_count: f32, pos_x: f32, pos_y: f32,
    rotation: f32, inner_radius: f32, outer_radius: f32,
    cb: Option<PolystarPtsCb>, ctx: *mut c_void,
) {
    let st = if star_type == 0 { PolystarType::Star } else { PolystarType::Poly };
    generate_polystar_points_with(
        st,
        point_count,
        [pos_x, pos_y],
        rotation,
        inner_radius,
        outer_radius,
        |pts| {
            if let Some(f) = cb {
                f(ctx, pts.as_ptr() as *const f32, pts.len());
            }
        },
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_pucker_bloat_amount(ae_amount: f32) -> f32 {
    pucker_bloat_amount(ae_amount)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_pucker_bloat_is_noop(amount: f32) -> bool {
    pucker_bloat_is_noop(amount)
}

pub type PuckerOutCb = unsafe extern "C" fn(*mut c_void, *const FfiPuckerOutCmd, usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_pucker_bloat_transform(
    amount: f32, center_x: f32, center_y: f32,
    verbs: *const FfiPuckerPathVerb, verb_count: usize,
    cb: Option<PuckerOutCb>, ctx: *mut c_void,
) {
    let v = if verbs.is_null() || verb_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs as *const PuckerPathVerb, verb_count)
    };
    let cmds = pucker_bloat_transform(amount, [center_x, center_y], v);
    if let Some(f) = cb {
        f(ctx, cmds.as_ptr() as *const FfiPuckerOutCmd, cmds.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_repeater_mode(m: i32) -> u8 {
    resolve_repeater_composite_mode(m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_sync_repeater(
    count: f32, offset: f32, ax: f32, ay: f32, px: f32, py: f32,
    sx: f32, sy: f32, rotation: f32, start_opacity: f32, end_opacity: f32,
) -> RepeaterSyncedParams {
    sync_repeater_params(count, offset, [ax, ay], [px, py], [sx, sy], rotation, start_opacity, end_opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_repeater_instance_matrix(
    offset: f32, ax: f32, ay: f32, px: f32, py: f32,
    sx: f32, sy: f32, rotation: f32, index: usize, out_mat: *mut f32,
) {
    write_f32_arr(out_mat, compute_repeater_instance_matrix(offset, [ax, ay], [px, py], [sx, sy], rotation, index));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_repeater_render_step(
    count: usize, mode: u8, start_opacity: f32, end_opacity: f32, i: usize,
) -> RepeaterRenderStep {
    compute_repeater_render_step(count, mode, start_opacity, end_opacity, i)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_trim_mode(m: usize) -> u8 {
    resolve_trim_mode(m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_trim_params(start: f32, end: f32, offset: f32) -> TrimParams {
    compute_trim_params(start, end, offset)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_find_shape_info(
    ty_ptr: *const u8, ty_len: usize,
) -> ShapeDispatchInfo {
    find_shape_info(bytes_or_empty(ty_ptr, ty_len))
}

// ============================================================================
// Text Engine
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_glyph_codepoint(
    utf8: *const u8, len: usize, out_gid: *mut u16,
) -> bool {
    if utf8.is_null() { return false; }
    match parse_glyph_codepoint(slice::from_raw_parts(utf8, len)) {
        Some(gid) => { if !out_gid.is_null() { *out_gid = gid; } true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_normalize_glyph_advance(w: f32) -> f32 {
    normalize_glyph_advance(w)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_is_comp_glyph(in_point: f32, out_point: f32) -> bool {
    is_comp_glyph(in_point, out_point)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_glyph_comp_bounds(
    comp_w: f32, comp_h: f32, out_size: *mut f32, out_ltrb: *mut f32,
) {
    let (sz, rect) = compute_glyph_comp_bounds(comp_w, comp_h);
    write_f32_arr(out_size, sz);
    write_f32_arr(out_ltrb, rect);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_range_enum(
    idx: i32, arr_len: usize, out_warn: *mut bool,
) -> usize {
    let (res, warn) = parse_range_enum(idx, arr_len);
    if !out_warn.is_null() { *out_warn = warn; }
    res
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_range_unit_defaults(
    units: u8, out_start: *mut f32, out_end: *mut f32, out_offset: *mut f32,
) {
    let (s, e, o) = range_unit_defaults(units);
    if !out_start.is_null() { *out_start = s; }
    if !out_end.is_null() { *out_end = e; }
    if !out_offset.is_null() { *out_offset = o; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_resolve_range(
    units: u8, start: f32, end: f32, offset: f32, domain_size: usize,
    out_r0: *mut f32, out_r1: *mut f32,
) {
    let (r0, r1) = resolve_range(units, start, end, offset, domain_size);
    if !out_r0.is_null() { *out_r0 = r0; }
    if !out_r1.is_null() { *out_r1 = r1; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shuffle_domain_spans(
    spans: *mut FfiDomainSpan, count: usize,
) {
    if !spans.is_null() && count > 0 {
        shuffle_domain_spans(slice::from_raw_parts_mut(spans as *mut DomainSpan, count));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_modulate_range_coverage(
    params: *const FfiRangeSelectorParams,
    domain_map: *const FfiDomainSpan, domain_map_len: usize, has_domain_map: bool,
    buf: *mut FfiTextModulator, buf_len: usize,
) {
    if params.is_null() || buf.is_null() || buf_len == 0 { return; }
    let dm = if has_domain_map {
        Some(if domain_map.is_null() || domain_map_len == 0 {
            &[][..]
        } else {
            slice::from_raw_parts(domain_map as *const DomainSpan, domain_map_len)
        })
    } else {
        None
    };
    modulate_range_coverage_buf(
        &*(params as *const RangeSelectorParams),
        dm,
        slice::from_raw_parts_mut(buf as *mut TextModulator, buf_len),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_modulate_text_props(
    buf: *mut FfiTextModulator, buf_len: usize, anim: *const FfiAnimatedTextProps,
) {
    if buf.is_null() || buf_len == 0 || anim.is_null() { return; }
    modulate_text_props_buf(
        slice::from_raw_parts_mut(buf as *mut TextModulator, buf_len),
        &*(anim as *const AnimatedTextProps),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_anchor_point_grouping(g: i32) -> u8 {
    resolve_anchor_point_grouping(g)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_adapter_align_factor(h_align: u8) -> f32 {
    text_adapter_align_factor(h_align)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shaper_flags(
    has_animators: bool, has_path_info: bool, max_lines: usize,
    has_decorator: bool, requires_anchor_point: bool,
) -> u32 {
    compute_shaper_flags(has_animators, has_path_info, max_lines, has_decorator, requires_anchor_point)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_clamp_ae_text_size(size: f32) -> f32 {
    clamp_ae_text_size(size)
}

pub type DomainMapsCb = unsafe extern "C" fn(
    *mut c_void, *const FfiDomainSpan, usize, *const FfiDomainSpan, usize, *const FfiDomainSpan, usize,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_build_domain_maps(
    frags: *const FfiFragmentMeta, frag_count: usize, cb: Option<DomainMapsCb>, ctx: *mut c_void,
) {
    let f = if frags.is_null() || frag_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(frags as *const FragmentMeta, frag_count)
    };
    let built = build_domain_maps(f);
    if let Some(func) = cb {
        func(
            ctx,
            built.non_whitespace.as_ptr() as *const FfiDomainSpan, built.non_whitespace.len(),
            built.words.as_ptr() as *const FfiDomainSpan, built.words.len(),
            built.lines.as_ptr() as *const FfiDomainSpan, built.lines.len(),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_fragment_anchor_point(
    grouping: u8, rec_ox: f32, rec_oy: f32, rec_advance: f32, rec_ascent: f32,
    span_ox: f32, span_oy: f32, span_advance: f32, span_ascent: f32,
    box_ltrb: *const f32, ga_x: f32, ga_y: f32, out_xy: *mut f32,
) {
    let bx = read_f32_arr(box_ltrb, [0.0; 4]);
    write_f32_arr(out_xy, compute_fragment_anchor_point(
        grouping, [rec_ox, rec_oy], rec_advance, rec_ascent,
        [span_ox, span_oy], span_advance, span_ascent, bx, [ga_x, ga_y],
    ));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_path_query_distance(
    raw_distance: f32, h_align: u8, f_margin: f32, l_margin: f32, is_closed: bool, path_len: f32,
) -> f32 {
    compute_path_query_distance(raw_distance, h_align, f_margin, l_margin, is_closed, path_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_path_pos_tan_matrix(
    distance: f32, path_len: f32, pos_x: f32, pos_y: f32, tan_x: f32, tan_y: f32,
    perpendicular: bool, out_m44: *mut f32,
) {
    write_f32_arr(out_m44, compute_path_pos_tan_matrix(
        distance, path_len, [pos_x, pos_y], [tan_x, tan_y], perpendicular,
    ));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_compose_fragment_m44(
    base_m44: *const f32, rx: f32, ry: f32, rz: f32,
    sx: f32, sy: f32, sz: f32, ax: f32, ay: f32, out_m44: *mut f32,
) {
    if base_m44.is_null() { return; }
    let b = read_f32_arr(base_m44, [0.0; 16]);
    write_f32_arr(out_m44, compose_fragment_m44(b, [rx, ry, rz], [sx, sy, sz], [ax, ay]));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_scale_color_alpha(color: u32, opacity: f32) -> u32 {
    scale_color_alpha(color, opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_blur_to_sigma(bx: f32, by: f32, out_xy: *mut f32) {
    write_f32_arr(out_xy, text_blur_to_sigma([bx, by]));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_path_text_params(
    px: f32, py: f32, pz: f32, box_ltrb: *const f32, h_align: u8, path_len: f32,
    out_distance: *mut f32, out_post_trans: *mut f32,
) {
    let (d, pt) = compute_path_text_params([px, py, pz], read_f32_arr(box_ltrb, [0.0; 4]), h_align, path_len);
    if !out_distance.is_null() { *out_distance = d; }
    write_f32_arr(out_post_trans, pt);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_linewide_props(
    requires_line_adjustments: bool, buf: *const FfiTextModulator, total_len: usize,
    offset: usize, count: usize, out_spacing: *mut f32, out_tracking: *mut f32,
) {
    let s = if buf.is_null() || total_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(buf as *const TextModulator, total_len)
    };
    let (sp, tk) = compute_linewide_props_buf(requires_line_adjustments, s, offset, count);
    write_f32_arr(out_spacing, sp);
    if !out_tracking.is_null() { *out_tracking = tk; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_is_shaper_whitespace(b: u8) -> bool {
    is_shaper_whitespace(b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shaper_h_align_factor(h_align: u8) -> f32 {
    shaper_h_align_factor(h_align)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shaper_tracking_em(text_tracking: f32) -> f32 {
    shaper_tracking_em(text_tracking)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shaper_tracking_advance(
    text_tracking: f32, font_size: f32, scale_x: f32,
) -> f32 {
    shaper_tracking_advance(text_tracking, font_size, scale_x)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_run_alignment_offset(
    pending_advance_x: f32, tracking_advance: f32, h_align_factor: f32, box_width: f32,
) -> f32 {
    compute_run_alignment_offset(pending_advance_x, tracking_advance, h_align_factor, box_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_count_trailing_ws(
    utf8: *const u8, utf8_len: usize, clusters: *const u32, total_glyphs: usize, last_run_size: usize,
) -> usize {
    if utf8.is_null() || clusters.is_null() || total_glyphs == 0 || last_run_size == 0 { return 0; }
    count_trailing_whitespace(
        slice::from_raw_parts(utf8, utf8_len),
        slice::from_raw_parts(clusters, total_glyphs),
        last_run_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_trailing_ws_offset(
    advances: *const f32, ws_count: usize, tracking_advance: f32, h_align_factor: f32,
) -> f32 {
    if advances.is_null() || ws_count == 0 { return 0.0; }
    compute_trailing_ws_offset(slice::from_raw_parts(advances, ws_count), tracking_advance, h_align_factor)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_should_clip_top_line(
    valign: u8, offset_y: f32, box_height: f32, ascent: f32,
) -> bool {
    should_clip_top_line(valign, offset_y, box_height, ascent)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_finalize_vertical(
    valign: u8, line_shift: f32, line_height: f32, ascent: f32, last_line_descent: f32,
    line_count: u32, box_ltrb: *const f32, visual_ltrb: *const f32, need_shaped_size: bool,
) -> FinalizeVerticalResult {
    compute_finalize_vertical(
        valign, line_shift, line_height, ascent, last_line_descent, line_count,
        read_f32_arr(box_ltrb, [0.0; 4]), read_f32_arr(visual_ltrb, [0.0; 4]), need_shaped_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shaper_result_fits(
    max_lines: usize, has_fragments: bool, last_line_index: u32,
    res_w: f32, res_h: f32, box_w: f32, box_h: f32,
) -> bool {
    shaper_result_fits(max_lines, has_fragments, last_line_index, res_w, res_h, box_w, box_h)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shape_to_fit_init(
    text_size: f32, min_text_size: f32, max_text_size: f32,
) -> ShapeToFitState {
    ShapeToFitState::new(text_size, min_text_size, max_text_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shape_to_fit_step(
    state: *mut ShapeToFitState, fits: bool,
) -> bool {
    !state.is_null() && (*state).step(fits)
}

pub type LineRangeCb = unsafe extern "C" fn(*mut c_void, usize, usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_split_explicit_lines(
    utf8: *const u8, utf8_len: usize, cb: Option<LineRangeCb>, ctx: *mut c_void,
) {
    if let Some(f) = cb {
        split_explicit_lines_with(bytes_or_empty(utf8, utf8_len), |s, e| {
            f(ctx, s, e);
        });
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_h_align(j: usize) -> u8 {
    resolve_text_h_align(j)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_direction(d: usize) -> u8 {
    resolve_text_direction(d)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_resize(rs: usize, sk_rs: usize) -> u8 {
    resolve_text_resize(rs, sk_rs)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_capitalization(ca: usize) -> u8 {
    resolve_text_capitalization(ca)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_linebreak(box_empty: bool, explicit_mode: i32) -> u8 {
    resolve_text_linebreak(box_empty, explicit_mode)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_valign(
    box_empty: bool, has_vj: bool, vj: usize, has_sk_vj: bool, sk_vj: usize, cur_resize: u8,
) -> TextVAlignResolution {
    resolve_text_valign(box_empty, has_vj, vj, has_sk_vj, sk_vj, cur_resize)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_ascent(ascent_pct: f32, text_size: f32) -> f32 {
    compute_text_ascent(ascent_pct, text_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_init() -> IntersectingBreakState {
    IntersectingBreakState::new()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_reset(state: *mut IntersectingBreakState) {
    if !state.is_null() { (*state).reset(); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_set_first(
    state: *mut IntersectingBreakState, pos_a: i32,
) -> i32 {
    if state.is_null() { pos_a } else { (*state).set_first(pos_a) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_next_action(
    state: *const IntersectingBreakState, pos_a: i32, pos_b: i32,
) -> u8 {
    if state.is_null() { IntersectBreakAction::Done as u8 } else { (*state).next_action(pos_a, pos_b) as u8 }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_finish_next(
    state: *mut IntersectingBreakState, pos_a: i32, pos_b: i32, done: bool,
) -> i32 {
    if state.is_null() { pos_a.min(pos_b) } else { (*state).finish_next(pos_a, pos_b, done) }
}
