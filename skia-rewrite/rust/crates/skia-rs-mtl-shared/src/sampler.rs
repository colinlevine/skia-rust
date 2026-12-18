//! Metal sampler descriptor & cache key mapping (`src/gpu/ganesh/mtl/GrMtlSampler.mm`).

use crate::types::{
    MtlCompareFunction, MtlSamplerAddressMode, MtlSamplerMinMagFilter, MtlSamplerMipFilter,
};

/// `GrSamplerState::WrapMode` matching `src/gpu/ganesh/GrSamplerState.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SamplerWrapMode {
    Clamp = 0,
    Repeat = 1,
    MirrorRepeat = 2,
    ClampToBorder = 3,
}

impl SamplerWrapMode {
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

/// `SkFilterMode` / `GrSamplerState::Filter`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SamplerFilter {
    Nearest = 0,
    Linear = 1,
}

impl SamplerFilter {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Nearest),
            1 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// `SkMipmapMode` / `GrSamplerState::MipmapMode`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SamplerMipmapMode {
    None = 0,
    Nearest = 1,
    Linear = 2,
}

impl SamplerMipmapMode {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Nearest),
            2 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Input parameters extracted from `GrSamplerState`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SamplerStateInput {
    pub wrap_x: SamplerWrapMode,
    pub wrap_y: SamplerWrapMode,
    pub filter: SamplerFilter,
    pub mipmap_mode: SamplerMipmapMode,
    pub max_aniso: i32,
}

/// Complete resolved `MTLSamplerDescriptor` plan + `GrMtlSampler::Key`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MtlSamplerDescriptorPlan {
    pub r_address_mode: MtlSamplerAddressMode,
    pub s_address_mode: MtlSamplerAddressMode,
    pub t_address_mode: MtlSamplerAddressMode,
    pub min_filter: MtlSamplerMinMagFilter,
    pub mag_filter: MtlSamplerMinMagFilter,
    pub mip_filter: MtlSamplerMipFilter,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub max_anisotropy: u32,
    pub normalized_coordinates: bool,
    pub compare_function: MtlCompareFunction,
    pub key: u32,
}

/// Mirrors `wrap_mode_to_mtl_sampler_address`.
pub const fn wrap_mode_to_mtl_address(
    mode: SamplerWrapMode,
    clamp_to_border_supported: bool,
) -> MtlSamplerAddressMode {
    match mode {
        SamplerWrapMode::Clamp => MtlSamplerAddressMode::ClampToEdge,
        SamplerWrapMode::Repeat => MtlSamplerAddressMode::Repeat,
        SamplerWrapMode::MirrorRepeat => MtlSamplerAddressMode::MirrorRepeat,
        SamplerWrapMode::ClampToBorder => {
            if clamp_to_border_supported {
                MtlSamplerAddressMode::ClampToBorderColor
            } else {
                MtlSamplerAddressMode::ClampToEdge
            }
        }
    }
}

/// Mirrors `GrSamplerState::Filter` -> `MTLSamplerMinMagFilter`.
pub const fn filter_to_mtl(filter: SamplerFilter) -> MtlSamplerMinMagFilter {
    match filter {
        SamplerFilter::Nearest => MtlSamplerMinMagFilter::Nearest,
        SamplerFilter::Linear => MtlSamplerMinMagFilter::Linear,
    }
}

/// Mirrors `GrSamplerState::MipmapMode` -> `MTLSamplerMipFilter`.
pub const fn mipmap_mode_to_mtl(mode: SamplerMipmapMode) -> MtlSamplerMipFilter {
    match mode {
        SamplerMipmapMode::None => MtlSamplerMipFilter::NotMipmapped,
        SamplerMipmapMode::Nearest => MtlSamplerMipFilter::Nearest,
        SamplerMipmapMode::Linear => MtlSamplerMipFilter::Linear,
    }
}

/// Mirrors `GrMtlSampler::GenerateKey(GrSamplerState)` -> `samplerState.asKey(/*anisoIsOrthogonal=*/true)`.
///
/// Exact bit layout from `src/gpu/ganesh/GrSamplerState.h`:
/// - `kWrapModeCount = 4` -> `kNumWrapBits = SkNextLog2(4) = 2`
/// - `kMaxMaxAniso = 1024` -> `kNumMaxAnisoBits = SkNextLog2(1025) = 11`
/// - `kFilterCount = 2` -> `kNumFilterBits = SkNextLog2(2) = 1`
/// - `kMipmapModeCount = 3` -> `kNumMipmapModeBits = SkNextLog2(3) = 2`
/// - shifts: `wrapX = 0`, `wrapY = 2`, `maxAniso = 4`, `filter = 15`, `mipmapMode = 16`.
pub const fn generate_sampler_key(input: SamplerStateInput) -> u32 {
    const WRAP_X_SHIFT: u32 = 0;
    const WRAP_Y_SHIFT: u32 = 2;
    const MAX_ANISO_SHIFT: u32 = 4;
    const FILTER_SHIFT: u32 = 15;
    const MIPMAP_MODE_SHIFT: u32 = 16;

    let max_aniso = if input.max_aniso < 0 {
        0u32
    } else {
        input.max_aniso as u32
    };
    ((input.wrap_x as u32) << WRAP_X_SHIFT)
        | ((input.wrap_y as u32) << WRAP_Y_SHIFT)
        | (max_aniso << MAX_ANISO_SHIFT)
        | ((input.filter as u32) << FILTER_SHIFT)
        | ((input.mipmap_mode as u32) << MIPMAP_MODE_SHIFT)
}

/// Mirrors `GrMtlSampler::Create`.
pub const fn plan_sampler_descriptor(
    input: SamplerStateInput,
    clamp_to_border_supported: bool,
) -> MtlSamplerDescriptorPlan {
    let min_mag = filter_to_mtl(input.filter);
    let mip = mipmap_mode_to_mtl(input.mipmap_mode);
    // Metal documents that maxAnisotropy must be between 1 and 16 inclusive.
    let clamped_aniso = if input.max_aniso < 1 {
        1u32
    } else if input.max_aniso > 16 {
        16u32
    } else {
        input.max_aniso as u32
    };
    MtlSamplerDescriptorPlan {
        r_address_mode: MtlSamplerAddressMode::ClampToEdge,
        s_address_mode: wrap_mode_to_mtl_address(input.wrap_x, clamp_to_border_supported),
        t_address_mode: wrap_mode_to_mtl_address(input.wrap_y, clamp_to_border_supported),
        min_filter: min_mag,
        mag_filter: min_mag,
        mip_filter: mip,
        lod_min_clamp: 0.0,
        lod_max_clamp: f32::MAX,
        max_anisotropy: clamped_aniso,
        normalized_coordinates: true,
        compare_function: MtlCompareFunction::Never,
        key: generate_sampler_key(input),
    }
}
