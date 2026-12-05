//! C++/Rust FFI bindings for `skia-rs-sksg` (`P5.13` / `P5.5`: `modules/sksg/src/`).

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
    node::{begin_revalidate, finish_revalidate, initial_bounds, initial_flags, step_invalidate},
    paint::{
        compute_paint_alpha, normalize_gradient_stops, radial_gradient_use_simple_radial, ColorStop,
    },
    render::{
        draw_should_skip, is_visible, mask_shader_relative_matrix, modulate_opacity,
        plan_paint_modulation, plan_set_isolation, requires_isolation, set_visible_flags,
        should_hit_test, should_render, GroupRevalidateState,
    },
    transform::{
        concat_m33, concat_m44, invert_m33_or_identity, invert_m44_or_identity,
        transform_effect_map_bounds, transform_effect_map_hit_point,
    },
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSksgRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSksgPoint {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgColorStop {
    pub position: f32,
    pub color: [f32; 4],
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
    pub shader_local_matrix: [f32; 9],
    pub apply_mask_shader_blend: bool,
    pub mask_local_matrix: [f32; 9],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSksgIsolationPlan {
    pub do_save_layer: bool,
    pub capture_mask_shader: bool,
    pub mask_local_matrix: [f32; 9],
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
fn to_rect(r: SkiaRsSksgRect) -> Rect {
    Rect::from_ltrb(r.left, r.top, r.right, r.bottom)
}
#[inline]
fn from_rect(r: Rect) -> SkiaRsSksgRect {
    SkiaRsSksgRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}
#[inline]
fn to_pt(p: SkiaRsSksgPoint) -> Point {
    Point::new(p.x, p.y)
}
#[inline]
fn from_pt(p: Point) -> SkiaRsSksgPoint {
    SkiaRsSksgPoint { x: p.x, y: p.y }
}
#[inline]
unsafe fn read_m3(p: *const f32) -> Matrix3 {
    if p.is_null() {
        Matrix3::IDENTITY
    } else {
        let mut a = [0.0f32; 9];
        a.copy_from_slice(slice::from_raw_parts(p, 9));
        Matrix3::from_array(a)
    }
}
#[inline]
unsafe fn read_m44(p: *const f32) -> Matrix44 {
    if p.is_null() {
        Matrix44::IDENTITY
    } else {
        let mut a = [0.0f32; 16];
        a.copy_from_slice(slice::from_raw_parts(p, 16));
        Matrix44::from_array(a)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_inval_rect_update(
    r: SkiaRsSksgRect,
    ctm9: *const f32,
    bounds: *mut SkiaRsSksgRect,
    out_mapped: *mut SkiaRsSksgRect,
) -> bool {
    let mut b = if bounds.is_null() { Rect::EMPTY } else { to_rect(*bounds) };
    let Some(mapped) = inval_rect_update(to_rect(r), &read_m3(ctm9), &mut b) else {
        return false;
    };
    if !bounds.is_null() {
        *bounds = from_rect(b);
    }
    if !out_mapped.is_null() {
        *out_mapped = from_rect(mapped);
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_node_initial_flags() -> u32 {
    initial_flags()
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_node_initial_bounds() -> SkiaRsSksgRect {
    from_rect(initial_bounds())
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
    let f = finish_revalidate(cur_flags, generate_damage, to_rect(prev_bounds), to_rect(new_bounds));
    SkiaRsSksgRevalidateFinish {
        new_flags: f.new_flags,
        emit_prev_bounds: f.emit_prev_bounds,
        emit_new_bounds: f.emit_new_bounds,
    }
}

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
pub extern "C" fn skia_rs_sksg_render_should_render(node_flags: u8, bounds: SkiaRsSksgRect) -> bool {
    should_render(node_flags, to_rect(bounds))
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_render_should_hit_test(
    bounds: SkiaRsSksgRect,
    p: SkiaRsSksgPoint,
) -> bool {
    should_hit_test(to_rect(bounds), to_pt(p))
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_ctx_requires_isolation(
    opacity: f32,
    has_cf: bool,
    has_ms: bool,
    has_bl: bool,
) -> bool {
    requires_isolation(opacity, has_cf, has_ms, has_bl)
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_ctx_modulate_opacity(cur_opacity: f32, opacity: f32) -> f32 {
    modulate_opacity(cur_opacity, opacity)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_ctx_mask_relative_matrix(
    mask_ctm9: *const f32,
    ctm9: *const f32,
    out_rel9: *mut f32,
) -> bool {
    let Some(rel) = mask_shader_relative_matrix(read_m3(mask_ctm9), read_m3(ctm9)) else {
        return false;
    };
    if !out_rel9.is_null() {
        slice::from_raw_parts_mut(out_rel9, 9).copy_from_slice(&rel.m);
    }
    true
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_ctx_plan_paint_modulation(
    paint_alpha: u8,
    opacity: f32,
    has_shader: bool,
    shader_ctm9: *const f32,
    has_mask_shader: bool,
    mask_ctm9: *const f32,
    ctm9: *const f32,
    is_layer_paint: bool,
) -> SkiaRsSksgPaintModulationPlan {
    let p = plan_paint_modulation(
        paint_alpha,
        opacity,
        has_shader,
        read_m3(shader_ctm9),
        has_mask_shader,
        read_m3(mask_ctm9),
        read_m3(ctm9),
        is_layer_paint,
    );
    SkiaRsSksgPaintModulationPlan {
        new_alpha: p.new_alpha,
        apply_shader: p.apply_shader,
        shader_local_matrix: p.shader_local_matrix.m,
        apply_mask_shader_blend: p.apply_mask_shader_blend,
        mask_local_matrix: p.mask_local_matrix.m,
    }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_ctx_plan_set_isolation(
    isolation: bool,
    opacity: f32,
    has_cf: bool,
    has_ms: bool,
    has_bl: bool,
    mask_ctm9: *const f32,
    ctm9: *const f32,
) -> SkiaRsSksgIsolationPlan {
    let p = plan_set_isolation(
        isolation,
        opacity,
        has_cf,
        has_ms,
        has_bl,
        read_m3(mask_ctm9),
        read_m3(ctm9),
    );
    SkiaRsSksgIsolationPlan {
        do_save_layer: p.do_save_layer,
        capture_mask_shader: p.capture_mask_shader,
        mask_local_matrix: p.mask_local_matrix.m,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_draw_should_skip(
    nothing_to_draw: bool,
    is_stroke: bool,
    stroke_width: f32,
) -> bool {
    draw_should_skip(nothing_to_draw, is_stroke, stroke_width)
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_group_state_init() -> SkiaRsSksgGroupRevalidateState {
    let s = GroupRevalidateState::new();
    SkiaRsSksgGroupRevalidateState {
        bounds: from_rect(s.bounds),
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
        bounds: to_rect((*state).bounds),
        requires_isolation: (*state).requires_isolation,
        count: (*state).count,
    };
    s.add_child_bounds(to_rect(child_bounds));
    (*state).bounds = from_rect(s.bounds);
    (*state).requires_isolation = s.requires_isolation;
    (*state).count = s.count;
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_clip_revalidate(
    clip_bounds: SkiaRsSksgRect,
    child_bounds: SkiaRsSksgRect,
    force_clip: bool,
    clip_contains_child: bool,
) -> SkiaRsSksgClipRevalidateResult {
    let r = revalidate_clip(
        to_rect(clip_bounds),
        to_rect(child_bounds),
        force_clip,
        clip_contains_child,
    );
    SkiaRsSksgClipRevalidateResult {
        bounds: from_rect(r.bounds),
        noop: r.noop,
    }
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_mask_mode_flags(mode: u32) -> u8 {
    let m = MaskMode::from_u32(mode);
    (m.is_luma() as u8) | ((m.is_inverted() as u8) << 1)
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_mask_hit_test_passes(mode: u32, mask_hit: bool) -> bool {
    mask_hit_test_passes(MaskMode::from_u32(mode), mask_hit)
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_mask_revalidate_bounds(
    mode: u32,
    mask_bounds: SkiaRsSksgRect,
    child_bounds: SkiaRsSksgRect,
) -> SkiaRsSksgRect {
    from_rect(revalidate_mask_bounds(
        MaskMode::from_u32(mode),
        to_rect(mask_bounds),
        to_rect(child_bounds),
    ))
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_opacity_action(opacity: f32) -> u32 {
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
pub unsafe extern "C" fn skia_rs_sksg_gradient_cf_eval(
    colors: *const u32,
    count: usize,
    weight: f32,
    out_matrix20: *mut f32,
    out_r: *mut u8,
    out_g: *mut u8,
    out_b: *mut u8,
) -> u32 {
    match gradient_color_filter_kind(count, weight) {
        GradientColorFilterKind::None => 0,
        GradientColorFilterKind::TwoColorMatrix => {
            if !colors.is_null() && count >= 2 && !out_matrix20.is_null() {
                let s = slice::from_raw_parts(colors, count);
                slice::from_raw_parts_mut(out_matrix20, 20)
                    .copy_from_slice(&make_2_color_gradient_matrix(s[0], s[1]));
            }
            1
        }
        GradientColorFilterKind::NColorTable => {
            if !colors.is_null() && count > 2 {
                let t = make_n_color_gradient_tables(slice::from_raw_parts(colors, count));
                if !out_r.is_null() {
                    slice::from_raw_parts_mut(out_r, 256).copy_from_slice(&t.r);
                }
                if !out_g.is_null() {
                    slice::from_raw_parts_mut(out_g, 256).copy_from_slice(&t.g);
                }
                if !out_b.is_null() {
                    slice::from_raw_parts_mut(out_b, 256).copy_from_slice(&t.b);
                }
                if !out_matrix20.is_null() {
                    slice::from_raw_parts_mut(out_matrix20, 20).copy_from_slice(&LUMINANCE_MATRIX);
                }
            }
            2
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksg_paint_compute_alpha(base_alpha: u8, opacity: f32) -> u8 {
    compute_paint_alpha(base_alpha, opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_gradient_normalize_stops(
    stops: *const SkiaRsSksgColorStop,
    count: usize,
    out_colors_f32x4: *mut f32,
    out_positions: *mut f32,
) -> usize {
    if stops.is_null() || count == 0 {
        return 0;
    }
    let rust_stops: Vec<ColorStop> = slice::from_raw_parts(stops, count)
        .iter()
        .map(|s| ColorStop {
            position: s.position,
            color: Color4f {
                r: s.color[0],
                g: s.color[1],
                b: s.color[2],
                a: s.color[3],
            },
        })
        .collect();
    let Some(norm) = normalize_gradient_stops(&rust_stops) else {
        return 0;
    };
    let n = norm.colors.len();
    if !out_colors_f32x4.is_null() {
        let dst = slice::from_raw_parts_mut(out_colors_f32x4, n * 4);
        for (i, c) in norm.colors.iter().enumerate() {
            dst[i * 4..i * 4 + 4].copy_from_slice(&[c.r, c.g, c.b, c.a]);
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
    radial_gradient_use_simple_radial(to_pt(start_center), to_pt(end_center), start_radius)
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_geometry_bounds_contains(
    bounds: SkiaRsSksgRect,
    p: SkiaRsSksgPoint,
) -> bool {
    geometry_bounds_contains(to_rect(bounds), to_pt(p))
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_path_revalidate_bounds(
    fill_type: u32,
    tight_bounds: SkiaRsSksgRect,
) -> SkiaRsSksgRect {
    from_rect(revalidate_path_bounds(
        PathFillType::from_u32(fill_type),
        to_rect(tight_bounds),
    ))
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_plane_bounds() -> SkiaRsSksgRect {
    from_rect(plane_bounds())
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_merge_mode_to_path_op(mode: u32) -> u32 {
    merge_mode_to_path_op(MergeMode::from_u32(mode)) as u32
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
    let Some(norm) = normalize_dash_intervals(slice::from_raw_parts(intervals, len)) else {
        return 0;
    };
    if !out.is_null() {
        slice::from_raw_parts_mut(out, norm.len()).copy_from_slice(&norm);
    }
    norm.len()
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
    from_pt(text_aligned_position(to_pt(pos), advance, TextAlign::from_u32(align)))
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_text_revalidate_bounds(
    pos: SkiaRsSksgPoint,
    blob_bounds: SkiaRsSksgRect,
    align: u32,
) -> SkiaRsSksgRect {
    from_rect(text_revalidate_bounds(
        to_pt(pos),
        to_rect(blob_bounds),
        TextAlign::from_u32(align),
    ))
}
#[no_mangle]
pub extern "C" fn skia_rs_sksg_image_bounds(
    has_image: bool,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> SkiaRsSksgRect {
    from_rect(image_bounds(has_image, left, top, right, bottom))
}

/// Unified transform matrix operation:
/// `op`: 0=concat_m33, 1=concat_m44, 2=invert_m33, 3=invert_m44, 4=m33_to_m44, 5=m44_to_m33.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_op(
    op: u32,
    a: *const f32,
    b: *const f32,
    out: *mut f32,
) {
    if out.is_null() {
        return;
    }
    match op {
        0 => slice::from_raw_parts_mut(out, 9).copy_from_slice(&concat_m33(read_m3(a), read_m3(b)).m),
        1 => slice::from_raw_parts_mut(out, 16)
            .copy_from_slice(&concat_m44(read_m44(a), read_m44(b)).m),
        2 => slice::from_raw_parts_mut(out, 9)
            .copy_from_slice(&invert_m33_or_identity(read_m3(a)).m),
        3 => slice::from_raw_parts_mut(out, 16)
            .copy_from_slice(&invert_m44_or_identity(read_m44(a)).m),
        4 => slice::from_raw_parts_mut(out, 16)
            .copy_from_slice(&Matrix44::from_matrix3(read_m3(a)).m),
        5 => slice::from_raw_parts_mut(out, 9).copy_from_slice(&read_m44(a).as_matrix3().m),
        _ => {}
    }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_effect_map_bounds(
    local9: *const f32,
    child_bounds: SkiaRsSksgRect,
) -> SkiaRsSksgRect {
    from_rect(transform_effect_map_bounds(read_m3(local9), to_rect(child_bounds)))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksg_transform_effect_map_hit_point(
    m44: *const f32,
    p: SkiaRsSksgPoint,
) -> SkiaRsSksgPoint {
    from_pt(transform_effect_map_hit_point(read_m44(m44), to_pt(p)))
}
