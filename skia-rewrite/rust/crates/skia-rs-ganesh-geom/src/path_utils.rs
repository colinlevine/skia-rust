//! Safe Rust port of `src/gpu/ganesh/geometry/GrPathUtils.cpp` & `GrPathUtils.h`.

use crate::make_orthog;
use skia_rs_geometry::geometry::{chop_cubic_at_half, chop_cubic_at_inflections};
use skia_rs_geometry::{
    cpp_max_f32, scalar_nearly_zero, Matrix, Point, Rect, SK_SCALAR_NEARLY_ZERO,
};

#[inline]
fn float_midpoint(a: f32, b: f32) -> f32 {
    (0.5_f64 * ((a as f64) + (b as f64))) as f32
}
use skia_rs_gpu_shared::tessellation::wangs_formula;

pub const DEFAULT_TOLERANCE: f32 = 0.25;
pub const MAX_POINTS_PER_CURVE: u32 = 1 << 10;
const MIN_CURVE_TOL: f32 = 0.0001;
const MAX_CHOPS_PER_CURVE: u32 = 10;

/// Matches `SkPathFirstDirection` (`kCW = 0, kCCW = 1, kUnknown = 2`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathFirstDirection {
    CW = 0,
    CCW = 1,
    Unknown = 2,
}

#[inline]
fn tolerance_to_wangs_precision(src_tol: f32) -> f32 {
    debug_assert!(src_tol >= MIN_CURVE_TOL);
    1.0_f32 / src_tol
}

#[inline]
fn max_bezier_vertices(chop_count: u32) -> u32 {
    1u32 << chop_count.min(MAX_CHOPS_PER_CURVE)
}

/// Port of `GrPathUtils::scaleToleranceToSrc`.
pub fn scale_tolerance_to_src(dev_tol: f32, view_m: &Matrix, path_bounds: &Rect) -> f32 {
    let mut stretch = view_m.get_max_scale();

    if stretch < 0.0 {
        for i in 0..4 {
            let mut mat = Matrix::translate(
                if (i % 2) != 0 {
                    path_bounds.left
                } else {
                    path_bounds.right
                },
                if i < 2 {
                    path_bounds.top
                } else {
                    path_bounds.bottom
                },
            );
            mat.post_concat(view_m);
            stretch = cpp_max_f32(stretch, mat.map_radius(1.0));
        }
    }

    let mut src_tol = if stretch <= 0.0 {
        cpp_max_f32(path_bounds.width(), path_bounds.height())
    } else {
        dev_tol / stretch
    };

    if src_tol < MIN_CURVE_TOL {
        src_tol = MIN_CURVE_TOL;
    }
    src_tol
}

/// Port of `GrPathUtils::quadraticPointCount`.
pub fn quadratic_point_count(points: &[Point; 3], tol: f32) -> u32 {
    let log2 = wangs_formula::quadratic_log2(
        tolerance_to_wangs_precision(tol),
        points,
        &wangs_formula::VectorXform::default(),
    );
    max_bezier_vertices(log2 as u32)
}

#[inline]
fn midpoint_f64(a: f32, b: f32) -> f64 {
    0.5_f64 * ((a as f64) + (b as f64))
}

/// Port of `GrPathUtils::generateQuadraticPoints`.
/// Appends generated points to `out` and returns the number of points written.
pub fn generate_quadratic_points(
    p0: Point,
    p1: Point,
    p2: Point,
    tol_sqd: f32,
    out: &mut Vec<Point>,
    points_left: u32,
) -> u32 {
    if points_left < 2 || Point::distance_to_line_segment_between_sqd(p1, p0, p2) < tol_sqd {
        out.push(p2);
        return 1;
    }

    let q0x = midpoint_f64(p0.x, p1.x);
    let q0y = midpoint_f64(p0.y, p1.y);
    let q1x = midpoint_f64(p1.x, p2.x);
    let q1y = midpoint_f64(p1.y, p2.y);
    let q0 = Point::new(q0x as f32, q0y as f32);
    let q1 = Point::new(q1x as f32, q1y as f32);
    // Match GCC 11 -O3 baseline SLP codegen of GrPathUtils::generateQuadraticPoints
    // (which pairs q0.x/q1x_f64 and q0y_f64/q1.y in addpd before cvtpd2ps).
    let r = Point::new(
        (0.5_f64 * ((q0.x as f64) + q1x)) as f32,
        (0.5_f64 * (q0y + (q1.y as f64))) as f32,
    );

    let next_left = points_left >> 1;
    let a = generate_quadratic_points(p0, q0, r, tol_sqd, out, next_left);
    let b = generate_quadratic_points(r, q1, p2, tol_sqd, out, next_left);
    a + b
}

