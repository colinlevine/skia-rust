//! Safe Rust port of `src/gpu/ganesh/geometry/GrAAConvexTessellator.cpp` & `.h`.

use crate::{make_orthog, matrix_map_point};
use crate::path_utils::{
    cubic_point_count, generate_cubic_points, generate_quadratic_points, quadratic_point_count,
};
use crate::shape::{PaintJoin, StrokeStyle};
use skia_rs_geometry::geometry::Conic;
use skia_rs_geometry::{
    cpp_max_f32, pin_f32, scalar_nearly_equal, scalar_nearly_zero, Matrix, Point, Rect,
    SK_SCALAR_NEARLY_ZERO,
};

pub const ANTIALIASING_RADIUS: f32 = 0.5;
const CLOSE: f32 = 1.0 / 16.0;
const CLOSE_SQD: f32 = CLOSE * CLOSE;
const QUAD_TOLERANCE: f32 = 0.2;
const CUBIC_TOLERANCE: f32 = 0.2;
const QUAD_TOLERANCE_SQD: f32 = QUAD_TOLERANCE * QUAD_TOLERANCE;
const CUBIC_TOLERANCE_SQD: f32 = CUBIC_TOLERANCE * CUBIC_TOLERANCE;
const CONIC_TOLERANCE: f32 = 0.25;
const ROUND_CAP_THRESHOLD: f32 = 0.8;
const CURVE_CONNECTION_THRESHOLD: f32 = 0.8;

const SIDE_LEFT: i32 = -1;
const SIDE_ON: i32 = 0;
const SIDE_RIGHT: i32 = 1;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum CurveState {
    Sharp,
    Indeterminate,
    Curve,
}

#[derive(Copy, Clone, Debug)]
struct CandidatePoint {
    pt: Point,
    originating_idx: i32,
    orig_edge_id: i32,
    needs_to_be_new: bool,
}

#[derive(Default)]
struct CandidateVerts {
    pts: Vec<CandidatePoint>,
}

impl CandidateVerts {
    fn set_reserve(&mut self, n: usize) {
        self.pts.reserve(n);
    }
    fn rewind(&mut self) {
        self.pts.clear();
    }
    fn num_pts(&self) -> usize {
        self.pts.len()
    }
    fn last_point(&self) -> Point {
        self.pts.last().unwrap().pt
    }
    fn first_point(&self) -> Point {
        self.pts[0].pt
    }
    fn add_new_pt(
        &mut self,
        pt: Point,
        originating_idx: i32,
        orig_edge_id: i32,
        needs_to_be_new: bool,
    ) -> usize {
        self.pts.push(CandidatePoint {
            pt,
            originating_idx,
            orig_edge_id,
            needs_to_be_new,
        });
        self.pts.len() - 1
    }
    fn fuse_with_prior(&mut self, orig_edge_id: i32) -> usize {
        let last = self.pts.last_mut().unwrap();
        last.orig_edge_id = orig_edge_id;
        last.originating_idx = -1;
        last.needs_to_be_new = true;
        self.pts.len() - 1
    }
    fn fuse_with_next(&mut self) -> usize {
        self.pts[0].originating_idx = -1;
        self.pts[0].needs_to_be_new = true;
        0
    }
    fn fuse_with_both(&mut self) -> usize {
        if self.pts.len() > 1 {
            self.pts.pop();
        }
        self.pts[0].originating_idx = -1;
        self.pts[0].needs_to_be_new = true;
        0
    }
}

#[derive(Copy, Clone, Debug, Default)]
struct RingPoint {
    norm: Point,
    bisector: Point,
    index: usize,
    orig_edge_id: usize,
}

#[derive(Clone, Default)]
struct Ring {
    pts: Vec<RingPoint>,
}

impl Ring {
    fn set_reserve(&mut self, n: usize) {
        self.pts.reserve(n);
    }
    fn rewind(&mut self) {
        self.pts.clear();
    }
    fn num_pts(&self) -> usize {
        self.pts.len()
    }
    fn add_idx(&mut self, index: usize, orig_edge_id: usize) {
        self.pts.push(RingPoint {
            norm: Point::ZERO,
            bisector: Point::ZERO,
            index,
            orig_edge_id,
        });
    }
    fn make_original_ring(&mut self) {
        for p in &mut self.pts {
            p.orig_edge_id = p.index;
        }
    }
    fn init_from_arrays(&mut self, norms: &[Point], bisectors: &[Point]) {
        for (i, p) in self.pts.iter_mut().enumerate() {
            p.norm = norms[i];
            p.bisector = bisectors[i];
        }
    }
    fn init(&mut self, global_pts: &[Point], side: i32) {
        let n = self.pts.len();
        for cur in 0..n {
            let next = (cur + 1) % n;
            let mut v = global_pts[self.pts[next].index] - global_pts[self.pts[cur].index];
            v.normalize();
            self.pts[cur].norm = make_orthog(v, side == SIDE_RIGHT);
        }
        let mut prev = n.wrapping_sub(1);
        for cur in 0..n {
            let mut b = self.pts[cur].norm + self.pts[prev].norm;
            if !b.normalize() {
                b = make_orthog(self.pts[cur].norm, (-side) == SIDE_RIGHT)
                    + make_orthog(self.pts[prev].norm, side == SIDE_RIGHT);
                let _ = b.normalize();
            } else {
                b = -b;
            }
            self.pts[cur].bisector = b;
            prev = cur;
        }
    }
}

