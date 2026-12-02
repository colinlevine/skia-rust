//! Safe Rust port of `src/gpu/graphite/precompile/PrecompileShader.cpp`.

use skia_rs_color::blend_mode::BlendModeCoeff;
use skia_rs_gpu_shared::blend::BlendMode;

use crate::types::{
    blend_mode_as_coeff, gradient_shader_flags, image_shader_flags, local_matrix_flags, stable_key,
    yuv_image_shader_flags, TileMode,
};

// ============================================================================
// PrecompileColorShader
// ============================================================================

pub const COLOR_SHADER_INTRINSIC_COMBOS: i32 = 2;

#[inline]
pub const fn color_shader_is_opaque(desired_combination: i32) -> bool {
    desired_combination == 1
}

// ============================================================================
// PrecompileBlendShader
// ============================================================================

/// Decomposed child indices for `PrecompileBlendShader`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BlendShaderChildCombos {
    pub dst_combo: i32,
    pub src_combo: i32,
    pub blend_combo: i32,
}

/// Exact port of `PrecompileBlendShader::getChildCombinations`.
#[inline]
pub const fn decompose_blend_shader(
    desired_combination: i32,
    num_dst_combos: i32,
    num_src_combos: i32,
) -> BlendShaderChildCombos {
    let dst_combo = desired_combination % num_dst_combos;
    let remaining = desired_combination / num_dst_combos;
    let src_combo = remaining % num_src_combos;
    let blend_combo = remaining / num_src_combos;
    BlendShaderChildCombos {
        dst_combo,
        src_combo,
        blend_combo,
    }
}

#[inline]
const fn blend_coeff_is_opaque(
    coeff: BlendModeCoeff,
    src_is_opaque: bool,
    dst_is_opaque: bool,
) -> bool {
    let src_alpha = matches!(coeff, BlendModeCoeff::SA | BlendModeCoeff::SC);
    let dst_alpha = matches!(coeff, BlendModeCoeff::DA | BlendModeCoeff::DC);
    matches!(coeff, BlendModeCoeff::One)
        || (src_alpha && src_is_opaque)
        || (dst_alpha && dst_is_opaque)
}

/// Exact port of the blend-mode branch of `PrecompileBlendShader::isOpaque`.
///
/// Mirrors `SkBlendShader::isOpaque()`.
pub const fn blend_shader_mode_is_opaque(
    mode: BlendMode,
    src_is_opaque: bool,
    dst_is_opaque: bool,
) -> bool {
    let Some((src_coeff, dst_coeff)) = blend_mode_as_coeff(mode) else {
        return false;
    };
    (src_is_opaque && blend_coeff_is_opaque(src_coeff, src_is_opaque, dst_is_opaque))
        || (dst_is_opaque && blend_coeff_is_opaque(dst_coeff, src_is_opaque, dst_is_opaque))
}

// ============================================================================
// PrecompileImageShader
// ============================================================================

pub const IMAGE_EXTRA_SAMPLING_TILING_COMBOS: i32 = 2;
pub const IMAGE_COMBO_HW_TILED: i32 = 0;
pub const IMAGE_COMBO_CUBIC_SAMPLED: i32 = 1;

/// Which default `SkColorInfo` list `PrecompileImageShader` selects when client `colorInfos` is empty.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ImageDefaultColorInfoSet {
    /// Client provided explicit `colorInfos`.
    ClientProvided = 0,
    /// `RawImageDefaultColorInfos()` (Premul + AlphaOnly).
    RawDefault = 1,
    /// `DefaultColorInfos()` (Premul + SRGB + General + AlphaOnly).
    AllDefault = 2,
    /// `NonAlphaOnlyDefaultColorInfos()` (Premul + SRGB + General).
    NonAlphaOnlyDefault = 3,
}

#[inline]
pub const fn image_extra_sampling_tiling_combos(flags: u16) -> i32 {
    if (flags & image_shader_flags::CUBIC_SAMPLING) != 0 {
        IMAGE_EXTRA_SAMPLING_TILING_COMBOS
    } else {
        1
    }
}

#[inline]
pub const fn select_image_default_color_infos(
    has_client_color_infos: bool,
    raw: bool,
    flags: u16,
) -> ImageDefaultColorInfoSet {
    if has_client_color_infos {
        ImageDefaultColorInfoSet::ClientProvided
    } else if raw {
        ImageDefaultColorInfoSet::RawDefault
    } else if (flags & image_shader_flags::INCLUDE_ALPHA_ONLY) != 0 {
        ImageDefaultColorInfoSet::AllDefault
    } else {
        ImageDefaultColorInfoSet::NonAlphaOnlyDefault
    }
}

