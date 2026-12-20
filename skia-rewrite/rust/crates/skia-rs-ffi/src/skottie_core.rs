//! C++/Rust FFI bindings for `skia-rs-skottie-core` (`P5.16` / `P5.5`:
//! `modules/skottie/src/*.cpp`, `src/animator/*.cpp`, `utils/*.cpp`).

use std::ffi::c_void;
use std::slice;

use skia_rs_skottie_core::{
    blend_modes::{resolve_blend_mode, BlendModeKind, HARD_MIX_SKSL},
    camera::{compute_camera_matrix, compute_camera_poi, default_camera_matrix, CameraType},
    json_parse::{
        opacity_to_percent, parse_i32_from_f64, parse_usize_from_f64, percent_to_opacity,
    },
    keyframe::{
        apply_vector_expression, color_value_to_rgba4f, validate_vector_storage_size,
        vec2_adjust_for_rotation, vec2_extrapolate_spatial, vec2_needs_spatial_curve,
        vec2_tangent_to_degrees, vector_value_to_v3, KeyframeTrack, LerpInfo,
    },
    layer::{
        compute_marker_range, compute_seek_frame_time, is_camera_layer, is_layer_active,
        layer_build_info, mask_feather_to_sigma, mask_requires_isolation, resolve_mask_mode,
        resolve_track_matte_mode, validate_animation_params, MaskModeResolution,
    },
    shape_interp::{decode_shape_into, decode_shape_with, shape_encoding_len, ShapeCommand},
    transform::{
        compute_3d_rotation, compute_transform_2d, compute_transform_3d, m44_is_identity,
        Transform2DParams, Transform3DParams,
    },
    utils::{
        accept_property_key, closest_glyph_index_flat, compute_cursor_layout,
        compute_tool_render_plan, cursor_blink_visible, cursor_glyph_index, next_utf8_index,
        normalize_selection, pop_node_path, preshape_clamp_font_size, preshape_glyph_scale,
        preshaped_font_name, prev_utf8_index, push_node_path, quad_to_lottie_tangents,
        CursorLayout,
    },
};

