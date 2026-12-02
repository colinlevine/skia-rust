//! Pure safe Rust port of `src/gpu/graphite/Renderer.cpp` and
//! `src/gpu/graphite/RendererProvider.cpp`.

use crate::types::{
    align_to_usize, draw_type_flags, get_coverage, requires_depth, step_flags,
    storage_buffer_stages, Coverage, FloatRect, IRect, Layout, MaskFormat, PathRendererStrategy,
    RenderStepId, SkSLType, UniformOffsetCalculator, VertexAttribType, MAX_RENDER_STEPS,
};

/// Computed layout metrics mirroring `RenderStep`'s constructor calculations.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RenderStepLayoutMetrics {
    pub storage_buffer_stages: u8,
    pub uniform_alignment: i32,
    pub static_data_stride: usize,
    pub append_data_stride: usize,
    pub storage_uniform_stride: usize,
    pub storage_uniform_alignment: usize,
}

/// Computes `RenderStep` constructor metrics from raw attribute/uniform specifications.
pub fn compute_render_step_layout_metrics(
    layout: Layout,
    flags: u32,
    uniforms: &[(SkSLType, i32)],
    static_attr_types: &[VertexAttribType],
    append_attr_types: &[VertexAttribType],
    storage_uniforms: &[(SkSLType, i32)],
) -> RenderStepLayoutMetrics {
    let stages = storage_buffer_stages(flags);
    debug_assert!(storage_uniforms.is_empty() || stages != 0);
    debug_assert!(
        (flags & step_flags::ALLOWS_SELF_INTERSECTION) == 0
            || (flags & step_flags::NO_SELF_INTERSECTIONS) == 0
    );

    let mut static_data_stride = 0usize;
    for &t in static_attr_types {
        static_data_stride += t.size_align4();
    }

    let mut append_data_stride = 0usize;
    for &t in append_attr_types {
        append_data_stride += t.size_align4();
    }

    let (storage_uniform_stride, storage_uniform_alignment) = if !storage_uniforms.is_empty() {
        let mut calc = UniformOffsetCalculator::for_struct(Layout::Std430);
        for &(ty, count) in storage_uniforms {
            calc.advance_offset(ty, count);
        }
        let align = calc.required_alignment() as usize;
        let stride = align_to_usize(calc.size() as usize, align);
        (stride, align)
    } else {
        (0usize, 1usize)
    };

    let mut uniform_calc = UniformOffsetCalculator::for_top_level(layout, 0);
    for &(ty, count) in uniforms {
        uniform_calc.advance_offset(ty, count);
    }
    let uniform_alignment = uniform_calc.required_alignment();

    RenderStepLayoutMetrics {
        storage_buffer_stages: stages,
        uniform_alignment,
        static_data_stride,
        append_data_stride,
        storage_uniform_stride,
        storage_uniform_alignment,
    }
}

/// Inputs to `RenderStep::getScissor`.
#[derive(Copy, Clone, Debug)]
pub struct ScissorQuery {
    pub flags: u32,
    pub reads_dst: bool,
    pub is_inverted_shape: bool,
    pub params_scissor: IRect,
    pub draw_bounds: FloatRect,
    pub transformed_shape_bounds: FloatRect,
    pub current_scissor: IRect,
    pub device_bounds: IRect,
    pub dst_copy_bounds: IRect,
}

