//! C++/Rust FFI bindings for `skia-rs-sksg` (`P5.13`: `modules/sksg/src/`).

use std::slice;

use skia_rs_sksg::{
    effects::{
        gradient_color_filter_kind, make_2_color_gradient_matrix, make_n_color_gradient_tables,
        mask_hit_test_passes, opacity_is_active, opacity_render_action, revalidate_clip,
        revalidate_mask_bounds, GradientColorFilterKind, MaskMode, OpacityRenderAction,
        LUMINANCE_MATRIX,
    },
    geometry::{
        geometry_bounds_contains, image_bounds, merge_mode_to_path_op, normalize_dash_intervals,
        plan_offset_effect, plane_bounds, revalidate_path_bounds, text_aligned_position,
        text_revalidate_bounds, MergeMode, PathFillType, TextAlign,
    },
    invalidation::inval_rect_update,
    math::{Color4f, Matrix3, Matrix44, Point, Rect},
    node::{
        begin_revalidate, finish_revalidate, initial_bounds, initial_flags, step_invalidate,
    },
    paint::{compute_paint_alpha, normalize_gradient_stops, radial_gradient_use_simple_radial, ColorStop},
    render::{
        draw_should_skip, is_visible, mask_shader_relative_matrix, modulate_opacity,
        plan_paint_modulation, plan_set_isolation, requires_isolation, set_visible_flags,
        should_hit_test, should_render, GroupRevalidateState,
    },
    transform::{
        concat_dim, concat_m33, concat_m44, invert_m33_or_identity, invert_m44_or_identity,
        transform_effect_map_bounds, transform_effect_map_hit_point, TransformDim,
    },
};