#[inline]
fn intersect(p0: Point, n0: Point, p1: Point, n1: Point) -> Option<f32> {
    let v = p1 - p0;
    let perp_dot = n0.x * n1.y - n0.y * n1.x;
    if scalar_nearly_zero(perp_dot, SK_SCALAR_NEARLY_ZERO) {
        return None;
    }
    let t = (v.x * n1.y - v.y * n1.x) / perp_dot;
    if t.is_finite() { Some(t) } else { None }
}

#[inline]
fn perp_intersect(p0: Point, n0: Point, p1: Point, perp: Point) -> Option<f32> {
    let v = p1 - p0;
    let perp_dot = n0.dot(perp);
    if scalar_nearly_zero(perp_dot, SK_SCALAR_NEARLY_ZERO) {
        return None;
    }
    let t = v.dot(perp) / perp_dot;
    if t.is_finite() { Some(t) } else { None }
}

#[inline]
fn duplicate_pt(p0: Point, p1: Point) -> bool {
    Point::distance_to_sqd(p0, p1) < CLOSE_SQD
}

fn points_are_colinear_and_b_is_middle(
    a: Point,
    b: Point,
    c: Point,
    accum_error: &mut f32,
) -> bool {
    let a_to_c = c - a;
    let mut n = Point::new(a_to_c.y, -a_to_c.x);
    n.normalize();

    let dist_b_to_line_ac = (n.dot(b) - n.dot(a)).abs();
    if *accum_error + dist_b_to_line_ac >= CLOSE
        || a_to_c.dot(b - a) <= 0.0
        || a_to_c.dot(c - b) <= 0.0
    {
        false
    } else {
        *accum_error += dist_b_to_line_ac;
        true
    }
}

fn compute_coverage(
    depth: f32,
    initial_depth: f32,
    initial_coverage: f32,
    target_depth: f32,
    target_coverage: f32,
) -> f32 {
    if scalar_nearly_equal(initial_depth, target_depth, SK_SCALAR_NEARLY_ZERO) {
        return target_coverage;
    }
    let result = (depth - initial_depth) / (target_depth - initial_depth)
        * (target_coverage - initial_coverage)
        + initial_coverage;
    pin_f32(result, 0.0, 1.0)
}

#[inline]
fn all_points_eq(pts: &[Point]) -> bool {
    if pts.len() <= 1 {
        return true;
    }
    let first = pts[0];
    pts[1..].iter().all(|&p| p == first)
}

/// Output of `AAConvexTessellator::tessellate`.
#[derive(Debug, Default)]
pub struct AAConvexTessellatorOutput {
    pub pts: Vec<Point>,
    pub coverages: Vec<f32>,
    pub indices: Vec<i32>,
    pub side: i32,
}

/// Complete safe Rust port of `GrAAConvexTessellator`.
pub struct AAConvexTessellator {
    pts: Vec<Point>,
    coverages: Vec<f32>,
    movable: Vec<bool>,
    curve_state: Vec<CurveState>,
    norms: Vec<Point>,
    bisectors: Vec<Point>,
    side: i32,
    indices: Vec<i32>,
    initial_ring: Ring,
    candidate_verts: CandidateVerts,
    stroke_width: f32,
    style: StrokeStyle,
    join: PaintJoin,
    miter_limit: f32,
    accum_linear_error: f32,
    point_buffer: Vec<Point>,
}

impl AAConvexTessellator {
    pub fn new(style: StrokeStyle, stroke_width: f32, join: PaintJoin, miter_limit: f32) -> Self {
        Self {
            pts: Vec::new(),
            coverages: Vec::new(),
            movable: Vec::new(),
            curve_state: Vec::new(),
            norms: Vec::new(),
            bisectors: Vec::new(),
            side: SIDE_ON,
            indices: Vec::new(),
            initial_ring: Ring::default(),
            candidate_verts: CandidateVerts::default(),
            stroke_width,
            style,
            join,
            miter_limit,
            accum_linear_error: 0.0,
            point_buffer: Vec::new(),
        }
    }

    pub fn into_output(self) -> AAConvexTessellatorOutput {
        AAConvexTessellatorOutput {
            pts: self.pts,
            coverages: self.coverages,
            indices: self.indices,
            side: self.side,
        }
    }

    fn add_pt(&mut self, pt: Point, coverage: f32, movable: bool, curve: CurveState) -> usize {
        let idx = self.pts.len();
        self.pts.push(pt);
        self.coverages.push(coverage);
        self.movable.push(movable);
        self.curve_state.push(curve);
        idx
    }

    fn pop_last_pt(&mut self) {
        self.pts.pop();
        self.coverages.pop();
        self.movable.pop();
        self.curve_state.pop();
    }