/// Port of `GrPathUtils::cubicPointCount`.
pub fn cubic_point_count(points: &[Point; 4], tol: f32) -> u32 {
    let log2 = wangs_formula::cubic_log2(
        tolerance_to_wangs_precision(tol),
        points,
        &wangs_formula::VectorXform::default(),
    );
    max_bezier_vertices(log2 as u32)
}

/// Port of `GrPathUtils::generateCubicPoints`.
pub fn generate_cubic_points(
    p0: Point,
    p1: Point,
    p2: Point,
    p3: Point,
    tol_sqd: f32,
    out: &mut Vec<Point>,
    points_left: u32,
) -> u32 {
    if points_left < 2
        || (Point::distance_to_line_segment_between_sqd(p1, p0, p3) < tol_sqd
            && Point::distance_to_line_segment_between_sqd(p2, p0, p3) < tol_sqd)
    {
        out.push(p3);
        return 1;
    }

    let q0 = Point::new(float_midpoint(p0.x, p1.x), float_midpoint(p0.y, p1.y));
    let q1 = Point::new(float_midpoint(p1.x, p2.x), float_midpoint(p1.y, p2.y));
    let q2 = Point::new(float_midpoint(p2.x, p3.x), float_midpoint(p2.y, p3.y));

    let r0 = Point::new(float_midpoint(q0.x, q1.x), float_midpoint(q0.y, q1.y));
    let r1 = Point::new(float_midpoint(q1.x, q2.x), float_midpoint(q1.y, q2.y));
    let s = Point::new(float_midpoint(r0.x, r1.x), float_midpoint(r0.y, r1.y));

    let next_left = points_left >> 1;
    let a = generate_cubic_points(p0, q0, r0, s, tol_sqd, out, next_left);
    let b = generate_cubic_points(s, r1, q2, p3, tol_sqd, out, next_left);
    a + b
}

/// Port of `GrPathUtils::QuadUVMatrix::set`.
pub fn quad_uv_matrix_set(q_pts: &[Point; 3]) -> [f32; 6] {
    let x0 = q_pts[0].x as f64;
    let y0 = q_pts[0].y as f64;
    let x1 = q_pts[1].x as f64;
    let y1 = q_pts[1].y as f64;
    let x2 = q_pts[2].x as f64;
    let y2 = q_pts[2].y as f64;

    let a2 = x1 * y2 - x2 * y1;
    let a5 = x2 * y0 - x0 * y2;
    let a8 = x0 * y1 - x1 * y0;
    let det = a2 + a5 + a8;

    let mut m = [0.0_f32; 6];
    if !det.is_finite()
        || scalar_nearly_zero(det as f32, SK_SCALAR_NEARLY_ZERO * SK_SCALAR_NEARLY_ZERO)
    {
        let mut max_d = Point::distance_to_sqd(q_pts[0], q_pts[1]);
        let mut max_edge = 0usize;
        let mut d = Point::distance_to_sqd(q_pts[1], q_pts[2]);
        if d > max_d {
            max_d = d;
            max_edge = 1;
        }
        d = Point::distance_to_sqd(q_pts[2], q_pts[0]);
        if d > max_d {
            max_d = d;
            max_edge = 2;
        }
        if max_d > 0.0 {
            let line_vec = make_orthog(q_pts[(max_edge + 1) % 3] - q_pts[max_edge], false);
            m[0] = 0.0;
            m[1] = 0.0;
            m[2] = 0.0;
            m[3] = line_vec.x;
            m[4] = line_vec.y;
            m[5] = -line_vec.dot(q_pts[max_edge]);
        } else {
            m[0] = 0.0;
            m[1] = 0.0;
            m[2] = 100.0;
            m[3] = 0.0;
            m[4] = 0.0;
            m[5] = 100.0;
        }
    } else {
        let scale = 1.0_f64 / det;
        let a3 = y2 - y0;
        let a4 = x0 - x2;
        let a6 = y0 - y1;
        let a7 = x1 - x0;

        m[0] = ((0.5 * a3 + a6) * scale) as f32;
        m[1] = ((0.5 * a4 + a7) * scale) as f32;
        m[2] = ((0.5 * a5 + a8) * scale) as f32;
        m[3] = (a6 * scale) as f32;
        m[4] = (a7 * scale) as f32;
        m[5] = (a8 * scale) as f32;
    }
    m
}

