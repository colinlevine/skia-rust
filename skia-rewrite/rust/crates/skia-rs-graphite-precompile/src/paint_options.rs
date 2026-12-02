//! Safe Rust port of `src/gpu/graphite/precompile/PaintOptions.cpp`.

use crate::types::{draw_type_flags, sum_option_combos_or_one, Coverage};

/// Compute `PaintOptions::numShaderCombinations`.
///
/// Each shader contributes `s->numCombinations()`; if empty/0, returns 1 (solid color).
#[inline]
pub fn num_shader_combinations(shader_combos: &[i32]) -> i32 {
    sum_option_combos_or_one(shader_combos)
}

/// Compute `PaintOptions::numColorFilterCombinations`.
///
/// Null entries contribute 1, non-null contribute `cf->numCombinations()`; if 0, returns 1.
#[inline]
pub fn num_color_filter_combinations(cf_combos: &[i32]) -> i32 {
    sum_option_combos_or_one(cf_combos)
}

/// Compute `PaintOptions::numBlendCombinations`.
///
/// Mirrors `fBlendModeOptions.size() + sum(b->priv().numChildCombinations())`, or 1 if 0.
#[inline]
pub fn num_blend_combinations(num_blend_modes: i32, blender_child_combos: &[i32]) -> i32 {
    let total = num_blend_modes + blender_child_combos.iter().copied().sum::<i32>();
    if total != 0 { total } else { 1 }
}

/// Compute `PaintOptions::numClipShaderCombinations`.
///
/// Mirrors `sum(cs ? cs->priv().numChildCombinations() : 1)`, or 1 if 0.
#[inline]
pub fn num_clip_shader_combinations(clip_shader_child_combos: &[i32]) -> i32 {
    sum_option_combos_or_one(clip_shader_child_combos)
}

/// Compute total `PaintOptions::numCombinations`.
#[inline]
pub const fn num_total_combinations(
    num_shaders: i32,
    num_color_filters: i32,
    num_blends: i32,
    num_clip_shaders: i32,
) -> i32 {
    num_shaders * num_color_filters * num_blends * num_clip_shaders
}

/// Decomposed sub-indices for `PaintOptions::createKey`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DecomposedPaintCombination {
    pub shader_combo: i32,
    pub color_filter_combo: i32,
    pub blend_combo: i32,
    pub clip_shader_combo: i32,
}

/// Exact port of `PaintOptions::createKey` combinatorial index decomposition.
///
/// Order from least-significant to most-significant digit:
/// `clipShader`, `blend`, `colorFilter`, `shader`.
#[inline]
pub const fn decompose_paint_combination(
    desired_combination: i32,
    num_clip_shader_combos: i32,
    num_blend_combos: i32,
    num_color_filter_combos: i32,
) -> DecomposedPaintCombination {
    let clip_shader_combo = desired_combination % num_clip_shader_combos;
    let remaining = desired_combination / num_clip_shader_combos;

    let blend_combo = remaining % num_blend_combos;
    let remaining = remaining / num_blend_combos;

    let color_filter_combo = remaining % num_color_filter_combos;
    let shader_combo = remaining / num_color_filter_combos;

    DecomposedPaintCombination {
        shader_combo,
        color_filter_combo,
        blend_combo,
        clip_shader_combo,
    }
}

/// Selected final blender source for `PaintOptions::createKey`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SelectedBlender {
    /// Index into `fBlendModeOptions`.
    BlendModeIndex(usize),
    /// Index into `fBlenderOptions` and its nested combination index.
    BlenderOption { index: usize, child_combo: i32 },
    /// Fallback to `SkBlendMode::kSrcOver` when neither list matched.
    DefaultSrcOver,
}