    fn pop_first_pt_shuffle(&mut self) {
        self.pts.swap_remove(0);
        self.coverages.swap_remove(0);
        self.movable.swap_remove(0);
        self.curve_state.swap_remove(0);
    }

    fn update_pt(&mut self, index: usize, pt: Point, coverage: f32) {
        debug_assert!(self.movable[index]);
        self.pts[index] = pt;
        self.coverages[index] = coverage;
    }

    fn add_tri(&mut self, i0: usize, i1: usize, i2: usize) {
        if i0 == i1 || i1 == i2 || i2 == i0 {
            return;
        }
        self.indices.push(i0 as i32);
        self.indices.push(i1 as i32);
        self.indices.push(i2 as i32);
    }

    fn compute_normals(&mut self) {
        let n = self.pts.len();
        self.norms.resize(n, Point::ZERO);
        let first_edge = self.pts[1] - self.pts[0];
        let last_edge = self.pts[0] - self.pts[n - 1];
        let cross = first_edge.cross(last_edge);
        self.side = if cross > 0.0 { SIDE_RIGHT } else { SIDE_LEFT };

        let to_norm = |v: Point, side: i32| {
            let mut nm = make_orthog(v, side == SIDE_RIGHT);
            let _ = nm.normalize();
            nm
        };

        self.norms[0] = to_norm(first_edge, self.side);
        for cur in 1..(n - 1) {
            self.norms[cur] = to_norm(self.pts[cur + 1] - self.pts[cur], self.side);
        }
        self.norms[n - 1] = to_norm(last_edge, self.side);
    }

    fn compute_bisectors(&mut self) {
        let n = self.norms.len();
        self.bisectors.resize(n, Point::ZERO);
        let mut prev = n - 1;
        for cur in 0..n {
            let mut b = self.norms[cur] + self.norms[prev];
            if !b.normalize() {
                b = make_orthog(self.norms[cur], (-self.side) == SIDE_RIGHT)
                    + make_orthog(self.norms[prev], self.side == SIDE_RIGHT);
                let _ = b.normalize();
            } else {
                b = -b;
            }
            self.bisectors[cur] = b;

            if self.curve_state[prev] == CurveState::Indeterminate {
                if self.curve_state[cur] == CurveState::Sharp {
                    self.curve_state[prev] = CurveState::Sharp;
                } else if self.norms[cur].dot(self.norms[prev]).abs() > CURVE_CONNECTION_THRESHOLD {
                    self.curve_state[prev] = CurveState::Curve;
                    self.curve_state[cur] = CurveState::Curve;
                } else {
                    self.curve_state[prev] = CurveState::Sharp;
                    self.curve_state[cur] = CurveState::Sharp;
                }
            }
            prev = cur;
        }
    }

    fn compute_depth_from_edge(&self, edge_idx: usize, p: Point) -> f32 {
        let v = p - self.pts[edge_idx];
        -self.norms[edge_idx].dot(v)
    }

    fn compute_pt_along_bisector(
        &self,
        start_idx: usize,
        bisector: Point,
        edge_idx: usize,
        desired_depth: f32,
    ) -> Option<Point> {
        let norm = self.norms[edge_idx];
        let t = perp_intersect(self.pts[start_idx], bisector, self.pts[edge_idx], norm)?;
        let new_p = if scalar_nearly_equal(t, 0.0, SK_SCALAR_NEARLY_ZERO) {
            self.pts[start_idx]
        } else if t < 0.0 {
            self.pts[start_idx] + bisector.scale(t)
        } else {
            return None;
        };

        let dot = bisector.dot(norm);
        let t2 = -desired_depth / dot;
        Some(new_p + bisector.scale(t2))
    }

    fn line_to(&mut self, p: Point, curve: CurveState) {
        if !self.pts.is_empty() && duplicate_pt(p, *self.pts.last().unwrap()) {
            return;
        }
        if self.pts.len() >= 2
            && points_are_colinear_and_b_is_middle(
                self.pts[self.pts.len() - 2],
                *self.pts.last().unwrap(),
                p,
                &mut self.accum_linear_error,
            )
        {
            self.pop_last_pt();
            if duplicate_pt(p, *self.pts.last().unwrap()) {
                return;
            }
        } else {
            self.accum_linear_error = 0.0;
        }
        let initial_cov = if self.style == StrokeStyle::Fill { 0.5 } else { 1.0 };
        self.add_pt(p, initial_cov, false, curve);
    }

    fn quad_to_dev(&mut self, pts: &[Point; 3]) {
        let max_count = quadratic_point_count(pts, QUAD_TOLERANCE);
        self.point_buffer.clear();
        self.point_buffer.reserve(max_count as usize);
        let mut buf = std::mem::take(&mut self.point_buffer);
        let count = generate_quadratic_points(
            pts[0],
            pts[1],
            pts[2],
            QUAD_TOLERANCE_SQD,
            &mut buf,
            max_count,
        ) as usize;
        for i in 0..(count - 1) {
            self.line_to(buf[i], CurveState::Curve);
        }
        self.line_to(
            buf[count - 1],
            if count == 1 {
                CurveState::Sharp
            } else {
                CurveState::Indeterminate
            },
        );
        self.point_buffer = buf;
    }

