//! Safe Rust port of `src/gpu/tessellate/Tessellation.cpp`, `Tessellation.h`,
//! `CullTest.h`, and `WangsFormula.h`.

use skia_rs_geometry::geometry::{chop_cubic_at_half, chop_quad_at_half, Conic};
use skia_rs_geometry::matrix::{MSCALE_X, MSCALE_Y, MSKEW_X, MSKEW_Y, MTRANS_X, MTRANS_Y};
use skia_rs_geometry::{cpp_max_f32, cpp_min_f32, Matrix, Point, Rect};

pub const PRECISION: f32 = 4.0;
pub const MAX_RESOLVE_LEVEL: i32 = 5;
pub const MAX_PARAMETRIC_SEGMENTS: i32 = 1 << MAX_RESOLVE_LEVEL;
pub const MAX_PARAMETRIC_SEGMENTS_P2: i32 = MAX_PARAMETRIC_SEGMENTS * MAX_PARAMETRIC_SEGMENTS;
pub const MAX_PARAMETRIC_SEGMENTS_P4: i32 =
    MAX_PARAMETRIC_SEGMENTS_P2 * MAX_PARAMETRIC_SEGMENTS_P2;

pub const MAX_SEGMENTS_PER_CURVE: f32 = 1024.0;
pub const MAX_SEGMENTS_PER_CURVE_P2: f32 = MAX_SEGMENTS_PER_CURVE * MAX_SEGMENTS_PER_CURVE;
pub const MAX_SEGMENTS_PER_CURVE_P4: f32 = MAX_SEGMENTS_PER_CURVE_P2 * MAX_SEGMENTS_PER_CURVE_P2;

pub const MAX_CHOPS_PER_CURVE: i32 = 128 * 6 * 6;

#[inline]
pub const fn num_curve_triangles_at_resolve_level(resolve_level: i32) -> i32 {
    (1 << resolve_level) - 1
}

#[inline]
pub fn conic_has_cusp(p: [Point; 3]) -> bool {
    let ax = p[1].x - p[0].x;
    let ay = p[1].y - p[0].y;
    let bx = p[2].x - p[1].x;
    let by = p[2].y - p[1].y;
    let cross = ax * by - ay * bx;
    let dot = ax * bx + ay * by;
    cross == 0.0 && dot < 0.0
}

#[inline]
pub fn calc_num_radial_segments_per_radian(approx_dev_stroke_radius: f32) -> f32 {
    let cos_theta = 1.0_f32 - (1.0_f32 / PRECISION) / approx_dev_stroke_radius;
    0.5_f32 / cpp_max_f32(cos_theta, -1.0_f32).acos()
}

// ============================================================================
// CullTest (exact port of `src/gpu/tessellate/CullTest.h`)
// ============================================================================

#[derive(Copy, Clone, Debug)]
pub struct CullTest {
    mat_x: [f32; 4],
    mat_y: [f32; 4],
    cull_bounds: [f32; 4],
}

impl CullTest {
    pub fn new(dev_cull_bounds: Rect, m: &Matrix) -> Self {
        let sx = m.mat[MSCALE_X];
        let ky = m.mat[MSKEW_Y];
        let kx = m.mat[MSKEW_X];
        let sy = m.mat[MSCALE_Y];
        let tx = m.mat[MTRANS_X];
        let ty = m.mat[MTRANS_Y];
        Self {
            mat_x: [sx, ky, -sx, -ky],
            mat_y: [kx, sy, -kx, -sy],
            cull_bounds: [
                dev_cull_bounds.left - tx,
                dev_cull_bounds.top - ty,
                tx - dev_cull_bounds.right,
                ty - dev_cull_bounds.bottom,
            ],
        }
    }

    #[inline]
    fn xform(&self, p: Point) -> [f32; 4] {
        [
            self.mat_x[0] * p.x + self.mat_y[0] * p.y,
            self.mat_x[1] * p.x + self.mat_y[1] * p.y,
            self.mat_x[2] * p.x + self.mat_y[2] * p.y,
            self.mat_x[3] * p.x + self.mat_y[3] * p.y,
        ]
    }

    #[inline]
    fn max4(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
        // Matches skvx::max: if (b > a) b else a (or NaN handling: b < a ? a : b -> max)
        [
            if a[0] < b[0] { b[0] } else { a[0] },
            if a[1] < b[1] { b[1] } else { a[1] },
            if a[2] < b[2] { b[2] } else { a[2] },
            if a[3] < b[3] { b[3] } else { a[3] },
        ]
    }

