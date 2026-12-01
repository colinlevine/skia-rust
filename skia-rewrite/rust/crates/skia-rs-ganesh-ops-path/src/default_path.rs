//! Safe Rust port of `src/gpu/ganesh/ops/DefaultPathRenderer.cpp`.
//!
//! Includes single-pass classification, stencil pass planning, inverse-fill cover rect/matrix
//! calculation, primitive type selection, and the full `PathGeoBuilder` chunked path flattening
//! and triangle-fan / hairline index generator.

use crate::types::{
    conic_to_quads, AaType, CanDrawPath, IterPathRecord, PathFillType, PathVerb, StencilSupport,
    MAX_GPU_PATH_RENDERER_VERBS,
};
use crate::matrix_cheap_equal;
use skia_rs_ganesh_geom::path_utils::{
    cubic_point_count, generate_cubic_points, generate_quadratic_points, quadratic_point_count,
    MAX_POINTS_PER_CURVE,
};
use skia_rs_geometry::{scalar_round_to_int, Matrix, Point, Rect};

/// Matches `GrPrimitiveType` subset used by `DefaultPathOp`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum DefaultPrimType {
    Triangles = 0,
    Lines = 1,
    LineStrip = 2,
}

impl DefaultPrimType {
    #[inline]
    pub const fn is_indexed(self) -> bool {
        matches!(self, Self::Lines | Self::Triangles)
    }

    #[inline]
    pub const fn is_hairline(self) -> bool {
        matches!(self, Self::Lines | Self::LineStrip)
    }

    #[inline]
    pub const fn index_scale(self) -> usize {
        match self {
            Self::Lines => 2,
            Self::Triangles => 3,
            Self::LineStrip => 0,
        }
    }
}

/// Identifies which stencil settings constant each pass uses in `DefaultPathRenderer::internalDrawPath`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum DefaultStencilPass {
    User = 0,
    DirectToStencil = 1,
    EoStencilPass = 2,
    EoColorPass = 3,
    InvEoColorPass = 4,
    WindStencilPass = 5,
    WindColorPass = 6,
    InvWindColorPass = 7,
}

/// Pass plan for `DefaultPathRenderer::internalDrawPath`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DefaultPassPlan {
    pub pass_count: i32,
    pub passes: [DefaultStencilPass; 2],
    pub reverse: bool,
    pub last_pass_is_bounds: bool,
    pub new_coverage: u8,
}

/// Matches `single_pass_shape` in `DefaultPathRenderer.cpp`.
#[inline]
pub const fn single_pass_shape(
    inverse_filled: bool,
    is_simple_fill: bool,
    known_to_be_convex: bool,
) -> bool {
    if inverse_filled {
        return false;
    }
    if is_simple_fill {
        return known_to_be_convex;
    }
    true
}

/// Matches `DefaultPathRenderer::onGetStencilSupport`.
#[inline]
pub const fn get_stencil_support(single_pass: bool) -> StencilSupport {
    if single_pass {
        StencilSupport::NoRestriction
    } else {
        StencilSupport::StencilOnly
    }
}

/// Matches `DefaultPathRenderer::onCanDrawPath`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub const fn can_draw_path(
    single_pass: bool,
    is_hairline: bool,
    can_use_stencil: bool,
    aa_type: AaType,
    is_simple_fill: bool,
    avoid_line_draws: bool,
    verb_count: i32,
) -> CanDrawPath {
    if !(single_pass || is_hairline) && !can_use_stencil {
        return CanDrawPath::No;
    }
    if !matches!(aa_type, AaType::None | AaType::Msaa) {
        return CanDrawPath::No;
    }
    if !is_simple_fill && !is_hairline {
        return CanDrawPath::No;
    }
    if avoid_line_draws && is_hairline {
        return CanDrawPath::No;
    }
    if verb_count > MAX_GPU_PATH_RENDERER_VERBS {
        return CanDrawPath::No;
    }
    CanDrawPath::AsBackup
}

