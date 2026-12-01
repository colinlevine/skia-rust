//! Safe Rust port of all 5 Ganesh tessellation files:
//! - `src/gpu/ganesh/tessellate/GrTessellationShader.cpp`
//! - `src/gpu/ganesh/tessellate/GrPathTessellationShader.cpp`
//! - `src/gpu/ganesh/tessellate/GrStrokeTessellationShader.cpp`
//! - `src/gpu/ganesh/tessellate/PathTessellator.cpp`
//! - `src/gpu/ganesh/tessellate/StrokeTessellator.cpp`

use crate::matrix_map_vector;
use crate::shape::{PaintCap, PaintJoin};
use skia_rs_color::color::Color4f;
use skia_rs_geometry::geometry::{
    chop_cubic_at_1, chop_cubic_at_2, eval_quad_at, find_quad_mid_tangent, Conic,
};
use skia_rs_geometry::matrix::{MSCALE_X, MSCALE_Y, MSKEW_X, MSKEW_Y, MTRANS_X, MTRANS_Y};
use skia_rs_geometry::{cpp_max_f32, cpp_min_f32, Matrix, Point, SK_SCALAR_PI};
use skia_rs_gpu_shared::tessellation::{
    calc_num_radial_segments_per_radian, conic_has_cusp, find_cubic_convex_180_chops,
    num_curve_triangles_at_resolve_level, wangs_formula, MAX_PARAMETRIC_SEGMENTS_P4,
    MAX_RESOLVE_LEVEL, MAX_SEGMENTS_PER_CURVE_P4, PRECISION,
};
use std::collections::VecDeque;

// ============================================================================
// PatchAttribs & constants (from `src/gpu/tessellate/Tessellation.h`)
// ============================================================================

pub const PATCH_ATTRIB_NONE: u32 = 0;
pub const PATCH_ATTRIB_JOIN_CONTROL_POINT: u32 = 1 << 0;
pub const PATCH_ATTRIB_FAN_POINT: u32 = 1 << 1;
pub const PATCH_ATTRIB_STROKE_PARAMS: u32 = 1 << 2;
pub const PATCH_ATTRIB_COLOR: u32 = 1 << 3;
pub const PATCH_ATTRIB_PAINT_DEPTH: u32 = 1 << 4;
pub const PATCH_ATTRIB_EXPLICIT_CURVE_TYPE: u32 = 1 << 5;
pub const PATCH_ATTRIB_WIDE_COLOR_IF_ENABLED: u32 = 1 << 6;
pub const PATCH_ATTRIB_SSBO_INDEX: u32 = 1 << 7;

pub const CUBIC_CURVE_TYPE: f32 = 0.0;
pub const CONIC_CURVE_TYPE: f32 = 1.0;
pub const TRIANGULAR_CONIC_CURVE_TYPE: f32 = 2.0;

pub const FIXED_COUNT_STROKES_MAX_EDGES: i32 = (1 << 14) - 1;
pub const FIXED_COUNT_STROKES_MAX_EDGES_NO_VERTEX_IDS: i32 = 1024;

#[inline]
pub const fn patch_attribs_stride(attribs: u32) -> usize {
    (if (attribs & PATCH_ATTRIB_JOIN_CONTROL_POINT) != 0 { 8 } else { 0 })
        + (if (attribs & PATCH_ATTRIB_FAN_POINT) != 0 { 8 } else { 0 })
        + (if (attribs & PATCH_ATTRIB_STROKE_PARAMS) != 0 { 8 } else { 0 })
        + (if (attribs & PATCH_ATTRIB_COLOR) != 0 {
            if (attribs & PATCH_ATTRIB_WIDE_COLOR_IF_ENABLED) != 0 { 16 } else { 4 }
        } else {
            0
        })
        + (if (attribs & PATCH_ATTRIB_PAINT_DEPTH) != 0 { 4 } else { 0 })
        + (if (attribs & PATCH_ATTRIB_EXPLICIT_CURVE_TYPE) != 0 { 4 } else { 0 })
        + (if (attribs & PATCH_ATTRIB_SSBO_INDEX) != 0 { 4 } else { 0 })
}

#[inline]
pub const fn patch_stride(attribs: u32) -> usize {
    32 + patch_attribs_stride(attribs)
}

#[inline]
pub const fn num_fixed_edges_in_join_enum(join: PaintJoin) -> i32 {
    match join {
        PaintJoin::Miter => 4,
        PaintJoin::Round | PaintJoin::Bevel => 3,
    }
}

#[inline]
pub fn get_join_type(join: PaintJoin, miter_limit: f32) -> f32 {
    match join {
        PaintJoin::Round => -1.0,
        PaintJoin::Bevel => 0.0,
        PaintJoin::Miter => miter_limit,
    }
}

#[derive(Copy, Clone, Debug, Default)]
pub struct StrokeParams {
    pub radius: f32,
    pub join_type: f32,
}

impl StrokeParams {
    pub fn from_stroke(width: f32, join: PaintJoin, miter_limit: f32) -> Self {
        Self {
            radius: width * 0.5,
            join_type: get_join_type(join, miter_limit),
        }
    }

    #[inline]
    pub fn num_fixed_edges_in_join(&self) -> i32 {
        if self.join_type > 0.0 { 4 } else { 3 }
    }
}

// ============================================================================
// LinearTolerances & FixedCount heuristics
// ============================================================================

#[derive(Copy, Clone, Debug)]
pub struct LinearTolerances {
    num_parametric_segments_p4: f32,
    num_radial_segments_per_radian: f32,
    edges_in_joins: i32,
}

impl Default for LinearTolerances {
    fn default() -> Self {
        Self {
            num_parametric_segments_p4: 1.0,
            num_radial_segments_per_radian: 0.0,
            edges_in_joins: 0,
        }
    }
}

impl LinearTolerances {
    #[inline]
    pub fn num_parametric_segments_p4(&self) -> f32 {
        self.num_parametric_segments_p4
    }

    #[inline]
    pub fn required_resolve_level(&self) -> i32 {
        wangs_formula::nextlog16(self.num_parametric_segments_p4)
    }

    #[inline]
    pub fn required_stroke_edges(&self) -> i32 {
        let max_radial = ((self.num_radial_segments_per_radian * SK_SCALAR_PI).ceil() as i32).max(1);
        let max_parametric = wangs_formula::root4(self.num_parametric_segments_p4).ceil() as i32;
        self.edges_in_joins + max_radial + max_parametric
    }

    #[inline]
    pub fn set_parametric_segments(&mut self, n4: f32) {
        self.num_parametric_segments_p4 = n4;
    }

    pub fn set_stroke(&mut self, stroke_params: StrokeParams, max_scale: f32) {
        let approx_dev_stroke_radius = if stroke_params.radius == 0.0 {
            0.5
        } else {
            stroke_params.radius * max_scale
        };
        self.num_radial_segments_per_radian =
            calc_num_radial_segments_per_radian(approx_dev_stroke_radius);
        self.edges_in_joins = stroke_params.num_fixed_edges_in_join();
        if stroke_params.join_type < 0.0 && self.num_radial_segments_per_radian > 0.0 {
            self.edges_in_joins +=
                ((self.num_radial_segments_per_radian * SK_SCALAR_PI).ceil() as i32) - 1;
        }
    }

    #[inline]
    pub fn accumulate(&mut self, other: &LinearTolerances) {
        if other.num_parametric_segments_p4 > self.num_parametric_segments_p4 {
            self.num_parametric_segments_p4 = other.num_parametric_segments_p4;
        }
        if other.num_radial_segments_per_radian > self.num_radial_segments_per_radian {
            self.num_radial_segments_per_radian = other.num_radial_segments_per_radian;
        }
        if other.edges_in_joins > self.edges_in_joins {
            self.edges_in_joins = other.edges_in_joins;
        }
    }
}

#[inline]
pub fn fixed_count_curves_prealloc_count(total_verbs: i32) -> i32 {
    const MAX_VERB_COUNT: i32 = i32::MAX >> 2;
    let v = total_verbs.min(MAX_VERB_COUNT);
    v + (v + 3) / 2
}

#[inline]
pub fn fixed_count_curves_vertex_count(tol: &LinearTolerances) -> i32 {
    let resolve_level = tol.required_resolve_level().min(MAX_RESOLVE_LEVEL);
    num_curve_triangles_at_resolve_level(resolve_level) * 3
}

#[inline]
pub fn fixed_count_wedges_prealloc_count(total_verbs: i32) -> i32 {
    const MAX_VERB_COUNT: i32 = i32::MAX >> 3;
    let v = total_verbs.min(MAX_VERB_COUNT);
    (v * 5 + 3) / 4
}

#[inline]
pub fn fixed_count_wedges_vertex_count(tol: &LinearTolerances) -> i32 {
    let resolve_level = tol.required_resolve_level().min(MAX_RESOLVE_LEVEL);
    (num_curve_triangles_at_resolve_level(resolve_level) + 1) * 3
}

#[inline]
pub fn fixed_count_strokes_prealloc_count(total_verbs: i32) -> i32 {
    const MAX_VERB_COUNT: i32 = i32::MAX >> 2;
    let v = total_verbs.min(MAX_VERB_COUNT);
    (v * 2) + 8
}

#[inline]
pub fn fixed_count_strokes_vertex_count(tol: &LinearTolerances) -> i32 {
    tol.required_stroke_edges().min(FIXED_COUNT_STROKES_MAX_EDGES) * 2
}

// ============================================================================
// AffineMatrix helper (matching `src/gpu/tessellate/AffineMatrix.h`)
// ============================================================================

#[derive(Copy, Clone, Debug)]
struct AffineMatrix {
    sx: f32,
    ky: f32,
    kx: f32,
    sy: f32,
    tx: f32,
    ty: f32,
}

impl AffineMatrix {
    fn from_matrix(m: &Matrix) -> Self {
        Self {
            sx: m.mat[MSCALE_X],
            ky: m.mat[MSKEW_Y],
            kx: m.mat[MSKEW_X],
            sy: m.mat[MSCALE_Y],
            tx: m.mat[MTRANS_X],
            ty: m.mat[MTRANS_Y],
        }
    }

    #[inline]
    fn map_point(&self, p: Point) -> Point {
        Point::new(
            self.sx * p.x + self.kx * p.y + self.tx,
            self.ky * p.x + self.sy * p.y + self.ty,
        )
    }
}

// ============================================================================
// MiddleOutPolygonTriangulator (from `MiddleOutPolygonTriangulator.h`)
// ============================================================================

#[derive(Copy, Clone, Debug)]
struct StackVertex {
    point: Point,
    vertex_idx_delta: i32,
}

