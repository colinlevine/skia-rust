//! Safe Rust port of `src/gpu/ganesh/ops/AAHairLinePathRenderer.cpp`.
//!
//! Includes hairline eligibility, conic/quad chopping & subdivision heuristics, full
//! `gather_lines_and_quads` path decomposition with zero-length cap insertion, line/quad/conic
//! geometry bloating and vertex generation, program prediction, and op combining rules.

use crate::types::{
    conic_to_quads, AaType, CanDrawPath, IterPathRecord, PaintCap, PathVerb, SEGMENT_MASK_CONIC,
    SEGMENT_MASK_CUBIC, SEGMENT_MASK_LINE, SEGMENT_MASK_QUAD,
};
use crate::{make_orthog, matrix_cheap_equal, matrix_map_point};
use skia_rs_ganesh_geom::path_utils::{
    convert_cubic_to_quads, get_conic_klm, quad_uv_matrix_set, scale_tolerance_to_src,
    DEFAULT_TOLERANCE,
};
use skia_rs_geometry::geometry::{chop_quad_at, chop_quad_at_max_curvature, find_quad_max_curvature, Conic};
use skia_rs_geometry::{
    scalar_round_to_int, IRect, Matrix, Point, Point3, Rect, SK_SCALAR_NEARLY_ZERO,
};

/// Matches `kQuadIdxBufPattern` in `AAHairLinePathRenderer.cpp`.
pub const QUAD_IDX_BUF_PATTERN: [u16; 9] = [0, 1, 2, 2, 4, 3, 1, 4, 2];
pub const IDXS_PER_QUAD: usize = QUAD_IDX_BUF_PATTERN.len();
pub const QUAD_NUM_VERTICES: usize = 5;
pub const QUADS_NUM_IN_IDX_BUFFER: usize = 256;

/// Matches `kLineSegIdxBufPattern` in `AAHairLinePathRenderer.cpp`.
pub const LINE_SEG_IDX_BUF_PATTERN: [u16; 18] = [
    0, 1, 3, 0, 3, 2, 0, 4, 5, 0, 5, 1, 0, 2, 4, 1, 5, 3,
];
pub const IDXS_PER_LINE_SEG: usize = LINE_SEG_IDX_BUF_PATTERN.len();
pub const LINE_SEG_NUM_VERTICES: usize = 6;
pub const LINE_SEGS_NUM_IN_IDX_BUFFER: usize = 256;

/// Program bitmask matching `AAHairlineOp::Program`.
pub const PROGRAM_NONE: u8 = 0x0;
pub const PROGRAM_LINE: u8 = 0x1;
pub const PROGRAM_QUAD: u8 = 0x2;
pub const PROGRAM_CONIC: u8 = 0x4;

/// Matches `LineVertex` in `AAHairLinePathRenderer.cpp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LineVertex {
    pub pos: Point,
    pub coverage: f32,
}

/// Matches `BezierVertex` (`sizeof == 3 * sizeof(SkPoint) == 24`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BezierVertex {
    pub pos: Point,
    pub k_or_u: f32,
    pub l_or_v: f32,
    pub m: f32,
    pub pad: f32,
}

/// Matches `AAHairLinePathRenderer::onCanDrawPath`.
#[inline]
pub const fn can_draw_path(
    aa_type: AaType,
    is_hairline_or_equiv: bool,
    has_path_effect: bool,
    segment_mask: u32,
    shader_derivative_support: bool,
) -> CanDrawPath {
    if !matches!(aa_type, AaType::Coverage) {
        return CanDrawPath::No;
    }
    if !is_hairline_or_equiv {
        return CanDrawPath::No;
    }
    if has_path_effect {
        return CanDrawPath::No;
    }
    if segment_mask == SEGMENT_MASK_LINE || shader_derivative_support {
        CanDrawPath::Yes
    } else {
        CanDrawPath::No
    }
}

