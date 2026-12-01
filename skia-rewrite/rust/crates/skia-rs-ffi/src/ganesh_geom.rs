//! C++/Rust FFI exports for Phase 4A Module P4.4 (`skia-rs-ganesh-geom`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to
//! `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_geom`.

use core::ffi::c_char;
use core::ptr;
use core::slice;
use std::ffi::CString;
use std::sync::OnceLock;

use skia_rs_color::color::Color4f;
use skia_rs_ganesh_geom::aa_convex_tessellator::{AAConvexTessellator, AAConvexTessellatorOutput};
use skia_rs_ganesh_geom::path_utils;
use skia_rs_ganesh_geom::quad::{
    self, AAType, DrawQuad, Quad, TessellationHelper,
};
use skia_rs_ganesh_geom::shape::{
    self, FillInversion, PaintCap, PaintJoin, ShapeData, ShapeType, SimplifyStrokeResult,
    StrokeStyle,
};
use skia_rs_ganesh_geom::tessellate::{
    self, PathDrawItem, PathStrokeItem, PreparedPatches, StrokeShaderUniformData,
};
use skia_rs_ganesh_geom::triangulator::{
    self, Comparator, EdgeType, Line, SweepDirection, TriangulateConfig, TriangulateOutput,
};
use skia_rs_geometry::{Matrix, Point, Rect};
use skia_rs_path::FillType;

#[inline]
unsafe fn matrix_from_ptr(m9: *const f32) -> Matrix {
    let mut m = Matrix::identity();
    if !m9.is_null() {
        let vals = slice::from_raw_parts(m9, 9);
        let arr = [
            vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7], vals[8],
        ];
        m.set9(&arr);
    }
    m
}

#[inline]
fn stroke_style_from_i32(v: i32) -> StrokeStyle {
    match v {
        0 => StrokeStyle::Hairline,
        1 => StrokeStyle::Fill,
        2 => StrokeStyle::Stroke,
        _ => StrokeStyle::StrokeAndFill,
    }
}

#[inline]
fn paint_cap_from_i32(v: i32) -> PaintCap {
    match v {
        1 => PaintCap::Round,
        2 => PaintCap::Square,
        _ => PaintCap::Butt,
    }
}

#[inline]
fn paint_join_from_i32(v: i32) -> PaintJoin {
    match v {
        1 => PaintJoin::Round,
        2 => PaintJoin::Bevel,
        _ => PaintJoin::Miter,
    }
}

#[inline]
fn cstring_from_str(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new("").unwrap())
}

