//! Safe Rust port of `src/gpu/ganesh/ops/AAConvexPathRenderer.cpp`.
//!
//! Includes convex path eligibility, segment extraction, degenerate-line detection, center-of-mass
//! and outward normal/bisector calculation, quad UV & vertex/index generation with 16-bit index
//! draw splitting, and `QuadEdgeEffect` SkSL fragment code generation.

use crate::types::{all_points_eq, conic_to_quads, AaType, CanDrawPath, IterPathRecord, PathVerb};
use crate::{make_orthog, matrix_cheap_equal, matrix_map_point};
use skia_rs_ganesh_geom::path_utils::{
    convert_cubic_to_quads_constrain_to_tangents, quad_uv_matrix_set, PathFirstDirection,
};
use skia_rs_geometry::{scalar_nearly_zero, Matrix, Point, SK_SCALAR_NEARLY_ZERO};

/// Matches `kClose = SK_Scalar1 / 16` in `AAConvexPathRenderer.cpp`.
pub const K_CLOSE: f32 = 1.0_f32 / 16.0_f32;
pub const K_CLOSE_SQD: f32 = K_CLOSE * K_CLOSE;

/// Matches `kStableLargeNegativeValue = -SK_ScalarMax / 1000000`.
pub const K_STABLE_LARGE_NEGATIVE_VALUE: f32 = -f32::MAX / 1_000_000.0_f32;

/// Matches `Segment` in `AAConvexPathRenderer.cpp`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Segment {
    pub is_quad: bool,
    pub pts: [Point; 2],
    pub norms: [Point; 2],
    pub mid: Point,
}

impl Segment {
    #[inline]
    pub const fn count_points(&self) -> usize {
        if self.is_quad { 2 } else { 1 }
    }

    #[inline]
    pub const fn end_pt(&self) -> Point {
        self.pts[if self.is_quad { 1 } else { 0 }]
    }

