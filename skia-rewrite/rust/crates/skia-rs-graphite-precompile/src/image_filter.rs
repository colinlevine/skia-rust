//! Safe Rust port of `src/gpu/graphite/precompile/PrecompileImageFilter.cpp`.

use skia_rs_gpu_shared::blend::BlendMode;

/// Simplification outcome for `PrecompileImageFilters::Blend(blender, bg, fg)`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlendImageFilterSimplification {
    /// Construct a `PrecompileBlendFilterImageFilter`.
    CreateBlendFilter = 0,
    /// `kSrc` -> return `foreground`.
    ReturnForeground = 1,
    /// `kDst` -> return `background`.
    ReturnBackground = 2,
    /// `kClear` -> return `nullptr`.
    ReturnNull = 3,
}

/// Exact port of `PrecompileImageFilters::Blend` simplification logic.
///
/// If `has_blender` is `false`, `kSrcOver` is substituted so `CreateBlendFilter` is returned.
#[inline]
pub const fn simplify_blend_image_filter(
    has_blender: bool,
    as_blend_mode: Option<BlendMode>,
) -> BlendImageFilterSimplification {
    if !has_blender {
        return BlendImageFilterSimplification::CreateBlendFilter;
    }
    match as_blend_mode {
        Some(BlendMode::Src) => BlendImageFilterSimplification::ReturnForeground,
        Some(BlendMode::Dst) => BlendImageFilterSimplification::ReturnBackground,
        Some(BlendMode::Clear) => BlendImageFilterSimplification::ReturnNull,
        _ => BlendImageFilterSimplification::CreateBlendFilter,
    }
}

/// Action for `PrecompileImageFilters::ColorFilter(colorFilter, input)`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ColorFilterImageFilterAction {
    /// Neither color filter nor collapsed input -> return `input` directly.
    ReturnInput = 0,
    /// Wrap `(colorFilter, input)` in `PrecompileColorFilterImageFilter`.
    WrapDirectly = 1,
    /// Collapse `colorFilter->makeComposed(input->isColorFilterNode())` with `input->getInput(0)`.
    ComposeWithInputCf = 2,
}

/// Exact port of `PrecompileImageFilters::ColorFilter` collapsing logic.
#[inline]
pub const fn decide_color_filter_image_filter(
    has_color_filter: bool,
    has_input: bool,
    input_is_color_filter_node: bool,
) -> ColorFilterImageFilterAction {
    if !has_color_filter {
        ColorFilterImageFilterAction::ReturnInput
    } else if has_input && input_is_color_filter_node {
        ColorFilterImageFilterAction::ComposeWithInputCf
    } else {
        ColorFilterImageFilterAction::WrapDirectly
    }
}

/// Check whether `PrecompileImageFilter::asAColorFilter()` succeeds.
///
/// Mirrors: returns the color filter node iff `isColorFilterNode()` is non-null AND
/// `getInput(0)` is null.
#[inline]
pub const fn can_treat_as_color_filter(
    has_color_filter_node: bool,
    has_input_0: bool,
) -> bool {
    has_color_filter_node && !has_input_0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_image_filter_simplifies_src_dst_clear() {
        assert_eq!(
            simplify_blend_image_filter(false, None),
            BlendImageFilterSimplification::CreateBlendFilter
        );
        assert_eq!(
            simplify_blend_image_filter(true, Some(BlendMode::Src)),
            BlendImageFilterSimplification::ReturnForeground
        );
        assert_eq!(
            simplify_blend_image_filter(true, Some(BlendMode::Dst)),
            BlendImageFilterSimplification::ReturnBackground
        );
        assert_eq!(
            simplify_blend_image_filter(true, Some(BlendMode::Clear)),
            BlendImageFilterSimplification::ReturnNull
        );
        assert_eq!(
            simplify_blend_image_filter(true, Some(BlendMode::SrcOver)),
            BlendImageFilterSimplification::CreateBlendFilter
        );
        assert_eq!(
            simplify_blend_image_filter(true, None),
            BlendImageFilterSimplification::CreateBlendFilter
        );
    }

    #[test]
    fn color_filter_image_filter_collapsing() {
        assert_eq!(
            decide_color_filter_image_filter(false, true, true),
            ColorFilterImageFilterAction::ReturnInput
        );
        assert_eq!(
            decide_color_filter_image_filter(true, true, false),
            ColorFilterImageFilterAction::WrapDirectly
        );
        assert_eq!(
            decide_color_filter_image_filter(true, true, true),
            ColorFilterImageFilterAction::ComposeWithInputCf
        );
        assert!(can_treat_as_color_filter(true, false));
        assert!(!can_treat_as_color_filter(true, true));
        assert!(!can_treat_as_color_filter(false, false));
    }
}