/// Computes `(coverage_byte, cap_length)` for `AAHairlineOp::Make`.
#[inline]
pub fn compute_coverage_and_cap_length(
    is_hairline_or_equiv: bool,
    hairline_coverage: f32,
    cap: PaintCap,
) -> (u8, f32) {
    let new_coverage = if is_hairline_or_equiv {
        scalar_round_to_int(hairline_coverage * 255.0_f32) as u8
    } else {
        0xff
    };
    let cap_length = if !matches!(cap, PaintCap::Butt) {
        hairline_coverage * 0.5_f32
    } else {
        0.0_f32
    };
    (new_coverage, cap_length)
}

/// Matches `AAHairlineOp::predictPrograms`.
pub fn predict_programs(segment_masks: &[u32], float_is_32_bits: bool) -> u8 {
    let convert_conics_to_quads = !float_is_32_bits;
    let mut needed = PROGRAM_LINE;
    for &mask in segment_masks {
        if (mask & (SEGMENT_MASK_QUAD | SEGMENT_MASK_CUBIC)) != 0 {
            needed |= PROGRAM_QUAD;
        }
        if (mask & SEGMENT_MASK_CONIC) != 0 {
            if convert_conics_to_quads {
                needed |= PROGRAM_QUAD;
            } else {
                needed |= PROGRAM_CONIC;
            }
        }
    }
    needed
}

/// Matches `AAHairlineOp::onCombineIfPossible` (after `fHelper.isCompatible`).
#[allow(clippy::too_many_arguments)]
pub fn can_combine(
    helper_compatible: bool,
    this_mat: &Matrix,
    that_mat: &Matrix,
    this_cov: u8,
    that_cov: u8,
    this_color: [f32; 4],
    that_color: [f32; 4],
    uses_local_coords: bool,
) -> bool {
    if !helper_compatible {
        return false;
    }
    if this_mat.has_perspective() != that_mat.has_perspective() {
        return false;
    }
    if this_mat.has_perspective() && !matrix_cheap_equal(this_mat, that_mat) {
        return false;
    }
    if this_cov != that_cov || this_color != that_color {
        return false;
    }
    if uses_local_coords && !matrix_cheap_equal(this_mat, that_mat) {
        return false;
    }
    true
}

/// Matches `get_float_exp` in `AAHairLinePathRenderer.cpp` without unsafe type-punning.
#[inline]
pub fn get_float_exp(x: f32) -> i32 {
    let bits = x.to_bits() as i32;
    ((bits & 0x7f80_0000) >> 23) - 127
}

/// Matches `split_conic` in `AAHairLinePathRenderer.cpp`.
pub fn split_conic(src: [Point; 3], weight: f32) -> (usize, [Conic; 2]) {
    let t = find_quad_max_curvature(&src);
    let mut dst = [Conic::default(); 2];
    if 0.0 < t && t < 1.0 {
        let conic = Conic { pts: src, w: weight };
        if !conic.chop_at(t, &mut dst) {
            dst[0] = conic;
            return (1, dst);
        }
        (2, dst)
    } else {
        dst[0] = Conic { pts: src, w: weight };
        (1, dst)
    }
}

/// Matches `chop_conic` in `AAHairLinePathRenderer.cpp`.
pub fn chop_conic(src: [Point; 3], weight: f32) -> (usize, [Conic; 4]) {
    let (cnt1, temp) = split_conic(src, weight);
    let mut dst = [Conic::default(); 4];
    if cnt1 == 2 {
        let (c2, d0) = split_conic(temp[0].pts, temp[0].w);
        dst[..c2].copy_from_slice(&d0[..c2]);
        let (c3, d1) = split_conic(temp[1].pts, temp[1].w);
        dst[c2..c2 + c3].copy_from_slice(&d1[..c3]);
        (c2 + c3, dst)
    } else {
        dst[0] = temp[0];
        (1, dst)
    }
}