    fn cubic_to(&mut self, m: &Matrix, src_pts: &[Point; 4]) {
        let mut pts = [Point::ZERO; 4];
        m.map_points(&mut pts, src_pts);
        let max_count = cubic_point_count(&pts, CUBIC_TOLERANCE);
        self.point_buffer.clear();
        self.point_buffer.reserve(max_count as usize);
        let mut buf = std::mem::take(&mut self.point_buffer);
        let count = generate_cubic_points(
            pts[0],
            pts[1],
            pts[2],
            pts[3],
            CUBIC_TOLERANCE_SQD,
            &mut buf,
            max_count,
        ) as usize;
        for i in 0..(count - 1) {
            self.line_to(buf[i], CurveState::Curve);
        }
        self.line_to(
            buf[count - 1],
            if count == 1 {
                CurveState::Sharp
            } else {
                CurveState::Indeterminate
            },
        );
        self.point_buffer = buf;
    }

    fn conic_to(&mut self, m: &Matrix, src_pts: &[Point; 3], w: f32) {
        let mut pts = [Point::ZERO; 3];
        m.map_points(&mut pts, src_pts);
        let conic = Conic { pts, w };
        let pow2 = conic.compute_quad_pow2(CONIC_TOLERANCE);
        let quad_count = 1usize << (pow2 as u32);
        let mut quad_buf = vec![Point::ZERO; 2 * quad_count + 1];
        let count = conic.chop_into_quads_pow2(&mut quad_buf, pow2) as usize;
        let mut last_point = quad_buf[0];
        let mut idx = 1usize;
        for i in 0..count {
            let quad_pts = [
                last_point,
                quad_buf[idx],
                if i == count - 1 {
                    pts[2]
                } else {
                    quad_buf[idx + 1]
                },
            ];
            self.quad_to_dev(&quad_pts);
            last_point = quad_pts[2];
            idx += 2;
        }
    }

    fn extract_from_path(
        &mut self,
        m: &Matrix,
        bounds: &Rect,
        verbs: &[u8],
        pts: &[Point],
        weights: &[f32],
    ) -> bool {
        let mapped_bounds = if let Some((b, _)) = m.map_rect_non_perspective(*bounds) {
            b
        } else {
            let mut quad = bounds.to_quad();
            m.map_points_in_place(&mut quad);
            let mut b = Rect::make_empty();
            b.set_bounds_no_check(&quad);
            b
        };
        if !mapped_bounds.is_finite() {
            return false;
        }

        let pt_count = pts.len() as i32;
        let Some(indices_alloc) = pt_count.checked_mul(18).and_then(|v| v.checked_add(6)) else {
            return false;
        };
        if indices_alloc < 0 {
            return false;
        }

        self.pts.reserve(5 * pts.len());
        self.coverages.reserve(5 * pts.len());
        self.movable.reserve(5 * pts.len());
        self.indices.reserve(indices_alloc as usize);

        self.accum_linear_error = 0.0;

        // Exact mirror of `SkPathEdgeIter`
        let mut pt_idx = 0usize;
        let mut wt_idx = 0usize;
        let mut move_pt = Point::ZERO;
        let mut needs_close_line = false;

        let emit_line = |this: &mut Self, p0: Point, p1: Point| {
            if p0 != p1 {
                let mp = matrix_map_point(m, p1);
                this.line_to(mp, CurveState::Sharp);
            }
        };

        for &verb in verbs {
            match verb {
                0 => {
                    // kMove
                    if needs_close_line {
                        emit_line(self, pts[pt_idx - 1], move_pt);
                        needs_close_line = false;
                    }
                    move_pt = pts[pt_idx];
                    pt_idx += 1;
                }
                1 => {
                    // kLine
                    let p0 = pts[pt_idx - 1];
                    let p1 = pts[pt_idx];
                    pt_idx += 1;
                    needs_close_line = true;
                    emit_line(self, p0, p1);
                }
                2 => {
                    // kQuad
                    let seg = [pts[pt_idx - 1], pts[pt_idx], pts[pt_idx + 1]];
                    pt_idx += 2;
                    needs_close_line = true;
                    if !all_points_eq(&seg) {
                        let mut mapped = [Point::ZERO; 3];
                        m.map_points(&mut mapped, &seg);
                        self.quad_to_dev(&mapped);
                    }
                }
                3 => {
                    // kConic
                    let seg = [pts[pt_idx - 1], pts[pt_idx], pts[pt_idx + 1]];
                    let w = weights[wt_idx];
                    pt_idx += 2;
                    wt_idx += 1;
                    needs_close_line = true;
                    if !all_points_eq(&seg) {
                        self.conic_to(m, &seg, w);
                    }
                }
                4 => {
                    // kCubic
                    let seg = [
                        pts[pt_idx - 1],
                        pts[pt_idx],
                        pts[pt_idx + 1],
                        pts[pt_idx + 2],
                    ];
                    pt_idx += 3;
                    needs_close_line = true;
                    if !all_points_eq(&seg) {
                        self.cubic_to(m, &seg);
                    }
                }
                5 => {
                    // kClose
                    if needs_close_line {
                        emit_line(self, pts[pt_idx - 1], move_pt);
                        needs_close_line = false;
                    }
                }
                _ => {}
            }
        }
        if needs_close_line {
            emit_line(self, pts[pt_idx - 1], move_pt);
        }

        if self.pts.len() < 2 {
            return false;
        }

        if duplicate_pt(*self.pts.last().unwrap(), self.pts[0]) {
            self.pop_last_pt();
        }

        self.accum_linear_error = 0.0;
        let mut no_removals = false;
        while !no_removals && self.pts.len() >= 3 {
            let n = self.pts.len();
            if points_are_colinear_and_b_is_middle(
                self.pts[n - 2],
                self.pts[n - 1],
                self.pts[0],
                &mut self.accum_linear_error,
            ) {
                self.pop_last_pt();
            } else if points_are_colinear_and_b_is_middle(
                self.pts[n - 1],
                self.pts[0],
                self.pts[1],
                &mut self.accum_linear_error,
            ) {
                self.pop_first_pt_shuffle();
            } else {
                no_removals = true;
            }
        }

        if self.pts.len() >= 3 {
            self.compute_normals();
            self.compute_bisectors();
        } else if self.pts.len() == 2 {
            if self.style == StrokeStyle::Fill {
                return false;
            }
            self.side = SIDE_LEFT;
            let mut n0 = make_orthog(self.pts[1] - self.pts[0], self.side == SIDE_RIGHT);
            n0.normalize();
            self.norms.push(n0);
            self.norms.push(-n0);
            self.bisectors.push(Point::ZERO);
            self.bisectors.push(Point::ZERO);
        } else {
            return false;
        }

        let n = self.pts.len();
        self.candidate_verts.set_reserve(n);
        self.initial_ring.set_reserve(n);
        for i in 0..n {
            self.initial_ring.add_idx(i, i);
        }
        self.initial_ring.init_from_arrays(&self.norms, &self.bisectors);
        true
    }