// ============================================================================
// 1. GrPathUtils (`src/gpu/ganesh/geometry/GrPathUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_scale_tolerance_to_src(
    dev_tol: f32,
    view_m9: *const f32,
    path_bounds: *const Rect,
) -> f32 {
    if path_bounds.is_null() {
        return dev_tol;
    }
    let m = matrix_from_ptr(view_m9);
    path_utils::scale_tolerance_to_src(dev_tol, &m, &*path_bounds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quadratic_point_count(
    points: *const Point,
    tol: f32,
) -> u32 {
    if points.is_null() {
        return 1;
    }
    let pts = slice::from_raw_parts(points, 3);
    path_utils::quadratic_point_count(&[pts[0], pts[1], pts[2]], tol)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_generate_quadratic_points(
    p0: Point,
    p1: Point,
    p2: Point,
    tol_sqd: f32,
    out_points: *mut Point,
    points_left: u32,
) -> u32 {
    if out_points.is_null() || points_left == 0 {
        return 0;
    }
    let mut buf = Vec::with_capacity(points_left as usize);
    let n = path_utils::generate_quadratic_points(p0, p1, p2, tol_sqd, &mut buf, points_left);
    let copy_n = (n as usize).min(points_left as usize).min(buf.len());
    ptr::copy_nonoverlapping(buf.as_ptr(), out_points, copy_n);
    copy_n as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cubic_point_count(
    points: *const Point,
    tol: f32,
) -> u32 {
    if points.is_null() {
        return 1;
    }
    let pts = slice::from_raw_parts(points, 4);
    path_utils::cubic_point_count(&[pts[0], pts[1], pts[2], pts[3]], tol)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_generate_cubic_points(
    p0: Point,
    p1: Point,
    p2: Point,
    p3: Point,
    tol_sqd: f32,
    out_points: *mut Point,
    points_left: u32,
) -> u32 {
    if out_points.is_null() || points_left == 0 {
        return 0;
    }
    let mut buf = Vec::with_capacity(points_left as usize);
    let n = path_utils::generate_cubic_points(p0, p1, p2, p3, tol_sqd, &mut buf, points_left);
    let copy_n = (n as usize).min(points_left as usize).min(buf.len());
    ptr::copy_nonoverlapping(buf.as_ptr(), out_points, copy_n);
    copy_n as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_uv_matrix_set(
    q_pts: *const Point,
    out_m6: *mut f32,
) {
    if q_pts.is_null() || out_m6.is_null() {
        return;
    }
    let pts = slice::from_raw_parts(q_pts, 3);
    let m6 = path_utils::quad_uv_matrix_set(&[pts[0], pts[1], pts[2]]);
    ptr::copy_nonoverlapping(m6.as_ptr(), out_m6, 6);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_get_conic_klm(
    p: *const Point,
    weight: f32,
    out_klm9: *mut f32,
) {
    if p.is_null() || out_klm9.is_null() {
        return;
    }
    let pts = slice::from_raw_parts(p, 3);
    let klm = path_utils::get_conic_klm(&[pts[0], pts[1], pts[2]], weight);
    ptr::copy_nonoverlapping(klm.as_ptr(), out_klm9, 9);
}

pub struct FfiPointVec {
    pts: Vec<Point>,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_convert_cubic_to_quads(
    p: *const Point,
    tol_scale: f32,
) -> *mut FfiPointVec {
    let mut quads = Vec::new();
    if !p.is_null() {
        let pts = slice::from_raw_parts(p, 4);
        path_utils::convert_cubic_to_quads(&[pts[0], pts[1], pts[2], pts[3]], tol_scale, &mut quads);
    }
    Box::into_raw(Box::new(FfiPointVec { pts: quads }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_convert_cubic_to_quads_constrain_to_tangents(
    p: *const Point,
    tol_scale: f32,
    dir: i32,
) -> *mut FfiPointVec {
    let mut quads = Vec::new();
    if !p.is_null() {
        let pts = slice::from_raw_parts(p, 4);
        let d = match dir {
            0 => path_utils::PathFirstDirection::CW,
            1 => path_utils::PathFirstDirection::CCW,
            _ => path_utils::PathFirstDirection::Unknown,
        };
        path_utils::convert_cubic_to_quads_constrain_to_tangents(
            &[pts[0], pts[1], pts[2], pts[3]],
            tol_scale,
            d,
            &mut quads,
        );
    }
    Box::into_raw(Box::new(FfiPointVec { pts: quads }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_point_vec_data(
    v: *const FfiPointVec,
    out_len: *mut usize,
) -> *const Point {
    if v.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let vec = &(*v).pts;
    if !out_len.is_null() {
        *out_len = vec.len();
    }
    if vec.is_empty() {
        ptr::null()
    } else {
        vec.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_point_vec_free(v: *mut FfiPointVec) {
    if !v.is_null() {
        drop(Box::from_raw(v));
    }
}

// ============================================================================
// 2. GrQuad & GrQuadUtils (`GrQuad.cpp`, `GrQuadUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_make_from_rect(
    rect: *const Rect,
    m9: *const f32,
    out_quad: *mut Quad,
) {
    if rect.is_null() || out_quad.is_null() {
        return;
    }
    let m = matrix_from_ptr(m9);
    *out_quad = Quad::make_from_rect(&*rect, &m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_make_from_sk_quad(
    pts: *const Point,
    m9: *const f32,
    out_quad: *mut Quad,
) {
    if pts.is_null() || out_quad.is_null() {
        return;
    }
    let p = slice::from_raw_parts(pts, 4);
    let m = matrix_from_ptr(m9);
    *out_quad = Quad::make_from_sk_quad(&[p[0], p[1], p[2], p[3]], &m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_aa_has_effect_on_rect(
    q: *const Quad,
    edge_flags: u32,
) -> bool {
    if q.is_null() {
        return false;
    }
    (*q).aa_has_effect_on_rect(edge_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_as_rect(
    q: *const Quad,
    out_rect: *mut Rect,
) -> bool {
    if q.is_null() || out_rect.is_null() {
        return false;
    }
    match (*q).as_rect() {
        Some(r) => {
            *out_rect = r;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_projected_bounds(
    q: *const Quad,
    out_rect: *mut Rect,
) {
    if q.is_null() || out_rect.is_null() {
        return;
    }
    *out_rect = (*q).projected_bounds();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_resolve_aa_type(
    requested_aa_type: u32,
    requested_edge_flags: u32,
    quad: *const Quad,
    out_aa_type: *mut u32,
    out_edge_flags: *mut u32,
) {
    if quad.is_null() || out_aa_type.is_null() || out_edge_flags.is_null() {
        return;
    }
    let (aa, flags) = quad::resolve_aa_type(
        AAType::from_u32(requested_aa_type),
        requested_edge_flags,
        &*quad,
    );
    *out_aa_type = aa as u32;
    *out_edge_flags = flags;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_clip_to_w0(
    quad_inout: *mut DrawQuad,
    extra_vertices: *mut DrawQuad,
) -> i32 {
    if quad_inout.is_null() || extra_vertices.is_null() {
        return 0;
    }
    quad::clip_to_w0(&mut *quad_inout, &mut *extra_vertices)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_crop_to_rect(
    crop_rect: *const Rect,
    crop_aa: bool,
    quad_inout: *mut DrawQuad,
    compute_local: bool,
) -> bool {
    if crop_rect.is_null() || quad_inout.is_null() {
        return false;
    }
    quad::crop_to_rect(
        &*crop_rect,
        crop_aa,
        &mut *quad_inout,
        compute_local,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_will_use_hairline(
    q: *const Quad,
    aa_type: u32,
    edge_flags: u32,
) -> bool {
    if q.is_null() {
        return false;
    }
    quad::will_use_hairline(&*q, AAType::from_u32(aa_type), edge_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_reset(
    helper: *mut TessellationHelper,
    device_quad: *const Quad,
    local_quad: *const Quad,
) {
    if helper.is_null() || device_quad.is_null() {
        return;
    }
    let local = if local_quad.is_null() {
        None
    } else {
        Some(&*local_quad)
    };
    (*helper).reset(&*device_quad, local);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_inset(
    helper: *mut TessellationHelper,
    edge_distances: *const f32,
    device_inset: *mut Quad,
    local_inset: *mut Quad,
    out_coverage4: *mut f32,
) {
    if helper.is_null() || edge_distances.is_null() || device_inset.is_null() {
        return;
    }
    let d = slice::from_raw_parts(edge_distances, 4);
    let local = if local_inset.is_null() {
        None
    } else {
        Some(&mut *local_inset)
    };
    let cov = (*helper).inset([d[0], d[1], d[2], d[3]], &mut *device_inset, local);
    if !out_coverage4.is_null() {
        ptr::copy_nonoverlapping(cov.as_ptr(), out_coverage4, 4);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_outset(
    helper: *mut TessellationHelper,
    edge_distances: *const f32,
    device_outset: *mut Quad,
    local_outset: *mut Quad,
) {
    if helper.is_null() || edge_distances.is_null() || device_outset.is_null() {
        return;
    }
    let d = slice::from_raw_parts(edge_distances, 4);
    let local = if local_outset.is_null() {
        None
    } else {
        Some(&mut *local_outset)
    };
    (*helper).outset([d[0], d[1], d[2], d[3]], &mut *device_outset, local);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_get_edge_equations(
    helper: *mut TessellationHelper,
    out_a4: *mut f32,
    out_b4: *mut f32,
    out_c4: *mut f32,
) {
    if helper.is_null() {
        return;
    }
    let (a, b, c) = (*helper).get_edge_equations();
    if !out_a4.is_null() {
        ptr::copy_nonoverlapping(a.as_ptr(), out_a4, 4);
    }
    if !out_b4.is_null() {
        ptr::copy_nonoverlapping(b.as_ptr(), out_b4, 4);
    }
    if !out_c4.is_null() {
        ptr::copy_nonoverlapping(c.as_ptr(), out_c4, 4);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_get_edge_lengths(
    helper: *const TessellationHelper,
    out_len4: *mut f32,
) {
    if helper.is_null() || out_len4.is_null() {
        return;
    }
    let lens = (*helper).get_edge_lengths();
    ptr::copy_nonoverlapping(lens.as_ptr(), out_len4, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_is_subpixel(
    helper: *mut TessellationHelper,
) -> bool {
    if helper.is_null() {
        return false;
    }
    (*helper).is_subpixel()
}

// ============================================================================
// 3. GrShape & GrStyledShape (`GrShape.cpp`, `GrStyledShape.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_state_key(
    shape_type: u8,
    path_fill_type: u32,
    inverted: bool,
    start: u8,
    cw: bool,
) -> u32 {
    shape::shape_state_key(
        ShapeType::from_u8(shape_type),
        path_fill_type,
        inverted,
        start,
        cw,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_non_path(
    data: *mut ShapeData,
    flags: u32,
) -> bool {
    if data.is_null() {
        return false;
    }
    shape::simplify_non_path(&mut *data, flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_point(
    data: *mut ShapeData,
    pt: Point,
    flags: u32,
) {
    if !data.is_null() {
        shape::simplify_point(&mut *data, pt, flags);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_line(
    data: *mut ShapeData,
    p1: Point,
    p2: Point,
    flags: u32,
) {
    if !data.is_null() {
        shape::simplify_line(&mut *data, p1, p2, flags);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_rect(
    data: *mut ShapeData,
    rect: Rect,
    cw: bool,
    start: u8,
    flags: u32,
) {
    if !data.is_null() {
        shape::simplify_rect(&mut *data, rect, cw, start, flags);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_rrect(
    data: *mut ShapeData,
    rrect: skia_rs_geometry::RRect,
    cw: bool,
    start: u8,
    flags: u32,
) {
    if !data.is_null() {
        shape::simplify_rrect(&mut *data, rrect, cw, start, flags);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_finalize_winding(
    data: *mut ShapeData,
    flags: u32,
) {
    if !data.is_null() {
        shape::finalize_simplify_winding(&mut *data, flags);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_bounds(
    data: *const ShapeData,
    out_rect: *mut Rect,
) {
    if data.is_null() || out_rect.is_null() {
        return;
    }
    *out_rect = shape::shape_bounds(&*data);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_segment_mask(data: *const ShapeData) -> u32 {
    if data.is_null() {
        return 0;
    }
    shape::shape_segment_mask(&*data)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_closed(data: *const ShapeData) -> bool {
    if data.is_null() {
        return false;
    }
    shape::shape_closed(&*data)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_conservative_contains_rect(
    data: *const ShapeData,
    rect: *const Rect,
) -> bool {
    if data.is_null() || rect.is_null() {
        return false;
    }
    shape::shape_conservative_contains_rect(&*data, &*rect)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_conservative_contains_point(
    data: *const ShapeData,
    pt: Point,
) -> bool {
    if data.is_null() {
        return false;
    }
    shape::shape_conservative_contains_point(&*data, pt)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_apply_fill_inversion(
    original_is_inverted: bool,
    inversion: i32,
) -> bool {
    shape::apply_fill_inversion(original_is_inverted, FillInversion::from_i32(inversion))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_path_key_from_data_size(
    verb_cnt: usize,
    point_cnt: usize,
    conic_weight_cnt: usize,
) -> i32 {
    shape::path_key_from_data_size(verb_cnt, point_cnt, conic_weight_cnt)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_write_path_key_from_data(
    verbs: *const u8,
    verb_cnt: usize,
    points: *const Point,
    point_cnt: usize,
    conics: *const f32,
    conic_cnt: usize,
    out_key: *mut u32,
    out_cap: usize,
) -> usize {
    if out_key.is_null() {
        return 0;
    }
    let v = if verbs.is_null() || verb_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_cnt)
    };
    let p = if points.is_null() || point_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(points, point_cnt)
    };
    let c = if conics.is_null() || conic_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(conics, conic_cnt)
    };
    let out = slice::from_raw_parts_mut(out_key, out_cap);
    shape::write_path_key_from_data(v, p, c, out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_unstyled_key_size(
    shape_type: u8,
    gen_id: u64,
    path_verb_cnt: usize,
    path_point_cnt: usize,
    path_conic_cnt: usize,
) -> u16 {
    shape::unstyled_key_size(
        ShapeType::from_u8(shape_type),
        gen_id,
        path_verb_cnt,
        path_point_cnt,
        path_conic_cnt,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_write_non_path_unstyled_key(
    data: *const ShapeData,
    out_key: *mut u32,
    out_cap: usize,
) -> usize {
    if data.is_null() || out_key.is_null() {
        return 0;
    }
    let out = slice::from_raw_parts_mut(out_key, out_cap);
    shape::write_non_path_unstyled_key(&*data, out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_check_nested_rects_margins(
    outer: *const Rect,
    inner: *const Rect,
) -> bool {
    if outer.is_null() || inner.is_null() {
        return false;
    }
    shape::check_nested_rects_margins(&*outer, &*inner)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_simplify_flags(
    is_simple_fill: bool,
    has_path_effect: bool,
    is_arc: bool,
    cap: i32,
) -> u32 {
    shape::styled_simplify_flags(
        is_simple_fill,
        has_path_effect,
        is_arc,
        paint_cap_from_i32(cap),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_simplify_stroke(
    data: *mut ShapeData,
    has_path_effect: bool,
    has_non_dash_path_effect: bool,
    is_dashed: bool,
    dash_intervals: *const f32,
    dash_interval_cnt: usize,
    is_simple_fill: bool,
    stroke_style: i32,
    stroke_width: f32,
    cap: i32,
    join: i32,
    miter: f32,
    closed: bool,
) -> SimplifyStrokeResult {
    if data.is_null() {
        return SimplifyStrokeResult::default();
    }
    let dashes = if dash_intervals.is_null() || dash_interval_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(dash_intervals, dash_interval_cnt)
    };
    shape::simplify_stroke(
        &mut *data,
        has_path_effect,
        has_non_dash_path_effect,
        is_dashed,
        dashes,
        is_simple_fill,
        stroke_style_from_i32(stroke_style),
        stroke_width,
        paint_cap_from_i32(cap),
        paint_join_from_i32(join),
        miter,
        closed,
    )
}

// ============================================================================
// 4. GrAAConvexTessellator (`src/gpu/ganesh/geometry/GrAAConvexTessellator.cpp`)
// ============================================================================

pub struct FfiAAConvexResult {
    ok: bool,
    out: AAConvexTessellatorOutput,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_tessellate(
    style: i32,
    stroke_width: f32,
    join: i32,
    miter_limit: f32,
    m9: *const f32,
    bounds: *const Rect,
    verbs: *const u8,
    verb_cnt: usize,
    pts: *const Point,
    pt_cnt: usize,
    weights: *const f32,
    weight_cnt: usize,
) -> *mut FfiAAConvexResult {
    let m = matrix_from_ptr(m9);
    let b = if bounds.is_null() {
        Rect::EMPTY
    } else {
        *bounds
    };
    let v = if verbs.is_null() || verb_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_cnt)
    };
    let p = if pts.is_null() || pt_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(pts, pt_cnt)
    };
    let w = if weights.is_null() || weight_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(weights, weight_cnt)
    };

    let mut tess = AAConvexTessellator::new(
        stroke_style_from_i32(style),
        stroke_width,
        paint_join_from_i32(join),
        miter_limit,
    );
    let ok = tess.tessellate(&m, &b, v, p, w);
    let out = tess.into_output();
    Box::into_raw(Box::new(FfiAAConvexResult { ok, out }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_ok(r: *const FfiAAConvexResult) -> bool {
    !r.is_null() && (*r).ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_side(r: *const FfiAAConvexResult) -> i32 {
    if r.is_null() { 0 } else { (*r).out.side }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_pts(
    r: *const FfiAAConvexResult,
    out_len: *mut usize,
) -> *const Point {
    if r.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let slice = &(*r).out.pts;
    if !out_len.is_null() {
        *out_len = slice.len();
    }
    if slice.is_empty() {
        ptr::null()
    } else {
        slice.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_coverages(
    r: *const FfiAAConvexResult,
    out_len: *mut usize,
) -> *const f32 {
    if r.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let slice = &(*r).out.coverages;
    if !out_len.is_null() {
        *out_len = slice.len();
    }
    if slice.is_empty() {
        ptr::null()
    } else {
        slice.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_indices(
    r: *const FfiAAConvexResult,
    out_len: *mut usize,
) -> *const i32 {
    if r.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let slice = &(*r).out.indices;
    if !out_len.is_null() {
        *out_len = slice.len();
    }
    if slice.is_empty() {
        ptr::null()
    } else {
        slice.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_free(r: *mut FfiAAConvexResult) {
    if !r.is_null() {
        drop(Box::from_raw(r));
    }
}

// ============================================================================
// 5. GrTriangulator & GrAATriangulator (`GrTriangulator.cpp`, `GrAATriangulator.cpp`)
// ============================================================================

pub struct FfiTriangulateResult {
    out: TriangulateOutput,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiTriangulateConfig {
    pub fill_type: u8,
    pub round_vertices_to_quarter_pixel: bool,
    pub emit_coverage: bool,
    pub preserve_collinear_vertices: bool,
    pub collect_breadcrumb_triangles: bool,
    pub is_aa: bool,
    pub path_bounds: Rect,
    pub tolerance: f32,
    pub clip_bounds: Rect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_triangulate_path(
    verbs: *const u8,
    verb_cnt: usize,
    points: *const Point,
    point_cnt: usize,
    conics: *const f32,
    conic_cnt: usize,
    cfg: *const FfiTriangulateConfig,
) -> *mut FfiTriangulateResult {
    if cfg.is_null() {
        return Box::into_raw(Box::new(FfiTriangulateResult {
            out: TriangulateOutput::default(),
        }));
    }
    let c = &*cfg;
    let v = if verbs.is_null() || verb_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_cnt)
    };
    let p = if points.is_null() || point_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(points, point_cnt)
    };
    let w = if conics.is_null() || conic_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(conics, conic_cnt)
    };

    let tcfg = TriangulateConfig {
        fill_type: FillType::from_u8(c.fill_type).unwrap_or(FillType::Winding),
        path_bounds: c.path_bounds,
        tolerance: c.tolerance,
        clip_bounds: c.clip_bounds,
        round_vertices_to_quarter_pixel: c.round_vertices_to_quarter_pixel,
        emit_coverage: c.emit_coverage,
        preserve_collinear_vertices: c.preserve_collinear_vertices,
        collect_breadcrumb_triangles: c.collect_breadcrumb_triangles,
        is_aa: c.is_aa,
    };

    let out = triangulator::triangulate_path(v, p, w, &tcfg);
    Box::into_raw(Box::new(FfiTriangulateResult { out }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_success(r: *const FfiTriangulateResult) -> bool {
    !r.is_null() && (*r).out.success
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_is_linear(r: *const FfiTriangulateResult) -> bool {
    !r.is_null() && (*r).out.is_linear
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_has_polys(r: *const FfiTriangulateResult) -> bool {
    !r.is_null() && (*r).out.has_polys
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_count_points(r: *const FfiTriangulateResult) -> i64 {
    if r.is_null() { 0 } else { (*r).out.count_points }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_vertex_floats(
    r: *const FfiTriangulateResult,
    out_len: *mut usize,
) -> *const f32 {
    if r.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let slice = &(*r).out.vertex_floats;
    if !out_len.is_null() {
        *out_len = slice.len();
    }
    if slice.is_empty() {
        ptr::null()
    } else {
        slice.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_stage4_breadcrumbs(
    r: *const FfiTriangulateResult,
    out_tri_cnt: *mut usize,
) -> *const Point {
    if r.is_null() {
        if !out_tri_cnt.is_null() {
            *out_tri_cnt = 0;
        }
        return ptr::null();
    }
    let tris = &(*r).out.stage4_breadcrumbs;
    if !out_tri_cnt.is_null() {
        *out_tri_cnt = tris.len();
    }
    if tris.is_empty() {
        ptr::null()
    } else {
        tris.as_ptr() as *const Point
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_stage6_breadcrumbs(
    r: *const FfiTriangulateResult,
    out_tri_cnt: *mut usize,
) -> *const Point {
    if r.is_null() {
        if !out_tri_cnt.is_null() {
            *out_tri_cnt = 0;
        }
        return ptr::null();
    }
    let tris = &(*r).out.stage6_breadcrumbs;
    if !out_tri_cnt.is_null() {
        *out_tri_cnt = tris.len();
    }
    if tris.is_empty() {
        ptr::null()
    } else {
        tris.as_ptr() as *const Point
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_free(r: *mut FfiTriangulateResult) {
    if !r.is_null() {
        drop(Box::from_raw(r));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_sweep_lt(
    horizontal: bool,
    a: Point,
    b: Point,
) -> bool {
    let comp = Comparator {
        direction: if horizontal {
            SweepDirection::Horizontal
        } else {
            SweepDirection::Vertical
        },
    };
    comp.sweep_lt(a, b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_line_intersect(
    a1: f64,
    b1: f64,
    c1: f64,
    a2: f64,
    b2: f64,
    c2: f64,
    out_pt: *mut Point,
) -> bool {
    let l1 = Line::from_coeffs(a1, b1, c1);
    let l2 = Line::from_coeffs(a2, b2, c2);
    match l1.intersect(&l2) {
        Some(p) => {
            if !out_pt.is_null() {
                *out_pt = p;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_edge_intersect(
    a1: f64,
    b1: f64,
    c1: f64,
    top1: Point,
    bot1: Point,
    type1: u8,
    top1_alpha: u8,
    bot1_alpha: u8,
    a2: f64,
    b2: f64,
    c2: f64,
    top2: Point,
    bot2: Point,
    type2: u8,
    top2_alpha: u8,
    bot2_alpha: u8,
    out_pt: *mut Point,
    out_alpha: *mut u8,
) -> bool {
    let et = |v: u8| match v {
        0 => EdgeType::Inner,
        1 => EdgeType::Outer,
        _ => EdgeType::Connector,
    };
    let l1 = Line::from_coeffs(a1, b1, c1);
    let l2 = Line::from_coeffs(a2, b2, c2);
    match triangulator::intersect_edges_raw(
        &l1,
        top1,
        bot1,
        et(type1),
        top1_alpha,
        bot1_alpha,
        &l2,
        top2,
        bot2,
        et(type2),
        top2_alpha,
        bot2_alpha,
    ) {
        Some((pt, alpha)) => {
            if !out_pt.is_null() {
                *out_pt = pt;
            }
            if !out_alpha.is_null() {
                *out_alpha = alpha;
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// 6. Ganesh Tessellate (PathTessellator, StrokeTessellator, Shaders)
// ============================================================================

#[repr(C)]
pub struct FfiPathDrawItem {
    pub path_matrix9: [f32; 9],
    pub verbs: *const u8,
    pub verb_cnt: usize,
    pub points: *const Point,
    pub point_cnt: usize,
    pub weights: *const f32,
    pub weight_cnt: usize,
    pub color: Color4f,
}

#[repr(C)]
pub struct FfiPathStrokeItem {
    pub verbs: *const u8,
    pub verb_cnt: usize,
    pub points: *const Point,
    pub point_cnt: usize,
    pub weights: *const f32,
    pub weight_cnt: usize,
    pub stroke_width: f32,
    pub miter_limit: f32,
    pub cap: i32,
    pub join: i32,
    pub is_hairline: bool,
    pub color: Color4f,
}

pub struct FfiPreparedPatches {
    patches: PreparedPatches,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_prepare_curve_patches(
    attribs: u32,
    shader_matrix9: *const f32,
    extra_triangles: *const [Point; 3],
    extra_tri_cnt: usize,
    items: *const FfiPathDrawItem,
    item_cnt: usize,
    total_combined_verb_cnt: i32,
) -> *mut FfiPreparedPatches {
    let sm = matrix_from_ptr(shader_matrix9);
    let tris = if extra_triangles.is_null() || extra_tri_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(extra_triangles, extra_tri_cnt)
    };
    let ffi_items = if items.is_null() || item_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(items, item_cnt)
    };
    let mut rust_items = Vec::with_capacity(ffi_items.len());
    for it in ffi_items {
        let mut pm = Matrix::identity();
        pm.set9(&it.path_matrix9);
        rust_items.push(PathDrawItem {
            path_matrix: pm,
            verbs: if it.verbs.is_null() || it.verb_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.verbs, it.verb_cnt)
            },
            points: if it.points.is_null() || it.point_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.points, it.point_cnt)
            },
            weights: if it.weights.is_null() || it.weight_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.weights, it.weight_cnt)
            },
            color: it.color,
        });
    }
    let patches = tessellate::prepare_curve_patches(
        attribs,
        &sm,
        tris,
        &rust_items,
        total_combined_verb_cnt,
    );
    Box::into_raw(Box::new(FfiPreparedPatches { patches }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_prepare_wedge_patches(
    attribs: u32,
    shader_matrix9: *const f32,
    items: *const FfiPathDrawItem,
    item_cnt: usize,
    total_combined_verb_cnt: i32,
) -> *mut FfiPreparedPatches {
    let sm = matrix_from_ptr(shader_matrix9);
    let ffi_items = if items.is_null() || item_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(items, item_cnt)
    };
    let mut rust_items = Vec::with_capacity(ffi_items.len());
    for it in ffi_items {
        let mut pm = Matrix::identity();
        pm.set9(&it.path_matrix9);
        rust_items.push(PathDrawItem {
            path_matrix: pm,
            verbs: if it.verbs.is_null() || it.verb_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.verbs, it.verb_cnt)
            },
            points: if it.points.is_null() || it.point_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.points, it.point_cnt)
            },
            weights: if it.weights.is_null() || it.weight_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.weights, it.weight_cnt)
            },
            color: it.color,
        });
    }
    let patches =
        tessellate::prepare_wedge_patches(attribs, &sm, &rust_items, total_combined_verb_cnt);
    Box::into_raw(Box::new(FfiPreparedPatches { patches }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_prepare_stroke_patches(
    attribs: u32,
    shader_matrix9: *const f32,
    items: *const FfiPathStrokeItem,
    item_cnt: usize,
    total_combined_verb_cnt: i32,
    vertex_id_support: bool,
) -> *mut FfiPreparedPatches {
    let sm = matrix_from_ptr(shader_matrix9);
    let ffi_items = if items.is_null() || item_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(items, item_cnt)
    };
    let mut rust_items = Vec::with_capacity(ffi_items.len());
    for it in ffi_items {
        rust_items.push(PathStrokeItem {
            verbs: if it.verbs.is_null() || it.verb_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.verbs, it.verb_cnt)
            },
            points: if it.points.is_null() || it.point_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.points, it.point_cnt)
            },
            weights: if it.weights.is_null() || it.weight_cnt == 0 {
                &[]
            } else {
                slice::from_raw_parts(it.weights, it.weight_cnt)
            },
            stroke_width: it.stroke_width,
            miter_limit: it.miter_limit,
            cap: paint_cap_from_i32(it.cap),
            join: paint_join_from_i32(it.join),
            is_hairline: it.is_hairline,
            color: it.color,
        });
    }
    let patches = tessellate::prepare_stroke_patches(
        attribs,
        &sm,
        &rust_items,
        total_combined_verb_cnt,
        vertex_id_support,
    );
    Box::into_raw(Box::new(FfiPreparedPatches { patches }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_patches_data(
    p: *const FfiPreparedPatches,
    out_byte_len: *mut usize,
) -> *const u8 {
    if p.is_null() {
        if !out_byte_len.is_null() {
            *out_byte_len = 0;
        }
        return ptr::null();
    }
    let bytes = &(*p).patches.patch_bytes;
    if !out_byte_len.is_null() {
        *out_byte_len = bytes.len();
    }
    if bytes.is_empty() {
        ptr::null()
    } else {
        bytes.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_patches_count(p: *const FfiPreparedPatches) -> usize {
    if p.is_null() { 0 } else { (*p).patches.patch_count }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_patches_stride(p: *const FfiPreparedPatches) -> usize {
    if p.is_null() { 0 } else { (*p).patches.patch_stride }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_patches_max_vertex_count(
    p: *const FfiPreparedPatches,
) -> i32 {
    if p.is_null() { 0 } else { (*p).patches.max_vertex_count }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_patches_free(p: *mut FfiPreparedPatches) {
    if !p.is_null() {
        drop(Box::from_raw(p));
    }
}

// ============================================================================
// 7. Shader SkSL strings, keys, and uniforms
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_wangs_formula_sksl() -> *const c_char {
    static S: OnceLock<CString> = OnceLock::new();
    S.get_or_init(|| cstring_from_str(tessellate::WANGS_FORMULA_SKSL))
        .as_ptr()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_eval_rational_cubic_sksl() -> *const c_char {
    static S: OnceLock<CString> = OnceLock::new();
    S.get_or_init(|| cstring_from_str(tessellate::EVAL_RATIONAL_CUBIC_FN_SKSL))
        .as_ptr()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_simple_triangle_vertex_sksl() -> *const c_char {
    static S: OnceLock<CString> = OnceLock::new();
    S.get_or_init(|| cstring_from_str(tessellate::SIMPLE_TRIANGLE_VERTEX_SKSL))
        .as_ptr()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_middle_out_shader_key(attribs: u32) -> u32 {
    tessellate::middle_out_shader_key(attribs)
}

pub struct FfiMiddleOutSkSL {
    curve_type_fns: CString,
    ldexp_fn: CString,
    body: CString,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_build_middle_out_vertex_sksl(
    attribs: u32,
    bit_manipulation_support: bool,
) -> *mut FfiMiddleOutSkSL {
    let built = tessellate::build_middle_out_vertex_sksl(attribs, bit_manipulation_support);
    Box::into_raw(Box::new(FfiMiddleOutSkSL {
        curve_type_fns: cstring_from_str(&built.curve_type_fns),
        ldexp_fn: cstring_from_str(built.ldexp_fn),
        body: cstring_from_str(&built.body),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_curve_type_fns(
    s: *const FfiMiddleOutSkSL,
) -> *const c_char {
    if s.is_null() {
        ptr::null()
    } else {
        (*s).curve_type_fns.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_ldexp_fn(
    s: *const FfiMiddleOutSkSL,
) -> *const c_char {
    if s.is_null() {
        ptr::null()
    } else {
        (*s).ldexp_fn.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_body(
    s: *const FfiMiddleOutSkSL,
) -> *const c_char {
    if s.is_null() {
        ptr::null()
    } else {
        (*s).body.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_free(s: *mut FfiMiddleOutSkSL) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_stroke_shader_key(
    patch_attribs: u32,
    join: i32,
    is_hairline: bool,
) -> u32 {
    tessellate::stroke_shader_key(patch_attribs, paint_join_from_i32(join), is_hairline)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_stroke_shader_uniforms(
    view_matrix9: *const f32,
    stroke_width: f32,
    join: i32,
    miter_limit: f32,
    is_hairline: bool,
    has_dynamic_stroke: bool,
) -> StrokeShaderUniformData {
    let vm = matrix_from_ptr(view_matrix9);
    tessellate::compute_stroke_shader_uniforms(
        &vm,
        stroke_width,
        paint_join_from_i32(join),
        miter_limit,
        is_hairline,
        has_dynamic_stroke,
    )
}

/// Helper SkSL functions for `GrStrokeTessellationShader`:
/// 0 = robust_normalize_diff
/// 1 = cosine_between_unit_vectors
/// 2 = miter_extent
/// 3 = num_radial_segments_per_radian
/// 4 = unchecked_mix
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_stroke_helper_fn_sksl(id: u32) -> *const c_char {
    static F0: OnceLock<CString> = OnceLock::new();
    static F1: OnceLock<CString> = OnceLock::new();
    static F2: OnceLock<CString> = OnceLock::new();
    static F3: OnceLock<CString> = OnceLock::new();
    static F4: OnceLock<CString> = OnceLock::new();
    match id {
        0 => F0
            .get_or_init(|| cstring_from_str(tessellate::ROBUST_NORMALIZE_DIFF_FN_SKSL))
            .as_ptr(),
        1 => F1
            .get_or_init(|| cstring_from_str(tessellate::COSINE_BETWEEN_UNIT_VECTORS_FN_SKSL))
            .as_ptr(),
        2 => F2
            .get_or_init(|| cstring_from_str(tessellate::MITER_EXTENT_FN_SKSL))
            .as_ptr(),
        3 => F3
            .get_or_init(|| cstring_from_str(tessellate::NUM_RADIAL_SEGMENTS_PER_RADIAN_FN_SKSL))
            .as_ptr(),
        4 => F4
            .get_or_init(|| cstring_from_str(tessellate::UNCHECKED_MIX_FN_SKSL))
            .as_ptr(),
        _ => ptr::null(),
    }
}

pub struct FfiOwnedCString {
    s: CString,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_build_stroke_vertex_body_sksl(
    join: i32,
    is_hairline: bool,
    has_dynamic_stroke: bool,
    vertex_id_support: bool,
) -> *mut FfiOwnedCString {
    let body = tessellate::build_stroke_vertex_body_sksl(
        paint_join_from_i32(join),
        is_hairline,
        has_dynamic_stroke,
        vertex_id_support,
    );
    Box::into_raw(Box::new(FfiOwnedCString {
        s: cstring_from_str(&body),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_owned_cstr_ptr(s: *const FfiOwnedCString) -> *const c_char {
    if s.is_null() {
        ptr::null()
    } else {
        (*s).s.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_owned_cstr_free(s: *mut FfiOwnedCString) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}
