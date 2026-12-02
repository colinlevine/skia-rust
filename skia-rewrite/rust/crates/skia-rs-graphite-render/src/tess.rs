//! Pure safe Rust ports of Graphite's tessellation RenderSteps:
//! - `MiddleOutFanRenderStep.cpp` (+ `MiddleOutPolygonTriangulator`)
//! - `TessellateCurvesRenderStep.cpp`
//! - `TessellateWedgesRenderStep.cpp` (+ `MidpointContourParser`)
//! - `TessellateStrokesRenderStep.cpp`
//! plus `LinearTolerances` and `PatchWriter`.

use skia_rs_geometry::geometry::{
    chop_cubic_at_1, chop_cubic_at_2, eval_quad_at, find_quad_mid_tangent, Conic,
};
use skia_rs_geometry::{Matrix, Point};
use skia_rs_gpu_shared::fixed_count_buffer_utils::{
    curves_prealloc_count, strokes_prealloc_count, wedges_prealloc_count, STROKES_MAX_EDGES,
};
use skia_rs_gpu_shared::tessellation::{
    calc_num_radial_segments_per_radian, conic_has_cusp, find_cubic_convex_180_chops,
    num_curve_triangles_at_resolve_level, wangs_formula, MAX_PARAMETRIC_SEGMENTS_P4,
    MAX_RESOLVE_LEVEL, MAX_SEGMENTS_PER_CURVE_P4, PRECISION,
};

use crate::shapes::m44_rc;
use crate::types::PaintCap;

const SK_SCALAR_PI: f32 = 3.14159265_f32;

const CUBIC_CURVE_TYPE: f32 = 0.0_f32;
const CONIC_CURVE_TYPE: f32 = 1.0_f32;
const TRIANGULAR_CONIC_CURVE_TYPE: f32 = 2.0_f32;

/// Path verb codes matching `SkPathVerb`.
const VERB_MOVE: u8 = 0;
const VERB_LINE: u8 = 1;
const VERB_QUAD: u8 = 2;
const VERB_CONIC: u8 = 3;
const VERB_CUBIC: u8 = 4;
const VERB_CLOSE: u8 = 5;

#[inline]
fn matrix_from_m44_upper_2x2(m: &[f32; 16]) -> Matrix {
    let mut mat = Matrix::identity();
    mat.mat[0] = m44_rc(m, 0, 0); // MSCALE_X
    mat.mat[1] = m44_rc(m, 0, 1); // MSKEW_X
    mat.mat[3] = m44_rc(m, 1, 0); // MSKEW_Y
    mat.mat[4] = m44_rc(m, 1, 1); // MSCALE_Y
    mat
}

#[inline]
fn pt(p: [f32; 2]) -> Point {
    Point::new(p[0], p[1])
}

#[inline]
fn to_arr(p: Point) -> [f32; 2] {
    [p.x, p.y]
}

// ============================================================================
// MiddleOutPolygonTriangulator & MiddleOutFanRenderStep
// ============================================================================

#[derive(Copy, Clone, Debug)]
struct StackVertex {
    point: [f32; 2],
    vertex_idx_delta: i32,
}

/// Pure safe Rust port of `skgpu::tess::MiddleOutPolygonTriangulator`.
pub struct MiddleOutPolygonTriangulator {
    stack: Vec<StackVertex>,
}

impl MiddleOutPolygonTriangulator {
    pub fn new(start_point: [f32; 2]) -> Self {
        let mut stack = Vec::with_capacity(32);
        stack.push(StackVertex {
            point: start_point,
            vertex_idx_delta: 0,
        });
        Self { stack }
    }

    /// Pushes `pt` and emits any popped triangles in exact upstream order.
    pub fn push_vertex<F: FnMut([f32; 2], [f32; 2], [f32; 2])>(&mut self, pt: [f32; 2], mut emit: F) {
        let top = self.stack.len() - 1;
        let mut end_idx = top;
        let mut vertex_idx_delta = 1i32;
        while self.stack[end_idx].vertex_idx_delta == vertex_idx_delta {
            end_idx -= 1;
            vertex_idx_delta *= 2;
        }
        // Iterate from top down to end_idx + 1, matching C++ PoppedTriangleStack::Iter
        let mut v = top;
        while v != end_idx {
            emit(self.stack[v - 1].point, self.stack[v].point, pt);
            v -= 1;
        }
        self.stack.truncate(end_idx + 1);
        self.stack.push(StackVertex {
            point: pt,
            vertex_idx_delta,
        });
    }

    /// Closes current contour and resets stack with `new_start_point`.
    pub fn close_and_move<F: FnMut([f32; 2], [f32; 2], [f32; 2])>(
        &mut self,
        new_start_point: [f32; 2],
        mut emit: F,
    ) {
        let start_pt = self.stack[0].point;
        let top = self.stack.len() - 1;
        let end_idx = top.min(1);
        let mut v = top;
        while v != end_idx {
            emit(self.stack[v - 1].point, self.stack[v].point, start_pt);
            v -= 1;
        }
        self.stack.clear();
        self.stack.push(StackVertex {
            point: new_start_point,
            vertex_idx_delta: 0,
        });
    }

    pub fn close<F: FnMut([f32; 2], [f32; 2], [f32; 2])>(&mut self, emit: F) {
        let start_pt = self.stack[0].point;
        self.close_and_move(start_pt, emit);
    }
}

/// Output of `MiddleOutFanRenderStep::writeVertices`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MiddleOutFanOutput {
    /// Raw vertex bytes (`[x: f32, y: f32, depth: f32, ssboIndex: u32]` per vertex, 16 bytes each).
    pub bytes: Vec<u8>,
    pub vertex_count: usize,
}