struct MiddleOutPolygonTriangulator {
    stack: Vec<StackVertex>,
}

impl MiddleOutPolygonTriangulator {
    fn new(start_point: Point) -> Self {
        let mut stack = Vec::with_capacity(32);
        stack.push(StackVertex {
            point: start_point,
            vertex_idx_delta: 0,
        });
        Self { stack }
    }

    fn push_vertex(&mut self, pt: Point, out_tris: &mut Vec<[Point; 3]>) {
        let mut end_idx = self.stack.len() - 1;
        let mut delta = 1i32;
        while self.stack[end_idx].vertex_idx_delta == delta {
            end_idx -= 1;
            delta *= 2;
        }
        let mut v = self.stack.len() - 1;
        while v != end_idx {
            out_tris.push([self.stack[v - 1].point, self.stack[v].point, pt]);
            v -= 1;
        }
        self.stack.truncate(end_idx + 1);
        self.stack.push(StackVertex {
            point: pt,
            vertex_idx_delta: delta,
        });
    }

    fn close(&mut self, out_tris: &mut Vec<[Point; 3]>) {
        let start_pt = self.stack[0].point;
        let end_idx = (self.stack.len() - 1).min(1);
        let mut v = self.stack.len() - 1;
        while v != end_idx {
            out_tris.push([self.stack[v - 1].point, self.stack[v].point, start_pt]);
            v -= 1;
        }
        self.stack.truncate(1);
        self.stack[0] = StackVertex {
            point: start_pt,
            vertex_idx_delta: 0,
        };
    }
}

// ============================================================================
// PatchWriter (safe Rust port of `src/gpu/tessellate/PatchWriter.h`)
// ============================================================================

#[inline]
fn f2_mix(a: Point, b: Point, t: f32) -> Point {
    Point::new((b.x - a.x) * t + a.x, (b.y - a.y) * t + a.y)
}

#[inline]
fn f4_mix_scalar(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        (b[0] - a[0]) * t + a[0],
        (b[1] - a[1]) * t + a[1],
        (b[2] - a[2]) * t + a[2],
        (b[3] - a[3]) * t + a[3],
    ]
}

#[inline]
fn tangent_point(p0: Point, p1: Point, p2: Point, p3: Point) -> Point {
    if p0 != p1 {
        p1
    } else if p2 != p1 {
        p2
    } else {
        p3
    }
}

#[derive(Clone, Debug)]
struct DeferredPatch {
    first_control_point: Point,
    last_control_point: Point,
    curve_type: f32,
    n_p4: f32,
    data: Vec<u8>,
}

impl DeferredPatch {
    fn new(stride: usize) -> Self {
        Self {
            first_control_point: Point::ZERO,
            last_control_point: Point::ZERO,
            curve_type: -1.0,
            n_p4: -1.0,
            data: vec![0u8; stride],
        }
    }

    #[inline]
    fn disable_deferral(&mut self) {
        self.n_p4 = cpp_max_f32(self.n_p4, 0.0);
    }

    #[inline]
    fn must_defer(&self) -> bool {
        self.n_p4 < 0.0
    }

    #[inline]
    fn has_pending(&self) -> bool {
        self.n_p4 > 0.0
    }

    #[inline]
    fn reset(&mut self, move_to: Point) {
        self.curve_type = -1.0;
        self.n_p4 = -1.0;
        self.first_control_point = move_to;
        self.last_control_point = move_to;
    }
}

/// Safe Rust patch writer supporting Curves, Wedges, and Strokes.
pub struct PatchWriter {
    attribs: u32,
    stride: usize,
    track_join_control_points: bool,
    add_triangles_when_chopping: bool,
    discard_flat_curves: bool,
    replicate_line_end_points: bool,

    approx_transform: wangs_formula::VectorXform,
    max_scale: f32,
    tolerances: LinearTolerances,
    worst_case: LinearTolerances,

    deferred: DeferredPatch,

    join: Point,
    fan_point: Point,
    stroke_params: StrokeParams,
    color: Color4f,

    /// Raw packed patch bytes (`patch_count * stride` bytes).
    pub data: Vec<u8>,
    pub patch_count: usize,
}

impl PatchWriter {
    pub fn new(
        attribs: u32,
        track_join_control_points: bool,
        add_triangles_when_chopping: bool,
        discard_flat_curves: bool,
        replicate_line_end_points: bool,
        prealloc_patches: usize,
    ) -> Self {
        let stride = patch_stride(attribs);
        Self {
            attribs,
            stride,
            track_join_control_points,
            add_triangles_when_chopping,
            discard_flat_curves,
            replicate_line_end_points,
            approx_transform: wangs_formula::VectorXform::default(),
            max_scale: 1.0,
            tolerances: LinearTolerances::default(),
            worst_case: LinearTolerances::default(),
            deferred: DeferredPatch::new(stride),
            join: Point::ZERO,
            fan_point: Point::ZERO,
            stroke_params: StrokeParams::default(),
            color: Color4f::default(),
            data: Vec::with_capacity(prealloc_patches.saturating_mul(stride)),
            patch_count: 0,
        }
    }

    #[inline]
    pub fn worst_case(&self) -> &LinearTolerances {
        &self.worst_case
    }

    pub fn set_shader_transform(&mut self, xform: wangs_formula::VectorXform, max_scale: f32) {
        self.approx_transform = xform;
        self.max_scale = max_scale;
    }

    pub fn update_fan_point_attrib(&mut self, fan_point: Point) {
        self.fan_point = fan_point;
    }

    pub fn update_color_attrib(&mut self, color: Color4f) {
        self.color = color;
    }

    pub fn update_stroke_params_attrib(&mut self, stroke_params: StrokeParams) {
        self.stroke_params = stroke_params;
        self.tolerances.set_stroke(stroke_params, self.max_scale);
    }

    pub fn update_uniform_stroke_params(&mut self, stroke_params: StrokeParams) {
        self.tolerances.set_stroke(stroke_params, self.max_scale);
    }

    pub fn update_join_control_point_attrib(&mut self, last_control_point: Point) {
        self.join = last_control_point;
        self.deferred.disable_deferral();
    }