/// Port of `GrPathUtils::getConicKLM`. Returns the 9 matrix entries in row-major order.
pub fn get_conic_klm(p: &[Point; 3], weight: f32) -> [f32; 9] {
    let w2 = 2.0_f32 * weight;
    let mut klm = [0.0_f32; 9];

    klm[0] = p[2].y - p[0].y;
    klm[1] = p[0].x - p[2].x;
    klm[2] = p[2].x * p[0].y - p[0].x * p[2].y;

    klm[3] = w2 * (p[1].y - p[0].y);
    klm[4] = w2 * (p[0].x - p[1].x);
    klm[5] = w2 * (p[1].x * p[0].y - p[0].x * p[1].y);

    klm[6] = w2 * (p[2].y - p[1].y);
    klm[7] = w2 * (p[1].x - p[2].x);
    klm[8] = w2 * (p[2].x * p[1].y - p[1].x * p[2].y);

    let mut scale = 0.0_f32;
    for &v in &klm {
        scale = cpp_max_f32(scale, v.abs());
    }
    debug_assert!(scale > 0.0);
    scale = 10.0_f32 / scale;
    for v in &mut klm {
        *v *= scale;
    }
    klm
}

fn is_point_within_cubic_tangents(
    a: Point,
    ab: Point,
    dc: Point,
    d: Point,
    dir: PathFirstDirection,
    p: Point,
) -> bool {
    let ap = p - a;
    let ap_x_ab = ap.cross(ab);
    if dir == PathFirstDirection::CW {
        if ap_x_ab > 0.0 {
            return false;
        }
    } else {
        debug_assert!(dir == PathFirstDirection::CCW);
        if ap_x_ab < 0.0 {
            return false;
        }
    }

    let dp = p - d;
    let dp_x_dc = dp.cross(dc);
    if dir == PathFirstDirection::CW {
        if dp_x_dc < 0.0 {
            return false;
        }
    } else {
        debug_assert!(dir == PathFirstDirection::CCW);
        if dp_x_dc > 0.0 {
            return false;
        }
    }
    true
}

fn convert_noninflect_cubic_to_quads(
    p: &[Point; 4],
    tolerance_sqd: f32,
    quads: &mut Vec<Point>,
    sublevel: i32,
    preserve_first_tangent: bool,
    preserve_last_tangent: bool,
) {
    let mut ab = p[1] - p[0];
    let mut dc = p[2] - p[3];

    if ab.length_sqd() < SK_SCALAR_NEARLY_ZERO {
        if dc.length_sqd() < SK_SCALAR_NEARLY_ZERO {
            quads.push(p[0]);
            quads.push(p[0]);
            quads.push(p[3]);
            return;
        }
        ab = p[2] - p[0];
    }
    if dc.length_sqd() < SK_SCALAR_NEARLY_ZERO {
        dc = p[1] - p[3];
    }

    const LENGTH_SCALE: f32 = 3.0_f32 / 2.0_f32;
    const MAX_SUBDIVS: i32 = 10;

    ab = ab.scale(LENGTH_SCALE);
    dc = dc.scale(LENGTH_SCALE);

    let c0 = p[0] + ab;
    let c1 = p[3] + dc;

    let d_sqd = if sublevel > MAX_SUBDIVS {
        0.0
    } else {
        Point::distance_to_sqd(c0, c1)
    };
    if d_sqd < tolerance_sqd {
        let new_c = if preserve_first_tangent == preserve_last_tangent {
            (c0 + c1) * 0.5_f32
        } else if preserve_first_tangent {
            c0
        } else {
            c1
        };
        quads.push(p[0]);
        quads.push(new_c);
        quads.push(p[3]);
        return;
    }

    let mut chopped_pts = [Point::ZERO; 7];
    chop_cubic_at_half(p, &mut chopped_pts);
    let left: [Point; 4] = [chopped_pts[0], chopped_pts[1], chopped_pts[2], chopped_pts[3]];
    let right: [Point; 4] = [chopped_pts[3], chopped_pts[4], chopped_pts[5], chopped_pts[6]];
    convert_noninflect_cubic_to_quads(
        &left,
        tolerance_sqd,
        quads,
        sublevel + 1,
        preserve_first_tangent,
        false,
    );
    convert_noninflect_cubic_to_quads(
        &right,
        tolerance_sqd,
        quads,
        sublevel + 1,
        false,
        preserve_last_tangent,
    );
}