/// Computes the 1- or 2-pass stencil/color plan for `DefaultPathRenderer::internalDrawPath`.
pub fn plan_internal_draw_path(
    is_hairline: bool,
    hairline_coverage: f32,
    single_pass: bool,
    fill_type: PathFillType,
    stencil_only: bool,
) -> DefaultPassPlan {
    let new_coverage: u8 = if is_hairline {
        scalar_round_to_int(hairline_coverage * 255.0_f32) as u8
    } else {
        0xff
    };

    if is_hairline || single_pass {
        let pass0 = if stencil_only {
            DefaultStencilPass::DirectToStencil
        } else {
            DefaultStencilPass::User
        };
        return DefaultPassPlan {
            pass_count: 1,
            passes: [pass0, DefaultStencilPass::User],
            reverse: false,
            last_pass_is_bounds: false,
            new_coverage,
        };
    }

    match fill_type {
        PathFillType::InverseEvenOdd | PathFillType::EvenOdd => {
            let reverse = matches!(fill_type, PathFillType::InverseEvenOdd);
            if stencil_only {
                DefaultPassPlan {
                    pass_count: 1,
                    passes: [DefaultStencilPass::EoStencilPass, DefaultStencilPass::User],
                    reverse,
                    last_pass_is_bounds: false,
                    new_coverage,
                }
            } else {
                let p1 = if reverse {
                    DefaultStencilPass::InvEoColorPass
                } else {
                    DefaultStencilPass::EoColorPass
                };
                DefaultPassPlan {
                    pass_count: 2,
                    passes: [DefaultStencilPass::EoStencilPass, p1],
                    reverse,
                    last_pass_is_bounds: true,
                    new_coverage,
                }
            }
        }
        PathFillType::InverseWinding | PathFillType::Winding => {
            let reverse = matches!(fill_type, PathFillType::InverseWinding);
            if stencil_only {
                DefaultPassPlan {
                    pass_count: 1,
                    passes: [DefaultStencilPass::WindStencilPass, DefaultStencilPass::User],
                    reverse,
                    last_pass_is_bounds: false,
                    new_coverage,
                }
            } else {
                let p1 = if reverse {
                    DefaultStencilPass::InvWindColorPass
                } else {
                    DefaultStencilPass::WindColorPass
                };
                DefaultPassPlan {
                    pass_count: 2,
                    passes: [DefaultStencilPass::WindStencilPass, p1],
                    reverse,
                    last_pass_is_bounds: true,
                    new_coverage,
                }
            }
        }
    }
}

/// Cover pass rect + view/local matrices for `DefaultPathRenderer::internalDrawPath`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CoverPassGeometry {
    pub bounds: Rect,
    pub view_matrix: Matrix,
    pub local_matrix: Matrix,
}

/// Computes the bounds, viewMatrix, and localMatrix for the final bounds-cover pass.
pub fn compute_cover_pass_geometry(
    path_bounds: Rect,
    dev_bounds: Rect,
    view_matrix: &Matrix,
    reverse: bool,
) -> Option<CoverPassGeometry> {
    let mut local_matrix = Matrix::identity();
    let bounds = if reverse {
        let mut b = dev_bounds;
        if !view_matrix.has_perspective() {
            if let Some(vmi) = view_matrix.invert() {
                b = crate::matrix_map_rect(&vmi, b);
            } else {
                return None;
            }
        } else if let Some(inv) = view_matrix.invert() {
            local_matrix = inv;
        } else {
            return None;
        }
        b
    } else {
        path_bounds
    };

    let view_m = if reverse && view_matrix.has_perspective() {
        Matrix::identity()
    } else {
        *view_matrix
    };

    Some(CoverPassGeometry {
        bounds,
        view_matrix: view_m,
        local_matrix,
    })
}

