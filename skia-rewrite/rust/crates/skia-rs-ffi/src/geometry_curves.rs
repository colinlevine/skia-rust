//! FFI exports for `SkGeometry`, clippers, and `SkVertices` (Layer 1.2 Batch 3).

use skia_rs_geometry::{
    cubic_clipper,
    edge_clipper::{EdgeClipOutput, EDGE_CLIPPER_MAX_POINTS, EDGE_CLIPPER_MAX_VERBS},
    geometry::{self, Conic, MAX_CONICS_FOR_ARC},
    line_clipper::{self, LINE_CLIPPER_MAX_POINTS},
    matrix::Matrix,
    point::{Point, SkiaRsPoint},
    quad_clipper,
    rect::Rect,
    vertices::{self, VerticesSizes},
};

// --- SkGeometry: Quads ---

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_unit_quad_roots(
    a: f32,
    b: f32,
    c: f32,
    roots: *mut f32,
) -> i32 {
    let r = &mut *(roots as *mut [f32; 2]);
    geometry::find_unit_quad_roots(a, b, c, r)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_eval_quad_at(src: *const SkiaRsPoint, t: f32) -> SkiaRsPoint {
    geometry::eval_quad_at(&*(src as *const [Point; 3]), t).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_eval_quad_tangent_at(
    src: *const SkiaRsPoint,
    t: f32,
) -> SkiaRsPoint {
    geometry::eval_quad_tangent_at(&*(src as *const [Point; 3]), t).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_quad_at(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
    t: f32,
) {
    geometry::chop_quad_at(&*(src as *const [Point; 3]), &mut *(dst as *mut [Point; 5]), t);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_measure_angle_between_vectors(
    a: SkiaRsPoint,
    b: SkiaRsPoint,
) -> f32 {
    geometry::measure_angle_between_vectors(a.into(), b.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_bisector(a: SkiaRsPoint, b: SkiaRsPoint) -> SkiaRsPoint {
    geometry::find_bisector(a.into(), b.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_quad_mid_tangent(src: *const SkiaRsPoint) -> f32 {
    geometry::find_quad_mid_tangent(&*(src as *const [Point; 3]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_quad_extrema(
    a: f32,
    b: f32,
    c: f32,
    t_value: *mut f32,
) -> i32 {
    geometry::find_quad_extrema(a, b, c, &mut *t_value)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_quad_at_y_extrema(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> i32 {
    geometry::chop_quad_at_y_extrema(&*(src as *const [Point; 3]), &mut *(dst as *mut [Point; 5]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_quad_at_x_extrema(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> i32 {
    geometry::chop_quad_at_x_extrema(&*(src as *const [Point; 3]), &mut *(dst as *mut [Point; 5]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_quad_max_curvature(src: *const SkiaRsPoint) -> f32 {
    geometry::find_quad_max_curvature(&*(src as *const [Point; 3]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_quad_at_max_curvature(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> i32 {
    geometry::chop_quad_at_max_curvature(&*(src as *const [Point; 3]), &mut *(dst as *mut [Point; 5]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_convert_quad_to_cubic(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) {
    geometry::convert_quad_to_cubic(&*(src as *const [Point; 3]), &mut *(dst as *mut [Point; 4]));
}

// --- SkGeometry: Cubics ---

#[no_mangle]
pub unsafe extern "C" fn skia_rs_eval_cubic_at(
    src: *const SkiaRsPoint,
    t: f32,
    loc: *mut SkiaRsPoint,
    tangent: *mut SkiaRsPoint,
    curvature: *mut SkiaRsPoint,
) {
    geometry::eval_cubic_at(
        &*(src as *const [Point; 4]),
        t,
        (loc as *mut Point).as_mut(),
        (tangent as *mut Point).as_mut(),
        (curvature as *mut Point).as_mut(),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_cubic_extrema(
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    t_values: *mut f32,
) -> i32 {
    geometry::find_cubic_extrema(a, b, c, d, &mut *(t_values as *mut [f32; 2]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_cubic_at_1(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
    t: f32,
) {
    geometry::chop_cubic_at_1(&*(src as *const [Point; 4]), &mut *(dst as *mut [Point; 7]), t);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_cubic_at_2(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
    t0: f32,
    t1: f32,
) {
    geometry::chop_cubic_at_2(&*(src as *const [Point; 4]), &mut *(dst as *mut [Point; 10]), t0, t1);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_cubic_at_many(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
    t_values: *const f32,
    t_count: i32,
) {
    if dst.is_null() || t_count < 0 {
        return;
    }
    let tc = t_count as usize;
    let tv = if tc == 0 { &[] } else { std::slice::from_raw_parts(t_values, tc) };
    let d = std::slice::from_raw_parts_mut(dst as *mut Point, 3 * tc + 4);
    geometry::chop_cubic_at_many(&*(src as *const [Point; 4]), d, tv);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_measure_non_inflect_cubic_rotation(pts: *const SkiaRsPoint) -> f32 {
    geometry::measure_non_inflect_cubic_rotation(&*(pts as *const [Point; 4]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_cubic_mid_tangent(src: *const SkiaRsPoint) -> f32 {
    geometry::find_cubic_mid_tangent(&*(src as *const [Point; 4]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_cubic_at_y_extrema(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> i32 {
    geometry::chop_cubic_at_y_extrema(&*(src as *const [Point; 4]), (dst as *mut [Point; 10]).as_mut())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_cubic_at_x_extrema(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> i32 {
    geometry::chop_cubic_at_x_extrema(&*(src as *const [Point; 4]), (dst as *mut [Point; 10]).as_mut())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_cubic_inflections(
    src: *const SkiaRsPoint,
    t_values: *mut f32,
) -> i32 {
    geometry::find_cubic_inflections(&*(src as *const [Point; 4]), &mut *(t_values as *mut [f32; 2]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_cubic_at_inflections(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> i32 {
    geometry::chop_cubic_at_inflections(&*(src as *const [Point; 4]), (dst as *mut [Point; 10]).as_mut())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_classify_cubic(
    p: *const SkiaRsPoint,
    t: *mut f64,
    s: *mut f64,
    d: *mut f64,
) -> i32 {
    geometry::classify_cubic(
        &*(p as *const [Point; 4]),
        (t as *mut [f64; 2]).as_mut(),
        (s as *mut [f64; 2]).as_mut(),
        (d as *mut [f64; 4]).as_mut(),
    ) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_cubic_max_curvature(
    src: *const SkiaRsPoint,
    t_values: *mut f32,
) -> i32 {
    geometry::find_cubic_max_curvature(&*(src as *const [Point; 4]), &mut *(t_values as *mut [f32; 3]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_cubic_at_max_curvature(
    src: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
    t_values: *mut f32,
) -> i32 {
    geometry::chop_cubic_at_max_curvature(
        &*(src as *const [Point; 4]),
        (dst as *mut [Point; 13]).as_mut(),
        (t_values as *mut [f32; 3]).as_mut(),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_find_cubic_cusp(src: *const SkiaRsPoint) -> f32 {
    geometry::find_cubic_cusp(&*(src as *const [Point; 4]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_mono_cubic_at_y(
    src: *const SkiaRsPoint,
    y: f32,
    dst: *mut SkiaRsPoint,
) -> bool {
    geometry::chop_mono_cubic_at_y(&*(src as *const [Point; 4]), y, &mut *(dst as *mut [Point; 7]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_chop_mono_cubic_at_x(
    src: *const SkiaRsPoint,
    x: f32,
    dst: *mut SkiaRsPoint,
) -> bool {
    geometry::chop_mono_cubic_at_x(&*(src as *const [Point; 4]), x, &mut *(dst as *mut [Point; 7]))
}

// --- SkGeometry: Conics ---

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_chop_at(
    conic: *const Conic,
    t: f32,
    dst: *mut Conic,
) -> bool {
    let d = &mut *(dst as *mut [Conic; 2]);
    (*conic).chop_at(t, d)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_chop_at_range(
    conic: *const Conic,
    t1: f32,
    t2: f32,
    dst: *mut Conic,
) {
    (*conic).chop_at_range(t1, t2, &mut *dst);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_eval_at(conic: *const Conic, t: f32) -> SkiaRsPoint {
    (*conic).eval_at(t).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_eval_tangent_at(
    conic: *const Conic,
    t: f32,
) -> SkiaRsPoint {
    (*conic).eval_tangent_at(t).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_chop(conic: *const Conic, dst: *mut Conic) {
    (*conic).chop(&mut *(dst as *mut [Conic; 2]));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_compute_as_quad_error(conic: *const Conic) -> SkiaRsPoint {
    (*conic).compute_as_quad_error().into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_as_quad_tol(conic: *const Conic, tol: f32) -> bool {
    (*conic).as_quad_tol(tol)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_compute_quad_pow2(conic: *const Conic, tol: f32) -> i32 {
    (*conic).compute_quad_pow2(tol)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_chop_into_quads_pow2(
    conic: *const Conic,
    pts: *mut SkiaRsPoint,
    pow2: i32,
) -> i32 {
    let max_pts = 1 + 2 * (1usize << (pow2.clamp(0, geometry::MAX_CONIC_TO_QUAD_POW2) as u32));
    let slice = std::slice::from_raw_parts_mut(pts as *mut Point, max_pts);
    (*conic).chop_into_quads_pow2(slice, pow2)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_find_mid_tangent(conic: *const Conic) -> f32 {
    (*conic).find_mid_tangent()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_find_x_extrema(
    conic: *const Conic,
    t_out: *mut f32,
) -> bool {
    match (*conic).find_x_extrema() {
        Some(t) => {
            *t_out = t;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_find_y_extrema(
    conic: *const Conic,
    t_out: *mut f32,
) -> bool {
    match (*conic).find_y_extrema() {
        Some(t) => {
            *t_out = t;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_chop_at_x_extrema(
    conic: *const Conic,
    dst: *mut Conic,
) -> bool {
    let d = &mut *(dst as *mut [Conic; 2]);
    (*conic).chop_at_x_extrema(d)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_chop_at_y_extrema(
    conic: *const Conic,
    dst: *mut Conic,
) -> bool {
    let d = &mut *(dst as *mut [Conic; 2]);
    (*conic).chop_at_y_extrema(d)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_compute_tight_bounds(conic: *const Conic) -> Rect {
    (*conic).compute_tight_bounds()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_compute_fast_bounds(conic: *const Conic) -> Rect {
    (*conic).compute_fast_bounds()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_transform_w(
    pts: *const SkiaRsPoint,
    w: f32,
    matrix: *const Matrix,
) -> f32 {
    Conic::transform_w(&*(pts as *const [Point; 3]), w, &*matrix)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_conic_build_unit_arc(
    u_start: SkiaRsPoint,
    u_stop: SkiaRsPoint,
    dir_is_ccw: bool,
    user_matrix: *const Matrix,
    dst: *mut Conic,
) -> i32 {
    Conic::build_unit_arc(
        u_start.into(),
        u_stop.into(),
        dir_is_ccw,
        user_matrix.as_ref(),
        &mut *(dst as *mut [Conic; MAX_CONICS_FOR_ARC]),
    )
}

// --- Clippers ---

#[inline]
unsafe fn write_edge_clip(
    out: &EdgeClipOutput,
    verbs_out: *mut u8,
    verb_count_out: *mut usize,
    pts_out: *mut SkiaRsPoint,
) {
    std::ptr::copy_nonoverlapping(out.verbs.as_ptr(), verbs_out, out.verb_count.min(EDGE_CLIPPER_MAX_VERBS));
    std::ptr::copy_nonoverlapping(
        out.points.as_ptr(),
        pts_out as *mut Point,
        out.point_count.min(EDGE_CLIPPER_MAX_POINTS),
    );
    *verb_count_out = out.verb_count;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_line_clipper_intersect_line(
    src: *const SkiaRsPoint,
    clip: *const Rect,
    dst: *mut SkiaRsPoint,
) -> bool {
    let mut tmp = [Point::ZERO; 2];
    let ok = line_clipper::intersect_line(&*(src as *const [Point; 2]), *clip, &mut tmp);
    if ok {
        std::ptr::copy_nonoverlapping(tmp.as_ptr(), dst as *mut Point, 2);
    }
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_line_clipper_clip_line(
    pts: *const SkiaRsPoint,
    clip: *const Rect,
    lines: *mut SkiaRsPoint,
    can_cull_to_the_right: bool,
) -> i32 {
    line_clipper::clip_line(
        &*(pts as *const [Point; 2]),
        *clip,
        &mut *(lines as *mut [Point; LINE_CLIPPER_MAX_POINTS]),
        can_cull_to_the_right,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_quad_clipper_clip_quad(
    clip: *const Rect,
    src_pts: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> bool {
    quad_clipper::clip_quad(*clip, &*(src_pts as *const [Point; 3]), &mut *(dst as *mut [Point; 3]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_cubic_clipper_chop_mono_at_y(
    pts: *const SkiaRsPoint,
    y: f32,
    t_out: *mut f32,
) -> bool {
    match cubic_clipper::chop_mono_at_y(&*(pts as *const [Point; 4]), y) {
        Some(t) => {
            *t_out = t;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_cubic_clipper_clip_cubic(
    clip: *const Rect,
    src_pts: *const SkiaRsPoint,
    dst: *mut SkiaRsPoint,
) -> bool {
    cubic_clipper::clip_cubic(*clip, &*(src_pts as *const [Point; 4]), &mut *(dst as *mut [Point; 4]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_edge_clipper_clip_line(
    p0: SkiaRsPoint,
    p1: SkiaRsPoint,
    clip: *const Rect,
    can_cull_to_the_right: bool,
    verbs_out: *mut u8,
    verb_count_out: *mut usize,
    pts_out: *mut SkiaRsPoint,
) -> bool {
    let mut out = EdgeClipOutput::new(can_cull_to_the_right);
    let ok = out.clip_line(p0.into(), p1.into(), *clip);
    write_edge_clip(&out, verbs_out, verb_count_out, pts_out);
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_edge_clipper_clip_quad(
    src_pts: *const SkiaRsPoint,
    clip: *const Rect,
    can_cull_to_the_right: bool,
    verbs_out: *mut u8,
    verb_count_out: *mut usize,
    pts_out: *mut SkiaRsPoint,
) -> bool {
    let mut out = EdgeClipOutput::new(can_cull_to_the_right);
    let ok = out.clip_quad(&*(src_pts as *const [Point; 3]), *clip);
    write_edge_clip(&out, verbs_out, verb_count_out, pts_out);
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_edge_clipper_clip_cubic(
    src_pts: *const SkiaRsPoint,
    clip: *const Rect,
    can_cull_to_the_right: bool,
    verbs_out: *mut u8,
    verb_count_out: *mut usize,
    pts_out: *mut SkiaRsPoint,
) -> bool {
    let mut out = EdgeClipOutput::new(can_cull_to_the_right);
    let ok = out.clip_cubic(&*(src_pts as *const [Point; 4]), *clip);
    write_edge_clip(&out, verbs_out, verb_count_out, pts_out);
    ok
}

// --- SkVertices helpers ---

#[no_mangle]
pub extern "C" fn skia_rs_vertices_next_id() -> u32 {
    vertices::next_vertices_id()
}

#[no_mangle]
pub extern "C" fn skia_rs_vertices_compute_sizes(
    obj_size: usize,
    mode: i32,
    vertex_count: i32,
    index_count: i32,
    has_texs: bool,
    has_colors: bool,
) -> VerticesSizes {
    VerticesSizes::compute(obj_size, mode, vertex_count, index_count, has_texs, has_colors)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vertices_convert_tri_fan(
    src_indices: *const u16,
    src_index_count: i32,
    vertex_count: i32,
    dst_indices: *mut u16,
    dst_cap: usize,
) -> i32 {
    let dst = std::slice::from_raw_parts_mut(dst_indices, dst_cap);
    let src = if src_indices.is_null() {
        None
    } else {
        Some(std::slice::from_raw_parts(src_indices, src_index_count as usize))
    };
    vertices::convert_tri_fan_indices(src, vertex_count, dst)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vertices_clamp_indices(
    src: *const u16,
    dst: *mut u16,
    count: usize,
    vertex_count: i32,
) {
    if count == 0 {
        return;
    }
    let s = std::slice::from_raw_parts(src, count);
    let d = std::slice::from_raw_parts_mut(dst, count);
    vertices::clamp_indices(s, d, vertex_count);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vertices_validate_indices(
    indices: *const u16,
    count: usize,
    vertex_count: i32,
) -> bool {
    if count == 0 {
        return true;
    }
    let s = std::slice::from_raw_parts(indices, count);
    vertices::validate_indices(s, vertex_count)
}