    #[inline]
    fn all_less(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[0] && a[1] < b[1] && a[2] < b[2] && a[3] < b[3]
    }

    #[inline]
    pub fn is_visible(&self, p: Point) -> bool {
        Self::all_less(self.cull_bounds, self.xform(p))
    }

    #[inline]
    pub fn are_visible3(&self, p: &[Point; 3]) -> bool {
        let mut val0 = self.xform(p[0]);
        let val1 = self.xform(p[1]);
        let val2 = self.xform(p[2]);
        val0 = Self::max4(val0, val1);
        val0 = Self::max4(val0, val2);
        Self::all_less(self.cull_bounds, val0)
    }

    #[inline]
    pub fn are_visible4(&self, p: &[Point; 4]) -> bool {
        let mut val0 = self.xform(p[0]);
        let val1 = self.xform(p[1]);
        let mut val2 = self.xform(p[2]);
        let val3 = self.xform(p[3]);
        val0 = Self::max4(val0, val1);
        val2 = Self::max4(val2, val3);
        val0 = Self::max4(val0, val2);
        Self::all_less(self.cull_bounds, val0)
    }
}

// ============================================================================
// Wang's Formula (exact port of `src/gpu/tessellate/WangsFormula.h`)
// ============================================================================

pub mod wangs_formula {
    use super::*;

    #[inline]
    pub const fn length_term<const DEGREE: i32>(precision: f32) -> f32 {
        ((DEGREE * (DEGREE - 1)) as f32 / 8.0_f32) * precision
    }

    #[inline]
    pub const fn length_term_p2<const DEGREE: i32>(precision: f32) -> f32 {
        let d = DEGREE as f32;
        let dm1 = (DEGREE - 1) as f32;
        ((d * d) * (dm1 * dm1) / 64.0_f32) * (precision * precision)
    }

    #[inline]
    pub fn root4(x: f32) -> f32 {
        x.sqrt().sqrt()
    }

    #[inline]
    pub fn nextlog2(x: f32) -> i32 {
        if x <= 1.0_f32 {
            return 0;
        }
        const DIGITS_AFTER_BINARY_POINT: u32 = 23;
        let mut bits = x.to_bits();
        bits = bits.wrapping_add((1u32 << DIGITS_AFTER_BINARY_POINT) - 1);
        let exp = (((bits >> DIGITS_AFTER_BINARY_POINT) & 0xFF) as i32) - 127;
        exp.max(0)
    }

    #[inline]
    pub fn nextlog4(x: f32) -> i32 {
        (nextlog2(x) + 1) >> 1
    }

    #[inline]
    pub fn nextlog16(x: f32) -> i32 {
        (nextlog2(x) + 3) >> 2
    }

    #[inline]
    pub fn nextlog64(x: f32) -> i32 {
        (nextlog2(x) + 5) / 6
    }

    #[derive(Copy, Clone, Debug)]
    pub struct VectorXform {
        c0: [f32; 2],
        c1: [f32; 2],
    }

    impl Default for VectorXform {
        fn default() -> Self {
            Self {
                c0: [1.0, 0.0],
                c1: [0.0, 1.0],
            }
        }
    }

    impl VectorXform {
        #[inline]
        pub fn from_matrix(m: &Matrix) -> Self {
            Self {
                c0: [m.mat[MSCALE_X], m.mat[MSKEW_Y]],
                c1: [m.mat[MSKEW_X], m.mat[MSCALE_Y]],
            }
        }

        #[inline]
        pub fn apply2(&self, v: [f32; 2]) -> [f32; 2] {
            [
                self.c0[0] * v[0] + self.c1[0] * v[1],
                self.c0[1] * v[0] + self.c1[1] * v[1],
            ]
        }

        #[inline]
        pub fn apply4(&self, v: [f32; 4]) -> [f32; 4] {
            [
                self.c0[0] * v[0] + self.c1[0] * v[1],
                self.c0[1] * v[0] + self.c1[1] * v[1],
                self.c0[0] * v[2] + self.c1[0] * v[3],
                self.c0[1] * v[2] + self.c1[1] * v[3],
            ]
        }
    }