fn convert_noninflect_cubic_to_quads_with_constraint(
    p: &[Point; 4],
    tolerance_sqd: f32,
    dir: PathFirstDirection,
    quads: &mut Vec<Point>,
    sublevel: i32,
) {
    let mut ab = p[1] - p[0];
    let mut dc = p[2] - p[3];

    if ab.length_sqd() < SK_SCALAR_NEARLY_ZERO {
        if dc.length_sqd() < SK_SCALAR_NEARLY_ZERO {
            quads.push(p[0]);
            quads.push(p[0]);
            quads.push(p[3]);
            return;
        }
        ab = p[2] - p[0];
    }
    if dc.length_sqd() < SK_SCALAR_NEARLY_ZERO {
        dc = p[1] - p[3];
    }

    let da = p[0] - p[3];
    let mut do_quads =
        dc.length_sqd() < SK_SCALAR_NEARLY_ZERO || ab.length_sqd() < SK_SCALAR_NEARLY_ZERO;
    if !do_quads {
        let mut inv_da_length_sqd = da.length_sqd();
        if inv_da_length_sqd > SK_SCALAR_NEARLY_ZERO {
            inv_da_length_sqd = 1.0_f32 / inv_da_length_sqd;
            let det_ab = ab.cross(da);
            let det_ab_sqd = det_ab * det_ab;
            let det_dc = dc.cross(da);
            let det_dc_sqd = det_dc * det_dc;
            if det_ab_sqd * inv_da_length_sqd < tolerance_sqd
                && det_dc_sqd * inv_da_length_sqd < tolerance_sqd
            {
                do_quads = true;
            }
        }
    }
    if do_quads {
        let b = p[0] + ab;
        let c = p[3] + dc;
        let mid = (b + c).scale(0.5_f32);
        if da.dot(dc) < 0.0 || ab.dot(da) > 0.0 {
            quads.push(p[0]);
            quads.push(b);
            quads.push(mid);
            quads.push(mid);
            quads.push(c);
            quads.push(p[3]);
        } else {
            quads.push(p[0]);
            quads.push(mid);
            quads.push(p[3]);
        }
        return;
    }

    const LENGTH_SCALE: f32 = 3.0_f32 / 2.0_f32;
    const MAX_SUBDIVS: i32 = 10;

    ab = ab.scale(LENGTH_SCALE);
    dc = dc.scale(LENGTH_SCALE);

    let c0 = p[0] + ab;
    let c1 = p[3] + dc;

    let d_sqd = if sublevel > MAX_SUBDIVS {
        0.0
    } else {
        Point::distance_to_sqd(c0, c1)
    };
    if d_sqd < tolerance_sqd {
        let mut c_avg = (c0 + c1) * 0.5_f32;
        let mut subdivide = false;

        if !is_point_within_cubic_tangents(p[0], ab, dc, p[3], dir, c_avg) {
            ab = make_orthog(ab, false); // SkPointPriv::MakeOrthog default is kLeft_Side
            let z0 = -ab.dot(p[0]);
            dc = make_orthog(dc, false);
            let z1 = -dc.dot(p[3]);
            c_avg.x = ab.y * z1 - z0 * dc.y;
            c_avg.y = z0 * dc.x - ab.x * z1;
            let z = ab.x * dc.y - ab.y * dc.x;
            let inv_z = 1.0_f32 / z;
            c_avg.x *= inv_z;
            c_avg.y *= inv_z;
            if sublevel <= MAX_SUBDIVS {
                let d0_sqd = Point::distance_to_sqd(c0, c_avg);
                let d1_sqd = Point::distance_to_sqd(c1, c_avg);
                let d0d1 = (d0_sqd * d1_sqd).sqrt();
                subdivide = 2.0_f32 * d0d1 + d0_sqd + d1_sqd > tolerance_sqd;
            }
        }
        if !subdivide {
            quads.push(p[0]);
            quads.push(c_avg);
            quads.push(p[3]);
            return;
        }
    }

    let mut chopped_pts = [Point::ZERO; 7];
    chop_cubic_at_half(p, &mut chopped_pts);
    let left: [Point; 4] = [chopped_pts[0], chopped_pts[1], chopped_pts[2], chopped_pts[3]];
    let right: [Point; 4] = [chopped_pts[3], chopped_pts[4], chopped_pts[5], chopped_pts[6]];
    convert_noninflect_cubic_to_quads_with_constraint(&left, tolerance_sqd, dir, quads, sublevel + 1);
    convert_noninflect_cubic_to_quads_with_constraint(&right, tolerance_sqd, dir, quads, sublevel + 1);
}

