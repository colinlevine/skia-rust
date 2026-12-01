//! Safe Rust implementation of `src/gpu/ganesh/vk/GrVkSampler.cpp` and
//! `src/gpu/ganesh/vk/GrVkSamplerYcbcrConversion.cpp`.
//!
//! Covers wrap/mipmap/filter translation, `VkSamplerCreateInfo` planning (including
//! anisotropy clamping and YCbCr conversion constraints), YCbCr conversion key bit-packing,
//! sampler key generation, and atomic unique ID generation.

use std::sync::atomic::{AtomicU32, Ordering};

use skia_rs_gpu_vk_shared::vk_types::{VK_FALSE, VK_FILTER_LINEAR, VK_FILTER_NEAREST, VK_TRUE};

use crate::vk_constants::{
    VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK, VK_COMPARE_OP_NEVER,
    VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER, VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
    VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT, VK_SAMPLER_ADDRESS_MODE_REPEAT,
    VK_SAMPLER_MIPMAP_MODE_LINEAR, VK_SAMPLER_MIPMAP_MODE_NEAREST,
};

/// Mirrors `GrSamplerState::WrapMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SamplerWrapMode {
    Clamp = 0,
    Repeat = 1,
    MirrorRepeat = 2,
    ClampToBorder = 3,
}

impl SamplerWrapMode {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Clamp),
            1 => Some(Self::Repeat),
            2 => Some(Self::MirrorRepeat),
            3 => Some(Self::ClampToBorder),
            _ => None,
        }
    }
}

/// Mirrors `SkMipmapMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SamplerMipmapMode {
    None = 0,
    Nearest = 1,
    Linear = 2,
}

impl SamplerMipmapMode {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Nearest),
            2 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Maps `GrSamplerState::WrapMode` to `VkSamplerAddressMode`.
#[inline]
pub const fn wrap_mode_to_vk_sampler_address(wrap_mode: SamplerWrapMode) -> u32 {
    match wrap_mode {
        SamplerWrapMode::Clamp => VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
        SamplerWrapMode::Repeat => VK_SAMPLER_ADDRESS_MODE_REPEAT,
        SamplerWrapMode::MirrorRepeat => VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT,
        SamplerWrapMode::ClampToBorder => VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER,
    }
}

/// Maps `GrSamplerState::MipmapMode` to `VkSamplerMipmapMode`.
#[inline]
pub const fn mipmap_mode_to_vk_sampler_mipmap_mode(mm: SamplerMipmapMode) -> u32 {
    match mm {
        SamplerMipmapMode::None => VK_SAMPLER_MIPMAP_MODE_LINEAR,
        SamplerMipmapMode::Nearest => VK_SAMPLER_MIPMAP_MODE_NEAREST,
        SamplerMipmapMode::Linear => VK_SAMPLER_MIPMAP_MODE_LINEAR,
    }
}

/// Maps `SkFilterMode` (`0 = Nearest`, `1 = Linear`) to `VkFilter`.
#[inline]
pub const fn filter_mode_to_vk_filter(filter_mode: u32) -> u32 {
    match filter_mode {
        0 => VK_FILTER_NEAREST,
        _ => VK_FILTER_LINEAR,
    }
}

/// Planned scalar fields for `VkSamplerCreateInfo`, matching `GrVkSampler::Create`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct VkSamplerCreatePlan {
    pub mag_filter: u32,
    pub min_filter: u32,
    pub mipmap_mode: u32,
    pub address_mode_u: u32,
    pub address_mode_v: u32,
    pub address_mode_w: u32,
    pub mip_lod_bias: f32,
    pub anisotropy_enable: u32,
    pub max_anisotropy: f32,
    pub compare_enable: u32,
    pub compare_op: u32,
    pub min_lod: f32,
    pub max_lod: f32,
    pub border_color: u32,
    pub unnormalized_coordinates: u32,
}