    fn push_f32(buf: &mut Vec<u8>, v: f32) {
        buf.extend_from_slice(&v.to_ne_bytes());
    }

    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_ne_bytes());
    }

    fn push_point(buf: &mut Vec<u8>, p: Point) {
        Self::push_f32(buf, p.x);
        Self::push_f32(buf, p.y);
    }

    fn write_patch_bytes(
        attribs: u32,
        p0: Point,
        p1: Point,
        p2: Point,
        p3: Point,
        join: Point,
        fan_point: Point,
        stroke_params: StrokeParams,
        color: Color4f,
        explicit_curve_type: f32,
        dst: &mut Vec<u8>,
    ) {
        Self::push_point(dst, p0);
        Self::push_point(dst, p1);
        Self::push_point(dst, p2);
        Self::push_point(dst, p3);
        if (attribs & PATCH_ATTRIB_JOIN_CONTROL_POINT) != 0 {
            Self::push_point(dst, join);
        }
        if (attribs & PATCH_ATTRIB_FAN_POINT) != 0 {
            Self::push_point(dst, fan_point);
        }
        if (attribs & PATCH_ATTRIB_STROKE_PARAMS) != 0 {
            Self::push_f32(dst, stroke_params.radius);
            Self::push_f32(dst, stroke_params.join_type);
        }
        if (attribs & PATCH_ATTRIB_COLOR) != 0 {
            if (attribs & PATCH_ATTRIB_WIDE_COLOR_IF_ENABLED) != 0 {
                Self::push_f32(dst, color.r);
                Self::push_f32(dst, color.g);
                Self::push_f32(dst, color.b);
                Self::push_f32(dst, color.a);
            } else {
                Self::push_u32(dst, color.to_bytes_rgba());
            }
        }
        if (attribs & PATCH_ATTRIB_EXPLICIT_CURVE_TYPE) != 0 {
            Self::push_f32(dst, explicit_curve_type);
        }
    }

    pub fn write_deferred_stroke_patch(&mut self) {
        if self.deferred.has_pending() {
            let join = self.join;
            self.deferred.data[32..36].copy_from_slice(&join.x.to_ne_bytes());
            self.deferred.data[36..40].copy_from_slice(&join.y.to_ne_bytes());
            self.tolerances.set_parametric_segments(self.deferred.n_p4);
            self.worst_case.accumulate(&self.tolerances);
            self.data.extend_from_slice(&self.deferred.data[..self.stride]);
            self.patch_count += 1;
        }
        self.deferred.reset(Point::ZERO);
    }

    fn write_patch(&mut self, p0: Point, p1: Point, p2: Point, p3: Point, explicit_curve_type: f32) {
        if self.track_join_control_points {
            self.deferred.curve_type = explicit_curve_type;
        }
        let last = if explicit_curve_type == CUBIC_CURVE_TYPE { p3 } else { p2 };
        if p0 == p1 && p1 == p2 && p2 == last {
            return;
        }

        if self.track_join_control_points && self.deferred.must_defer() {
            self.deferred.curve_type = explicit_curve_type;
            self.deferred.n_p4 = self.tolerances.num_parametric_segments_p4();
            self.deferred.data.clear();
            Self::write_patch_bytes(
                self.attribs,
                p0,
                p1,
                p2,
                p3,
                self.join,
                self.fan_point,
                self.stroke_params,
                self.color,
                explicit_curve_type,
                &mut self.deferred.data,
            );
        } else {
            self.worst_case.accumulate(&self.tolerances);
            Self::write_patch_bytes(
                self.attribs,
                p0,
                p1,
                p2,
                p3,
                self.join,
                self.fan_point,
                self.stroke_params,
                self.color,
                explicit_curve_type,
                &mut self.data,
            );
            self.patch_count += 1;
        }

        if self.track_join_control_points {
            self.deferred.last_control_point = last;
            self.join = tangent_point(last, p2, p1, p0);
        }
    }

    #[inline]
    fn write_cubic_patch(&mut self, p0: Point, p1: Point, p2: Point, p3: Point) {
        self.write_patch(p0, p1, p2, p3, CUBIC_CURVE_TYPE);
    }

    #[inline]
    fn write_quad_patch(&mut self, p0: Point, p1: Point, p2: Point) {
        let c1 = f2_mix(p0, p1, 2.0 / 3.0);
        let c2 = f2_mix(p2, p1, 2.0 / 3.0);
        self.write_cubic_patch(p0, c1, c2, p2);
    }

    #[inline]
    fn write_conic_patch(&mut self, p0: Point, p1: Point, p2: Point, w: f32) {
        self.write_patch(p0, p1, p2, Point::new(w, f32::INFINITY), CONIC_CURVE_TYPE);
    }

    pub fn write_triangle(&mut self, p0: Point, p1: Point, p2: Point) {
        const TRIANGLE_SEGMENTS_P4: f32 = 2.0 * 2.0 * 2.0 * 2.0;
        self.tolerances.set_parametric_segments(TRIANGLE_SEGMENTS_P4);
        self.write_patch(
            p0,
            p1,
            p2,
            Point::new(f32::INFINITY, f32::INFINITY),
            TRIANGULAR_CONIC_CURVE_TYPE,
        );
    }

    pub fn write_circle(&mut self, p: Point) {
        self.tolerances.set_parametric_segments(1.0);
        self.worst_case.accumulate(&self.tolerances);
        Self::write_patch_bytes(
            self.attribs,
            p,
            p,
            p,
            p,
            p,
            self.fan_point,
            self.stroke_params,
            self.color,
            CUBIC_CURVE_TYPE,
            &mut self.data,
        );
        self.patch_count += 1;
    }

    pub fn write_line(&mut self, p0: Point, p1: Point) {
        if self.discard_flat_curves {
            return;
        }
        self.tolerances.set_parametric_segments(1.0);
        if self.replicate_line_end_points {
            self.write_cubic_patch(p0, p0, p1, p1);
        } else {
            let c1 = Point::new(
                (p1.x - p0.x) * (1.0 / 3.0) + p0.x,
                (p1.y - p0.y) * (1.0 / 3.0) + p0.y,
            );
            let c2 = Point::new(
                (p0.x - p1.x) * (1.0 / 3.0) + p1.x,
                (p0.y - p1.y) * (1.0 / 3.0) + p1.y,
            );
            self.write_cubic_patch(p0, c1, c2, p1);
        }
    }

    fn account_for_curve(&mut self, n4: f32) -> i32 {
        let max_p4 = MAX_PARAMETRIC_SEGMENTS_P4 as f32;
        if n4 <= max_p4 {
            self.tolerances.set_parametric_segments(cpp_max_f32(1.0, n4));
            0
        } else {
            self.tolerances.set_parametric_segments(max_p4);
            wangs_formula::root4(cpp_min_f32(n4, MAX_SEGMENTS_PER_CURVE_P4) / max_p4).ceil() as i32
        }
    }

    pub fn write_quadratic(&mut self, p0: Point, p1: Point, p2: Point) {
        let n4 = wangs_formula::quadratic_p4(PRECISION, &[p0, p1, p2], &self.approx_transform);
        if self.discard_flat_curves && n4 <= 1.0 {
            return;
        }
        let num_patches = self.account_for_curve(n4);
        if num_patches != 0 {
            self.chop_and_write_quads(p0, p1, p2, num_patches);
        } else {
            self.write_quad_patch(p0, p1, p2);
        }
    }

    pub fn write_conic(&mut self, p0: Point, p1: Point, p2: Point, w: f32) {
        let n2 = wangs_formula::conic_p2(PRECISION, &[p0, p1, p2], w, &self.approx_transform);
        if self.discard_flat_curves && n2 <= 1.0 {
            return;
        }
        let num_patches = self.account_for_curve(n2 * n2);
        if num_patches != 0 {
            self.chop_and_write_conics(p0, p1, p2, w, num_patches);
        } else {
            self.write_conic_patch(p0, p1, p2, w);
        }
    }

    pub fn write_cubic(&mut self, p0: Point, p1: Point, p2: Point, p3: Point) {
        let n4 = wangs_formula::cubic_p4(PRECISION, &[p0, p1, p2, p3], &self.approx_transform);
        if self.discard_flat_curves && n4 <= 1.0 {
            return;
        }
        let num_patches = self.account_for_curve(n4);
        if num_patches != 0 {
            self.chop_and_write_cubics(p0, p1, p2, p3, num_patches);
        } else {
            self.write_cubic_patch(p0, p1, p2, p3);
        }
    }

    fn write_triangles_from_buf(&mut self, tris: &mut Vec<[Point; 3]>) {
        for &[a, b, c] in tris.iter() {
            self.write_triangle(a, b, c);
        }
        tris.clear();
    }

    fn chop_and_write_quads(&mut self, mut p0: Point, mut p1: Point, p2: Point, mut num_patches: i32) {
        let mut tri = MiddleOutPolygonTriangulator::new(p0);
        let mut tbuf = Vec::new();
        while num_patches >= 3 {
            let np = num_patches as f32;
            let t1 = 1.0 / np;
            let t2 = 2.0 / np;
            let ab_lo = f2_mix(p0, p1, t1);
            let ab_hi = f2_mix(p0, p1, t2);
            let bc_lo = f2_mix(p1, p2, t1);
            let bc_hi = f2_mix(p1, p2, t2);
            let abc_lo = f2_mix(ab_lo, bc_lo, t1);
            let abc_hi = f2_mix(ab_hi, bc_hi, t2);
            let mid_t1 = (t2 - t1) * (2.0 / 3.0) + t1;
            let mid_t2 = (t1 - t2) * (2.0 / 3.0) + t2;
            let mid_lo = f2_mix(ab_lo, bc_lo, mid_t1);
            let mid_hi = f2_mix(ab_hi, bc_hi, mid_t2);

            self.write_quad_patch(p0, ab_lo, abc_lo);
            if self.add_triangles_when_chopping {
                self.write_triangle(p0, abc_lo, abc_hi);
            }
            self.write_cubic_patch(abc_lo, mid_lo, mid_hi, abc_hi);
            if self.add_triangles_when_chopping {
                tri.push_vertex(abc_hi, &mut tbuf);
                self.write_triangles_from_buf(&mut tbuf);
            }
            p0 = abc_hi;
            p1 = bc_hi;
            num_patches -= 2;
        }
        if num_patches == 2 {
            let ab = (p0 + p1) * 0.5;
            let bc = (p1 + p2) * 0.5;
            let abc = (ab + bc) * 0.5;
            self.write_quad_patch(p0, ab, abc);
            if self.add_triangles_when_chopping {
                self.write_triangle(p0, abc, p2);
            }
            self.write_quad_patch(abc, bc, p2);
        } else {
            self.write_quad_patch(p0, p1, p2);
        }
        if self.add_triangles_when_chopping {
            tri.push_vertex(p2, &mut tbuf);
            self.write_triangles_from_buf(&mut tbuf);
            tri.close(&mut tbuf);
            self.write_triangles_from_buf(&mut tbuf);
        }
    }

    fn chop_and_write_conics(
        &mut self,
        p0: Point,
        p1: Point,
        p2: Point,
        w: f32,
        mut num_patches: i32,
    ) {
        let mut tri = MiddleOutPolygonTriangulator::new(p0);
        let mut tbuf = Vec::new();
        let mut h0 = [p0.x, p0.y, 1.0, 1.0];
        let mut h1 = [p1.x * w, p1.y * w, w, w];
        let h2 = [p2.x, p2.y, 1.0, 1.0];
        while num_patches >= 2 {
            let t = 1.0 / (num_patches as f32);
            let ab = f4_mix_scalar(h0, h1, t);
            let bc = f4_mix_scalar(h1, h2, t);
            let abc = f4_mix_scalar(ab, bc, t);

            let midpoint = Point::new(abc[0] / abc[3], abc[1] / abc[3]);
            self.write_conic_patch(
                Point::new(h0[0] / h0[3], h0[1] / h0[3]),
                Point::new(ab[0] / ab[3], ab[1] / ab[3]),
                midpoint,
                ab[3] / (h0[3] * abc[3]).sqrt(),
            );
            if self.add_triangles_when_chopping {
                tri.push_vertex(midpoint, &mut tbuf);
                self.write_triangles_from_buf(&mut tbuf);
            }
            h0 = abc;
            h1 = bc;
            num_patches -= 1;
        }
        self.write_conic_patch(
            Point::new(h0[0] / h0[3], h0[1] / h0[3]),
            Point::new(h1[0] / h1[3], h1[1] / h1[3]),
            Point::new(h2[0], h2[1]),
            h1[3] / h0[3].sqrt(),
        );
        if self.add_triangles_when_chopping {
            tri.push_vertex(Point::new(h2[0], h2[1]), &mut tbuf);
            self.write_triangles_from_buf(&mut tbuf);
            tri.close(&mut tbuf);
            self.write_triangles_from_buf(&mut tbuf);
        }
    }

    fn chop_and_write_cubics(
        &mut self,
        mut p0: Point,
        mut p1: Point,
        mut p2: Point,
        p3: Point,
        mut num_patches: i32,
    ) {
        let mut tri = MiddleOutPolygonTriangulator::new(p0);
        let mut tbuf = Vec::new();
        while num_patches >= 3 {
            let np = num_patches as f32;
            let t1 = 1.0 / np;
            let t2 = 2.0 / np;
            let ab_lo = f2_mix(p0, p1, t1);
            let ab_hi = f2_mix(p0, p1, t2);
            let bc_lo = f2_mix(p1, p2, t1);
            let bc_hi = f2_mix(p1, p2, t2);
            let cd_lo = f2_mix(p2, p3, t1);
            let cd_hi = f2_mix(p2, p3, t2);
            let abc_lo = f2_mix(ab_lo, bc_lo, t1);
            let abc_hi = f2_mix(ab_hi, bc_hi, t2);
            let bcd_lo = f2_mix(bc_lo, cd_lo, t1);
            let bcd_hi = f2_mix(bc_hi, cd_hi, t2);
            let abcd_lo = f2_mix(abc_lo, bcd_lo, t1);
            let abcd_hi = f2_mix(abc_hi, bcd_hi, t2);
            let mid_lo = f2_mix(abc_lo, bcd_lo, t2);
            let mid_hi = f2_mix(abc_hi, bcd_hi, t1);

            self.write_cubic_patch(p0, ab_lo, abc_lo, abcd_lo);
            if self.add_triangles_when_chopping {
                self.write_triangle(p0, abcd_lo, abcd_hi);
            }
            self.write_cubic_patch(abcd_lo, mid_lo, mid_hi, abcd_hi);
            if self.add_triangles_when_chopping {
                tri.push_vertex(abcd_hi, &mut tbuf);
                self.write_triangles_from_buf(&mut tbuf);
            }
            p0 = abcd_hi;
            p1 = bcd_hi;
            p2 = cd_hi;
            num_patches -= 2;
        }
        if num_patches == 2 {
            let ab = (p0 + p1) * 0.5;
            let bc = (p1 + p2) * 0.5;
            let cd = (p2 + p3) * 0.5;
            let abc = (ab + bc) * 0.5;
            let bcd = (bc + cd) * 0.5;
            let abcd = (abc + bcd) * 0.5;
            self.write_cubic_patch(p0, ab, abc, abcd);
            if self.add_triangles_when_chopping {
                self.write_triangle(p0, abcd, p3);
            }
            self.write_cubic_patch(abcd, bcd, cd, p3);
        } else {
            self.write_cubic_patch(p0, p1, p2, p3);
        }
        if self.add_triangles_when_chopping {
            tri.push_vertex(p3, &mut tbuf);
            self.write_triangles_from_buf(&mut tbuf);
            tri.close(&mut tbuf);
            self.write_triangles_from_buf(&mut tbuf);
        }
    }
}