/// Matches `is_degen_quad_or_conic` in `AAHairLinePathRenderer.cpp`.
/// Returns `(is_degen, dsqd)`.
pub fn is_degen_quad_or_conic(p: &[Point; 3]) -> (bool, f32) {
    let tol_sqd = DEFAULT_TOLERANCE * DEFAULT_TOLERANCE;
    if Point::distance_to_sqd(p[0], p[1]) < tol_sqd || Point::distance_to_sqd(p[1], p[2]) < tol_sqd
    {
        return (true, 0.0);
    }
    let (dsqd, _) = Point::distance_to_line_between_sqd(p[1], p[0], p[2]);
    if dsqd < tol_sqd {
        return (true, dsqd);
    }
    let (dsqd2, _) = Point::distance_to_line_between_sqd(p[2], p[1], p[0]);
    if dsqd2 < tol_sqd {
        return (true, dsqd);
    }
    (false, dsqd)
}

/// Matches `num_quad_subdivs` in `AAHairLinePathRenderer.cpp`.
/// Returns `-1` if the quad should be drawn as lines; otherwise `0..=4`.
pub fn num_quad_subdivs(p: &[Point; 3]) -> i32 {
    let (degen, dsqd) = is_degen_quad_or_conic(p);
    if degen {
        return -1;
    }
    const SUBDIV_TOL: f32 = 175.0_f32;
    const SUBDIV_TOL_SQD: f32 = SUBDIV_TOL * SUBDIV_TOL;
    if dsqd <= SUBDIV_TOL_SQD {
        0
    } else {
        const MAX_SUB: i32 = 4;
        let log = get_float_exp(dsqd / SUBDIV_TOL_SQD) + 1;
        log.clamp(0, MAX_SUB)
    }
}

/// Accumulated geometry from `gather_lines_and_quads` across one or more paths.
#[derive(Clone, Debug, Default)]
pub struct GatheredHairlineGeometry {
    pub lines: Vec<Point>,
    pub quads: Vec<Point>,
    pub conics: Vec<Point>,
    pub quad_subdiv_cnts: Vec<i32>,
    pub conic_weights: Vec<f32>,
    pub total_quad_count: i32,
}

#[inline]
fn safe_ibounds(pts: &[Point]) -> IRect {
    Rect::bounds_or_empty(pts).make_inset(-1.0, -1.0).round_out()
}