/// Exact port of `RenderStep::getScissor`.
/// Returns `None` if no scissor state change is necessary.
pub fn compute_render_step_scissor(q: &ScissorQuery) -> Option<IRect> {
    if !q.dst_copy_bounds.is_empty() && q.reads_dst {
        let mut scissor = q.params_scissor;
        let ok = scissor.intersect(&q.dst_copy_bounds);
        debug_assert!(ok);
        if q.current_scissor == scissor {
            return None;
        }
        return Some(scissor);
    }

    if q.current_scissor == q.params_scissor {
        return None;
    }

    let mut draw_bounds = q.draw_bounds;
    if q.is_inverted_shape {
        if (q.flags & step_flags::INVERSE_FILLS_SCISSOR) != 0 {
            if q.current_scissor.contains_rect(&q.params_scissor) {
                return None;
            } else {
                return Some(q.device_bounds);
            }
        }

        if (q.flags & step_flags::IGNORE_INVERSE_FILL) != 0 {
            draw_bounds = q.transformed_shape_bounds;
            draw_bounds.intersect(FloatRect::from_irect(q.params_scissor));
        }
    }

    let mut current_clipped_bounds = q.transformed_shape_bounds;
    current_clipped_bounds.intersect(FloatRect::from_irect(q.current_scissor));
    if current_clipped_bounds.eq_graphite(&draw_bounds) {
        return None;
    }

    if draw_bounds.eq_graphite(&q.transformed_shape_bounds) {
        return Some(q.device_bounds);
    }

    Some(q.params_scissor)
}

/// Caps inputs required by `RendererProvider::IsSupported` and strategy selection.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CapsStrategyInfo {
    pub min_path_size_for_msaa: i32,
    pub avoid_msaa: bool,
    pub compute_support: bool,
    pub vello_enabled: bool,
    pub sparse_strips_enabled: bool,
}

/// Exact port of `RendererProvider::IsSupported(PathRendererStrategy, const Caps*)`.
pub const fn is_path_renderer_strategy_supported(
    strategy: PathRendererStrategy,
    caps: &CapsStrategyInfo,
) -> bool {
    match strategy {
        PathRendererStrategy::TessellationAndSmallAtlas => {
            if caps.min_path_size_for_msaa <= 0 {
                false
            } else {
                !caps.avoid_msaa
            }
        }
        PathRendererStrategy::Tessellation => !caps.avoid_msaa,
        PathRendererStrategy::RasterAtlas => true,
        PathRendererStrategy::ComputeAnalyticAA
        | PathRendererStrategy::ComputeMSAA16
        | PathRendererStrategy::ComputeMSAA8 => caps.vello_enabled && caps.compute_support,
        PathRendererStrategy::CpuSparseStripsMSAA8 => caps.sparse_strips_enabled,
    }
}

/// Exact port of strategy selection in `RendererProvider::RendererProvider`.
pub const fn choose_path_renderer_strategy(
    caps: &CapsStrategyInfo,
    requested: Option<PathRendererStrategy>,
) -> PathRendererStrategy {
    if let Some(req) = requested {
        if is_path_renderer_strategy_supported(req, caps) {
            return req;
        }
    }

    if is_path_renderer_strategy_supported(PathRendererStrategy::ComputeMSAA8, caps) {
        PathRendererStrategy::ComputeMSAA8
    } else if caps.avoid_msaa {
        PathRendererStrategy::RasterAtlas
    } else if caps.min_path_size_for_msaa > 0 {
        PathRendererStrategy::TessellationAndSmallAtlas
    } else {
        PathRendererStrategy::Tessellation
    }
}

/// Exact port of `RendererProvider`'s layout selection (`storageBufferSupport ? storage : uniform`).
#[inline]
pub const fn select_renderer_layout(
    use_storage_buffers: bool,
    storage_buffer_layout: Layout,
    uniform_buffer_layout: Layout,
) -> Layout {
    if use_storage_buffers {
        storage_buffer_layout
    } else {
        uniform_buffer_layout
    }
}

/// Returns whether VelloRenderer should be initialized for the chosen strategy.
#[inline]
pub const fn strategy_uses_vello(strategy: PathRendererStrategy) -> bool {
    matches!(
        strategy,
        PathRendererStrategy::ComputeAnalyticAA
            | PathRendererStrategy::ComputeMSAA16
            | PathRendererStrategy::ComputeMSAA8
    )
}

/// Static description of a `Renderer` assembled by `RendererProvider`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RendererSpec {
    pub name: String,
    pub draw_types: u16,
    pub steps: Vec<RenderStepId>,
}

