//! Graphite Metal pixel format bidirectional mapping, Apple Metal Feature Set
//! capability tables (`MtlGraphiteUtils.mm`), and `MtlTextureInfo` helpers
//! (`MtlTextureInfo.mm`).

use crate::types::{
    mtl_feature_flag as ff, mtl_pixel_format as pf, mtl_texture_usage, MtlGpuFamily,
    MtlStorageMode, SampleCount, TextureFormat, TEXTURE_FORMAT_COUNT,
};

/// Ground-truth bidirectional mapping from `MTLPixelFormat` to `TextureFormat`.
/// Mirrors `MTLPixelFormatToTextureFormat` in `src/gpu/graphite/mtl/MtlGraphiteUtils.mm`.
pub const fn mtl_pixel_format_to_texture_format(mtl_format: u32) -> TextureFormat {
    match mtl_format {
        pf::R8_UNORM => TextureFormat::R8,
        pf::R16_UNORM => TextureFormat::R16,
        pf::R16_FLOAT => TextureFormat::R16F,
        pf::R32_FLOAT => TextureFormat::R32F,
        pf::A8_UNORM => TextureFormat::A8,
        pf::RG8_UNORM => TextureFormat::RG8,
        pf::RG16_UNORM => TextureFormat::RG16,
        pf::RG16_FLOAT => TextureFormat::RG16F,
        pf::RG32_FLOAT => TextureFormat::RG32F,
        pf::B5G6R5_UNORM => TextureFormat::B5G6R5,
        pf::BGR10_XR => TextureFormat::BGR10XR,
        pf::RGBA8_UNORM => TextureFormat::RGBA8,
        pf::RGBA16_UNORM => TextureFormat::RGBA16,
        pf::RGBA16_FLOAT => TextureFormat::RGBA16F,
        pf::RGBA32_FLOAT => TextureFormat::RGBA32F,
        pf::RGB10A2_UNORM => TextureFormat::RGB10A2,
        pf::RGBA8_UNORM_SRGB => TextureFormat::RGBA8Srgb,
        pf::BGRA8_UNORM => TextureFormat::BGRA8,
        pf::BGR10A2_UNORM => TextureFormat::BGR10A2,
        pf::BGRA8_UNORM_SRGB => TextureFormat::BGRA8Srgb,
        pf::ABGR4_UNORM => TextureFormat::ABGR4,
        pf::BGRA10_XR => TextureFormat::BGRA10x6XR,
        pf::ETC2_RGB8 => TextureFormat::RGB8Etc2,
        pf::ETC2_RGB8_SRGB => TextureFormat::RGB8Etc2Srgb,
        pf::BC1_RGBA => TextureFormat::RGBA8Bc1,
        pf::BC1_RGBA_SRGB => TextureFormat::RGBA8Bc1Srgb,
        pf::STENCIL8 => TextureFormat::S8,
        pf::DEPTH16_UNORM => TextureFormat::D16,
        pf::DEPTH32_FLOAT => TextureFormat::D32F,
        pf::DEPTH24_UNORM_STENCIL8 => TextureFormat::D24S8,
        pf::DEPTH32_FLOAT_STENCIL8 => TextureFormat::D32FS8,
        _ => TextureFormat::Unsupported,
    }
}

/// Ground-truth bidirectional mapping from `TextureFormat` to `MTLPixelFormat`.
/// Mirrors `TextureFormatToMTLPixelFormat` in `src/gpu/graphite/mtl/MtlGraphiteUtils.mm`.
pub const fn texture_format_to_mtl_pixel_format(format: TextureFormat) -> u32 {
    match format {
        TextureFormat::R8 => pf::R8_UNORM,
        TextureFormat::R16 => pf::R16_UNORM,
        TextureFormat::R16F => pf::R16_FLOAT,
        TextureFormat::R32F => pf::R32_FLOAT,
        TextureFormat::A8 => pf::A8_UNORM,
        TextureFormat::RG8 => pf::RG8_UNORM,
        TextureFormat::RG16 => pf::RG16_UNORM,
        TextureFormat::RG16F => pf::RG16_FLOAT,
        TextureFormat::RG32F => pf::RG32_FLOAT,
        TextureFormat::B5G6R5 => pf::B5G6R5_UNORM,
        TextureFormat::BGR10XR => pf::BGR10_XR,
        TextureFormat::RGBA8 => pf::RGBA8_UNORM,
        TextureFormat::RGBA16 => pf::RGBA16_UNORM,
        TextureFormat::RGBA16F => pf::RGBA16_FLOAT,
        TextureFormat::RGBA32F => pf::RGBA32_FLOAT,
        TextureFormat::RGB10A2 => pf::RGB10A2_UNORM,
        TextureFormat::RGBA8Srgb => pf::RGBA8_UNORM_SRGB,
        TextureFormat::BGRA8 => pf::BGRA8_UNORM,
        TextureFormat::BGR10A2 => pf::BGR10A2_UNORM,
        TextureFormat::BGRA8Srgb => pf::BGRA8_UNORM_SRGB,
        TextureFormat::ABGR4 => pf::ABGR4_UNORM,
        TextureFormat::BGRA10x6XR => pf::BGRA10_XR,
        TextureFormat::RGB8Etc2 => pf::ETC2_RGB8,
        TextureFormat::RGB8Etc2Srgb => pf::ETC2_RGB8_SRGB,
        TextureFormat::RGBA8Bc1 => pf::BC1_RGBA,
        TextureFormat::RGBA8Bc1Srgb => pf::BC1_RGBA_SRGB,
        TextureFormat::S8 => pf::STENCIL8,
        TextureFormat::D16 => pf::DEPTH16_UNORM,
        TextureFormat::D32F => pf::DEPTH32_FLOAT,
        TextureFormat::D24S8 => pf::DEPTH24_UNORM_STENCIL8,
        TextureFormat::D32FS8 => pf::DEPTH32_FLOAT_STENCIL8,
        _ => pf::INVALID,
    }
}