    #[inline]
    pub fn quadratic_p4(precision: f32, pts: &[Point; 3], xform: &VectorXform) -> f32 {
        let v = [
            -2.0_f32 * pts[1].x + pts[0].x + pts[2].x,
            -2.0_f32 * pts[1].y + pts[0].y + pts[2].y,
        ];
        let v = xform.apply2(v);
        let vv = [v[0] * v[0], v[1] * v[1]];
        (vv[0] + vv[1]) * length_term_p2::<2>(precision)
    }

    #[inline]
    pub fn quadratic(precision: f32, pts: &[Point; 3], xform: &VectorXform) -> f32 {
        root4(quadratic_p4(precision, pts, xform))
    }

    #[inline]
    pub fn quadratic_log2(precision: f32, pts: &[Point; 3], xform: &VectorXform) -> i32 {
        nextlog16(quadratic_p4(precision, pts, xform))
    }

    #[inline]
    pub fn cubic_p4(precision: f32, pts: &[Point; 4], xform: &VectorXform) -> f32 {
        let v = [
            -2.0_f32 * pts[1].x + pts[0].x + pts[2].x,
            -2.0_f32 * pts[1].y + pts[0].y + pts[2].y,
            -2.0_f32 * pts[2].x + pts[1].x + pts[3].x,
            -2.0_f32 * pts[2].y + pts[1].y + pts[3].y,
        ];
        let v = xform.apply4(v);
        let vv = [v[0] * v[0], v[1] * v[1], v[2] * v[2], v[3] * v[3]];
        cpp_max_f32(vv[0] + vv[1], vv[2] + vv[3]) * length_term_p2::<3>(precision)
    }

    #[inline]
    pub fn cubic(precision: f32, pts: &[Point; 4], xform: &VectorXform) -> f32 {
        root4(cubic_p4(precision, pts, xform))
    }

    #[inline]
    pub fn cubic_log2(precision: f32, pts: &[Point; 4], xform: &VectorXform) -> i32 {
        nextlog16(cubic_p4(precision, pts, xform))
    }

    #[inline]
    pub fn worst_case_cubic_p4(precision: f32, dev_width: f32, dev_height: f32) -> f32 {
        let kk = length_term_p2::<3>(precision);
        4.0_f32 * kk * (dev_width * dev_width + dev_height * dev_height)
    }

    #[inline]
    pub fn worst_case_cubic(precision: f32, dev_width: f32, dev_height: f32) -> f32 {
        root4(worst_case_cubic_p4(precision, dev_width, dev_height))
    }

    #[inline]
    pub fn worst_case_cubic_log2(precision: f32, dev_width: f32, dev_height: f32) -> i32 {
        nextlog16(worst_case_cubic_p4(precision, dev_width, dev_height))
    }

    #[inline]
    pub fn conic_p2(precision: f32, pts: &[Point; 3], w: f32, xform: &VectorXform) -> f32 {
        let mut p0 = xform.apply2([pts[0].x, pts[0].y]);
        let mut p1 = xform.apply2([pts[1].x, pts[1].y]);
        let mut p2 = xform.apply2([pts[2].x, pts[2].y]);

        let min_x = cpp_min_f32(cpp_min_f32(p0[0], p1[0]), p2[0]);
        let min_y = cpp_min_f32(cpp_min_f32(p0[1], p1[1]), p2[1]);
        let max_x = cpp_max_f32(cpp_max_f32(p0[0], p1[0]), p2[0]);
        let max_y = cpp_max_f32(cpp_max_f32(p0[1], p1[1]), p2[1]);
        let c = [0.5_f32 * (min_x + max_x), 0.5_f32 * (min_y + max_y)];

        p0[0] -= c[0];
        p0[1] -= c[1];
        p1[0] -= c[0];
        p1[1] -= c[1];
        p2[0] -= c[0];
        p2[1] -= c[1];

        let d0 = p0[0] * p0[0] + p0[1] * p0[1];
        let d1 = p1[0] * p1[0] + p1[1] * p1[1];
        let d2 = p2[0] * p2[0] + p2[1] * p2[1];
        let max_len = cpp_max_f32(d0, cpp_max_f32(d1, d2)).sqrt();

        let dp = [
            -2.0_f32 * w * p1[0] + p0[0] + p2[0],
            -2.0_f32 * w * p1[1] + p0[1] + p2[1],
        ];
        let dw = (-2.0_f32 * w + 2.0_f32).abs();

        let rp_minus_1 = cpp_max_f32(0.0_f32, max_len * precision - 1.0_f32);
        let numer = (dp[0] * dp[0] + dp[1] * dp[1]).sqrt() * precision + rp_minus_1 * dw;
        let denom = 4.0_f32 * cpp_min_f32(w, 1.0_f32);
        numer / denom
    }