/// Computes `VkSamplerCreateInfo` fields from sampler state, caps anisotropy limit,
/// and optional YCbCr conversion overrides.
pub fn plan_vk_sampler_create(
    filter_mode: u32,
    mipmap_mode: SamplerMipmapMode,
    wrap_x: SamplerWrapMode,
    wrap_y: SamplerWrapMode,
    is_aniso: bool,
    max_aniso: i32,
    caps_max_sampler_anisotropy: f32,
    use_mipmaps: bool,
    has_ycbcr_conversion: bool,
    has_required_ycbcr_filter: bool,
    required_ycbcr_filter: u32,
) -> VkSamplerCreatePlan {
    let mut mag_filter = filter_mode_to_vk_filter(filter_mode);
    let mut min_filter = filter_mode_to_vk_filter(filter_mode);
    let mut address_mode_u = wrap_mode_to_vk_sampler_address(wrap_x);
    let mut address_mode_v = wrap_mode_to_vk_sampler_address(wrap_y);
    let mut address_mode_w = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    let mut anisotropy_enable = if is_aniso { VK_TRUE } else { VK_FALSE };
    let max_anisotropy = (max_aniso as f32).min(caps_max_sampler_anisotropy);
    let max_lod = if !use_mipmaps { 0.0f32 } else { 10000.0f32 };

    if has_ycbcr_conversion {
        if has_required_ycbcr_filter {
            mag_filter = required_ycbcr_filter;
            min_filter = required_ycbcr_filter;
        }
        address_mode_u = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
        address_mode_v = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
        address_mode_w = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
        anisotropy_enable = VK_FALSE;
    }

    VkSamplerCreatePlan {
        mag_filter,
        min_filter,
        mipmap_mode: mipmap_mode_to_vk_sampler_mipmap_mode(mipmap_mode),
        address_mode_u,
        address_mode_v,
        address_mode_w,
        mip_lod_bias: 0.0,
        anisotropy_enable,
        max_anisotropy,
        compare_enable: VK_FALSE,
        compare_op: VK_COMPARE_OP_NEVER,
        min_lod: 0.0,
        max_lod,
        border_color: VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK,
        unnormalized_coordinates: VK_FALSE,
    }
}

/// Dense key matching `GrVkSamplerYcbcrConversion::Key`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct YcbcrConversionKey {
    pub vk_format: u32,
    pub conversion_key: u32,
    pub external_format: u64,
}

/// Bit-packs YCbCr conversion parameters into `GrVkSamplerYcbcrConversion::Key`,
/// matching `GrVkSamplerYcbcrConversion::GenerateKey`.
#[inline]
pub const fn generate_ycbcr_conversion_key(
    vk_format: u32,
    external_format: u64,
    model: u32,
    range: u32,
    x_chroma_offset: u32,
    y_chroma_offset: u32,
    chroma_filter: u32,
    force_explicit_reconstruction: u32,
    comp_r: u32,
    comp_g: u32,
    comp_b: u32,
    comp_a: u32,
) -> YcbcrConversionKey {
    const K_RANGE_SHIFT: u32 = 3;
    const K_X_CHROMA_OFFSET_SHIFT: u32 = K_RANGE_SHIFT + 1;
    const K_Y_CHROMA_OFFSET_SHIFT: u32 = K_X_CHROMA_OFFSET_SHIFT + 1;
    const K_CHROMA_FILTER_SHIFT: u32 = K_Y_CHROMA_OFFSET_SHIFT + 1;
    const K_RECON_SHIFT: u32 = K_CHROMA_FILTER_SHIFT + 1;
    const K_COMP_R_SHIFT: u32 = K_RECON_SHIFT + 1;
    const K_COMP_G_SHIFT: u32 = K_COMP_R_SHIFT + 3;
    const K_COMP_B_SHIFT: u32 = K_COMP_G_SHIFT + 3;
    const K_COMP_A_SHIFT: u32 = K_COMP_B_SHIFT + 3;

    let mut ycbcr_key = model;
    ycbcr_key |= range << K_RANGE_SHIFT;
    ycbcr_key |= x_chroma_offset << K_X_CHROMA_OFFSET_SHIFT;
    ycbcr_key |= y_chroma_offset << K_Y_CHROMA_OFFSET_SHIFT;
    ycbcr_key |= chroma_filter << K_CHROMA_FILTER_SHIFT;
    ycbcr_key |= force_explicit_reconstruction << K_RECON_SHIFT;
    ycbcr_key |= comp_r << K_COMP_R_SHIFT;
    ycbcr_key |= comp_g << K_COMP_G_SHIFT;
    ycbcr_key |= comp_b << K_COMP_B_SHIFT;
    ycbcr_key |= comp_a << K_COMP_A_SHIFT;

    YcbcrConversionKey {
        vk_format,
        conversion_key: ycbcr_key,
        external_format,
    }
}