/// Mask off `kCubicSampling` for `PrecompileShaders::RawImage`.
#[inline]
pub const fn raw_image_effective_flags(flags: u16) -> u16 {
    flags & !image_shader_flags::CUBIC_SAMPLING
}

#[inline]
pub const fn image_shader_num_intrinsic_combos(
    num_color_infos: i32,
    num_tile_modes: i32,
    num_extra_sampling_tiling_combos: i32,
) -> i32 {
    num_color_infos * (num_tile_modes + num_extra_sampling_tiling_combos)
}

/// Decoded image shader combination parameters.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ImageShaderComboParams {
    pub color_info_index: i32,
    pub tile_mode: TileMode,
    pub hw_tiled: bool,
    pub cubic_sampled: bool,
}

/// Exact port of `PrecompileImageShader::addToKey` & `isOpaque` combination decomposition.
pub fn decompose_image_shader(
    desired_combination: i32,
    tile_modes: &[TileMode],
    num_extra_sampling_tiling_combos: i32,
) -> ImageShaderComboParams {
    let num_tile_modes = tile_modes.len() as i32;
    let num_sampling_tiling_combos = num_tile_modes + num_extra_sampling_tiling_combos;
    let desired_sampling_tiling = desired_combination % num_sampling_tiling_combos;
    let color_info_index = desired_combination / num_sampling_tiling_combos;

    let tile_mode = if desired_sampling_tiling < num_tile_modes {
        tile_modes[desired_sampling_tiling as usize]
    } else {
        TileMode::Clamp
    };
    let hw_tiled = desired_sampling_tiling >= num_tile_modes
        && (desired_sampling_tiling - num_tile_modes) == IMAGE_COMBO_HW_TILED;
    let cubic_sampled = desired_sampling_tiling >= num_tile_modes
        && (desired_sampling_tiling - num_tile_modes) == IMAGE_COMBO_CUBIC_SAMPLED;

    ImageShaderComboParams {
        color_info_index,
        tile_mode,
        hw_tiled,
        cubic_sampled,
    }
}

/// Exact port of `PrecompileImageShader::isOpaque` color-info index lookup.
#[inline]
pub const fn image_shader_color_info_index(
    desired_combination: i32,
    num_tile_modes: i32,
    num_extra_sampling_tiling_combos: i32,
) -> i32 {
    let num_sampling_tiling_combos = num_tile_modes + num_extra_sampling_tiling_combos;
    desired_combination / num_sampling_tiling_combos
}

// ============================================================================
// PrecompileYUVImageShader
// ============================================================================

pub const YUV_MAX_TILING_MODES: usize = 4;

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum YuvTilingMode {
    ShaderTiled = 0,
    HwTiledNoSwizzle = 1,
    HwTiledWithSwizzle = 2,
    CubicShaderTiled = 3,
}

/// Exact port of `PrecompileYUVImageShader::setupTilingModes`.
pub const fn setup_yuv_tiling_modes(flags: u16) -> ([YuvTilingMode; YUV_MAX_TILING_MODES], usize) {
    let mut modes = [YuvTilingMode::ShaderTiled; YUV_MAX_TILING_MODES];
    let mut len = 0usize;

    if (flags & yuv_image_shader_flags::HARDWARE_SAMPLING_NO_SWIZZLE) != 0 {
        modes[len] = YuvTilingMode::HwTiledNoSwizzle;
        len += 1;
    }
    if (flags & yuv_image_shader_flags::HARDWARE_SAMPLING) != 0 {
        modes[len] = YuvTilingMode::HwTiledWithSwizzle;
        len += 1;
    }
    if (flags & yuv_image_shader_flags::SHADER_BASED_SAMPLING) != 0 {
        modes[len] = YuvTilingMode::ShaderTiled;
        len += 1;
    }
    if (flags & yuv_image_shader_flags::CUBIC_SAMPLING) != 0 {
        modes[len] = YuvTilingMode::CubicShaderTiled;
        len += 1;
    }

    (modes, len)
}

