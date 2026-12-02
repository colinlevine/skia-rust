//! Safe Rust port of `src/gpu/graphite/precompile/PrecompileColorFilter.cpp`.

use skia_rs_gpu_shared::blend::BlendMode;

/// Check whether a span of nullable color filter options is effectively empty
/// (mirrors `is_empty(SkSpan<const sk_sp<PrecompileColorFilter>>)`).
#[inline]
pub fn is_option_list_empty(non_null_flags: &[bool]) -> bool {
    !non_null_flags.iter().any(|&present| present)
}

/// Decompose a combination index for `PrecompileComposeColorFilter`.
///
/// Mirrors `PrecompileComposeColorFilter::getChildCombinations`:
/// - `desiredOuterCombination = desired % numOuter`
/// - `desiredInnerCombination = (desired / numOuter) % numInner`
/// Returns `(desired_inner, desired_outer)`.
#[inline]
pub const fn decompose_compose_color_filter(
    desired_combination: i32,
    num_outer_combos: i32,
    num_inner_combos: i32,
) -> (i32, i32) {
    let desired_outer = desired_combination % num_outer_combos;
    let remaining = desired_combination / num_outer_combos;
    let desired_inner = remaining % num_inner_combos;
    (desired_inner, desired_outer)
}

/// Key emission strategy for `PrecompileComposeColorFilter::addToKey`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ComposeColorFilterKeyAction {
    /// Both null -> emit `BuiltInCodeSnippetID::kPriorOutput`.
    PriorOutput = 0,
    /// Only outer present -> emit outer directly.
    OuterOnly = 1,
    /// Only inner present -> emit inner directly.
    InnerOnly = 2,
    /// Both present -> `Compose(inner, outer)`.
    ComposeBoth = 3,
}

#[inline]
pub const fn decide_compose_color_filter_action(
    has_inner: bool,
    has_outer: bool,
) -> ComposeColorFilterKeyAction {
    match (has_inner, has_outer) {
        (false, false) => ComposeColorFilterKeyAction::PriorOutput,
        (false, true) => ComposeColorFilterKeyAction::OuterOnly,
        (true, false) => ComposeColorFilterKeyAction::InnerOnly,
        (true, true) => ComposeColorFilterKeyAction::ComposeBoth,
    }
}

/// Exact port of `PrecompileBlendModeColorFilter::isAlphaUnchanged`.
///
/// Mirrors `SkBlendModeColorFilter::onIsAlphaUnchanged`: only `kDst` and `kSrcATop`
/// leave alpha unchanged.
#[inline]
pub const fn blend_mode_color_filter_is_alpha_unchanged(mode: BlendMode) -> bool {
    matches!(mode, BlendMode::Dst | BlendMode::SrcATop)
}

/// Intrinsic combination count for `PrecompileMatrixColorFilter`: 2 (alpha-changing vs unchanged).
pub const MATRIX_COLOR_FILTER_INTRINSIC_COMBOS: i32 = 2;

/// Exact port of `PrecompileMatrixColorFilter::isAlphaUnchanged`.
#[inline]
pub const fn matrix_color_filter_is_alpha_unchanged(desired_combination: i32) -> bool {
    desired_combination == 1
}

/// Identity 4x5 color matrix used by `PrecompileMatrixColorFilter::addToKey`.
pub const MATRIX_COLOR_FILTER_IDENTITY: [f32; 20] = [
    1.0, 0.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 0.0, 1.0, 0.0,
];

/// Decompose a combination index for `PrecompileColorSpaceXformColorFilter`.
///
/// Mirrors:
/// - `srcCombination = desired % numSrc`
/// - `dstCombination = desired / numSrc`
#[inline]
pub const fn decompose_color_space_xform(
    desired_combination: i32,
    num_src: i32,
) -> (i32, i32) {
    let src = desired_combination % num_src;
    let dst = desired_combination / num_src;
    (src, dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_decomposition_matches_upstream() {
        let (inner, outer) = decompose_compose_color_filter(0, 3, 2);
        assert_eq!((inner, outer), (0, 0));
        let (inner, outer) = decompose_compose_color_filter(2, 3, 2);
        assert_eq!((inner, outer), (0, 2));
        let (inner, outer) = decompose_compose_color_filter(3, 3, 2);
        assert_eq!((inner, outer), (1, 0));
        let (inner, outer) = decompose_compose_color_filter(5, 3, 2);
        assert_eq!((inner, outer), (1, 2));
    }

    #[test]
    fn blend_mode_cf_alpha_unchanged() {
        assert!(blend_mode_color_filter_is_alpha_unchanged(BlendMode::Dst));
        assert!(blend_mode_color_filter_is_alpha_unchanged(BlendMode::SrcATop));
        assert!(!blend_mode_color_filter_is_alpha_unchanged(BlendMode::SrcOver));
        assert!(!blend_mode_color_filter_is_alpha_unchanged(BlendMode::Src));
    }

    #[test]
    fn matrix_and_xform_helpers() {
        assert!(!matrix_color_filter_is_alpha_unchanged(0));
        assert!(matrix_color_filter_is_alpha_unchanged(1));
        assert_eq!(decompose_color_space_xform(0, 3), (0, 0));
        assert_eq!(decompose_color_space_xform(4, 3), (1, 1));
        assert!(is_option_list_empty(&[]));
        assert!(is_option_list_empty(&[false, false]));
        assert!(!is_option_list_empty(&[false, true]));
    }
}
