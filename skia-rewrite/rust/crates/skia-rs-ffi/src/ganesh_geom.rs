//! C++/Rust FFI exports for Phase 4A Module P4.4 (`skia-rs-ganesh-geom`).
use core::ffi::c_char;
use core::ptr;
use core::slice;
use std::ffi::CString;
use std::sync::OnceLock;

use skia_rs_color::color::Color4f;
use skia_rs_ganesh_geom::{
    aa_convex_tessellator::{AAConvexTessellator, AAConvexTessellatorOutput}, path_utils,
    quad::{self, AAType, DrawQuad, Quad, TessellationHelper}, shape::{
        self, FillInversion, PaintCap, PaintJoin, ShapeData, ShapeType, SimplifyStrokeResult, StrokeStyle, },
    tessellate::{self, PathDrawItem, PathStrokeItem, PreparedPatches, StrokeShaderUniformData}, triangulator::{
        self, Comparator, EdgeType, Line, SweepDirection, TriangulateConfig, TriangulateOutput, }, };
use skia_rs_geometry::{Matrix, Point, RRect, Rect, SkiaRsPoint};
use skia_rs_path::FillType;

#[inline]
unsafe fn slice_or_empty<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 { &[] } else { slice::from_raw_parts(ptr, len) }
}

#[inline]
unsafe fn slice_pts<'a>(ptr: *const SkiaRsPoint, len: usize) -> &'a [Point] {
    slice_or_empty(ptr as *const Point, len)
}

#[inline]
unsafe fn ret_slice<T, U>(s: &[T], out_len: *mut usize) -> *const U {
    if !out_len.is_null() { *out_len = s.len(); }
    if s.is_empty() { ptr::null() } else { s.as_ptr() as *const U }
}

#[inline]
unsafe fn matrix_from_ptr(m9: *const f32) -> Matrix {
    let mut m = Matrix::identity();
    if !m9.is_null() {
        let v = slice::from_raw_parts(m9, 9);
        m.set9(&[v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]]);
    }
    m
}