// ============================================================================
// PathCurveTessellator & PathWedgeTessellator patch builders (PathTessellator.cpp)
// ============================================================================

/// A single entry in `PathTessellator::PathDrawList`.
pub struct PathDrawItem<'a> {
    pub path_matrix: Matrix,
    pub verbs: &'a [u8],
    pub points: &'a [Point],
    pub weights: &'a [f32],
    pub color: Color4f,
}

/// Output of curve/wedge/stroke patch preparation.
#[derive(Debug, Default)]
pub struct PreparedPatches {
    pub patch_bytes: Vec<u8>,
    pub patch_count: usize,
    pub patch_stride: usize,
    pub max_vertex_count: i32,
}

/// Complete safe Rust port of `PathCurveTessellator::prepareWithTriangles` patch writing.
pub fn prepare_curve_patches(
    attribs: u32,
    shader_matrix: &Matrix,
    extra_triangles: &[[Point; 3]],
    items: &[PathDrawItem<'_>],
    total_combined_verb_cnt: i32,
) -> PreparedPatches {
    let prealloc =
        fixed_count_curves_prealloc_count(total_combined_verb_cnt) + (extra_triangles.len() as i32);
    if prealloc <= 0 {
        return PreparedPatches {
            patch_stride: patch_stride(attribs),
            ..Default::default()
        };
    }

    let mut writer = PatchWriter::new(attribs, false, true, true, false, prealloc as usize);

    for &[p0, p1, p2] in extra_triangles {
        if (p0.x == p1.x && p1.x == p2.x) || (p0.y == p1.y && p1.y == p2.y) {
            continue;
        }
        writer.write_triangle(p0, p1, p2);
    }

    writer.set_shader_transform(wangs_formula::VectorXform::from_matrix(shader_matrix), 1.0);
    for item in items {
        let m = AffineMatrix::from_matrix(&item.path_matrix);
        if (attribs & PATCH_ATTRIB_COLOR) != 0 {
            writer.update_color_attrib(item.color);
        }
        let mut p_idx = 0usize;
        let mut w_idx = 0usize;
        for &verb in item.verbs {
            match verb {
                0 => p_idx += 1, // kMove
                1 => p_idx += 1, // kLine
                2 => {
                    // kQuad
                    let p0 = m.map_point(item.points[p_idx - 1]);
                    let p1 = m.map_point(item.points[p_idx]);
                    let p2 = m.map_point(item.points[p_idx + 1]);
                    p_idx += 2;
                    writer.write_quadratic(p0, p1, p2);
                }
                3 => {
                    // kConic
                    let p0 = m.map_point(item.points[p_idx - 1]);
                    let p1 = m.map_point(item.points[p_idx]);
                    let p2 = m.map_point(item.points[p_idx + 1]);
                    let w = item.weights[w_idx];
                    p_idx += 2;
                    w_idx += 1;
                    writer.write_conic(p0, p1, p2, w);
                }
                4 => {
                    // kCubic
                    let p0 = m.map_point(item.points[p_idx - 1]);
                    let p1 = m.map_point(item.points[p_idx]);
                    let p2 = m.map_point(item.points[p_idx + 1]);
                    let p3 = m.map_point(item.points[p_idx + 2]);
                    p_idx += 3;
                    writer.write_cubic(p0, p1, p2, p3);
                }
                _ => {} // kClose
            }
        }
    }

    let max_vertex_count = fixed_count_curves_vertex_count(writer.worst_case());
    PreparedPatches {
        patch_bytes: writer.data,
        patch_count: writer.patch_count,
        patch_stride: writer.stride,
        max_vertex_count,
    }
}

/// Complete safe Rust port of `PathWedgeTessellator::prepare` + `MidpointContourParser`.
pub fn prepare_wedge_patches(
    attribs: u32,
    shader_matrix: &Matrix,
    items: &[PathDrawItem<'_>],
    total_combined_verb_cnt: i32,
) -> PreparedPatches {
    let prealloc = fixed_count_wedges_prealloc_count(total_combined_verb_cnt);
    if prealloc <= 0 {
        return PreparedPatches {
            patch_stride: patch_stride(attribs),
            ..Default::default()
        };
    }

    let mut writer = PatchWriter::new(attribs, false, false, false, false, prealloc as usize);
    writer.set_shader_transform(wangs_formula::VectorXform::from_matrix(shader_matrix), 1.0);

    for item in items {
        let m = AffineMatrix::from_matrix(&item.path_matrix);
        if (attribs & PATCH_ATTRIB_COLOR) != 0 {
            writer.update_color_attrib(item.color);
        }

        // Exact port of MidpointContourParser
        let mut v_base = 0usize;
        let mut p_base = 0usize;
        let mut w_base = 0usize;
        let mut v_idx = 0usize;
        let mut p_idx = 0usize;
        let mut w_idx = 0usize;

        loop {
            let mut has_geometry = false;
            let mut midpoint = Point::ZERO;
            let mut midpoint_weight = 0i32;

            while v_base + v_idx < item.verbs.len() {
                match item.verbs[v_base + v_idx] {
                    0 => {
                        // kMove
                        if !has_geometry {
                            midpoint = Point::ZERO;
                            midpoint_weight = 0;
                            v_base += v_idx;
                            p_base += p_idx;
                            w_base += w_idx;
                            v_idx = 1;
                            p_idx = 1;
                            w_idx = 0;
                            continue;
                        }
                        if item.points[p_base] != item.points[p_base + p_idx - 1] {
                            midpoint += item.points[p_base];
                            midpoint_weight += 1;
                        }
                        break;
                    }
                    1 => {
                        p_idx += 1;
                        midpoint += item.points[p_base + p_idx - 1];
                        midpoint_weight += 1;
                        has_geometry = true;
                        v_idx += 1;
                    }
                    3 => {
                        w_idx += 1;
                        p_idx += 2;
                        midpoint += item.points[p_base + p_idx - 1];
                        midpoint_weight += 1;
                        has_geometry = true;
                        v_idx += 1;
                    }
                    2 => {
                        p_idx += 2;
                        midpoint += item.points[p_base + p_idx - 1];
                        midpoint_weight += 1;
                        has_geometry = true;
                        v_idx += 1;
                    }
                    4 => {
                        p_idx += 3;
                        midpoint += item.points[p_base + p_idx - 1];
                        midpoint_weight += 1;
                        has_geometry = true;
                        v_idx += 1;
                    }
                    _ => {
                        v_idx += 1;
                    }
                }
            }

            if !has_geometry {
                break;
            }
            if v_base + v_idx >= item.verbs.len()
                && item.points[p_base] != item.points[p_base + p_idx - 1]
            {
                midpoint += item.points[p_base];
                midpoint_weight += 1;
            }

            let cur_mid = midpoint * (1.0 / (midpoint_weight as f32));
            writer.update_fan_point_attrib(m.map_point(cur_mid));

            let contour_verbs = &item.verbs[v_base..(v_base + v_idx)];
            let contour_pts = &item.points[p_base..];
            let contour_wts = &item.weights[w_base..];
            let mut cp = 0usize;
            let mut cw = 0usize;
            let mut start_pt = Point::ZERO;
            let mut last_pt = Point::ZERO;
            for &verb in contour_verbs {
                match verb {
                    0 => {
                        start_pt = contour_pts[cp];
                        last_pt = start_pt;
                        cp += 1;
                    }
                    1 => {
                        let p0 = m.map_point(contour_pts[cp - 1]);
                        let p1 = m.map_point(contour_pts[cp]);
                        writer.write_line(p0, p1);
                        last_pt = contour_pts[cp];
                        cp += 1;
                    }
                    2 => {
                        let p0 = m.map_point(contour_pts[cp - 1]);
                        let p1 = m.map_point(contour_pts[cp]);
                        let p2 = m.map_point(contour_pts[cp + 1]);
                        writer.write_quadratic(p0, p1, p2);
                        last_pt = contour_pts[cp + 1];
                        cp += 2;
                    }
                    3 => {
                        let p0 = m.map_point(contour_pts[cp - 1]);
                        let p1 = m.map_point(contour_pts[cp]);
                        let p2 = m.map_point(contour_pts[cp + 1]);
                        let w = contour_wts[cw];
                        writer.write_conic(p0, p1, p2, w);
                        last_pt = contour_pts[cp + 1];
                        cp += 2;
                        cw += 1;
                    }
                    4 => {
                        let p0 = m.map_point(contour_pts[cp - 1]);
                        let p1 = m.map_point(contour_pts[cp]);
                        let p2 = m.map_point(contour_pts[cp + 1]);
                        let p3 = m.map_point(contour_pts[cp + 2]);
                        writer.write_cubic(p0, p1, p2, p3);
                        last_pt = contour_pts[cp + 2];
                        cp += 3;
                    }
                    _ => {}
                }
            }
            if last_pt != start_pt {
                writer.write_line(m.map_point(last_pt), m.map_point(start_pt));
            }

            if v_base + v_idx >= item.verbs.len() {
                break;
            }
        }
    }

    let max_vertex_count = fixed_count_wedges_vertex_count(writer.worst_case());
    PreparedPatches {
        patch_bytes: writer.data,
        patch_count: writer.patch_count,
        patch_stride: writer.stride,
        max_vertex_count,
    }
}

// ============================================================================
// StrokeIterator + StrokeTessellator (StrokeTessellator.cpp)
// ============================================================================

/// A single entry in `StrokeTessellator::PathStrokeList`.
pub struct PathStrokeItem<'a> {
    pub verbs: &'a [u8],
    pub points: &'a [Point],
    pub weights: &'a [f32],
    pub stroke_width: f32,
    pub miter_limit: f32,
    pub cap: PaintCap,
    pub join: PaintJoin,
    pub is_hairline: bool,
    pub color: Color4f,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum StrokeVerb {
    Line,
    Quad,
    Conic,
    Cubic,
    Circle,
    MoveWithinContour,
    ContourFinished,
}

#[derive(Copy, Clone, Debug)]
struct QueuedStroke {
    verb: StrokeVerb,
    pts: [Point; 4],
    w: f32,
}

impl QueuedStroke {
    #[inline]
    fn pt_count(v: StrokeVerb) -> usize {
        match v {
            StrokeVerb::Line => 2,
            StrokeVerb::Quad | StrokeVerb::Conic => 3,
            StrokeVerb::Cubic => 4,
            StrokeVerb::Circle | StrokeVerb::MoveWithinContour => 1,
            StrokeVerb::ContourFinished => 0,
        }
    }
}

struct StrokeIterator<'a> {
    view_matrix: &'a Matrix,
    stroke_width: f32,
    cap: PaintCap,
    is_hairline: bool,
    verbs: &'a [u8],
    points: &'a [Point],
    weights: &'a [f32],
    v_idx: usize,
    p_idx: usize,
    w_idx: usize,

    first_in_contour: Option<QueuedStroke>,
    last_degenerate_pt: Option<Point>,
    queue: VecDeque<QueuedStroke>,
}

impl<'a> StrokeIterator<'a> {
    fn new(item: &'a PathStrokeItem<'a>, view_matrix: &'a Matrix) -> Self {
        Self {
            view_matrix,
            stroke_width: item.stroke_width,
            cap: item.cap,
            is_hairline: item.is_hairline,
            verbs: item.verbs,
            points: item.points,
            weights: item.weights,
            v_idx: 0,
            p_idx: 0,
            w_idx: 0,
            first_in_contour: None,
            last_degenerate_pt: None,
            queue: VecDeque::with_capacity(8),
        }
    }

    fn compute_square_cap_points(&self) -> ([Point; 2], [Point; 2]) {
        let back = self.queue.back().unwrap();
        let mut last_tangent = match back.verb {
            StrokeVerb::Cubic => {
                let t = back.pts[3] - back.pts[2];
                if !t.is_zero() {
                    t
                } else {
                    let t2 = back.pts[2] - back.pts[1];
                    if !t2.is_zero() { t2 } else { back.pts[1] - back.pts[0] }
                }
            }
            StrokeVerb::Conic | StrokeVerb::Quad => {
                let t = back.pts[2] - back.pts[1];
                if !t.is_zero() { t } else { back.pts[1] - back.pts[0] }
            }
            StrokeVerb::Line => back.pts[1] - back.pts[0],
            _ => Point::ZERO,
        };
        if !self.is_hairline {
            let len = last_tangent.mag();
            last_tangent = last_tangent * ((0.5 * self.stroke_width) / len);
        } else {
            let mv = matrix_map_vector(self.view_matrix, last_tangent);
            last_tangent = last_tangent * (0.5 / mv.mag());
        }
        let back_last_idx = QueuedStroke::pt_count(back.verb) - 1;
        let last_pt = back.pts[back_last_idx];
        let ending_cap = [last_pt, last_pt + last_tangent];

        let first = self.first_in_contour.unwrap();
        let mut first_tangent = first.pts[1] - first.pts[0];
        if first_tangent.is_zero() {
            first_tangent = first.pts[2] - first.pts[0];
            if first_tangent.is_zero() {
                first_tangent = first.pts[3] - first.pts[0];
            }
        }
        if !self.is_hairline {
            let len = first_tangent.mag();
            first_tangent = first_tangent * ((-0.5 * self.stroke_width) / len);
        } else {
            let mv = matrix_map_vector(self.view_matrix, first_tangent);
            first_tangent = first_tangent * (-0.5 / mv.mag());
        }
        let beginning_cap = [first.pts[0] + first_tangent, first.pts[0]];
        (ending_cap, beginning_cap)
    }

    fn finish_open_contour(&mut self) -> bool {
        if !self.queue.is_empty() {
            let first = self.first_in_contour.unwrap();
            match self.cap {
                PaintCap::Butt => {
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::MoveWithinContour,
                        pts: [first.pts[0], Point::ZERO, Point::ZERO, Point::ZERO],
                        w: first.w,
                    });
                }
                PaintCap::Round => {
                    let back = *self.queue.back().unwrap();
                    let back_pt = back.pts[QueuedStroke::pt_count(back.verb) - 1];
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::Circle,
                        pts: [back_pt, Point::ZERO, Point::ZERO, Point::ZERO],
                        w: 0.0,
                    });
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::Circle,
                        pts: [first.pts[0], Point::ZERO, Point::ZERO, Point::ZERO],
                        w: first.w,
                    });
                }
                PaintCap::Square => {
                    let (end_cap, beg_cap) = self.compute_square_cap_points();
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::Line,
                        pts: [end_cap[0], end_cap[1], Point::ZERO, Point::ZERO],
                        w: 0.0,
                    });
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::MoveWithinContour,
                        pts: [beg_cap[0], Point::ZERO, Point::ZERO, Point::ZERO],
                        w: 0.0,
                    });
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::Line,
                        pts: [beg_cap[0], beg_cap[1], Point::ZERO, Point::ZERO],
                        w: 0.0,
                    });
                }
            }
        } else if let Some(deg_pt) = self.last_degenerate_pt {
            match self.cap {
                PaintCap::Butt => return false,
                PaintCap::Round => {
                    let item = QueuedStroke {
                        verb: StrokeVerb::Circle,
                        pts: [deg_pt, Point::ZERO, Point::ZERO, Point::ZERO],
                        w: 0.0,
                    };
                    self.queue.push_back(item);
                    self.first_in_contour = Some(item);
                }
                PaintCap::Square => {
                    let outset = if !self.is_hairline {
                        Point::new(self.stroke_width * 0.5, 0.0)
                    } else {
                        let a = self.view_matrix.mat[MSCALE_X];
                        let b = self.view_matrix.mat[MSKEW_X];
                        let c = self.view_matrix.mat[MSKEW_Y];
                        let d = self.view_matrix.mat[MSCALE_Y];
                        let factor = 0.5 / (a * d - b * c);
                        let o = Point::new(d * factor, -c * factor);
                        if o.is_finite() { o } else { Point::ZERO }
                    };
                    let cap_line = QueuedStroke {
                        verb: StrokeVerb::Line,
                        pts: [deg_pt - outset, deg_pt + outset, Point::ZERO, Point::ZERO],
                        w: 0.0,
                    };
                    self.queue.push_back(cap_line);
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::MoveWithinContour,
                        pts: [cap_line.pts[0], Point::ZERO, Point::ZERO, Point::ZERO],
                        w: 0.0,
                    });
                    self.first_in_contour = Some(cap_line);
                }
            }
        } else {
            return false;
        }

        let first = self.first_in_contour.unwrap();
        self.queue.push_back(first);
        self.queue.push_back(QueuedStroke {
            verb: StrokeVerb::ContourFinished,
            pts: [Point::ZERO; 4],
            w: 0.0,
        });
        self.last_degenerate_pt = None;
        true
    }

    fn next(&mut self) -> Option<QueuedStroke> {
        if !self.queue.is_empty() {
            self.queue.pop_front();
            if self.queue.len() >= 2 {
                return Some(self.queue[1]);
            }
            if self.queue[0].verb == StrokeVerb::ContourFinished {
                self.queue.clear();
            }
        }

        while self.v_idx < self.verbs.len() {
            let verb = self.verbs[self.v_idx];
            self.v_idx += 1;
            match verb {
                0 => {
                    // kMove
                    self.p_idx += 1;
                    if !self.finish_open_contour() {
                        continue;
                    }
                    return Some(self.queue[1]);
                }
                1 => {
                    // kLine
                    let p0 = self.points[self.p_idx - 1];
                    let p1 = self.points[self.p_idx];
                    self.p_idx += 1;
                    if p1 == p0 {
                        self.last_degenerate_pt = Some(p0);
                        continue;
                    }
                    let q = QueuedStroke {
                        verb: StrokeVerb::Line,
                        pts: [p0, p1, Point::ZERO, Point::ZERO],
                        w: 0.0,
                    };
                    self.queue.push_back(q);
                    if self.queue.len() == 1 {
                        self.first_in_contour = Some(q);
                        continue;
                    }
                    return Some(self.queue[1]);
                }
                2 | 3 => {
                    // kQuad / kConic
                    let p0 = self.points[self.p_idx - 1];
                    let p1 = self.points[self.p_idx];
                    let p2 = self.points[self.p_idx + 1];
                    self.p_idx += 2;
                    let w = if verb == 3 {
                        let wv = self.weights[self.w_idx];
                        self.w_idx += 1;
                        wv
                    } else {
                        0.0
                    };
                    if p2 == p1 && p1 == p0 {
                        self.last_degenerate_pt = Some(p0);
                        continue;
                    }
                    let q = QueuedStroke {
                        verb: if verb == 2 { StrokeVerb::Quad } else { StrokeVerb::Conic },
                        pts: [p0, p1, p2, Point::ZERO],
                        w,
                    };
                    self.queue.push_back(q);
                    if self.queue.len() == 1 {
                        self.first_in_contour = Some(q);
                        continue;
                    }
                    return Some(self.queue[1]);
                }
                4 => {
                    // kCubic
                    let p0 = self.points[self.p_idx - 1];
                    let p1 = self.points[self.p_idx];
                    let p2 = self.points[self.p_idx + 1];
                    let p3 = self.points[self.p_idx + 2];
                    self.p_idx += 3;
                    if p3 == p2 && p2 == p1 && p1 == p0 {
                        self.last_degenerate_pt = Some(p0);
                        continue;
                    }
                    let q = QueuedStroke {
                        verb: StrokeVerb::Cubic,
                        pts: [p0, p1, p2, p3],
                        w: 0.0,
                    };
                    self.queue.push_back(q);
                    if self.queue.len() == 1 {
                        self.first_in_contour = Some(q);
                        continue;
                    }
                    return Some(self.queue[1]);
                }
                5 => {
                    // kClose
                    let cur_pt = self.points[self.p_idx - 1];
                    if self.queue.is_empty() {
                        self.last_degenerate_pt = Some(cur_pt);
                        continue;
                    }
                    let first = self.first_in_contour.unwrap();
                    if cur_pt != first.pts[0] {
                        self.queue.push_back(QueuedStroke {
                            verb: StrokeVerb::Line,
                            pts: [cur_pt, first.pts[0], Point::ZERO, Point::ZERO],
                            w: 0.0,
                        });
                    }
                    self.queue.push_back(first);
                    self.queue.push_back(QueuedStroke {
                        verb: StrokeVerb::ContourFinished,
                        pts: [Point::ZERO; 4],
                        w: 0.0,
                    });
                    self.last_degenerate_pt = None;
                    return Some(self.queue[1]);
                }
                _ => {}
            }
        }

        if self.finish_open_contour() {
            Some(self.queue[1])
        } else {
            None
        }
    }
}

