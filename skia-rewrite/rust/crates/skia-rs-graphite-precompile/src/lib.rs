#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.21 (`skia-rs-graphite-precompile`), covering all 10
//! Graphite precompilation C++ source files:
//!
//! - `src/gpu/graphite/PrecompileContext.cpp` -> [`context`]
//! - `src/gpu/graphite/PublicPrecompile.cpp` -> [`public_precompile`]
//! - `src/gpu/graphite/precompile/PaintOption.cpp` -> [`paint_option`]
//! - `src/gpu/graphite/precompile/PaintOptions.cpp` -> [`paint_options`]
//! - `src/gpu/graphite/precompile/PrecompileBlender.cpp` -> [`blender`]
//! - `src/gpu/graphite/precompile/PrecompileColorFilter.cpp` -> [`color_filter`]
//! - `src/gpu/graphite/precompile/PrecompileImageFilter.cpp` -> [`image_filter`]
//! - `src/gpu/graphite/precompile/PrecompileMaskFilter.cpp` -> [`mask_filter`]
//! - `src/gpu/graphite/precompile/PrecompileRuntimeEffect.cpp` -> [`runtime_effect`]
//! - `src/gpu/graphite/precompile/PrecompileShader.cpp` -> [`shader`]

pub mod blender;
pub mod color_filter;
pub mod context;
pub mod image_filter;
pub mod mask_filter;
pub mod paint_option;
pub mod paint_options;
pub mod public_precompile;
pub mod runtime_effect;
pub mod shader;
pub mod types;

#[cfg(test)]
mod integration_tests {
    use super::*;
    use skia_rs_gpu_shared::blend::BlendMode;

    /// Mirror of `CombinationBuilderTest.cpp::big_test` combination math (`6360` total).
    #[test]
    fn big_test_combination_count_matches_skia() {
        let sweep_grad_0 = shader::gradient_num_intrinsic_combos(3); // 6
        let linear_grad = shader::gradient_num_intrinsic_combos(3); // 6
        let rad_grad = shader::gradient_num_intrinsic_combos(3); // 6
        let solid = shader::COLOR_SHADER_INTRINSIC_COMBOS; // 2
        let image = shader::image_shader_num_intrinsic_combos(4, 4, 2); // 24

        let blend_1_blenders = blender::BlenderListPlan::from_blend_modes(&[BlendMode::Dst]).num_combos; // 1
        let blend_1_dsts = types::sum_option_combos(&[rad_grad, solid]); // 8
        let blend_1_srcs = types::sum_option_combos(&[image]); // 24
        let blend_shader_1 = blend_1_blenders * blend_1_dsts * blend_1_srcs; // 192

        let blend_0_blenders = blender::BlenderListPlan::from_blend_modes(&[BlendMode::Src]).num_combos; // 1
        let blend_0_dsts = types::sum_option_combos(&[linear_grad, solid]); // 8
        let blend_0_srcs = types::sum_option_combos(&[linear_grad, blend_shader_1]); // 198
        let blend_shader_0 = blend_0_blenders * blend_0_dsts * blend_0_srcs; // 1584

        let num_shaders = paint_options::num_shader_combinations(&[sweep_grad_0, blend_shader_0]); // 1590
        let num_cfs = paint_options::num_color_filter_combinations(&[]); // 1
        let num_blends = paint_options::num_blend_combinations(4, &[]); // 4
        let num_clips = paint_options::num_clip_shader_combinations(&[]); // 1

        assert_eq!(
            paint_options::num_total_combinations(num_shaders, num_cfs, num_blends, num_clips),
            6360
        );
    }

    /// Mirror of Picture shader: 2 (LocalMatrixBothVariants) x 24 (Image) = 48 combos.
    #[test]
    fn picture_shader_has_48_combinations() {
        let img = shader::image_shader_num_intrinsic_combos(4, 4, 2); // 24
        let lm_both = shader::local_matrix_num_intrinsic_combos(
            types::local_matrix_flags::INCLUDE_WITHOUT_VARIANT,
        ); // 2
        assert_eq!(img * lm_both, 48);
    }
}