    fn fan_ring(&mut self, ring: &Ring) {
        let start_idx = ring.pts[0].index;
        let n = ring.num_pts();
        if n < 2 {
            return;
        }
        for cur in (0..=(n - 2)).rev() {
            self.add_tri(start_idx, ring.pts[cur].index, ring.pts[cur + 1].index);
        }
    }

    fn terminate(&mut self, ring: &Ring) {
        if self.style != StrokeStyle::Stroke && ring.num_pts() > 0 {
            self.fan_ring(ring);
        }
    }

    fn create_outer_ring(
        &mut self,
        previous_ring: &Ring,
        outset: f32,
        coverage: f32,
        next_ring: &mut Ring,
    ) {
        let num_pts = previous_ring.num_pts();
        if num_pts == 0 {
            return;
        }

        let mut prev = num_pts - 1;
        let mut last_perp_idx = 0usize;
        let mut first_perp_idx = 0usize;

        let outset_sq = outset * outset;
        let mut miter_limit_sq = outset * self.miter_limit;
        miter_limit_sq *= miter_limit_sq;

        for cur in 0..num_pts {
            let original_idx = previous_ring.pts[cur].index;
            let normal1 = previous_ring.pts[prev].norm;
            let perp1 = normal1.scale(outset) + self.pts[original_idx];

            let normal2 = previous_ring.pts[cur].norm;
            let perp2 = normal2.scale(outset) + self.pts[original_idx];

            let curve = self.curve_state[original_idx];
            let perp1_idx = self.add_pt(perp1, coverage, false, curve);
            next_ring.add_idx(perp1_idx, original_idx);

            let perp2_idx = if duplicate_pt(perp2, self.pts[perp1_idx]) {
                perp1_idx
            } else {
                self.add_pt(perp2, coverage, false, curve)
            };

            if perp2_idx != perp1_idx {
                if curve == CurveState::Curve {
                    let dot_prod = normal1.dot(normal2);
                    if dot_prod < ROUND_CAP_THRESHOLD {
                        let mut miter = previous_ring.pts[cur].bisector;
                        miter.set_length_in_place(-outset);
                        miter += self.pts[original_idx];
                        if !duplicate_pt(miter, self.pts[perp1_idx]) {
                            let miter_idx =
                                self.add_pt(miter, coverage, false, CurveState::Sharp);
                            next_ring.add_idx(miter_idx, original_idx);
                            self.add_tri(original_idx, perp1_idx, miter_idx);
                            self.add_tri(original_idx, miter_idx, perp2_idx);
                        }
                    } else {
                        self.add_tri(original_idx, perp1_idx, perp2_idx);
                    }
                } else {
                    match self.join {
                        PaintJoin::Miter => {
                            let mut miter = previous_ring.pts[cur].bisector;
                            let dot_prod = normal1.dot(normal2);
                            let sin_half_angle_sq = cpp_max_f32((1.0 + dot_prod) / 2.0, 0.0);
                            let length_sq = outset_sq / sin_half_angle_sq;
                            if length_sq > miter_limit_sq {
                                self.add_tri(original_idx, perp1_idx, perp2_idx);
                            } else {
                                miter.set_length_in_place(-length_sq.sqrt());
                                miter += self.pts[original_idx];
                                if !duplicate_pt(miter, self.pts[perp1_idx]) {
                                    let miter_idx =
                                        self.add_pt(miter, coverage, false, CurveState::Sharp);
                                    next_ring.add_idx(miter_idx, original_idx);
                                    self.add_tri(original_idx, perp1_idx, miter_idx);
                                    self.add_tri(original_idx, miter_idx, perp2_idx);
                                } else {
                                    self.add_tri(original_idx, perp1_idx, perp2_idx);
                                }
                            }
                        }
                        PaintJoin::Bevel | PaintJoin::Round => {
                            self.add_tri(original_idx, perp1_idx, perp2_idx);
                        }
                    }
                }
                next_ring.add_idx(perp2_idx, original_idx);
            }

            if cur == 0 {
                first_perp_idx = perp1_idx;
            } else {
                let prev_idx = previous_ring.pts[prev].index;
                self.add_tri(prev_idx, perp1_idx, original_idx);
                self.add_tri(prev_idx, last_perp_idx, perp1_idx);
            }

            last_perp_idx = perp2_idx;
            prev = cur;
        }

        let last_idx = previous_ring.pts[num_pts - 1].index;
        self.add_tri(last_idx, first_perp_idx, previous_ring.pts[0].index);
        self.add_tri(last_idx, last_perp_idx, first_perp_idx);
    }