    #[inline]
    pub const fn end_norm(&self) -> Point {
        self.norms[if self.is_quad { 1 } else { 0 }]
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum DegenerateStage {
    Initial,
    Point,
    Line,
    NonDegenerate,
}

#[derive(Copy, Clone, Debug)]
struct DegenerateTestData {
    stage: DegenerateStage,
    first_point: Point,
    line_normal: Point,
    line_c: f32,
}

impl DegenerateTestData {
    const fn new() -> Self {
        Self {
            stage: DegenerateStage::Initial,
            first_point: Point::ZERO,
            line_normal: Point::ZERO,
            line_c: 0.0,
        }
    }

    #[inline]
    const fn is_degenerate(&self) -> bool {
        !matches!(self.stage, DegenerateStage::NonDegenerate)
    }

    fn update(&mut self, pt: Point) {
        match self.stage {
            DegenerateStage::Initial => {
                self.first_point = pt;
                self.stage = DegenerateStage::Point;
            }
            DegenerateStage::Point => {
                if Point::distance_to_sqd(pt, self.first_point) > K_CLOSE_SQD {
                    let mut n = Point::new(pt.x - self.first_point.x, pt.y - self.first_point.y);
                    n.normalize();
                    // SkPointPriv::MakeOrthog defaults to kRight_Side -> (-y, x)
                    n = make_orthog(n, true);
                    self.line_normal = n;
                    self.line_c = -n.dot(self.first_point);
                    self.stage = DegenerateStage::Line;
                }
            }
            DegenerateStage::Line => {
                if (self.line_normal.dot(pt) + self.line_c).abs() > K_CLOSE {
                    self.stage = DegenerateStage::NonDegenerate;
                }
            }
            DegenerateStage::NonDegenerate => {}
        }
    }
}

/// Matches `AAConvexPathRenderer::onCanDrawPath`.
#[inline]
pub const fn can_draw_path(
    shader_derivative_support: bool,
    aa_type: AaType,
    is_simple_fill: bool,
    inverse_filled: bool,
    known_to_be_convex: bool,
    known_direction: bool,
) -> CanDrawPath {
    if shader_derivative_support
        && matches!(aa_type, AaType::Coverage)
        && is_simple_fill
        && !inverse_filled
        && known_to_be_convex
        && known_direction
    {
        CanDrawPath::Yes
    } else {
        CanDrawPath::No
    }
}

/// Matches `AAConvexPathOp::onCombineIfPossible` (after `fHelper.isCompatible`).
#[inline]
pub fn can_combine(
    helper_compatible: bool,
    uses_local_coords: bool,
    this_view_matrix: &Matrix,
    that_view_matrix: &Matrix,
) -> bool {
    if !helper_compatible {
        return false;
    }
    if uses_local_coords && !matrix_cheap_equal(this_view_matrix, that_view_matrix) {
        return false;
    }
    true
}

/// Matches `center_of_mass` in `AAConvexPathRenderer.cpp`.
pub fn center_of_mass(segments: &[Segment]) -> Option<Point> {
    let mut area = 0.0_f32;
    let mut center = Point::ZERO;
    let count = segments.len();
    if count == 0 {
        return None;
    }
    let mut p0 = Point::ZERO;
    if count > 2 {
        p0 = segments[0].end_pt();
        let mut pj = Point::new(segments[1].end_pt().x - p0.x, segments[1].end_pt().y - p0.y);
        for i in 1..(count - 1) {
            let pi = pj;
            let ep = segments[i + 1].end_pt();
            pj = Point::new(ep.x - p0.x, ep.y - p0.y);
            let t = pi.cross(pj);
            area += t;
            center.x += (pi.x + pj.x) * t;
            center.y += (pi.y + pj.y) * t;
        }
    }

    let c = if scalar_nearly_zero(area, SK_SCALAR_NEARLY_ZERO) {
        let mut avg = Point::ZERO;
        for seg in segments {
            let pt = seg.end_pt();
            avg.x += pt.x;
            avg.y += pt.y;
        }
        let denom = 1.0_f32 / (count as f32);
        avg.scale(denom)
    } else {
        area *= 3.0_f32;
        let inv = 1.0_f32 / area;
        let scaled = center.scale(inv);
        Point::new(scaled.x + p0.x, scaled.y + p0.y)
    };

    if !c.x.is_nan() && !c.y.is_nan() && c.is_finite() {
        Some(c)
    } else {
        None
    }
}

/// Matches `get_direction` in `AAConvexPathRenderer.cpp`.
pub fn adjust_direction(dir: PathFirstDirection, m: &Matrix) -> Option<PathFirstDirection> {
    if matches!(dir, PathFirstDirection::Unknown) {
        return None;
    }
    let mat = m.mat;
    let det2x2 = mat[0] * mat[4] - mat[1] * mat[3];
    if det2x2 < 0.0 {
        Some(match dir {
            PathFirstDirection::CW => PathFirstDirection::CCW,
            PathFirstDirection::CCW => PathFirstDirection::CW,
            PathFirstDirection::Unknown => PathFirstDirection::Unknown,
        })
    } else {
        Some(dir)
    }
}

fn add_line_to_segment(pt: Point, segments: &mut Vec<Segment>) {
    segments.push(Segment {
        is_quad: false,
        pts: [pt, Point::ZERO],
        norms: [Point::ZERO; 2],
        mid: Point::ZERO,
    });
}

fn add_quad_segment(pts: &[Point; 3], segments: &mut Vec<Segment>) {
    if Point::distance_to_line_segment_between_sqd(pts[1], pts[0], pts[2]) < K_CLOSE_SQD {
        if pts[0] != pts[2] {
            add_line_to_segment(pts[2], segments);
        }
    } else {
        segments.push(Segment {
            is_quad: true,
            pts: [pts[1], pts[2]],
            norms: [Point::ZERO; 2],
            mid: Point::ZERO,
        });
    }
}

fn add_cubic_segments(pts: &[Point; 4], dir: PathFirstDirection, segments: &mut Vec<Segment>) {
    let mut quads = Vec::with_capacity(15);
    convert_cubic_to_quads_constrain_to_tangents(pts, 1.0_f32, dir, &mut quads);
    let mut q = 0;
    while q + 2 < quads.len() {
        add_quad_segment(&[quads[q], quads[q + 1], quads[q + 2]], segments);
        q += 3;
    }
}

/// Matches `compute_vectors` in `AAConvexPathRenderer.cpp`.
pub fn compute_vectors(
    segments: &mut [Segment],
    dir: PathFirstDirection,
) -> Option<(Point, i32, i32)> {
    let fan_pt = center_of_mass(segments)?;
    let count = segments.len();

    // Make the normals point towards the outside.
    // kCCW -> kRight_Side (true), kCW -> kLeft_Side (false).
    let right_side = matches!(dir, PathFirstDirection::CCW);

    let mut v_count64: i64 = 0;
    let mut i_count64: i64 = 0;

    for a in 0..count {
        let prev_end = segments[a].end_pt();
        let b = (a + 1) % count;
        let n = segments[b].count_points();
        let mut prev_pt = prev_end;
        for p in 0..n {
            let cur = segments[b].pts[p];
            let mut norm = Point::new(cur.x - prev_pt.x, cur.y - prev_pt.y);
            norm.normalize();
            norm = make_orthog(norm, right_side);
            segments[b].norms[p] = norm;
            prev_pt = cur;
        }
        if !segments[b].is_quad {
            v_count64 += 5;
            i_count64 += 9;
        } else {
            v_count64 += 6;
            i_count64 += 12;
        }
    }

    for a in 0..count {
        let sega_end_norm = segments[a].end_norm();
        let b = (a + 1) % count;
        let segb_norm0 = segments[b].norms[0];
        let mut mid = Point::new(segb_norm0.x + sega_end_norm.x, segb_norm0.y + sega_end_norm.y);
        mid.normalize();
        segments[b].mid = mid;
        v_count64 += 4;
        i_count64 += 6;
    }

    if v_count64 > i32::MAX as i64 || i_count64 > i32::MAX as i64 {
        return None;
    }
    Some((fan_pt, v_count64 as i32, i_count64 as i32))
}

/// Output vertex attributes for `AAConvexPathOp` (excluding color, which is constant per path).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ConvexVertex {
    pub pos: Point,
    pub uv: Point,
    pub d0: f32,
    pub d1: f32,
}

/// Draw split descriptor matching `Draw` in `AAConvexPathRenderer.cpp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ConvexDraw {
    pub vertex_count: i32,
    pub index_count: i32,
}