// ============================================================================
// C-ABI structs
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSksgRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<Rect> for SkiaRsSksgRect {
    #[inline]
    fn from(r: Rect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<SkiaRsSksgRect> for Rect {
    #[inline]
    fn from(r: SkiaRsSksgRect) -> Self {
        Self::from_ltrb(r.left, r.top, r.right, r.bottom)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSksgPoint {
    pub x: f32,
    pub y: f32,
}

impl From<Point> for SkiaRsSksgPoint {
    #[inline]
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}

impl From<SkiaRsSksgPoint> for Point {
    #[inline]
    fn from(p: SkiaRsSksgPoint) -> Self {
        Self::new(p.x, p.y)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgMatrix3 {
    pub m: [f32; 9],
}

impl From<Matrix3> for SkiaRsSksgMatrix3 {
    #[inline]
    fn from(m: Matrix3) -> Self {
        Self { m: m.m }
    }
}

impl From<SkiaRsSksgMatrix3> for Matrix3 {
    #[inline]
    fn from(m: SkiaRsSksgMatrix3) -> Self {
        Self::from_array(m.m)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgMatrix44 {
    pub m: [f32; 16],
}

impl From<Matrix44> for SkiaRsSksgMatrix44 {
    #[inline]
    fn from(m: Matrix44) -> Self {
        Self { m: m.m }
    }
}

impl From<SkiaRsSksgMatrix44> for Matrix44 {
    #[inline]
    fn from(m: SkiaRsSksgMatrix44) -> Self {
        Self::from_array(m.m)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSksgColor4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl From<Color4f> for SkiaRsSksgColor4f {
    #[inline]
    fn from(c: Color4f) -> Self {
        Self {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        }
    }
}

impl From<SkiaRsSksgColor4f> for Color4f {
    #[inline]
    fn from(c: SkiaRsSksgColor4f) -> Self {
        Self {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgColorStop {
    pub position: f32,
    pub color: SkiaRsSksgColor4f,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgInvalidateStep {
    pub propagate: bool,
    pub next_damage_bubbling: bool,
    pub new_flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgRevalidateBegin {
    pub should_revalidate: bool,
    pub generate_damage: bool,
    pub suppress_child_ic: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgRevalidateFinish {
    pub new_flags: u32,
    pub emit_prev_bounds: bool,
    pub emit_new_bounds: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgPaintModulationPlan {
    pub new_alpha: u8,
    pub apply_shader: bool,
    pub shader_local_matrix: SkiaRsSksgMatrix3,
    pub apply_mask_shader_blend: bool,
    pub mask_local_matrix: SkiaRsSksgMatrix3,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgIsolationPlan {
    pub do_save_layer: bool,
    pub capture_mask_shader: bool,
    pub mask_local_matrix: SkiaRsSksgMatrix3,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgGroupRevalidateState {
    pub bounds: SkiaRsSksgRect,
    pub requires_isolation: bool,
    pub count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgClipRevalidateResult {
    pub bounds: SkiaRsSksgRect,
    pub noop: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgOffsetPlan {
    pub apply: bool,
    pub stroke_width: f32,
    pub path_op: u32,
}

#[inline]
unsafe fn read_m3(ptr: *const SkiaRsSksgMatrix3) -> Matrix3 {
    if ptr.is_null() {
        Matrix3::IDENTITY
    } else {
        (*ptr).into()
    }
}

#[inline]
unsafe fn read_m44(ptr: *const SkiaRsSksgMatrix44) -> Matrix44 {
    if ptr.is_null() {
        Matrix44::IDENTITY
    } else {
        (*ptr).into()
    }
}

// ============================================================================
// InvalidationController
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_inval_rect_update(
    r: SkiaRsSksgRect,
    ctm: *const SkiaRsSksgMatrix3,
    bounds: *mut SkiaRsSksgRect,
    out_mapped: *mut SkiaRsSksgRect,
) -> bool {
    let ctm_m = read_m3(ctm);
    let mut b: Rect = if bounds.is_null() {
        Rect::EMPTY
    } else {
        (*bounds).into()
    };
    match inval_rect_update(r.into(), &ctm_m, &mut b) {
        Some(mapped) => {
            if !bounds.is_null() {
                *bounds = b.into();
            }
            if !out_mapped.is_null() {
                *out_mapped = mapped.into();
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// Node
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksg_node_initial_flags() -> u32 {
    initial_flags()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_node_initial_bounds() -> SkiaRsSksgRect {
    initial_bounds().into()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_node_step_invalidate(
    cur_flags: u32,
    inval_traits: u32,
    damage_bubbling: bool,
) -> SkiaRsSksgInvalidateStep {
    let s = step_invalidate(cur_flags, inval_traits, damage_bubbling);
    SkiaRsSksgInvalidateStep {
        propagate: s.propagate,
        next_damage_bubbling: s.next_damage_bubbling,
        new_flags: s.new_flags,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_node_begin_revalidate(
    cur_flags: u32,
    inval_traits: u32,
    has_ic: bool,
) -> SkiaRsSksgRevalidateBegin {
    let b = begin_revalidate(cur_flags, inval_traits, has_ic);
    SkiaRsSksgRevalidateBegin {
        should_revalidate: b.should_revalidate,
        generate_damage: b.generate_damage,
        suppress_child_ic: b.suppress_child_ic,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_node_finish_revalidate(
    cur_flags: u32,
    generate_damage: bool,
    prev_bounds: SkiaRsSksgRect,
    new_bounds: SkiaRsSksgRect,
) -> SkiaRsSksgRevalidateFinish {
    let f = finish_revalidate(
        cur_flags,
        generate_damage,
        prev_bounds.into(),
        new_bounds.into(),
    );
    SkiaRsSksgRevalidateFinish {
        new_flags: f.new_flags,
        emit_prev_bounds: f.emit_prev_bounds,
        emit_new_bounds: f.emit_new_bounds,
    }
}

// ============================================================================
// RenderNode / RenderContext / Draw / Group
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksg_render_is_visible(node_flags: u8) -> bool {
    is_visible(node_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_render_set_visible(
    node_flags: u8,
    visible: bool,
    out_flags: *mut u8,
) -> bool {
    let (next, changed) = set_visible_flags(node_flags, visible);
    if !out_flags.is_null() {
        *out_flags = next;
    }
    changed
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_render_should_render(
    node_flags: u8,
    bounds: SkiaRsSksgRect,
) -> bool {
    should_render(node_flags, bounds.into())
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_render_should_hit_test(
    bounds: SkiaRsSksgRect,
    p: SkiaRsSksgPoint,
) -> bool {
    should_hit_test(bounds.into(), p.into())
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_ctx_requires_isolation(
    opacity: f32,
    has_color_filter: bool,
    has_mask_shader: bool,
    has_blender: bool,
) -> bool {
    requires_isolation(opacity, has_color_filter, has_mask_shader, has_blender)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_ctx_modulate_opacity(cur_opacity: f32, opacity: f32) -> f32 {
    modulate_opacity(cur_opacity, opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_ctx_mask_relative_matrix(
    mask_ctm: *const SkiaRsSksgMatrix3,
    ctm: *const SkiaRsSksgMatrix3,
    out_rel: *mut SkiaRsSksgMatrix3,
) -> bool {
    match mask_shader_relative_matrix(read_m3(mask_ctm), read_m3(ctm)) {
        Some(rel) => {
            if !out_rel.is_null() {
                *out_rel = rel.into();
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_ctx_plan_paint_modulation(
    paint_alpha: u8,
    opacity: f32,
    has_shader: bool,
    shader_ctm: *const SkiaRsSksgMatrix3,
    has_mask_shader: bool,
    mask_ctm: *const SkiaRsSksgMatrix3,
    ctm: *const SkiaRsSksgMatrix3,
    is_layer_paint: bool,
) -> SkiaRsSksgPaintModulationPlan {
    let p = plan_paint_modulation(
        paint_alpha,
        opacity,
        has_shader,
        read_m3(shader_ctm),
        has_mask_shader,
        read_m3(mask_ctm),
        read_m3(ctm),
        is_layer_paint,
    );
    SkiaRsSksgPaintModulationPlan {
        new_alpha: p.new_alpha,
        apply_shader: p.apply_shader,
        shader_local_matrix: p.shader_local_matrix.into(),
        apply_mask_shader_blend: p.apply_mask_shader_blend,
        mask_local_matrix: p.mask_local_matrix.into(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_ctx_plan_set_isolation(
    isolation: bool,
    opacity: f32,
    has_color_filter: bool,
    has_mask_shader: bool,
    has_blender: bool,
    mask_ctm: *const SkiaRsSksgMatrix3,
    ctm: *const SkiaRsSksgMatrix3,
) -> SkiaRsSksgIsolationPlan {
    let p = plan_set_isolation(
        isolation,
        opacity,
        has_color_filter,
        has_mask_shader,
        has_blender,
        read_m3(mask_ctm),
        read_m3(ctm),
    );
    SkiaRsSksgIsolationPlan {
        do_save_layer: p.do_save_layer,
        capture_mask_shader: p.capture_mask_shader,
        mask_local_matrix: p.mask_local_matrix.into(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_draw_should_skip(
    nothing_to_draw: bool,
    is_stroke_style: bool,
    stroke_width: f32,
) -> bool {
    draw_should_skip(nothing_to_draw, is_stroke_style, stroke_width)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_group_state_init() -> SkiaRsSksgGroupRevalidateState {
    let s = GroupRevalidateState::new();
    SkiaRsSksgGroupRevalidateState {
        bounds: s.bounds.into(),
        requires_isolation: s.requires_isolation,
        count: s.count,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_group_state_add_child(
    state: *mut SkiaRsSksgGroupRevalidateState,
    child_bounds: SkiaRsSksgRect,
) {
    if state.is_null() {
        return;
    }
    let mut s = GroupRevalidateState {
        bounds: (*state).bounds.into(),
        requires_isolation: (*state).requires_isolation,
        count: (*state).count,
    };
    s.add_child_bounds(child_bounds.into());
    (*state).bounds = s.bounds.into();
    (*state).requires_isolation = s.requires_isolation;
    (*state).count = s.count;
}

// ============================================================================
// Effects (Clip, Mask, Opacity, ColorFilter)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksg_clip_revalidate(
    clip_bounds: SkiaRsSksgRect,
    child_bounds: SkiaRsSksgRect,
    force_clip: bool,
    clip_contains_child: bool,
) -> SkiaRsSksgClipRevalidateResult {
    let r = revalidate_clip(
        clip_bounds.into(),
        child_bounds.into(),
        force_clip,
        clip_contains_child,
    );
    SkiaRsSksgClipRevalidateResult {
        bounds: r.bounds.into(),
        noop: r.noop,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_mask_is_inverted(mode: u32) -> bool {
    MaskMode::from_u32(mode).is_inverted()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_mask_is_luma(mode: u32) -> bool {
    MaskMode::from_u32(mode).is_luma()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_mask_hit_test_passes(mode: u32, mask_node_hit: bool) -> bool {
    mask_hit_test_passes(MaskMode::from_u32(mode), mask_node_hit)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_mask_revalidate_bounds(
    mode: u32,
    mask_bounds: SkiaRsSksgRect,
    child_bounds: SkiaRsSksgRect,
) -> SkiaRsSksgRect {
    revalidate_mask_bounds(
        MaskMode::from_u32(mode),
        mask_bounds.into(),
        child_bounds.into(),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_opacity_render_action(opacity: f32) -> u32 {
    match opacity_render_action(opacity) {
        OpacityRenderAction::Skip => 0,
        OpacityRenderAction::Passthrough => 1,
        OpacityRenderAction::Modulate => 2,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_opacity_is_active(opacity: f32) -> bool {
    opacity_is_active(opacity)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_gradient_cf_kind(color_count: usize, weight: f32) -> u32 {
    match gradient_color_filter_kind(color_count, weight) {
        GradientColorFilterKind::None => 0,
        GradientColorFilterKind::TwoColorMatrix => 1,
        GradientColorFilterKind::NColorTable => 2,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_gradient_cf_2color_matrix(
    c0: u32,
    c1: u32,
    out_matrix20: *mut f32,
) {
    if out_matrix20.is_null() {
        return;
    }
    let m = make_2_color_gradient_matrix(c0, c1);
    slice::from_raw_parts_mut(out_matrix20, 20).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_gradient_cf_ncolor_tables(
    colors: *const u32,
    count: usize,
    out_r: *mut u8,
    out_g: *mut u8,
    out_b: *mut u8,
    out_lum_matrix20: *mut f32,
) {
    if colors.is_null() || count <= 2 {
        return;
    }
    let slice_colors = slice::from_raw_parts(colors, count);
    let tables = make_n_color_gradient_tables(slice_colors);
    if !out_r.is_null() {
        slice::from_raw_parts_mut(out_r, 256).copy_from_slice(&tables.r);
    }
    if !out_g.is_null() {
        slice::from_raw_parts_mut(out_g, 256).copy_from_slice(&tables.g);
    }
    if !out_b.is_null() {
        slice::from_raw_parts_mut(out_b, 256).copy_from_slice(&tables.b);
    }
    if !out_lum_matrix20.is_null() {
        slice::from_raw_parts_mut(out_lum_matrix20, 20).copy_from_slice(&LUMINANCE_MATRIX);
    }
}

// ============================================================================
// Paint & Gradient
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksg_paint_compute_alpha(base_alpha: u8, opacity: f32) -> u8 {
    compute_paint_alpha(base_alpha, opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_gradient_normalize_stops(
    stops: *const SkiaRsSksgColorStop,
    count: usize,
    out_colors: *mut SkiaRsSksgColor4f,
    out_positions: *mut f32,
) -> usize {
    if stops.is_null() || count == 0 {
        return 0;
    }
    let raw = slice::from_raw_parts(stops, count);
    let rust_stops: Vec<ColorStop> = raw
        .iter()
        .map(|s| ColorStop {
            position: s.position,
            color: s.color.into(),
        })
        .collect();
    let Some(norm) = normalize_gradient_stops(&rust_stops) else {
        return 0;
    };
    let n = norm.colors.len();
    if !out_colors.is_null() {
        let dst = slice::from_raw_parts_mut(out_colors, n);
        for (d, c) in dst.iter_mut().zip(norm.colors.into_iter()) {
            *d = c.into();
        }
    }
    if !out_positions.is_null() {
        slice::from_raw_parts_mut(out_positions, n).copy_from_slice(&norm.positions);
    }
    n
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_radial_use_simple(
    start_center: SkiaRsSksgPoint,
    end_center: SkiaRsSksgPoint,
    start_radius: f32,
) -> bool {
    radial_gradient_use_simple_radial(start_center.into(), end_center.into(), start_radius)
}

// ============================================================================
// Geometry / Merge / Dash / Offset / Text / Image
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksg_geometry_bounds_contains(
    bounds: SkiaRsSksgRect,
    p: SkiaRsSksgPoint,
) -> bool {
    geometry_bounds_contains(bounds.into(), p.into())
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_path_revalidate_bounds(
    fill_type: u32,
    tight_bounds: SkiaRsSksgRect,
) -> SkiaRsSksgRect {
    revalidate_path_bounds(PathFillType::from_u32(fill_type), tight_bounds.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_plane_bounds() -> SkiaRsSksgRect {
    plane_bounds().into()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_merge_mode_to_path_op(mode: u32) -> u32 {
    merge_mode_to_path_op(MergeMode::from_u32(mode)) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_dash_normalized_len(len: usize) -> usize {
    if len == 0 {
        0
    } else if (len & 1) != 0 {
        len * 2
    } else {
        len
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_dash_normalize_intervals(
    intervals: *const f32,
    len: usize,
    out: *mut f32,
) -> usize {
    if intervals.is_null() || len == 0 {
        return 0;
    }
    let src = slice::from_raw_parts(intervals, len);
    let Some(norm) = normalize_dash_intervals(src) else {
        return 0;
    };
    let n = norm.len();
    if !out.is_null() {
        slice::from_raw_parts_mut(out, n).copy_from_slice(&norm);
    }
    n
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_offset_plan(offset: f32, min_scale: f32) -> SkiaRsSksgOffsetPlan {
    let p = plan_offset_effect(offset, min_scale);
    SkiaRsSksgOffsetPlan {
        apply: p.apply,
        stroke_width: p.stroke_width,
        path_op: p.op as u32,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_text_aligned_position(
    pos: SkiaRsSksgPoint,
    advance: f32,
    align: u32,
) -> SkiaRsSksgPoint {
    text_aligned_position(pos.into(), advance, TextAlign::from_u32(align)).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_text_revalidate_bounds(
    pos: SkiaRsSksgPoint,
    blob_bounds: SkiaRsSksgRect,
    align: u32,
) -> SkiaRsSksgRect {
    text_revalidate_bounds(pos.into(), blob_bounds.into(), TextAlign::from_u32(align)).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_image_bounds(
    has_image: bool,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> SkiaRsSksgRect {
    image_bounds(has_image, left, top, right, bottom).into()
}

// ============================================================================
// Transform
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksg_transform_concat_is_44(a_is_44: bool, b_is_44: bool) -> bool {
    concat_dim(a_is_44, b_is_44) == TransformDim::M44
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_concat_m33(
    a: *const SkiaRsSksgMatrix3,
    b: *const SkiaRsSksgMatrix3,
    out: *mut SkiaRsSksgMatrix3,
) {
    if out.is_null() {
        return;
    }
    *out = concat_m33(read_m3(a), read_m3(b)).into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_concat_m44(
    a: *const SkiaRsSksgMatrix44,
    b: *const SkiaRsSksgMatrix44,
    out: *mut SkiaRsSksgMatrix44,
) {
    if out.is_null() {
        return;
    }
    *out = concat_m44(read_m44(a), read_m44(b)).into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_invert_m33(
    m: *const SkiaRsSksgMatrix3,
    out: *mut SkiaRsSksgMatrix3,
) {
    if out.is_null() {
        return;
    }
    *out = invert_m33_or_identity(read_m3(m)).into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_invert_m44(
    m: *const SkiaRsSksgMatrix44,
    out: *mut SkiaRsSksgMatrix44,
) {
    if out.is_null() {
        return;
    }
    *out = invert_m44_or_identity(read_m44(m)).into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_m33_to_m44(
    m: *const SkiaRsSksgMatrix3,
    out: *mut SkiaRsSksgMatrix44,
) {
    if out.is_null() {
        return;
    }
    *out = Matrix44::from_matrix3(read_m3(m)).into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_m44_to_m33(
    m: *const SkiaRsSksgMatrix44,
    out: *mut SkiaRsSksgMatrix3,
) {
    if out.is_null() {
        return;
    }
    *out = read_m44(m).as_matrix3().into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_effect_map_bounds(
    local: *const SkiaRsSksgMatrix3,
    child_bounds: SkiaRsSksgRect,
) -> SkiaRsSksgRect {
    transform_effect_map_bounds(read_m3(local), child_bounds.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_effect_map_hit_point(
    m44: *const SkiaRsSksgMatrix44,
    p: SkiaRsSksgPoint,
) -> SkiaRsSksgPoint {
    transform_effect_map_hit_point(read_m44(m44), p.into()).into()
}