/// Port of `GrPathUtils::convertCubicToQuads`.
pub fn convert_cubic_to_quads(p: &[Point; 4], tol_scale: f32, quads: &mut Vec<Point>) {
    if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() || !p[3].is_finite() {
        return;
    }
    if !tol_scale.is_finite() {
        return;
    }
    let mut chopped = [Point::ZERO; 10];
    let count = chop_cubic_at_inflections(p, Some(&mut chopped));
    let tol_sqd = tol_scale * tol_scale;

    for i in 0..(count as usize) {
        let base = 3 * i;
        let cubic = [
            chopped[base],
            chopped[base + 1],
            chopped[base + 2],
            chopped[base + 3],
        ];
        convert_noninflect_cubic_to_quads(&cubic, tol_sqd, quads, 0, true, true);
    }
}

/// Port of `GrPathUtils::convertCubicToQuadsConstrainToTangents`.
pub fn convert_cubic_to_quads_constrain_to_tangents(
    p: &[Point; 4],
    tol_scale: f32,
    dir: PathFirstDirection,
    quads: &mut Vec<Point>,
) {
    if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() || !p[3].is_finite() {
        return;
    }
    if !tol_scale.is_finite() {
        return;
    }
    let mut chopped = [Point::ZERO; 10];
    let count = chop_cubic_at_inflections(p, Some(&mut chopped));
    let tol_sqd = tol_scale * tol_scale;

    for i in 0..(count as usize) {
        let base = 3 * i;
        let cubic = [
            chopped[base],
            chopped[base + 1],
            chopped[base + 2],
            chopped[base + 3],
        ];
        convert_noninflect_cubic_to_quads_with_constraint(&cubic, tol_sqd, dir, quads, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scale_tolerance_to_src() {
        let id = Matrix::identity();
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(scale_tolerance_to_src(0.25, &id, &bounds), 0.25);

        let scale2 = Matrix::scale_translate(2.0, 2.0, 0.0, 0.0);
        assert!((scale_tolerance_to_src(0.25, &scale2, &bounds) - 0.125).abs() < 1e-6);

        // Very large scale clamps to MIN_CURVE_TOL
        let huge = Matrix::scale_translate(100000.0, 100000.0, 0.0, 0.0);
        assert_eq!(scale_tolerance_to_src(0.25, &huge, &bounds), MIN_CURVE_TOL);

        // Degenerate zero scale uses max(width, height)
        let zero = Matrix::scale_translate(0.0, 0.0, 0.0, 0.0);
        assert_eq!(scale_tolerance_to_src(0.25, &zero, &bounds), 100.0);
    }

    #[test]
    fn test_quad_and_cubic_point_generation() {
        let q = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 100.0),
            Point::new(100.0, 0.0),
        ];
        let max_q = quadratic_point_count(&q, 0.25);
        assert!(max_q >= 2 && max_q <= MAX_POINTS_PER_CURVE && max_q.is_power_of_two());
        let mut pts = Vec::new();
        let n = generate_quadratic_points(q[0], q[1], q[2], 0.25 * 0.25, &mut pts, max_q);
        assert_eq!(n as usize, pts.len());
        assert_eq!(*pts.last().unwrap(), q[2]);

        let c = [
            Point::new(0.0, 0.0),
            Point::new(30.0, 100.0),
            Point::new(70.0, -50.0),
            Point::new(100.0, 0.0),
        ];
        let max_c = cubic_point_count(&c, 0.25);
        assert!(max_c >= 2 && max_c <= MAX_POINTS_PER_CURVE && max_c.is_power_of_two());
        let mut cpts = Vec::new();
        let cn = generate_cubic_points(c[0], c[1], c[2], c[3], 0.25 * 0.25, &mut cpts, max_c);
        assert_eq!(cn as usize, cpts.len());
        assert_eq!(*cpts.last().unwrap(), c[3]);
    }

    #[test]
    fn test_quad_uv_matrix_and_conic_klm() {
        let q = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(100.0, 100.0),
        ];
        let m = quad_uv_matrix_set(&q);
        // Check mapping of control points to (0,0), (0.5,0), (1,1)
        let eval = |p: Point| {
            (
                m[0] * p.x + m[1] * p.y + m[2],
                m[3] * p.x + m[4] * p.y + m[5],
            )
        };
        let (u0, v0) = eval(q[0]);
        let (u1, v1) = eval(q[1]);
        let (u2, v2) = eval(q[2]);
        assert!(u0.abs() < 1e-5 && v0.abs() < 1e-5);
        assert!((u1 - 0.5).abs() < 1e-5 && v1.abs() < 1e-5);
        assert!((u2 - 1.0).abs() < 1e-5 && (v2 - 1.0).abs() < 1e-5);

        // Degenerate point case
        let deg = [Point::new(1.0, 2.0); 3];
        let dm = quad_uv_matrix_set(&deg);
        assert_eq!(dm, [0.0, 0.0, 100.0, 0.0, 0.0, 100.0]);

        // Conic KLM: max abs coeff is scaled to 10.0, and k^2 - l*m == 0 at p0 and p2
        let klm = get_conic_klm(&q, 0.70710678);
        let max_abs = klm.iter().map(|v| v.abs()).fold(0.0_f32, cpp_max_f32);
        assert!((max_abs - 10.0).abs() < 1e-5);
        for &pt in &[q[0], q[2]] {
            let k = klm[0] * pt.x + klm[1] * pt.y + klm[2];
            let l = klm[3] * pt.x + klm[4] * pt.y + klm[5];
            let mv = klm[6] * pt.x + klm[7] * pt.y + klm[8];
            assert!((k * k - l * mv).abs() < 1e-3);
        }
    }

    #[test]
    fn test_convert_cubic_to_quads() {
        let cubic = [
            Point::new(0.0, 0.0),
            Point::new(0.0, 50.0),
            Point::new(50.0, 100.0),
            Point::new(100.0, 100.0),
        ];
        let mut quads = Vec::new();
        convert_cubic_to_quads(&cubic, 0.25, &mut quads);
        assert!(!quads.is_empty() && quads.len() % 3 == 0);
        assert_eq!(quads[0], cubic[0]);
        assert_eq!(*quads.last().unwrap(), cubic[3]);

        let mut constrained = Vec::new();
        convert_cubic_to_quads_constrain_to_tangents(
            &cubic,
            0.25,
            PathFirstDirection::CW,
            &mut constrained,
        );
        assert!(!constrained.is_empty() && constrained.len() % 3 == 0);
        assert_eq!(constrained[0], cubic[0]);
        assert_eq!(*constrained.last().unwrap(), cubic[3]);
    }
}