/// Complete tessellated geometry for a single convex path in `AAConvexPathOp`.
#[derive(Clone, Debug, Default)]
pub struct ConvexPathGeometry {
    pub vertices: Vec<ConvexVertex>,
    pub indices: Vec<u16>,
    pub draws: Vec<ConvexDraw>,
    pub allocated_vertex_count: i32,
    pub allocated_index_count: i32,
}

/// Runs `get_segments` + `create_vertices` from `AAConvexPathRenderer.cpp` in pure safe Rust.
/// `records` must come from `SkPath::Iter(path, /*forceClose=*/true)`.
pub fn build_convex_path_geometry(
    records: &[IterPathRecord],
    m: &Matrix,
    raw_first_dir: PathFirstDirection,
) -> Option<ConvexPathGeometry> {
    let dir = adjust_direction(raw_first_dir, m)?;
    let mut degenerate_data = DegenerateTestData::new();
    let mut segments = Vec::with_capacity(16);

    for rec in records {
        match rec.path_verb() {
            PathVerb::Move => {
                degenerate_data.update(matrix_map_point(m, rec.pts[0]));
            }
            PathVerb::Line => {
                if !all_points_eq(&rec.pts[..2]) {
                    let dst = matrix_map_point(m, rec.pts[1]);
                    degenerate_data.update(dst);
                    add_line_to_segment(dst, &mut segments);
                }
            }
            PathVerb::Quad => {
                if !all_points_eq(&rec.pts[..3]) {
                    let mut dst = [Point::ZERO; 3];
                    m.map_points(&mut dst, &rec.pts[..3]);
                    degenerate_data.update(dst[1]);
                    degenerate_data.update(dst[2]);
                    add_quad_segment(&dst, &mut segments);
                }
            }
            PathVerb::Conic => {
                if !all_points_eq(&rec.pts[..3]) {
                    let mut dst = [Point::ZERO; 3];
                    m.map_points(&mut dst, &rec.pts[..3]);
                    let (quad_pts, quad_cnt) = conic_to_quads(dst, rec.conic_weight, 0.25_f32);
                    for i in 0..quad_cnt {
                        let q = [quad_pts[2 * i], quad_pts[2 * i + 1], quad_pts[2 * i + 2]];
                        degenerate_data.update(q[1]);
                        degenerate_data.update(q[2]);
                        add_quad_segment(&q, &mut segments);
                    }
                }
            }
            PathVerb::Cubic => {
                if !all_points_eq(&rec.pts[..4]) {
                    let mut dst = [Point::ZERO; 4];
                    m.map_points(&mut dst, &rec.pts[..4]);
                    degenerate_data.update(dst[1]);
                    degenerate_data.update(dst[2]);
                    degenerate_data.update(dst[3]);
                    add_cubic_segments(&dst, dir, &mut segments);
                }
            }
            PathVerb::Close => {}
        }
    }

    if degenerate_data.is_degenerate() {
        return None;
    }

    let (fan_pt, alloc_v_cnt, alloc_i_cnt) = compute_vectors(&mut segments, dir)?;
    let mut geom = create_vertices(&segments, fan_pt, alloc_v_cnt, alloc_i_cnt);
    geom.allocated_vertex_count = alloc_v_cnt;
    geom.allocated_index_count = alloc_i_cnt;
    Some(geom)
}