/// Matches `gather_lines_and_quads` in `AAHairLinePathRenderer.cpp`.
/// Appends to `out` and returns the `totalQuadCount` added for this path.
pub fn gather_lines_and_quads(
    records: &[IterPathRecord],
    path_bounds: Rect,
    m: &Matrix,
    dev_clip_bounds: IRect,
    cap_length: f32,
    convert_conics_to_quads: bool,
    out: &mut GatheredHairlineGeometry,
) -> i32 {
    let mut total_quad_count: i32 = 0;
    let persp = m.has_perspective();

    let mut verbs_in_contour: i32 = 0;
    let mut seen_zero_length_verb = false;
    let mut zero_verb_pt = Point::ZERO;

    let add_chopped_quad = |src_pts: Option<&[Point; 3]>,
                                dev_pts: &[Point; 3],
                                is_contour_start: bool,
                                seen_zero: &mut bool,
                                zero_pt: &mut Point,
                                quad_cnt: &mut i32,
                                out: &mut GatheredHairlineGeometry| {
        if IRect::intersects(dev_clip_bounds, safe_ibounds(dev_pts)) {
            let subdiv = num_quad_subdivs(dev_pts);
            if subdiv == -1 {
                out.lines.push(dev_pts[0]);
                out.lines.push(dev_pts[1]);
                out.lines.push(dev_pts[1]);
                out.lines.push(dev_pts[2]);
                if is_contour_start && dev_pts[0] == dev_pts[1] && dev_pts[1] == dev_pts[2] {
                    *seen_zero = true;
                    *zero_pt = dev_pts[0];
                }
            } else {
                let q_pts = if persp {
                    src_pts.expect("src_pts required in perspective")
                } else {
                    dev_pts
                };
                out.quads.extend_from_slice(q_pts);
                out.quad_subdiv_cnts.push(subdiv);
                *quad_cnt += 1 << subdiv;
            }
        }
    };

    let add_src_chopped_quad = |src_space_quad: &[Point; 3],
                                    is_contour_start: bool,
                                    seen_zero: &mut bool,
                                    zero_pt: &mut Point,
                                    quad_cnt: &mut i32,
                                    out: &mut GatheredHairlineGeometry| {
        let mut dev_pts = [Point::ZERO; 3];
        m.map_points(&mut dev_pts, src_space_quad);
        add_chopped_quad(
            Some(src_space_quad),
            &dev_pts,
            is_contour_start,
            seen_zero,
            zero_pt,
            quad_cnt,
            out,
        );
    };

    let handle_line_verb = |path_pts: &[Point; 2],
                            verbs_in_contour: &mut i32,
                            seen_zero: &mut bool,
                            zero_pt: &mut Point,
                            out: &mut GatheredHairlineGeometry| {
        let mut dev_pts = [Point::ZERO; 2];
        m.map_points(&mut dev_pts, path_pts);
        if IRect::intersects(dev_clip_bounds, safe_ibounds(&dev_pts)) {
            out.lines.push(dev_pts[0]);
            out.lines.push(dev_pts[1]);
            if *verbs_in_contour == 0 && dev_pts[0] == dev_pts[1] {
                *seen_zero = true;
                *zero_pt = dev_pts[0];
            }
        }
        *verbs_in_contour += 1;
    };

    for rec in records {
        let path_pts = rec.pts;
        match rec.path_verb() {
            PathVerb::Conic => {
                if convert_conics_to_quads {
                    let (quad_pts, quad_cnt) =
                        conic_to_quads([path_pts[0], path_pts[1], path_pts[2]], rec.conic_weight, 0.25);
                    for i in 0..quad_cnt {
                        let q = [quad_pts[2 * i], quad_pts[2 * i + 1], quad_pts[2 * i + 2]];
                        add_src_chopped_quad(
                            &q,
                            verbs_in_contour == 0 && i == 0,
                            &mut seen_zero_length_verb,
                            &mut zero_verb_pt,
                            &mut total_quad_count,
                            out,
                        );
                    }
                } else {
                    let (conic_cnt, dst) =
                        chop_conic([path_pts[0], path_pts[1], path_pts[2]], rec.conic_weight);
                    for i in 0..conic_cnt {
                        let chop_pts = dst[i].pts;
                        let mut dev_pts = [Point::ZERO; 3];
                        m.map_points(&mut dev_pts, &chop_pts);
                        if IRect::intersects(dev_clip_bounds, safe_ibounds(&dev_pts)) {
                            if is_degen_quad_or_conic(&dev_pts).0 {
                                out.lines.push(dev_pts[0]);
                                out.lines.push(dev_pts[1]);
                                out.lines.push(dev_pts[1]);
                                out.lines.push(dev_pts[2]);
                                if verbs_in_contour == 0
                                    && i == 0
                                    && dev_pts[0] == dev_pts[1]
                                    && dev_pts[1] == dev_pts[2]
                                {
                                    seen_zero_length_verb = true;
                                    zero_verb_pt = dev_pts[0];
                                }
                            } else {
                                let c_pts = if persp { &chop_pts } else { &dev_pts };
                                out.conics.extend_from_slice(c_pts);
                                out.conic_weights.push(dst[i].w);
                            }
                        }
                    }
                }
                verbs_in_contour += 1;
            }
            PathVerb::Move => {
                if seen_zero_length_verb && verbs_in_contour == 1 && cap_length > 0.0 {
                    out.lines.push(Point::new(zero_verb_pt.x - cap_length, zero_verb_pt.y));
                    out.lines.push(Point::new(zero_verb_pt.x + cap_length, zero_verb_pt.y));
                }
                verbs_in_contour = 0;
                seen_zero_length_verb = false;
            }
            PathVerb::Line => {
                handle_line_verb(
                    &[path_pts[0], path_pts[1]],
                    &mut verbs_in_contour,
                    &mut seen_zero_length_verb,
                    &mut zero_verb_pt,
                    out,
                );
            }
            PathVerb::Quad => {
                let mut chopped_pts = [Point::ZERO; 5];
                let n = chop_quad_at_max_curvature(
                    &[path_pts[0], path_pts[1], path_pts[2]],
                    &mut chopped_pts,
                ) as usize;
                for i in 0..n {
                    let q = [
                        chopped_pts[i * 2],
                        chopped_pts[i * 2 + 1],
                        chopped_pts[i * 2 + 2],
                    ];
                    add_src_chopped_quad(
                        &q,
                        verbs_in_contour == 0 && i == 0,
                        &mut seen_zero_length_verb,
                        &mut zero_verb_pt,
                        &mut total_quad_count,
                        out,
                    );
                }
                verbs_in_contour += 1;
            }
            PathVerb::Cubic => {
                let mut dev_pts = [Point::ZERO; 4];
                m.map_points(&mut dev_pts, &path_pts);
                if IRect::intersects(dev_clip_bounds, safe_ibounds(&dev_pts)) {
                    let mut q = Vec::with_capacity(32);
                    if persp {
                        let tol_scale = scale_tolerance_to_src(1.0_f32, m, &path_bounds);
                        convert_cubic_to_quads(&path_pts, tol_scale, &mut q);
                    } else {
                        convert_cubic_to_quads(&dev_pts, 1.0_f32, &mut q);
                    }
                    let mut i = 0;
                    while i + 2 < q.len() {
                        let qp = [q[i], q[i + 1], q[i + 2]];
                        if persp {
                            add_src_chopped_quad(
                                &qp,
                                verbs_in_contour == 0 && i == 0,
                                &mut seen_zero_length_verb,
                                &mut zero_verb_pt,
                                &mut total_quad_count,
                                out,
                            );
                        } else {
                            add_chopped_quad(
                                None,
                                &qp,
                                verbs_in_contour == 0 && i == 0,
                                &mut seen_zero_length_verb,
                                &mut zero_verb_pt,
                                &mut total_quad_count,
                                out,
                            );
                        }
                        i += 3;
                    }
                }
                verbs_in_contour += 1;
            }
            PathVerb::Close => {
                if path_pts[0] != path_pts[1] {
                    handle_line_verb(
                        &[path_pts[0], path_pts[1]],
                        &mut verbs_in_contour,
                        &mut seen_zero_length_verb,
                        &mut zero_verb_pt,
                        out,
                    );
                }
                if cap_length > 0.0 {
                    if seen_zero_length_verb && verbs_in_contour == 1 {
                        out.lines.push(Point::new(zero_verb_pt.x - cap_length, zero_verb_pt.y));
                        out.lines.push(Point::new(zero_verb_pt.x + cap_length, zero_verb_pt.y));
                    } else if verbs_in_contour == 0 {
                        let p0 = matrix_map_point(m, path_pts[0]);
                        let dev_pts = [p0, p0];
                        if IRect::intersects(dev_clip_bounds, safe_ibounds(&dev_pts)) {
                            out.lines.push(Point::new(p0.x - cap_length, p0.y));
                            out.lines.push(Point::new(p0.x + cap_length, p0.y));
                        }
                    }
                }
            }
        }
    }

    if seen_zero_length_verb && verbs_in_contour == 1 && cap_length > 0.0 {
        out.lines.push(Point::new(zero_verb_pt.x - cap_length, zero_verb_pt.y));
        out.lines.push(Point::new(zero_verb_pt.x + cap_length, zero_verb_pt.y));
    }

    out.total_quad_count = out.total_quad_count.saturating_add(total_quad_count);
    total_quad_count
}