    #[allow(clippy::too_many_arguments)]
    fn create_inset_ring(
        &mut self,
        last_ring: &Ring,
        next_ring: &mut Ring,
        initial_depth: f32,
        initial_coverage: f32,
        target_depth: f32,
        target_coverage: f32,
        force_new: bool,
    ) -> bool {
        let mut done = false;
        self.candidate_verts.rewind();

        let mut min_dist = f32::MAX;
        let mut min_t = 0.0_f32;
        let mut min_edge_idx: i32 = -1;

        let n = last_ring.num_pts();
        for cur in 0..n {
            let next = (cur + 1) % n;
            let Some(t) = intersect(
                self.pts[last_ring.pts[cur].index],
                last_ring.pts[cur].bisector,
                self.pts[last_ring.pts[next].index],
                last_ring.pts[next].bisector,
            ) else {
                continue;
            };
            if t <= 0.0 {
                continue;
            }
            let dist = -t * last_ring.pts[cur].norm.dot(last_ring.pts[cur].bisector);
            if min_dist > dist {
                min_dist = dist;
                min_t = t;
                min_edge_idx = cur as i32;
            }
        }

        if min_edge_idx == -1 {
            return false;
        }
        let min_edge = min_edge_idx as usize;
        let new_pt_min =
            self.pts[last_ring.pts[min_edge].index] + last_ring.pts[min_edge].bisector.scale(min_t);
        let mut depth =
            self.compute_depth_from_edge(last_ring.pts[min_edge].orig_edge_id, new_pt_min);
        if depth >= target_depth {
            depth = target_depth;
            done = true;
        }

        let mut dst = vec![0usize; n];

        let Some(new_pt0) = self.compute_pt_along_bisector(
            last_ring.pts[0].index,
            last_ring.pts[0].bisector,
            last_ring.pts[0].orig_edge_id,
            depth,
        ) else {
            self.terminate(last_ring);
            return true;
        };
        dst[0] = self.candidate_verts.add_new_pt(
            new_pt0,
            last_ring.pts[0].index as i32,
            last_ring.pts[0].orig_edge_id as i32,
            !self.movable[last_ring.pts[0].index],
        );

        for cur in 1..(n - 1) {
            let Some(new_pt) = self.compute_pt_along_bisector(
                last_ring.pts[cur].index,
                last_ring.pts[cur].bisector,
                last_ring.pts[cur].orig_edge_id,
                depth,
            ) else {
                self.terminate(last_ring);
                return true;
            };
            if !duplicate_pt(new_pt, self.candidate_verts.last_point()) {
                dst[cur] = self.candidate_verts.add_new_pt(
                    new_pt,
                    last_ring.pts[cur].index as i32,
                    last_ring.pts[cur].orig_edge_id as i32,
                    !self.movable[last_ring.pts[cur].index],
                );
            } else {
                dst[cur] = self
                    .candidate_verts
                    .fuse_with_prior(last_ring.pts[cur].orig_edge_id as i32);
            }
        }

        let cur = n - 1;
        let Some(new_pt_last) = self.compute_pt_along_bisector(
            last_ring.pts[cur].index,
            last_ring.pts[cur].bisector,
            last_ring.pts[cur].orig_edge_id,
            depth,
        ) else {
            self.terminate(last_ring);
            return true;
        };
        let dup_prev = duplicate_pt(new_pt_last, self.candidate_verts.last_point());
        let dup_next = duplicate_pt(new_pt_last, self.candidate_verts.first_point());

        if !dup_prev && !dup_next {
            dst[cur] = self.candidate_verts.add_new_pt(
                new_pt_last,
                last_ring.pts[cur].index as i32,
                last_ring.pts[cur].orig_edge_id as i32,
                !self.movable[last_ring.pts[cur].index],
            );
        } else if dup_prev && !dup_next {
            dst[cur] = self
                .candidate_verts
                .fuse_with_prior(last_ring.pts[cur].orig_edge_id as i32);
        } else if !dup_prev && dup_next {
            dst[cur] = self.candidate_verts.fuse_with_next();
        } else {
            let dup_prev_vs_next = duplicate_pt(
                self.candidate_verts.first_point(),
                self.candidate_verts.last_point(),
            );
            if !dup_prev_vs_next {
                dst[cur] = self
                    .candidate_verts
                    .fuse_with_prior(last_ring.pts[cur].orig_edge_id as i32);
            } else {
                let fused = self.candidate_verts.fuse_with_both();
                dst[cur] = fused;
                let target_idx = dst[cur - 1];
                let mut i = cur - 1;
                loop {
                    if dst[i] != target_idx {
                        break;
                    }
                    dst[i] = fused;
                    if i == 0 {
                        break;
                    }
                    i -= 1;
                }
            }
        }

        let cand_count = self.candidate_verts.num_pts();
        for i in 0..cand_count {
            let cp = self.candidate_verts.pts[i];
            let new_idx = if cp.needs_to_be_new || force_new {
                let cov = compute_coverage(
                    depth,
                    initial_depth,
                    initial_coverage,
                    target_depth,
                    target_coverage,
                );
                self.add_pt(cp.pt, cov, cp.originating_idx != -1, CurveState::Sharp)
            } else {
                let orig = cp.originating_idx as usize;
                self.update_pt(orig, cp.pt, target_coverage);
                orig
            };
            next_ring.add_idx(new_idx, cp.orig_edge_id as usize);
        }

        for d in &mut dst {
            *d = next_ring.pts[*d].index;
        }

        for i in 0..n {
            let next = (i + 1) % n;
            self.add_tri(last_ring.pts[i].index, last_ring.pts[next].index, dst[next]);
            self.add_tri(last_ring.pts[i].index, dst[next], dst[i]);
        }

        if done && self.style != StrokeStyle::Stroke {
            self.fan_ring(next_ring);
        }
        if next_ring.num_pts() < 3 {
            done = true;
        }
        done
    }

