//! Safe Rust port of `src/gpu/graphite/PaintParams.cpp`.
//!
//! Encapsulates all algorithmic decision logic for `PaintParams` & `ShadingParams`:
//! - Dither eligibility (`should_dither`)
//! - Base `DstUsage` calculation (`get_dst_usage`)
//! - Final blend mode / opacity / `DstUsage` resolution in `ShadingParams::toKey`
//! - Primitive blend opacity analysis
//! - `optimizeForOpacity` block-replacement eligibility.

use skia_rs_color::image_info::ColorType;
use skia_rs_gpu_shared::blend::BlendMode;

use crate::types::{dst_usage, key_gen_flags, BuiltInCodeSnippetID, Coverage};

/// Exact port of `should_dither(const PaintParams&, SkColorType)` in `PaintParams.cpp`.
pub const fn should_dither(
    paint_dither: bool,
    dst_color_type: ColorType,
    has_image_shader: bool,
    has_shader: bool,
    shader_is_constant: bool,
) -> bool {
    if !paint_dither {
        return false;
    }
    if matches!(dst_color_type, ColorType::Unknown) {
        return false;
    }
    if matches!(dst_color_type, ColorType::Rgb565 | ColorType::Argb4444) {
        return true;
    }
    has_image_shader || (has_shader && !shader_is_constant)
}

/// Exact port of `get_dst_usage` in `PaintParams.cpp`.
///
/// `can_use_hw_blending` is the result of `CanUseHardwareBlending(caps, targetFormat,
/// finalBlendMode, effectiveCoverage)` (where `effectiveCoverage` is `SingleChannel` if
/// `renderer_coverage == Coverage::None && has_analytic_clip`, else `renderer_coverage`).
pub const fn effective_coverage_for_dst_usage(
    renderer_coverage: Coverage,
    has_analytic_clip: bool,
) -> Coverage {
    if matches!(renderer_coverage, Coverage::None) && has_analytic_clip {
        Coverage::SingleChannel
    } else {
        renderer_coverage
    }
}

pub const fn get_dst_usage(
    has_final_blender: bool,
    final_blend_mode: BlendMode,
    renderer_coverage: Coverage,
    has_analytic_clip: bool,
    can_use_hw_blending: bool,
) -> u8 {
    let mut usage = dst_usage::DEPENDS_ON_DST;
    if has_final_blender {
        usage |= dst_usage::DST_READ_REQUIRED;
    } else {
        if !can_use_hw_blending {
            usage |= dst_usage::DST_READ_REQUIRED;
        }
        if (final_blend_mode as i32) > BlendMode::LAST_COEFF_MODE {
            usage |= dst_usage::ADVANCED_BLEND;
        }
        if !has_analytic_clip
            && matches!(final_blend_mode, BlendMode::Src | BlendMode::SrcOver)
        {
            if !matches!(renderer_coverage, Coverage::None) {
                usage |= dst_usage::DST_ONLY_USED_BY_RENDERER;
            } else {
                usage = dst_usage::NONE;
            }
        }
    }
    usage
}

/// Output of `finalize_blend_and_dst_usage` inside `ShadingParams::toKey`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FinalBlendDecision {
    pub final_blend_mode: BlendMode,
    pub dst_usage: u8,
    pub use_fixed_blend_block: bool,
}

