//! Safe Rust port of `src/gpu/ganesh/GrDistanceFieldGenFromVector.cpp`.
//!
//! Computes exact signed distance fields (SDF) directly from vector path contours
//! (lines, quadratics, conics, and cubics) in canonical double-precision parabola
//! space, with bit-exact winding-score tracking and 8-bit SDF packing.

use skia_rs_geometry::geometry::{chop_cubic_at_half, chop_cubic_at_inflections, Conic};
use skia_rs_geometry::{Point, Rect, SK_SCALAR_NEARLY_ZERO};

/// Matches `SK_DistanceFieldMagnitude` in `src/core/SkDistanceFieldGen.h`.
pub const DISTANCE_FIELD_MAGNITUDE: i32 = 4;
/// Matches `SK_DistanceFieldPad` in `src/core/SkDistanceFieldGen.h`.
pub const DISTANCE_FIELD_PAD: i32 = 4;

const CLOSE: f64 = 1.0 / 16.0;
const CLOSE_SQD: f64 = CLOSE * CLOSE;
const NEARLY_ZERO: f64 = 1.0 / ((1u32 << 18) as f64);
const TANGENT_TOLERANCE: f64 = 1.0 / ((1u32 << 11) as f64);
const CONIC_TOLERANCE: f32 = 0.25;
const SK_SCALAR_PI: f32 = 3.14159265_f32;

/// Matches `SkPathFillType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathFillType {
    Winding = 0,
    EvenOdd = 1,
    InverseWinding = 2,
    InverseEvenOdd = 3,
}

impl PathFillType {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Winding),
            1 => Some(Self::EvenOdd),
            2 => Some(Self::InverseWinding),
            3 => Some(Self::InverseEvenOdd),
            _ => None,
        }
    }

    pub const fn is_distance_field_supported(self) -> bool {
        matches!(self, Self::EvenOdd | Self::InverseEvenOdd)
    }
}

/// Edge emitted by `SkPathEdgeIter` on the already-transformed path.
#[derive(Copy, Clone, Debug)]
pub enum PathEdge {
    Line([Point; 2]),
    Quad([Point; 3]),
    Conic { pts: [Point; 3], weight: f32 },
    Cubic([Point; 4]),
}

#[derive(Copy, Clone, Debug, Default)]
struct DPoint {
    x: f64,
    y: f64,
}

impl DPoint {
    #[inline]
    fn distance_squared(self, p: DPoint) -> f64 {
        let dx = self.x - p.x;
        let dy = self.y - p.y;
        dx * dx + dy * dy
    }

