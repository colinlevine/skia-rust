//! Safe Rust port of `src/gpu/graphite/precompile/PaintOption.cpp`.

use skia_rs_color::image_info::ColorType;
use skia_rs_gpu_shared::blend::BlendMode;

use crate::types::{key_gen_flags, Coverage};

/// Result of normalizing `PaintOption`'s constructor fields.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NormalizedPaintOptionFlags {
    pub replace_final_blender_with_src: bool,
    pub opaque_paint_color: bool,
    pub keep_shader: bool,
    pub keep_color_filter: bool,
    pub has_primitive_blender: bool,
    pub dither: bool,
}

/// Exact port of the constructor normalization in `PaintOption::PaintOption`.
pub const fn normalize_paint_option(
    opaque_paint_color: bool,
    final_blender_is_clear: bool,
    has_shader: bool,
    shader_is_constant: bool,
    has_color_filter: bool,
    has_primitive_blender: bool,
    dither: bool,
) -> NormalizedPaintOptionFlags {
    if final_blender_is_clear {
        // Convert all kClear final blends to kSrc + SolidColor(transparent), all other paint
        // effects can be discarded (we have to keep the analytic clip and clip shader, though).
        NormalizedPaintOptionFlags {
            replace_final_blender_with_src: true,
            opaque_paint_color: false,
            keep_shader: false,
            keep_color_filter: false,
            has_primitive_blender: false,
            dither: false,
        }
    } else if !has_primitive_blender {
        let keep_shader = has_shader && !shader_is_constant;
        let keep_color_filter = if !keep_shader { false } else { has_color_filter };
        NormalizedPaintOptionFlags {
            replace_final_blender_with_src: false,
            opaque_paint_color,
            keep_shader,
            keep_color_filter,
            has_primitive_blender: false,
            dither,
        }
    } else {
        NormalizedPaintOptionFlags {
            replace_final_blender_with_src: false,
            opaque_paint_color,
            keep_shader: has_shader,
            keep_color_filter: has_color_filter,
            has_primitive_blender: true,
            dither,
        }
    }
}

/// Exact port of `PaintOption::shouldDither(SkColorType dstCT)`.
#[inline]
pub const fn should_dither(
    dither_flag: bool,
    dst_color_type: ColorType,
    has_shader: bool,
    shader_is_constant: bool,
) -> bool {
    if !dither_flag {
        return false;
    }
    match dst_color_type {
        ColorType::Unknown => false,
        ColorType::Rgb565 | ColorType::Argb4444 => true,
        _ => has_shader && !shader_is_constant,
    }
}

/// Strategy for `PaintOption::handlePrimitiveColor`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrimitiveColorMode {
    /// No primitive blender: emit paint color directly.
    DirectPaintColor = 0,
    /// `fSkipColorXform && fPrimitiveBlendMode == kDst`: emit primitive color directly, non-opaque.
    DirectPrimitiveColor = 1,
    /// Full `Blend(primitiveBlendMode, src=paintColor, dst=primitiveColor)`.
    BlendPrimitiveColor = 2,
}

/// Decide primitive color emission strategy.
#[inline]
pub const fn decide_primitive_color_mode(
    has_primitive_blender: bool,
    skip_color_xform: bool,
    primitive_blend_mode: BlendMode,
) -> PrimitiveColorMode {
    if !has_primitive_blender {
        PrimitiveColorMode::DirectPaintColor
    } else if skip_color_xform && matches!(primitive_blend_mode, BlendMode::Dst) {
        PrimitiveColorMode::DirectPrimitiveColor
    } else {
        PrimitiveColorMode::BlendPrimitiveColor
    }
}

/// Exact opacity result of `PaintOption::handlePrimitiveColor` after `Blend(...)`.
#[inline]
pub const fn primitive_blend_result_is_opaque(
    src_is_opaque: bool,
    primitive_blend_mode: BlendMode,
) -> bool {
    src_is_opaque && matches!(primitive_blend_mode, BlendMode::Src | BlendMode::SrcOver)
}

/// Strategy for `PaintOption::handlePaintAlpha`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PaintAlphaMode {
    /// `!fShader && !fHasPrimitiveBlender`: emit `SolidColorShaderBlock(WHITE)`.
    SolidPaintColor = 0,
    /// `!fOpaquePaintColor`: wrap primitive color with `Blend(kSrcIn, src, AlphaOnlyPaintColor)`.
    BlendAlphaOnly = 1,
    /// Opaque paint color with shader or primitive blender: emit primitive color directly.
    PassThrough = 2,
}

#[inline]
pub const fn decide_paint_alpha_mode(
    has_shader: bool,
    has_primitive_blender: bool,
    opaque_paint_color: bool,
) -> PaintAlphaMode {
    if !has_shader && !has_primitive_blender {
        PaintAlphaMode::SolidPaintColor
    } else if !opaque_paint_color {
        PaintAlphaMode::BlendAlphaOnly
    } else {
        PaintAlphaMode::PassThrough
    }
}

/// Effective coverage & final blend decision in `PaintOption::toKey`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FinalBlendDecision {
    pub effective_coverage: Coverage,
    pub optimize_src_blend: bool,
    pub final_blend_mode: BlendMode,
    pub use_fixed_blend_mode: bool,
}

