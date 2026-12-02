#![forbid(unsafe_code)]

//! Pure safe Rust port of Skia Graphite's Renderer, RendererProvider, and all 16 core RenderSteps:
//! - `Renderer.cpp`, `RendererProvider.cpp`
//! - `AnalyticBlurRenderStep.cpp`
//! - `AnalyticRRectBlurRenderStep.cpp`
//! - `AnalyticRRectRenderStep.cpp`
//! - `BitmapTextRenderStep.cpp`
//! - `CircularArcRenderStep.cpp`
//! - `CoverBoundsRenderStep.cpp`
//! - `CoverageMaskRenderStep.cpp`
//! - `MeshRenderStep.cpp`
//! - `MiddleOutFanRenderStep.cpp`
//! - `PerEdgeAAQuadRenderStep.cpp`
//! - `SDFTextLCDRenderStep.cpp`
//! - `SDFTextRenderStep.cpp`
//! - `TessellateCurvesRenderStep.cpp`
//! - `TessellateStrokesRenderStep.cpp`
//! - `TessellateWedgesRenderStep.cpp`
//! - `VerticesRenderStep.cpp`

pub mod mesh_vertices;
pub mod renderer;
pub mod shapes;
pub mod sksl;
pub mod tess;
pub mod text;
pub mod types;

pub use types::*;

#[cfg(test)]
mod comprehensive_tests {
    use super::*;
    use crate::mesh_vertices::{
        emit_mesh_render_step, emit_vertices_render_step, mesh_append_data_stride, MeshAttrSlice,
    };
    use crate::renderer::{
        aggregate_renderer_flags, build_renderer_provider_specs, choose_path_renderer_strategy,
        compute_render_step_layout_metrics, compute_render_step_scissor,
        is_path_renderer_strategy_supported, select_renderer_layout, strategy_uses_vello,
        CapsStrategyInfo, ScissorQuery,
    };
    use crate::shapes::{
        aa_flags, analytic_rrect_blur_instance, analytic_rrect_blur_uniforms,
        analytic_rrect_instance, circular_arc_instance, coverage_mask_device_translation,
        coverage_mask_instance, coverage_mask_uniforms, AnalyticRRectGeomKind, AnalyticRRectInput,
        CircularArcInput, COMPLEX_AA_INSETS, FILLED_STROKE_INTERIOR, SOLID_INTERIOR,
        STROKE_INTERIOR,
    };
    use crate::tess::{
        tessellate_curves, tessellate_middle_out_fan, tessellate_strokes, tessellate_wedges,
    };