    #[inline]
    pub fn conic(precision: f32, pts: &[Point; 3], w: f32, xform: &VectorXform) -> f32 {
        conic_p2(precision, pts, w, xform).sqrt()
    }

    #[inline]
    pub fn conic_log2(precision: f32, pts: &[Point; 3], w: f32, xform: &VectorXform) -> i32 {
        nextlog4(conic_p2(precision, pts, w, xform))
    }
}

// ============================================================================
// PreChopPathCurves (exact port of `PathChopper` in `Tessellation.cpp`)
// ============================================================================

/// Verb code matching `SkPathVerb` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChopVerb {
    Move = 0,
    Line = 1,
    Quad = 2,
    Conic = 3,
    Cubic = 4,
    Close = 5,
}

impl ChopVerb {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Move),
            1 => Some(Self::Line),
            2 => Some(Self::Quad),
            3 => Some(Self::Conic),
            4 => Some(Self::Cubic),
            5 => Some(Self::Close),
            _ => None,
        }
    }
}

/// Output verb stream emitted by [`PathChopper`] (matches `SkPathBuilder` calls).
#[derive(Clone, Debug, Default)]
pub struct ChoppedPath {
    pub verbs: Vec<u8>,
    pub pts: Vec<Point>,
    pub weights: Vec<f32>,
}

pub struct PathChopper {
    tessellation_precision: f32,
    cull_test: CullTest,
    vector_xform: wangs_formula::VectorXform,
    out: ChoppedPath,
    point_stack: Vec<Point>,
    weight_stack: Vec<f32>,
}

impl PathChopper {
    pub fn new(tessellation_precision: f32, matrix: &Matrix, viewport: Rect) -> Self {
        Self {
            tessellation_precision,
            cull_test: CullTest::new(viewport, matrix),
            vector_xform: wangs_formula::VectorXform::from_matrix(matrix),
            out: ChoppedPath::default(),
            point_stack: Vec::with_capacity(16),
            weight_stack: Vec::with_capacity(4),
        }
    }

    pub fn move_to(&mut self, p: Point) {
        self.out.verbs.push(ChopVerb::Move as u8);
        self.out.pts.push(p);
    }

    pub fn line_to(&mut self, p1: Point) {
        self.out.verbs.push(ChopVerb::Line as u8);
        self.out.pts.push(p1);
    }

    pub fn close(&mut self) {
        self.out.verbs.push(ChopVerb::Close as u8);
    }

    pub fn quad_to(&mut self, quad: [Point; 3]) {
        debug_assert!(self.point_stack.is_empty());
        self.point_stack.extend_from_slice(&quad);
        let mut num_chops = 0i32;
        while !self.point_stack.is_empty() {
            let len = self.point_stack.len();
            let p = [
                self.point_stack[len - 3],
                self.point_stack[len - 2],
                self.point_stack[len - 1],
            ];
            if !self.cull_test.are_visible3(&p) {
                self.line_to(p[2]);
            } else {
                let n4 = wangs_formula::quadratic_p4(
                    self.tessellation_precision,
                    &p,
                    &self.vector_xform,
                );
                if n4 > MAX_SEGMENTS_PER_CURVE_P4 && num_chops < MAX_CHOPS_PER_CURVE {
                    let mut chops = [Point::default(); 5];
                    chop_quad_at_half(&p, &mut chops);
                    self.point_stack.truncate(len - 3);
                    self.point_stack.extend_from_slice(&chops[2..5]);
                    self.point_stack.extend_from_slice(&chops[0..3]);
                    num_chops += 1;
                    continue;
                }
                self.out.verbs.push(ChopVerb::Quad as u8);
                self.out.pts.push(p[1]);
                self.out.pts.push(p[2]);
            }
            self.point_stack.truncate(len - 3);
        }
    }