/// Matches `create_vertices` in `AAConvexPathRenderer.cpp`.
pub fn create_vertices(
    segments: &[Segment],
    fan_pt: Point,
    alloc_v_cnt: i32,
    alloc_i_cnt: i32,
) -> ConvexPathGeometry {
    let mut vertices = Vec::with_capacity(alloc_v_cnt.max(0) as usize);
    let mut indices = Vec::with_capacity(alloc_i_cnt.max(0) as usize);
    let mut draws = Vec::with_capacity(4);
    draws.push(ConvexDraw::default());

    let count = segments.len();
    for a in 0..count {
        let sega = &segments[a];
        let b = (a + 1) % count;
        let segb = &segments[b];

        let seg_v_count = 4 + if !segb.is_quad { 5 } else { 6 };
        if draws.last().unwrap().vertex_count + seg_v_count > (1 << 16) {
            draws.push(ConvexDraw::default());
        }
        let draw = draws.last_mut().unwrap();
        let v = &mut draw.vertex_count;
        let idx_cnt = &mut draw.index_count;

        let p0 = sega.end_pt();
        let base_v = *v as u16;
        vertices.push(ConvexVertex {
            pos: p0,
            uv: Point::ZERO,
            d0: -1.0,
            d1: -1.0,
        });
        vertices.push(ConvexVertex {
            pos: Point::new(p0.x + sega.end_norm().x, p0.y + sega.end_norm().y),
            uv: Point::new(0.0, -1.0),
            d0: -1.0,
            d1: -1.0,
        });
        vertices.push(ConvexVertex {
            pos: Point::new(p0.x + segb.mid.x, p0.y + segb.mid.y),
            uv: Point::new(0.0, -1.0),
            d0: -1.0,
            d1: -1.0,
        });
        vertices.push(ConvexVertex {
            pos: Point::new(p0.x + segb.norms[0].x, p0.y + segb.norms[0].y),
            uv: Point::new(0.0, -1.0),
            d0: -1.0,
            d1: -1.0,
        });

        indices.extend_from_slice(&[
            base_v,
            base_v + 2,
            base_v + 1,
            base_v,
            base_v + 3,
            base_v + 2,
        ]);
        *v += 4;
        *idx_cnt += 6;

        let base_v = *v as u16;
        if !segb.is_quad {
            let v1_pos = sega.end_pt();
            let v2_pos = segb.pts[0];
            let (dist_sqd, _) = Point::distance_to_line_between_sqd(fan_pt, v1_pos, v2_pos);
            let dist = dist_sqd.sqrt();

            vertices.push(ConvexVertex {
                pos: fan_pt,
                uv: Point::new(0.0, dist),
                d0: -1.0,
                d1: -1.0,
            });
            vertices.push(ConvexVertex {
                pos: v1_pos,
                uv: Point::ZERO,
                d0: -1.0,
                d1: -1.0,
            });
            vertices.push(ConvexVertex {
                pos: v2_pos,
                uv: Point::ZERO,
                d0: -1.0,
                d1: -1.0,
            });
            vertices.push(ConvexVertex {
                pos: Point::new(v1_pos.x + segb.norms[0].x, v1_pos.y + segb.norms[0].y),
                uv: Point::new(0.0, -1.0),
                d0: -1.0,
                d1: -1.0,
            });
            vertices.push(ConvexVertex {
                pos: Point::new(v2_pos.x + segb.norms[0].x, v2_pos.y + segb.norms[0].y),
                uv: Point::new(0.0, -1.0),
                d0: -1.0,
                d1: -1.0,
            });

            indices.extend_from_slice(&[
                base_v + 3,
                base_v + 1,
                base_v + 2,
                base_v + 4,
                base_v + 3,
                base_v + 2,
            ]);
            *idx_cnt += 6;

            if count >= 3 {
                indices.extend_from_slice(&[base_v, base_v + 2, base_v + 1]);
                *idx_cnt += 3;
            }
            *v += 5;
        } else {
            let qpts = [sega.end_pt(), segb.pts[0], segb.pts[1]];
            let c0 = segb.norms[0].dot(qpts[0]);
            let c1 = segb.norms[1].dot(qpts[2]);

            let mut mid_vec = Point::new(
                segb.norms[0].x + segb.norms[1].x,
                segb.norms[0].y + segb.norms[1].y,
            );
            mid_vec.normalize();

            let positions = [
                fan_pt,
                qpts[0],
                qpts[2],
                Point::new(qpts[0].x + segb.norms[0].x, qpts[0].y + segb.norms[0].y),
                Point::new(qpts[2].x + segb.norms[1].x, qpts[2].y + segb.norms[1].y),
                Point::new(qpts[1].x + mid_vec.x, qpts[1].y + mid_vec.y),
            ];
            let uv_mat = quad_uv_matrix_set(&qpts);
            let mut uvs = [Point::ZERO; 6];
            for k in 0..6 {
                let x = positions[k].x;
                let y = positions[k].y;
                uvs[k] = Point::new(
                    uv_mat[0] * x + uv_mat[1] * y + uv_mat[2],
                    uv_mat[3] * x + uv_mat[4] * y + uv_mat[5],
                );
            }

            vertices.push(ConvexVertex {
                pos: positions[0],
                uv: uvs[0],
                d0: -segb.norms[0].dot(fan_pt) + c0,
                d1: -segb.norms[1].dot(fan_pt) + c1,
            });
            vertices.push(ConvexVertex {
                pos: positions[1],
                uv: uvs[1],
                d0: 0.0,
                d1: -segb.norms[1].dot(qpts[0]) + c1,
            });
            vertices.push(ConvexVertex {
                pos: positions[2],
                uv: uvs[2],
                d0: -segb.norms[0].dot(qpts[2]) + c0,
                d1: 0.0,
            });
            for k in 3..6 {
                vertices.push(ConvexVertex {
                    pos: positions[k],
                    uv: uvs[k],
                    d0: K_STABLE_LARGE_NEGATIVE_VALUE,
                    d1: K_STABLE_LARGE_NEGATIVE_VALUE,
                });
            }

            indices.extend_from_slice(&[
                base_v + 3,
                base_v + 1,
                base_v + 2,
                base_v + 4,
                base_v + 3,
                base_v + 2,
                base_v + 5,
                base_v + 3,
                base_v + 4,
            ]);
            *idx_cnt += 9;

            if count >= 3 {
                indices.extend_from_slice(&[base_v, base_v + 2, base_v + 1]);
                *idx_cnt += 3;
            }
            *v += 6;
        }
    }

    ConvexPathGeometry {
        vertices,
        indices,
        draws,
        allocated_vertex_count: alloc_v_cnt,
        allocated_index_count: alloc_i_cnt,
    }
}

