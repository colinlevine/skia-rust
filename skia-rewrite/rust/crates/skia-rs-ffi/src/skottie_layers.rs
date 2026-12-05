//! C++/Rust FFI bindings for `skia-rs-skottie-layers` (`P5.17`:
//! 6 files in `modules/skottie/src/layers/`,
//! 12 files in `modules/skottie/src/layers/shapelayer/`,
//! 7 files in `modules/skottie/src/text/`).

use std::ffi::c_void;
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
        generate_polystar_points, opacity_percent_to_unit, pucker_bloat_amount,
        pucker_bloat_is_noop, pucker_bloat_transform, resolve_fill_type, resolve_gradient_stops,
        resolve_merge_mode, resolve_offset_join, resolve_polystar_type,
        resolve_repeater_composite_mode, resolve_shape_direction, resolve_stroke_cap,
        resolve_stroke_join, resolve_trim_mode, sync_repeater_params, GradientColorStop,
        PolystarType, PuckerOutCmd, PuckerPathVerb, RadialGradientGeom, RepeaterRenderStep,
        RepeaterSyncedParams, ShapeDispatchInfo, TrimParams,
    },
    text::{
        build_domain_maps, clamp_ae_text_size, compose_fragment_m44, compute_finalize_vertical,
        compute_fragment_anchor_point, compute_glyph_comp_bounds, compute_linewide_props,
        compute_path_pos_tan_matrix, compute_path_query_distance, compute_path_text_params,
        compute_run_alignment_offset, compute_shaper_flags, compute_text_ascent,
        compute_trailing_ws_offset, count_trailing_whitespace, is_comp_glyph,
        is_shaper_whitespace, modulate_range_coverage, modulate_text_props,
        normalize_glyph_advance, parse_glyph_codepoint, parse_range_enum, range_unit_defaults,
        resolve_anchor_point_grouping, resolve_range, resolve_text_capitalization,
        resolve_text_direction, resolve_text_h_align, resolve_text_linebreak, resolve_text_resize,
        resolve_text_valign, scale_color_alpha, shaper_h_align_factor, shaper_result_fits,
        shaper_tracking_advance, shaper_tracking_em, should_clip_top_line, shuffle_domain_spans,
        split_explicit_lines, text_adapter_align_factor, text_blur_to_sigma, AnimatedTextProps,
        DomainSpan, FinalizeVerticalResult, FragmentMeta, IntersectBreakAction,
        IntersectingBreakState, RangeSelectorParams, ResolvedTextProps, ShapeToFitState,
        TextVAlignResolution,
    },
};

