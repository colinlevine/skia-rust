//! C++/Rust FFI bindings for `skia-rs-skottie-core` (`P5.16`:
//! `modules/skottie/src/*.cpp`, `src/animator/*.cpp`, `utils/*.cpp`).

use std::ffi::c_void;
use std::slice;

use skia_rs_skottie_core::{
    blend_modes::{resolve_blend_mode, BlendModeKind, HARD_MIX_SKSL},
    camera::{
        compute_camera_matrix, compute_camera_poi, default_camera_matrix, CameraType,
    },
    cubic_bezier::{classify_mapping, CubicMapRaw},
    json_parse::{
        opacity_to_percent, parse_i32_from_f64, parse_usize_from_f64, percent_to_opacity,
    },
    keyframe::{
        apply_vector_expression, color_value_to_rgba4f, compute_weight, find_segment,
        get_lerp_info, keyframe_value_equals, lerp_scalar, lerp_vector,
        validate_vector_storage_size, vec2_adjust_for_rotation, vec2_extrapolate_spatial,
        vec2_needs_spatial_curve, vec2_tangent_to_degrees, vector_value_to_v3, KeyframeRec,
        LerpInfo,
    },
    layer::{
        compute_marker_range, compute_seek_frame_time, is_camera_layer, is_layer_active,
        layer_build_info, mask_feather_to_sigma, mask_requires_isolation, resolve_mask_mode,
        resolve_track_matte_mode, validate_animation_params, AnimationTiming, MaskModeResolution,
    },
    shape_interp::{decode_shape, shape_encoding_len},
    transform::{
        compute_3d_rotation, compute_transform_2d, compute_transform_3d, m44_is_identity,
        Transform2DParams, Transform3DParams,
    },
    utils::{
        accept_property_key, closest_glyph_index, compute_cursor_layout, compute_tool_render_plan,
        cursor_blink_visible, cursor_glyph_index, next_utf8_index, normalize_selection,
        pop_node_path, preshape_clamp_font_size, preshape_glyph_scale, preshaped_font_name,
        prev_utf8_index, push_node_path, quad_to_lottie_tangents, CursorLayout, ToolRenderPlan,
    },
};