    fn create_inset_rings(
        &mut self,
        previous_ring: &Ring,
        initial_depth: f32,
        initial_coverage: f32,
        target_depth: f32,
        target_coverage: f32,
    ) -> Option<Ring> {
        const MAX_NUM_RINGS: usize = 8;
        if previous_ring.num_pts() < 3 {
            return None;
        }
        let mut current = previous_ring.clone();
        let mut next = Ring::default();
        let mut completed = false;
        for i in 0..MAX_NUM_RINGS {
            next.set_reserve(self.initial_ring.num_pts());
            next.rewind();
            let done = self.create_inset_ring(
                &current,
                &mut next,
                initial_depth,
                initial_coverage,
                target_depth,
                target_coverage,
                i == 0,
            );
            std::mem::swap(&mut current, &mut next);
            if done {
                completed = true;
                break;
            }
            current.init(&self.pts, self.side);
        }
        if !completed {
            self.terminate(&current);
            return None;
        }
        if current.num_pts() >= 3 {
            current.init(&self.pts, self.side);
            Some(current)
        } else {
            None
        }
    }

    /// Port of `GrAAConvexTessellator::tessellate`.
    pub fn tessellate(
        &mut self,
        m: &Matrix,
        bounds: &Rect,
        verbs: &[u8],
        pts: &[Point],
        weights: &[f32],
    ) -> bool {
        if !self.extract_from_path(m, bounds, verbs, pts, weights) {
            return false;
        }

        let coverage = 1.0_f32;
        let mut scale_factor = 0.0_f32;

        if self.style == StrokeStyle::StrokeAndFill {
            scale_factor = m.get_max_scale();
            let effective_stroke_width = scale_factor * self.stroke_width;
            let init_ring = self.initial_ring.clone();
            let mut outer_stroke_and_aa = Ring::default();
            self.create_outer_ring(
                &init_ring,
                effective_stroke_width / 2.0 + ANTIALIASING_RADIUS,
                0.0,
                &mut outer_stroke_and_aa,
            );

            self.indices.clear();
            outer_stroke_and_aa.init(&self.pts, self.side);
            outer_stroke_and_aa.make_original_ring();

            let extra = outer_stroke_and_aa.num_pts();
            self.norms.resize(self.norms.len() + extra, Point::ZERO);
            for i in 0..outer_stroke_and_aa.num_pts() {
                self.norms[outer_stroke_and_aa.pts[i].index] = outer_stroke_and_aa.pts[i].norm;
            }

            self.bisectors.clear();
            let _ = self.create_inset_rings(
                &outer_stroke_and_aa,
                0.0,
                0.0,
                2.0 * ANTIALIASING_RADIUS,
                1.0,
            );
            return true;
        }

        let init_ring = self.initial_ring.clone();
        if self.style == StrokeStyle::Stroke {
            scale_factor = m.get_max_scale();
            let effective_stroke_width = scale_factor * self.stroke_width;
            let mut outer_stroke_ring = Ring::default();
            self.create_outer_ring(
                &init_ring,
                effective_stroke_width / 2.0 - ANTIALIASING_RADIUS,
                coverage,
                &mut outer_stroke_ring,
            );
            outer_stroke_ring.init(&self.pts, self.side);
            let mut outer_aa_ring = Ring::default();
            self.create_outer_ring(
                &outer_stroke_ring,
                ANTIALIASING_RADIUS * 2.0,
                0.0,
                &mut outer_aa_ring,
            );
        } else {
            let mut outer_aa_ring = Ring::default();
            self.create_outer_ring(&init_ring, ANTIALIASING_RADIUS, 0.0, &mut outer_aa_ring);
        }

        self.bisectors.clear();
        if self.style == StrokeStyle::Stroke && init_ring.num_pts() > 2 {
            let effective_stroke_width = scale_factor * self.stroke_width;
            let stroke_depth = effective_stroke_width / 2.0 - ANTIALIASING_RADIUS;
            if let Some(inset_stroke_ring) =
                self.create_inset_rings(&init_ring, 0.0, coverage, stroke_depth, coverage)
            {
                let _ = self.create_inset_rings(
                    &inset_stroke_ring,
                    stroke_depth,
                    coverage,
                    stroke_depth + ANTIALIASING_RADIUS * 2.0,
                    0.0,
                );
            }
        } else {
            let _ = self.create_inset_rings(&init_ring, 0.0, 0.5, ANTIALIASING_RADIUS, 1.0);
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aa_convex_fill_square() {
        let mut tess = AAConvexTessellator::new(StrokeStyle::Fill, -1.0, PaintJoin::Bevel, 0.0);
        // Move(0,0), Line(100,0), Line(100,100), Line(0,100), Close
        let verbs = [0u8, 1, 1, 1, 5];
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 100.0),
            Point::new(0.0, 100.0),
        ];
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert!(tess.tessellate(&Matrix::identity(), &bounds, &verbs, &pts, &[]));
        let out = tess.into_output();
        assert!(out.pts.len() >= 12);
        assert!(!out.indices.is_empty() && out.indices.len() % 3 == 0);
        assert_eq!(out.pts.len(), out.coverages.len());
        // Should have outer vertices with coverage 0.0 and inner vertices with coverage 1.0
        assert!(out.coverages.iter().any(|&c| c == 0.0));
        assert!(out.coverages.iter().any(|&c| c == 1.0));
    }