/// Matches `PathGeoBuilder::PathHasMultipleSubpaths`.
pub fn path_has_multiple_subpaths(records: &[IterPathRecord]) -> bool {
    let mut first = true;
    for rec in records {
        if matches!(rec.path_verb(), PathVerb::Move) && !first {
            return true;
        }
        first = false;
    }
    false
}

/// Matches `DefaultPathOp::primType()`.
#[inline]
pub const fn choose_prim_type(
    is_hairline: bool,
    instance_count: usize,
    first_path_has_multiple_subpaths: bool,
) -> DefaultPrimType {
    if is_hairline {
        let is_indexed = instance_count > 1 || first_path_has_multiple_subpaths;
        if is_indexed {
            DefaultPrimType::Lines
        } else {
            DefaultPrimType::LineStrip
        }
    } else {
        DefaultPrimType::Triangles
    }
}

/// Matches `DefaultPathOp::onCombineIfPossible` (after `fHelper.isCompatible`).
pub fn can_combine(
    helper_compatible: bool,
    color_a: [f32; 4],
    color_b: [f32; 4],
    cov_a: u8,
    cov_b: u8,
    mat_a: &Matrix,
    mat_b: &Matrix,
    is_hairline_a: bool,
    is_hairline_b: bool,
) -> bool {
    helper_compatible
        && color_a == color_b
        && cov_a == cov_b
        && matrix_cheap_equal(mat_a, mat_b)
        && is_hairline_a == is_hairline_b
}

/// A single output mesh chunk emitted by `DefaultPathGeoBuilder`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DefaultPathChunk {
    pub vertices: Vec<Point>,
    pub indices: Vec<u16>,
}

/// Safe Rust implementation of `PathGeoBuilder` from `DefaultPathRenderer.cpp`.
/// Flattens paths into chunked vertex/index arrays that never overflow 16-bit indices
/// and properly weld triangle fans / polylines across chunk boundaries.
pub struct DefaultPathGeoBuilder {
    prim_type: DefaultPrimType,
    max_verts_per_chunk: usize,
    max_indices_per_chunk: usize,
    cur_verts: Vec<Point>,
    cur_indices: Vec<u16>,
    subpath_index_start: u16,
    subpath_start_point: Point,
    chunks: Vec<DefaultPathChunk>,
}

impl DefaultPathGeoBuilder {
    /// Default chunk size matching `kFallbackVerticesPerChunk = 16384` in `DefaultPathRenderer.cpp`.
    pub const DEFAULT_VERTS_PER_CHUNK: usize = 16384;

    pub fn new(prim_type: DefaultPrimType) -> Self {
        let max_v = Self::DEFAULT_VERTS_PER_CHUNK;
        let max_i = max_v * prim_type.index_scale();
        Self::with_chunk_limits(prim_type, max_v, max_i)
    }

    pub fn with_chunk_limits(
        prim_type: DefaultPrimType,
        max_verts_per_chunk: usize,
        max_indices_per_chunk: usize,
    ) -> Self {
        let min_v = (MAX_POINTS_PER_CURVE as usize) + 2;
        let max_v = max_verts_per_chunk.max(min_v).min(u16::MAX as usize);
        let min_i = (MAX_POINTS_PER_CURVE as usize) * prim_type.index_scale();
        let max_i = if prim_type.is_indexed() {
            max_indices_per_chunk.max(min_i)
        } else {
            0
        };
        Self {
            prim_type,
            max_verts_per_chunk: max_v,
            max_indices_per_chunk: max_i,
            cur_verts: Vec::with_capacity(256),
            cur_indices: Vec::with_capacity(if prim_type.is_indexed() { 512 } else { 0 }),
            subpath_index_start: 0,
            subpath_start_point: Point::ZERO,
            chunks: Vec::new(),
        }
    }