/// Complete safe Rust port of `StrokeTessellator::prepare` patch generation.
pub fn prepare_stroke_patches(
    attribs: u32,
    shader_matrix: &Matrix,
    items: &[PathStrokeItem<'_>],
    total_combined_verb_cnt: i32,
    vertex_id_support: bool,
) -> PreparedPatches {
    let prealloc = fixed_count_strokes_prealloc_count(total_combined_verb_cnt);
    let mut writer = PatchWriter::new(
        attribs,
        true,  // TrackJoinControlPoints
        false, // AddTrianglesWhenChopping
        false, // DiscardFlatCurves
        true,  // ReplicateLineEndPoints
        prealloc.max(0) as usize,
    );

    let max_scale = shader_matrix.get_max_scale().abs();
    writer.set_shader_transform(
        wangs_formula::VectorXform::from_matrix(shader_matrix),
        max_scale,
    );

    if (attribs & PATCH_ATTRIB_STROKE_PARAMS) == 0 && !items.is_empty() {
        let sp = StrokeParams::from_stroke(items[0].stroke_width, items[0].join, items[0].miter_limit);
        writer.update_uniform_stroke_params(sp);
    }

    for item in items {
        if (attribs & PATCH_ATTRIB_STROKE_PARAMS) != 0 {
            let sp = StrokeParams::from_stroke(item.stroke_width, item.join, item.miter_limit);
            writer.update_stroke_params_attrib(sp);
        }
        if (attribs & PATCH_ATTRIB_COLOR) != 0 {
            writer.update_color_attrib(item.color);
        }

        let mut iter = StrokeIterator::new(item, shader_matrix);
        while let Some(step) = iter.next() {
            let p = step.pts;
            match step.verb {
                StrokeVerb::ContourFinished => {
                    writer.write_deferred_stroke_patch();
                }
                StrokeVerb::Circle => {
                    writer.write_circle(p[0]);
                    writer.update_join_control_point_attrib(p[0]);
                }
                StrokeVerb::MoveWithinContour => {
                    writer.update_join_control_point_attrib(p[0]);
                }
                StrokeVerb::Line => {
                    writer.write_line(p[0], p[1]);
                }
                StrokeVerb::Quad => {
                    let q = [p[0], p[1], p[2]];
                    if conic_has_cusp(q) {
                        let cusp = eval_quad_at(&q, find_quad_mid_tangent(&q));
                        writer.write_circle(cusp);
                        writer.write_line(q[0], cusp);
                        writer.write_line(cusp, q[2]);
                    } else {
                        writer.write_quadratic(q[0], q[1], q[2]);
                    }
                }
                StrokeVerb::Conic => {
                    let q = [p[0], p[1], p[2]];
                    if conic_has_cusp(q) {
                        let conic = Conic { pts: q, w: step.w };
                        let cusp = conic.eval_at(conic.find_mid_tangent());
                        writer.write_circle(cusp);
                        writer.write_line(q[0], cusp);
                        writer.write_line(cusp, q[2]);
                    } else {
                        writer.write_conic(q[0], q[1], q[2], step.w);
                    }
                }
                StrokeVerb::Cubic => {
                    let (num_chops, t, are_cusps) = find_cubic_convex_180_chops(&p);
                    if num_chops == 0 {
                        writer.write_cubic(p[0], p[1], p[2], p[3]);
                    } else if num_chops == 1 {
                        let mut chops = [Point::ZERO; 7];
                        chop_cubic_at_1(&p, &mut chops, t[0]);
                        if are_cusps {
                            writer.write_circle(chops[3]);
                            chops[2] = chops[3];
                            chops[4] = chops[3];
                        }
                        writer.write_cubic(chops[0], chops[1], chops[2], chops[3]);
                        writer.write_cubic(chops[3], chops[4], chops[5], chops[6]);
                    } else {
                        let mut chops = [Point::ZERO; 10];
                        chop_cubic_at_2(&p, &mut chops, t[0], t[1]);
                        if are_cusps {
                            writer.write_circle(chops[3]);
                            writer.write_circle(chops[6]);
                            writer.write_line(chops[0], chops[3]);
                            writer.write_line(chops[3], chops[6]);
                            writer.write_line(chops[6], chops[9]);
                        } else {
                            writer.write_cubic(chops[0], chops[1], chops[2], chops[3]);
                            writer.write_cubic(chops[3], chops[4], chops[5], chops[6]);
                            writer.write_cubic(chops[6], chops[7], chops[8], chops[9]);
                        }
                    }
                }
            }
        }
    }

    writer.write_deferred_stroke_patch();
    let mut vertex_count = fixed_count_strokes_vertex_count(writer.worst_case());
    if !vertex_id_support {
        vertex_count = vertex_count.min(2 * FIXED_COUNT_STROKES_MAX_EDGES_NO_VERTEX_IDS);
    }

    PreparedPatches {
        patch_bytes: writer.data,
        patch_count: writer.patch_count,
        patch_stride: writer.stride,
        max_vertex_count: vertex_count,
    }
}

// ============================================================================
// Shader SkSL code generation & keys
// (GrTessellationShader.cpp, GrPathTessellationShader.cpp, GrStrokeTessellationShader.cpp)
// ============================================================================

/// Exact port of `GrTessellationShader::WangsFormulaSkSL()`.
pub const WANGS_FORMULA_SKSL: &str = concat!(
    "float wangs_formula_max_fdiff_p2(float2 p0, float2 p1, float2 p2, float2 p3,",
    "float2x2 matrix) {",
    "float2 d0 = matrix * (fma(float2(-2), p1, p2) + p0);",
    "float2 d1 = matrix * (fma(float2(-2), p2, p3) + p1);",
    "return max(dot(d0,d0), dot(d1,d1));",
    "}",
    "float wangs_formula_cubic(float _precision_, float2 p0, float2 p1, float2 p2, float2 p3,",
    "float2x2 matrix) {",
    "float m = wangs_formula_max_fdiff_p2(p0, p1, p2, p3, matrix);",
    "return max(ceil(sqrt(0.75 * _precision_ * sqrt(m))), 1.0);",
    "}",
    "float wangs_formula_cubic_log2(float _precision_, float2 p0, float2 p1, float2 p2, float2 p3,",
    "float2x2 matrix) {",
    "float m = wangs_formula_max_fdiff_p2(p0, p1, p2, p3, matrix);",
    "return ceil(log2(max(0.5625 * _precision_ * _precision_ * m, 1.0)) * .25);",
    "}",
    "float wangs_formula_conic_p2(float _precision_, float2 p0, float2 p1, float2 p2, float w) {",
    "float2 C = (min(min(p0, p1), p2) + max(max(p0, p1), p2)) * 0.5;",
    "p0 -= C;",
    "p1 -= C;",
    "p2 -= C;",
    "float m = sqrt(max(max(dot(p0,p0), dot(p1,p1)), dot(p2,p2)));",
    "float2 dp = fma(float2(-2.0 * w), p1, p0) + p2;",
    "float dw = abs(fma(-2.0, w, 2.0));",
    "float rp_minus_1 = max(0.0, fma(m, _precision_, -1.0));",
    "float numer = length(dp) * _precision_ + rp_minus_1 * dw;",
    "float denom = 4 * min(w, 1.0);",
    "return numer/denom;",
    "}",
    "float wangs_formula_conic(float _precision_, float2 p0, float2 p1, float2 p2, float w) {",
    "float n2 = wangs_formula_conic_p2(_precision_, p0, p1, p2, w);",
    "return max(ceil(sqrt(n2)), 1.0);",
    "}",
    "float wangs_formula_conic_log2(float _precision_, float2 p0, float2 p1, float2 p2, float w) {",
    "float n2 = wangs_formula_conic_p2(_precision_, p0, p1, p2, w);",
    "return ceil(log2(max(n2, 1.0)) * .5);",
    "}"
);

/// Exact port of `GrPathTessellationShader::Impl::kEvalRationalCubicFn`.
pub const EVAL_RATIONAL_CUBIC_FN_SKSL: &str = concat!(
    "float3 safe_mix(float3 a, float3 b, float T, float one_minus_T) {",
    "return a*one_minus_T + b*T;",
    "}",
    "float2 eval_rational_cubic(float4x3 P, float T) {",
    "float one_minus_T = 1.0 - T;",
    "float3 ab = safe_mix(P[0], P[1], T, one_minus_T);",
    "float3 bc = safe_mix(P[1], P[2], T, one_minus_T);",
    "float3 cd = safe_mix(P[2], P[3], T, one_minus_T);",
    "float3 abc = safe_mix(ab, bc, T, one_minus_T);",
    "float3 bcd = safe_mix(bc, cd, T, one_minus_T);",
    "float3 abcd = safe_mix(abc, bcd, T, one_minus_T);",
    "return abcd.xy / abcd.z;",
    "}"
);

/// Exact port of `SimpleTriangleShader` vertex code.
pub const SIMPLE_TRIANGLE_VERTEX_SKSL: &str = concat!(
    "float2 localcoord = inputPoint;",
    "float2 vertexpos = AFFINE_MATRIX * localcoord + TRANSLATE;"
);

/// Exact port of `MiddleOutShader::addToKey`.
#[inline]
pub const fn middle_out_shader_key(attribs: u32) -> u32 {
    attribs & !PATCH_ATTRIB_WIDE_COLOR_IF_ENABLED
}

/// Generated SkSL functions & body for `MiddleOutShader::Impl::emitVertexCode`.
pub struct MiddleOutVertexSkSL {
    pub curve_type_fns: String,
    pub ldexp_fn: &'static str,
    pub body: String,
}

pub fn build_middle_out_vertex_sksl(
    attribs: u32,
    bit_manipulation_support: bool,
) -> MiddleOutVertexSkSL {
    let curve_type_fns = if (attribs & PATCH_ATTRIB_EXPLICIT_CURVE_TYPE) != 0 {
        format!(
            "bool is_conic_curve() {{return curveType != {};}}bool is_triangular_conic_curve() {{return curveType == {};}}",
            CUBIC_CURVE_TYPE as i32, TRIANGULAR_CONIC_CURVE_TYPE as i32
        )
    } else {
        "bool is_conic_curve() { return isinf(p23.w); }bool is_triangular_conic_curve() { return isinf(p23.z); }".to_string()
    };

    let ldexp_fn = if bit_manipulation_support {
        "float ldexp_portable(float x, float p) {return ldexp(x, int(p));}"
    } else {
        "float ldexp_portable(float x, float p) {return x * exp2(p);}"
    };

    let mut body = String::with_capacity(1600);
    body.push_str(
        "float resolveLevel = resolveLevel_and_idx.x;\
         float idxInResolveLevel = resolveLevel_and_idx.y;\
         float2 localcoord;",
    );
    if (attribs & PATCH_ATTRIB_FAN_POINT) != 0 {
        body.push_str(
            "if (resolveLevel < 0) {\
             localcoord = fanPointAttrib;\
             } else ",
        );
    }
    body.push_str(
        "if (is_triangular_conic_curve()) {\
         localcoord = (resolveLevel != 0) ? p01.zw: (idxInResolveLevel != 0) ? p23.xy: p01.xy;\
         } else {\
         float2 p0=p01.xy, p1=p01.zw, p2=p23.xy, p3=p23.zw;\
         float w = -1;\
         float maxResolveLevel;\
         if (is_conic_curve()) {\
         w = p3.x;\
         maxResolveLevel = wangs_formula_conic_log2(PRECISION, AFFINE_MATRIX * p0,AFFINE_MATRIX * p1,AFFINE_MATRIX * p2, w);\
         p1 *= w;\
         p3 = p2;\
         } else {\
         maxResolveLevel = wangs_formula_cubic_log2(PRECISION, p0, p1, p2, p3,AFFINE_MATRIX);\
         }\
         if (resolveLevel > maxResolveLevel) {\
         idxInResolveLevel = floor(ldexp_portable(idxInResolveLevel,maxResolveLevel - resolveLevel));\
         resolveLevel = maxResolveLevel;\
         }\
         float fixedVertexID = floor(.5 + ldexp_portable(idxInResolveLevel, MAX_FIXED_RESOLVE_LEVEL - resolveLevel));\
         if (0 < fixedVertexID && fixedVertexID < MAX_FIXED_SEGMENTS) {\
         float T = fixedVertexID * (1 / MAX_FIXED_SEGMENTS);\
         float2 ab = mix(p0, p1, T);\
         float2 bc = mix(p1, p2, T);\
         float2 cd = mix(p2, p3, T);\
         float2 abc = mix(ab, bc, T);\
         float2 bcd = mix(bc, cd, T);\
         float2 abcd = mix(abc, bcd, T);\
         float u = mix(1.0, w, T);\
         float v = w + 1 - u;\
         float uv = mix(u, v, T);\
         localcoord = (w < 0) ?abcd:abc/uv;\
         } else {\
         localcoord = (fixedVertexID == 0) ? p0.xy : p3.xy;\
         }\
         }\
         float2 vertexpos = AFFINE_MATRIX * localcoord + TRANSLATE;",
    );

    MiddleOutVertexSkSL {
        curve_type_fns,
        ldexp_fn,
        body,
    }
}

/// Exact port of `GrStrokeTessellationShader::addToKey`.
#[inline]
pub const fn stroke_shader_key(patch_attribs: u32, join: PaintJoin, is_hairline: bool) -> u32 {
    let key_needs_join = (patch_attribs & PATCH_ATTRIB_STROKE_PARAMS) == 0;
    let mut key = patch_attribs & !PATCH_ATTRIB_COLOR;
    key = (key << 2) | (if key_needs_join { join as u32 } else { 0 });
    key = (key << 1) | (if is_hairline { 1 } else { 0 });
    key
}

/// Exact port of `GrStrokeTessellationShader::Impl::setData` uniform computation.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct StrokeShaderUniformData {
    pub max_scale: f32,
    pub num_radial_segments_per_radian: f32,
    pub join_type: f32,
    pub stroke_radius: f32,
}

