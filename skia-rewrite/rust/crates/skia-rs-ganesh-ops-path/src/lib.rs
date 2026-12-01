#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.10 (`skia-rs-ganesh-ops-path`), covering all 22 active
//! Ganesh Path Renderer and Path Op C++ source files in `skia_ganesh_private`:
//!
//! - `src/gpu/ganesh/PathRenderer.cpp`, `PathRendererChain.cpp`, `GrDrawOpTest.cpp` -> [`path_renderer`]
//! - `src/gpu/ganesh/ops/AAConvexPathRenderer.cpp` -> [`aa_convex`]
//! - `src/gpu/ganesh/ops/AALinearizingConvexPathRenderer.cpp` -> [`aa_linearizing`]
//! - `src/gpu/ganesh/ops/AAHairLinePathRenderer.cpp` -> [`aa_hairline`]
//! - `src/gpu/ganesh/ops/DashLinePathRenderer.cpp` -> [`dash_line`]
//! - `src/gpu/ganesh/ops/DefaultPathRenderer.cpp` -> [`default_path`]
//! - `src/gpu/ganesh/ops/SoftwarePathRenderer.cpp` -> [`software_path`]
//! - `src/gpu/ganesh/ops/TriangulatingPathRenderer.cpp` -> [`triangulating`]
//! - `src/gpu/ganesh/ops/AtlasInstancedHelper.cpp`, `AtlasPathRenderer.cpp`,
//!   `AtlasRenderTask.cpp`, `DrawAtlasPathOp.cpp` -> [`atlas_path`]
//! - `src/gpu/ganesh/ops/PathInnerTriangulateOp.cpp`, `PathStencilCoverOp.cpp`,
//!   `PathTessellateOp.cpp`, `StrokeTessellateOp.cpp`,
//!   `TessellationPathRenderer.cpp` -> [`tessellation_ops`]
//! - `src/gpu/ganesh/ops/SmallPathShapeData.cpp`, `SmallPathAtlasMgr.cpp`,
//!   `SmallPathRenderer.cpp` -> [`small_path`]

pub mod aa_convex;
pub mod aa_hairline;
pub mod aa_linearizing;
pub mod atlas_path;
pub mod dash_line;
pub mod default_path;
pub mod path_renderer;
pub mod small_path;
pub mod software_path;
pub mod tessellation_ops;
pub mod triangulating;
pub mod types;

/// Matches C++ `SkNextLog2(uint32_t value)`: returns log2 rounded up to the next power of 2.
/// Undefined for `value == 0`; returns 0 defensively if `value <= 1`.
#[inline]
pub const fn next_log2(value: u32) -> i32 {
    if value <= 1 {
        return 0;
    }
    (32 - (value - 1).leading_zeros()) as i32
}

/// Matches C++ `SkNextPow2(int value)` for `value > 0`.
#[inline]
pub const fn next_pow2(value: i32) -> i32 {
    if value <= 1 {
        return 1;
    }
    1 << next_log2(value as u32)
}

/// Matches C++ `SkPrevPow2(int value)` for `value > 0`.
#[inline]
pub const fn prev_pow2(value: i32) -> i32 {
    if value <= 0 {
        return 0;
    }
    1 << (31 - (value as u32).leading_zeros())
}

/// Matches C++ `SkScalarToFixed(x) = sk_float_saturate2int(x * 65536.0f)`.
#[inline]
pub fn scalar_to_fixed(x: f32) -> i32 {
    skia_rs_geometry::float_saturate2int(x * 65536.0_f32)
}

/// Matches C++ `SkScalarFraction(x) = x - trunc(x)`.
#[inline]
pub fn scalar_fraction(x: f32) -> f32 {
    x - x.trunc()
}