/// Matches `intersect_lines` in `AAHairLinePathRenderer.cpp`.
pub fn intersect_lines(pt_a: Point, norm_a: Point, pt_b: Point, norm_b: Point) -> Point {
    let line_aw = -norm_a.dot(pt_a);
    let line_bw = -norm_b.dot(pt_b);

    let denom = norm_a.x * norm_b.y - norm_a.y * norm_b.x;
    let w_inv = 1.0_f32 / denom;
    if !w_inv.is_finite() {
        Point::new(
            (pt_a.x + pt_b.x) * 0.5_f32 + norm_a.x,
            (pt_a.y + pt_b.y) * 0.5_f32 + norm_a.y,
        )
    } else {
        Point::new(
            (norm_a.y * line_bw - line_aw * norm_b.y) * w_inv,
            (line_aw * norm_b.x - norm_a.x * line_bw) * w_inv,
        )
    }
}

/// Matches `bloat_quad` in `AAHairLinePathRenderer.cpp`.
pub fn bloat_quad(
    qpts: &[Point; 3],
    to_device: Option<&Matrix>,
    to_src: Option<&Matrix>,
    verts: &mut [BezierVertex; QUAD_NUM_VERTICES],
) -> bool {
    let mut a = qpts[0];
    let mut b = qpts[1];
    let mut c = qpts[2];
    if let Some(m) = to_device {
        a = matrix_map_point(m, a);
        b = matrix_map_point(m, b);
        c = matrix_map_point(m, c);
    }

    let mut ab = Point::new(b.x - a.x, b.y - a.y);
    let ac = Point::new(c.x - a.x, c.y - a.y);
    let mut cb = Point::new(b.x - c.x, b.y - c.y);

    let ab_norm = ab.normalize();
    let cb_norm = cb.normalize();
    if !ab_norm {
        if !cb_norm {
            return false;
        }
        ab = cb;
    }
    if !cb_norm {
        cb = ab;
    }

    let mut ab_n = make_orthog(ab, false); // kLeft_Side
    if ab_n.dot(ac) > 0.0 {
        ab_n = Point::new(-ab_n.x, -ab_n.y);
    }
    let mut cb_n = make_orthog(cb, false); // kLeft_Side
    if cb_n.dot(ac) < 0.0 {
        cb_n = Point::new(-cb_n.x, -cb_n.y);
    }

    verts[0].pos = Point::new(a.x + ab_n.x, a.y + ab_n.y);
    verts[1].pos = Point::new(a.x - ab_n.x, a.y - ab_n.y);

    if to_device.is_some() && ac.length_sqd() <= SK_SCALAR_NEARLY_ZERO * SK_SCALAR_NEARLY_ZERO {
        c = b;
    }
    verts[3].pos = Point::new(c.x + cb_n.x, c.y + cb_n.y);
    verts[4].pos = Point::new(c.x - cb_n.x, c.y - cb_n.y);

    verts[2].pos = intersect_lines(verts[0].pos, ab_n, verts[3].pos, cb_n);

    if let Some(m) = to_src {
        for v in verts.iter_mut() {
            v.pos = matrix_map_point(m, v.pos);
        }
    }
    true
}

