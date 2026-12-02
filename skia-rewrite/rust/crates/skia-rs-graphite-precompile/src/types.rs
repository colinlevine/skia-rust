//! Shared types, enum mirrors, bitflags, and combinatorial helpers for
//! Phase 4B Module P4.21 (`skia-rs-graphite-precompile`).

use skia_rs_color::blend_mode::{
    as_coeff, BlendMode as ColorBlendMode, BlendModeCoeff,
};
use skia_rs_gpu_shared::blend::BlendMode;

/// Convert `skia_rs_gpu_shared::blend::BlendMode` to `skia_rs_color::blend_mode::BlendMode`.
#[inline]
pub const fn to_color_blend_mode(mode: BlendMode) -> Option<ColorBlendMode> {
    ColorBlendMode::from_i32(mode as i32)
}

/// Exact port of `SkBlendMode_AsCoeff` operating on `skia_rs_gpu_shared::blend::BlendMode`.
#[inline]
pub const fn blend_mode_as_coeff(mode: BlendMode) -> Option<(BlendModeCoeff, BlendModeCoeff)> {
    match to_color_blend_mode(mode) {
        Some(cm) => as_coeff(cm),
        None => None,
    }
}

/// Mirror of `skgpu::graphite::DrawTypeFlags` (`uint16_t`) plus `InternalDrawTypeFlags`.
pub mod draw_type_flags {
    pub const NONE: u16 = 0;
    pub const BITMAP_TEXT_MASK: u16 = 1 << 0;
    pub const BITMAP_TEXT_LCD: u16 = 1 << 1;
    pub const BITMAP_TEXT_COLOR: u16 = 1 << 2;
    pub const SDF_TEXT: u16 = 1 << 3;
    pub const SDF_TEXT_LCD: u16 = 1 << 4;
    pub const DRAW_VERTICES: u16 = 1 << 5;
    pub const CIRCULAR_ARC: u16 = 1 << 6;
    pub const ANALYTIC_RRECT: u16 = 1 << 7;
    pub const PER_EDGE_AA_QUAD: u16 = 1 << 8;
    pub const NON_AA_FILL_RECT: u16 = 1 << 9;
    pub const SIMPLE_SHAPE: u16 = ANALYTIC_RRECT | PER_EDGE_AA_QUAD | NON_AA_FILL_RECT;
    pub const NON_SIMPLE_SHAPE: u16 = 1 << 10;
    pub const DROP_SHADOWS: u16 = 1 << 11;
    pub const ANALYTIC_CLIP: u16 = 1 << 12;
    pub const DRAW_MESH: u16 = 1 << 13;
    pub const SPARSE_STRIPS: u16 = 1 << 14;
    pub const LAST: u16 = SPARSE_STRIPS;
    /// `InternalDrawTypeFlags::kCoverageMask` = `DrawTypeFlags::kLast << 1` = `1 << 15`.
    pub const COVERAGE_MASK: u16 = LAST << 1;
}

/// Mirror of `skgpu::graphite::DepthStencilFlags` (`int`).
pub mod depth_stencil_flags {
    pub const NONE: i32 = 0b000;
    pub const DEPTH: i32 = 0b001;
    pub const STENCIL: i32 = 0b010;
    pub const DEPTH_STENCIL: i32 = DEPTH | STENCIL;
}

/// Mirror of `skgpu::graphite::KeyGenFlags` (`uint8_t`).
pub mod key_gen_flags {
    pub const NONE: u8 = 0x0;
    pub const DISABLE_SAMPLING_OPTIMIZATION: u8 = 0x1;
    pub const SPECIALIZE_COLOR_SPACE_XFORM: u8 = 0x2;
    pub const DISABLE_ALPHA_ONLY_IMAGE_COLORIZATION: u8 = 0x4;
    pub const PREFER_FIXED_SRC_BLEND: u8 = 0x8;
}

/// Mirror of `skgpu::graphite::Coverage` (`int32_t`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Coverage {
    None = 0,
    SingleChannel = 1,
    Lcd = 2,
}

impl Coverage {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::SingleChannel),
            2 => Some(Self::Lcd),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::LoadOp` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LoadOp {
    Load = 0,
    Clear = 1,
    Discard = 2,
}

impl LoadOp {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Load),
            1 => Some(Self::Clear),
            2 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::PrecompileBase::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PrecompileBaseType {
    Blender = 0,
    ColorFilter = 1,
    ImageFilter = 2,
    MaskFilter = 3,
    Shader = 4,
}

impl PrecompileBaseType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Blender),
            1 => Some(Self::ColorFilter),
            2 => Some(Self::ImageFilter),
            3 => Some(Self::MaskFilter),
            4 => Some(Self::Shader),
            _ => None,
        }
    }
}

/// Mirror of `SkRuntimeEffect::ChildType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeChildType {
    Shader = 0,
    ColorFilter = 1,
    Blender = 2,
}