    pub fn conic_to(&mut self, conic: [Point; 3], weight: f32) {
        debug_assert!(self.point_stack.is_empty());
        debug_assert!(self.weight_stack.is_empty());
        self.point_stack.extend_from_slice(&conic);
        self.weight_stack.push(weight);
        let mut num_chops = 0i32;
        while !self.point_stack.is_empty() {
            let len = self.point_stack.len();
            let p = [
                self.point_stack[len - 3],
                self.point_stack[len - 2],
                self.point_stack[len - 1],
            ];
            let w = *self.weight_stack.last().unwrap();
            if !self.cull_test.are_visible3(&p) {
                self.line_to(p[2]);
            } else {
                let n2 = wangs_formula::conic_p2(
                    self.tessellation_precision,
                    &p,
                    w,
                    &self.vector_xform,
                );
                if n2 > MAX_SEGMENTS_PER_CURVE_P2 && num_chops < MAX_CHOPS_PER_CURVE {
                    let mut chops = [Conic::default(); 2];
                    if !(Conic { pts: p, w }).chop_at(0.5_f32, &mut chops) {
                        self.line_to(p[2]);
                        self.point_stack.truncate(len - 3);
                        self.weight_stack.pop();
                        continue;
                    }
                    self.point_stack.truncate(len - 3);
                    self.weight_stack.pop();
                    self.point_stack.extend_from_slice(&chops[1].pts);
                    self.weight_stack.push(chops[1].w);
                    self.point_stack.extend_from_slice(&chops[0].pts);
                    self.weight_stack.push(chops[0].w);
                    num_chops += 1;
                    continue;
                }
                self.out.verbs.push(ChopVerb::Conic as u8);
                self.out.pts.push(p[1]);
                self.out.pts.push(p[2]);
                self.out.weights.push(w);
            }
            self.point_stack.truncate(len - 3);
            self.weight_stack.pop();
        }
        debug_assert!(self.weight_stack.is_empty());
    }

    pub fn cubic_to(&mut self, cubic: [Point; 4]) {
        debug_assert!(self.point_stack.is_empty());
        self.point_stack.extend_from_slice(&cubic);
        let mut num_chops = 0i32;
        while !self.point_stack.is_empty() {
            let len = self.point_stack.len();
            let p = [
                self.point_stack[len - 4],
                self.point_stack[len - 3],
                self.point_stack[len - 2],
                self.point_stack[len - 1],
            ];
            if !self.cull_test.are_visible4(&p) {
                self.line_to(p[3]);
            } else {
                let n4 = wangs_formula::cubic_p4(
                    self.tessellation_precision,
                    &p,
                    &self.vector_xform,
                );
                if n4 > MAX_SEGMENTS_PER_CURVE_P4 && num_chops < MAX_CHOPS_PER_CURVE {
                    let mut chops = [Point::default(); 7];
                    chop_cubic_at_half(&p, &mut chops);
                    self.point_stack.truncate(len - 4);
                    self.point_stack.extend_from_slice(&chops[3..7]);
                    self.point_stack.extend_from_slice(&chops[0..4]);
                    num_chops += 1;
                    continue;
                }
                self.out.verbs.push(ChopVerb::Cubic as u8);
                self.out.pts.push(p[1]);
                self.out.pts.push(p[2]);
                self.out.pts.push(p[3]);
            }
            self.point_stack.truncate(len - 4);
        }
    }

    pub fn finish(self) -> ChoppedPath {
        self.out
    }
}

/// Pre-chops a flattened `SkPathPriv::Iterate` stream where each verb provides its full
/// control-point array (`Move`: 1, `Line`: 2, `Quad`: 3, `Conic`: 3 + 1 weight, `Cubic`: 4,
/// `Close`: 0).
pub fn pre_chop_path_curves(
    tessellation_precision: f32,
    in_verbs: &[u8],
    in_pts: &[Point],
    in_weights: &[f32],
    matrix: &Matrix,
    viewport: Rect,
) -> ChoppedPath {
    let mut chopper = PathChopper::new(tessellation_precision, matrix, viewport);
    let mut pi = 0usize;
    let mut wi = 0usize;
    for &vb in in_verbs {
        match ChopVerb::from_u8(vb) {
            Some(ChopVerb::Move) => {
                chopper.move_to(in_pts[pi]);
                pi += 1;
            }
            Some(ChopVerb::Line) => {
                chopper.line_to(in_pts[pi + 1]);
                pi += 2;
            }
            Some(ChopVerb::Quad) => {
                chopper.quad_to([in_pts[pi], in_pts[pi + 1], in_pts[pi + 2]]);
                pi += 3;
            }
            Some(ChopVerb::Conic) => {
                chopper.conic_to([in_pts[pi], in_pts[pi + 1], in_pts[pi + 2]], in_weights[wi]);
                pi += 3;
                wi += 1;
            }
            Some(ChopVerb::Cubic) => {
                chopper.cubic_to([
                    in_pts[pi],
                    in_pts[pi + 1],
                    in_pts[pi + 2],
                    in_pts[pi + 3],
                ]);
                pi += 4;
            }
            Some(ChopVerb::Close) => {
                chopper.close();
            }
            None => {}
        }
    }
    chopper.finish()
}