/// Generates a non-zero unique sampler ID, matching `GrVkSampler::GenID()`.
pub fn next_sampler_unique_id() -> u32 {
    static NEXT_ID: AtomicU32 = AtomicU32::new(1);
    loop {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_gpu_vk_shared::vk_types::{
        VK_CHROMA_LOCATION_MIDPOINT, VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_B,
        VK_COMPONENT_SWIZZLE_G, VK_COMPONENT_SWIZZLE_R, VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
        VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709, VK_SAMPLER_YCBCR_RANGE_ITU_NARROW,
    };

    #[test]
    fn sampler_create_plan_standard_and_ycbcr() {
        let p = plan_vk_sampler_create(
            1,
            SamplerMipmapMode::Linear,
            SamplerWrapMode::Repeat,
            SamplerWrapMode::MirrorRepeat,
            true,
            16,
            8.0,
            true,
            false,
            false,
            0,
        );
        assert_eq!(p.mag_filter, VK_FILTER_LINEAR);
        assert_eq!(p.min_filter, VK_FILTER_LINEAR);
        assert_eq!(p.mipmap_mode, VK_SAMPLER_MIPMAP_MODE_LINEAR);
        assert_eq!(p.address_mode_u, VK_SAMPLER_ADDRESS_MODE_REPEAT);
        assert_eq!(p.address_mode_v, VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT);
        assert_eq!(p.anisotropy_enable, VK_TRUE);
        assert_eq!(p.max_anisotropy, 8.0);
        assert_eq!(p.max_lod, 10000.0);

        // YCbCr overrides address modes, disables anisotropy, and forces filter if required
        let y = plan_vk_sampler_create(
            1,
            SamplerMipmapMode::None,
            SamplerWrapMode::Repeat,
            SamplerWrapMode::Repeat,
            true,
            16,
            16.0,
            false,
            true,
            true,
            VK_FILTER_NEAREST,
        );
        assert_eq!(y.mag_filter, VK_FILTER_NEAREST);
        assert_eq!(y.min_filter, VK_FILTER_NEAREST);
        assert_eq!(y.address_mode_u, VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE);
        assert_eq!(y.address_mode_v, VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE);
        assert_eq!(y.anisotropy_enable, VK_FALSE);
        assert_eq!(y.max_lod, 0.0);
    }

    #[test]
    fn ycbcr_key_bit_packing() {
        let k = generate_ycbcr_conversion_key(
            VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
            0,
            VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709,
            VK_SAMPLER_YCBCR_RANGE_ITU_NARROW,
            VK_CHROMA_LOCATION_MIDPOINT,
            VK_CHROMA_LOCATION_MIDPOINT,
            VK_FILTER_LINEAR,
            1,
            VK_COMPONENT_SWIZZLE_R,
            VK_COMPONENT_SWIZZLE_G,
            VK_COMPONENT_SWIZZLE_B,
            VK_COMPONENT_SWIZZLE_A,
        );
        let expected = 2u32
            | (1 << 3)
            | (1 << 4)
            | (1 << 5)
            | (1 << 6)
            | (1 << 7)
            | (3 << 8)
            | (4 << 11)
            | (5 << 14)
            | (6 << 17);
        assert_eq!(k.vk_format, VK_FORMAT_G8_B8R8_2PLANE_420_UNORM);
        assert_eq!(k.conversion_key, expected);
        assert_eq!(k.external_format, 0);
    }

    #[test]
    fn unique_ids_are_monotonic_and_nonzero() {
        let a = next_sampler_unique_id();
        let b = next_sampler_unique_id();
        assert_ne!(a, 0);
        assert_ne!(b, 0);
        assert_ne!(a, b);
    }
}