/// Matches C++ `SkPointPriv::MakeOrthog(vec, side)`.
/// `right_side == false` (`kLeft_Side`) -> `(vec.y, -vec.x)`.
/// `right_side == true` (`kRight_Side`) -> `(-vec.y, vec.x)`.
#[inline]
pub fn make_orthog(v: skia_rs_geometry::Point, right_side: bool) -> skia_rs_geometry::Point {
    if right_side {
        skia_rs_geometry::Point::new(-v.y, v.x)
    } else {
        skia_rs_geometry::Point::new(v.y, -v.x)
    }
}

/// Maps a single point through `Matrix` (matching `SkMatrix::mapPoint`).
#[inline]
pub fn matrix_map_point(
    m: &skia_rs_geometry::Matrix,
    p: skia_rs_geometry::Point,
) -> skia_rs_geometry::Point {
    let mut dst = [skia_rs_geometry::Point::ZERO];
    m.map_points(&mut dst, &[p]);
    dst[0]
}

/// Maps a `Rect` through `Matrix` (matching `SkMatrix::mapRect`, including perspective clipping).
pub fn matrix_map_rect(m: &skia_rs_geometry::Matrix, src: skia_rs_geometry::Rect) -> skia_rs_geometry::Rect {
    if let Some((r, _)) = m.map_rect_non_perspective(src) {
        return r;
    }
    let mut builder = skia_rs_path::builder::PathBuilder::new(skia_rs_path::FillType::Winding);
    builder.add_rect(src, skia_rs_path::Direction::Cw, 0);
    builder.transform(m);
    builder.compute_bounds()
}

/// Matches C++ `SkMatrixPriv::CheapEqual(a, b)`: exact bitwise equality of the 9 floats.
#[inline]
pub fn matrix_cheap_equal(a: &skia_rs_geometry::Matrix, b: &skia_rs_geometry::Matrix) -> bool {
    let ma = a.mat;
    let mb = b.mat;
    for i in 0..9 {
        if ma[i].to_bits() != mb[i].to_bits() {
            return false;
        }
    }
    true
}