impl RuntimeChildType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Shader),
            1 => Some(Self::ColorFilter),
            2 => Some(Self::Blender),
            _ => None,
        }
    }

    /// Exact port of `to_precompile_type(SkRuntimeEffect::ChildType)`.
    #[inline]
    pub const fn to_precompile_type(self) -> PrecompileBaseType {
        match self {
            Self::Shader => PrecompileBaseType::Shader,
            Self::ColorFilter => PrecompileBaseType::ColorFilter,
            Self::Blender => PrecompileBaseType::Blender,
        }
    }
}

/// Mirror of `SkTileMode`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TileMode {
    Clamp = 0,
    Repeat = 1,
    Mirror = 2,
    Decal = 3,
}

impl TileMode {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Clamp),
            1 => Some(Self::Repeat),
            2 => Some(Self::Mirror),
            3 => Some(Self::Decal),
            _ => None,
        }
    }
}

/// Mirror of `SkKnownRuntimeEffects::StableKey` values used by precompilation.
pub mod stable_key {
    pub const START: u32 = 500;
    pub const INVALID: u32 = START;
    pub const BLUR_1D_BASE: u32 = START + 1;
    pub const BLUR_1D_4: u32 = BLUR_1D_BASE;
    pub const BLUR_1D_8: u32 = BLUR_1D_BASE + 1;
    pub const BLUR_1D_12: u32 = BLUR_1D_BASE + 2;
    pub const BLUR_1D_16: u32 = BLUR_1D_BASE + 3;
    pub const BLUR_1D_20: u32 = BLUR_1D_BASE + 4;
    pub const BLUR_1D_28: u32 = BLUR_1D_BASE + 5;
    pub const BLUR_2D_BASE: u32 = BLUR_1D_28 + 1;
    pub const BLUR_2D_4: u32 = BLUR_2D_BASE;
    pub const BLUR_2D_8: u32 = BLUR_2D_BASE + 1;
    pub const BLUR_2D_12: u32 = BLUR_2D_BASE + 2;
    pub const BLUR_2D_16: u32 = BLUR_2D_BASE + 3;
    pub const BLUR_2D_20: u32 = BLUR_2D_BASE + 4;
    pub const BLUR_2D_28: u32 = BLUR_2D_BASE + 5;
    pub const BLEND: u32 = BLUR_2D_28 + 1;
    pub const DECAL: u32 = BLEND + 1;
    pub const DISPLACEMENT: u32 = DECAL + 1;
    pub const LIGHTING: u32 = DISPLACEMENT + 1;
    pub const LINEAR_MORPHOLOGY: u32 = LIGHTING + 1;
    pub const MAGNIFIER: u32 = LINEAR_MORPHOLOGY + 1;
    pub const MATRIX_CONV_UNIFORMS: u32 = MAGNIFIER + 1;
    pub const MATRIX_CONV_TEX_SM: u32 = MATRIX_CONV_UNIFORMS + 1;
    pub const MATRIX_CONV_TEX_LG: u32 = MATRIX_CONV_TEX_SM + 1;
    pub const NORMAL: u32 = MATRIX_CONV_TEX_LG + 1;
    pub const SPARSE_MORPHOLOGY: u32 = NORMAL + 1;
    pub const ARITHMETIC: u32 = SPARSE_MORPHOLOGY + 1;
    pub const HIGH_CONTRAST: u32 = ARITHMETIC + 1;
    pub const LERP: u32 = HIGH_CONTRAST + 1;
    pub const LUMA: u32 = LERP + 1;
    pub const OVERDRAW: u32 = LUMA + 1;
}

/// Mirror of `PrecompileShaders::ImageShaderFlags` (`uint16_t`).
pub mod image_shader_flags {
    pub const NONE: u16 = 0;
    pub const CUBIC_SAMPLING: u16 = 1 << 1;
    pub const INCLUDE_ALPHA_ONLY: u16 = 1 << 2;
    pub const ALL: u16 = CUBIC_SAMPLING | INCLUDE_ALPHA_ONLY;
    pub const EXCLUDE_CUBIC: u16 = INCLUDE_ALPHA_ONLY;
    pub const NO_ALPHA_NO_CUBIC: u16 = NONE;
}

/// Mirror of `PrecompileShaders::YUVImageShaderFlags` (`uint16_t`).
pub mod yuv_image_shader_flags {
    pub const NONE: u16 = 0;
    pub const HARDWARE_SAMPLING_NO_SWIZZLE: u16 = 1 << 1;
    pub const HARDWARE_SAMPLING: u16 = 1 << 2;
    pub const SHADER_BASED_SAMPLING: u16 = 1 << 3;
    pub const CUBIC_SAMPLING: u16 = 1 << 4;
    pub const EXCLUDE_CUBIC: u16 =
        HARDWARE_SAMPLING_NO_SWIZZLE | HARDWARE_SAMPLING | SHADER_BASED_SAMPLING;
    pub const NO_CUBIC_NO_NON_SWIZZLED_HW: u16 =
        HARDWARE_SAMPLING_NO_SWIZZLE | SHADER_BASED_SAMPLING;
}