#[inline]
fn stroke_style_from_i32(v: i32) -> StrokeStyle {
    match v { 0 => StrokeStyle::Hairline, 1 => StrokeStyle::Fill, 2 => StrokeStyle::Stroke, _ => StrokeStyle::StrokeAndFill }
}
#[inline]
fn paint_cap_from_i32(v: i32) -> PaintCap {
    match v { 1 => PaintCap::Round, 2 => PaintCap::Square, _ => PaintCap::Butt }
}
#[inline]
fn paint_join_from_i32(v: i32) -> PaintJoin {
    match v { 1 => PaintJoin::Round, 2 => PaintJoin::Bevel, _ => PaintJoin::Miter }
}
#[inline]
fn cstring_from_str(s: &str) -> CString { CString::new(s).unwrap_or_else(|_| CString::new("").unwrap()) }
// Opaque zero-copy wrappers (ABI-identical to GrQuad, DrawQuad, GrQuadUtils::TessellationHelper)
const _: () = assert!(core::mem::size_of::<Quad>() == 52
        && core::mem::size_of::<DrawQuad>() == 108
        && core::mem::size_of::<TessellationHelper>() == 336
        && core::mem::align_of::<TessellationHelper>() == 16
);
pub struct FfiQuad;
pub struct FfiDrawQuad;
pub struct FfiTessellationHelper;
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiLineSegment {
    pub p1: SkiaRsPoint, pub p2: SkiaRsPoint, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiArc {
    pub oval: Rect, pub start_angle: f32, pub sweep_angle: f32, pub is_wedge: bool, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiRRect {
    pub rect: Rect, pub radii: [SkiaRsPoint; 4], pub rtype: i32, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiShapeData {
    pub shape_type: u8, pub start: u8, pub cw: bool, pub inverted: bool, pub point: SkiaRsPoint, pub rect: Rect,
    pub rrect: FfiRRect, pub arc: FfiArc, pub line: FfiLineSegment, }
// 1. GrPathUtils
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_scale_tolerance_to_src(dev_tol: f32, view_m9: *const f32,
    path_bounds: *const Rect,) -> f32 {
    if path_bounds.is_null() { return dev_tol; }
    path_utils::scale_tolerance_to_src(dev_tol, &matrix_from_ptr(view_m9), &*path_bounds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quadratic_point_count(points: *const SkiaRsPoint, tol: f32) -> u32 {
    if points.is_null() { return 1; }
    let p = slice::from_raw_parts(points as *const Point, 3);
    path_utils::quadratic_point_count(&[p[0], p[1], p[2]], tol)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_generate_quadratic_points(p0: SkiaRsPoint, p1: SkiaRsPoint, p2: SkiaRsPoint,
    tol_sqd: f32, out_points: *mut SkiaRsPoint, points_left: u32,) -> u32 {
    if out_points.is_null() || points_left == 0 { return 0; }
    let mut buf = Vec::with_capacity(points_left as usize);
    let n = path_utils::generate_quadratic_points(p0.into(), p1.into(), p2.into(), tol_sqd, &mut buf, points_left);
    let copy_n = (n as usize).min(points_left as usize).min(buf.len());
    ptr::copy_nonoverlapping(buf.as_ptr() as *const SkiaRsPoint, out_points, copy_n);
    copy_n as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_cubic_point_count(points: *const SkiaRsPoint, tol: f32) -> u32 {
    if points.is_null() { return 1; }
    let p = slice::from_raw_parts(points as *const Point, 4);
    path_utils::cubic_point_count(&[p[0], p[1], p[2], p[3]], tol)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_generate_cubic_points(p0: SkiaRsPoint, p1: SkiaRsPoint, p2: SkiaRsPoint,
    p3: SkiaRsPoint, tol_sqd: f32, out_points: *mut SkiaRsPoint, points_left: u32,) -> u32 {
    if out_points.is_null() || points_left == 0 { return 0; }
    let mut buf = Vec::with_capacity(points_left as usize);
    let n = path_utils::generate_cubic_points(p0.into(), p1.into(), p2.into(), p3.into(), tol_sqd, &mut buf, points_left);
    let copy_n = (n as usize).min(points_left as usize).min(buf.len());
    ptr::copy_nonoverlapping(buf.as_ptr() as *const SkiaRsPoint, out_points, copy_n);
    copy_n as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_uv_matrix_set(q_pts: *const SkiaRsPoint, out_m6: *mut f32) {
    if q_pts.is_null() || out_m6.is_null() { return; }
    let p = slice::from_raw_parts(q_pts as *const Point, 3);
    let m = path_utils::quad_uv_matrix_set(&[p[0], p[1], p[2]]);
    ptr::copy_nonoverlapping(m.as_ptr(), out_m6, 6);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_get_conic_klm(p: *const SkiaRsPoint, weight: f32, out_klm9: *mut f32) {
    if p.is_null() || out_klm9.is_null() { return; }
    let pts = slice::from_raw_parts(p as *const Point, 3);
    let klm = path_utils::get_conic_klm(&[pts[0], pts[1], pts[2]], weight);
    ptr::copy_nonoverlapping(klm.as_ptr(), out_klm9, 9);
}

pub struct FfiPointVec {
    pts: Vec<Point>, }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_convert_cubic_to_quads(p: *const SkiaRsPoint, tol_scale: f32,
) -> *mut FfiPointVec {
    let mut pts = Vec::new();
    if !p.is_null() {
        let s = slice::from_raw_parts(p as *const Point, 4);
        path_utils::convert_cubic_to_quads(&[s[0], s[1], s[2], s[3]], tol_scale, &mut pts);
    }
    Box::into_raw(Box::new(FfiPointVec { pts }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_convert_cubic_to_quads_constrain_to_tangents(p: *const SkiaRsPoint,
    tol_scale: f32, dir: i32,) -> *mut FfiPointVec {
    let mut pts = Vec::new();
    if !p.is_null() {
        let s = slice::from_raw_parts(p as *const Point, 4);
        let d = match dir {
            0 => path_utils::PathFirstDirection::CW, 1 => path_utils::PathFirstDirection::CCW,
            _ => path_utils::PathFirstDirection::Unknown, };
        path_utils::convert_cubic_to_quads_constrain_to_tangents(&[s[0], s[1], s[2], s[3]], tol_scale, d, &mut pts);
    }
    Box::into_raw(Box::new(FfiPointVec { pts }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_point_vec_data(v: *const FfiPointVec, out_len: *mut usize,
) -> *const SkiaRsPoint {
    if v.is_null() {
        if !out_len.is_null() { *out_len = 0; }
        return ptr::null();
    }
    ret_slice(&(*v).pts, out_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_point_vec_free(v: *mut FfiPointVec) {
    if !v.is_null() { drop(Box::from_raw(v)); }
}

// 2. GrQuad & GrQuadUtils (zero-copy direct layout on GrQuad / DrawQuad / TessellationHelper)
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_make_from_rect(rect: *const Rect, m9: *const f32,
    out_quad: *mut FfiQuad,) {
    if !rect.is_null() && !out_quad.is_null() {
        *(out_quad as *mut Quad) = Quad::make_from_rect(&*rect, &matrix_from_ptr(m9));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_make_from_sk_quad(pts: *const SkiaRsPoint, m9: *const f32,
    out_quad: *mut FfiQuad,) {
    if !pts.is_null() && !out_quad.is_null() {
        let p = slice::from_raw_parts(pts as *const Point, 4);
        *(out_quad as *mut Quad) = Quad::make_from_sk_quad(&[p[0], p[1], p[2], p[3]], &matrix_from_ptr(m9));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_aa_has_effect_on_rect(q: *const FfiQuad, edge_flags: u32) -> bool {
    !q.is_null() && (*(q as *const Quad)).aa_has_effect_on_rect(edge_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_as_rect(q: *const FfiQuad, out_rect: *mut Rect) -> bool {
    if q.is_null() || out_rect.is_null() { return false; }
    match (*(q as *const Quad)).as_rect() {
        Some(r) => { *out_rect = r; true }
        None => false, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_projected_bounds(q: *const FfiQuad) -> Rect {
    if q.is_null() { Rect::EMPTY } else { (*(q as *const Quad)).projected_bounds() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_resolve_aa_type(requested_aa_type: u32, requested_edge_flags: u32,
    quad: *const FfiQuad, out_aa_type: *mut u32, out_edge_flags: *mut u32,) {
    if quad.is_null() || out_aa_type.is_null() || out_edge_flags.is_null() { return; }
    let (aa, flags) = quad::resolve_aa_type(AAType::from_u32(requested_aa_type), requested_edge_flags, &*(quad as *const Quad));
    *out_aa_type = aa as u32;
    *out_edge_flags = flags;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_clip_to_w0(quad_inout: *mut FfiDrawQuad,
    extra_vertices: *mut FfiDrawQuad,) -> i32 {
    if quad_inout.is_null() || extra_vertices.is_null() { return 0; }
    quad::clip_to_w0(&mut *(quad_inout as *mut DrawQuad), &mut *(extra_vertices as *mut DrawQuad))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_crop_to_rect(crop_rect: *const Rect, crop_aa: bool,
    quad_inout: *mut FfiDrawQuad, compute_local: bool,) -> bool {
    !crop_rect.is_null()
        && !quad_inout.is_null()
        && quad::crop_to_rect(&*crop_rect, crop_aa, &mut *(quad_inout as *mut DrawQuad), compute_local)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_quad_will_use_hairline(q: *const FfiQuad, aa_type: u32, edge_flags: u32,
) -> bool { !q.is_null() && quad::will_use_hairline(&*(q as *const Quad), AAType::from_u32(aa_type), edge_flags) }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_reset(helper: *mut FfiTessellationHelper,
    device_quad: *const FfiQuad, local_quad: *const FfiQuad,) {
    if helper.is_null() || device_quad.is_null() { return; }
    let local = if local_quad.is_null() { None } else { Some(&*(local_quad as *const Quad)) };
    (*(helper as *mut TessellationHelper)).reset(&*(device_quad as *const Quad), local);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_inset(helper: *mut FfiTessellationHelper,
    edge_distances: *const f32, device_inset: *mut FfiQuad, local_inset: *mut FfiQuad, out_coverage4: *mut f32,) {
    if helper.is_null() || edge_distances.is_null() || device_inset.is_null() { return; }
    let d = slice::from_raw_parts(edge_distances, 4);
    let local = if local_inset.is_null() { None } else { Some(&mut *(local_inset as *mut Quad)) };
    let cov = (*(helper as *mut TessellationHelper)).inset([d[0], d[1], d[2], d[3]], &mut *(device_inset as *mut Quad), local);
    if !out_coverage4.is_null() { ptr::copy_nonoverlapping(cov.as_ptr(), out_coverage4, 4); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_outset(helper: *mut FfiTessellationHelper,
    edge_distances: *const f32, device_outset: *mut FfiQuad, local_outset: *mut FfiQuad,) {
    if helper.is_null() || edge_distances.is_null() || device_outset.is_null() { return; }
    let d = slice::from_raw_parts(edge_distances, 4);
    let local = if local_outset.is_null() { None } else { Some(&mut *(local_outset as *mut Quad)) };
    (*(helper as *mut TessellationHelper)).outset([d[0], d[1], d[2], d[3]], &mut *(device_outset as *mut Quad), local);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_get_edge_equations(helper: *mut FfiTessellationHelper,
    out_a4: *mut f32, out_b4: *mut f32, out_c4: *mut f32,) {
    if helper.is_null() { return; }
    let (a, b, c) = (*(helper as *mut TessellationHelper)).get_edge_equations();
    if !out_a4.is_null() { ptr::copy_nonoverlapping(a.as_ptr(), out_a4, 4); }
    if !out_b4.is_null() { ptr::copy_nonoverlapping(b.as_ptr(), out_b4, 4); }
    if !out_c4.is_null() { ptr::copy_nonoverlapping(c.as_ptr(), out_c4, 4); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_get_edge_lengths(helper: *const FfiTessellationHelper,
    out_len4: *mut f32,) {
    if helper.is_null() || out_len4.is_null() { return; }
    let lens = (*(helper as *const TessellationHelper)).get_edge_lengths();
    ptr::copy_nonoverlapping(lens.as_ptr(), out_len4, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tess_helper_is_subpixel(helper: *mut FfiTessellationHelper) -> bool {
    !helper.is_null() && (*(helper as *mut TessellationHelper)).is_subpixel()
}

// 3. GrShape & GrStyledShape
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_state_key(shape_type: u8, path_fill_type: u32, inverted: bool,
    start: u8, cw: bool,) -> u32 {
    shape::shape_state_key(ShapeType::from_u8(shape_type), path_fill_type, inverted, start, cw)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_non_path(data: *mut FfiShapeData, flags: u32) -> bool {
    !data.is_null() && shape::simplify_non_path(&mut *(data as *mut ShapeData), flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_point(data: *mut FfiShapeData, pt: SkiaRsPoint, flags: u32) {
    if !data.is_null() { shape::simplify_point(&mut *(data as *mut ShapeData), pt.into(), flags); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_line(data: *mut FfiShapeData, p1: SkiaRsPoint,
    p2: SkiaRsPoint, flags: u32,) {
    if !data.is_null() { shape::simplify_line(&mut *(data as *mut ShapeData), p1.into(), p2.into(), flags); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_rect(data: *mut FfiShapeData, rect: Rect, cw: bool,
    start: u8, flags: u32,) {
    if !data.is_null() { shape::simplify_rect(&mut *(data as *mut ShapeData), rect, cw, start, flags); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_simplify_rrect(data: *mut FfiShapeData, rrect: FfiRRect, cw: bool,
    start: u8, flags: u32,) {
    if !data.is_null() {
        let rr = RRect {
            rect: rrect.rect,
            radii: [rrect.radii[0].into(), rrect.radii[1].into(), rrect.radii[2].into(), rrect.radii[3].into()],
            rtype: rrect.rtype, };
        shape::simplify_rrect(&mut *(data as *mut ShapeData), rr, cw, start, flags);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_finalize_winding(data: *mut FfiShapeData, flags: u32) {
    if !data.is_null() { shape::finalize_simplify_winding(&mut *(data as *mut ShapeData), flags); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_bounds(data: *const FfiShapeData) -> Rect {
    if data.is_null() { Rect::EMPTY } else { shape::shape_bounds(&*(data as *const ShapeData)) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_segment_mask(data: *const FfiShapeData) -> u32 {
    if data.is_null() { 0 } else { shape::shape_segment_mask(&*(data as *const ShapeData)) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_closed(data: *const FfiShapeData) -> bool {
    !data.is_null() && shape::shape_closed(&*(data as *const ShapeData))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_conservative_contains_rect(data: *const FfiShapeData,
    rect: *const Rect,) -> bool {
    !data.is_null() && !rect.is_null() && shape::shape_conservative_contains_rect(&*(data as *const ShapeData), &*rect)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_shape_conservative_contains_point(data: *const FfiShapeData,
    pt: SkiaRsPoint,) -> bool {
    !data.is_null() && shape::shape_conservative_contains_point(&*(data as *const ShapeData), pt.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_apply_fill_inversion(original_is_inverted: bool, inversion: i32) -> bool {
    shape::apply_fill_inversion(original_is_inverted, FillInversion::from_i32(inversion))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_path_key_from_data_size(verb_cnt: usize, point_cnt: usize,
    conic_weight_cnt: usize,) -> i32 { shape::path_key_from_data_size(verb_cnt, point_cnt, conic_weight_cnt) }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_write_path_key_from_data(verbs: *const u8, verb_cnt: usize,
    points: *const SkiaRsPoint, point_cnt: usize, conics: *const f32, conic_cnt: usize, out_key: *mut u32,
    out_cap: usize,) -> usize {
    if out_key.is_null() || out_cap == 0 { return 0; }
    shape::write_path_key_from_data(slice_or_empty(verbs, verb_cnt), slice_pts(points, point_cnt),
        slice_or_empty(conics, conic_cnt), slice::from_raw_parts_mut(out_key, out_cap),)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_unstyled_key_size(shape_type: u8, gen_id: u64, path_verb_cnt: usize,
    path_point_cnt: usize, path_conic_cnt: usize,) -> u16 {
    shape::unstyled_key_size(ShapeType::from_u8(shape_type), gen_id, path_verb_cnt, path_point_cnt, path_conic_cnt)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_write_non_path_unstyled_key(data: *const FfiShapeData,
    out_key: *mut u32, out_cap: usize,) -> usize {
    if data.is_null() || out_key.is_null() || out_cap == 0 { return 0; }
    shape::write_non_path_unstyled_key(&*(data as *const ShapeData), slice::from_raw_parts_mut(out_key, out_cap))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_check_nested_rects_margins(outer: *const Rect, inner: *const Rect,
) -> bool { !outer.is_null() && !inner.is_null() && shape::check_nested_rects_margins(&*outer, &*inner) }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_simplify_flags(is_simple_fill: bool, has_path_effect: bool,
    is_arc: bool, cap: i32,) -> u32 {
    shape::styled_simplify_flags(is_simple_fill, has_path_effect, is_arc, paint_cap_from_i32(cap))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_styled_simplify_stroke(data: *mut FfiShapeData, has_path_effect: bool,
    has_non_dash_path_effect: bool, is_dashed: bool, dash_intervals: *const f32, dash_interval_cnt: usize,
    is_simple_fill: bool, stroke_style: i32, stroke_width: f32, cap: i32, join: i32, miter: f32, closed: bool,
) -> SimplifyStrokeResult {
    if data.is_null() { return SimplifyStrokeResult::default(); }
    shape::simplify_stroke(&mut *(data as *mut ShapeData), has_path_effect, has_non_dash_path_effect, is_dashed,
        slice_or_empty(dash_intervals, dash_interval_cnt), is_simple_fill, stroke_style_from_i32(stroke_style),
        stroke_width, paint_cap_from_i32(cap), paint_join_from_i32(join), miter, closed,)
}

// 4. GrAAConvexTessellator & GrTriangulator
pub struct FfiAAConvexResult {
    ok: bool, out: AAConvexTessellatorOutput, }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_tessellate(style: i32, stroke_width: f32, join: i32,
    miter_limit: f32, m9: *const f32, bounds: *const Rect, verbs: *const u8, verb_cnt: usize,
    pts: *const SkiaRsPoint, pt_cnt: usize, weights: *const f32, weight_cnt: usize,) -> *mut FfiAAConvexResult {
    let mut tess = AAConvexTessellator::new(stroke_style_from_i32(style), stroke_width, paint_join_from_i32(join),
        miter_limit,);
    let b = if bounds.is_null() { Rect::EMPTY } else { *bounds };
    let ok = tess.tessellate(&matrix_from_ptr(m9), &b, slice_or_empty(verbs, verb_cnt), slice_pts(pts, pt_cnt),
        slice_or_empty(weights, weight_cnt),);
    Box::into_raw(Box::new(FfiAAConvexResult { ok, out: tess.into_output() }))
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
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_pts(r: *const FfiAAConvexResult, out_len: *mut usize,
) -> *const SkiaRsPoint {
    if r.is_null() { if !out_len.is_null() { *out_len = 0; } return ptr::null(); }
    ret_slice(&(*r).out.pts, out_len)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_coverages(r: *const FfiAAConvexResult, out_len: *mut usize,
) -> *const f32 {
    if r.is_null() { if !out_len.is_null() { *out_len = 0; } return ptr::null(); }
    ret_slice(&(*r).out.coverages, out_len)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_indices(r: *const FfiAAConvexResult, out_len: *mut usize,
) -> *const i32 {
    if r.is_null() { if !out_len.is_null() { *out_len = 0; } return ptr::null(); }
    ret_slice(&(*r).out.indices, out_len)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_aa_convex_free(r: *mut FfiAAConvexResult) {
    if !r.is_null() { drop(Box::from_raw(r)); }
}

pub struct FfiTriangulateResult {
    out: TriangulateOutput, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiTriangulateConfig {
    pub fill_type: u8, pub round_vertices_to_quarter_pixel: bool, pub emit_coverage: bool,
    pub preserve_collinear_vertices: bool, pub collect_breadcrumb_triangles: bool, pub is_aa: bool,
    pub path_bounds: Rect, pub tolerance: f32, pub clip_bounds: Rect, }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_triangulate_path(verbs: *const u8, verb_cnt: usize,
    points: *const SkiaRsPoint, point_cnt: usize, conics: *const f32, conic_cnt: usize,
    cfg: *const FfiTriangulateConfig,) -> *mut FfiTriangulateResult {
    if cfg.is_null() {
        return Box::into_raw(Box::new(FfiTriangulateResult { out: TriangulateOutput::default() }));
    }
    let c = &*cfg;
    let tcfg = TriangulateConfig {
        fill_type: FillType::from_u8(c.fill_type).unwrap_or(FillType::Winding), path_bounds: c.path_bounds,
        tolerance: c.tolerance, clip_bounds: c.clip_bounds,
        round_vertices_to_quarter_pixel: c.round_vertices_to_quarter_pixel, emit_coverage: c.emit_coverage,
        preserve_collinear_vertices: c.preserve_collinear_vertices,
        collect_breadcrumb_triangles: c.collect_breadcrumb_triangles, is_aa: c.is_aa, };
    let out = triangulator::triangulate_path(slice_or_empty(verbs, verb_cnt), slice_pts(points, point_cnt),
        slice_or_empty(conics, conic_cnt), &tcfg,);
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
pub unsafe extern "C" fn skia_rs_ganesh_tri_vertex_floats(r: *const FfiTriangulateResult, out_len: *mut usize,
) -> *const f32 {
    if r.is_null() { if !out_len.is_null() { *out_len = 0; } return ptr::null(); }
    ret_slice(&(*r).out.vertex_floats, out_len)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_stage4_breadcrumbs(r: *const FfiTriangulateResult,
    out_tri_cnt: *mut usize,) -> *const SkiaRsPoint {
    if r.is_null() { if !out_tri_cnt.is_null() { *out_tri_cnt = 0; } return ptr::null(); }
    ret_slice(&(*r).out.stage4_breadcrumbs, out_tri_cnt)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_stage6_breadcrumbs(r: *const FfiTriangulateResult,
    out_tri_cnt: *mut usize,) -> *const SkiaRsPoint {
    if r.is_null() { if !out_tri_cnt.is_null() { *out_tri_cnt = 0; } return ptr::null(); }
    ret_slice(&(*r).out.stage6_breadcrumbs, out_tri_cnt)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_free(r: *mut FfiTriangulateResult) {
    if !r.is_null() { drop(Box::from_raw(r)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_sweep_lt(horizontal: bool, a: SkiaRsPoint, b: SkiaRsPoint) -> bool {
    let comp = Comparator { direction: if horizontal { SweepDirection::Horizontal } else { SweepDirection::Vertical } };
    comp.sweep_lt(a.into(), b.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_line_intersect(a1: f64, b1: f64, c1: f64, a2: f64, b2: f64, c2: f64,
    out_pt: *mut SkiaRsPoint,) -> bool {
    match Line::from_coeffs(a1, b1, c1).intersect(&Line::from_coeffs(a2, b2, c2)) {
        Some(p) => { if !out_pt.is_null() { *out_pt = p.into(); } true }
        None => false, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tri_edge_intersect(
    a1: f64, b1: f64, c1: f64, top1: SkiaRsPoint, bot1: SkiaRsPoint, type1: u8, top1_alpha: u8, bot1_alpha: u8,
    a2: f64, b2: f64, c2: f64, top2: SkiaRsPoint, bot2: SkiaRsPoint, type2: u8, top2_alpha: u8, bot2_alpha: u8,
    out_pt: *mut SkiaRsPoint, out_alpha: *mut u8,) -> bool {
    let et = |v: u8| match v { 0 => EdgeType::Inner, 1 => EdgeType::Outer, _ => EdgeType::Connector };
    match triangulator::intersect_edges_raw(
        &Line::from_coeffs(a1, b1, c1), top1.into(), bot1.into(), et(type1), top1_alpha, bot1_alpha,
        &Line::from_coeffs(a2, b2, c2), top2.into(), bot2.into(), et(type2), top2_alpha, bot2_alpha,) {
        Some((pt, alpha)) => {
            if !out_pt.is_null() { *out_pt = pt.into(); }
            if !out_alpha.is_null() { *out_alpha = alpha; }
            true
        }
        None => false, }
}

// 5. Ganesh Tessellate & Shaders
#[repr(C)]
pub struct FfiPathDrawItem {
    pub path_matrix9: [f32; 9], pub verbs: *const u8, pub verb_cnt: usize, pub points: *const SkiaRsPoint,
    pub point_cnt: usize, pub weights: *const f32, pub weight_cnt: usize, pub color: Color4f, }
#[repr(C)]
pub struct FfiPathStrokeItem {
    pub verbs: *const u8, pub verb_cnt: usize, pub points: *const SkiaRsPoint, pub point_cnt: usize,
    pub weights: *const f32, pub weight_cnt: usize, pub stroke_width: f32, pub miter_limit: f32, pub cap: i32,
    pub join: i32, pub is_hairline: bool, pub color: Color4f, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiTriangle {
    pub pts: [SkiaRsPoint; 3], }
pub struct FfiPreparedPatches {
    patches: PreparedPatches, }
unsafe fn build_draw_items<'a>(items: *const FfiPathDrawItem, cnt: usize) -> Vec<PathDrawItem<'a>> {
    slice_or_empty(items, cnt)
        .iter()
        .map(|it| {
            let mut pm = Matrix::identity();
            pm.set9(&it.path_matrix9);
            PathDrawItem {
                path_matrix: pm, verbs: slice_or_empty(it.verbs, it.verb_cnt),
                points: slice_pts(it.points, it.point_cnt), weights: slice_or_empty(it.weights, it.weight_cnt),
                color: it.color, }
        })
        .collect()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_prepare_curve_patches(attribs: u32, shader_matrix9: *const f32,
    extra_triangles: *const FfiTriangle, extra_tri_cnt: usize, items: *const FfiPathDrawItem, item_cnt: usize,
    total_combined_verb_cnt: i32,) -> *mut FfiPreparedPatches {
    let tris = slice_or_empty(extra_triangles as *const [Point; 3], extra_tri_cnt);
    let rust_items = build_draw_items(items, item_cnt);
    Box::into_raw(Box::new(FfiPreparedPatches {
        patches: tessellate::prepare_curve_patches(attribs, &matrix_from_ptr(shader_matrix9), tris, &rust_items, total_combined_verb_cnt),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_prepare_wedge_patches(attribs: u32, shader_matrix9: *const f32,
    items: *const FfiPathDrawItem, item_cnt: usize, total_combined_verb_cnt: i32,) -> *mut FfiPreparedPatches {
    let rust_items = build_draw_items(items, item_cnt);
    Box::into_raw(Box::new(FfiPreparedPatches {
        patches: tessellate::prepare_wedge_patches(attribs, &matrix_from_ptr(shader_matrix9), &rust_items, total_combined_verb_cnt),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_prepare_stroke_patches(attribs: u32, shader_matrix9: *const f32,
    items: *const FfiPathStrokeItem, item_cnt: usize, total_combined_verb_cnt: i32, vertex_id_support: bool,
) -> *mut FfiPreparedPatches {
    let rust_items: Vec<PathStrokeItem> = slice_or_empty(items, item_cnt)
        .iter()
        .map(|it| PathStrokeItem {
            verbs: slice_or_empty(it.verbs, it.verb_cnt), points: slice_pts(it.points, it.point_cnt),
            weights: slice_or_empty(it.weights, it.weight_cnt), stroke_width: it.stroke_width,
            miter_limit: it.miter_limit, cap: paint_cap_from_i32(it.cap), join: paint_join_from_i32(it.join),
            is_hairline: it.is_hairline, color: it.color, })
        .collect();
    Box::into_raw(Box::new(FfiPreparedPatches {
        patches: tessellate::prepare_stroke_patches(attribs, &matrix_from_ptr(shader_matrix9), &rust_items, total_combined_verb_cnt, vertex_id_support),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_patches_data(p: *const FfiPreparedPatches, out_byte_len: *mut usize) -> *const u8 {
    if p.is_null() { if !out_byte_len.is_null() { *out_byte_len = 0; } return ptr::null(); }
    ret_slice(&(*p).patches.patch_bytes, out_byte_len)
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
pub unsafe extern "C" fn skia_rs_ganesh_patches_max_vertex_count(p: *const FfiPreparedPatches) -> i32 {
    if p.is_null() { 0 } else { (*p).patches.max_vertex_count }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_patches_free(p: *mut FfiPreparedPatches) {
    if !p.is_null() { drop(Box::from_raw(p)); }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_wangs_formula_sksl() -> *const c_char {
    static S: OnceLock<CString> = OnceLock::new();
    S.get_or_init(|| cstring_from_str(tessellate::WANGS_FORMULA_SKSL)).as_ptr()
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_eval_rational_cubic_sksl() -> *const c_char {
    static S: OnceLock<CString> = OnceLock::new();
    S.get_or_init(|| cstring_from_str(tessellate::EVAL_RATIONAL_CUBIC_FN_SKSL)).as_ptr()
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_simple_triangle_vertex_sksl() -> *const c_char {
    static S: OnceLock<CString> = OnceLock::new();
    S.get_or_init(|| cstring_from_str(tessellate::SIMPLE_TRIANGLE_VERTEX_SKSL)).as_ptr()
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_middle_out_shader_key(attribs: u32) -> u32 {
    tessellate::middle_out_shader_key(attribs)
}

pub struct FfiMiddleOutSkSL {
    curve_type_fns: CString, ldexp_fn: CString, body: CString, }
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_build_middle_out_vertex_sksl(attribs: u32, bit_manipulation_support: bool,
) -> *mut FfiMiddleOutSkSL {
    let b = tessellate::build_middle_out_vertex_sksl(attribs, bit_manipulation_support);
    Box::into_raw(Box::new(FfiMiddleOutSkSL {
        curve_type_fns: cstring_from_str(&b.curve_type_fns), ldexp_fn: cstring_from_str(b.ldexp_fn),
        body: cstring_from_str(&b.body), }))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_curve_type_fns(s: *const FfiMiddleOutSkSL) -> *const c_char {
    if s.is_null() { ptr::null() } else { (*s).curve_type_fns.as_ptr() }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_ldexp_fn(s: *const FfiMiddleOutSkSL) -> *const c_char {
    if s.is_null() { ptr::null() } else { (*s).ldexp_fn.as_ptr() }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_body(s: *const FfiMiddleOutSkSL) -> *const c_char {
    if s.is_null() { ptr::null() } else { (*s).body.as_ptr() }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_middle_out_sksl_free(s: *mut FfiMiddleOutSkSL) {
    if !s.is_null() { drop(Box::from_raw(s)); }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_stroke_shader_key(patch_attribs: u32, join: i32, is_hairline: bool) -> u32 {
    tessellate::stroke_shader_key(patch_attribs, paint_join_from_i32(join), is_hairline)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_stroke_shader_uniforms(view_matrix9: *const f32, stroke_width: f32,
    join: i32, miter_limit: f32, is_hairline: bool, has_dynamic_stroke: bool,) -> StrokeShaderUniformData {
    tessellate::compute_stroke_shader_uniforms(
        &matrix_from_ptr(view_matrix9), stroke_width, paint_join_from_i32(join),
        miter_limit, is_hairline, has_dynamic_stroke,)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_stroke_helper_fn_sksl(id: u32) -> *const c_char {
    static F0: OnceLock<CString> = OnceLock::new();
    static F1: OnceLock<CString> = OnceLock::new();
    static F2: OnceLock<CString> = OnceLock::new();
    static F3: OnceLock<CString> = OnceLock::new();
    static F4: OnceLock<CString> = OnceLock::new();
    match id {
        0 => F0.get_or_init(|| cstring_from_str(tessellate::ROBUST_NORMALIZE_DIFF_FN_SKSL)).as_ptr(),
        1 => F1.get_or_init(|| cstring_from_str(tessellate::COSINE_BETWEEN_UNIT_VECTORS_FN_SKSL)).as_ptr(),
        2 => F2.get_or_init(|| cstring_from_str(tessellate::MITER_EXTENT_FN_SKSL)).as_ptr(),
        3 => F3.get_or_init(|| cstring_from_str(tessellate::NUM_RADIAL_SEGMENTS_PER_RADIAN_FN_SKSL)).as_ptr(),
        4 => F4.get_or_init(|| cstring_from_str(tessellate::UNCHECKED_MIX_FN_SKSL)).as_ptr(), _ => ptr::null(), }
}

pub struct FfiOwnedCString {
    s: CString, }
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_build_stroke_vertex_body_sksl(join: i32, is_hairline: bool,
    has_dynamic_stroke: bool, vertex_id_support: bool,) -> *mut FfiOwnedCString {
    Box::into_raw(Box::new(FfiOwnedCString {
        s: cstring_from_str(&tessellate::build_stroke_vertex_body_sksl(
            paint_join_from_i32(join), is_hairline, has_dynamic_stroke, vertex_id_support,)), }))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_owned_cstr_ptr(s: *const FfiOwnedCString) -> *const c_char {
    if s.is_null() { ptr::null() } else { (*s).s.as_ptr() }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_owned_cstr_free(s: *mut FfiOwnedCString) {
    if !s.is_null() { drop(Box::from_raw(s)); }
}