/// Decoded YUV image shader combination parameters.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct YuvShaderComboParams {
    pub tiling_mode: YuvTilingMode,
    pub color_info_index: i32,
    pub cubic_sampled: bool,
    pub tile_mode_y: TileMode,
    pub empty_subset: bool,
    pub force_channel2_swizzle: bool,
}

/// Exact port of `PrecompileYUVImageShader::addToKey` combination decomposition.
pub const fn decompose_yuv_image_shader(
    desired_combination: i32,
    tiling_modes: &[YuvTilingMode; YUV_MAX_TILING_MODES],
    num_tiling_modes: i32,
) -> YuvShaderComboParams {
    let desired_tiling = desired_combination % num_tiling_modes;
    let color_info_index = desired_combination / num_tiling_modes;
    let mode = tiling_modes[desired_tiling as usize];

    let cubic_sampled = matches!(mode, YuvTilingMode::CubicShaderTiled);
    let is_shader_tiled = matches!(mode, YuvTilingMode::ShaderTiled);
    let tile_mode_y = if is_shader_tiled {
        TileMode::Repeat
    } else {
        TileMode::Clamp
    };
    let force_channel2_swizzle = !matches!(mode, YuvTilingMode::HwTiledNoSwizzle);

    YuvShaderComboParams {
        tiling_mode: mode,
        color_info_index,
        cubic_sampled,
        tile_mode_y,
        empty_subset: is_shader_tiled,
        force_channel2_swizzle,
    }
}

// ============================================================================
// PrecompileGradientShader
// ============================================================================

pub const GRADIENT_MAX_STOP_VARIANTS: usize = 3;
/// Matches `GradientShaderBlocks::GradientData::kNumInternalStorageStops` (8).
pub const GRADIENT_NUM_INTERNAL_STORAGE_STOPS: i32 = 8;

/// Exact port of `PrecompileGradientShader::setupStopVariants`.
pub const fn setup_gradient_stop_variants(flags: u16) -> ([i32; GRADIENT_MAX_STOP_VARIANTS], usize) {
    let mut variants = [0i32; GRADIENT_MAX_STOP_VARIANTS];
    let mut len = 0usize;

    if (flags & gradient_shader_flags::SMALL) != 0 {
        variants[len] = 4;
        len += 1;
    }
    if (flags & gradient_shader_flags::MEDIUM) != 0 {
        variants[len] = 8;
        len += 1;
    }
    if (flags & gradient_shader_flags::LARGE) != 0 {
        variants[len] = GRADIENT_NUM_INTERNAL_STORAGE_STOPS + 1;
        len += 1;
    }

    (variants, len)
}

#[inline]
pub const fn gradient_num_intrinsic_combos(num_stop_variants: i32) -> i32 {
    2 * num_stop_variants
}

#[inline]
pub const fn gradient_is_opaque(desired_combination: i32, num_stop_variants: i32) -> bool {
    desired_combination < num_stop_variants
}

#[inline]
pub const fn gradient_stop_count(
    desired_combination: i32,
    stop_variants: &[i32; GRADIENT_MAX_STOP_VARIANTS],
    num_stop_variants: i32,
) -> i32 {
    let idx = (desired_combination % num_stop_variants) as usize;
    stop_variants[idx]
}

// ============================================================================
// PrecompileLocalMatrixShader
// ============================================================================

pub const LM_NUM_INTRINSIC_COMBOS: i32 = 2;
pub const LM_WITHOUT_LOCAL_MATRIX: i32 = 0;
pub const LM_WITH_LOCAL_MATRIX: i32 = 1;

#[inline]
pub const fn local_matrix_num_intrinsic_combos(flags: u32) -> i32 {
    if (flags & local_matrix_flags::INCLUDE_WITHOUT_VARIANT) == 0 {
        1
    } else {
        LM_NUM_INTRINSIC_COMBOS
    }
}

/// Returns `(with_local_matrix, desired_wrapped_combination)`.
#[inline]
pub const fn decompose_local_matrix_shader(
    desired_combination: i32,
    flags: u32,
) -> (bool, i32) {
    if (flags & local_matrix_flags::INCLUDE_WITHOUT_VARIANT) == 0 {
        (true, desired_combination)
    } else {
        let lm_combo = desired_combination % LM_NUM_INTRINSIC_COMBOS;
        let wrapped_combo = desired_combination / LM_NUM_INTRINSIC_COMBOS;
        (lm_combo == LM_WITH_LOCAL_MATRIX, wrapped_combo)
    }
}