/// Matches `set_uv_quad` in `AAHairLinePathRenderer.cpp`.
pub fn set_uv_quad(qpts: &[Point; 3], verts: &mut [BezierVertex; QUAD_NUM_VERTICES]) {
    let uv = quad_uv_matrix_set(qpts);
    for v in verts.iter_mut() {
        let x = v.pos.x;
        let y = v.pos.y;
        v.k_or_u = uv[0] * x + uv[1] * y + uv[2];
        v.l_or_v = uv[3] * x + uv[4] * y + uv[5];
    }
}

/// Matches `set_conic_coeffs` in `AAHairLinePathRenderer.cpp`.
pub fn set_conic_coeffs(p: &[Point; 3], verts: &mut [BezierVertex; QUAD_NUM_VERTICES], weight: f32) {
    let klm_arr = get_conic_klm(p, weight);
    let mut klm = Matrix::identity();
    klm.set9(&klm_arr);
    for v in verts.iter_mut() {
        let pt3 = Point3::new(v.pos.x, v.pos.y, 1.0_f32);
        let mapped = klm.map_homogeneous_point(pt3);
        v.k_or_u = mapped.x;
        v.l_or_v = mapped.y;
        v.m = mapped.z;
    }
}

fn backfill_degenerate_bezier(out: &mut [BezierVertex; QUAD_NUM_VERTICES]) {
    for v in out.iter_mut() {
        *v = BezierVertex {
            pos: Point::new(f32::MAX, f32::MAX),
            k_or_u: 0.0,
            l_or_v: 0.0,
            m: 0.0,
            pad: 0.0,
        };
    }
}