impl RendererSpec {
    pub fn single_step(step_id: RenderStepId, draw_types: u16) -> Self {
        Self {
            name: format!("SingleStep[{}]", step_id.name()),
            draw_types,
            steps: vec![step_id],
        }
    }

    pub fn multi_step(name: impl Into<String>, draw_types: u16, steps: &[RenderStepId]) -> Self {
        debug_assert!(!steps.is_empty() && steps.len() <= MAX_RENDER_STEPS);
        Self {
            name: name.into(),
            draw_types,
            steps: steps.to_vec(),
        }
    }
}

/// Slot identifier mapping each renderer in `RendererProvider` to its member slot.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RendererSlot {
    ConvexTessellatedWedges,
    CoverageMask,
    BitmapText(usize),
    SdfText(usize),
    AnalyticRRect,
    PerEdgeAAQuad,
    NonAABoundsFill,
    CircularArc,
    AnalyticBlur,
    AnalyticRRectBlur,
    Vertices(usize),
    Mesh,
    StencilTessellatedCurves(usize),
    StencilTessellatedWedges(usize),
    StrokeAndFillTessellatedCurves(usize),
    StrokeAndFillTessellatedWedges(usize),
    TessellatedStrokes(usize),
    SparseStrips(usize),
}

/// Tessellation variant name suffixes matching `kTessVariants[4]` in `RendererProvider.cpp`.
pub const TESS_VARIANTS: [&str; 4] = [
    "[winding]",
    "[evenodd]",
    "[inverse-winding]",
    "[inverse-evenodd]",
];