/// Matches C++ `SkMatrix::operator==`: float equality of the 9 floats.
#[inline]
pub fn matrix_equal(a: &skia_rs_geometry::Matrix, b: &skia_rs_geometry::Matrix) -> bool {
    a.mat == b.mat
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::aa_convex::{build_convex_path_geometry, can_combine as convex_can_combine};
    use crate::aa_hairline::{
        add_conic_verts, add_quad_verts, chop_conic, gather_lines_and_quads, intersect_lines,
        BezierVertex, GatheredHairlineGeometry, QUAD_NUM_VERTICES,
    };
    use crate::atlas_path::{
        build_atlas_path_key, compute_atlas_clip_params, compute_path_to_atlas_matrix,
        plan_atlas_close, MODULATE_ATLAS_FLAG_CHECK_BOUNDS, MODULATE_ATLAS_FLAG_INVERT_COVERAGE,
    };
    use crate::default_path::{
        compute_cover_pass_geometry, DefaultPathGeoBuilder, DefaultPrimType,
    };
    use crate::small_path::{
        can_combine as small_can_combine, compute_bm_translated_bounds, compute_df_effect_flags,
        compute_df_quad_positions, DF_FLAG_GAMMA_CORRECT, DF_FLAG_PERSPECTIVE, DF_FLAG_SCALE_ONLY,
        DF_FLAG_SIMILARITY, DF_FLAG_WIDE_COLOR,
    };
    use crate::tessellation_ops::{
        check_chop_path_if_necessary, compute_stroke_op_bounds, evaluate_path_tessellate_combine,
        pack_bbox_instance, stencil_cover_max_fan_triangles, stencil_cover_uses_dedicated_fan,
        ChopPathAction,
    };
    use crate::types::{
        AaType, FillRule, IterPathRecord, PaintCap, PaintJoin, PathVerb, SEGMENT_MASK_CUBIC,
        SEGMENT_MASK_LINE,
    };
    use skia_rs_ganesh_geom::path_utils::PathFirstDirection;
    use skia_rs_ganesh_geom::tessellate::{PATCH_ATTRIB_COLOR, PATCH_ATTRIB_NONE};
    use skia_rs_geometry::{IPoint, IRect, Matrix, Point, Rect};

    #[test]
    fn test_pow2_log2_helpers() {
        assert_eq!(next_log2(1), 0);
        assert_eq!(next_log2(2), 1);
        assert_eq!(next_log2(3), 2);
        assert_eq!(next_log2(4), 2);
        assert_eq!(next_log2(5), 3);
        assert_eq!(next_pow2(1), 1);
        assert_eq!(next_pow2(5), 8);
        assert_eq!(next_pow2(256), 256);
        assert_eq!(prev_pow2(2048), 2048);
        assert_eq!(prev_pow2(3000), 2048);
        assert_eq!(prev_pow2(1), 1);
    }

    #[test]
    fn test_convex_quad_and_conic_and_cubic() {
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
                    Point::new(50.0, -20.0),
                    Point::new(100.0, 0.0),
                    Point::ZERO,
                ],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Conic as u8,
                conic_weight: 0.70710678,
                pts: [
                    Point::new(100.0, 0.0),
                    Point::new(120.0, 50.0),
                    Point::new(100.0, 100.0),
                    Point::ZERO,
                ],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Cubic as u8,
                pts: [
                    Point::new(100.0, 100.0),
                    Point::new(66.0, 120.0),
                    Point::new(33.0, 120.0),
                    Point::new(0.0, 100.0),
                ],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(0.0, 100.0), Point::new(0.0, 0.0), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
        ];
        let geom =
            build_convex_path_geometry(&recs, &Matrix::identity(), PathFirstDirection::CW)
                .expect("curved convex path");
        assert!(geom.vertices.len() > 30);
        assert!(geom.indices.len() > 50);
        assert_eq!(geom.draws.len(), 1);
        assert!(convex_can_combine(true, true, &Matrix::identity(), &Matrix::identity()));
        assert!(!convex_can_combine(
            true,
            true,
            &Matrix::identity(),
            &Matrix::translate(1.0, 0.0)
        ));
    }

    #[test]
    fn test_hairline_conic_cubic_and_zero_length_cap() {
        let recs = [
            IterPathRecord {
                verb: PathVerb::Move as u8,
                pts: [Point::new(10.0, 10.0), Point::ZERO, Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Line as u8,
                pts: [Point::new(10.0, 10.0), Point::new(10.0, 10.0), Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Move as u8,
                pts: [Point::new(0.0, 0.0), Point::ZERO, Point::ZERO, Point::ZERO],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Conic as u8,
                conic_weight: 0.70710678,
                pts: [
                    Point::new(0.0, 0.0),
                    Point::new(40.0, 0.0),
                    Point::new(40.0, 40.0),
                    Point::ZERO,
                ],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Cubic as u8,
                pts: [
                    Point::new(40.0, 40.0),
                    Point::new(60.0, 10.0),
                    Point::new(80.0, 70.0),
                    Point::new(100.0, 40.0),
                ],
                ..Default::default()
            },
        ];
        let mut out = GatheredHairlineGeometry::default();
        gather_lines_and_quads(
            &recs,
            Rect::from_ltrb(0.0, 0.0, 100.0, 70.0),
            &Matrix::identity(),
            IRect::from_ltrb(-10, -10, 200, 200),
            0.5,
            false,
            &mut out,
        );
        // Zero-length contour emitted a capped line segment (2 points) plus the original zero line
        assert!(out.lines.len() >= 4);
        assert!(!out.conics.is_empty());
        assert!(!out.quads.is_empty());

        let (cnt, chopped) = chop_conic(
            [Point::new(0.0, 0.0), Point::new(50.0, 0.0), Point::new(50.0, 50.0)],
            0.70710678,
        );
        assert!((1..=4).contains(&cnt));
        let mut bverts = [BezierVertex::default(); QUAD_NUM_VERTICES];
        add_conic_verts(&chopped[0].pts, chopped[0].w, None, None, &mut bverts);
        assert!(bverts[0].pos.is_finite());

        let mut qverts = [BezierVertex::default(); QUAD_NUM_VERTICES * 2];
        add_quad_verts(
            &[Point::new(0.0, 0.0), Point::new(20.0, 30.0), Point::new(40.0, 0.0)],
            1,
            None,
            None,
            &mut qverts,
        );
        assert!(qverts[0].pos.is_finite());

        let inter = intersect_lines(
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(0.0, 1.0),
        );
        assert_eq!(inter, Point::new(0.0, 0.0));
    }

    #[test]
    fn test_default_path_curves_and_cover_geom() {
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
                    Point::new(25.0, 50.0),
                    Point::new(50.0, 0.0),
                    Point::ZERO,
                ],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Conic as u8,
                conic_weight: 0.70710678,
                pts: [
                    Point::new(50.0, 0.0),
                    Point::new(75.0, 0.0),
                    Point::new(75.0, 25.0),
                    Point::ZERO,
                ],
                ..Default::default()
            },
            IterPathRecord {
                verb: PathVerb::Cubic as u8,
                pts: [
                    Point::new(75.0, 25.0),
                    Point::new(75.0, 50.0),
                    Point::new(25.0, 50.0),
                    Point::new(0.0, 0.0),
                ],
                ..Default::default()
            },
        ];
        let mut builder = DefaultPathGeoBuilder::new(DefaultPrimType::Triangles);
        builder.add_path(&recs, 0.25);
        let chunks = builder.finish();
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].vertices.len() > 10);
        assert_eq!(chunks[0].indices.len() % 3, 0);

        let mut vm = Matrix::identity();
        vm.set_scale(2.0, 2.0);
        let cov = compute_cover_pass_geometry(
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0),
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            &vm,
            true,
        )
        .expect("invertible");
        assert_eq!(cov.bounds, Rect::from_ltrb(0.0, 0.0, 50.0, 50.0));
    }

    #[test]
    fn test_atlas_key_matrix_and_close_plan() {
        let m = Matrix::translate(3.0, 4.0);
        let key = build_atlas_path_key(&m, 42, FillRule::EvenOdd);
        assert_eq!(key.path_gen_id, 42);
        assert_eq!(key.fill_rule, 1);
        assert_eq!(key.affine_matrix[2], 3.0);
        assert_eq!(key.affine_matrix[5], 4.0);

        let transposed_m =
            compute_path_to_atlas_matrix(&m, IPoint { x: 10, y: 20 }, 100, 200, true);
        // tx = ty(4) - top(20) + loc_x(100) = 84; ty = tx(3) - left(10) + loc_y(200) = 193
        assert_eq!(transposed_m.mat[2], 84.0);
        assert_eq!(transposed_m.mat[5], 193.0);

        let clip = compute_atlas_clip_params(
            10,
            20,
            IRect::from_ltrb(5, 5, 25, 25),
            IRect::from_ltrb(0, 0, 50, 50),
            false,
            true,
        );
        assert_eq!(
            clip.flags,
            MODULATE_ATLAS_FLAG_INVERT_COVERAGE | MODULATE_ATLAS_FLAG_CHECK_BOUNDS
        );

        let plan = plan_atlas_close(Rect::from_ltrb(0.0, 0.0, 512.0, 512.0), false, false, false);
        assert!(!plan.clear_as_draw);
        assert!(plan.reset_stencil_on_cover);
        assert_eq!(plan.cover_rect, Rect::from_ltrb(-1.0, -1.0, 513.0, 513.0));
    }

    #[test]
    fn test_tessellation_chop_bbox_and_combine() {
        let small = check_chop_path_if_necessary(
            &Matrix::identity(),
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            true,
            SEGMENT_MASK_CUBIC,
            IRect::from_ltrb(0, 0, 500, 500),
            false,
            PaintJoin::Miter,
            4.0,
            PaintCap::Butt,
            0.0,
        );
        assert_eq!(small.action, ChopPathAction::AllowedNoChop);

        let huge_lines = check_chop_path_if_necessary(
            &Matrix::identity(),
            Rect::from_ltrb(0.0, 0.0, 1e8, 1e8),
            true,
            SEGMENT_MASK_LINE,
            IRect::from_ltrb(0, 0, 500, 500),
            false,
            PaintJoin::Miter,
            4.0,
            PaintCap::Butt,
            0.0,
        );
        assert_eq!(huge_lines.action, ChopPathAction::AllowedNoChop);

        let huge_curve = check_chop_path_if_necessary(
            &Matrix::identity(),
            Rect::from_ltrb(0.0, 0.0, 1e8, 1e8),
            true,
            SEGMENT_MASK_CUBIC,
            IRect::from_ltrb(0, 0, 500, 500),
            false,
            PaintJoin::Miter,
            4.0,
            PaintCap::Butt,
            0.0,
        );
        assert_eq!(huge_curve.action, ChopPathAction::AllowedPreChop);

        assert!(stencil_cover_uses_dedicated_fan(
            60,
            Rect::from_ltrb(0.0, 0.0, 300.0, 300.0)
        ));
        assert_eq!(stencil_cover_max_fan_triangles(10), Some(8));
        assert_eq!(stencil_cover_max_fan_triangles(i32::MAX), None);

        let packed = pack_bbox_instance(
            &Matrix::translate(5.0, 6.0),
            Rect::from_ltrb(1.0, 2.0, 3.0, 4.0),
            true,
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
        );
        assert_eq!(packed[4], 5.0);
        assert_eq!(packed[5], 6.0);
        assert_eq!(packed[6], -5.0);
        assert_eq!(packed[7], -6.0);
        assert_eq!(packed[8], 95.0);
        assert_eq!(packed[9], 94.0);

        let c = evaluate_path_tessellate_combine(
            AaType::Msaa,
            AaType::Msaa,
            true,
            true,
            &Matrix::identity(),
            &Matrix::identity(),
            10,
            20,
            PATCH_ATTRIB_NONE,
            PATCH_ATTRIB_NONE,
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
        );
        assert!(c.can_merge);
        assert_eq!(c.merged_verb_cnt, 30);
        assert_eq!(c.merged_patch_attribs, PATCH_ATTRIB_COLOR);

        let sb = compute_stroke_op_bounds(
            Rect::from_ltrb(10.0, 10.0, 20.0, 20.0),
            &Matrix::identity(),
            false,
            PaintJoin::Miter,
            4.0,
            PaintCap::Butt,
            5.0,
        );
        assert_eq!(sb, Rect::from_ltrb(5.0, 5.0, 25.0, 25.0));
    }

    #[test]
    fn test_small_path_flags_quads_and_combine() {
        let ctm = Matrix::translate(10.75, 20.25);
        let flags = compute_df_effect_flags(&ctm, true, true);
        assert_eq!(
            flags,
            DF_FLAG_SCALE_ONLY
                | DF_FLAG_SIMILARITY
                | DF_FLAG_GAMMA_CORRECT
                | DF_FLAG_WIDE_COLOR
                | DF_FLAG_PERSPECTIVE
        );
        let b = Rect::from_ltrb(0.0, 0.0, 10.0, 10.0);
        let tb = compute_bm_translated_bounds(b, &ctm);
        assert_eq!(tb, Rect::from_ltrb(10.0, 20.0, 20.0, 30.0));
        let q = compute_df_quad_positions(b, &ctm);
        assert_eq!(q[0].x, 10.75);
        assert_eq!(q[0].y, 20.25);
        assert_eq!(q[0].z, 1.0);

        assert!(small_can_combine(true, true, true, false, &ctm, &Matrix::identity()));
        assert!(!small_can_combine(true, true, false, false, &ctm, &ctm));
    }
}