/// Matches `add_conics` in `AAHairLinePathRenderer.cpp`.
pub fn add_conic_verts(
    p: &[Point; 3],
    weight: f32,
    to_device: Option<&Matrix>,
    to_src: Option<&Matrix>,
    out: &mut [BezierVertex; QUAD_NUM_VERTICES],
) {
    for v in out.iter_mut() {
        *v = BezierVertex::default();
    }
    if bloat_quad(p, to_device, to_src, out) {
        set_conic_coeffs(p, out, weight);
    } else {
        backfill_degenerate_bezier(out);
    }
}

/// Matches `add_quads` in `AAHairLinePathRenderer.cpp`.
/// Writes `(1 << subdiv) * QUAD_NUM_VERTICES` vertices into `out`.
pub fn add_quad_verts(
    p: &[Point; 3],
    subdiv: i32,
    to_device: Option<&Matrix>,
    to_src: Option<&Matrix>,
    out: &mut [BezierVertex],
) {
    let mut chopped = [Point::ZERO; 5];
    chopped[2] = p[0];
    chopped[3] = p[1];
    chopped[4] = p[2];

    let mut step_count = 1i32 << subdiv.max(0);
    let mut cursor = 0usize;
    while step_count > 1 {
        let h = 1.0_f32 / (step_count as f32);
        let src = [chopped[2], chopped[3], chopped[4]];
        chop_quad_at(&src, &mut chopped, h);

        let q = [chopped[0], chopped[1], chopped[2]];
        let mut verts = [BezierVertex::default(); QUAD_NUM_VERTICES];
        if bloat_quad(&q, to_device, to_src, &mut verts) {
            set_uv_quad(&q, &mut verts);
        } else {
            backfill_degenerate_bezier(&mut verts);
        }
        out[cursor..cursor + QUAD_NUM_VERTICES].copy_from_slice(&verts);
        cursor += QUAD_NUM_VERTICES;
        step_count -= 1;
    }

    let final_q = [chopped[2], chopped[3], chopped[4]];
    let mut verts = [BezierVertex::default(); QUAD_NUM_VERTICES];
    if bloat_quad(&final_q, to_device, to_src, &mut verts) {
        set_uv_quad(&final_q, &mut verts);
    } else {
        backfill_degenerate_bezier(&mut verts);
    }
    out[cursor..cursor + QUAD_NUM_VERTICES].copy_from_slice(&verts);
}