pub fn compute_stroke_shader_uniforms(
    view_matrix: &Matrix,
    stroke_width: f32,
    join: PaintJoin,
    miter_limit: f32,
    is_hairline: bool,
    has_dynamic_stroke: bool,
) -> StrokeShaderUniformData {
    let max_scale = view_matrix.get_max_scale().abs();
    if !has_dynamic_stroke {
        let stroke_radius = 0.5 * (if is_hairline { 1.0 } else { stroke_width });
        let num_radial = calc_num_radial_segments_per_radian(
            (if is_hairline { 1.0 } else { max_scale }) * stroke_radius,
        );
        StrokeShaderUniformData {
            max_scale,
            num_radial_segments_per_radian: num_radial,
            join_type: get_join_type(join, miter_limit),
            stroke_radius,
        }
    } else {
        StrokeShaderUniformData {
            max_scale,
            num_radial_segments_per_radian: 0.0,
            join_type: 0.0,
            stroke_radius: 0.0,
        }
    }
}

pub const ROBUST_NORMALIZE_DIFF_FN_SKSL: &str = concat!(
    "float2 robust_normalize_diff(float2 a, float2 b) {",
    "float2 diff = a - b;",
    "if (diff == float2(0.0)) {",
    "return float2(0.0);",
    "} else {",
    "float invMag = 1.0 / max(abs(diff.x), abs(diff.y));",
    "return normalize(invMag * diff);",
    "}",
    "}"
);