/// Builds a `FamilyFeatureMap` table indexed by `TextureFormat as usize`.
const fn build_family_map(
    parent: Option<&[u8; TEXTURE_FORMAT_COUNT]>,
    extensions: &[(u32, u8)],
    bulk_condition: u8,
    bulk_add: u8,
) -> [u8; TEXTURE_FORMAT_COUNT] {
    let mut table = [ff::NOT_AVAILABLE; TEXTURE_FORMAT_COUNT];
    if let Some(p) = parent {
        let mut i = 0;
        while i < TEXTURE_FORMAT_COUNT {
            let mut flags = p[i];
            if bulk_condition != 0 && (flags & bulk_condition) == bulk_condition {
                flags |= bulk_add;
            }
            table[i] = flags;
            i += 1;
        }
    }
    let mut j = 0;
    while j < extensions.len() {
        let (mtl_fmt, add_flags) = extensions[j];
        let tf = mtl_pixel_format_to_texture_format(mtl_fmt);
        if !matches!(tf, TextureFormat::Unsupported) {
            table[tf as usize] |= add_flags;
        }
        j += 1;
    }
    table
}

const APPLE2_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    None,
    &[
        // Ordinary 8-bit pixel formats
        (pf::A8_UNORM, ff::FILTER),
        (pf::R8_UNORM, ff::ALL),
        (pf::R8_UNORM_SRGB, ff::ALL),
        (pf::R8_SNORM, ff::ALL),
        (pf::R8_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::R8_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        // Ordinary 16-bit pixel formats
        (pf::R16_UNORM, ff::FILTER | ff::WRITE | ff::COLOR | ff::MSAA | ff::BLEND),
        (pf::R16_SNORM, ff::FILTER | ff::WRITE | ff::COLOR | ff::MSAA | ff::BLEND),
        (pf::R16_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::R16_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::R16_FLOAT, ff::ALL),
        (pf::RG8_UNORM, ff::ALL),
        (pf::RG8_UNORM_SRGB, ff::ALL),
        (pf::RG8_SNORM, ff::ALL),
        (pf::RG8_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG8_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        // Packed 16-bit pixel formats
        (pf::B5G6R5_UNORM, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        (pf::A1BGR5_UNORM, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        (pf::ABGR4_UNORM, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        (pf::BGR5A1_UNORM, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        // Ordinary 32-bit pixel formats
        (pf::R32_UINT, ff::WRITE | ff::COLOR),
        (pf::R32_SINT, ff::WRITE | ff::COLOR),
        (pf::R32_FLOAT, ff::WRITE | ff::COLOR | ff::MSAA | ff::BLEND),
        (pf::RG16_UNORM, ff::FILTER | ff::WRITE | ff::COLOR | ff::MSAA | ff::BLEND),
        (pf::RG16_SNORM, ff::FILTER | ff::WRITE | ff::COLOR | ff::MSAA | ff::BLEND),
        (pf::RG16_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG16_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG16_FLOAT, ff::ALL),
        (pf::RGBA8_UNORM, ff::ALL),
        (pf::RGBA8_UNORM_SRGB, ff::ALL),
        (pf::RGBA8_SNORM, ff::ALL),
        (pf::RGBA8_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA8_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::BGRA8_UNORM, ff::ALL),
        (pf::BGRA8_UNORM_SRGB, ff::ALL),
        // Packed 32-bit pixel formats
        (pf::RGB10A2_UNORM, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        (pf::BGR10A2_UNORM, ff::ALL),
        (pf::RGB10A2_UINT, ff::COLOR | ff::MSAA),
        (pf::RG11B10_FLOAT, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        (pf::RGB9E5_FLOAT, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        // Ordinary 64-bit pixel formats
        (pf::RG32_UINT, ff::WRITE | ff::COLOR),
        (pf::RG32_SINT, ff::WRITE | ff::COLOR),
        (pf::RG32_FLOAT, ff::WRITE | ff::COLOR | ff::BLEND),
        (pf::RGBA16_UNORM, ff::FILTER | ff::WRITE | ff::COLOR | ff::MSAA | ff::BLEND),
        (pf::RGBA16_SNORM, ff::FILTER | ff::WRITE | ff::COLOR | ff::MSAA | ff::BLEND),
        (pf::RGBA16_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA16_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA16_FLOAT, ff::ALL),
        // Ordinary 128-bit pixel formats
        (pf::RGBA32_UINT, ff::WRITE | ff::COLOR),
        (pf::RGBA32_SINT, ff::WRITE | ff::COLOR),
        (pf::RGBA32_FLOAT, ff::WRITE | ff::COLOR | ff::BLEND),
        // Compressed pixel formats
        (pf::ETC2_RGB8, ff::FILTER),
        (pf::ETC2_RGB8_SRGB, ff::FILTER),
        (pf::BC1_RGBA, ff::NOT_AVAILABLE),
        (pf::BC1_RGBA_SRGB, ff::NOT_AVAILABLE),
        // YUV pixel formats
        (pf::GBGR422, ff::FILTER),
        (pf::BGRG422, ff::FILTER),
        // Depth and stencil pixel formats
        (pf::DEPTH16_UNORM, ff::FILTER | ff::MSAA),
        (pf::DEPTH32_FLOAT, ff::MSAA),
        (pf::STENCIL8, ff::MSAA),
        (pf::DEPTH24_UNORM_STENCIL8, ff::NOT_AVAILABLE),
        (pf::DEPTH32_FLOAT_STENCIL8, ff::MSAA),
        (pf::X24_STENCIL8, ff::NOT_AVAILABLE),
        (pf::X32_STENCIL8, ff::NOT_AVAILABLE),
        // Extended-range and wide-color pixel formats
        (pf::BGRA10_XR, ff::NOT_AVAILABLE),
        (pf::BGRA10_XR_SRGB, ff::NOT_AVAILABLE),
        (pf::BGR10_XR, ff::NOT_AVAILABLE),
        (pf::BGR10_XR_SRGB, ff::NOT_AVAILABLE),
    ],
    0,
    0,
);

const APPLE3_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    Some(&APPLE2_FEATURES),
    &[
        (pf::A8_UNORM, ff::ALL),
        (pf::RGB10A2_UNORM, ff::WRITE),
        (pf::RGB10A2_UINT, ff::WRITE),
        (pf::RG11B10_FLOAT, ff::WRITE),
        (pf::RGB9E5_FLOAT, ff::WRITE),
        (pf::DEPTH16_UNORM, ff::RESOLVE),
        (pf::DEPTH32_FLOAT, ff::RESOLVE),
        (pf::STENCIL8, ff::RESOLVE),
        (pf::DEPTH32_FLOAT_STENCIL8, ff::RESOLVE),
        (pf::BGRA10_XR, ff::ALL),
        (pf::BGRA10_XR_SRGB, ff::ALL),
        (pf::BGR10_XR, ff::ALL),
        (pf::BGR10_XR_SRGB, ff::ALL),
    ],
    0,
    0,
);

const APPLE4_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    Some(&APPLE3_FEATURES),
    &[
        (pf::R16_UNORM, ff::RESOLVE),
        (pf::R16_SNORM, ff::RESOLVE),
        (pf::RG16_UNORM, ff::RESOLVE),
        (pf::RG16_SNORM, ff::RESOLVE),
        (pf::RGBA16_UNORM, ff::RESOLVE),
        (pf::RGBA16_SNORM, ff::RESOLVE),
    ],
    0,
    0,
);

const APPLE5_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = APPLE4_FEATURES;

const APPLE6_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    Some(&APPLE5_FEATURES),
    &[
        (pf::R32_UINT, ff::ATOMIC),
        (pf::R32_SINT, ff::ATOMIC),
        (pf::ETC2_RGB8, ff::SPARSE),
        (pf::ETC2_RGB8_SRGB, ff::SPARSE),
    ],
    ff::COLOR,
    ff::SPARSE,
);

const APPLE7_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    Some(&APPLE6_FEATURES),
    &[
        (pf::RGBA32_FLOAT, ff::MSAA),
        (pf::DEPTH16_UNORM, ff::SPARSE),
        (pf::DEPTH32_FLOAT, ff::SPARSE),
        (pf::STENCIL8, ff::SPARSE),
    ],
    0,
    0,
);

const APPLE8_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    Some(&APPLE7_FEATURES),
    &[(pf::RG32_UINT, ff::ATOMIC), (pf::RG32_SINT, ff::ATOMIC)],
    0,
    0,
);

const APPLE9_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    Some(&APPLE8_FEATURES),
    &[
        (pf::R32_FLOAT, ff::FILTER | ff::RESOLVE),
        (pf::RG32_FLOAT, ff::FILTER | ff::RESOLVE),
        (pf::RGBA32_FLOAT, ff::FILTER | ff::RESOLVE),
        (pf::BC1_RGBA, ff::FILTER | ff::SPARSE),
        (pf::BC1_RGBA_SRGB, ff::FILTER | ff::SPARSE),
        (pf::DEPTH32_FLOAT, ff::FILTER),
    ],
    0,
    0,
);

const MAC2_FEATURES: [u8; TEXTURE_FORMAT_COUNT] = build_family_map(
    None,
    &[
        // Ordinary 8-bit pixel formats
        (pf::A8_UNORM, ff::ALL),
        (pf::R8_UNORM, ff::ALL),
        (pf::R8_UNORM_SRGB, ff::NOT_AVAILABLE),
        (pf::R8_SNORM, ff::ALL),
        (pf::R8_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::R8_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        // Ordinary 16-bit pixel formats
        (pf::R16_UNORM, ff::ALL),
        (pf::R16_SNORM, ff::ALL),
        (pf::R16_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::R16_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::R16_FLOAT, ff::ALL),
        (pf::RG8_UNORM, ff::ALL),
        (pf::RG8_UNORM_SRGB, ff::NOT_AVAILABLE),
        (pf::RG8_SNORM, ff::ALL),
        (pf::RG8_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG8_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        // Packed 16-bit pixel formats
        (pf::B5G6R5_UNORM, ff::NOT_AVAILABLE),
        (pf::A1BGR5_UNORM, ff::NOT_AVAILABLE),
        (pf::ABGR4_UNORM, ff::NOT_AVAILABLE),
        (pf::BGR5A1_UNORM, ff::NOT_AVAILABLE),
        // Ordinary 32-bit pixel formats
        (pf::R32_UINT, ff::ATOMIC | ff::WRITE | ff::COLOR),
        (pf::R32_SINT, ff::ATOMIC | ff::WRITE | ff::COLOR),
        (pf::R32_FLOAT, ff::ALL),
        (pf::RG16_UNORM, ff::ALL),
        (pf::RG16_SNORM, ff::ALL),
        (pf::RG16_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG16_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG16_FLOAT, ff::ALL),
        (pf::RGBA8_UNORM, ff::ALL),
        (pf::RGBA8_UNORM_SRGB, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        (pf::RGBA8_SNORM, ff::ALL),
        (pf::RGBA8_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA8_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::BGRA8_UNORM, ff::ALL),
        (pf::BGRA8_UNORM_SRGB, ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND),
        // Packed 32-bit pixel formats
        (pf::RGB10A2_UNORM, ff::ALL),
        (pf::BGR10A2_UNORM, ff::ALL),
        (pf::RGB10A2_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG11B10_FLOAT, ff::ALL),
        (pf::RGB9E5_FLOAT, ff::FILTER),
        // Ordinary 64-bit pixel formats
        (pf::RG32_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG32_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RG32_FLOAT, ff::ALL),
        (pf::RGBA16_UNORM, ff::ALL),
        (pf::RGBA16_SNORM, ff::ALL),
        (pf::RGBA16_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA16_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA16_FLOAT, ff::ALL),
        // Ordinary 128-bit pixel formats
        (pf::RGBA32_UINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA32_SINT, ff::WRITE | ff::COLOR | ff::MSAA),
        (pf::RGBA32_FLOAT, ff::ALL),
        // Compressed pixel formats
        (pf::ETC2_RGB8, ff::NOT_AVAILABLE),
        (pf::ETC2_RGB8_SRGB, ff::NOT_AVAILABLE),
        (pf::BC1_RGBA, ff::FILTER),
        (pf::BC1_RGBA_SRGB, ff::FILTER),
        // YUV pixel formats
        (pf::GBGR422, ff::FILTER),
        (pf::BGRG422, ff::FILTER),
        // Depth and stencil pixel formats
        (pf::DEPTH16_UNORM, ff::FILTER | ff::MSAA | ff::RESOLVE),
        (pf::DEPTH32_FLOAT, ff::FILTER | ff::MSAA | ff::RESOLVE),
        (pf::STENCIL8, ff::NOT_AVAILABLE),
        (pf::DEPTH24_UNORM_STENCIL8, ff::FILTER | ff::MSAA | ff::RESOLVE),
        (pf::DEPTH32_FLOAT_STENCIL8, ff::FILTER | ff::MSAA | ff::RESOLVE),
        (pf::X24_STENCIL8, ff::MSAA),
        (pf::X32_STENCIL8, ff::NOT_AVAILABLE),
        // Extended-range and wide-color pixel formats
        (pf::BGRA10_XR, ff::NOT_AVAILABLE),
        (pf::BGRA10_XR_SRGB, ff::NOT_AVAILABLE),
        (pf::BGR10_XR, ff::NOT_AVAILABLE),
        (pf::BGR10_XR_SRGB, ff::NOT_AVAILABLE),
    ],
    0,
    0,
);

/// Mirrors `skgpu::graphite::MTLPixelFormatSupport(MTLGPUFamily, MTLPixelFormat)`.
pub const fn mtl_pixel_format_support(family: MtlGpuFamily, mtl_format: u32) -> u8 {
    let table = match family {
        MtlGpuFamily::Apple9 => &APPLE9_FEATURES,
        MtlGpuFamily::Apple8 => &APPLE8_FEATURES,
        MtlGpuFamily::Apple7 => &APPLE7_FEATURES,
        MtlGpuFamily::Apple6 => &APPLE6_FEATURES,
        MtlGpuFamily::Apple5 => &APPLE5_FEATURES,
        MtlGpuFamily::Apple4 => &APPLE4_FEATURES,
        MtlGpuFamily::Apple3 => &APPLE3_FEATURES,
        MtlGpuFamily::Apple2 => &APPLE2_FEATURES,
        MtlGpuFamily::Mac2 => &MAC2_FEATURES,
        _ => return ff::NOT_AVAILABLE,
    };
    let tf = mtl_pixel_format_to_texture_format(mtl_format);
    table[tf as usize]
}

/// Safe Rust value model for `skgpu::graphite::MtlTextureInfo` (`MtlTextureInfo.mm`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct MtlTextureInfoSpec {
    pub sample_count: SampleCount,
    pub mipmapped: bool,
    pub format: u32,
    pub usage: u32,
    pub storage_mode: u32,
    pub framebuffer_only: bool,
}

impl Default for MtlTextureInfoSpec {
    fn default() -> Self {
        Self {
            sample_count: SampleCount::K1,
            mipmapped: false,
            format: pf::INVALID,
            usage: mtl_texture_usage::UNKNOWN,
            storage_mode: MtlStorageMode::Shared as u32,
            framebuffer_only: false,
        }
    }
}

impl MtlTextureInfoSpec {
    /// Mirrors `MtlTextureInfo::MtlTextureInfo(CFTypeRef mtlTexture)`.
    pub const fn from_mtl_texture_props(
        sample_count: u32,
        mipmap_level_count: u32,
        pixel_format: u32,
        usage: u32,
        storage_mode: u32,
        framebuffer_only: bool,
    ) -> Self {
        Self {
            sample_count: SampleCount::to_sample_count(sample_count),
            mipmapped: mipmap_level_count > 1,
            format: pixel_format,
            usage,
            storage_mode,
            framebuffer_only,
        }
    }

    /// Mirrors `MtlTextureInfo::viewFormat()`.
    pub const fn view_format(&self) -> TextureFormat {
        mtl_pixel_format_to_texture_format(self.format)
    }

    /// Mirrors `MtlTextureInfo::toBackendString()`.
    pub fn to_backend_string(&self) -> String {
        format!(
            "usage=0x{:04X},storageMode={},framebufferOnly={}",
            self.usage,
            self.storage_mode,
            if self.framebuffer_only { 1 } else { 0 }
        )
    }

    /// Mirrors `MtlTextureInfo::isCompatible(const TextureInfo& that, bool requireExact)`.
    pub const fn is_compatible(&self, that: &Self, require_exact: bool) -> bool {
        let usage_mask = if require_exact { that.usage } else { self.usage };
        self.format == that.format
            && self.storage_mode == that.storage_mode
            && self.framebuffer_only == that.framebuffer_only
            && (usage_mask & that.usage) == self.usage
    }
}