// ============================================================================
// Layers: Audio, Footage, Precomp, Solid, TextLayer
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_audio_seek_time(
    t: f32,
    in_point: f32,
    out_point: f32,
    fps: f32,
) -> f32 {
    compute_audio_seek_time(t, in_point, out_point, fps)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_footage_time(
    t: f32,
    time_bias: f32,
    time_scale: f32,
) -> f32 {
    compute_footage_time(t, time_bias, time_scale)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_footage_image_matrix(
    has_image: bool,
    img_bounds: *const f32,
    dest_w: i32,
    dest_h: i32,
    scaling: i32,
    frame_matrix: *const f32,
    out_matrix: *mut f32,
) {
    if out_matrix.is_null() {
        return;
    }
    let bounds = if img_bounds.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(img_bounds, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let fm = if frame_matrix.is_null() {
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
    } else {
        let s = slice::from_raw_parts(frame_matrix, 9);
        [s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8]]
    };
    let m = compute_footage_image_matrix(has_image, bounds, dest_w, dest_h, scaling, fm);
    slice::from_raw_parts_mut(out_matrix, 9).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_precomp_time_mapping(
    start_time: f32,
    stretch_time: f32,
    has_remapper: bool,
) -> PrecompTimeMapping {
    compute_precomp_time_mapping(start_time, stretch_time, has_remapper)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_map_precomp_time(
    t: f32,
    has_remapper: bool,
    remapper_t: f32,
    remapper_scale: f32,
    time_bias: f32,
    time_scale: f32,
) -> f32 {
    map_precomp_time(t, has_remapper, remapper_t, remapper_scale, time_bias, time_scale)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_external_precomp_time(t: f32, fps: f32) -> f32 {
    compute_external_precomp_time(t, fps)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_solid_color(
    w: f32,
    h: f32,
    hex_ptr: *const u8,
    hex_len: usize,
    out_color: *mut u32,
) -> bool {
    if hex_ptr.is_null() {
        return false;
    }
    let hex = slice::from_raw_parts(hex_ptr, hex_len);
    match parse_solid_layer_color(w, h, hex) {
        Some(c) => {
            if !out_color.is_null() {
                *out_color = c;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_font_style(
    style_ptr: *const u8,
    style_len: usize,
) -> ParsedFontStyle {
    let bytes = if style_ptr.is_null() || style_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(style_ptr, style_len)
    };
    parse_font_style(bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_variation_tag(
    tag_ptr: *const u8,
    tag_len: usize,
    out_tag: *mut u32,
) -> bool {
    if tag_ptr.is_null() {
        return false;
    }
    let bytes = slice::from_raw_parts(tag_ptr, tag_len);
    match parse_variation_tag(bytes) {
        Some(t) => {
            if !out_tag.is_null() {
                *out_tag = t;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_font_info_matches(
    fam_a: *const u8,
    fam_a_len: usize,
    sty_a: *const u8,
    sty_a_len: usize,
    fam_b: *const u8,
    fam_b_len: usize,
    sty_b: *const u8,
    sty_b_len: usize,
) -> bool {
    let fa = if fam_a.is_null() { &[] } else { slice::from_raw_parts(fam_a, fam_a_len) };
    let sa = if sty_a.is_null() { &[] } else { slice::from_raw_parts(sty_a, sty_a_len) };
    let fb = if fam_b.is_null() { &[] } else { slice::from_raw_parts(fam_b, fam_b_len) };
    let sb = if sty_b.is_null() { &[] } else { slice::from_raw_parts(sty_b, sty_b_len) };
    font_info_matches(fa, sa, fb, sb)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_prioritize_embedded_fonts(
    flags: u32,
    has_comp_glyphs: bool,
) -> bool {
    should_prioritize_embedded_fonts(flags, has_comp_glyphs)
}

// ============================================================================
// ShapeLayer (all 12 shapelayer files)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shape_direction(d: i32) -> u8 {
    resolve_shape_direction(d)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_centered_rect_bounds(
    pos_x: f32,
    pos_y: f32,
    size_x: f32,
    size_y: f32,
    out_ltrb: *mut f32,
) {
    if out_ltrb.is_null() {
        return;
    }
    let b = centered_rect_bounds([pos_x, pos_y], [size_x, size_y]);
    slice::from_raw_parts_mut(out_ltrb, 4).copy_from_slice(&b);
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
    sx: f32,
    sy: f32,
    ex: f32,
    ey: f32,
    highlight_len: f32,
    highlight_angle: f32,
) -> RadialGradientGeom {
    compute_radial_gradient_geom([sx, sy], [ex, ey], highlight_len, highlight_angle)
}

pub type GradientStopsCb = unsafe extern "C" fn(*mut c_void, *const GradientColorStop, usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_resolve_gradient_stops(
    stops: *const f32,
    stops_len: usize,
    color_stop_count: usize,
    cb: Option<GradientStopsCb>,
    ctx: *mut c_void,
) -> bool {
    let slice_stops = if stops.is_null() || stops_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(stops, stops_len)
    };
    match resolve_gradient_stops(slice_stops, color_stop_count) {
        Some(resolved) => {
            if let Some(f) = cb {
                f(ctx, resolved.as_ptr(), resolved.len());
            }
            true
        }
        None => false,
    }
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
        Some(t) => {
            if !out_type.is_null() {
                *out_type = t as u8;
            }
            true
        }
        None => false,
    }
}

pub type PolystarPtsCb = unsafe extern "C" fn(*mut c_void, *const [f32; 2], usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_generate_polystar(
    star_type: u8,
    point_count: f32,
    pos_x: f32,
    pos_y: f32,
    rotation: f32,
    inner_radius: f32,
    outer_radius: f32,
    cb: Option<PolystarPtsCb>,
    ctx: *mut c_void,
) {
    let st = if star_type == 0 {
        PolystarType::Star
    } else {
        PolystarType::Poly
    };
    let pts = generate_polystar_points(
        st,
        point_count,
        [pos_x, pos_y],
        rotation,
        inner_radius,
        outer_radius,
    );
    if let Some(f) = cb {
        f(ctx, pts.as_ptr(), pts.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_pucker_bloat_amount(ae_amount: f32) -> f32 {
    pucker_bloat_amount(ae_amount)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_pucker_bloat_is_noop(amount: f32) -> bool {
    pucker_bloat_is_noop(amount)
}

pub type PuckerOutCb = unsafe extern "C" fn(*mut c_void, *const PuckerOutCmd, usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_pucker_bloat_transform(
    amount: f32,
    center_x: f32,
    center_y: f32,
    verbs: *const PuckerPathVerb,
    verb_count: usize,
    cb: Option<PuckerOutCb>,
    ctx: *mut c_void,
) {
    let v = if verbs.is_null() || verb_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_count)
    };
    let cmds = pucker_bloat_transform(amount, [center_x, center_y], v);
    if let Some(f) = cb {
        f(ctx, cmds.as_ptr(), cmds.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_repeater_mode(m: i32) -> u8 {
    resolve_repeater_composite_mode(m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_sync_repeater(
    count: f32,
    offset: f32,
    ax: f32,
    ay: f32,
    px: f32,
    py: f32,
    sx: f32,
    sy: f32,
    rotation: f32,
    start_opacity: f32,
    end_opacity: f32,
) -> RepeaterSyncedParams {
    sync_repeater_params(
        count,
        offset,
        [ax, ay],
        [px, py],
        [sx, sy],
        rotation,
        start_opacity,
        end_opacity,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_repeater_instance_matrix(
    offset: f32,
    ax: f32,
    ay: f32,
    px: f32,
    py: f32,
    sx: f32,
    sy: f32,
    rotation: f32,
    index: usize,
    out_mat: *mut f32,
) {
    if out_mat.is_null() {
        return;
    }
    let m = compute_repeater_instance_matrix(offset, [ax, ay], [px, py], [sx, sy], rotation, index);
    slice::from_raw_parts_mut(out_mat, 9).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_repeater_render_step(
    count: usize,
    mode: u8,
    start_opacity: f32,
    end_opacity: f32,
    i: usize,
) -> RepeaterRenderStep {
    compute_repeater_render_step(count, mode, start_opacity, end_opacity, i)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_trim_mode(m: usize) -> u8 {
    resolve_trim_mode(m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_trim_params(
    start: f32,
    end: f32,
    offset: f32,
) -> TrimParams {
    compute_trim_params(start, end, offset)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_find_shape_info(
    ty_ptr: *const u8,
    ty_len: usize,
) -> ShapeDispatchInfo {
    let bytes = if ty_ptr.is_null() || ty_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ty_ptr, ty_len)
    };
    find_shape_info(bytes)
}

// ============================================================================
// Text Engine (all 7 text files)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_glyph_codepoint(
    utf8: *const u8,
    len: usize,
    out_gid: *mut u16,
) -> bool {
    if utf8.is_null() {
        return false;
    }
    match parse_glyph_codepoint(slice::from_raw_parts(utf8, len)) {
        Some(gid) => {
            if !out_gid.is_null() {
                *out_gid = gid;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_normalize_glyph_advance(w: f32) -> f32 {
    normalize_glyph_advance(w)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_is_comp_glyph(
    in_point: f32,
    out_point: f32,
) -> bool {
    is_comp_glyph(in_point, out_point)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_glyph_comp_bounds(
    comp_w: f32,
    comp_h: f32,
    out_size: *mut f32,
    out_ltrb: *mut f32,
) {
    let (sz, rect) = compute_glyph_comp_bounds(comp_w, comp_h);
    if !out_size.is_null() {
        slice::from_raw_parts_mut(out_size, 2).copy_from_slice(&sz);
    }
    if !out_ltrb.is_null() {
        slice::from_raw_parts_mut(out_ltrb, 4).copy_from_slice(&rect);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_parse_range_enum(
    idx: i32,
    arr_len: usize,
    out_warn: *mut bool,
) -> usize {
    let (res, warn) = parse_range_enum(idx, arr_len);
    if !out_warn.is_null() {
        *out_warn = warn;
    }
    res
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_range_unit_defaults(
    units: u8,
    out_start: *mut f32,
    out_end: *mut f32,
    out_offset: *mut f32,
) {
    let (s, e, o) = range_unit_defaults(units);
    if !out_start.is_null() {
        *out_start = s;
    }
    if !out_end.is_null() {
        *out_end = e;
    }
    if !out_offset.is_null() {
        *out_offset = o;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_resolve_range(
    units: u8,
    start: f32,
    end: f32,
    offset: f32,
    domain_size: usize,
    out_r0: *mut f32,
    out_r1: *mut f32,
) {
    let (r0, r1) = resolve_range(units, start, end, offset, domain_size);
    if !out_r0.is_null() {
        *out_r0 = r0;
    }
    if !out_r1.is_null() {
        *out_r1 = r1;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shuffle_domain_spans(
    spans: *mut DomainSpan,
    count: usize,
) {
    if spans.is_null() || count == 0 {
        return;
    }
    shuffle_domain_spans(slice::from_raw_parts_mut(spans, count));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_modulate_range_coverage(
    params: *const RangeSelectorParams,
    domain_map: *const DomainSpan,
    domain_map_len: usize,
    has_domain_map: bool,
    coverages: *mut f32,
    coverage_len: usize,
) {
    if params.is_null() || coverages.is_null() || coverage_len == 0 {
        return;
    }
    let dm = if has_domain_map {
        let s = if domain_map.is_null() || domain_map_len == 0 {
            &[]
        } else {
            slice::from_raw_parts(domain_map, domain_map_len)
        };
        Some(s)
    } else {
        None
    };
    let cov = slice::from_raw_parts_mut(coverages, coverage_len);
    modulate_range_coverage(&*params, dm, cov);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_modulate_text_props(
    props: *const ResolvedTextProps,
    anim: *const AnimatedTextProps,
    amount: f32,
    out_props: *mut ResolvedTextProps,
) {
    if props.is_null() || anim.is_null() || out_props.is_null() {
        return;
    }
    *out_props = modulate_text_props(&*props, &*anim, amount);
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
    has_animators: bool,
    has_path_info: bool,
    max_lines: usize,
    has_decorator: bool,
    requires_anchor_point: bool,
) -> u32 {
    compute_shaper_flags(
        has_animators,
        has_path_info,
        max_lines,
        has_decorator,
        requires_anchor_point,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_clamp_ae_text_size(size: f32) -> f32 {
    clamp_ae_text_size(size)
}

pub type DomainMapsCb = unsafe extern "C" fn(
    *mut c_void,
    *const DomainSpan,
    usize,
    *const DomainSpan,
    usize,
    *const DomainSpan,
    usize,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_build_domain_maps(
    frags: *const FragmentMeta,
    frag_count: usize,
    cb: Option<DomainMapsCb>,
    ctx: *mut c_void,
) {
    let f = if frags.is_null() || frag_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(frags, frag_count)
    };
    let built = build_domain_maps(f);
    if let Some(func) = cb {
        func(
            ctx,
            built.non_whitespace.as_ptr(),
            built.non_whitespace.len(),
            built.words.as_ptr(),
            built.words.len(),
            built.lines.as_ptr(),
            built.lines.len(),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_fragment_anchor_point(
    grouping: u8,
    rec_ox: f32,
    rec_oy: f32,
    rec_advance: f32,
    rec_ascent: f32,
    span_ox: f32,
    span_oy: f32,
    span_advance: f32,
    span_ascent: f32,
    box_ltrb: *const f32,
    ga_x: f32,
    ga_y: f32,
    out_xy: *mut f32,
) {
    if out_xy.is_null() {
        return;
    }
    let bx = if box_ltrb.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(box_ltrb, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let ap = compute_fragment_anchor_point(
        grouping,
        [rec_ox, rec_oy],
        rec_advance,
        rec_ascent,
        [span_ox, span_oy],
        span_advance,
        span_ascent,
        bx,
        [ga_x, ga_y],
    );
    slice::from_raw_parts_mut(out_xy, 2).copy_from_slice(&ap);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_path_query_distance(
    raw_distance: f32,
    h_align: u8,
    f_margin: f32,
    l_margin: f32,
    is_closed: bool,
    path_len: f32,
) -> f32 {
    compute_path_query_distance(raw_distance, h_align, f_margin, l_margin, is_closed, path_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_path_pos_tan_matrix(
    distance: f32,
    path_len: f32,
    pos_x: f32,
    pos_y: f32,
    tan_x: f32,
    tan_y: f32,
    perpendicular: bool,
    out_m44: *mut f32,
) {
    if out_m44.is_null() {
        return;
    }
    let m = compute_path_pos_tan_matrix(
        distance,
        path_len,
        [pos_x, pos_y],
        [tan_x, tan_y],
        perpendicular,
    );
    slice::from_raw_parts_mut(out_m44, 16).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_compose_fragment_m44(
    base_m44: *const f32,
    rx: f32,
    ry: f32,
    rz: f32,
    sx: f32,
    sy: f32,
    sz: f32,
    ax: f32,
    ay: f32,
    out_m44: *mut f32,
) {
    if base_m44.is_null() || out_m44.is_null() {
        return;
    }
    let mut b = [0.0_f32; 16];
    b.copy_from_slice(slice::from_raw_parts(base_m44, 16));
    let m = compose_fragment_m44(b, [rx, ry, rz], [sx, sy, sz], [ax, ay]);
    slice::from_raw_parts_mut(out_m44, 16).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_scale_color_alpha(
    color: u32,
    opacity: f32,
) -> u32 {
    scale_color_alpha(color, opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_blur_to_sigma(
    bx: f32,
    by: f32,
    out_xy: *mut f32,
) {
    if out_xy.is_null() {
        return;
    }
    let s = text_blur_to_sigma([bx, by]);
    slice::from_raw_parts_mut(out_xy, 2).copy_from_slice(&s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_path_text_params(
    px: f32,
    py: f32,
    pz: f32,
    box_ltrb: *const f32,
    h_align: u8,
    path_len: f32,
    out_distance: *mut f32,
    out_post_trans: *mut f32,
) {
    let bx = if box_ltrb.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(box_ltrb, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let (d, pt) = compute_path_text_params([px, py, pz], bx, h_align, path_len);
    if !out_distance.is_null() {
        *out_distance = d;
    }
    if !out_post_trans.is_null() {
        slice::from_raw_parts_mut(out_post_trans, 3).copy_from_slice(&pt);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_linewide_props(
    requires_line_adjustments: bool,
    line_spacings: *const [f32; 2],
    trackings: *const f32,
    total_len: usize,
    offset: usize,
    count: usize,
    out_spacing: *mut f32,
    out_tracking: *mut f32,
) {
    let ls = if line_spacings.is_null() || total_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(line_spacings, total_len)
    };
    let tr = if trackings.is_null() || total_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(trackings, total_len)
    };
    let (sp, tk) = compute_linewide_props(requires_line_adjustments, ls, tr, offset, count);
    if !out_spacing.is_null() {
        slice::from_raw_parts_mut(out_spacing, 2).copy_from_slice(&sp);
    }
    if !out_tracking.is_null() {
        *out_tracking = tk;
    }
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
    text_tracking: f32,
    font_size: f32,
    scale_x: f32,
) -> f32 {
    shaper_tracking_advance(text_tracking, font_size, scale_x)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_run_alignment_offset(
    pending_advance_x: f32,
    tracking_advance: f32,
    h_align_factor: f32,
    box_width: f32,
) -> f32 {
    compute_run_alignment_offset(pending_advance_x, tracking_advance, h_align_factor, box_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_count_trailing_ws(
    utf8: *const u8,
    utf8_len: usize,
    clusters: *const u32,
    total_glyphs: usize,
    last_run_size: usize,
) -> usize {
    if utf8.is_null() || clusters.is_null() || total_glyphs == 0 || last_run_size == 0 {
        return 0;
    }
    let u = slice::from_raw_parts(utf8, utf8_len);
    let c = slice::from_raw_parts(clusters, total_glyphs);
    count_trailing_whitespace(u, c, last_run_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_trailing_ws_offset(
    advances: *const f32,
    ws_count: usize,
    tracking_advance: f32,
    h_align_factor: f32,
) -> f32 {
    if advances.is_null() || ws_count == 0 {
        return 0.0;
    }
    let adv = slice::from_raw_parts(advances, ws_count);
    compute_trailing_ws_offset(adv, tracking_advance, h_align_factor)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_should_clip_top_line(
    valign: u8,
    offset_y: f32,
    box_height: f32,
    ascent: f32,
) -> bool {
    should_clip_top_line(valign, offset_y, box_height, ascent)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_finalize_vertical(
    valign: u8,
    line_shift: f32,
    line_height: f32,
    ascent: f32,
    last_line_descent: f32,
    line_count: u32,
    box_ltrb: *const f32,
    visual_ltrb: *const f32,
    need_shaped_size: bool,
) -> FinalizeVerticalResult {
    let bx = if box_ltrb.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(box_ltrb, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let vb = if visual_ltrb.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(visual_ltrb, 4);
        [s[0], s[1], s[2], s[3]]
    };
    compute_finalize_vertical(
        valign,
        line_shift,
        line_height,
        ascent,
        last_line_descent,
        line_count,
        bx,
        vb,
        need_shaped_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shaper_result_fits(
    max_lines: usize,
    has_fragments: bool,
    last_line_index: u32,
    res_w: f32,
    res_h: f32,
    box_w: f32,
    box_h: f32,
) -> bool {
    shaper_result_fits(max_lines, has_fragments, last_line_index, res_w, res_h, box_w, box_h)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shape_to_fit_init(
    text_size: f32,
    min_text_size: f32,
    max_text_size: f32,
) -> ShapeToFitState {
    ShapeToFitState::new(text_size, min_text_size, max_text_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_shape_to_fit_step(
    state: *mut ShapeToFitState,
    fits: bool,
) -> bool {
    if state.is_null() {
        return false;
    }
    (*state).step(fits)
}

pub type LineRangeCb = unsafe extern "C" fn(*mut c_void, usize, usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_split_explicit_lines(
    utf8: *const u8,
    utf8_len: usize,
    cb: Option<LineRangeCb>,
    ctx: *mut c_void,
) {
    let bytes = if utf8.is_null() || utf8_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(utf8, utf8_len)
    };
    let ranges = split_explicit_lines(bytes);
    if let Some(f) = cb {
        for (s, e) in ranges {
            f(ctx, s, e);
        }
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
pub unsafe extern "C" fn skia_rs_skottie_layers_text_linebreak(
    box_empty: bool,
    explicit_mode: i32,
) -> u8 {
    resolve_text_linebreak(box_empty, explicit_mode)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_valign(
    box_empty: bool,
    has_vj: bool,
    vj: usize,
    has_sk_vj: bool,
    sk_vj: usize,
    cur_resize: u8,
) -> TextVAlignResolution {
    resolve_text_valign(box_empty, has_vj, vj, has_sk_vj, sk_vj, cur_resize)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_text_ascent(
    ascent_pct: f32,
    text_size: f32,
) -> f32 {
    compute_text_ascent(ascent_pct, text_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_init() -> IntersectingBreakState {
    IntersectingBreakState::new()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_reset(
    state: *mut IntersectingBreakState,
) {
    if !state.is_null() {
        (*state).reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_set_first(
    state: *mut IntersectingBreakState,
    pos_a: i32,
) -> i32 {
    if state.is_null() {
        return pos_a;
    }
    (*state).set_first(pos_a)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_next_action(
    state: *const IntersectingBreakState,
    pos_a: i32,
    pos_b: i32,
) -> u8 {
    if state.is_null() {
        return IntersectBreakAction::Done as u8;
    }
    (*state).next_action(pos_a, pos_b) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_layers_intersect_break_finish_next(
    state: *mut IntersectingBreakState,
    pos_a: i32,
    pos_b: i32,
    done: bool,
) -> i32 {
    if state.is_null() {
        return pos_a.min(pos_b);
    }
    (*state).finish_next(pos_a, pos_b, done)
}