/// Exact port of `MiddleOutFanRenderStep::writeVertices`.
pub fn tessellate_middle_out_fan(
    verbs: &[u8],
    pts: &[[f32; 2]],
    depth: f32,
    ssbo_index: u32,
) -> MiddleOutFanOutput {
    let max_tris = (verbs.len() as isize - 2).max(0) as usize;
    let mut bytes = Vec::with_capacity(max_tris * 3 * 16);
    let mut vertex_count = 0usize;

    let depth_bytes = depth.to_ne_bytes();
    let ssbo_bytes = ssbo_index.to_ne_bytes();

    let mut emit_tri = |p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]| {
        for p in [p0, p1, p2] {
            bytes.extend_from_slice(&p[0].to_ne_bytes());
            bytes.extend_from_slice(&p[1].to_ne_bytes());
            bytes.extend_from_slice(&depth_bytes);
            bytes.extend_from_slice(&ssbo_bytes);
        }
        vertex_count += 3;
    };

    let mut tri = MiddleOutPolygonTriangulator::new([0.0, 0.0]);
    let mut pi = 0usize;
    for &verb in verbs {
        match verb {
            VERB_MOVE => {
                let p = pts[pi];
                pi += 1;
                tri.close_and_move(p, &mut emit_tri);
            }
            VERB_LINE => {
                let p = pts[pi];
                pi += 1;
                tri.push_vertex(p, &mut emit_tri);
            }
            VERB_QUAD | VERB_CONIC => {
                let p = pts[pi + 1];
                pi += 2;
                tri.push_vertex(p, &mut emit_tri);
            }
            VERB_CUBIC => {
                let p = pts[pi + 2];
                pi += 3;
                tri.push_vertex(p, &mut emit_tri);
            }
            VERB_CLOSE => {
                tri.close(&mut emit_tri);
            }
            _ => {}
        }
    }
    // Final close when PathMiddleOutFanIter reaches fPathIter == fPathEnd
    tri.close(&mut emit_tri);

    MiddleOutFanOutput {
        bytes,
        vertex_count,
    }
}

// ============================================================================
// LinearTolerances & FixedCount VertexCount helpers
// ============================================================================

/// Exact port of `skgpu::tess::LinearTolerances`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LinearTolerances {
    num_parametric_segments_p4: f32,
    num_radial_segments_per_radian: f32,
    edges_in_joins: i32,
}

impl Default for LinearTolerances {
    fn default() -> Self {
        Self {
            num_parametric_segments_p4: 1.0_f32,
            num_radial_segments_per_radian: 0.0_f32,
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

    #[inline]
    pub fn set_stroke(&mut self, radius: f32, join_type: f32, max_scale: f32) {
        let approx_dev_stroke_radius = if radius == 0.0_f32 {
            0.5_f32
        } else {
            radius * max_scale
        };
        self.num_radial_segments_per_radian =
            calc_num_radial_segments_per_radian(approx_dev_stroke_radius);
        self.edges_in_joins = if join_type > 0.0_f32 { 4 } else { 3 };
        if join_type < 0.0_f32 && self.num_radial_segments_per_radian > 0.0_f32 {
            self.edges_in_joins +=
                ((self.num_radial_segments_per_radian * SK_SCALAR_PI).ceil() as i32) - 1;
        }
    }

    #[inline]
    pub fn accumulate(&mut self, other: &Self) {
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

    #[inline]
    pub fn curves_vertex_count(&self) -> u32 {
        let level = self.required_resolve_level().min(MAX_RESOLVE_LEVEL);
        (num_curve_triangles_at_resolve_level(level) * 3) as u32
    }

    #[inline]
    pub fn wedges_vertex_count(&self) -> u32 {
        let level = self.required_resolve_level().min(MAX_RESOLVE_LEVEL);
        ((num_curve_triangles_at_resolve_level(level) + 1) * 3) as u32
    }

    #[inline]
    pub fn strokes_vertex_count(&self) -> u32 {
        (self.required_stroke_edges().min(STROKES_MAX_EDGES) * 2) as u32
    }
}

// ============================================================================
// PatchWriter (Curves / Wedges / Strokes)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum PatchMode {
    Curves,
    Wedges,
    Strokes,
}

#[derive(Clone, Debug)]
struct DeferredPatch {
    first_control_point: [f32; 2],
    last_control_point: [f32; 2],
    curve_type: f32,
    n_p4: f32,
    data: Vec<u8>,
}

impl DeferredPatch {
    fn new(stride: usize) -> Self {
        Self {
            first_control_point: [0.0, 0.0],
            last_control_point: [0.0, 0.0],
            curve_type: -1.0,
            n_p4: -1.0,
            data: vec![0u8; stride],
        }
    }

    #[inline]
    fn must_defer(&self) -> bool {
        self.n_p4 < 0.0
    }

    #[inline]
    fn has_verb(&self) -> bool {
        self.curve_type >= 0.0
    }

    #[inline]
    fn has_pending(&self) -> bool {
        self.n_p4 > 0.0
    }

    #[inline]
    fn reset(&mut self, move_to: [f32; 2]) {
        self.curve_type = -1.0;
        self.n_p4 = -1.0;
        self.first_control_point = move_to;
        self.last_control_point = move_to;
    }
}

/// Output of `tessellate_curves`, `tessellate_wedges`, and `tessellate_strokes`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TessellatePatchesOutput {
    pub bytes: Vec<u8>,
    pub patch_count: u32,
    pub vertex_count: u32,
    pub stride: usize,
}

struct PatchWriter {
    mode: PatchMode,
    explicit_curve_type: bool,
    stride: usize,
    approx_transform: wangs_formula::VectorXform,
    max_scale: f32,
    tolerances: LinearTolerances,
    accum_tolerances: LinearTolerances,
    has_written_any: bool,
    deferred: DeferredPatch,

    join: [f32; 2],
    fan_point: [f32; 2],
    stroke_radius: f32,
    stroke_join_type: f32,
    depth: f32,
    ssbo_index: u32,

    out_bytes: Vec<u8>,
    patch_count: u32,
}

#[inline]
fn mix4(a: [f32; 4], b: [f32; 4], t: [f32; 4]) -> [f32; 4] {
    [
        (b[0] - a[0]) * t[0] + a[0],
        (b[1] - a[1]) * t[1] + a[1],
        (b[2] - a[2]) * t[2] + a[2],
        (b[3] - a[3]) * t[3] + a[3],
    ]
}

#[inline]
fn mix4_scalar(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        (b[0] - a[0]) * t + a[0],
        (b[1] - a[1]) * t + a[1],
        (b[2] - a[2]) * t + a[2],
        (b[3] - a[3]) * t + a[3],
    ]
}

#[inline]
fn tangent_point(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) -> [f32; 2] {
    if p0[0] != p1[0] || p0[1] != p1[1] {
        p1
    } else if p2[0] != p1[0] || p2[1] != p1[1] {
        p2
    } else {
        p3
    }
}