pub const COSINE_BETWEEN_UNIT_VECTORS_FN_SKSL: &str = concat!(
    "float cosine_between_unit_vectors(float2 a, float2 b) {",
    "return clamp(dot(a, b), -1.0, 1.0);",
    "}"
);

pub const MITER_EXTENT_FN_SKSL: &str = concat!(
    "float miter_extent(float cosTheta, float miterLimit) {",
    "float x = fma(cosTheta, .5, .5);",
    "return (x * miterLimit * miterLimit >= 1.0) ? inversesqrt(x) : sqrt(x);",
    "}"
);

pub const NUM_RADIAL_SEGMENTS_PER_RADIAN_FN_SKSL: &str = concat!(
    "float num_radial_segments_per_radian(float approxDevStrokeRadius) {",
    "return .5 / acos(max(1.0 - (1.0 / PRECISION) / approxDevStrokeRadius, -1.0));",
    "}"
);

pub const UNCHECKED_MIX_FN_SKSL: &str = concat!(
    "float unchecked_mix(float a, float b, float T) {",
    "return fma(b - a, T, a);",
    "}",
    "float2 unchecked_mix(float2 a, float2 b, float T) {",
    "return fma(b - a, float2(T), a);",
    "}",
    "float4 unchecked_mix(float4 a, float4 b, float4 T) {",
    "return fma(b - a, T, a);",
    "}"
);