    const ID_M44: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];

    #[test]
    fn all_render_step_ids_have_matching_nul_names() {
        for raw in 0..(NUM_RENDER_STEPS as u32) {
            let id = RenderStepId::from_u32(raw).expect("valid enum discriminant");
            let name = id.name();
            let nul = id.name_nul();
            assert_eq!(*nul.last().unwrap(), 0);
            assert_eq!(&nul[..nul.len() - 1], name.as_bytes());
            assert_eq!(RenderStepId::is_valid_id(raw), raw != 0);
        }
        assert!(RenderStepId::from_u32(NUM_RENDER_STEPS as u32).is_none());
        assert!(!RenderStepId::is_valid_id(NUM_RENDER_STEPS as u32));
    }

    #[test]
    fn uniform_offset_calculator_all_layouts() {
        // Metal pads vec3 to 4*N and uses f16 (N=2) for Half types
        let mut metal = UniformOffsetCalculator::for_top_level(Layout::Metal, 0);
        assert_eq!(metal.advance_offset(SkSLType::Half2, 0), 0);
        assert_eq!(metal.size(), 4);
        assert_eq!(metal.advance_offset(SkSLType::Float3, 0), 16);
        assert_eq!(metal.size(), 32); // padded to 4*4 on Metal
        assert_eq!(metal.required_alignment(), 16);

        // Std430 does NOT pad non-array Float3 size to 16
        let mut std430 = UniformOffsetCalculator::for_top_level(Layout::Std430, 0);
        assert_eq!(std430.advance_offset(SkSLType::Float3, 0), 0);
        assert_eq!(std430.size(), 12);
        assert_eq!(std430.advance_offset(SkSLType::Float, 0), 12);
        assert_eq!(std430.size(), 16);

        // Std140 arrays force 16-byte alignment & stride
        let mut std140 = UniformOffsetCalculator::for_struct(Layout::Std140);
        assert_eq!(std140.required_alignment(), 16);
        assert_eq!(std140.advance_offset(SkSLType::Float, 3), 0);
        assert_eq!(std140.size(), 48);

        // Storage uniforms layout calculation
        let metrics = compute_render_step_layout_metrics(
            Layout::Std430,
            step_flags::VS_USES_STORAGE | step_flags::PERFORMS_SHADING | step_flags::NO_SELF_INTERSECTIONS,
            &[(SkSLType::Float4, 0)],
            &[VertexAttribType::Float3],
            &[VertexAttribType::UByte, VertexAttribType::UShort4Norm],
            &[(SkSLType::Float3, 0), (SkSLType::Float, 0)],
        );
        assert_eq!(metrics.storage_buffer_stages, pipeline_stage_flags::VERTEX_SHADER);
        assert_eq!(metrics.static_data_stride, 12);
        assert_eq!(metrics.append_data_stride, 4 + 8);
        assert_eq!(metrics.storage_uniform_alignment, 16);
        assert_eq!(metrics.storage_uniform_stride, 16);
    }

    #[test]
    fn renderer_provider_all_strategies_and_sparse_strips() {
        let vello_caps = CapsStrategyInfo {
            min_path_size_for_msaa: 0,
            avoid_msaa: true,
            compute_support: true,
            vello_enabled: true,
            sparse_strips_enabled: true,
        };
        assert_eq!(
            choose_path_renderer_strategy(&vello_caps, None),
            PathRendererStrategy::ComputeMSAA8
        );
        assert!(strategy_uses_vello(PathRendererStrategy::ComputeMSAA8));
        assert!(!strategy_uses_vello(PathRendererStrategy::RasterAtlas));
        assert!(is_path_renderer_strategy_supported(
            PathRendererStrategy::CpuSparseStripsMSAA8,
            &vello_caps
        ));
        assert_eq!(
            select_renderer_layout(true, Layout::Std430, Layout::Std140),
            Layout::Std430
        );
        assert_eq!(
            select_renderer_layout(false, Layout::Std430, Layout::Std140),
            Layout::Std140
        );

        let no_msaa_caps = CapsStrategyInfo {
            min_path_size_for_msaa: 256,
            avoid_msaa: true,
            compute_support: false,
            vello_enabled: false,
            sparse_strips_enabled: false,
        };
        assert!(!is_path_renderer_strategy_supported(
            PathRendererStrategy::Tessellation,
            &no_msaa_caps
        ));
        assert!(!is_path_renderer_strategy_supported(
            PathRendererStrategy::TessellationAndSmallAtlas,
            &no_msaa_caps
        ));
        assert_eq!(
            choose_path_renderer_strategy(&no_msaa_caps, None),
            PathRendererStrategy::RasterAtlas
        );

        let specs_sparse = build_renderer_provider_specs(true);
        assert_eq!(specs_sparse.len(), 38);

        let (flags, ds) = aggregate_renderer_flags(
            &[
                step_flags::REQUIRES_MSAA | step_flags::ALLOWS_SELF_INTERSECTION,
                step_flags::PERFORMS_SHADING | step_flags::NO_SELF_INTERSECTIONS,
            ],
            &[true, true],
        );
        assert_eq!(ds, depth_stencil_flags::STENCIL);
        assert_eq!(renderer::renderer_coverage(flags), Coverage::None);
    }

    #[test]
    fn analytic_rrect_all_shape_modes() {
        let base = AnalyticRRectInput {
            kind: AnalyticRRectGeomKind::ShapeRect,
            is_stroke: true,
            stroke_half_width: 5.0,
            stroke_join_limit: 4.0,
            stroke_cap: PaintCap::Square,
            bounds: FloatRect::new(0.0, 0.0, 100.0, 100.0),
            local_aa_radius: 0.5,
            x_radii: [0.0; 4],
            y_radii: [0.0; 4],
            rrect_is_rect: false,
            line: [0.0, 0.0, 50.0, 0.0],
            quad_is_rect: false,
            quad_edge_flags: aa_flags::NONE,
            quad_xs: [0.0, 10.0, 10.0, 0.0],
            quad_ys: [0.0, 0.0, 10.0, 10.0],
            m: ID_M44,
            depth: 0.5,
            ssbo_index: 1,
        };

        // 1. Stroked rect with miter >= sqrt(2) -> joinStyle = 1.0, STROKE_INTERIOR
        let sr = analytic_rrect_instance(&base);
        assert_eq!(sr.x_radii_or_flags, [-2.0, 0.0, 5.0, 1.0]);
        assert_eq!(sr.center[2], STROKE_INTERIOR);

        // 2. Stroked rect with miter < sqrt(2) -> bevel joinStyle = 0.0
        let mut bevel = base;
        bevel.stroke_join_limit = 1.2;
        assert_eq!(analytic_rrect_instance(&bevel).x_radii_or_flags[3], 0.0);

        // 3. Stroked line with round cap -> lineFlag = 1.0, joinStyle = -1.0
        let mut line = base;
        line.kind = AnalyticRRectGeomKind::ShapeLine;
        line.stroke_cap = PaintCap::Round;
        let sl = analytic_rrect_instance(&line);
        assert_eq!(sl.x_radii_or_flags, [-2.0, 1.0, 5.0, -1.0]);
        assert_eq!(sl.ltrb_or_quad_ys, [0.0, 0.0, 50.0, 0.0]);
        assert_eq!(sl.center[2], SOLID_INTERIOR);

        // 4. Hairline rrect -> xRadiiOrFlags = -2 - xRadii
        let mut hrr = base;
        hrr.kind = AnalyticRRectGeomKind::ShapeRRect;
        hrr.stroke_half_width = 0.0;
        hrr.x_radii = [4.0, 5.0, 6.0, 7.0];
        hrr.y_radii = [8.0, 9.0, 10.0, 11.0];
        let hr = analytic_rrect_instance(&hrr);
        assert_eq!(hr.x_radii_or_flags, [-6.0, -7.0, -8.0, -9.0]);
        assert_eq!(hr.radii_or_quad_xs, [8.0, 9.0, 10.0, 11.0]);

        // 5. Thin stroked rect where opposite insets intersect -> COMPLEX_AA_INSETS & FILLED_STROKE_INTERIOR
        let mut thin = base;
        thin.bounds = FloatRect::new(0.0, 0.0, 10.5, 100.0); // innerGap = 0.5 > 0, but 10.5 <= 2*(5+0.5)=11
        let ti = analytic_rrect_instance(&thin);
        assert_eq!(ti.center[2], FILLED_STROKE_INTERIOR);
        assert_eq!(ti.center[3], COMPLEX_AA_INSETS);

        // 6. Non-AA EdgeAAQuad -> aa_radius = 0, not complex
        let mut nonaa = base;
        nonaa.kind = AnalyticRRectGeomKind::EdgeAAQuad;
        nonaa.is_stroke = false;
        nonaa.quad_edge_flags = aa_flags::NONE;
        let na = analytic_rrect_instance(&nonaa);
        assert_eq!(na.x_radii_or_flags, [0.0; 4]);
        assert_eq!(na.center[3], 0.0);
    }

    #[test]
    fn analytic_rrect_blur_circle_and_small_rect() {
        let circ = analytic_rrect_blur_instance(
            FloatRect::new(0.0, 0.0, 40.0, 40.0),
            [[20.0, 20.0]; 4],
            4.0,
            4.0,
            true,
            &ID_M44,
            0.25,
            2,
        );
        assert_eq!(circ.can_saturate_edge, 0);
        assert_eq!(circ.corner_safe_bounds, [20.0, 20.0, 20.0, 20.0]);

        // Small rect where blurRadius * 2 > width -> doFastPath = 0.0, safe bounds snap to center
        let small = analytic_rrect_blur_instance(
            FloatRect::new(0.0, 0.0, 8.0, 8.0),
            [[2.0, 2.0]; 4],
            6.0,
            6.0,
            false,
            &ID_M44,
            0.25,
            3,
        );
        assert_eq!(small.corner_safe_bounds, [4.0, 4.0, 4.0, 4.0]);

        let u_small = analytic_rrect_blur_uniforms(
            FloatRect::new(0.0, 0.0, 8.0, 8.0),
            [[2.0, 2.0]; 4],
            [3.0, 3.0],
            true,
            [0.25, 0.75],
        );
        assert_eq!(u_small.do_fast_path, 0.0);
        assert_eq!(u_small.circle_params, [0.25, 0.75]);
    }

    #[test]
    fn circular_arc_edge_cases() {
        // 1. Obtuse stroked arc with round caps -> flags = -2.0
        let obtuse = circular_arc_instance(&CircularArcInput {
            oval: FloatRect::new(0.0, 0.0, 100.0, 100.0),
            start_angle_deg: 0.0,
            sweep_angle_deg: 270.0,
            is_wedge: false,
            is_stroke: true,
            stroke_half_width: 5.0,
            stroke_cap: PaintCap::Round,
            m: ID_M44,
            max_scale_factor: 1.0,
            depth: 0.5,
            ssbo_index: 1,
        });
        assert_eq!(obtuse.radii_and_flags[2], -2.0);
        assert!(obtuse.in_round_cap_radius > 0.0);

        // 2. Acute filled wedge (< 90 deg) -> non-trivial geoClipPlane
        let acute = circular_arc_instance(&CircularArcInput {
            oval: FloatRect::new(0.0, 0.0, 100.0, 100.0),
            start_angle_deg: 10.0,
            sweep_angle_deg: 30.0,
            is_wedge: true,
            is_stroke: false,
            stroke_half_width: 0.0,
            stroke_cap: PaintCap::Butt,
            m: ID_M44,
            max_scale_factor: 1.0,
            depth: 0.5,
            ssbo_index: 2,
        });
        assert_ne!(acute.geo_clip_plane, [0.0, 0.0, 1.0]);

        // 3. Half circle (180 deg) -> falls back to secant (clipPlane1 == [0,0,1])
        let half = circular_arc_instance(&CircularArcInput {
            oval: FloatRect::new(0.0, 0.0, 100.0, 100.0),
            start_angle_deg: 0.0,
            sweep_angle_deg: 180.0,
            is_wedge: true,
            is_stroke: false,
            stroke_half_width: 0.0,
            stroke_cap: PaintCap::Butt,
            m: ID_M44,
            max_scale_factor: 1.0,
            depth: 0.5,
            ssbo_index: 3,
        });
        assert_eq!(half.frag_clip_plane1, [0.0, 0.0, 1.0]);

        // 4. Stroke wider than radius -> inner radius reset to filled (-0.5 / outerRadius)
        let fat = circular_arc_instance(&CircularArcInput {
            oval: FloatRect::new(0.0, 0.0, 20.0, 20.0),
            start_angle_deg: 0.0,
            sweep_angle_deg: 90.0,
            is_wedge: false,
            is_stroke: true,
            stroke_half_width: 15.0,
            stroke_cap: PaintCap::Butt,
            m: ID_M44,
            max_scale_factor: 1.0,
            depth: 0.5,
            ssbo_index: 4,
        });
        assert_eq!(fat.center_scales[3], 0.0);
        assert!((fat.radii_and_flags[1] - (-0.5 / fat.radii_and_flags[0])).abs() < 1e-6);
    }

    #[test]
    fn coverage_mask_inverted_and_singular_matrix() {
        let mut singular = ID_M44;
        singular[0] = 0.0;
        singular[5] = 0.0;
        assert_eq!(coverage_mask_device_translation(&singular), [0.0, 0.0]);

        // Inverted empty mask -> maskBounds becomes (0.5, 0.5, 0.0, 0.0) / proxyDims
        let inv_empty = coverage_mask_instance(
            &ID_M44,
            FloatRect::new(0.0, 0.0, 0.0, 0.0),
            FloatRect::new(0.0, 0.0, 100.0, 100.0),
            true,
            [0, 0],
            [256, 256],
            &ID_M44,
            0.5,
            1,
        );
        assert!(inv_empty.mask_bounds_unorm16[0] > inv_empty.mask_bounds_unorm16[2]);

        // Non-pixel-aligned transform
        let mut frac = ID_M44;
        frac[12] = 10.5;
        let u = coverage_mask_uniforms(&frac, [256, 256]);
        assert!(!u.pixel_aligned);
    }

    #[test]
    fn tessellation_chopping_cusps_and_caps() {
        // Huge cubic requiring chopping -> generates curve patches + inner triangles for Curves
        let verbs_huge = [0u8, 4u8]; // Move, Cubic
        let pts_huge = [[0.0, 0.0], [0.0, 50000.0], [50000.0, 50000.0], [50000.0, 0.0]];
        let curves_chop = tessellate_curves(&verbs_huge, &pts_huge, &[], &ID_M44, 1.0, 0.5, 1, false);
        assert!(curves_chop.patch_count > 2);
        assert_eq!(curves_chop.bytes.len(), curves_chop.patch_count as usize * curves_chop.stride);

        // Huge conic chopping
        let verbs_conic = [0u8, 3u8]; // Move, Conic
        let pts_conic = [[0.0, 0.0], [25000.0, 50000.0], [50000.0, 0.0]];
        let conic_chop = tessellate_curves(&verbs_conic, &pts_conic, &[0.70710678], &ID_M44, 1.0, 0.5, 1, true);
        assert!(conic_chop.patch_count > 1);

        // Multi-contour wedges
        let verbs_2c = [0u8, 1, 1, 5, 0, 1, 1, 1]; // 2 contours (closed tri + open quad)
        let pts_2c = [
            [0.0, 0.0], [10.0, 0.0], [5.0, 10.0],
            [20.0, 0.0], [30.0, 0.0], [30.0, 10.0], [20.0, 10.0],
        ];
        let w = tessellate_wedges(&verbs_2c, &pts_2c, &[], &ID_M44, 1.0, 0.5, 1, true);
        // Contour 1: 2 lines + 1 closing = 3; Contour 2: 3 lines + 1 closing = 4 -> 7 wedges
        assert_eq!(w.patch_count, 7);

        // Strokes: flat quad with cusp + square cap + degenerate move+close
        let verbs_cusp = [0u8, 2, 0, 5]; // Move, Quad(cusp), Move, Close(degenerate)
        let pts_cusp = [
            [0.0, 0.0], [50.0, 0.0], [10.0, 0.0],
            [100.0, 100.0],
        ];
        let st = tessellate_strokes(
            &verbs_cusp,
            &pts_cusp,
            &[],
            &ID_M44,
            1.0,
            3.0,
            0.0,
            PaintCap::Square,
            0.5,
            2,
            false,
        );
        // Cusp circle + 2 lines + 2 square caps + 1 degenerate square cap = 6 patches
        assert!(st.patch_count >= 5);
        assert_eq!(st.stride, 60);

        // MiddleOutFan with empty path produces 0 vertices
        let empty_fan = tessellate_middle_out_fan(&[], &[], 0.5, 0);
        assert_eq!(empty_fan.vertex_count, 0);
    }

    #[test]
    fn vertices_fan_and_mesh_strip() {
        let positions = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let indices = [0u16, 1, 2, 3];
        let fan = emit_vertices_render_step(
            VertexMode::TriangleFan,
            false,
            true,
            &positions,
            Some(&indices),
            None,
            None, // missing texCoords falls back to {0,0}
            4,
        );
        assert_eq!(fan.vertex_count, 6);
        assert_eq!(fan.bytes.len(), 6 * 20); // pos(8) + tc(8) + ssbo(4)

        let stride = mesh_append_data_stride(4, &[MeshAttrType::Float3, MeshAttrType::Float4]);
        assert_eq!(stride, 4 + 12 + 16);

        let vb = vec![0u8; 4 * 8];
        let attrs = [MeshAttrSlice { offset: 0, byte_size: 8 }];
        let mesh_out = emit_mesh_render_step(MeshMode::TriangleStrip, &vb, 8, 4, None, &attrs, 5);
        assert_eq!(mesh_out.vertex_count, 6);
        assert_eq!(mesh_out.bytes.len(), 6 * 12);

        // Scissor with kIgnoreInverseFill
        let q = ScissorQuery {
            flags: step_flags::IGNORE_INVERSE_FILL,
            reads_dst: false,
            is_inverted_shape: true,
            params_scissor: IRect::new(0, 0, 50, 50),
            draw_bounds: FloatRect::new(0.0, 0.0, 50.0, 50.0),
            transformed_shape_bounds: FloatRect::new(10.0, 10.0, 40.0, 40.0),
            current_scissor: IRect::new(0, 0, 100, 100),
            device_bounds: IRect::new(0, 0, 100, 100),
            dst_copy_bounds: IRect::default(),
        };
        // currentClippedBounds (10,10,40,40) == drawBounds (10,10,40,40) -> no change
        assert_eq!(compute_render_step_scissor(&q), None);
    }
}