/// Returns the complete ordered list of `(RendererSlot, RendererSpec)` initialized by
/// `RendererProvider::RendererProvider` in exact upstream order.
pub fn build_renderer_provider_specs(sparse_strips_enabled: bool) -> Vec<(RendererSlot, RendererSpec)> {
    let mut specs = Vec::with_capacity(42);

    specs.push((
        RendererSlot::ConvexTessellatedWedges,
        RendererSpec::single_step(
            RenderStepId::TessellateWedgesConvex,
            draw_type_flags::NON_SIMPLE_SHAPE,
        ),
    ));
    specs.push((
        RendererSlot::CoverageMask,
        RendererSpec::single_step(
            RenderStepId::CoverageMask,
            draw_type_flags::NON_SIMPLE_SHAPE | draw_type_flags::INTERNAL_COVERAGE_MASK,
        ),
    ));

    let bitmap_variants: [(MaskFormat, RenderStepId, u16); 3] = [
        (
            MaskFormat::A8,
            RenderStepId::BitmapTextMask,
            draw_type_flags::BITMAP_TEXT_MASK,
        ),
        (
            MaskFormat::A565,
            RenderStepId::BitmapTextLCD,
            draw_type_flags::BITMAP_TEXT_LCD,
        ),
        (
            MaskFormat::ARGB,
            RenderStepId::BitmapTextColor,
            draw_type_flags::BITMAP_TEXT_COLOR,
        ),
    ];
    for (fmt, step_id, dt) in bitmap_variants {
        specs.push((
            RendererSlot::BitmapText(fmt as usize),
            RendererSpec::single_step(step_id, dt),
        ));
    }

    specs.push((
        RendererSlot::SdfText(1),
        RendererSpec::single_step(RenderStepId::SDFTextLCD, draw_type_flags::SDF_TEXT_LCD),
    ));
    specs.push((
        RendererSlot::SdfText(0),
        RendererSpec::single_step(RenderStepId::SDFText, draw_type_flags::SDF_TEXT),
    ));

    specs.push((
        RendererSlot::AnalyticRRect,
        RendererSpec::single_step(RenderStepId::AnalyticRRect, draw_type_flags::ANALYTIC_RRECT),
    ));
    specs.push((
        RendererSlot::PerEdgeAAQuad,
        RendererSpec::single_step(RenderStepId::PerEdgeAAQuad, draw_type_flags::PER_EDGE_AA_QUAD),
    ));
    specs.push((
        RendererSlot::NonAABoundsFill,
        RendererSpec::single_step(
            RenderStepId::CoverBoundsNonAAFill,
            draw_type_flags::NON_AA_FILL_RECT,
        ),
    ));
    specs.push((
        RendererSlot::CircularArc,
        RendererSpec::single_step(RenderStepId::CircularArc, draw_type_flags::CIRCULAR_ARC),
    ));
    specs.push((
        RendererSlot::AnalyticBlur,
        RendererSpec::single_step(RenderStepId::AnalyticBlur, draw_type_flags::DROP_SHADOWS),
    ));
    specs.push((
        RendererSlot::AnalyticRRectBlur,
        RendererSpec::single_step(RenderStepId::AnalyticRRectBlur, draw_type_flags::DROP_SHADOWS),
    ));

    for color in [false, true] {
        for tex_coords in [false, true] {
            let mut dt_flags = draw_type_flags::DRAW_VERTICES;
            if color && !tex_coords {
                dt_flags |= draw_type_flags::DROP_SHADOWS;
            }
            let index = 2 * usize::from(color) + usize::from(tex_coords);
            let step_id = crate::mesh_vertices::vertices_variant_id(color, tex_coords);
            specs.push((
                RendererSlot::Vertices(index),
                RendererSpec::single_step(step_id, dt_flags),
            ));
        }
    }

    specs.push((
        RendererSlot::Mesh,
        RendererSpec::single_step(RenderStepId::Mesh, draw_type_flags::DRAW_MESH),
    ));

    for even_odd in [false, true] {
        let stencil_fan = if even_odd {
            RenderStepId::MiddleOutFanEvenOdd
        } else {
            RenderStepId::MiddleOutFanWinding
        };
        let stencil_curve = if even_odd {
            RenderStepId::TessellateCurvesEvenOdd
        } else {
            RenderStepId::TessellateCurvesWinding
        };
        let stencil_wedge = if even_odd {
            RenderStepId::TessellateWedgesEvenOdd
        } else {
            RenderStepId::TessellateWedgesWinding
        };

        for inverse in [false, true] {
            let index = 2 * usize::from(inverse) + usize::from(even_odd);
            let variant = TESS_VARIANTS[index];
            let cover_step = if inverse {
                RenderStepId::CoverBoundsInverseCover
            } else {
                RenderStepId::CoverBoundsRegularCover
            };

            specs.push((
                RendererSlot::StencilTessellatedCurves(index),
                RendererSpec::multi_step(
                    format!("StencilTessellatedCurvesAndTris{variant}"),
                    draw_type_flags::NON_SIMPLE_SHAPE,
                    &[stencil_fan, stencil_curve, cover_step],
                ),
            ));
            specs.push((
                RendererSlot::StencilTessellatedWedges(index),
                RendererSpec::multi_step(
                    format!("StencilTessellatedWedges{variant}"),
                    draw_type_flags::NON_SIMPLE_SHAPE,
                    &[stencil_wedge, cover_step],
                ),
            ));
            specs.push((
                RendererSlot::StrokeAndFillTessellatedCurves(index),
                RendererSpec::multi_step(
                    format!("StrokeAndFillTessellatedCurvesAndTris{variant}"),
                    draw_type_flags::NON_SIMPLE_SHAPE,
                    &[
                        stencil_fan,
                        stencil_curve,
                        RenderStepId::TessellateStrokesStencil,
                        cover_step,
                    ],
                ),
            ));
            specs.push((
                RendererSlot::StrokeAndFillTessellatedWedges(index),
                RendererSpec::multi_step(
                    format!("StrokeAndFillTessellatedWedges{variant}"),
                    draw_type_flags::NON_SIMPLE_SHAPE,
                    &[
                        stencil_wedge,
                        RenderStepId::TessellateStrokesStencil,
                        cover_step,
                    ],
                ),
            ));
        }
    }

    specs.push((
        RendererSlot::TessellatedStrokes(0),
        RendererSpec::single_step(
            RenderStepId::TessellateStrokesFill,
            draw_type_flags::NON_SIMPLE_SHAPE,
        ),
    ));
    specs.push((
        RendererSlot::TessellatedStrokes(1),
        RendererSpec::multi_step(
            "TessellatedStrokesInverseFill",
            draw_type_flags::NON_SIMPLE_SHAPE,
            &[
                RenderStepId::TessellateStrokesStencil,
                RenderStepId::CoverBoundsInverseCover,
            ],
        ),
    ));

    if sparse_strips_enabled {
        specs.push((
            RendererSlot::SparseStrips(0),
            RendererSpec::single_step(RenderStepId::EndCap, draw_type_flags::SPARSE_STRIPS),
        ));
        specs.push((
            RendererSlot::SparseStrips(1),
            RendererSpec::single_step(RenderStepId::WideTile, draw_type_flags::SPARSE_STRIPS),
        ));
    }

    specs
}