    fn flush_current_chunk(&mut self) {
        let has_data = if self.prim_type.is_indexed() {
            !self.cur_indices.is_empty()
        } else {
            !self.cur_verts.is_empty()
        };
        if has_data {
            let chunk = DefaultPathChunk {
                vertices: std::mem::take(&mut self.cur_verts),
                indices: std::mem::take(&mut self.cur_indices),
            };
            self.chunks.push(chunk);
        } else {
            self.cur_verts.clear();
            self.cur_indices.clear();
        }
        self.subpath_index_start = 0;
    }

    fn ensure_space(&mut self, verts_needed: usize, indices_needed: usize, last_point: Option<Point>) {
        if self.cur_verts.len() + verts_needed > self.max_verts_per_chunk
            || (self.prim_type.is_indexed()
                && self.cur_indices.len() + indices_needed > self.max_indices_per_chunk)
        {
            self.flush_current_chunk();
            if let Some(lp) = last_point {
                if !self.prim_type.is_hairline() {
                    self.cur_verts.push(self.subpath_start_point);
                }
                self.cur_verts.push(lp);
            }
        }
    }

    fn append_contour_edge_indices(&mut self, edge_v0_idx: u16) {
        if !self.prim_type.is_hairline() {
            self.cur_indices.push(self.subpath_index_start);
        }
        self.cur_indices.push(edge_v0_idx);
        self.cur_indices.push(edge_v0_idx + 1);
    }

    pub fn move_to(&mut self, p: Point) {
        self.ensure_space(1, 0, None);
        if !self.prim_type.is_hairline() {
            self.subpath_index_start = self.cur_verts.len() as u16;
            self.subpath_start_point = p;
        }
        self.cur_verts.push(p);
    }

    pub fn add_line(&mut self, pts: [Point; 2]) {
        let idx_scale = self.prim_type.index_scale();
        self.ensure_space(1, idx_scale, Some(pts[0]));
        if self.prim_type.is_indexed() {
            let prev_idx = (self.cur_verts.len() - 1) as u16;
            self.append_contour_edge_indices(prev_idx);
        }
        self.cur_verts.push(pts[1]);
    }

    pub fn add_quad(&mut self, pts: [Point; 3], src_space_tol_sqd: f32, src_space_tol: f32) {
        let max_curve = MAX_POINTS_PER_CURVE as usize;
        self.ensure_space(max_curve, max_curve * self.prim_type.index_scale(), Some(pts[0]));
        let first_q_pt_idx = (self.cur_verts.len() - 1) as u16;
        let rem = quadratic_point_count(&pts, src_space_tol);
        let num_pts = generate_quadratic_points(
            pts[0],
            pts[1],
            pts[2],
            src_space_tol_sqd,
            &mut self.cur_verts,
            rem,
        ) as u16;
        if self.prim_type.is_indexed() {
            for i in 0..num_pts {
                self.append_contour_edge_indices(first_q_pt_idx + i);
            }
        }
    }

    pub fn add_conic(
        &mut self,
        weight: f32,
        pts: [Point; 3],
        src_space_tol_sqd: f32,
        src_space_tol: f32,
    ) {
        let (quad_pts, quad_cnt) = conic_to_quads(pts, weight, src_space_tol);
        for i in 0..quad_cnt {
            self.add_quad(
                [quad_pts[2 * i], quad_pts[2 * i + 1], quad_pts[2 * i + 2]],
                src_space_tol_sqd,
                src_space_tol,
            );
        }
    }

    pub fn add_cubic(&mut self, pts: [Point; 4], src_space_tol_sqd: f32, src_space_tol: f32) {
        let max_curve = MAX_POINTS_PER_CURVE as usize;
        self.ensure_space(max_curve, max_curve * self.prim_type.index_scale(), Some(pts[0]));
        let first_c_pt_idx = (self.cur_verts.len() - 1) as u16;
        let rem = cubic_point_count(&pts, src_space_tol);
        let num_pts = generate_cubic_points(
            pts[0],
            pts[1],
            pts[2],
            pts[3],
            src_space_tol_sqd,
            &mut self.cur_verts,
            rem,
        ) as u16;
        if self.prim_type.is_indexed() {
            for i in 0..num_pts {
                self.append_contour_edge_indices(first_c_pt_idx + i);
            }
        }
    }