impl PatchWriter {
    fn new(
        mode: PatchMode,
        explicit_curve_type: bool,
        m: &[f32; 16],
        max_scale: f32,
        depth: f32,
        ssbo_index: u32,
        prealloc_patches: usize,
    ) -> Self {
        let base_attribs = match mode {
            PatchMode::Curves => 8,  // depth(4) + ssbo(4)
            PatchMode::Wedges => 16, // fanPoint(8) + depth(4) + ssbo(4)
            PatchMode::Strokes => 24, // join(8) + stroke(8) + depth(4) + ssbo(4)
        };
        let stride = 32 + base_attribs + if explicit_curve_type { 4 } else { 0 };
        let mat2x2 = matrix_from_m44_upper_2x2(m);
        Self {
            mode,
            explicit_curve_type,
            stride,
            approx_transform: wangs_formula::VectorXform::from_matrix(&mat2x2),
            max_scale,
            tolerances: LinearTolerances::default(),
            accum_tolerances: LinearTolerances::default(),
            has_written_any: false,
            deferred: DeferredPatch::new(stride),
            join: [0.0, 0.0],
            fan_point: [0.0, 0.0],
            stroke_radius: 0.0,
            stroke_join_type: 0.0,
            depth,
            ssbo_index,
            out_bytes: Vec::with_capacity(prealloc_patches * stride),
            patch_count: 0,
        }
    }

    fn set_fan_point(&mut self, p: [f32; 2]) {
        self.fan_point = p;
    }

    fn set_stroke_params(&mut self, radius: f32, join_type: f32) {
        self.stroke_radius = radius;
        self.stroke_join_type = join_type;
        self.tolerances.set_stroke(radius, join_type, self.max_scale);
    }

    fn write_patch_into_buf(
        &self,
        dst: &mut Vec<u8>,
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        p3: [f32; 2],
        join: [f32; 2],
        explicit_curve_type: f32,
    ) {
        for p in [p0, p1, p2, p3] {
            dst.extend_from_slice(&p[0].to_ne_bytes());
            dst.extend_from_slice(&p[1].to_ne_bytes());
        }
        // Order: join << fanPoint << stroke << depth << curveType << ssboIndex
        if self.mode == PatchMode::Strokes {
            dst.extend_from_slice(&join[0].to_ne_bytes());
            dst.extend_from_slice(&join[1].to_ne_bytes());
        }
        if self.mode == PatchMode::Wedges {
            dst.extend_from_slice(&self.fan_point[0].to_ne_bytes());
            dst.extend_from_slice(&self.fan_point[1].to_ne_bytes());
        }
        if self.mode == PatchMode::Strokes {
            dst.extend_from_slice(&self.stroke_radius.to_ne_bytes());
            dst.extend_from_slice(&self.stroke_join_type.to_ne_bytes());
        }
        dst.extend_from_slice(&self.depth.to_ne_bytes());
        if self.explicit_curve_type {
            dst.extend_from_slice(&explicit_curve_type.to_ne_bytes());
        }
        dst.extend_from_slice(&self.ssbo_index.to_ne_bytes());
    }

    fn record_output_patch(&mut self) {
        if !self.has_written_any {
            self.accum_tolerances = self.tolerances;
            self.has_written_any = true;
        } else {
            self.accum_tolerances.accumulate(&self.tolerances);
        }
        self.patch_count += 1;
    }

    fn write_patch(
        &mut self,
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        p3: [f32; 2],
        explicit_curve_type: f32,
    ) {
        if self.mode == PatchMode::Strokes {
            self.deferred.curve_type = explicit_curve_type;
        }

        let last = if explicit_curve_type == CUBIC_CURVE_TYPE { p3 } else { p2 };
        if p0 == p1 && p1 == p2 && p2 == last {
            return;
        }

        if self.mode == PatchMode::Strokes && self.deferred.must_defer() {
            self.deferred.curve_type = explicit_curve_type;
            self.deferred.n_p4 = self.tolerances.num_parametric_segments_p4();
            let mut tmp = Vec::with_capacity(self.stride);
            self.write_patch_into_buf(&mut tmp, p0, p1, p2, p3, self.join, explicit_curve_type);
            debug_assert_eq!(tmp.len(), self.stride);
            self.deferred.data = tmp;
        } else {
            let mut tmp = core::mem::take(&mut self.out_bytes);
            self.write_patch_into_buf(&mut tmp, p0, p1, p2, p3, self.join, explicit_curve_type);
            self.out_bytes = tmp;
            self.record_output_patch();
        }

        if self.mode == PatchMode::Strokes {
            self.deferred.last_control_point = last;
            self.join = tangent_point(last, p2, p1, p0);
        }
    }

    fn write_cubic_patch(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) {
        self.write_patch(p0, p1, p2, p3, CUBIC_CURVE_TYPE);
    }