    #[test]
    fn test_aa_convex_stroke_and_fill_miter() {
        let mut tess =
            AAConvexTessellator::new(StrokeStyle::StrokeAndFill, 4.0, PaintJoin::Miter, 4.0);
        let verbs = [0u8, 1, 1, 5];
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(25.0, 50.0),
        ];
        let bounds = Rect::new(0.0, 0.0, 50.0, 50.0);
        assert!(tess.tessellate(&Matrix::identity(), &bounds, &verbs, &pts, &[]));
        let out = tess.into_output();
        assert!(!out.indices.is_empty() && out.indices.len() % 3 == 0);
        assert!(out.coverages.iter().any(|&c| c == 0.0));
        assert!(out.coverages.iter().any(|&c| c == 1.0));
    }

    #[test]
    fn test_aa_convex_stroke_degenerate_line() {
        let mut tess = AAConvexTessellator::new(StrokeStyle::Stroke, 6.0, PaintJoin::Bevel, 0.0);
        let verbs = [0u8, 1];
        let pts = [Point::new(10.0, 10.0), Point::new(80.0, 10.0)];
        let bounds = Rect::new(10.0, 10.0, 80.0, 10.0);
        assert!(tess.tessellate(&Matrix::identity(), &bounds, &verbs, &pts, &[]));
        let out = tess.into_output();
        assert!(!out.indices.is_empty() && out.indices.len() % 3 == 0);
    }

    #[test]
    fn test_aa_convex_curves_quad_cubic_conic() {
        let mut tess = AAConvexTessellator::new(StrokeStyle::Fill, -1.0, PaintJoin::Bevel, 0.0);
        // Rounded triangle using quad, conic, cubic
        let verbs = [0u8, 2, 3, 4, 5];
        let pts = [
            Point::new(0.0, 50.0),
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 50.0),
            Point::new(100.0, 100.0),
            Point::new(0.0, 100.0),
            Point::new(0.0, 50.0),
        ];
        let weights = [0.70710678_f32];
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert!(tess.tessellate(&Matrix::identity(), &bounds, &verbs, &pts, &weights));
        let out = tess.into_output();
        assert!(!out.indices.is_empty() && out.indices.len() % 3 == 0);
    }
}