/// Generates the exact fragment SkSL code for `QuadEdgeEffect::Impl::onEmitCode`.
pub fn quad_edge_fragment_sksl(fs_in: &str, output_coverage: &str) -> String {
    format!(
        "half edgeAlpha;\
         half2 duvdx = half2(dFdx({v}.xy));\
         half2 duvdy = half2(dFdy({v}.xy));\
         if ({v}.z > 0.0 && {v}.w > 0.0) {{\
         edgeAlpha = half(min(min({v}.z, {v}.w) + 0.5, 1.0));\
         }} else {{\
         half2 gF = half2(half(2.0*{v}.x*duvdx.x - duvdx.y),                 half(2.0*{v}.x*duvdy.x - duvdy.y));\
         edgeAlpha = half({v}.x*{v}.x - {v}.y);\
         edgeAlpha = saturate(0.5 - edgeAlpha / max(length(gF), 1e-6));}}\
         half4 {out} = half4(edgeAlpha);",
        v = fs_in,
        out = output_coverage
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_records(l: f32, t: f32, r: f32, b: f32) -> Vec<IterPathRecord> {
        vec![
            IterPathRecord {
                verb: PathVerb::Move as u8,
                pts: [Point::new(l, t), Point::ZERO, Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(l, t), Point::new(r, t), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(r, t), Point::new(r, b), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(r, b), Point::new(l, b), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(l, b), Point::new(l, t), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Close as u8,
                pts: [Point::new(l, t), Point::new(l, t), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
        ]
    }

    #[test]
    fn test_can_draw_path() {
        assert_eq!(
            can_draw_path(true, AaType::Coverage, true, false, true, true),
            CanDrawPath::Yes
        );
        assert_eq!(
            can_draw_path(false, AaType::Coverage, true, false, true, true),
            CanDrawPath::No
        );
        assert_eq!(
            can_draw_path(true, AaType::Msaa, true, false, true, true),
            CanDrawPath::No
        );
        assert_eq!(
            can_draw_path(true, AaType::Coverage, true, true, true, true),
            CanDrawPath::No
        );
    }

    #[test]
    fn test_build_rect_geometry() {
        let recs = rect_records(0.0, 0.0, 100.0, 50.0);
        let geom = build_convex_path_geometry(&recs, &Matrix::identity(), PathFirstDirection::CW)
            .expect("valid rect");
        // 4 line segments => 4 * (4 + 5) = 36 verts, 4 * (6 + 9) = 60 indices
        assert_eq!(geom.allocated_vertex_count, 36);
        assert_eq!(geom.allocated_index_count, 60);
        assert_eq!(geom.vertices.len(), 36);
        assert_eq!(geom.indices.len(), 60);
        assert_eq!(geom.draws.len(), 1);
        assert_eq!(geom.draws[0].vertex_count, 36);
        assert_eq!(geom.draws[0].index_count, 60);
    }

    #[test]
    fn test_degenerate_line_rejected() {
        let recs = vec![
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
                pts: [Point::new(10.0, 0.0), Point::new(0.0, 0.0), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
        ];
        assert!(
            build_convex_path_geometry(&recs, &Matrix::identity(), PathFirstDirection::CW).is_none()
        );
    }

    #[test]
    fn test_quad_edge_sksl() {
        let sksl = quad_edge_fragment_sksl("vQuadEdge_Stage0", "outputCoverage");
        assert!(sksl.contains("dFdx(vQuadEdge_Stage0.xy)"));
        assert!(sksl.contains("half4 outputCoverage = half4(edgeAlpha);"));
    }
}