    fn write_quad_patch(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]) {
        let p1p2 = mix4_scalar([p0[0], p0[1], p2[0], p2[1]], [p1[0], p1[1], p1[0], p1[1]], 2.0 / 3.0);
        self.write_cubic_patch(p0, [p1p2[0], p1p2[1]], [p1p2[2], p1p2[3]], p2);
    }

    fn write_conic_patch(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], w: f32) {
        self.write_patch(p0, p1, p2, [w, f32::INFINITY], CONIC_CURVE_TYPE);
    }

    fn write_triangle(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]) {
        const TRIANGLE_SEGMENTS_P4: f32 = 16.0_f32;
        self.tolerances.set_parametric_segments(TRIANGLE_SEGMENTS_P4);
        self.write_patch(p0, p1, p2, [f32::INFINITY, f32::INFINITY], TRIANGULAR_CONIC_CURVE_TYPE);
    }

    fn write_circle(&mut self, p: [f32; 2]) {
        self.tolerances.set_parametric_segments(1.0_f32);
        let mut tmp = core::mem::take(&mut self.out_bytes);
        self.write_patch_into_buf(&mut tmp, p, p, p, p, p, CUBIC_CURVE_TYPE);
        self.out_bytes = tmp;
        self.record_output_patch();
    }

    fn write_square(&mut self, p: [f32; 2], join_to: Option<[f32; 2]>) {
        self.tolerances.set_parametric_segments(1.0_f32);
        let mut tmp = core::mem::take(&mut self.out_bytes);
        self.write_patch_into_buf(
            &mut tmp,
            p,
            p,
            p,
            [1.0_f32, f32::INFINITY],
            join_to.unwrap_or(p),
            CONIC_CURVE_TYPE,
        );
        self.out_bytes = tmp;
        self.record_output_patch();
    }

    fn account_for_curve(&mut self, n4: f32) -> i32 {
        let max_p4 = MAX_PARAMETRIC_SEGMENTS_P4 as f32;
        if n4 <= max_p4 {
            self.tolerances.set_parametric_segments(1.0_f32.max(n4));
            0
        } else {
            self.tolerances.set_parametric_segments(max_p4);
            let clamped = n4.min(MAX_SEGMENTS_PER_CURVE_P4);
            wangs_formula::root4(clamped / max_p4).ceil() as i32
        }
    }

    fn write_line(&mut self, p0: [f32; 2], p1: [f32; 2]) {
        if self.mode == PatchMode::Curves {
            return;
        }
        self.tolerances.set_parametric_segments(1.0_f32);
        if self.mode == PatchMode::Strokes {
            self.write_cubic_patch(p0, p0, p1, p1);
        } else {
            // (p0p1.zwxy() - p0p1) * (1/3.f) + p0p1
            let p1_mid = [
                (p1[0] - p0[0]) * (1.0_f32 / 3.0_f32) + p0[0],
                (p1[1] - p0[1]) * (1.0_f32 / 3.0_f32) + p0[1],
            ];
            let p2_mid = [
                (p0[0] - p1[0]) * (1.0_f32 / 3.0_f32) + p1[0],
                (p0[1] - p1[1]) * (1.0_f32 / 3.0_f32) + p1[1],
            ];
            self.write_cubic_patch(p0, p1_mid, p2_mid, p1);
        }
    }

    fn write_quadratic(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]) {
        let n4 = wangs_formula::quadratic_p4(PRECISION, &[pt(p0), pt(p1), pt(p2)], &self.approx_transform);
        if self.mode == PatchMode::Curves && n4 <= 1.0_f32 {
            return;
        }
        let num_patches = self.account_for_curve(n4);
        if num_patches != 0 {
            self.chop_and_write_quads(p0, p1, p2, num_patches);
        } else {
            self.write_quad_patch(p0, p1, p2);
        }
    }

    fn write_conic(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], w: f32) {
        let n2 = wangs_formula::conic_p2(PRECISION, &[pt(p0), pt(p1), pt(p2)], w, &self.approx_transform);
        if self.mode == PatchMode::Curves && n2 <= 1.0_f32 {
            return;
        }
        let num_patches = self.account_for_curve(n2 * n2);
        if num_patches != 0 {
            self.chop_and_write_conics(p0, p1, p2, w, num_patches);
        } else {
            self.write_conic_patch(p0, p1, p2, w);
        }
    }

    fn write_cubic(&mut self, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) {
        let n4 = wangs_formula::cubic_p4(
            PRECISION,
            &[pt(p0), pt(p1), pt(p2), pt(p3)],
            &self.approx_transform,
        );
        if self.mode == PatchMode::Curves && n4 <= 1.0_f32 {
            return;
        }
        let num_patches = self.account_for_curve(n4);
        if num_patches != 0 {
            self.chop_and_write_cubics(p0, p1, p2, p3, num_patches);
        } else {
            self.write_cubic_patch(p0, p1, p2, p3);
        }
    }

    fn chop_and_write_quads(&mut self, mut p0: [f32; 2], mut p1: [f32; 2], p2: [f32; 2], mut num_patches: i32) {
        let add_tris = self.mode == PatchMode::Curves;
        let mut tri = MiddleOutPolygonTriangulator::new(p0);
        let mut popped = Vec::new();

        while num_patches >= 3 {
            let np = num_patches as f32;
            let t = [1.0 / np, 1.0 / np, 2.0 / np, 2.0 / np];
            let ab = mix4([p0[0], p0[1], p0[0], p0[1]], [p1[0], p1[1], p1[0], p1[1]], t);
            let bc = mix4([p1[0], p1[1], p1[0], p1[1]], [p2[0], p2[1], p2[0], p2[1]], t);
            let abc = mix4(ab, bc, t);
            let t_zwxy = [t[2], t[3], t[0], t[1]];
            let t_mid = mix4_scalar(t, t_zwxy, 2.0 / 3.0);
            let middle = mix4(ab, bc, t_mid);

            self.write_quad_patch(p0, [ab[0], ab[1]], [abc[0], abc[1]]);
            if add_tris {
                self.write_triangle(p0, [abc[0], abc[1]], [abc[2], abc[3]]);
            }
            self.write_cubic_patch(
                [abc[0], abc[1]],
                [middle[0], middle[1]],
                [middle[2], middle[3]],
                [abc[2], abc[3]],
            );
            if add_tris {
                popped.clear();
                tri.push_vertex([abc[2], abc[3]], |a, b, c| popped.push((a, b, c)));
                for &(a, b, c) in &popped {
                    self.write_triangle(a, b, c);
                }
            }
            p0 = [abc[2], abc[3]];
            p1 = [bc[2], bc[3]];
            num_patches -= 2;
        }
        if num_patches == 2 {
            let ab = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let bc = [(p1[0] + p2[0]) * 0.5, (p1[1] + p2[1]) * 0.5];
            let abc = [(ab[0] + bc[0]) * 0.5, (ab[1] + bc[1]) * 0.5];

            self.write_quad_patch(p0, ab, abc);
            if add_tris {
                self.write_triangle(p0, abc, p2);
            }
            self.write_quad_patch(abc, bc, p2);
        } else {
            debug_assert_eq!(num_patches, 1);
            self.write_quad_patch(p0, p1, p2);
        }
        if add_tris {
            popped.clear();
            tri.push_vertex(p2, |a, b, c| popped.push((a, b, c)));
            for &(a, b, c) in &popped {
                self.write_triangle(a, b, c);
            }
            popped.clear();
            tri.close(|a, b, c| popped.push((a, b, c)));
            for &(a, b, c) in &popped {
                self.write_triangle(a, b, c);
            }
        }
    }

    fn chop_and_write_conics(
        &mut self,
        p0: [f32; 2],
        p1: [f32; 2],
        p2: [f32; 2],
        w: f32,
        mut num_patches: i32,
    ) {
        let add_tris = self.mode == PatchMode::Curves;
        let mut tri = MiddleOutPolygonTriangulator::new(p0);
        let mut popped = Vec::new();

        let mut h0 = [p0[0], p0[1], 1.0_f32, 1.0_f32];
        let mut h1 = [p1[0] * w, p1[1] * w, w, w];
        let h2 = [p2[0], p2[1], 1.0_f32, 1.0_f32];

        while num_patches >= 2 {
            let t = 1.0_f32 / (num_patches as f32);
            let ab = mix4_scalar(h0, h1, t);
            let bc = mix4_scalar(h1, h2, t);
            let abc = mix4_scalar(ab, bc, t);

            let midpoint = [abc[0] / abc[3], abc[1] / abc[3]];
            self.write_conic_patch(
                [h0[0] / h0[3], h0[1] / h0[3]],
                [ab[0] / ab[3], ab[1] / ab[3]],
                midpoint,
                ab[3] / (h0[3] * abc[3]).sqrt(),
            );
            if add_tris {
                popped.clear();
                tri.push_vertex(midpoint, |a, b, c| popped.push((a, b, c)));
                for &(a, b, c) in &popped {
                    self.write_triangle(a, b, c);
                }
            }
            h0 = abc;
            h1 = bc;
            num_patches -= 1;
        }

        debug_assert_eq!(num_patches, 1);
        self.write_conic_patch(
            [h0[0] / h0[3], h0[1] / h0[3]],
            [h1[0] / h1[3], h1[1] / h1[3]],
            [h2[0], h2[1]],
            h1[3] / h0[3].sqrt(),
        );
        if add_tris {
            popped.clear();
            tri.push_vertex([h2[0], h2[1]], |a, b, c| popped.push((a, b, c)));
            for &(a, b, c) in &popped {
                self.write_triangle(a, b, c);
            }
            popped.clear();
            tri.close(|a, b, c| popped.push((a, b, c)));
            for &(a, b, c) in &popped {
                self.write_triangle(a, b, c);
            }
        }
    }

    fn chop_and_write_cubics(
        &mut self,
        mut p0: [f32; 2],
        mut p1: [f32; 2],
        mut p2: [f32; 2],
        p3: [f32; 2],
        mut num_patches: i32,
    ) {
        let add_tris = self.mode == PatchMode::Curves;
        let mut tri = MiddleOutPolygonTriangulator::new(p0);
        let mut popped = Vec::new();

        while num_patches >= 3 {
            let np = num_patches as f32;
            let t = [1.0 / np, 1.0 / np, 2.0 / np, 2.0 / np];
            let ab = mix4([p0[0], p0[1], p0[0], p0[1]], [p1[0], p1[1], p1[0], p1[1]], t);
            let bc = mix4([p1[0], p1[1], p1[0], p1[1]], [p2[0], p2[1], p2[0], p2[1]], t);
            let cd = mix4([p2[0], p2[1], p2[0], p2[1]], [p3[0], p3[1], p3[0], p3[1]], t);
            let abc = mix4(ab, bc, t);
            let bcd = mix4(bc, cd, t);
            let abcd = mix4(abc, bcd, t);
            let t_zwxy = [t[2], t[3], t[0], t[1]];
            let middle = mix4(abc, bcd, t_zwxy);

            self.write_cubic_patch(p0, [ab[0], ab[1]], [abc[0], abc[1]], [abcd[0], abcd[1]]);
            if add_tris {
                self.write_triangle(p0, [abcd[0], abcd[1]], [abcd[2], abcd[3]]);
            }
            self.write_cubic_patch(
                [abcd[0], abcd[1]],
                [middle[0], middle[1]],
                [middle[2], middle[3]],
                [abcd[2], abcd[3]],
            );
            if add_tris {
                popped.clear();
                tri.push_vertex([abcd[2], abcd[3]], |a, b, c| popped.push((a, b, c)));
                for &(a, b, c) in &popped {
                    self.write_triangle(a, b, c);
                }
            }
            p0 = [abcd[2], abcd[3]];
            p1 = [bcd[2], bcd[3]];
            p2 = [cd[2], cd[3]];
            num_patches -= 2;
        }
        if num_patches == 2 {
            let ab = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let bc = [(p1[0] + p2[0]) * 0.5, (p1[1] + p2[1]) * 0.5];
            let cd = [(p2[0] + p3[0]) * 0.5, (p2[1] + p3[1]) * 0.5];
            let abc = [(ab[0] + bc[0]) * 0.5, (ab[1] + bc[1]) * 0.5];
            let bcd = [(bc[0] + cd[0]) * 0.5, (bc[1] + cd[1]) * 0.5];
            let abcd = [(abc[0] + bcd[0]) * 0.5, (abc[1] + bcd[1]) * 0.5];

            self.write_cubic_patch(p0, ab, abc, abcd);
            if add_tris {
                self.write_triangle(p0, abcd, p3);
            }
            self.write_cubic_patch(abcd, bcd, cd, p3);
        } else {
            debug_assert_eq!(num_patches, 1);
            self.write_cubic_patch(p0, p1, p2, p3);
        }
        if add_tris {
            popped.clear();
            tri.push_vertex(p3, |a, b, c| popped.push((a, b, c)));
            for &(a, b, c) in &popped {
                self.write_triangle(a, b, c);
            }
            popped.clear();
            tri.close(|a, b, c| popped.push((a, b, c)));
            for &(a, b, c) in &popped {
                self.write_triangle(a, b, c);
            }
        }
    }

    fn write_deferred_stroke_patch(&mut self, move_to: [f32; 2], cap: Option<PaintCap>) {
        if self.deferred.has_pending() {
            let join = match cap {
                None => self.join,
                Some(c) => {
                    let j = self.deferred.first_control_point;
                    if c == PaintCap::Round {
                        let last_pt = self.deferred.last_control_point;
                        let first_pt = self.deferred.first_control_point;
                        self.write_circle(last_pt);
                        self.write_circle(first_pt);
                    } else if c == PaintCap::Square {
                        let last_pt = self.deferred.last_control_point;
                        let cur_join = self.join;
                        self.write_square(last_pt, Some(cur_join));

                        let d = &self.deferred.data;
                        let p0 = [
                            f32::from_ne_bytes(d[0..4].try_into().unwrap()),
                            f32::from_ne_bytes(d[4..8].try_into().unwrap()),
                        ];
                        let p1 = [
                            f32::from_ne_bytes(d[8..12].try_into().unwrap()),
                            f32::from_ne_bytes(d[12..16].try_into().unwrap()),
                        ];
                        let p2 = [
                            f32::from_ne_bytes(d[16..20].try_into().unwrap()),
                            f32::from_ne_bytes(d[20..24].try_into().unwrap()),
                        ];
                        let p3 = [
                            f32::from_ne_bytes(d[24..28].try_into().unwrap()),
                            f32::from_ne_bytes(d[28..32].try_into().unwrap()),
                        ];
                        let last = if self.deferred.curve_type == CUBIC_CURVE_TYPE { p3 } else { p2 };
                        let cap_pt = tangent_point(p0, p1, p2, last);
                        self.write_square(p0, Some(cap_pt));
                    }
                    j
                }
            };

            // Overwrite join control point at offset 32 (4 * sizeof(SkPoint))
            self.deferred.data[32..36].copy_from_slice(&join[0].to_ne_bytes());
            self.deferred.data[36..40].copy_from_slice(&join[1].to_ne_bytes());

            self.tolerances.set_parametric_segments(self.deferred.n_p4);
            self.out_bytes.extend_from_slice(&self.deferred.data);
            self.record_output_patch();
        } else if let Some(c) = cap {
            if self.deferred.has_verb() {
                let first_pt = self.deferred.first_control_point;
                match c {
                    PaintCap::Butt => {}
                    PaintCap::Round => self.write_circle(first_pt),
                    PaintCap::Square => self.write_square(first_pt, None),
                }
            }
        }
        self.deferred.reset(move_to);
    }

    fn close_deferred_stroke_patch(&mut self, cap: PaintCap) {
        let last_pt = self.deferred.last_control_point;
        let first_pt = self.deferred.first_control_point;
        self.write_line(last_pt, first_pt);
        if self.deferred.has_pending() {
            self.write_deferred_stroke_patch(first_pt, None);
        } else {
            self.write_deferred_stroke_patch(first_pt, Some(cap));
        }
    }

    fn finish(self) -> TessellatePatchesOutput {
        let vertex_count = if self.has_written_any {
            match self.mode {
                PatchMode::Curves => self.accum_tolerances.curves_vertex_count(),
                PatchMode::Wedges => self.accum_tolerances.wedges_vertex_count(),
                PatchMode::Strokes => self.accum_tolerances.strokes_vertex_count(),
            }
        } else {
            0
        };
        TessellatePatchesOutput {
            bytes: self.out_bytes,
            patch_count: self.patch_count,
            vertex_count,
            stride: self.stride,
        }
    }
}