    #[inline]
    fn distance(self, p: DPoint) -> f64 {
        self.distance_squared(p).sqrt()
    }
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SegSide {
    Left = -1,
    On = 0,
    Right = 1,
    NA = 2,
}

impl SegSide {
    #[inline]
    fn from_sign(v: i32) -> Self {
        match v {
            -1 => Self::Left,
            0 => Self::On,
            1 => Self::Right,
            _ => Self::NA,
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct DfData {
    dist_sq: f32,
    delta_winding_score: i32,
}

#[derive(Copy, Clone, Debug, Default)]
struct DAffineMatrix {
    mat: [f64; 6],
}

impl DAffineMatrix {
    fn reset(&mut self) {
        self.mat = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    }

    fn set_affine(&mut self, m11: f64, m12: f64, m13: f64, m21: f64, m22: f64, m23: f64) {
        self.mat = [m11, m12, m13, m21, m22, m23];
    }

    #[inline]
    fn map_point(&self, src: DPoint) -> DPoint {
        DPoint {
            x: self.mat[0] * src.x + self.mat[1] * src.y + self.mat[2],
            y: self.mat[3] * src.x + self.mat[4] * src.y + self.mat[5],
        }
    }

    #[inline]
    fn map_sk_point(&self, src: Point) -> DPoint {
        self.map_point(DPoint { x: src.x as f64, y: src.y as f64 })
    }
}

#[inline]
fn between_closed_open(
    a: f64,
    b: f64,
    c: f64,
    tolerance: f64,
    xform_tolerance_to_x: bool,
) -> bool {
    let (tol_b, tol_c) = if xform_tolerance_to_x {
        (
            tolerance / (4.0 * b * b + 1.0).sqrt(),
            tolerance / (4.0 * c * c + 1.0).sqrt(),
        )
    } else {
        (tolerance, tolerance)
    };
    if b < c {
        a >= b - tol_b && a < c - tol_c
    } else {
        a >= c - tol_c && a < b - tol_b
    }
}

#[inline]
fn between_closed(
    a: f64,
    b: f64,
    c: f64,
    tolerance: f64,
    xform_tolerance_to_x: bool,
) -> bool {
    let (tol_b, tol_c) = if xform_tolerance_to_x {
        (
            tolerance / (4.0 * b * b + 1.0).sqrt(),
            tolerance / (4.0 * c * c + 1.0).sqrt(),
        )
    } else {
        (tolerance, tolerance)
    };
    if b < c {
        a >= b - tol_b && a <= c + tol_c
    } else {
        a >= c - tol_c && a <= b + tol_b
    }
}

#[inline]
fn nearly_zero(x: f64, tolerance: f64) -> bool {
    x.abs() <= tolerance
}

#[inline]
fn nearly_equal(x: f64, y: f64, mut tolerance: f64, xform_tolerance_to_x: bool) -> bool {
    if xform_tolerance_to_x {
        tolerance /= (4.0 * y * y + 1.0).sqrt();
    }
    (x - y).abs() <= tolerance
}

#[inline]
fn sign_of(val: f64) -> f64 {
    1.0_f64.copysign(val)
}

#[inline]
fn dist_sq_f32(a: Point, b: Point) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

fn is_colinear(pts: &[Point; 3]) -> bool {
    nearly_zero(
        ((pts[1].y - pts[0].y) * (pts[1].x - pts[2].x)
            - (pts[1].y - pts[2].y) * (pts[1].x - pts[0].x)) as f64,
        CLOSE_SQD,
    )
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SegmentKind {
    Line,
    Quad,
}

#[derive(Copy, Clone, Debug)]
struct PathSegment {
    kind: SegmentKind,
    pts: [Point; 3],
    p0_t: DPoint,
    p2_t: DPoint,
    xform: DAffineMatrix,
    scaling_factor: f64,
    scaling_factor_sqd: f64,
    nearly_zero_scaled: f64,
    tangent_tol_scaled_sqd: f64,
    bounding_box: Rect,
}

impl PathSegment {
    fn end_pt(&self) -> Point {
        match self.kind {
            SegmentKind::Line => self.pts[1],
            SegmentKind::Quad => self.pts[2],
        }
    }

    fn init(&mut self) {
        let end = self.end_pt();
        let p0 = DPoint { x: self.pts[0].x as f64, y: self.pts[0].y as f64 };
        let p2 = DPoint { x: end.x as f64, y: end.y as f64 };
        let (p0x, p0y) = (p0.x, p0.y);
        let (p2x, p2y) = (p2.x, p2.y);

        self.bounding_box = Rect::from_ltrb(
            self.pts[0].x.min(end.x),
            self.pts[0].y.min(end.y),
            self.pts[0].x.max(end.x),
            self.pts[0].y.max(end.y),
        );

        match self.kind {
            SegmentKind::Line => {
                self.scaling_factor = 1.0;
                self.scaling_factor_sqd = 1.0;
                let hypotenuse = p0.distance(p2);
                if hypotenuse.abs() < 1.0e-100 {
                    self.xform.reset();
                } else {
                    let cos_theta = (p2x - p0x) / hypotenuse;
                    let sin_theta = (p2y - p0y) / hypotenuse;
                    self.xform.set_affine(
                        cos_theta,
                        sin_theta,
                        -(cos_theta * p0x) - (sin_theta * p0y),
                        -sin_theta,
                        cos_theta,
                        (sin_theta * p0x) - (cos_theta * p0y),
                    );
                }
            }
            SegmentKind::Quad => {
                let mx = self.pts[0].x * 0.25 + self.pts[1].x * 0.5 + self.pts[2].x * 0.25;
                let my = self.pts[0].y * 0.25 + self.pts[1].y * 0.5 + self.pts[2].y * 0.25;
                self.bounding_box.left = self.bounding_box.left.min(mx);
                self.bounding_box.right = self.bounding_box.right.max(mx);
                self.bounding_box.top = self.bounding_box.top.min(my);
                self.bounding_box.bottom = self.bounding_box.bottom.max(my);

                let p1x = self.pts[1].x as f64;
                let p1y = self.pts[1].y as f64;

                let p0x_sqd = p0x * p0x;
                let p0y_sqd = p0y * p0y;
                let p2x_sqd = p2x * p2x;
                let p2y_sqd = p2y * p2y;
                let p1x_sqd = p1x * p1x;
                let p1y_sqd = p1y * p1y;

                let p01x_prod = p0x * p1x;
                let p02x_prod = p0x * p2x;
                let b12x_prod = p1x * p2x;
                let p01y_prod = p0y * p1y;
                let p02y_prod = p0y * p2y;
                let b12y_prod = p1y * p2y;

                let sqrt_a = p0y - (2.0 * p1y) + p2y;
                let a = sqrt_a * sqrt_a;
                let h = -1.0 * (p0y - (2.0 * p1y) + p2y) * (p0x - (2.0 * p1x) + p2x);
                let sqrt_b = p0x - (2.0 * p1x) + p2x;
                let b = sqrt_b * sqrt_b;
                let c = (p0x_sqd * p2y_sqd) - (4.0 * p01x_prod * b12y_prod)
                    - (2.0 * p02x_prod * p02y_prod) + (4.0 * p02x_prod * p1y_sqd)
                    + (4.0 * p1x_sqd * p02y_prod) - (4.0 * b12x_prod * p01y_prod)
                    + (p2x_sqd * p0y_sqd);
                let g = (p0x * p02y_prod) - (2.0 * p0x * p1y_sqd)
                    + (2.0 * p0x * b12y_prod) - (p0x * p2y_sqd)
                    + (2.0 * p1x * p01y_prod) - (4.0 * p1x * p02y_prod)
                    + (2.0 * p1x * b12y_prod) - (p2x * p0y_sqd)
                    + (2.0 * p2x * p01y_prod) + (p2x * p02y_prod)
                    - (2.0 * p2x * p1y_sqd);
                let f = -((p0x_sqd * p2y) - (2.0 * p01x_prod * p1y)
                    - (2.0 * p01x_prod * p2y) - (p02x_prod * p0y)
                    + (4.0 * p02x_prod * p1y) - (p02x_prod * p2y)
                    + (2.0 * p1x_sqd * p0y) + (2.0 * p1x_sqd * p2y)
                    - (2.0 * b12x_prod * p0y) - (2.0 * b12x_prod * p1y)
                    + (p2x_sqd * p0y));

                let cos_theta = (a / (a + b)).sqrt();
                let sin_theta = -1.0 * sign_of((a + b) * h) * (b / (a + b)).sqrt();

                let g_def = cos_theta * g - sin_theta * f;
                let f_def = sin_theta * g + cos_theta * f;

                let x0 = g_def / (a + b);
                let y0 = (1.0 / (2.0 * f_def)) * (c - (g_def * g_def / (a + b)));

                let lambda = -1.0 * ((a + b) / (2.0 * f_def));
                self.scaling_factor = (1.0 / lambda).abs();
                self.scaling_factor_sqd = self.scaling_factor * self.scaling_factor;

                let lambda_cos_theta = lambda * cos_theta;
                let lambda_sin_theta = lambda * sin_theta;

                self.xform.set_affine(
                    lambda_cos_theta,
                    -lambda_sin_theta,
                    lambda * x0,
                    lambda_sin_theta,
                    lambda_cos_theta,
                    lambda * y0,
                );
            }
        }

        self.nearly_zero_scaled = NEARLY_ZERO / self.scaling_factor;
        self.tangent_tol_scaled_sqd =
            TANGENT_TOLERANCE * TANGENT_TOLERANCE / self.scaling_factor_sqd;
        self.p0_t = self.xform.map_point(p0);
        self.p2_t = self.xform.map_point(p2);
    }
}

fn add_line(pts: [Point; 2], segments: &mut Vec<PathSegment>) {
    let mut seg = PathSegment {
        kind: SegmentKind::Line,
        pts: [pts[0], pts[1], Point::ZERO],
        p0_t: DPoint::default(),
        p2_t: DPoint::default(),
        xform: DAffineMatrix::default(),
        scaling_factor: 1.0,
        scaling_factor_sqd: 1.0,
        nearly_zero_scaled: 0.0,
        tangent_tol_scaled_sqd: 0.0,
        bounding_box: Rect::EMPTY,
    };
    seg.init();
    segments.push(seg);
}

fn add_quad(pts: [Point; 3], segments: &mut Vec<PathSegment>) {
    if (dist_sq_f32(pts[0], pts[1]) as f64) < CLOSE_SQD
        || (dist_sq_f32(pts[1], pts[2]) as f64) < CLOSE_SQD
        || is_colinear(&pts)
    {
        if pts[0] != pts[2] {
            add_line([pts[0], pts[2]], segments);
        }
    } else {
        let mut seg = PathSegment {
            kind: SegmentKind::Quad,
            pts,
            p0_t: DPoint::default(),
            p2_t: DPoint::default(),
            xform: DAffineMatrix::default(),
            scaling_factor: 1.0,
            scaling_factor_sqd: 1.0,
            nearly_zero_scaled: 0.0,
            tangent_tol_scaled_sqd: 0.0,
            bounding_box: Rect::EMPTY,
        };
        seg.init();
        segments.push(seg);
    }
}

/// Exact port of `convert_noninflect_cubic_to_quads` in `GrPathUtils.cpp`.
fn convert_noninflect_cubic_to_quads(
    p: &[Point; 4],
    tolerance_sqd: f32,
    quads: &mut Vec<Point>,
    sublevel: i32,
    preserve_first_tangent: bool,
    preserve_last_tangent: bool,
) {
    let mut ab = Point::new(p[1].x - p[0].x, p[1].y - p[0].y);
    let mut dc = Point::new(p[2].x - p[3].x, p[2].y - p[3].y);

    if ab.x * ab.x + ab.y * ab.y < SK_SCALAR_NEARLY_ZERO {
        if dc.x * dc.x + dc.y * dc.y < SK_SCALAR_NEARLY_ZERO {
            quads.push(p[0]);
            quads.push(p[0]);
            quads.push(p[3]);
            return;
        }
        ab = Point::new(p[2].x - p[0].x, p[2].y - p[0].y);
    }
    if dc.x * dc.x + dc.y * dc.y < SK_SCALAR_NEARLY_ZERO {
        dc = Point::new(p[1].x - p[3].x, p[1].y - p[3].y);
    }

    const LENGTH_SCALE: f32 = 1.5;
    const MAX_SUBDIVS: i32 = 10;

    ab.x *= LENGTH_SCALE;
    ab.y *= LENGTH_SCALE;
    dc.x *= LENGTH_SCALE;
    dc.y *= LENGTH_SCALE;

    let c0 = Point::new(p[0].x + ab.x, p[0].y + ab.y);
    let c1 = Point::new(p[3].x + dc.x, p[3].y + dc.y);

    let d_sqd = if sublevel > MAX_SUBDIVS { 0.0 } else { dist_sq_f32(c0, c1) };
    if d_sqd < tolerance_sqd {
        let new_c = if preserve_first_tangent == preserve_last_tangent {
            Point::new((c0.x + c1.x) * 0.5, (c0.y + c1.y) * 0.5)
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

    let mut chopped = [Point::ZERO; 7];
    chop_cubic_at_half(p, &mut chopped);
    let left = [chopped[0], chopped[1], chopped[2], chopped[3]];
    let right = [chopped[3], chopped[4], chopped[5], chopped[6]];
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

fn convert_cubic_to_quads(p: &[Point; 4], tol_scale: f32, quads: &mut Vec<Point>) {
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
        let cubic = [chopped[base], chopped[base + 1], chopped[base + 2], chopped[base + 3]];
        convert_noninflect_cubic_to_quads(&cubic, tol_sqd, quads, 0, true, true);
    }
}

fn add_cubic(pts: [Point; 4], segments: &mut Vec<PathSegment>) {
    let mut quads = Vec::with_capacity(15);
    convert_cubic_to_quads(&pts, 1.0, &mut quads);
    let mut q = 0;
    while q + 2 < quads.len() {
        add_quad([quads[q], quads[q + 1], quads[q + 2]], segments);
        q += 3;
    }
}

fn add_conic(pts: [Point; 3], weight: f32, segments: &mut Vec<PathSegment>) {
    let conic = Conic { pts, w: weight };
    let pow2 = conic.compute_quad_pow2(CONIC_TOLERANCE);
    let quad_count = 1usize << (pow2 as u32);
    let mut quad_pts = vec![Point::ZERO; 1 + 2 * quad_count];
    let actual_quads = conic.chop_into_quads_pow2(&mut quad_pts, pow2) as usize;
    for i in 0..actual_quads {
        add_quad([quad_pts[2 * i], quad_pts[2 * i + 1], quad_pts[2 * i + 2]], segments);
    }
}

fn calculate_nearest_point_for_quad(segment: &PathSegment, xform_pt: DPoint) -> f32 {
    const THIRD: f32 = 0.33333333333_f32;
    const TWENTY_SEVENTH: f32 = 0.037037037_f32;

    let a = 0.5_f32 - (xform_pt.y as f32);
    let b = -0.5_f32 * (xform_pt.x as f32);

    let a3 = a * a * a;
    let b2 = b * b;

    let c = (b2 * 0.25_f32) + (a3 * TWENTY_SEVENTH);

    if c >= 0.0_f32 {
        let sqrt_c = c.sqrt();
        ((-b * 0.5_f32) + sqrt_c).cbrt() + ((-b * 0.5_f32) - sqrt_c).cbrt()
    } else {
        let cos_phi = ((b2 * 0.25_f32) * (-27.0_f32 / a3)).sqrt() * if b > 0.0 { -1.0 } else { 1.0 };
        let phi = cos_phi.acos();
        let mut result: f32;
        if xform_pt.x > 0.0 {
            result = 2.0_f32 * (-a * THIRD).sqrt() * (phi * THIRD).cos();
            if !between_closed(result as f64, segment.p0_t.x, segment.p2_t.x, 0.0, false) {
                result = 2.0_f32
                    * (-a * THIRD).sqrt()
                    * ((phi * THIRD) + (SK_SCALAR_PI * 2.0_f32 * THIRD)).cos();
            }
        } else {
            result = 2.0_f32
                * (-a * THIRD).sqrt()
                * ((phi * THIRD) + (SK_SCALAR_PI * 2.0_f32 * THIRD)).cos();
            if !between_closed(result as f64, segment.p0_t.x, segment.p2_t.x, 0.0, false) {
                result = 2.0_f32 * (-a * THIRD).sqrt() * (phi * THIRD).cos();
            }
        }
        result
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum IntersectionType {
    NoIntersection,
    VerticalLine,
    TangentLine,
    TwoPointsIntersect,
}

#[derive(Copy, Clone, Debug)]
struct RowData {
    intersection_type: IntersectionType,
    quad_x_direction: i32,
    scanline_x_direction: i32,
    y_at_intersection: f64,
    x_at_intersection1: f64,
    x_at_intersection2: f64,
}

impl Default for RowData {
    fn default() -> Self {
        Self {
            intersection_type: IntersectionType::NoIntersection,
            quad_x_direction: 0,
            scanline_x_direction: 0,
            y_at_intersection: 0.0,
            x_at_intersection1: 0.0,
            x_at_intersection2: 0.0,
        }
    }
}

fn precomputation_for_row(
    row_data: &mut RowData,
    segment: &PathSegment,
    point_left: Point,
    point_right: Point,
) {
    if segment.kind != SegmentKind::Quad {
        return;
    }
    let xform_left = segment.xform.map_sk_point(point_left);
    let xform_right = segment.xform.map_sk_point(point_right);

    row_data.quad_x_direction = sign_of(segment.p2_t.x - segment.p0_t.x) as i32;
    row_data.scanline_x_direction = sign_of(xform_right.x - xform_left.x) as i32;

    let (x1, y1) = (xform_left.x, xform_left.y);
    let (x2, y2) = (xform_right.x, xform_right.y);

    if nearly_equal(x1, x2, segment.nearly_zero_scaled, true) {
        row_data.intersection_type = IntersectionType::VerticalLine;
        row_data.y_at_intersection = x1 * x1;
        row_data.scanline_x_direction = 0;
        return;
    }

    let m = (y2 - y1) / (x2 - x1);
    let b = -m * x1 + y1;
    let m2 = m * m;
    let c = m2 + 4.0 * b;
    let tol = 4.0 * segment.tangent_tol_scaled_sqd / (m2 + 1.0);

    if row_data.scanline_x_direction == 1
        && (segment.pts[0].y == point_left.y || segment.pts[2].y == point_left.y)
        && nearly_zero(c, tol)
    {
        row_data.intersection_type = IntersectionType::TangentLine;
        row_data.x_at_intersection1 = m / 2.0;
        row_data.x_at_intersection2 = m / 2.0;
    } else if c <= 0.0 {
        row_data.intersection_type = IntersectionType::NoIntersection;
    } else {
        row_data.intersection_type = IntersectionType::TwoPointsIntersect;
        let d = c.sqrt();
        row_data.x_at_intersection1 = (m + d) / 2.0;
        row_data.x_at_intersection2 = (m - d) / 2.0;
    }
}

fn calculate_side_of_quad(
    segment: &PathSegment,
    point: Point,
    xform_pt: DPoint,
    row_data: &RowData,
) -> SegSide {
    let mut side = SegSide::NA;
    match row_data.intersection_type {
        IntersectionType::VerticalLine => {
            let s = (sign_of(xform_pt.y - row_data.y_at_intersection) as i32)
                * row_data.quad_x_direction;
            side = SegSide::from_sign(s);
        }
        IntersectionType::TwoPointsIntersect => {
            let p1 = row_data.x_at_intersection1;
            let p2 = row_data.x_at_intersection2;
            let sign_p1 = sign_of(p1 - xform_pt.x) as i32;
            let mut include_p1 = true;
            let mut include_p2 = true;

            if row_data.scanline_x_direction == 1 {
                if (row_data.quad_x_direction == -1
                    && segment.pts[0].y <= point.y
                    && nearly_equal(segment.p0_t.x, p1, segment.nearly_zero_scaled, true))
                    || (row_data.quad_x_direction == 1
                        && segment.pts[2].y <= point.y
                        && nearly_equal(segment.p2_t.x, p1, segment.nearly_zero_scaled, true))
                {
                    include_p1 = false;
                }
                if (row_data.quad_x_direction == -1
                    && segment.pts[2].y <= point.y
                    && nearly_equal(segment.p2_t.x, p2, segment.nearly_zero_scaled, true))
                    || (row_data.quad_x_direction == 1
                        && segment.pts[0].y <= point.y
                        && nearly_equal(segment.p0_t.x, p2, segment.nearly_zero_scaled, true))
                {
                    include_p2 = false;
                }
            }

            if include_p1
                && between_closed(p1, segment.p0_t.x, segment.p2_t.x, segment.nearly_zero_scaled, true)
            {
                side = SegSide::from_sign(sign_p1 * row_data.quad_x_direction);
            }
            if include_p2
                && between_closed(p2, segment.p0_t.x, segment.p2_t.x, segment.nearly_zero_scaled, true)
            {
                let sign_p2 = sign_of(p2 - xform_pt.x) as i32;
                if side == SegSide::NA || sign_p2 == 1 {
                    side = SegSide::from_sign(-sign_p2 * row_data.quad_x_direction);
                }
            }
        }
        IntersectionType::TangentLine => {
            let p = row_data.x_at_intersection1;
            let sign_p = sign_of(p - xform_pt.x) as i32;
            if row_data.scanline_x_direction == 1 {
                if segment.pts[0].y == point.y {
                    side = SegSide::from_sign(sign_p);
                } else if segment.pts[2].y == point.y {
                    side = SegSide::from_sign(-sign_p);
                }
            }
        }
        IntersectionType::NoIntersection => {}
    }
    side
}

fn distance_to_segment(
    point: Point,
    segment: &PathSegment,
    row_data: &RowData,
) -> (f32, SegSide) {
    let xform_pt = segment.xform.map_sk_point(point);
    match segment.kind {
        SegmentKind::Line => {
            let result = if between_closed(xform_pt.x, segment.p0_t.x, segment.p2_t.x, 0.0, false) {
                (xform_pt.y * xform_pt.y) as f32
            } else if xform_pt.x < segment.p0_t.x {
                (xform_pt.x * xform_pt.x + xform_pt.y * xform_pt.y) as f32
            } else {
                let dx = xform_pt.x - segment.p2_t.x;
                (dx * dx + xform_pt.y * xform_pt.y) as f32
            };
            let side = if between_closed_open(
                point.y as f64,
                segment.bounding_box.top as f64,
                segment.bounding_box.bottom as f64,
                0.0,
                false,
            ) {
                SegSide::from_sign(sign_of(xform_pt.y) as i32)
            } else {
                SegSide::NA
            };
            (result, side)
        }
        SegmentKind::Quad => {
            let nearest = calculate_nearest_point_for_quad(segment, xform_pt);
            let dist = if between_closed(nearest as f64, segment.p0_t.x, segment.p2_t.x, 0.0, false)
            {
                let nx = nearest as f64;
                xform_pt.distance_squared(DPoint { x: nx, y: nx * nx }) as f32
            } else {
                let d0 = xform_pt.distance_squared(segment.p0_t) as f32;
                let d2 = xform_pt.distance_squared(segment.p2_t) as f32;
                if d0 < d2 { d0 } else { d2 }
            };
            let side = if between_closed_open(
                point.y as f64,
                segment.bounding_box.top as f64,
                segment.bounding_box.bottom as f64,
                0.0,
                false,
            ) {
                calculate_side_of_quad(segment, point, xform_pt, row_data)
            } else {
                SegSide::NA
            };
            ((dist as f64 * segment.scaling_factor_sqd) as f32, side)
        }
    }
}

/// Exact port of `pack_distance_field_val<SK_DistanceFieldMagnitude>`.
#[inline]
pub fn pack_distance_field_val(dist: f32) -> u8 {
    let mag = DISTANCE_FIELD_MAGNITUDE as f32;
    let neg = -dist;
    let lo = -mag;
    let hi = mag * 127.0_f32 / 128.0_f32;
    let pinned = if neg < lo {
        lo
    } else if neg > hi {
        hi
    } else {
        neg
    };
    let shifted = pinned + mag;
    let scaled = shifted / (2.0_f32 * mag) * 256.0_f32;
    // SkScalarRoundToInt: floor(x + 0.5)
    (scaled + 0.5_f32).floor() as i32 as u8
}

fn calculate_distance_field_data(
    segments: &[PathSegment],
    data: &mut [DfData],
    width: i32,
    height: i32,
) {
    let pad = DISTANCE_FIELD_PAD as f32;
    for segment in segments {
        let seg_bb = segment.bounding_box;
        let padded_left = seg_bb.left - pad;
        let padded_top = seg_bb.top - pad;
        let padded_right = seg_bb.right + pad;
        let padded_bottom = seg_bb.bottom + pad;

        let start_col = (padded_left as i32).max(0);
        let end_col = (padded_right.ceil() as i32).min(width);
        let start_row = (padded_top as i32).max(0);
        let end_row = (padded_bottom.ceil() as i32).min(height);

        let bb_l = seg_bb.left.floor() as i32;
        let bb_t = seg_bb.top.floor() as i32;
        let bb_r = seg_bb.right.ceil() as i32;
        let bb_b = seg_bb.bottom.ceil() as i32;

        for row in start_row..end_row {
            let mut prev_side = SegSide::NA;
            let py = row as f32 + 0.5_f32;
            let mut row_data = RowData::default();
            let point_left = Point::new(start_col as f32, py);
            let point_right = Point::new(end_col as f32, py);

            if between_closed_open(
                py as f64,
                seg_bb.top as f64,
                seg_bb.bottom as f64,
                0.0,
                false,
            ) {
                precomputation_for_row(&mut row_data, segment, point_left, point_right);
            }

            for col in start_col..end_col {
                let idx = (row * width + col) as usize;
                let px = col as f32 + 0.5_f32;
                let point = Point::new(px, py);

                let dist_sq = data[idx].dist_sq;
                let dilation = if dist_sq < 1.5_f32 * 1.5_f32 {
                    1
                } else if dist_sq < 2.5_f32 * 2.5_f32 {
                    2
                } else if dist_sq < 3.5_f32 * 3.5_f32 {
                    3
                } else {
                    DISTANCE_FIELD_PAD
                };
                if dilation < DISTANCE_FIELD_PAD {
                    let dl = bb_l - dilation;
                    let dt = bb_t - dilation;
                    let dr = bb_r + dilation;
                    let db = bb_b + dilation;
                    // SkIRect::contains(col, row): l <= col && col < r && t <= row && row < b
                    if !(dl <= col && col < dr && dt <= row && row < db) {
                        continue;
                    }
                }

                let (curr_dist_sq, side) = distance_to_segment(point, segment, &row_data);
                let delta_winding = if prev_side == SegSide::Left && side == SegSide::Right {
                    -1
                } else if prev_side == SegSide::Right && side == SegSide::Left {
                    1
                } else {
                    0
                };
                prev_side = side;

                if curr_dist_sq < dist_sq {
                    data[idx].dist_sq = curr_dist_sq;
                }
                data[idx].delta_winding_score += delta_winding;
            }
        }
    }
}

/// Full safe Rust port of `GrGenerateDistanceFieldFromPath`.
///
/// `edges` are the edges of `workingPath` (already transformed by `drawMatrix` followed by
/// `postTranslate(DISTANCE_FIELD_PAD, DISTANCE_FIELD_PAD)`).
/// `fallback_contains(x, y)` is invoked only if a scanline ends with a non-zero winding number.
#[allow(clippy::too_many_arguments)]
pub fn generate_distance_field_from_edges<F>(
    dst: &mut [u8],
    row_bytes: usize,
    width: i32,
    height: i32,
    fill_type: PathFillType,
    edges: &[PathEdge],
    mut fallback_contains: F,
) -> bool
where
    F: FnMut(f32, f32) -> bool,
{
    if !fill_type.is_distance_field_supported() {
        return false;
    }
    if width <= 0 || height <= 0 {
        return true;
    }
    let w = width as usize;
    let h = height as usize;
    if row_bytes < w || dst.len() < (h - 1) * row_bytes + w {
        return false;
    }

    let max_dist_sq = (DISTANCE_FIELD_MAGNITUDE * DISTANCE_FIELD_MAGNITUDE) as f32;
    let mut df_data = vec![
        DfData { dist_sq: max_dist_sq, delta_winding_score: 0 };
        w * h
    ];

    let mut segments = Vec::with_capacity(edges.len());
    for &edge in edges {
        match edge {
            PathEdge::Line(pts) => add_line(pts, &mut segments),
            PathEdge::Quad(pts) => add_quad(pts, &mut segments),
            PathEdge::Conic { pts, weight } => add_conic(pts, weight, &mut segments),
            PathEdge::Cubic(pts) => add_cubic(pts, &mut segments),
        }
    }

    calculate_distance_field_data(&segments, &mut df_data, width, height);

    const INSIDE: i32 = -1;
    const OUTSIDE: i32 = 1;

    for row in 0..h {
        let mut winding_number = 0i32;
        for col in 0..w {
            let idx = row * w + col;
            winding_number += df_data[idx].delta_winding_score;
            let df_sign = match fill_type {
                PathFillType::Winding => {
                    if winding_number != 0 { INSIDE } else { OUTSIDE }
                }
                PathFillType::InverseWinding => {
                    if winding_number != 0 { OUTSIDE } else { INSIDE }
                }
                PathFillType::EvenOdd => {
                    if (winding_number % 2) != 0 { INSIDE } else { OUTSIDE }
                }
                PathFillType::InverseEvenOdd => {
                    if (winding_number % 2) != 0 { OUTSIDE } else { INSIDE }
                }
            };
            let dist = (df_sign as f32) * df_data[idx].dist_sq.sqrt();
            dst[row * row_bytes + col] = pack_distance_field_val(dist);
        }

        if winding_number != 0 {
            for col in 0..w {
                let idx = row * w + col;
                let df_sign = if fallback_contains(col as f32 + 0.5, row as f32 + 0.5) {
                    INSIDE
                } else {
                    OUTSIDE
                };
                let dist = (df_sign as f32) * df_data[idx].dist_sq.sqrt();
                dst[row * row_bytes + col] = pack_distance_field_val(dist);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_distance_field_values() {
        assert_eq!(pack_distance_field_val(0.0), 128);
        assert_eq!(pack_distance_field_val(4.0), 0);
        assert_eq!(pack_distance_field_val(-4.0), 255);
        assert!(pack_distance_field_val(-1.0) > 128);
        assert!(pack_distance_field_val(1.0) < 128);
    }

    #[test]
    fn generate_sdf_square_and_quad() {
        // 10x10 square offset by DISTANCE_FIELD_PAD = 4 -> lives in [4, 14] x [4, 14]
        let w = 18;
        let h = 18;
        let edges = [
            PathEdge::Line([Point::new(4.0, 4.0), Point::new(14.0, 4.0)]),
            PathEdge::Line([Point::new(14.0, 4.0), Point::new(14.0, 14.0)]),
            PathEdge::Line([Point::new(14.0, 14.0), Point::new(4.0, 14.0)]),
            PathEdge::Line([Point::new(4.0, 14.0), Point::new(4.0, 4.0)]),
        ];
        let mut out = vec![0u8; w * h];
        assert!(generate_distance_field_from_edges(
            &mut out,
            w,
            w as i32,
            h as i32,
            PathFillType::EvenOdd,
            &edges,
            |_, _| false,
        ));
        // Center pixel (9, 9) is 4.5 px inside -> clamped to 255
        assert_eq!(out[9 * w + 9], 255);
        // Far outside pixel (0, 0) is > 4 px outside -> clamped to 0
        assert_eq!(out[0], 0);
        // Unsupported fill type returns false
        assert!(!generate_distance_field_from_edges(
            &mut out,
            w,
            w as i32,
            h as i32,
            PathFillType::Winding,
            &edges,
            |_, _| false,
        ));
    }

    #[test]
    fn generate_sdf_with_quad_and_cubic() {
        // Closed lens made of two quadratics inside [4, 20] x [4, 20]
        let w = 24;
        let h = 24;
        let edges = [
            PathEdge::Quad([Point::new(4.0, 12.0), Point::new(12.0, 4.0), Point::new(20.0, 12.0)]),
            PathEdge::Quad([Point::new(20.0, 12.0), Point::new(12.0, 20.0), Point::new(4.0, 12.0)]),
        ];
        let mut out = vec![0u8; w * h];
        assert!(generate_distance_field_from_edges(
            &mut out,
            w,
            w as i32,
            h as i32,
            PathFillType::EvenOdd,
            &edges,
            |_, _| false,
        ));
        // Center (12, 12) must be inside (> 128), corner (0, 0) outside (< 128)
        assert!(out[12 * w + 12] > 128);
        assert_eq!(out[0], 0);

        // Also exercise cubic-to-quad path
        let cubic_edges = [
            PathEdge::Cubic([
                Point::new(4.0, 12.0),
                Point::new(8.0, 4.0),
                Point::new(16.0, 4.0),
                Point::new(20.0, 12.0),
            ]),
            PathEdge::Line([Point::new(20.0, 12.0), Point::new(4.0, 12.0)]),
        ];
        let mut out2 = vec![0u8; w * h];
        assert!(generate_distance_field_from_edges(
            &mut out2,
            w,
            w as i32,
            h as i32,
            PathFillType::EvenOdd,
            &cubic_edges,
            |_, _| false,
        ));
        assert!(out2[9 * w + 12] > 128);
        assert_eq!(out2[0], 0);
    }
}