/// Build the full vertex body + tessellation code for `GrStrokeTessellationShader::Impl::onEmitCode`
/// (everything after uniform/varying declarations and `is_conic_curve()`).
pub fn build_stroke_vertex_body_sksl(
    join: PaintJoin,
    is_hairline: bool,
    has_dynamic_stroke: bool,
    vertex_id_support: bool,
) -> String {
    let mut code = String::with_capacity(4096);

    code.push_str(
        "float2 p0=pts01Attr.xy, p1=pts01Attr.zw, p2=pts23Attr.xy, p3=pts23Attr.zw;\
         float2 lastControlPoint = argsAttr.xy;\
         float w = -1;\
         if (is_conic_curve()) {\
         w = p3.x;\
         p3 = p2;\
         }\
         float numParametricSegments;\
         if (w < 0) {\
         if (p0 == p1 && p2 == p3) {\
         numParametricSegments = 1;\
         } else {\
         numParametricSegments = wangs_formula_cubic(PRECISION, p0, p1, p2, p3, AFFINE_MATRIX);\
         }\
         } else {\
         numParametricSegments = wangs_formula_conic(PRECISION,AFFINE_MATRIX * p0,AFFINE_MATRIX * p1,AFFINE_MATRIX * p2, w);\
         }",
    );

    if is_hairline {
        code.push_str(
            "p0 = AFFINE_MATRIX * p0;\
             p1 = AFFINE_MATRIX * p1;\
             p2 = AFFINE_MATRIX * p2;\
             p3 = AFFINE_MATRIX * p3;\
             lastControlPoint = AFFINE_MATRIX * lastControlPoint;",
        );
    }

    code.push_str(
        "float2 tan0 = robust_normalize_diff((p0 == p1) ? ((p1 == p2) ? p3 : p2) : p1, p0);\
         float2 tan1 = robust_normalize_diff(p3, (p3 == p2) ? ((p2 == p1) ? p0 : p1) : p2);\
         if (tan0 == float2(0)) {\
         tan0 = float2(1,0);\
         tan1 = float2(-1,0);\
         }",
    );

    if vertex_id_support {
        code.push_str(
            "float edgeID = float(sk_VertexID >> 1);\
             if ((sk_VertexID & 1) != 0) {\
             edgeID = -edgeID;\
             }",
        );
    }

    if join == PaintJoin::Round || has_dynamic_stroke {
        code.push_str(
            "float2 prevTan = robust_normalize_diff(p0, lastControlPoint);\
             float joinRads = acos(cosine_between_unit_vectors(prevTan, tan0));\
             float numRadialSegmentsInJoin = max(ceil(joinRads * NUM_RADIAL_SEGMENTS_PER_RADIAN), 1);\
             float numEdgesInJoin = numRadialSegmentsInJoin + 2;\
             numEdgesInJoin = min(numEdgesInJoin, NUM_TOTAL_EDGES - 2);",
        );
        if has_dynamic_stroke {
            code.push_str(
                "if (JOIN_TYPE >= 0) {\
                 numEdgesInJoin = sign(JOIN_TYPE) + 1 + 2;\
                 }",
            );
        }
    } else {
        code.push_str(&format!(
            "float numEdgesInJoin = {};",
            num_fixed_edges_in_join_enum(join)
        ));
    }

    code.push_str(
        "float turn = cross_length_2d(p2 - p0, p3 - p1);\
         float combinedEdgeID = abs(edgeID) - numEdgesInJoin;\
         if (combinedEdgeID < 0) {\
         tan1 = tan0;\
         if (lastControlPoint != p0) {\
         tan0 = robust_normalize_diff(p0, lastControlPoint);\
         }\
         turn = cross_length_2d(tan0, tan1);\
         }\
         float cosTheta = cosine_between_unit_vectors(tan0, tan1);\
         float rotation = acos(cosTheta);\
         if (turn < 0) {\
         rotation = -rotation;\
         }\
         float numRadialSegments;\
         float strokeOutset = sign(edgeID);\
         if (combinedEdgeID < 0) {\
         numRadialSegments = numEdgesInJoin - 2;\
         numParametricSegments = 1;\
         p3 = p2 = p1 = p0;\
         combinedEdgeID += numRadialSegments + 1;\
          float sinEpsilon = 1e-2;\
         bool tangentsNearlyParallel =(abs(turn) * inversesqrt(dot(tan0, tan0) * dot(tan1, tan1))) < sinEpsilon;\
         if (!tangentsNearlyParallel || dot(tan0, tan1) < 0) {\
         if (combinedEdgeID >= 0) {\
         strokeOutset = (turn < 0) ? min(strokeOutset, 0) : max(strokeOutset, 0);\
         }\
         }\
         combinedEdgeID = max(combinedEdgeID, 0);\
         } else {\
         float maxCombinedSegments = NUM_TOTAL_EDGES - numEdgesInJoin - 1;\
         numRadialSegments = max(ceil(abs(rotation) * NUM_RADIAL_SEGMENTS_PER_RADIAN), 1);\
         numRadialSegments = min(numRadialSegments, maxCombinedSegments);\
         numParametricSegments = min(numParametricSegments,maxCombinedSegments - numRadialSegments + 1);\
         }\
         float radsPerSegment = rotation / numRadialSegments;\
         float numCombinedSegments = numParametricSegments + numRadialSegments - 1;\
         bool isFinalEdge = (combinedEdgeID >= numCombinedSegments);\
         if (combinedEdgeID > numCombinedSegments) {\
         strokeOutset = 0;\
         }",
    );

    if join == PaintJoin::Miter || has_dynamic_stroke {
        let cond = if has_dynamic_stroke { "JOIN_TYPE > 0" } else { "true" };
        code.push_str(&format!(
            "if (abs(edgeID) == 2 && {cond}) {{strokeOutset *= miter_extent(cosTheta, JOIN_TYPE);}}"
        ));
    }

    // emitTessellationCode
    code.push_str(&format!(
        "float2 tangent, strokeCoord;\
         if (combinedEdgeID != 0 && !isFinalEdge) {{\
         float2 A, B, C = p1 - p0;\
         float2 D = p3 - p0;\
         if (w >= 0.0) {{\
         C *= w;\
         B = .5*D - C;\
         A = (w - 1.0) * D;\
         p1 *= w;\
         }} else {{\
         float2 E = p2 - p1;\
         B = E - C;\
         A = fma(float2(-3), E, D);\
         }}\
         float2 B_ = B * (numParametricSegments * 2.0);\
         float2 C_ = C * (numParametricSegments * numParametricSegments);\
         float lastParametricEdgeID = 0.0;\
         float maxParametricEdgeID = min(numParametricSegments - 1.0, combinedEdgeID);\
         float negAbsRadsPerSegment = -abs(radsPerSegment);\
         float maxRotation0 = (1.0 + combinedEdgeID) * abs(radsPerSegment);\
         for (int exp = {} - 1; exp >= 0; --exp) {{\
         float testParametricID = lastParametricEdgeID + exp2(float(exp));\
         if (testParametricID <= maxParametricEdgeID) {{\
         float2 testTan = fma(float2(testParametricID), A, B_);\
         testTan = fma(float2(testParametricID), testTan, C_);\
         float cosRotation = dot(normalize(testTan), tan0);\
         float maxRotation = fma(testParametricID, negAbsRadsPerSegment, maxRotation0);\
         maxRotation = min(maxRotation, PI);\
         if (cosRotation >= cos(maxRotation)) {{\
         lastParametricEdgeID = testParametricID;\
         }}\
         }}\
         }}\
         float parametricT = lastParametricEdgeID / numParametricSegments;\
         float lastRadialEdgeID = combinedEdgeID - lastParametricEdgeID;\
         float angle0 = acos(clamp(tan0.x, -1.0, 1.0));\
         angle0 = tan0.y >= 0.0 ? angle0 : -angle0;\
         float radialAngle = fma(lastRadialEdgeID, radsPerSegment, angle0);\
         tangent = float2(cos(radialAngle), sin(radialAngle));\
         float2 norm = float2(-tangent.y, tangent.x);\
         float a=dot(norm,A), b_over_2=dot(norm,B), c=dot(norm,C);\
         float discr_over_4 = max(b_over_2*b_over_2 - a*c, 0.0);\
         float q = sqrt(discr_over_4);\
         if (b_over_2 > 0.0) {{\
         q = -q;\
         }}\
         q -= b_over_2;\
         float _5qa = -.5*q*a;\
         float2 root = (abs(fma(q,q,_5qa)) < abs(fma(a,c,_5qa))) ? float2(q,a) : float2(c,q);\
         float radialT = (root.t != 0.0) ? root.s / root.t : 0.0;\
         radialT = clamp(radialT, 0.0, 1.0);\
         if (lastRadialEdgeID == 0.0) {{\
         radialT = 0.0;\
         }}\
         float T = max(parametricT, radialT);\
         float2 ab = unchecked_mix(p0, p1, T);\
         float2 bc = unchecked_mix(p1, p2, T);\
         float2 cd = unchecked_mix(p2, p3, T);\
         float2 abc = unchecked_mix(ab, bc, T);\
         float2 bcd = unchecked_mix(bc, cd, T);\
         float2 abcd = unchecked_mix(abc, bcd, T);\
         float u = unchecked_mix(1.0, w, T);\
         float v = w + 1 - u;\
         float uv = unchecked_mix(u, v, T);\
         if (T != radialT) {{\
         tangent = w >= 0.0 ? robust_normalize_diff(bc*u, ab*v): robust_normalize_diff(bcd, abc);\
         }}\
         strokeCoord = (w >= 0.0) ? abc/uv : abcd;\
         }} else {{\
         tangent = (combinedEdgeID == 0) ? tan0 : tan1;\
         strokeCoord = (combinedEdgeID == 0) ? p0 : p3;\
         }}\
         float2 ortho = float2(tangent.y, -tangent.x);\
         strokeCoord += ortho * (STROKE_RADIUS * strokeOutset);",
        MAX_RESOLVE_LEVEL
    ));

    if !is_hairline {
        code.push_str("float2 devCoord = AFFINE_MATRIX * strokeCoord + TRANSLATE;");
    } else {
        code.push_str(
            "float2 devCoord = strokeCoord + TRANSLATE;\
             float2 localCoord = inverse(AFFINE_MATRIX) * strokeCoord;",
        );
    }

    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prepare_curve_and_wedge_patches() {
        let verbs = [0u8, 2, 1, 5];
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 100.0),
            Point::new(100.0, 0.0),
            Point::new(0.0, 0.0),
        ];
        let item = PathDrawItem {
            path_matrix: Matrix::identity(),
            verbs: &verbs,
            points: &pts,
            weights: &[],
            color: Color4f { r: 1.0, g: 0.0, b: 0.0, a: 1.0 },
        };

        let curves = prepare_curve_patches(
            PATCH_ATTRIB_NONE,
            &Matrix::identity(),
            &[[Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::new(5.0, 10.0)]],
            &[item],
            4,
        );
        // 1 breadcrumb triangle + >= 1 quad patch
        assert!(curves.patch_count >= 2);
        assert_eq!(curves.patch_stride, 32);
        assert_eq!(curves.patch_bytes.len(), curves.patch_count * curves.patch_stride);
        assert!(curves.max_vertex_count >= 3);

        let item2 = PathDrawItem {
            path_matrix: Matrix::identity(),
            verbs: &verbs,
            points: &pts,
            weights: &[],
            color: Color4f { r: 1.0, g: 0.0, b: 0.0, a: 1.0 },
        };
        let wedges = prepare_wedge_patches(
            PATCH_ATTRIB_FAN_POINT | PATCH_ATTRIB_COLOR,
            &Matrix::identity(),
            &[item2],
            4,
        );
        assert!(wedges.patch_count >= 2);
        assert_eq!(wedges.patch_stride, 32 + 8 + 4);
        assert_eq!(wedges.patch_bytes.len(), wedges.patch_count * wedges.patch_stride);
    }

    #[test]
    fn test_prepare_stroke_patches() {
        let verbs = [0u8, 1, 2, 4, 5];
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(100.0, 50.0),
            Point::new(100.0, 100.0),
            Point::new(50.0, 150.0),
            Point::new(0.0, 150.0),
            Point::new(0.0, 100.0),
        ];
        let item = PathStrokeItem {
            verbs: &verbs,
            points: &pts,
            weights: &[],
            stroke_width: 4.0,
            miter_limit: 4.0,
            cap: PaintCap::Round,
            join: PaintJoin::Miter,
            is_hairline: false,
            color: Color4f { r: 0.0, g: 1.0, b: 0.0, a: 1.0 },
        };
        let strokes = prepare_stroke_patches(
            PATCH_ATTRIB_JOIN_CONTROL_POINT | PATCH_ATTRIB_STROKE_PARAMS,
            &Matrix::identity(),
            &[item],
            5,
            true,
        );
        assert!(strokes.patch_count >= 4);
        assert_eq!(strokes.patch_stride, 32 + 8 + 8);
        assert_eq!(strokes.patch_bytes.len(), strokes.patch_count * strokes.patch_stride);
        assert!(strokes.max_vertex_count > 0);
    }

    #[test]
    fn test_shader_sksl_and_keys() {
        assert!(WANGS_FORMULA_SKSL.contains("wangs_formula_cubic_log2"));
        assert!(WANGS_FORMULA_SKSL.contains("wangs_formula_conic_log2"));
        assert!(EVAL_RATIONAL_CUBIC_FN_SKSL.contains("eval_rational_cubic"));

        let mo = build_middle_out_vertex_sksl(
            PATCH_ATTRIB_FAN_POINT | PATCH_ATTRIB_EXPLICIT_CURVE_TYPE,
            true,
        );
        assert!(mo.curve_type_fns.contains("curveType != 0"));
        assert!(mo.ldexp_fn.contains("ldexp(x, int(p))"));
        assert!(mo.body.contains("fanPointAttrib"));

        assert_eq!(
            middle_out_shader_key(PATCH_ATTRIB_COLOR | PATCH_ATTRIB_WIDE_COLOR_IF_ENABLED),
            PATCH_ATTRIB_COLOR
        );

        let sk = stroke_shader_key(PATCH_ATTRIB_JOIN_CONTROL_POINT, PaintJoin::Round, true);
        assert_eq!(sk, (((PATCH_ATTRIB_JOIN_CONTROL_POINT) << 2) | 1) << 1 | 1);

        let body = build_stroke_vertex_body_sksl(PaintJoin::Miter, false, false, true);
        assert!(body.contains("miter_extent"));
        assert!(body.contains("sk_VertexID"));
        assert!(body.contains("AFFINE_MATRIX * strokeCoord + TRANSLATE"));
    }
}