// ============================================================================
// TessellateCurvesRenderStep::writeVertices
// ============================================================================

/// Exact port of `TessellateCurvesRenderStep::writeVertices`.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_curves(
    verbs: &[u8],
    pts: &[[f32; 2]],
    weights: &[f32],
    m: &[f32; 16],
    max_scale: f32,
    depth: f32,
    ssbo_index: u32,
    infinity_support: bool,
) -> TessellatePatchesOutput {
    let prealloc = curves_prealloc_count(verbs.len() as i32).max(0) as usize;
    let mut writer = PatchWriter::new(
        PatchMode::Curves,
        !infinity_support,
        m,
        max_scale,
        depth,
        ssbo_index,
        prealloc,
    );

    let mut pi = 0usize;
    let mut wi = 0usize;
    for &verb in verbs {
        match verb {
            VERB_MOVE => {
                pi += 1;
            }
            VERB_LINE => {
                pi += 1;
            }
            VERB_QUAD => {
                let p0 = pts[pi - 1];
                let p1 = pts[pi];
                let p2 = pts[pi + 1];
                pi += 2;
                writer.write_quadratic(p0, p1, p2);
            }
            VERB_CONIC => {
                let p0 = pts[pi - 1];
                let p1 = pts[pi];
                let p2 = pts[pi + 1];
                let w = weights[wi];
                pi += 2;
                wi += 1;
                writer.write_conic(p0, p1, p2, w);
            }
            VERB_CUBIC => {
                let p0 = pts[pi - 1];
                let p1 = pts[pi];
                let p2 = pts[pi + 1];
                let p3 = pts[pi + 2];
                pi += 3;
                writer.write_cubic(p0, p1, p2, p3);
            }
            VERB_CLOSE => {}
            _ => {}
        }
    }
    writer.finish()
}