/// Exact port of the `finalBlendMode` & `dstUsage` resolution logic in `ShadingParams::toKey`
/// when `fPaint.finalBlender()` is null.
pub const fn finalize_blend_and_dst_usage(
    mut final_blend_mode: BlendMode,
    base_dst_usage: u8,
    is_opaque: bool,
    key_gen_flags_val: u8,
) -> FinalBlendDecision {
    let mut usage = base_dst_usage;
    let optimize_src_blend = (usage == dst_usage::NONE
        || (usage & dst_usage::DST_ONLY_USED_BY_RENDERER) != 0)
        && (key_gen_flags_val & key_gen_flags::PREFER_FIXED_SRC_BLEND) != 0;

    if matches!(final_blend_mode, BlendMode::SrcOver) {
        if is_opaque {
            if usage == dst_usage::NONE && optimize_src_blend {
                final_blend_mode = BlendMode::Src;
            } else {
                usage |= dst_usage::DEPENDS_ON_DST;
            }
        } else {
            usage &= !dst_usage::DST_ONLY_USED_BY_RENDERER;
            usage |= dst_usage::DEPENDS_ON_DST;
        }
    }

    let use_fixed_blend_block = (usage & dst_usage::DST_READ_REQUIRED) == 0
        || (matches!(final_blend_mode, BlendMode::Src) && optimize_src_blend);

    FinalBlendDecision {
        final_blend_mode,
        dst_usage: usage,
        use_fixed_blend_block,
    }
}

/// Exact port of primitive blend opacity logic in `ShadingParams::handlePrimitiveColor`.
pub const fn primitive_blend_is_opaque(
    prim_blend: Option<BlendMode>,
    src_is_opaque: bool,
) -> bool {
    if !src_is_opaque {
        return false;
    }
    match prim_blend {
        Some(BlendMode::Src) | Some(BlendMode::SrcOver) => true,
        _ => false,
    }
}

/// Checks whether `optimizeForOpacity` can skip dictionary lookup because the last block was
/// already `kFixedBlend_Src`.
pub const fn optimize_for_opacity_already_src(old_last_snippet: BuiltInCodeSnippetID) -> bool {
    matches!(old_last_snippet, BuiltInCodeSnippetID::FixedBlendSrc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dither_rules() {
        assert!(!should_dither(false, ColorType::Rgb565, true, true, false));
        assert!(!should_dither(true, ColorType::Unknown, true, true, false));
        assert!(should_dither(true, ColorType::Rgb565, false, false, true));
        assert!(should_dither(true, ColorType::Argb4444, false, false, true));
        assert!(!should_dither(true, ColorType::Rgba8888, false, false, false));
        assert!(!should_dither(true, ColorType::Rgba8888, false, true, true));
        assert!(should_dither(true, ColorType::Rgba8888, false, true, false));
        assert!(should_dither(true, ColorType::Rgba8888, true, false, false));
    }

    #[test]
    fn dst_usage_and_src_over_optimization() {
        let base = get_dst_usage(false, BlendMode::SrcOver, Coverage::None, false, true);
        assert_eq!(base, dst_usage::NONE);

        // Opaque + kPreferFixedSrcBlend -> reduces to kSrc with DstUsage::kNone
        let dec = finalize_blend_and_dst_usage(
            BlendMode::SrcOver,
            base,
            true,
            key_gen_flags::PREFER_FIXED_SRC_BLEND,
        );
        assert_eq!(dec.final_blend_mode, BlendMode::Src);
        assert_eq!(dec.dst_usage, dst_usage::NONE);
        assert!(dec.use_fixed_blend_block);

        // Non-opaque -> restores kDependsOnDst and clears kDstOnlyUsedByRenderer
        let base_cov =
            get_dst_usage(false, BlendMode::SrcOver, Coverage::SingleChannel, false, true);
        assert_eq!(
            base_cov,
            dst_usage::DEPENDS_ON_DST | dst_usage::DST_ONLY_USED_BY_RENDERER
        );
        let dec_alpha = finalize_blend_and_dst_usage(
            BlendMode::SrcOver,
            base_cov,
            false,
            key_gen_flags::PREFER_FIXED_SRC_BLEND,
        );
        assert_eq!(dec_alpha.final_blend_mode, BlendMode::SrcOver);
        assert_eq!(dec_alpha.dst_usage, dst_usage::DEPENDS_ON_DST);
        assert!(dec_alpha.use_fixed_blend_block);
    }
}