/// Exact port of `PrecompileShader::makeWithLocalMatrix` collapsing decision
/// when `this->priv().isALocalMatrixShader()` is true.
///
/// Returns `Some(new_flags)` if a new `PrecompileLocalMatrixShader` with updated flags must
/// be created, or `None` if `this` can be returned directly.
#[inline]
pub const fn collapse_local_matrix_flags(existing_flags: u32, is_perspective: bool) -> Option<u32> {
    if is_perspective && (existing_flags & local_matrix_flags::IS_PERSPECTIVE) == 0 {
        Some(existing_flags | local_matrix_flags::IS_PERSPECTIVE)
    } else {
        None
    }
}

// ============================================================================
// PrecompileColorFilterShader & PrecompileWorkingColorSpaceShader
// ============================================================================

/// Returns `(desired_shader_combo, desired_cf_combo)`.
#[inline]
pub const fn decompose_color_filter_shader(
    desired_combination: i32,
    num_shader_combos: i32,
) -> (i32, i32) {
    (
        desired_combination % num_shader_combos,
        desired_combination / num_shader_combos,
    )
}

/// Returns `(desired_shader_combo, desired_cs_combo)`.
#[inline]
pub const fn decompose_working_color_space_shader(
    desired_combination: i32,
    num_shader_combos: i32,
) -> (i32, i32) {
    (
        desired_combination % num_shader_combos,
        desired_combination / num_shader_combos,
    )
}

// ============================================================================
// PrecompileBlurShader
// ============================================================================

/// The 12 known blur runtime effect stable keys (6 1D + 6 2D).
pub const BLUR_SHADER_STABLE_KEYS: [u32; 12] = [
    stable_key::BLUR_1D_4,
    stable_key::BLUR_1D_8,
    stable_key::BLUR_1D_12,
    stable_key::BLUR_1D_16,
    stable_key::BLUR_1D_20,
    stable_key::BLUR_1D_28,
    stable_key::BLUR_2D_4,
    stable_key::BLUR_2D_8,
    stable_key::BLUR_2D_12,
    stable_key::BLUR_2D_16,
    stable_key::BLUR_2D_20,
    stable_key::BLUR_2D_28,
];

/// Returns `(stable_key, desired_wrapped_combo)`.
#[inline]
pub const fn decompose_blur_shader(desired_combination: i32) -> (u32, i32) {
    let n = BLUR_SHADER_STABLE_KEYS.len() as i32;
    let blur_idx = (desired_combination % n) as usize;
    let wrapped_combo = desired_combination / n;
    (BLUR_SHADER_STABLE_KEYS[blur_idx], wrapped_combo)
}

// ============================================================================
// PrecompileMatrixConvolutionShader
// ============================================================================

#[inline]
pub const fn matrix_convolution_num_intrinsic_combos(num_raw_image_combos: i32) -> i32 {
    1 + 2 * num_raw_image_combos
}

/// Decoded combination for `PrecompileMatrixConvolutionShader`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MatrixConvolutionComboParams {
    pub stable_key: u32,
    pub wrapped_combo: i32,
    pub texture_combo: i32,
    pub uses_texture: bool,
}

/// Exact port of `PrecompileMatrixConvolutionShader::addToKey` combination decomposition.
pub const fn decompose_matrix_convolution_shader(
    desired_combination: i32,
    num_wrapped_combos: i32,
) -> MatrixConvolutionComboParams {
    let wrapped_combo = desired_combination % num_wrapped_combos;
    let remaining = desired_combination / num_wrapped_combos;

    if remaining == 0 {
        MatrixConvolutionComboParams {
            stable_key: stable_key::MATRIX_CONV_UNIFORMS,
            wrapped_combo,
            texture_combo: 0,
            uses_texture: false,
        }
    } else {
        let tex_keys = [stable_key::MATRIX_CONV_TEX_SM, stable_key::MATRIX_CONV_TEX_LG];
        let rem = remaining - 1;
        let stable_key = tex_keys[(rem % 2) as usize];
        let texture_combo = rem / 2;
        MatrixConvolutionComboParams {
            stable_key,
            wrapped_combo,
            texture_combo,
            uses_texture: true,
        }
    }
}

// ============================================================================
// PrecompileDisplacementShader
// ============================================================================