// ============================================================================
// TessellateWedgesRenderStep::writeVertices (+ MidpointContourParser)
// ============================================================================

/// Exact port of `TessellateWedgesRenderStep::writeVertices` including `MidpointContourParser`.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_wedges(
    verbs: &[u8],
    pts: &[[f32; 2]],
    weights: &[f32],
    m: &[f32; 16],
    max_scale: f32,
    depth: f32,
    ssbo_index: u32,
    infinity_support: bool,
) -> TessellatePatchesOutput {
    let prealloc = wedges_prealloc_count(verbs.len() as i32).max(0) as usize;
    let mut writer = PatchWriter::new(
        PatchMode::Wedges,
        !infinity_support,
        m,
        max_scale,
        depth,
        ssbo_index,
        prealloc,
    );

    let mut verbs_base = 0usize;
    let mut pts_base = 0usize;
    let mut wts_base = 0usize;
    let mut verbs_idx = 0usize;
    let mut pts_idx = 0usize;
    let mut wts_idx = 0usize;
    let mut midpoint = [0.0_f32, 0.0_f32];
    let mut midpoint_weight = 0i32;

    loop {
        // MidpointContourParser::parseNextContour()
        let mut has_geometry = false;
        let mut contour_found = false;
        while verbs_base + verbs_idx < verbs.len() {
            match verbs[verbs_base + verbs_idx] {
                VERB_MOVE => {
                    if !has_geometry {
                        midpoint = [0.0, 0.0];
                        midpoint_weight = 0;
                        // advance()
                        verbs_base += verbs_idx;
                        verbs_idx = 0;
                        pts_base += pts_idx;
                        pts_idx = 1; // past kMove
                        wts_base += wts_idx;
                        wts_idx = 0;
                        verbs_idx += 1;
                        continue;
                    }
                    if pts[pts_base] != pts[pts_base + pts_idx - 1] {
                        midpoint[0] += pts[pts_base][0];
                        midpoint[1] += pts[pts_base][1];
                        midpoint_weight += 1;
                    }
                    contour_found = true;
                    break;
                }
                VERB_LINE => {
                    pts_idx += 1;
                }
                VERB_CONIC => {
                    wts_idx += 1;
                    pts_idx += 2;
                }
                VERB_QUAD => {
                    pts_idx += 2;
                }
                VERB_CUBIC => {
                    pts_idx += 3;
                }
                _ => {
                    verbs_idx += 1;
                    continue;
                }
            }
            let last_p = pts[pts_base + pts_idx - 1];
            midpoint[0] += last_p[0];
            midpoint[1] += last_p[1];
            midpoint_weight += 1;
            has_geometry = true;
            verbs_idx += 1;
        }

        if !contour_found {
            if has_geometry && pts[pts_base] != pts[pts_base + pts_idx - 1] {
                midpoint[0] += pts[pts_base][0];
                midpoint[1] += pts[pts_base][1];
                midpoint_weight += 1;
            }
            if !has_geometry {
                break;
            }
        }

        let inv_w = 1.0_f32 / (midpoint_weight as f32);
        writer.set_fan_point([midpoint[0] * inv_w, midpoint[1] * inv_w]);

        let mut last_point = [0.0_f32, 0.0_f32];
        let mut start_point = [0.0_f32, 0.0_f32];
        let mut c_pi = pts_base;
        let mut c_wi = wts_base;
        for &verb in &verbs[verbs_base..verbs_base + verbs_idx] {
            match verb {
                VERB_MOVE => {
                    start_point = pts[c_pi];
                    last_point = start_point;
                    c_pi += 1;
                }
                VERB_LINE => {
                    let p0 = pts[c_pi - 1];
                    let p1 = pts[c_pi];
                    c_pi += 1;
                    writer.write_line(p0, p1);
                    last_point = p1;
                }
                VERB_QUAD => {
                    let p0 = pts[c_pi - 1];
                    let p1 = pts[c_pi];
                    let p2 = pts[c_pi + 1];
                    c_pi += 2;
                    writer.write_quadratic(p0, p1, p2);
                    last_point = p2;
                }
                VERB_CONIC => {
                    let p0 = pts[c_pi - 1];
                    let p1 = pts[c_pi];
                    let p2 = pts[c_pi + 1];
                    let w = weights[c_wi];
                    c_pi += 2;
                    c_wi += 1;
                    writer.write_conic(p0, p1, p2, w);
                    last_point = p2;
                }
                VERB_CUBIC => {
                    let p0 = pts[c_pi - 1];
                    let p1 = pts[c_pi];
                    let p2 = pts[c_pi + 1];
                    let p3 = pts[c_pi + 2];
                    c_pi += 3;
                    writer.write_cubic(p0, p1, p2, p3);
                    last_point = p3;
                }
                _ => {}
            }
        }
        if last_point != start_point {
            writer.write_line(last_point, start_point);
        }

        if !contour_found {
            break;
        }
    }

    writer.finish()
}