// ============================================================================
// BlendModes
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_resolve_blend_mode(
    mode: usize,
    out_sk_blend_mode: *mut u32,
) -> u8 {
    match resolve_blend_mode(mode) {
        BlendModeKind::Normal => 0,
        BlendModeKind::Standard(bm) => {
            if !out_sk_blend_mode.is_null() {
                *out_sk_blend_mode = bm;
            }
            1
        }
        BlendModeKind::HardMix => 2,
        BlendModeKind::Unsupported => 3,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_hard_mix_sksl(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        *out_len = HARD_MIX_SKSL.len();
    }
    HARD_MIX_SKSL.as_ptr()
}

// ============================================================================
// Cubic Bezier & Keyframes
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_classify_mapping(
    is_hold: bool,
    has_handles: bool,
    c0_x: f32,
    c0_y: f32,
    c1_x: f32,
    c1_y: f32,
    prev_c0_x: f32,
    prev_c0_y: f32,
    prev_c1_x: f32,
    prev_c1_y: f32,
    cm_count: usize,
    out_append: *mut bool,
    out_cm: *mut CubicMapRaw,
) -> u32 {
    let dec = classify_mapping(
        is_hold,
        has_handles,
        [c0_x, c0_y],
        [c1_x, c1_y],
        [prev_c0_x, prev_c0_y],
        [prev_c1_x, prev_c1_y],
        cm_count,
    );
    if !out_append.is_null() {
        *out_append = dec.append_cubic;
    }
    if !out_cm.is_null() && dec.append_cubic {
        *out_cm = dec.cubic_map;
    }
    dec.mapping
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_find_segment(
    kfs: *const KeyframeRec,
    count: usize,
    t: f32,
) -> usize {
    if kfs.is_null() || count < 2 {
        return 0;
    }
    let slice = slice::from_raw_parts(kfs, count);
    find_segment(slice, t).0
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_weight(
    kf0: *const KeyframeRec,
    kf1: *const KeyframeRec,
    t: f32,
    cms: *const CubicMapRaw,
    cm_count: usize,
) -> f32 {
    if kf0.is_null() || kf1.is_null() {
        return 0.0;
    }
    let cm_slice = if cms.is_null() || cm_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(cms, cm_count)
    };
    compute_weight(*kf0, *kf1, t, cm_slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_get_lerp_info(
    kfs: *const KeyframeRec,
    kf_count: usize,
    cms: *const CubicMapRaw,
    cm_count: usize,
    cached_seg_idx: *mut usize,
    t: f32,
) -> LerpInfo {
    if kfs.is_null() || kf_count == 0 {
        return LerpInfo {
            weight: 0.0,
            v0_bits: 0,
            v1_bits: 0,
        };
    }
    let kf_slice = slice::from_raw_parts(kfs, kf_count);
    let cm_slice = if cms.is_null() || cm_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(cms, cm_count)
    };
    let cached = if !cached_seg_idx.is_null() && *cached_seg_idx != usize::MAX {
        Some(*cached_seg_idx)
    } else {
        None
    };

    let (info, next_cached) = get_lerp_info(kf_slice, cm_slice, cached, t);
    if !cached_seg_idx.is_null() {
        *cached_seg_idx = next_cached.unwrap_or(usize::MAX);
    }
    info
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_value_equals(
    a_bits: u32,
    b_bits: u32,
    is_scalar: bool,
) -> bool {
    keyframe_value_equals(a_bits, b_bits, is_scalar)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_lerp_scalar(
    v0: f32,
    v1: f32,
    weight: f32,
    target: *mut f32,
) -> bool {
    if target.is_null() {
        return false;
    }
    lerp_scalar(v0, v1, weight, &mut *target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_lerp_vector(
    v0: *const f32,
    v1: *const f32,
    len: usize,
    weight: f32,
    is_constant: bool,
    dst: *mut f32,
) -> bool {
    if len == 0 || v0.is_null() || v1.is_null() || dst.is_null() {
        return false;
    }
    let s0 = slice::from_raw_parts(v0, len);
    let s1 = slice::from_raw_parts(v1, len);
    let sd = slice::from_raw_parts_mut(dst, len);
    lerp_vector(s0, s1, weight, is_constant, sd)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_apply_vector_expression(
    result: *const f32,
    result_len: usize,
    dst: *mut f32,
    dst_len: usize,
) -> bool {
    if dst_len == 0 || dst.is_null() {
        return false;
    }
    let r = if result.is_null() || result_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(result, result_len)
    };
    let d = slice::from_raw_parts_mut(dst, dst_len);
    apply_vector_expression(r, d)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_validate_vector_storage(
    vec_len: usize,
    kf_count: usize,
    out_total: *mut usize,
) -> bool {
    match validate_vector_storage_size(vec_len, kf_count) {
        Some(total) => {
            if !out_total.is_null() {
                *out_total = total;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_vec2_adjust_for_rotation(
    lerp: LerpInfo,
    values_len: usize,
    track_rotation: bool,
) -> LerpInfo {
    vec2_adjust_for_rotation(lerp, values_len, track_rotation)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_vec2_extrapolate_spatial(
    pos: *mut [f32; 2],
    tan: *const [f32; 2],
    path_len: f32,
    weight: f32,
) {
    if pos.is_null() || tan.is_null() {
        return;
    }
    *pos = vec2_extrapolate_spatial(*pos, *tan, path_len, weight);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_vec2_tangent_to_degrees(tx: f32, ty: f32) -> f32 {
    vec2_tangent_to_degrees([tx, ty])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_vec2_needs_spatial_curve(
    prev_x: f32,
    prev_y: f32,
    curr_x: f32,
    curr_y: f32,
    to_x: f32,
    to_y: f32,
    ti_x: f32,
    ti_y: f32,
) -> bool {
    vec2_needs_spatial_curve([prev_x, prev_y], [curr_x, curr_y], [to_x, to_y], [ti_x, ti_y])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_vector_to_v3(
    data: *const f32,
    len: usize,
    out_v3: *mut [f32; 3],
) {
    if out_v3.is_null() {
        return;
    }
    let s = if data.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    *out_v3 = vector_value_to_v3(s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_color_to_rgba4f(
    data: *const f32,
    len: usize,
    out_rgba: *mut [f32; 4],
) {
    if out_rgba.is_null() {
        return;
    }
    let s = if data.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    *out_rgba = color_value_to_rgba4f(s);
}

// ============================================================================
// Shape decoding
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_shape_encoding_len(vertex_count: usize) -> usize {
    shape_encoding_len(vertex_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_decode_shape(
    encoded: *const f32,
    encoded_len: usize,
    cb: Option<extern "C" fn(*mut c_void, u8, f32, f32, f32, f32, f32, f32)>,
    ctx: *mut c_void,
) {
    let Some(emit) = cb else {
        return;
    };
    if encoded.is_null() || encoded_len == 0 {
        return;
    }
    let slice = slice::from_raw_parts(encoded, encoded_len);
    for cmd in decode_shape(slice) {
        emit(
            ctx,
            cmd.kind,
            cmd.c0[0],
            cmd.c0[1],
            cmd.c1[0],
            cmd.c1[1],
            cmd.p1[0],
            cmd.p1[1],
        );
    }
}

// ============================================================================
// Transforms & Camera
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_transform_2d(
    params: *const Transform2DParams,
    out_mat9: *mut [f32; 9],
) {
    if params.is_null() || out_mat9.is_null() {
        return;
    }
    *out_mat9 = compute_transform_2d(&*params);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_3d_rotation(
    orient: *const [f32; 3],
    rx: f32,
    ry: f32,
    rz: f32,
    out_rot: *mut [f32; 3],
) {
    if orient.is_null() || out_rot.is_null() {
        return;
    }
    *out_rot = compute_3d_rotation(*orient, rx, ry, rz);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_transform_3d(
    params: *const Transform3DParams,
    out_mat16: *mut [f32; 16],
) {
    if params.is_null() || out_mat16.is_null() {
        return;
    }
    *out_mat16 = compute_transform_3d(&*params);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_m44_is_identity(mat16: *const [f32; 16]) -> bool {
    if mat16.is_null() {
        return true;
    }
    m44_is_identity(&*mat16)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_camera_poi(
    camera_type: u8,
    pos: *const [f32; 3],
    anchor: *const [f32; 3],
    out_poi: *mut [f32; 3],
) {
    if pos.is_null() || anchor.is_null() || out_poi.is_null() {
        return;
    }
    let ty = if camera_type == 0 {
        CameraType::OneNode
    } else {
        CameraType::TwoNode
    };
    *out_poi = compute_camera_poi(ty, *pos, *anchor);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_camera_matrix(
    pos: *const [f32; 3],
    poi: *const [f32; 3],
    rot: *const [f32; 3],
    viewport_w: f32,
    viewport_h: f32,
    zoom: f32,
    out_mat16: *mut [f32; 16],
) {
    if pos.is_null() || poi.is_null() || rot.is_null() || out_mat16.is_null() {
        return;
    }
    *out_mat16 = compute_camera_matrix(*pos, *poi, *rot, viewport_w, viewport_h, zoom);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_default_camera_matrix(
    viewport_w: f32,
    viewport_h: f32,
    out_mat16: *mut [f32; 16],
) {
    if out_mat16.is_null() {
        return;
    }
    *out_mat16 = default_camera_matrix(viewport_w, viewport_h);
}

// ============================================================================
// Layer / Composition / Animation timing
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_layer_build_info(
    layer_type: i32,
    out_flags: *mut u32,
) -> u8 {
    let (kind, flags) = layer_build_info(layer_type);
    if !out_flags.is_null() {
        *out_flags = flags;
    }
    kind as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_is_camera_layer(layer_type: i32) -> bool {
    is_camera_layer(layer_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_is_layer_active(
    t: f32,
    in_point: f32,
    out_point: f32,
) -> bool {
    is_layer_active(t, in_point, out_point)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_resolve_mask_mode(
    mode: u8,
    raw_inverted: bool,
    is_first_mask: bool,
) -> MaskModeResolution {
    resolve_mask_mode(mode, raw_inverted, is_first_mask)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_mask_requires_isolation(blend_mode: u32) -> bool {
    mask_requires_isolation(blend_mode)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_mask_feather_to_sigma(
    fx: f32,
    fy: f32,
    out_sx: *mut f32,
    out_sy: *mut f32,
) {
    let [sx, sy] = mask_feather_to_sigma([fx, fy]);
    if !out_sx.is_null() {
        *out_sx = sx;
    }
    if !out_sy.is_null() {
        *out_sy = sy;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_resolve_track_matte_mode(
    matte_mode: usize,
    out_mode: *mut u32,
) -> bool {
    match resolve_track_matte_mode(matte_mode) {
        Some(m) => {
            if !out_mode.is_null() {
                *out_mode = m;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_validate_animation_params(
    width: f32,
    height: f32,
    fps: f32,
    in_point: f32,
    out_point_raw: f32,
    out_timing: *mut AnimationTiming,
) -> bool {
    match validate_animation_params(width, height, fps, in_point, out_point_raw) {
        Some(timing) => {
            if !out_timing.is_null() {
                *out_timing = timing;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_seek_frame_time(
    t: f64,
    in_point: f64,
    out_point: f64,
) -> f32 {
    compute_seek_frame_time(t, in_point, out_point)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_marker_range(
    time: f32,
    duration: f32,
    frame_rate: f32,
    anim_duration: f32,
    out_t0: *mut f32,
    out_t1: *mut f32,
) -> bool {
    match compute_marker_range(time, duration, frame_rate, anim_duration) {
        Some((t0, t1)) => {
            if !out_t0.is_null() {
                *out_t0 = t0;
            }
            if !out_t1.is_null() {
                *out_t1 = t1;
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// JsonParse / Property
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_parse_i32_from_f64(
    dbl: f64,
    out_val: *mut i32,
) -> bool {
    match parse_i32_from_f64(dbl) {
        Some(v) => {
            if !out_val.is_null() {
                *out_val = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_parse_usize_from_f64(
    dbl: f64,
    out_val: *mut usize,
) -> bool {
    match parse_usize_from_f64(dbl) {
        Some(v) => {
            if !out_val.is_null() {
                *out_val = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_opacity_to_percent(alpha: f32) -> f32 {
    opacity_to_percent(alpha)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_percent_to_opacity(pct: f32) -> f32 {
    percent_to_opacity(pct)
}

// ============================================================================
// Utils (SkottieUtils / TextEditor / TextPreshape / SkottieTool)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_next_utf8_index(
    bytes: *const u8,
    len: usize,
    index: usize,
) -> usize {
    if bytes.is_null() || len == 0 {
        return index;
    }
    next_utf8_index(slice::from_raw_parts(bytes, len), index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_prev_utf8_index(
    bytes: *const u8,
    len: usize,
    index: usize,
) -> usize {
    if bytes.is_null() || len == 0 {
        return index;
    }
    prev_utf8_index(slice::from_raw_parts(bytes, len), index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_normalize_selection(
    a: usize,
    b: usize,
    out_lo: *mut usize,
    out_hi: *mut usize,
) {
    let (lo, hi) = normalize_selection(a, b);
    if !out_lo.is_null() {
        *out_lo = lo;
    }
    if !out_hi.is_null() {
        *out_hi = hi;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_closest_glyph_index(
    centers: *const [f32; 2],
    count: usize,
    px: f32,
    py: f32,
) -> usize {
    if centers.is_null() || count == 0 {
        return 0;
    }
    closest_glyph_index(slice::from_raw_parts(centers, count), [px, py])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_cursor_blink_visible(elapsed_ms: i64) -> bool {
    cursor_blink_visible(elapsed_ms)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_cursor_glyph_index(
    cursor_idx: usize,
    prev_utf8_idx: usize,
    clusters: *const usize,
    count: usize,
) -> usize {
    let cl = if clusters.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(clusters, count)
    };
    cursor_glyph_index(cursor_idx, prev_utf8_idx, cl)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_cursor_layout(
    text_size: f32,
    scale: f32,
    cursor_idx: usize,
    glyph_advance: f32,
    cursor_bounds_w: f32,
    cursor_bounds_h: f32,
    cursor_weight: f32,
) -> CursorLayout {
    compute_cursor_layout(
        text_size,
        scale,
        cursor_idx,
        glyph_advance,
        cursor_bounds_w,
        cursor_bounds_h,
        cursor_weight,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_preshape_clamp_font_size(size: f32) -> f32 {
    preshape_clamp_font_size(size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_preshape_glyph_scale(font_size: f32) -> f32 {
    preshape_glyph_scale(font_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_quad_to_lottie_tangents(
    p0x: f32,
    p0y: f32,
    p1x: f32,
    p1y: f32,
    p2x: f32,
    p2y: f32,
    out_ox: *mut f32,
    out_oy: *mut f32,
    out_ix: *mut f32,
    out_iy: *mut f32,
) {
    let (o, i) = quad_to_lottie_tangents([p0x, p0y], [p1x, p1y], [p2x, p2y]);
    if !out_ox.is_null() {
        *out_ox = o[0];
    }
    if !out_oy.is_null() {
        *out_oy = o[1];
    }
    if !out_ix.is_null() {
        *out_ix = i[0];
    }
    if !out_iy.is_null() {
        *out_iy = i[1];
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_tool_render_plan(
    t0: f64,
    t1: f64,
    anim_duration: f64,
    native_fps: f64,
    requested_fps: f64,
    out_plan: *mut ToolRenderPlan,
) -> bool {
    match compute_tool_render_plan(t0, t1, anim_duration, native_fps, requested_fps) {
        Some(plan) => {
            if !out_plan.is_null() {
                *out_plan = plan;
            }
            true
        }
        None => false,
    }
}

unsafe fn bytes_to_str<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        std::str::from_utf8(slice::from_raw_parts(ptr, len)).unwrap_or("")
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_accept_property_key(
    collapse_mode: bool,
    prefix: *const u8,
    prefix_len: usize,
    name: *const u8,
    name_len: usize,
    current_node: *const u8,
    current_node_len: usize,
    suffix: *const u8,
    suffix_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    ctx: *mut c_void,
) -> bool {
    let key = accept_property_key(
        collapse_mode,
        bytes_to_str(prefix, prefix_len),
        bytes_to_str(name, name_len),
        bytes_to_str(current_node, current_node_len),
        bytes_to_str(suffix, suffix_len),
    );
    match key {
        Some(s) => {
            if let Some(emit) = cb {
                emit(ctx, s.as_ptr(), s.len());
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_push_node_path(
    current_node: *const u8,
    current_node_len: usize,
    node_name: *const u8,
    node_name_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    ctx: *mut c_void,
) {
    let out = push_node_path(
        bytes_to_str(current_node, current_node_len),
        bytes_to_str(node_name, node_name_len),
    );
    if let Some(emit) = cb {
        emit(ctx, out.as_ptr(), out.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_pop_node_path(
    current_node: *const u8,
    current_node_len: usize,
    node_name: *const u8,
    node_name_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    ctx: *mut c_void,
) {
    let out = pop_node_path(
        bytes_to_str(current_node, current_node_len),
        bytes_to_str(node_name, node_name_len),
    );
    if let Some(emit) = cb {
        emit(ctx, out.as_ptr(), out.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_preshaped_font_name(
    font_name: *const u8,
    font_name_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    ctx: *mut c_void,
) {
    let out = preshaped_font_name(bytes_to_str(font_name, font_name_len));
    if let Some(emit) = cb {
        emit(ctx, out.as_ptr(), out.len());
    }
}
