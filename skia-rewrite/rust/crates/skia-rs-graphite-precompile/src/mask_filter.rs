//! Safe Rust port of `src/gpu/graphite/precompile/PrecompileMaskFilter.cpp`.

use skia_rs_color::image_info::ColorType;
use skia_rs_gpu_shared::blend::BlendMode;

use crate::types::{depth_stencil_flags, draw_type_flags, Coverage, LoadOp};

/// Parameters describing the coverage render pass created by
/// `PrecompileBlurMaskFilter::createPipelines`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlurMaskCoveragePassSpec {
    pub color_type: ColorType,
    pub load_op: LoadOp,
    pub ds_flags: i32,
    pub clear_color: [f32; 4],
    pub requires_msaa: bool,
    pub write_swizzle: [u8; 4],
}

/// Exact specification of the A8 coverage render pass in `PrecompileBlurMaskFilter`.
pub const BLUR_MASK_COVERAGE_PASS_SPEC: BlurMaskCoveragePassSpec = BlurMaskCoveragePassSpec {
    color_type: ColorType::Alpha8,
    load_op: LoadOp::Clear,
    ds_flags: depth_stencil_flags::DEPTH,
    clear_color: [0.0, 0.0, 0.0, 0.0],
    requires_msaa: false,
    write_swizzle: *b"a000",
};

/// Stages executed by `PrecompileBlurMaskFilter::createPipelines`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlurMaskStageKind {
    /// `PrecompileImageFiltersPriv::CreateBlurImageFilterPipelines` on `coverageRenderPassDesc`.
    BlurImageFilterPipelines = 0,
    /// Restore draw using original `paintOptions` (without mask filters) with `kCoverageMask` on `renderPassDescIn`.
    RestoreCoverageMask = 1,
    /// Initial coverage draw: `Color()` + `kSrcOver` with `kAnalyticRRect` on `coverageRenderPassDesc`.
    InitialAnalyticRRectCoverage = 2,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BlurMaskStageSpec {
    pub kind: BlurMaskStageKind,
    pub draw_types: u16,
    pub with_primitive_blender: bool,
    pub coverage: Coverage,
    pub blend_mode: BlendMode,
}

/// Exact 3-stage plan for `PrecompileBlurMaskFilter::createPipelines`.
pub const BLUR_MASK_PIPELINE_STAGES: [BlurMaskStageSpec; 3] = [
    BlurMaskStageSpec {
        kind: BlurMaskStageKind::BlurImageFilterPipelines,
        draw_types: draw_type_flags::SIMPLE_SHAPE,
        with_primitive_blender: false,
        coverage: Coverage::SingleChannel,
        blend_mode: BlendMode::Src,
    },
    BlurMaskStageSpec {
        kind: BlurMaskStageKind::RestoreCoverageMask,
        draw_types: draw_type_flags::COVERAGE_MASK,
        with_primitive_blender: false,
        coverage: Coverage::SingleChannel,
        blend_mode: BlendMode::SrcOver,
    },
    BlurMaskStageSpec {
        kind: BlurMaskStageKind::InitialAnalyticRRectCoverage,
        draw_types: draw_type_flags::ANALYTIC_RRECT,
        with_primitive_blender: false,
        coverage: Coverage::SingleChannel,
        blend_mode: BlendMode::SrcOver,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_mask_spec_matches_upstream() {
        assert_eq!(BLUR_MASK_COVERAGE_PASS_SPEC.color_type, ColorType::Alpha8);
        assert_eq!(BLUR_MASK_COVERAGE_PASS_SPEC.load_op, LoadOp::Clear);
        assert_eq!(BLUR_MASK_COVERAGE_PASS_SPEC.ds_flags, depth_stencil_flags::DEPTH);
        assert!(!BLUR_MASK_COVERAGE_PASS_SPEC.requires_msaa);
        assert_eq!(&BLUR_MASK_COVERAGE_PASS_SPEC.write_swizzle, b"a000");

        assert_eq!(BLUR_MASK_PIPELINE_STAGES.len(), 3);
        assert_eq!(
            BLUR_MASK_PIPELINE_STAGES[1].draw_types,
            draw_type_flags::COVERAGE_MASK
        );
        assert_eq!(
            BLUR_MASK_PIPELINE_STAGES[2].draw_types,
            draw_type_flags::ANALYTIC_RRECT
        );
    }
}