// ============================================================================
// TessellateStrokesRenderStep::writeVertices & writeUniformsAndTextures
// ============================================================================

/// Uniforms for `TessellateStrokesRenderStep::writeUniformsAndTextures`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TessellateStrokesUniforms {
    /// Column-major 2x2: `[rc(0,0), rc(1,0), rc(0,1), rc(1,1)]`.
    pub affine_matrix: [f32; 4],
    /// `[rc(0,3), rc(1,3)]`.
    pub translate: [f32; 2],
    pub max_scale: f32,
}

/// Exact port of `TessellateStrokesRenderStep::writeUniformsAndTextures`.
#[inline]
pub fn tessellate_strokes_uniforms(m: &[f32; 16], max_scale: f32) -> TessellateStrokesUniforms {
    TessellateStrokesUniforms {
        affine_matrix: [
            m44_rc(m, 0, 0),
            m44_rc(m, 1, 0),
            m44_rc(m, 0, 1),
            m44_rc(m, 1, 1),
        ],
        translate: [m44_rc(m, 0, 3), m44_rc(m, 1, 3)],
        max_scale,
    }
}

/// Exact port of `TessellateStrokesRenderStep::writeVertices`.
#[allow(clippy::too_many_arguments)]
pub fn tessellate_strokes(
    verbs: &[u8],
    pts: &[[f32; 2]],
    weights: &[f32],
    m: &[f32; 16],
    max_scale: f32,
    stroke_half_width: f32,
    stroke_join_limit: f32,
    stroke_cap: PaintCap,
    depth: f32,
    ssbo_index: u32,
    infinity_support: bool,
) -> TessellatePatchesOutput {
    let prealloc = strokes_prealloc_count(verbs.len() as i32).max(0) as usize;
    let mut writer = PatchWriter::new(
        PatchMode::Strokes,
        !infinity_support,
        m,
        max_scale,
        depth,
        ssbo_index,
        prealloc,
    );
    writer.set_stroke_params(stroke_half_width, stroke_join_limit);

    let mut pi = 0usize;
    let mut wi = 0usize;
    for &verb in verbs {
        match verb {
            VERB_MOVE => {
                let p0 = pts[pi];
                pi += 1;
                writer.write_deferred_stroke_patch(p0, Some(stroke_cap));
            }
            VERB_CLOSE => {
                writer.close_deferred_stroke_patch(stroke_cap);
            }
            VERB_LINE => {
                let p0 = pts[pi - 1];
                let p1 = pts[pi];
                pi += 1;
                writer.write_line(p0, p1);
            }
            VERB_QUAD => {
                let p0 = pts[pi - 1];
                let p1 = pts[pi];
                let p2 = pts[pi + 1];
                pi += 2;
                let q = [pt(p0), pt(p1), pt(p2)];
                if conic_has_cusp(q) {
                    let t = find_quad_mid_tangent(&q);
                    let cusp = to_arr(eval_quad_at(&q, t));
                    writer.write_circle(cusp);
                    writer.write_line(p0, cusp);
                    writer.write_line(cusp, p2);
                } else {
                    writer.write_quadratic(p0, p1, p2);
                }
            }
            VERB_CONIC => {
                let p0 = pts[pi - 1];
                let p1 = pts[pi];
                let p2 = pts[pi + 1];
                let w = weights[wi];
                pi += 2;
                wi += 1;
                let q = [pt(p0), pt(p1), pt(p2)];
                if conic_has_cusp(q) {
                    let conic = Conic { pts: q, w };
                    let cusp = to_arr(conic.eval_at(conic.find_mid_tangent()));
                    writer.write_circle(cusp);
                    writer.write_line(p0, cusp);
                    writer.write_line(cusp, p2);
                } else {
                    writer.write_conic(p0, p1, p2, w);
                }
            }
            VERB_CUBIC => {
                let p0 = pts[pi - 1];
                let p1 = pts[pi];
                let p2 = pts[pi + 1];
                let p3 = pts[pi + 2];
                pi += 3;
                let c = [pt(p0), pt(p1), pt(p2), pt(p3)];
                let (num_chops, t, are_cusps) = find_cubic_convex_180_chops(&c);
                if num_chops == 0 {
                    writer.write_cubic(p0, p1, p2, p3);
                } else if num_chops == 1 {
                    let mut chops = [Point::default(); 7];
                    chop_cubic_at_1(&c, &mut chops, t[0]);
                    if are_cusps {
                        writer.write_circle(to_arr(chops[3]));
                        chops[2] = chops[3];
                        chops[4] = chops[3];
                    }
                    writer.write_cubic(
                        to_arr(chops[0]),
                        to_arr(chops[1]),
                        to_arr(chops[2]),
                        to_arr(chops[3]),
                    );
                    writer.write_cubic(
                        to_arr(chops[3]),
                        to_arr(chops[4]),
                        to_arr(chops[5]),
                        to_arr(chops[6]),
                    );
                } else {
                    debug_assert_eq!(num_chops, 2);
                    let mut chops = [Point::default(); 10];
                    chop_cubic_at_2(&c, &mut chops, t[0], t[1]);
                    if are_cusps {
                        writer.write_circle(to_arr(chops[3]));
                        writer.write_circle(to_arr(chops[6]));
                        writer.write_line(to_arr(chops[0]), to_arr(chops[3]));
                        writer.write_line(to_arr(chops[3]), to_arr(chops[6]));
                        writer.write_line(to_arr(chops[6]), to_arr(chops[9]));
                    } else {
                        writer.write_cubic(
                            to_arr(chops[0]),
                            to_arr(chops[1]),
                            to_arr(chops[2]),
                            to_arr(chops[3]),
                        );
                        writer.write_cubic(
                            to_arr(chops[3]),
                            to_arr(chops[4]),
                            to_arr(chops[5]),
                            to_arr(chops[6]),
                        );
                        writer.write_cubic(
                            to_arr(chops[6]),
                            to_arr(chops[7]),
                            to_arr(chops[8]),
                            to_arr(chops[9]),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    writer.write_deferred_stroke_patch([0.0, 0.0], Some(stroke_cap));
    writer.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY_M44: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];

    #[test]
    fn middle_out_fan_quad_and_pentagon() {
        // Square: 4 vertices -> 2 triangles -> 6 output vertices
        let verbs = [VERB_MOVE, VERB_LINE, VERB_LINE, VERB_LINE, VERB_CLOSE];
        let pts = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let out = tessellate_middle_out_fan(&verbs, &pts, 0.5, 3);
        assert_eq!(out.vertex_count, 6);
        assert_eq!(out.bytes.len(), 6 * 16);
    }

    #[test]
    fn tessellate_curves_and_wedges_and_strokes() {
        // Simple contour: move -> quad -> close
        let verbs = [VERB_MOVE, VERB_QUAD, VERB_CLOSE];
        let pts = [[0.0, 0.0], [50.0, 100.0], [100.0, 0.0]];

        let curves = tessellate_curves(&verbs, &pts, &[], &IDENTITY_M44, 1.0, 0.25, 1, true);
        assert_eq!(curves.patch_count, 1);
        assert_eq!(curves.stride, 40);
        assert_eq!(curves.bytes.len(), 40);
        assert!(curves.vertex_count > 0);

        let curves_no_inf = tessellate_curves(&verbs, &pts, &[], &IDENTITY_M44, 1.0, 0.25, 1, false);
        assert_eq!(curves_no_inf.stride, 44);
        assert_eq!(curves_no_inf.patch_count, 1);

        let wedges = tessellate_wedges(&verbs, &pts, &[], &IDENTITY_M44, 1.0, 0.25, 2, true);
        // 1 quad + 1 implicit closing line = 2 wedges
        assert_eq!(wedges.patch_count, 2);
        assert_eq!(wedges.stride, 48);
        assert!(wedges.vertex_count >= 6);

        let strokes = tessellate_strokes(
            &verbs,
            &pts,
            &[],
            &IDENTITY_M44,
            1.0,
            4.0,
            -1.0,
            PaintCap::Round,
            0.25,
            5,
            true,
        );
        // Closed contour with 1 quad + closing line -> 2 patches (joined, no caps)
        assert_eq!(strokes.patch_count, 2);
        assert_eq!(strokes.stride, 56);
        assert!(strokes.vertex_count >= 12);

        // Open contour with round caps -> quad + 2 round cap circles = 3 patches
        let open_verbs = [VERB_MOVE, VERB_QUAD];
        let open_strokes = tessellate_strokes(
            &open_verbs,
            &pts,
            &[],
            &IDENTITY_M44,
            1.0,
            4.0,
            -1.0,
            PaintCap::Round,
            0.25,
            5,
            true,
        );
        assert_eq!(open_strokes.patch_count, 3);
    }

    #[test]
    fn tessellate_strokes_s_curve_chops_and_uniforms() {
        let verbs = [VERB_MOVE, VERB_CUBIC];
        let pts = [[0.0, 0.0], [10.0, 20.0], [20.0, -20.0], [30.0, 0.0]];
        let strokes = tessellate_strokes(
            &verbs,
            &pts,
            &[],
            &IDENTITY_M44,
            1.0,
            2.0,
            4.0,
            PaintCap::Butt,
            0.5,
            8,
            true,
        );
        // S-curve chops into 2 convex cubics (butt cap adds 0 cap patches)
        assert_eq!(strokes.patch_count, 2);

        let mut m = IDENTITY_M44;
        m[0] = 2.0;
        m[5] = 3.0;
        m[12] = 10.0;
        m[13] = 20.0;
        let u = tessellate_strokes_uniforms(&m, 3.0);
        assert_eq!(u.affine_matrix, [2.0, 0.0, 0.0, 3.0]);
        assert_eq!(u.translate, [10.0, 20.0]);
        assert_eq!(u.max_scale, 3.0);
    }
}