/// Mirror of `PrecompileShaders::GradientShaderFlags` (`uint16_t`).
pub mod gradient_shader_flags {
    pub const NONE: u16 = 0;
    pub const SMALL: u16 = 1 << 1;
    pub const MEDIUM: u16 = 1 << 2;
    pub const LARGE: u16 = 1 << 3;
    pub const ALL: u16 = SMALL | MEDIUM | LARGE;
    pub const NO_LARGE: u16 = SMALL | MEDIUM;
}

/// Mirror of `PrecompileLocalMatrixShader::Flags`.
pub mod local_matrix_flags {
    pub const NONE: u32 = 0b00;
    pub const IS_PERSPECTIVE: u32 = 0b01;
    pub const INCLUDE_WITHOUT_VARIANT: u32 = 0b10;
}

/// Exact port of `PrecompileBase::SelectOption` index math.
///
/// Given a slice of option combination counts (where a `nullptr` option contributes `1`),
/// finds the `(option_index, child_combination)` corresponding to `desired_option`.
/// Returns `None` if `desired_option` is negative or out of bounds.
pub fn select_option_index(option_combo_counts: &[i32], mut desired_option: i32) -> Option<(usize, i32)> {
    if desired_option < 0 {
        return None;
    }
    for (idx, &count) in option_combo_counts.iter().enumerate() {
        if desired_option < count {
            return Some((idx, desired_option));
        }
        desired_option -= count;
    }
    None
}

/// Sum combination counts across a slice of options.
#[inline]
pub fn sum_option_combos(option_combo_counts: &[i32]) -> i32 {
    option_combo_counts.iter().copied().sum()
}

/// Sum combination counts, returning `1` when the sum is `0` (used by `PaintOptions`).
#[inline]
pub fn sum_option_combos_or_one(option_combo_counts: &[i32]) -> i32 {
    let total = sum_option_combos(option_combo_counts);
    if total != 0 { total } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_option_index_matches_upstream() {
        assert_eq!(select_option_index(&[], 0), None);
        assert_eq!(select_option_index(&[3, 1, 5], 0), Some((0, 0)));
        assert_eq!(select_option_index(&[3, 1, 5], 2), Some((0, 2)));
        assert_eq!(select_option_index(&[3, 1, 5], 3), Some((1, 0)));
        assert_eq!(select_option_index(&[3, 1, 5], 4), Some((2, 0)));
        assert_eq!(select_option_index(&[3, 1, 5], 8), Some((2, 4)));
        assert_eq!(select_option_index(&[3, 1, 5], 9), None);
        assert_eq!(select_option_index(&[3, 1, 5], -1), None);
    }

    #[test]
    fn runtime_child_type_mapping() {
        assert_eq!(
            RuntimeChildType::Shader.to_precompile_type(),
            PrecompileBaseType::Shader
        );
        assert_eq!(
            RuntimeChildType::ColorFilter.to_precompile_type(),
            PrecompileBaseType::ColorFilter
        );
        assert_eq!(
            RuntimeChildType::Blender.to_precompile_type(),
            PrecompileBaseType::Blender
        );
    }

    #[test]
    fn stable_key_values_match_skia() {
        assert_eq!(stable_key::INVALID, 500);
        assert_eq!(stable_key::BLUR_1D_4, 501);
        assert_eq!(stable_key::BLUR_1D_28, 506);
        assert_eq!(stable_key::BLUR_2D_4, 507);
        assert_eq!(stable_key::BLUR_2D_28, 512);
        assert_eq!(stable_key::BLEND, 513);
        assert_eq!(stable_key::DISPLACEMENT, 515);
        assert_eq!(stable_key::LIGHTING, 516);
        assert_eq!(stable_key::LINEAR_MORPHOLOGY, 517);
        assert_eq!(stable_key::MATRIX_CONV_UNIFORMS, 519);
        assert_eq!(stable_key::MATRIX_CONV_TEX_SM, 520);
        assert_eq!(stable_key::MATRIX_CONV_TEX_LG, 521);
        assert_eq!(stable_key::NORMAL, 522);
        assert_eq!(stable_key::SPARSE_MORPHOLOGY, 523);
        assert_eq!(stable_key::ARITHMETIC, 524);
        assert_eq!(stable_key::HIGH_CONTRAST, 525);
        assert_eq!(stable_key::LERP, 526);
        assert_eq!(stable_key::LUMA, 527);
        assert_eq!(stable_key::OVERDRAW, 528);
    }
}