/// Matches `add_line` in `AAHairLinePathRenderer.cpp`.
pub fn add_line_verts(
    p: &[Point; 2],
    to_src: Option<&Matrix>,
    coverage: u8,
    out: &mut [LineVertex; LINE_SEG_NUM_VERTICES],
) {
    let a = p[0];
    let b = p[1];
    let mut vec = Point::new(b.x - a.x, b.y - a.y);
    let length_sqd = vec.length_sqd();

    if vec.set_length_in_place(0.5_f32) {
        let ortho = Point::new(2.0_f32 * vec.y, -2.0_f32 * vec.x);
        const ONE_OVER_255: f32 = 1.0_f32 / 255.0_f32;
        let float_cov = (coverage as f32) * ONE_OVER_255;

        if length_sqd >= 1.0_f32 {
            out[0] = LineVertex {
                pos: Point::new(a.x + vec.x, a.y + vec.y),
                coverage: float_cov,
            };
            out[1] = LineVertex {
                pos: Point::new(b.x - vec.x, b.y - vec.y),
                coverage: float_cov,
            };
        } else {
            let length = length_sqd.sqrt();
            out[0] = LineVertex {
                pos: Point::new(b.x - vec.x, b.y - vec.y),
                coverage: float_cov * length,
            };
            out[1] = LineVertex {
                pos: Point::new(a.x + vec.x, a.y + vec.y),
                coverage: float_cov * length,
            };
        }

        out[2] = LineVertex {
            pos: Point::new(a.x - vec.x + ortho.x, a.y - vec.y + ortho.y),
            coverage: 0.0,
        };
        out[3] = LineVertex {
            pos: Point::new(b.x + vec.x + ortho.x, b.y + vec.y + ortho.y),
            coverage: 0.0,
        };
        out[4] = LineVertex {
            pos: Point::new(a.x - vec.x - ortho.x, a.y - vec.y - ortho.y),
            coverage: 0.0,
        };
        out[5] = LineVertex {
            pos: Point::new(b.x + vec.x - ortho.x, b.y + vec.y - ortho.y),
            coverage: 0.0,
        };

        if let Some(m) = to_src {
            for v in out.iter_mut() {
                v.pos = matrix_map_point(m, v.pos);
            }
        }
    } else {
        for v in out.iter_mut() {
            v.pos = Point::new(f32::MAX, f32::MAX);
            v.coverage = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_float_exp() {
        assert_eq!(get_float_exp(0.25), -2);
        assert_eq!(get_float_exp(0.3), -2);
        assert_eq!(get_float_exp(0.5), -1);
        assert_eq!(get_float_exp(1.0), 0);
        assert_eq!(get_float_exp(2.0), 1);
        assert_eq!(get_float_exp(8.0), 3);
        assert_eq!(get_float_exp(1024.0), 10);
        assert_eq!(get_float_exp(3_000_000.0), 21);
    }

    #[test]
    fn test_add_line_verts() {
        let mut verts = [LineVertex::default(); LINE_SEG_NUM_VERTICES];
        add_line_verts(
            &[Point::new(0.0, 0.0), Point::new(10.0, 0.0)],
            None,
            255,
            &mut verts,
        );
        assert_eq!(verts[0].pos, Point::new(0.5, 0.0));
        assert_eq!(verts[0].coverage, 1.0);
        assert_eq!(verts[1].pos, Point::new(9.5, 0.0));
        assert_eq!(verts[1].coverage, 1.0);
        assert_eq!(verts[2].pos, Point::new(-0.5, -1.0));
        assert_eq!(verts[2].coverage, 0.0);
        assert_eq!(verts[4].pos, Point::new(-0.5, 1.0));
    }

    #[test]
    fn test_gather_and_subdiv() {
        let recs = [
            IterPathRecord {
                verb: PathVerb::Move as u8,
                pts: [Point::new(0.0, 0.0), Point::ZERO, Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Quad as u8,
                pts: [
                    Point::new(0.0, 0.0),
                    Point::new(50.0, 50.0),
                    Point::new(100.0, 0.0),
                    Point::ZERO,
                ],
                ..Default::default()
            },
        ];
        let mut out = GatheredHairlineGeometry::default();
        let qcnt = gather_lines_and_quads(
            &recs,
            Rect::from_ltrb(0.0, 0.0, 100.0, 50.0),
            &Matrix::identity(),
            IRect::from_ltrb(0, 0, 200, 200),
            0.0,
            false,
            &mut out,
        );
        assert!(qcnt >= 1);
        assert!(!out.quads.is_empty());
    }

    #[test]
    fn test_predict_programs() {
        assert_eq!(predict_programs(&[SEGMENT_MASK_LINE], true), PROGRAM_LINE);
        assert_eq!(
            predict_programs(&[SEGMENT_MASK_CONIC], true),
            PROGRAM_LINE | PROGRAM_CONIC
        );
        assert_eq!(
            predict_programs(&[SEGMENT_MASK_CONIC], false),
            PROGRAM_LINE | PROGRAM_QUAD
        );
    }
}