// ============================================================================
// FindCubicConvex180Chops (exact port of `Tessellation.cpp`)
// ============================================================================

#[inline]
fn cross2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

#[inline]
fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

/// Exact bit-for-bit port of `skgpu::tess::FindCubicConvex180Chops`.
/// Returns `(num_chops, t_values, are_cusps)`.
pub fn find_cubic_convex_180_chops(pts: &[Point; 4]) -> (i32, [f32; 2], bool) {
    const EPSILON: f32 = 1.0_f32 / ((1u32 << 11) as f32);
    const IEEE_ONE_MINUS_2_EPSILON: u32 = (127 << 23) - 2 * (1 << (24 - 11));
    debug_assert_eq!(f32::from_bits(IEEE_ONE_MINUS_2_EPSILON), 1.0_f32 - 2.0_f32 * EPSILON);

    let p0 = [pts[0].x, pts[0].y];
    let p1 = [pts[1].x, pts[1].y];
    let p2 = [pts[2].x, pts[2].y];
    let p3 = [pts[3].x, pts[3].y];

    let c_v = [p1[0] - p0[0], p1[1] - p0[1]];
    let d_v = [p2[0] - p1[0], p2[1] - p1[1]];
    let e_v = [p3[0] - p0[0], p3[1] - p0[1]];
    let b_v = [d_v[0] - c_v[0], d_v[1] - c_v[1]];
    let a_v = [-3.0_f32 * d_v[0] + e_v[0], -3.0_f32 * d_v[1] + e_v[1]];

    let mut a = cross2(a_v, b_v);
    let b = cross2(a_v, c_v);
    let mut c = cross2(b_v, c_v);
    let mut b_over_minus_2 = -0.5_f32 * b;
    let mut discr_over_4 = b_over_minus_2 * b_over_minus_2 - a * c;

    let mut cusp_threshold = a * (EPSILON / 2.0_f32);
    cusp_threshold *= cusp_threshold;

    if discr_over_4 < -cusp_threshold {
        let root = c / b_over_minus_2;
        if (root - EPSILON).to_bits() < IEEE_ONE_MINUS_2_EPSILON {
            return (1, [root, 0.0], false);
        }
        return (0, [0.0, 0.0], false);
    }

    let are_cusps = discr_over_4 <= cusp_threshold;
    if are_cusps {
        if a != 0.0 || b_over_minus_2 != 0.0 || c != 0.0 {
            let root = b_over_minus_2 / a;
            if (root - EPSILON).to_bits() < IEEE_ONE_MINUS_2_EPSILON {
                return (1, [root, 0.0], true);
            }
            return (0, [0.0, 0.0], true);
        }

        // Component-wise if_then_else(C != 0, C, p2 - p0)
        let tan0 = [
            if c_v[0] != 0.0 { c_v[0] } else { p2[0] - p0[0] },
            if c_v[1] != 0.0 { c_v[1] } else { p2[1] - p0[1] },
        ];
        a = dot2(tan0, a_v);
        b_over_minus_2 = -dot2(tan0, b_v);
        c = dot2(tan0, c_v);
        discr_over_4 = b_over_minus_2 * b_over_minus_2 - a * c;
        if discr_over_4 < -cusp_threshold {
            return (0, [0.0, 0.0], true);
        }
        discr_over_4 = cpp_max_f32(discr_over_4, 0.0_f32);
    }

    let mut q = discr_over_4.sqrt();
    q = q.copysign(b_over_minus_2);
    q += b_over_minus_2;
    let r0 = q / a;
    let r1 = c / q;

    let inside0 = r0 > EPSILON && r0 < (1.0_f32 - EPSILON);
    let inside1 = r1 > EPSILON && r1 < (1.0_f32 - EPSILON);
    if inside0 {
        if inside1 && r0 != r1 {
            if r0 > r1 {
                return (2, [r1, r0], are_cusps);
            }
            return (2, [r0, r1], are_cusps);
        }
        return (1, [r0, 0.0], are_cusps);
    }
    if inside1 {
        return (1, [r1, 0.0], are_cusps);
    }
    (0, [0.0, 0.0], are_cusps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wangs_formula_and_nextlog2() {
        assert_eq!(wangs_formula::nextlog2(-10.0), 0);
        assert_eq!(wangs_formula::nextlog2(0.0), 0);
        assert_eq!(wangs_formula::nextlog2(1.0), 0);
        assert_eq!(wangs_formula::nextlog2(1.001), 1);
        assert_eq!(wangs_formula::nextlog2(2.0), 1);
        assert_eq!(wangs_formula::nextlog2(4.0), 2);
        assert_eq!(wangs_formula::nextlog2(4.001), 3);
        assert_eq!(wangs_formula::nextlog2(f32::INFINITY), 128);
        assert_eq!(wangs_formula::nextlog2(f32::NAN), 0);

        let pts = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 100.0),
            Point::new(100.0, 0.0),
        ];
        let n = wangs_formula::quadratic(PRECISION, &pts, &wangs_formula::VectorXform::default());
        assert!(n > 1.0);
    }

    #[test]
    fn cubic_convex_180_chops_serpentine_cusp_and_loop() {
        // S-curve (serpentine) with inflection at t = 0.5
        let s_curve = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 20.0),
            Point::new(20.0, -20.0),
            Point::new(30.0, 0.0),
        ];
        let (cnt, t, cusps) = find_cubic_convex_180_chops(&s_curve);
        assert_eq!(cnt, 1);
        assert!(!cusps);
        assert!((t[0] - 0.5).abs() < 1e-4, "t={:?}", t);

        // Flat line turning back on itself (2 cusps)
        let flat = [
            Point::new(0.0, 0.0),
            Point::new(30.0, 0.0),
            Point::new(-20.0, 0.0),
            Point::new(10.0, 0.0),
        ];
        let (cnt2, t2, cusps2) = find_cubic_convex_180_chops(&flat);
        assert!(cusps2);
        assert_eq!(cnt2, 2);
        assert!(t2[0] < t2[1]);

        // Simple convex arch (< 180 deg) -> 0 chops
        let arch = [
            Point::new(0.0, 0.0),
            Point::new(0.0, 10.0),
            Point::new(10.0, 10.0),
            Point::new(10.0, 0.0),
        ];
        let (cnt3, _, _) = find_cubic_convex_180_chops(&arch);
        assert_eq!(cnt3, 0);
    }

    #[test]
    fn pre_chop_culls_offscreen_and_chops_huge_curve() {
        let viewport = Rect::make_ltrb(0.0, 0.0, 100.0, 100.0);
        let identity = Matrix::identity();

        // Offscreen quad should be flattened to a line
        let verbs = [ChopVerb::Move as u8, ChopVerb::Quad as u8];
        let pts = [
            Point::new(500.0, 500.0),
            Point::new(500.0, 500.0),
            Point::new(600.0, 700.0),
            Point::new(800.0, 500.0),
        ];
        let out = pre_chop_path_curves(PRECISION, &verbs, &pts, &[], &identity, viewport);
        assert_eq!(out.verbs, vec![ChopVerb::Move as u8, ChopVerb::Line as u8]);
        assert_eq!(out.pts, vec![Point::new(500.0, 500.0), Point::new(800.0, 500.0)]);

        // Huge on-screen cubic requiring > 1024 segments should be chopped into multiple verbs
        let huge_verbs = [ChopVerb::Move as u8, ChopVerb::Cubic as u8];
        let huge_pts = [
            Point::new(0.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(1e7, 1e7),
            Point::new(-1e7, 1e7),
            Point::new(100.0, 100.0),
        ];
        let chopped = pre_chop_path_curves(PRECISION, &huge_verbs, &huge_pts, &[], &identity, viewport);
        assert!(chopped.verbs.len() > 2);
    }
}