    pub fn add_path(&mut self, records: &[IterPathRecord], src_space_tol: f32) {
        let src_space_tol_sqd = src_space_tol * src_space_tol;
        for rec in records {
            match rec.path_verb() {
                PathVerb::Move => self.move_to(rec.pts[0]),
                PathVerb::Line => self.add_line([rec.pts[0], rec.pts[1]]),
                PathVerb::Conic => self.add_conic(
                    rec.conic_weight,
                    [rec.pts[0], rec.pts[1], rec.pts[2]],
                    src_space_tol_sqd,
                    src_space_tol,
                ),
                PathVerb::Quad => self.add_quad(
                    [rec.pts[0], rec.pts[1], rec.pts[2]],
                    src_space_tol_sqd,
                    src_space_tol,
                ),
                PathVerb::Cubic => self.add_cubic(rec.pts, src_space_tol_sqd, src_space_tol),
                PathVerb::Close => {}
            }
        }
    }

    pub fn finish(mut self) -> Vec<DefaultPathChunk> {
        self.flush_current_chunk();
        self.chunks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pass_plans() {
        // Convex fill -> single pass
        let p = plan_internal_draw_path(false, 1.0, true, PathFillType::Winding, false);
        assert_eq!(p.pass_count, 1);
        assert_eq!(p.passes[0], DefaultStencilPass::User);
        assert!(!p.last_pass_is_bounds);

        // Concave even-odd -> 2 pass
        let eo = plan_internal_draw_path(false, 1.0, false, PathFillType::EvenOdd, false);
        assert_eq!(eo.pass_count, 2);
        assert_eq!(eo.passes[0], DefaultStencilPass::EoStencilPass);
        assert_eq!(eo.passes[1], DefaultStencilPass::EoColorPass);
        assert!(eo.last_pass_is_bounds);
        assert!(!eo.reverse);

        // Inverse winding stencil-only -> 1 pass
        let inv_st =
            plan_internal_draw_path(false, 1.0, false, PathFillType::InverseWinding, true);
        assert_eq!(inv_st.pass_count, 1);
        assert_eq!(inv_st.passes[0], DefaultStencilPass::WindStencilPass);
        assert!(!inv_st.last_pass_is_bounds);
        assert!(inv_st.reverse);
    }

    #[test]
    fn test_geo_builder_triangle_fan() {
        let recs = [
            IterPathRecord {
                verb: PathVerb::Move as u8,
                pts: [Point::new(0.0, 0.0), Point::ZERO, Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(0.0, 0.0), Point::new(10.0, 0.0), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(10.0, 0.0), Point::new(10.0, 10.0), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(10.0, 10.0), Point::new(0.0, 10.0), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
        ];
        let mut builder = DefaultPathGeoBuilder::new(DefaultPrimType::Triangles);
        builder.add_path(&recs, 0.25);
        let chunks = builder.finish();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].vertices.len(), 4);
        assert_eq!(chunks[0].indices, vec![0, 0, 1, 0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn test_geo_builder_hairline_line_strip() {
        let recs = [
            IterPathRecord {
                verb: PathVerb::Move as u8,
                pts: [Point::new(0.0, 0.0), Point::ZERO, Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(0.0, 0.0), Point::new(5.0, 5.0), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
        ];
        assert!(!path_has_multiple_subpaths(&recs));
        assert_eq!(choose_prim_type(true, 1, false), DefaultPrimType::LineStrip);
        let mut builder = DefaultPathGeoBuilder::new(DefaultPrimType::LineStrip);
        builder.add_path(&recs, 0.25);
        let chunks = builder.finish();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].vertices.len(), 2);
        assert!(chunks[0].indices.is_empty());
    }
}