/// Validates Renderer invariants (at least one step performs shading; non-AA inner fill is 1-step).
pub fn aggregate_renderer_flags(step_flag_list: &[u32], step_uses_stencil: &[bool]) -> (u32, u32) {
    let mut combined_flags = 0u32;
    let mut combined_ds = 0u32;
    for (&f, &uses_stencil) in step_flag_list.iter().zip(step_uses_stencil.iter()) {
        combined_flags |= f;
        if uses_stencil {
            combined_ds |= crate::types::depth_stencil_flags::STENCIL;
        }
        if requires_depth(f) {
            combined_ds |= crate::types::depth_stencil_flags::DEPTH;
        }
    }
    debug_assert!((combined_flags & step_flags::PERFORMS_SHADING) != 0);
    debug_assert!(
        (combined_flags & step_flags::USE_NON_AA_INNER_FILL) == 0 || step_flag_list.len() == 1
    );
    (combined_flags, combined_ds)
}

/// Helper for computing coverage of a Renderer from its combined flags.
#[inline]
pub const fn renderer_coverage(combined_step_flags: u32) -> Coverage {
    get_coverage(combined_step_flags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::NUM_RENDER_STEPS;

    #[test]
    fn render_step_names_and_validity() {
        assert!(!RenderStepId::is_valid_id(0));
        assert!(RenderStepId::is_valid_id(1));
        assert!(RenderStepId::is_valid_id(RenderStepId::WideTile as u32));
        assert!(!RenderStepId::is_valid_id(NUM_RENDER_STEPS as u32));

        assert_eq!(RenderStepId::Invalid.name(), "InvalidRenderStep");
        assert_eq!(RenderStepId::AnalyticRRect.name(), "AnalyticRRectRenderStep");
        assert_eq!(
            RenderStepId::CoverBoundsNonAAFill.name(),
            "CoverBoundsRenderStep[NonAAFill]"
        );
        assert_eq!(
            RenderStepId::BitmapTextLCD.name(),
            "BitmapTextRenderStep[LCD]"
        );
        assert_eq!(
            RenderStepId::VerticesPosColorTexCoords.name(),
            "VerticesRenderStep[PosColorTexCoords]"
        );
        assert_eq!(RenderStepId::Mesh.name(), "MeshRenderStep");
    }

    #[test]
    fn layout_metrics_match_std140_and_std430() {
        // AnalyticBlurRenderStep uniforms
        let uniforms = [
            (SkSLType::Float4x4, 0),
            (SkSLType::Float3x3, 0),
            (SkSLType::Float4, 0),
            (SkSLType::Half2, 0),
            (SkSLType::Int, 0),
            (SkSLType::Float, 0),
        ];
        let append = [VertexAttribType::Float2, VertexAttribType::UInt];
        let m = compute_render_step_layout_metrics(
            Layout::Std140,
            step_flags::PERFORMS_SHADING | step_flags::APPEND_VERTICES | step_flags::NO_SELF_INTERSECTIONS,
            &uniforms,
            &[],
            &append,
            &[],
        );
        assert_eq!(m.static_data_stride, 0);
        assert_eq!(m.append_data_stride, 12);
        assert_eq!(m.uniform_alignment, 16);
        assert_eq!(m.storage_uniform_stride, 0);
        assert_eq!(m.storage_uniform_alignment, 1);
    }

    #[test]
    fn get_scissor_all_branches() {
        let dev = IRect::new(0, 0, 100, 100);
        // 1. reads_dst + non-empty dstCopyBounds
        let mut q = ScissorQuery {
            flags: step_flags::NONE,
            reads_dst: true,
            is_inverted_shape: false,
            params_scissor: IRect::new(10, 10, 80, 80),
            draw_bounds: FloatRect::new(20.0, 20.0, 50.0, 50.0),
            transformed_shape_bounds: FloatRect::new(20.0, 20.0, 50.0, 50.0),
            current_scissor: dev,
            device_bounds: dev,
            dst_copy_bounds: IRect::new(15, 15, 60, 60),
        };
        assert_eq!(
            compute_render_step_scissor(&q),
            Some(IRect::new(15, 15, 60, 60))
        );
        q.current_scissor = IRect::new(15, 15, 60, 60);
        assert_eq!(compute_render_step_scissor(&q), None);

        // 2. Inverse fill with kInverseFillsScissor
        let q_inv = ScissorQuery {
            flags: step_flags::INVERSE_FILLS_SCISSOR,
            reads_dst: false,
            is_inverted_shape: true,
            params_scissor: IRect::new(10, 10, 50, 50),
            draw_bounds: FloatRect::new(10.0, 10.0, 50.0, 50.0),
            transformed_shape_bounds: FloatRect::new(20.0, 20.0, 30.0, 30.0),
            current_scissor: dev,
            device_bounds: dev,
            dst_copy_bounds: IRect::default(),
        };
        assert_eq!(compute_render_step_scissor(&q_inv), None);
        let mut q_inv2 = q_inv;
        q_inv2.current_scissor = IRect::new(20, 20, 40, 40);
        assert_eq!(compute_render_step_scissor(&q_inv2), Some(dev));

        // 3. Draw unaffected by scissor -> canonical deviceBounds when current scissor differs
        let q_unclipped = ScissorQuery {
            flags: step_flags::NONE,
            reads_dst: false,
            is_inverted_shape: false,
            params_scissor: IRect::new(10, 10, 90, 90),
            draw_bounds: FloatRect::new(20.0, 20.0, 40.0, 40.0),
            transformed_shape_bounds: FloatRect::new(20.0, 20.0, 40.0, 40.0),
            current_scissor: IRect::new(0, 0, 30, 30),
            device_bounds: dev,
            dst_copy_bounds: IRect::default(),
        };
        assert_eq!(compute_render_step_scissor(&q_unclipped), Some(dev));
    }

    #[test]
    fn renderer_provider_strategy_and_specs() {
        let caps = CapsStrategyInfo {
            min_path_size_for_msaa: 256,
            avoid_msaa: false,
            compute_support: true,
            vello_enabled: false,
            sparse_strips_enabled: false,
        };
        assert_eq!(
            choose_path_renderer_strategy(&caps, None),
            PathRendererStrategy::TessellationAndSmallAtlas
        );
        assert_eq!(
            choose_path_renderer_strategy(&caps, Some(PathRendererStrategy::RasterAtlas)),
            PathRendererStrategy::RasterAtlas
        );
        // Requesting unsupported Vello falls back to default
        assert_eq!(
            choose_path_renderer_strategy(&caps, Some(PathRendererStrategy::ComputeMSAA8)),
            PathRendererStrategy::TessellationAndSmallAtlas
        );

        let specs = build_renderer_provider_specs(false);
        // 1+1+3+2+6+4+1 + 16 (4*4 tess) + 2 (strokes) = 36 renderers
        assert_eq!(specs.len(), 36);
        assert_eq!(specs[0].1.name, "SingleStep[TessellateWedgesRenderStep[Convex]]");
        assert_eq!(specs.last().unwrap().1.name, "TessellatedStrokesInverseFill");
    }
}