#[cfg(target_arch = "x86_64")]
#[inline]
fn has_avx2() -> bool {
    std::is_x86_feature_detected!("avx2")
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsShapeCommand {
    pub kind: u8,
    pub c0: [f32; 2],
    pub c1: [f32; 2],
    pub p1: [f32; 2],
}

const _: () = {
    assert!(std::mem::size_of::<SkiaRsShapeCommand>() == std::mem::size_of::<ShapeCommand>());
    assert!(std::mem::align_of::<SkiaRsShapeCommand>() == std::mem::align_of::<ShapeCommand>());
};

#[repr(C)]
pub struct SkiaRsTransform2DParams {
    pub anchor_point: [f32; 2],
    pub position: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub skew: f32,
    pub skew_axis: f32,
    pub orientation: f32,
}

#[repr(C)]
pub struct SkiaRsTransform3DParams {
    pub anchor_point: [f32; 3],
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub orientation: [f32; 3],
    pub rx: f32,
    pub ry: f32,
    pub rz: f32,
}

#[repr(C)]
pub struct SkiaRsAnimationTiming {
    pub in_point: f32,
    pub out_point: f32,
    pub duration: f32,
    pub fps: f32,
}

#[repr(C)]
pub struct SkiaRsToolRenderPlan {
    pub frame0: f64,
    pub duration: f64,
    pub fps: f64,
    pub fps_scale: f64,
    pub frame_count: i32,
}

/// Opaque Rust-owned keyframe track handle.
pub struct SkiaRsKeyframeTrack {
    inner: KeyframeTrack,
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_kf_track_new(
    is_scalar: bool,
    vec_len: usize,
    kf_cap: usize,
) -> *mut SkiaRsKeyframeTrack {
    Box::into_raw(Box::new(SkiaRsKeyframeTrack {
        inner: KeyframeTrack::new(is_scalar, vec_len, kf_cap),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_destroy(track: *mut SkiaRsKeyframeTrack) {
    if !track.is_null() {
        drop(Box::from_raw(track));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_push(
    track: *mut SkiaRsKeyframeTrack,
    t: f32,
    val_bits: u32,
    is_hold: bool,
    has_handles: bool,
    c0x: f32,
    c0y: f32,
    c1x: f32,
    c1y: f32,
) -> bool {
    if track.is_null() {
        return false;
    }
    (*track)
        .inner
        .push_keyframe(t, val_bits, is_hold, has_handles, [c0x, c0y], [c1x, c1y])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_push_vec(
    track: *mut SkiaRsKeyframeTrack,
    t: f32,
    data: *const f32,
    len: usize,
    is_hold: bool,
    has_handles: bool,
    c0x: f32,
    c0y: f32,
    c1x: f32,
    c1y: f32,
) -> bool {
    if track.is_null() || (len > 0 && data.is_null()) {
        return false;
    }
    let s = if len == 0 { &[] } else { slice::from_raw_parts(data, len) };
    (*track)
        .inner
        .push_vector_keyframe(t, s, is_hold, has_handles, [c0x, c0y], [c1x, c1y])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_finish(
    track: *mut SkiaRsKeyframeTrack,
) -> bool {
    !track.is_null() && (*track).inner.finish()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_is_constant(
    track: *const SkiaRsKeyframeTrack,
) -> bool {
    track.is_null() || (*track).inner.is_constant()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_seek_lerp(
    track: *mut SkiaRsKeyframeTrack,
    t: f32,
) -> LerpInfo {
    if track.is_null() {
        return LerpInfo { weight: 0.0, v0_bits: 0, v1_bits: 0 };
    }
    (*track).inner.seek_lerp(t)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_seek_scalar(
    track: *mut SkiaRsKeyframeTrack,
    t: f32,
    target: *mut f32,
) -> bool {
    if track.is_null() || target.is_null() {
        return false;
    }
    (*track).inner.seek_scalar(t, &mut *target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_kf_track_seek_vec(
    track: *mut SkiaRsKeyframeTrack,
    t: f32,
    dst: *mut f32,
    len: usize,
) -> bool {
    if track.is_null() || dst.is_null() || len == 0 {
        return false;
    }
    let out = slice::from_raw_parts_mut(dst, len);
    #[cfg(target_arch = "x86_64")]
    {
        if len >= 8 && has_avx2() {
            return (*track).inner.seek_vector_avx2(t, out);
        }
        if len >= 4 {
            return (*track).inner.seek_vector_sse2(t, out);
        }
    }
    (*track).inner.seek_vector(t, out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_resolve_blend_mode(
    mode: usize,
    out_sk_blend_mode: *mut u32,
) -> u8 {
    match resolve_blend_mode(mode) {
        BlendModeKind::Normal => 0,
        BlendModeKind::Standard(bm) => {
            if !out_sk_blend_mode.is_null() { *out_sk_blend_mode = bm; }
            1
        }
        BlendModeKind::HardMix => 2,
        BlendModeKind::Unsupported => 3,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_hard_mix_sksl(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() { *out_len = HARD_MIX_SKSL.len(); }
    HARD_MIX_SKSL.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_apply_vector_expression(
    result: *const f32,
    result_len: usize,
    dst: *mut f32,
    dst_len: usize,
) -> bool {
    if dst_len == 0 || dst.is_null() { return false; }
    let r = if result.is_null() || result_len == 0 { &[] } else { slice::from_raw_parts(result, result_len) };
    apply_vector_expression(r, slice::from_raw_parts_mut(dst, dst_len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_validate_vector_storage(
    vec_len: usize,
    kf_count: usize,
    out_total: *mut usize,
) -> bool {
    match validate_vector_storage_size(vec_len, kf_count) {
        Some(total) => { if !out_total.is_null() { *out_total = total; } true }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_vec2_adjust_for_rotation(
    lerp: LerpInfo,
    values_len: usize,
    track_rotation: bool,
) -> LerpInfo {
    vec2_adjust_for_rotation(lerp, values_len, track_rotation)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_vec2_extrapolate_spatial(
    pos: *mut f32,
    tan: *const f32,
    path_len: f32,
    weight: f32,
) {
    if pos.is_null() || tan.is_null() { return; }
    let p = slice::from_raw_parts_mut(pos, 2);
    let t = slice::from_raw_parts(tan, 2);
    let out = vec2_extrapolate_spatial([p[0], p[1]], [t[0], t[1]], path_len, weight);
    p.copy_from_slice(&out);
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_vec2_tangent_to_degrees(tx: f32, ty: f32) -> f32 {
    vec2_tangent_to_degrees([tx, ty])
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_vec2_needs_spatial_curve(
    px: f32, py: f32, cx: f32, cy: f32, tox: f32, toy: f32, tix: f32, tiy: f32,
) -> bool {
    vec2_needs_spatial_curve([px, py], [cx, cy], [tox, toy], [tix, tiy])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_vector_to_v3(
    data: *const f32,
    len: usize,
    out_v3: *mut f32,
) {
    if out_v3.is_null() { return; }
    let s = if data.is_null() || len == 0 { &[] } else { slice::from_raw_parts(data, len) };
    slice::from_raw_parts_mut(out_v3, 3).copy_from_slice(&vector_value_to_v3(s));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_color_to_rgba4f(
    data: *const f32,
    len: usize,
    out_rgba: *mut f32,
) {
    if out_rgba.is_null() { return; }
    let s = if data.is_null() || len == 0 { &[] } else { slice::from_raw_parts(data, len) };
    slice::from_raw_parts_mut(out_rgba, 4).copy_from_slice(&color_value_to_rgba4f(s));
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_shape_encoding_len(vertex_count: usize) -> usize {
    shape_encoding_len(vertex_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_decode_shape(
    encoded: *const f32,
    encoded_len: usize,
    cb: Option<extern "C" fn(*mut c_void, u8, f32, f32, f32, f32, f32, f32)>,
    ctx: *mut c_void,
) {
    let Some(emit) = cb else { return; };
    if encoded.is_null() || encoded_len == 0 { return; }
    decode_shape_with(slice::from_raw_parts(encoded, encoded_len), |cmd| {
        emit(ctx, cmd.kind, cmd.c0[0], cmd.c0[1], cmd.c1[0], cmd.c1[1], cmd.p1[0], cmd.p1[1]);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_decode_shape_into(
    encoded: *const f32,
    encoded_len: usize,
    out: *mut SkiaRsShapeCommand,
    out_cap: usize,
) -> usize {
    if encoded.is_null() || encoded_len == 0 || out.is_null() || out_cap == 0 {
        return 0;
    }
    let dst = slice::from_raw_parts_mut(out as *mut ShapeCommand, out_cap);
    decode_shape_into(slice::from_raw_parts(encoded, encoded_len), dst)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_transform_2d(
    params: *const SkiaRsTransform2DParams,
    out_mat9: *mut f32,
) {
    if params.is_null() || out_mat9.is_null() { return; }
    let p = &*params;
    let m = compute_transform_2d(&Transform2DParams {
        anchor_point: p.anchor_point, position: p.position, scale: p.scale,
        rotation: p.rotation, skew: p.skew, skew_axis: p.skew_axis, orientation: p.orientation,
    });
    slice::from_raw_parts_mut(out_mat9, 9).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_3d_rotation(
    orient: *const f32,
    rx: f32,
    ry: f32,
    rz: f32,
    out_rot: *mut f32,
) {
    if orient.is_null() || out_rot.is_null() { return; }
    let o = slice::from_raw_parts(orient, 3);
    slice::from_raw_parts_mut(out_rot, 3)
        .copy_from_slice(&compute_3d_rotation([o[0], o[1], o[2]], rx, ry, rz));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_transform_3d(
    params: *const SkiaRsTransform3DParams,
    out_mat16: *mut f32,
) {
    if params.is_null() || out_mat16.is_null() { return; }
    let p = &*params;
    let m = compute_transform_3d(&Transform3DParams {
        anchor_point: p.anchor_point, position: p.position, scale: p.scale,
        orientation: p.orientation, rx: p.rx, ry: p.ry, rz: p.rz,
    });
    slice::from_raw_parts_mut(out_mat16, 16).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_m44_is_identity(mat16: *const f32) -> bool {
    if mat16.is_null() { return true; }
    let mut a = [0.0f32; 16];
    a.copy_from_slice(slice::from_raw_parts(mat16, 16));
    m44_is_identity(&a)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_camera_poi(
    camera_type: u8,
    pos: *const f32,
    anchor: *const f32,
    out_poi: *mut f32,
) {
    if pos.is_null() || anchor.is_null() || out_poi.is_null() { return; }
    let p = slice::from_raw_parts(pos, 3);
    let a = slice::from_raw_parts(anchor, 3);
    let ty = if camera_type == 0 { CameraType::OneNode } else { CameraType::TwoNode };
    slice::from_raw_parts_mut(out_poi, 3)
        .copy_from_slice(&compute_camera_poi(ty, [p[0], p[1], p[2]], [a[0], a[1], a[2]]));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_camera_matrix(
    pos: *const f32,
    poi: *const f32,
    rot: *const f32,
    vw: f32,
    vh: f32,
    zoom: f32,
    out_mat16: *mut f32,
) {
    if pos.is_null() || poi.is_null() || rot.is_null() || out_mat16.is_null() { return; }
    let p = slice::from_raw_parts(pos, 3);
    let q = slice::from_raw_parts(poi, 3);
    let r = slice::from_raw_parts(rot, 3);
    slice::from_raw_parts_mut(out_mat16, 16).copy_from_slice(&compute_camera_matrix(
        [p[0], p[1], p[2]], [q[0], q[1], q[2]], [r[0], r[1], r[2]], vw, vh, zoom,
    ));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_default_camera_matrix(
    vw: f32,
    vh: f32,
    out_mat16: *mut f32,
) {
    if !out_mat16.is_null() {
        slice::from_raw_parts_mut(out_mat16, 16).copy_from_slice(&default_camera_matrix(vw, vh));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_layer_build_info(
    layer_type: i32,
    out_flags: *mut u32,
) -> u8 {
    let (kind, flags) = layer_build_info(layer_type);
    if !out_flags.is_null() { *out_flags = flags; }
    kind as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_is_camera_layer(layer_type: i32) -> bool {
    is_camera_layer(layer_type)
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_is_layer_active(t: f32, in_pt: f32, out_pt: f32) -> bool {
    is_layer_active(t, in_pt, out_pt)
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_resolve_mask_mode(
    mode: u8,
    raw_inverted: bool,
    is_first_mask: bool,
) -> MaskModeResolution {
    resolve_mask_mode(mode, raw_inverted, is_first_mask)
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_mask_requires_isolation(blend_mode: u32) -> bool {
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
    if !out_sx.is_null() { *out_sx = sx; }
    if !out_sy.is_null() { *out_sy = sy; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_resolve_track_matte_mode(
    matte_mode: usize,
    out_mode: *mut u32,
) -> bool {
    match resolve_track_matte_mode(matte_mode) {
        Some(m) => { if !out_mode.is_null() { *out_mode = m; } true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_validate_animation_params(
    w: f32,
    h: f32,
    fps: f32,
    in_pt: f32,
    out_raw: f32,
    out_timing: *mut SkiaRsAnimationTiming,
) -> bool {
    match validate_animation_params(w, h, fps, in_pt, out_raw) {
        Some(t) => {
            if !out_timing.is_null() {
                *out_timing = SkiaRsAnimationTiming {
                    in_point: t.in_point, out_point: t.out_point, duration: t.duration, fps: t.fps,
                };
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_compute_seek_frame_time(
    t: f64,
    in_pt: f64,
    out_pt: f64,
) -> f32 {
    compute_seek_frame_time(t, in_pt, out_pt)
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
            if !out_t0.is_null() { *out_t0 = t0; }
            if !out_t1.is_null() { *out_t1 = t1; }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_parse_i32_from_f64(dbl: f64, out: *mut i32) -> bool {
    match parse_i32_from_f64(dbl) {
        Some(v) => { if !out.is_null() { *out = v; } true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_parse_usize_from_f64(
    dbl: f64,
    out: *mut usize,
) -> bool {
    match parse_usize_from_f64(dbl) {
        Some(v) => { if !out.is_null() { *out = v; } true }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_opacity_to_percent(alpha: f32) -> f32 {
    opacity_to_percent(alpha)
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_percent_to_opacity(pct: f32) -> f32 {
    percent_to_opacity(pct)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_next_utf8_index(
    bytes: *const u8,
    len: usize,
    index: usize,
) -> usize {
    if bytes.is_null() || len == 0 { return index; }
    next_utf8_index(slice::from_raw_parts(bytes, len), index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_prev_utf8_index(
    bytes: *const u8,
    len: usize,
    index: usize,
) -> usize {
    if bytes.is_null() || len == 0 { return index; }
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
    if !out_lo.is_null() { *out_lo = lo; }
    if !out_hi.is_null() { *out_hi = hi; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_closest_glyph_index(
    centers_xy: *const f32,
    count: usize,
    px: f32,
    py: f32,
) -> usize {
    if centers_xy.is_null() || count == 0 { return 0; }
    let flat = slice::from_raw_parts(centers_xy, count * 2);
    closest_glyph_index_flat(flat, [px, py])
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_cursor_blink_visible(elapsed_ms: i64) -> bool {
    cursor_blink_visible(elapsed_ms)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_cursor_glyph_index(
    cursor_idx: usize,
    prev_utf8_idx: usize,
    clusters: *const usize,
    count: usize,
) -> usize {
    let cl = if clusters.is_null() || count == 0 { &[] } else { slice::from_raw_parts(clusters, count) };
    cursor_glyph_index(cursor_idx, prev_utf8_idx, cl)
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_compute_cursor_layout(
    text_size: f32,
    scale: f32,
    cursor_idx: usize,
    glyph_advance: f32,
    cw: f32,
    ch: f32,
    weight: f32,
) -> CursorLayout {
    compute_cursor_layout(text_size, scale, cursor_idx, glyph_advance, cw, ch, weight)
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_preshape_clamp_font_size(size: f32) -> f32 {
    preshape_clamp_font_size(size)
}

#[no_mangle]
pub extern "C" fn skia_rs_skottie_core_preshape_glyph_scale(font_size: f32) -> f32 {
    preshape_glyph_scale(font_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_quad_to_lottie_tangents(
    p0x: f32, p0y: f32, p1x: f32, p1y: f32, p2x: f32, p2y: f32,
    out_ox: *mut f32, out_oy: *mut f32, out_ix: *mut f32, out_iy: *mut f32,
) {
    let (o, i) = quad_to_lottie_tangents([p0x, p0y], [p1x, p1y], [p2x, p2y]);
    if !out_ox.is_null() { *out_ox = o[0]; }
    if !out_oy.is_null() { *out_oy = o[1]; }
    if !out_ix.is_null() { *out_ix = i[0]; }
    if !out_iy.is_null() { *out_iy = i[1]; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_compute_tool_render_plan(
    t0: f64,
    t1: f64,
    anim_duration: f64,
    native_fps: f64,
    requested_fps: f64,
    out_plan: *mut SkiaRsToolRenderPlan,
) -> bool {
    match compute_tool_render_plan(t0, t1, anim_duration, native_fps, requested_fps) {
        Some(p) => {
            if !out_plan.is_null() {
                *out_plan = SkiaRsToolRenderPlan {
                    frame0: p.frame0, duration: p.duration, fps: p.fps,
                    fps_scale: p.fps_scale, frame_count: p.frame_count,
                };
            }
            true
        }
        None => false,
    }
}

unsafe fn bytes_to_str<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 { "" } else { std::str::from_utf8(slice::from_raw_parts(ptr, len)).unwrap_or("") }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_accept_property_key(
    collapse_mode: bool,
    prefix: *const u8, prefix_len: usize,
    name: *const u8, name_len: usize,
    current_node: *const u8, current_node_len: usize,
    suffix: *const u8, suffix_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    ctx: *mut c_void,
) -> bool {
    match accept_property_key(
        collapse_mode,
        bytes_to_str(prefix, prefix_len),
        bytes_to_str(name, name_len),
        bytes_to_str(current_node, current_node_len),
        bytes_to_str(suffix, suffix_len),
    ) {
        Some(s) => { if let Some(emit) = cb { emit(ctx, s.as_ptr(), s.len()); } true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_push_node_path(
    cur: *const u8, cur_len: usize, name: *const u8, name_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>, ctx: *mut c_void,
) {
    let out = push_node_path(bytes_to_str(cur, cur_len), bytes_to_str(name, name_len));
    if let Some(emit) = cb { emit(ctx, out.as_ptr(), out.len()); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_pop_node_path(
    cur: *const u8, cur_len: usize, name: *const u8, name_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>, ctx: *mut c_void,
) {
    let out = pop_node_path(bytes_to_str(cur, cur_len), bytes_to_str(name, name_len));
    if let Some(emit) = cb { emit(ctx, out.as_ptr(), out.len()); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_core_preshaped_font_name(
    name: *const u8, name_len: usize,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>, ctx: *mut c_void,
) {
    let out = preshaped_font_name(bytes_to_str(name, name_len));
    if let Some(emit) = cb { emit(ctx, out.as_ptr(), out.len()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "x86_64")]
    use skia_rs_skottie_core::keyframe::lerp_vector_scalar;
    use skia_rs_skottie_core::shape_interp::decode_shape;
    #[cfg(target_arch = "x86_64")]
    use skia_rs_skottie_core::shape_interp::lerp_shape_vertices_scalar;

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn test_avx2_lerp_vector_and_shape_bit_exact_0_to_67() {
        use skia_rs_skottie_core::keyframe::{lerp_vector_avx2, lerp_vector_sse2};
        use skia_rs_skottie_core::shape_interp::lerp_shape_vertices_avx2;

        let run_avx2 = has_avx2();

        let weights = [-0.37_f32, 0.0, 0.1234567, 0.33333334, 0.5, 0.9999999, 1.0, 1.42];
        for len in 0..=67 {
            let v0: Vec<f32> = (0..len)
                .map(|i| match i % 11 {
                    0 => -0.0_f32,
                    1 => 0.0_f32,
                    2 => f32::from_bits(0x0000_0001),
                    3 => -1.0e-38_f32,
                    4 => 1.0e20_f32,
                    5 => -3.1415927_f32,
                    _ => (i as f32) * 1.37 - 17.25,
                })
                .collect();
            let v1: Vec<f32> = (0..len)
                .map(|i| match i % 13 {
                    0 => 0.0_f32,
                    1 => -0.0_f32,
                    2 => 1.0e-38_f32,
                    3 => -1.0e20_f32,
                    _ => (i as f32) * -2.71 + 42.125,
                })
                .collect();

            for &w in &weights {
                for &is_const in &[false, true] {
                    let mut dst_s: Vec<f32> = (0..len).map(|i| (i as f32) * 0.5 + 99.0).collect();
                    let mut dst_e = dst_s.clone();
                    let mut dst_a = dst_s.clone();

                    let ch_s = lerp_vector_scalar(&v0, &v1, w, is_const, &mut dst_s);
                    let ch_e = unsafe { lerp_vector_sse2(&v0, &v1, w, is_const, &mut dst_e) };
                    assert_eq!(ch_s, ch_e, "sse2 changed mismatch len={len} w={w} const={is_const}");
                    for i in 0..len {
                        assert_eq!(dst_s[i].to_bits(), dst_e[i].to_bits());
                    }

                    if run_avx2 {
                        let ch_a = unsafe { lerp_vector_avx2(&v0, &v1, w, is_const, &mut dst_a) };
                        assert_eq!(ch_s, ch_a, "avx2 changed mismatch len={len} w={w} const={is_const}");
                        for i in 0..len {
                            assert_eq!(
                                dst_s[i].to_bits(),
                                dst_a[i].to_bits(),
                                "bit mismatch at i={i} len={len} w={w} const={is_const}"
                            );
                        }

                        // Repeat (no change)
                        let ch_s2 = lerp_vector_scalar(&v0, &v1, w, is_const, &mut dst_s);
                        let ch_a2 = unsafe { lerp_vector_avx2(&v0, &v1, w, is_const, &mut dst_a) };
                        assert_eq!(ch_s2, ch_a2);

                        // Shape vertex alias check
                        let mut ds_sh = vec![1.0_f32; len];
                        let mut da_sh = vec![1.0_f32; len];
                        let cs = lerp_shape_vertices_scalar(&v0, &v1, w, is_const, &mut ds_sh);
                        let ca = unsafe { lerp_shape_vertices_avx2(&v0, &v1, w, is_const, &mut da_sh) };
                        assert_eq!(cs, ca);
                        for i in 0..len {
                            assert_eq!(ds_sh[i].to_bits(), da_sh[i].to_bits());
                        }
                    }
                }
            }

            // NaN handling parity for both SSE2 and AVX2
            if len > 0 {
                let mut v0_nan = v0.clone();
                v0_nan[len / 2] = f32::NAN;
                let mut dst_s = v0_nan.clone();
                let mut dst_e = v0_nan.clone();
                let mut dst_a = v0_nan.clone();
                let ch_s = lerp_vector_scalar(&v0_nan, &v1, 0.5, false, &mut dst_s);
                let ch_e = unsafe { lerp_vector_sse2(&v0_nan, &v1, 0.5, false, &mut dst_e) };
                assert_eq!(ch_s, ch_e);
                if run_avx2 {
                    let ch_a = unsafe { lerp_vector_avx2(&v0_nan, &v1, 0.5, false, &mut dst_a) };
                    assert_eq!(ch_s, ch_a);
                }
            }

            // Test FFI KeyframeTrack seek_vec (dispatches AVX2 for len >= 8, SSE2 for 4..7) vs scalar
            if len > 0 {
                unsafe {
                    let tr = skia_rs_skottie_core_kf_track_new(false, len, 2);
                    assert!(skia_rs_skottie_core_kf_track_push_vec(
                        tr, 0.0, v0.as_ptr(), len, false, false, 0.0, 0.0, 0.0, 0.0
                    ));
                    assert!(skia_rs_skottie_core_kf_track_push_vec(
                        tr, 1.0, v1.as_ptr(), len, false, false, 0.0, 0.0, 0.0, 0.0
                    ));
                    assert!(skia_rs_skottie_core_kf_track_finish(tr));

                    let mut dst_ffi = vec![7.5_f32; len];
                    let mut dst_ref = vec![7.5_f32; len];
                    let ch_ffi = skia_rs_skottie_core_kf_track_seek_vec(tr, 0.37, dst_ffi.as_mut_ptr(), len);
                    let ch_ref = lerp_vector_scalar(&v0, &v1, 0.37, false, &mut dst_ref);
                    assert_eq!(ch_ffi, ch_ref);
                    for i in 0..len {
                        assert_eq!(dst_ffi[i].to_bits(), dst_ref[i].to_bits());
                    }
                    skia_rs_skottie_core_kf_track_destroy(tr);
                }
            }
        }
    }

    #[test]
    fn test_ffi_decode_shape_into_matches_decode_shape() {
        let encoded = [
            0.0_f32, 0.0, 0.0, 0.0, 5.0, 0.0,
            10.0, 10.0, 0.0, -5.0, 0.0, 0.0,
            20.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            1.0,
        ];
        let expected = decode_shape(&encoded);
        let mut out = [SkiaRsShapeCommand {
            kind: 0,
            c0: [0.0; 2],
            c1: [0.0; 2],
            p1: [0.0; 2],
        }; 8];
        let n = unsafe {
            skia_rs_skottie_core_decode_shape_into(
                encoded.as_ptr(),
                encoded.len(),
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(n, expected.len());
        for i in 0..n {
            assert_eq!(out[i].kind, expected[i].kind);
            assert_eq!(out[i].c0, expected[i].c0);
            assert_eq!(out[i].c1, expected[i].c1);
            assert_eq!(out[i].p1, expected[i].p1);
        }
    }
}