/// Compute effective coverage for hardware blending capability query.
#[inline]
pub const fn compute_effective_coverage(
    renderer_coverage: Coverage,
    has_clip_shader: bool,
    analytic_clip: bool,
) -> Coverage {
    let has_analytic_clip = has_clip_shader || analytic_clip;
    if matches!(renderer_coverage, Coverage::None) && has_analytic_clip {
        Coverage::SingleChannel
    } else {
        renderer_coverage
    }
}

/// Exact port of the final blend mode decision in `PaintOption::toKey`.
///
/// `can_use_hw_blending` is the result of
/// `CanUseHardwareBlending(caps, targetFormat, initial_blend_mode, effective_coverage)`.
pub const fn resolve_final_blend(
    initial_blend_mode: BlendMode,
    is_opaque: bool,
    renderer_coverage: Coverage,
    has_clip_shader: bool,
    analytic_clip: bool,
    key_gen_flags_bits: u8,
    can_use_hw_blending: bool,
) -> FinalBlendDecision {
    let has_analytic_clip = has_clip_shader || analytic_clip;
    let effective_coverage =
        compute_effective_coverage(renderer_coverage, has_clip_shader, analytic_clip);

    let optimize_src_blend = !has_analytic_clip
        && matches!(initial_blend_mode, BlendMode::Src | BlendMode::SrcOver)
        && (key_gen_flags_bits & key_gen_flags::PREFER_FIXED_SRC_BLEND) != 0;

    let dst_read_req = !can_use_hw_blending;

    let mut final_blend_mode = initial_blend_mode;
    if matches!(final_blend_mode, BlendMode::SrcOver) && is_opaque {
        let dst_usage_none = !has_analytic_clip && matches!(renderer_coverage, Coverage::None);
        if dst_usage_none && optimize_src_blend {
            final_blend_mode = BlendMode::Src;
        }
    }

    let use_fixed_blend_mode =
        !dst_read_req || (matches!(final_blend_mode, BlendMode::Src) && optimize_src_blend);

    FinalBlendDecision {
        effective_coverage,
        optimize_src_blend,
        final_blend_mode,
        use_fixed_blend_mode,
    }
}

/// Strategy for `PaintOption::handleClipping`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipMode {
    None = 0,
    AnalyticOnly = 1,
    ClipShaderOnly = 2,
    AnalyticAndClipShader = 3,
}

#[inline]
pub const fn decide_clip_mode(analytic_clip: bool, has_clip_shader: bool) -> ClipMode {
    match (analytic_clip, has_clip_shader) {
        (false, false) => ClipMode::None,
        (true, false) => ClipMode::AnalyticOnly,
        (false, true) => ClipMode::ClipShaderOnly,
        (true, true) => ClipMode::AnalyticAndClipShader,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_clear_strips_paint_effects() {
        let n = normalize_paint_option(true, true, true, false, true, true, true);
        assert!(n.replace_final_blender_with_src);
        assert!(!n.opaque_paint_color);
        assert!(!n.keep_shader);
        assert!(!n.keep_color_filter);
        assert!(!n.has_primitive_blender);
        assert!(!n.dither);
    }

    #[test]
    fn normalize_constant_shader_strips_shader_and_cf_without_prim_blender() {
        let n = normalize_paint_option(true, false, true, true, true, false, true);
        assert!(!n.replace_final_blender_with_src);
        assert!(!n.keep_shader);
        assert!(!n.keep_color_filter);

        // With primitive blender, constant shader and color filter are preserved.
        let n_prim = normalize_paint_option(true, false, true, true, true, true, true);
        assert!(n_prim.keep_shader);
        assert!(n_prim.keep_color_filter);
    }

    #[test]
    fn dither_rules_match_upstream() {
        assert!(!should_dither(false, ColorType::Rgb565, true, false));
        assert!(!should_dither(true, ColorType::Unknown, true, false));
        assert!(should_dither(true, ColorType::Rgb565, false, false));
        assert!(should_dither(true, ColorType::Argb4444, true, true));
        assert!(!should_dither(true, ColorType::Rgba8888, false, false));
        assert!(!should_dither(true, ColorType::Rgba8888, true, true));
        assert!(should_dither(true, ColorType::Rgba8888, true, false));
    }

    #[test]
    fn resolve_final_blend_converts_opaque_src_over_to_src() {
        let d = resolve_final_blend(
            BlendMode::SrcOver,
            true,
            Coverage::None,
            false,
            false,
            key_gen_flags::PREFER_FIXED_SRC_BLEND,
            true,
        );
        assert_eq!(d.effective_coverage, Coverage::None);
        assert!(d.optimize_src_blend);
        assert_eq!(d.final_blend_mode, BlendMode::Src);
        assert!(d.use_fixed_blend_mode);

        // With analytic clip, coverage becomes SingleChannel and kSrcOver is NOT converted.
        let d_clip = resolve_final_blend(
            BlendMode::SrcOver,
            true,
            Coverage::None,
            false,
            true,
            key_gen_flags::PREFER_FIXED_SRC_BLEND,
            true,
        );
        assert_eq!(d_clip.effective_coverage, Coverage::SingleChannel);
        assert!(!d_clip.optimize_src_blend);
        assert_eq!(d_clip.final_blend_mode, BlendMode::SrcOver);
        assert!(d_clip.use_fixed_blend_mode);
    }
}