/// Exact port of the blender selection logic in `PaintOptions::createKey`.
pub fn select_final_blender(
    num_blend_modes: usize,
    blender_combos: &[i32],
    desired_blend_combo: i32,
) -> SelectedBlender {
    if desired_blend_combo >= 0 && (desired_blend_combo as usize) < num_blend_modes {
        return SelectedBlender::BlendModeIndex(desired_blend_combo as usize);
    }
    let adjusted = desired_blend_combo - (num_blend_modes as i32);
    if let Some((index, child_combo)) = crate::types::select_option_index(blender_combos, adjusted) {
        SelectedBlender::BlenderOption { index, child_combo }
    } else {
        SelectedBlender::DefaultSrcOver
    }
}

/// Exact port of the `KeyGenFlags::kPreferFixedSrcBlend` decision in
/// `PaintOptions::buildCombinations`.
#[inline]
pub const fn should_prefer_fixed_src_blend(draw_types: u16, coverage: Coverage) -> bool {
    (draw_types & draw_type_flags::SIMPLE_SHAPE) != 0 || matches!(coverage, Coverage::None)
}

/// Exact port of the `addAnalyticClip` decision in `PaintOptions::buildCombinations`.
#[inline]
pub const fn has_analytic_clip_flag(draw_types: u16) -> bool {
    (draw_types & draw_type_flags::ANALYTIC_CLIP) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_paint_options_has_single_combination() {
        let s = num_shader_combinations(&[]);
        let cf = num_color_filter_combinations(&[]);
        let b = num_blend_combinations(0, &[]);
        let cs = num_clip_shader_combinations(&[]);
        assert_eq!(num_total_combinations(s, cf, b, cs), 1);
    }

    #[test]
    fn combination_decomposition_roundtrips_all_indices() {
        let (ns, ncf, nb, ncs) = (5, 3, 4, 2);
        let total = num_total_combinations(ns, ncf, nb, ncs);
        assert_eq!(total, 120);
        for i in 0..total {
            let d = decompose_paint_combination(i, ncs, nb, ncf);
            assert!(d.shader_combo < ns);
            assert!(d.color_filter_combo < ncf);
            assert!(d.blend_combo < nb);
            assert!(d.clip_shader_combo < ncs);
            let recomposed = (((d.shader_combo * ncf) + d.color_filter_combo) * nb + d.blend_combo)
                * ncs
                + d.clip_shader_combo;
            assert_eq!(recomposed, i);
        }
    }

    #[test]
    fn select_final_blender_prefers_blend_modes_then_blenders_then_default() {
        assert_eq!(
            select_final_blender(2, &[3, 1], 0),
            SelectedBlender::BlendModeIndex(0)
        );
        assert_eq!(
            select_final_blender(2, &[3, 1], 1),
            SelectedBlender::BlendModeIndex(1)
        );
        assert_eq!(
            select_final_blender(2, &[3, 1], 2),
            SelectedBlender::BlenderOption {
                index: 0,
                child_combo: 0
            }
        );
        assert_eq!(
            select_final_blender(2, &[3, 1], 4),
            SelectedBlender::BlenderOption {
                index: 0,
                child_combo: 2
            }
        );
        assert_eq!(
            select_final_blender(2, &[3, 1], 5),
            SelectedBlender::BlenderOption {
                index: 1,
                child_combo: 0
            }
        );
        assert_eq!(
            select_final_blender(0, &[], 0),
            SelectedBlender::DefaultSrcOver
        );
    }

    #[test]
    fn prefer_fixed_src_blend_matches_device_draw_geometry() {
        assert!(should_prefer_fixed_src_blend(
            draw_type_flags::ANALYTIC_RRECT,
            Coverage::SingleChannel
        ));
        assert!(should_prefer_fixed_src_blend(
            draw_type_flags::NON_SIMPLE_SHAPE,
            Coverage::None
        ));
        assert!(!should_prefer_fixed_src_blend(
            draw_type_flags::NON_SIMPLE_SHAPE,
            Coverage::SingleChannel
        ));
    }
}