/// Returns `(desired_displacement_combo, desired_color_combo)`.
#[inline]
pub const fn decompose_displacement_shader(
    desired_combination: i32,
    num_displacement_combos: i32,
) -> (i32, i32) {
    (
        desired_combination % num_displacement_combos,
        desired_combination / num_displacement_combos,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_shader_opacity_rules() {
        // Matches SkBlendShader::isOpaque() conservative coeff check:
        // SrcOver (src=One, dst=ISA): true when src is opaque; false when only dst is opaque.
        assert!(blend_shader_mode_is_opaque(BlendMode::SrcOver, true, false));
        assert!(!blend_shader_mode_is_opaque(BlendMode::SrcOver, false, true));
        assert!(!blend_shader_mode_is_opaque(BlendMode::SrcOver, false, false));
        // DstOver (src=IDA, dst=One): true when dst is opaque.
        assert!(blend_shader_mode_is_opaque(BlendMode::DstOver, false, true));
        assert!(!blend_shader_mode_is_opaque(BlendMode::DstOver, true, false));
        // Clear: never opaque
        assert!(!blend_shader_mode_is_opaque(BlendMode::Clear, true, true));
        // Src: opaque iff src is opaque
        assert!(blend_shader_mode_is_opaque(BlendMode::Src, true, false));
        assert!(!blend_shader_mode_is_opaque(BlendMode::Src, false, true));
        // Modulate: srcCoeff=Zero, dstCoeff=SC -> opaque iff both src & dst opaque
        assert!(blend_shader_mode_is_opaque(BlendMode::Modulate, true, true));
        assert!(!blend_shader_mode_is_opaque(BlendMode::Modulate, true, false));
        assert!(!blend_shader_mode_is_opaque(BlendMode::Modulate, false, true));
        // Advanced modes (e.g. Multiply, Hue) -> false (SkBlendMode_AsCoeff returns false)
        assert!(!blend_shader_mode_is_opaque(BlendMode::Multiply, true, true));
        assert!(!blend_shader_mode_is_opaque(BlendMode::Hue, true, true));
    }

    #[test]
    fn image_shader_defaults_and_decomposition() {
        let all_tiles = [
            TileMode::Clamp,
            TileMode::Repeat,
            TileMode::Mirror,
            TileMode::Decal,
        ];
        // Default Image(): kAll -> 4 color infos, 4 tile modes + 2 extra = 24 combos
        let extra = image_extra_sampling_tiling_combos(image_shader_flags::ALL);
        assert_eq!(extra, 2);
        assert_eq!(image_shader_num_intrinsic_combos(4, 4, extra), 24);

        // Default RawImage(): kExcludeCubic -> 2 color infos (raw), 4 tile modes + 1 extra = 10 combos
        let raw_flags = raw_image_effective_flags(image_shader_flags::EXCLUDE_CUBIC);
        let raw_extra = image_extra_sampling_tiling_combos(raw_flags);
        assert_eq!(raw_extra, 1);
        assert_eq!(image_shader_num_intrinsic_combos(2, 4, raw_extra), 10);

        // Check tile/HW/cubic decoding for color_info 0
        let c0 = decompose_image_shader(0, &all_tiles, 2);
        assert_eq!(c0.color_info_index, 0);
        assert_eq!(c0.tile_mode, TileMode::Clamp);
        assert!(!c0.hw_tiled);
        assert!(!c0.cubic_sampled);

        let c4 = decompose_image_shader(4, &all_tiles, 2);
        assert_eq!(c4.color_info_index, 0);
        assert_eq!(c4.tile_mode, TileMode::Clamp);
        assert!(c4.hw_tiled);
        assert!(!c4.cubic_sampled);

        let c5 = decompose_image_shader(5, &all_tiles, 2);
        assert_eq!(c5.color_info_index, 0);
        assert_eq!(c5.tile_mode, TileMode::Clamp);
        assert!(!c5.hw_tiled);
        assert!(c5.cubic_sampled);

        let c7 = decompose_image_shader(7, &all_tiles, 2);
        assert_eq!(c7.color_info_index, 1);
        assert_eq!(c7.tile_mode, TileMode::Repeat);
    }

    #[test]
    fn yuv_shader_tiling_setup_and_decomposition() {
        let (modes, count) = setup_yuv_tiling_modes(yuv_image_shader_flags::EXCLUDE_CUBIC);
        assert_eq!(count, 3);
        assert_eq!(modes[0], YuvTilingMode::HwTiledNoSwizzle);
        assert_eq!(modes[1], YuvTilingMode::HwTiledWithSwizzle);
        assert_eq!(modes[2], YuvTilingMode::ShaderTiled);

        let p0 = decompose_yuv_image_shader(0, &modes, count as i32);
        assert!(!p0.force_channel2_swizzle);
        assert!(!p0.empty_subset);
        assert_eq!(p0.tile_mode_y, TileMode::Clamp);

        let p2 = decompose_yuv_image_shader(2, &modes, count as i32);
        assert!(p2.force_channel2_swizzle);
        assert!(p2.empty_subset);
        assert_eq!(p2.tile_mode_y, TileMode::Repeat);
    }

    #[test]
    fn gradient_variants_and_opacity() {
        let (stops, n) = setup_gradient_stop_variants(gradient_shader_flags::ALL);
        assert_eq!(n, 3);
        assert_eq!(stops, [4, 8, 9]);
        assert_eq!(gradient_num_intrinsic_combos(n as i32), 6);
        assert!(gradient_is_opaque(0, 3));
        assert!(gradient_is_opaque(2, 3));
        assert!(!gradient_is_opaque(3, 3));
        assert_eq!(gradient_stop_count(4, &stops, 3), 8);
    }

    #[test]
    fn local_matrix_variants_and_collapsing() {
        assert_eq!(local_matrix_num_intrinsic_combos(local_matrix_flags::NONE), 1);
        assert_eq!(
            local_matrix_num_intrinsic_combos(local_matrix_flags::INCLUDE_WITHOUT_VARIANT),
            2
        );
        assert_eq!(
            decompose_local_matrix_shader(3, local_matrix_flags::NONE),
            (true, 3)
        );
        assert_eq!(
            decompose_local_matrix_shader(0, local_matrix_flags::INCLUDE_WITHOUT_VARIANT),
            (false, 0)
        );
        assert_eq!(
            decompose_local_matrix_shader(1, local_matrix_flags::INCLUDE_WITHOUT_VARIANT),
            (true, 0)
        );
        assert_eq!(
            decompose_local_matrix_shader(5, local_matrix_flags::INCLUDE_WITHOUT_VARIANT),
            (true, 2)
        );
        assert_eq!(
            collapse_local_matrix_flags(local_matrix_flags::NONE, true),
            Some(local_matrix_flags::IS_PERSPECTIVE)
        );
        assert_eq!(
            collapse_local_matrix_flags(local_matrix_flags::IS_PERSPECTIVE, true),
            None
        );
        assert_eq!(
            collapse_local_matrix_flags(local_matrix_flags::NONE, false),
            None
        );
    }

    #[test]
    fn blur_and_matrix_conv_decomposition() {
        assert_eq!(decompose_blur_shader(0), (stable_key::BLUR_1D_4, 0));
        assert_eq!(decompose_blur_shader(11), (stable_key::BLUR_2D_28, 0));
        assert_eq!(decompose_blur_shader(12), (stable_key::BLUR_1D_4, 1));

        assert_eq!(matrix_convolution_num_intrinsic_combos(10), 21);
        let u = decompose_matrix_convolution_shader(0, 4);
        assert_eq!(u.stable_key, stable_key::MATRIX_CONV_UNIFORMS);
        assert!(!u.uses_texture);
        assert_eq!(u.wrapped_combo, 0);

        let sm = decompose_matrix_convolution_shader(5, 4);
        assert_eq!(sm.wrapped_combo, 1);
        assert_eq!(sm.stable_key, stable_key::MATRIX_CONV_TEX_SM);
        assert_eq!(sm.texture_combo, 0);
        assert!(sm.uses_texture);

        let lg = decompose_matrix_convolution_shader(10, 4);
        assert_eq!(lg.wrapped_combo, 2);
        assert_eq!(lg.stable_key, stable_key::MATRIX_CONV_TEX_LG);
        assert_eq!(lg.texture_combo, 0);
        assert!(lg.uses_texture);

        let sm1 = decompose_matrix_convolution_shader(12, 4);
        assert_eq!(sm1.wrapped_combo, 0);
        assert_eq!(sm1.stable_key, stable_key::MATRIX_CONV_TEX_SM);
        assert_eq!(sm1.texture_combo, 1);
    }
}
