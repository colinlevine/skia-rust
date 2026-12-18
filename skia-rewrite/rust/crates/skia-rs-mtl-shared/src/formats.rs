//! Shared Metal pixel format metadata tables (`src/gpu/mtl/MtlUtils.mm` and
//! `src/gpu/ganesh/mtl/GrMtlUtil.mm` / `GrMtlCaps.mm`).

use crate::types::{
    color_channel_flags as ccf, mtl_pixel_format as pf, GrColorFormatDesc, GrColorType,
    GrColorTypeEncoding, TextureCompressionType,
};

/// Ordered `kMtlFormats` table for macOS builds (`GrMtlCaps::kNumMtlFormats == 19`).
pub const K_MTL_FORMATS_MAC: [u32; 19] = [
    pf::RGBA8_UNORM,
    pf::R8_UNORM,
    pf::A8_UNORM,
    pf::BGRA8_UNORM,
    pf::B5G6R5_UNORM,
    pf::RGBA16_FLOAT,
    pf::R16_FLOAT,
    pf::RG8_UNORM,
    pf::RGB10A2_UNORM,
    pf::BGR10A2_UNORM,
    pf::ABGR4_UNORM,
    pf::RGBA8_UNORM_SRGB,
    pf::R16_UNORM,
    pf::RG16_UNORM,
    pf::ETC2_RGB8,
    pf::BC1_RGBA,
    pf::RGBA16_UNORM,
    pf::RG16_FLOAT,
    pf::INVALID,
];

/// Ordered `kMtlFormats` table for iOS/tvOS builds (`GrMtlCaps::kNumMtlFormats == 18`).
pub const K_MTL_FORMATS_IOS: [u32; 18] = [
    pf::RGBA8_UNORM,
    pf::R8_UNORM,
    pf::A8_UNORM,
    pf::BGRA8_UNORM,
    pf::B5G6R5_UNORM,
    pf::RGBA16_FLOAT,
    pf::R16_FLOAT,
    pf::RG8_UNORM,
    pf::RGB10A2_UNORM,
    pf::BGR10A2_UNORM,
    pf::ABGR4_UNORM,
    pf::RGBA8_UNORM_SRGB,
    pf::R16_UNORM,
    pf::RG16_UNORM,
    pf::ETC2_RGB8,
    pf::RGBA16_UNORM,
    pf::RG16_FLOAT,
    pf::INVALID,
];

/// Returns the ordered format list for the target Apple platform.
pub const fn format_list(is_mac_build: bool) -> &'static [u32] {
    if is_mac_build {
        &K_MTL_FORMATS_MAC
    } else {
        &K_MTL_FORMATS_IOS
    }
}

/// Mirrors `GrMtlCaps::GetFormatIndex(MTLPixelFormat)`.
pub const fn format_index(mtl_format: u32, is_mac_build: bool) -> Option<usize> {
    let list = format_list(is_mac_build);
    let mut i = 0usize;
    while i < list.len() {
        if list[i] == mtl_format {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Mirrors `skgpu::MtlFormatIsCompressed(MTLPixelFormat)`.
pub const fn mtl_format_is_compressed(mtl_format: u32, is_mac_build: bool) -> bool {
    match mtl_format {
        pf::ETC2_RGB8 => true,
        pf::BC1_RGBA if is_mac_build => true,
        _ => false,
    }
}

/// Mirrors `skgpu::MtlFormatToString(MTLPixelFormat)` returning a NUL-terminated static byte slice.
pub const fn mtl_format_to_cstr_bytes(mtl_format: u32, is_mac_build: bool) -> &'static [u8] {
    match mtl_format {
        pf::INVALID => b"Invalid\0",
        pf::RGBA8_UNORM => b"RGBA8Unorm\0",
        pf::R8_UNORM => b"R8Unorm\0",
        pf::A8_UNORM => b"A8Unorm\0",
        pf::BGRA8_UNORM => b"BGRA8Unorm\0",
        pf::B5G6R5_UNORM => b"B5G6R5Unorm\0",
        pf::RGBA16_FLOAT => b"RGBA16Float\0",
        pf::R16_FLOAT => b"R16Float\0",
        pf::RG8_UNORM => b"RG8Unorm\0",
        pf::RGB10A2_UNORM => b"RGB10A2Unorm\0",
        pf::BGR10A2_UNORM => b"BGR10A2Unorm\0",
        pf::ABGR4_UNORM => b"ABGR4Unorm\0",
        pf::RGBA8_UNORM_SRGB => b"RGBA8Unorm_sRGB\0",
        pf::R16_UNORM => b"R16Unorm\0",
        pf::RG16_UNORM => b"RG16Unorm\0",
        pf::ETC2_RGB8 => b"ETC2_RGB8\0",
        pf::BC1_RGBA if is_mac_build => b"BC1_RGBA\0",
        pf::RGBA16_UNORM => b"RGBA16Unorm\0",
        pf::RG16_FLOAT => b"RG16Float\0",
        pf::STENCIL8 => b"Stencil8\0",
        _ => b"Unknown\0",
    }
}

/// Rust string slice version of `MtlFormatToString`.
pub fn mtl_format_to_str(mtl_format: u32, is_mac_build: bool) -> &'static str {
    let bytes = mtl_format_to_cstr_bytes(mtl_format, is_mac_build);
    // All literals above are pure ASCII with a trailing NUL.
    core::str::from_utf8(&bytes[..bytes.len() - 1]).unwrap_or("Unknown")
}

/// Mirrors `skgpu::MtlFormatChannels(MTLPixelFormat)`.
pub const fn mtl_format_channels(mtl_format: u32, is_mac_build: bool) -> u32 {
    match mtl_format {
        pf::RGBA8_UNORM => ccf::RGBA,
        pf::R8_UNORM => ccf::RED,
        pf::A8_UNORM => ccf::ALPHA,
        pf::BGRA8_UNORM => ccf::RGBA,
        pf::B5G6R5_UNORM => ccf::RGB,
        pf::RGBA16_FLOAT => ccf::RGBA,
        pf::R16_FLOAT => ccf::RED,
        pf::RG8_UNORM => ccf::RG,
        pf::RGB10A2_UNORM => ccf::RGBA,
        pf::BGR10A2_UNORM => ccf::RGBA,
        pf::ABGR4_UNORM => ccf::RGBA,
        pf::RGBA8_UNORM_SRGB => ccf::RGBA,
        pf::R16_UNORM => ccf::RED,
        pf::RG16_UNORM => ccf::RG,
        pf::ETC2_RGB8 => ccf::RGB,
        pf::BC1_RGBA if is_mac_build => ccf::RGBA,
        pf::RGBA16_UNORM => ccf::RGBA,
        pf::RG16_FLOAT => ccf::RG,
        pf::STENCIL8 => ccf::NONE,
        _ => ccf::NONE,
    }
}

/// Mirrors `skgpu::MtlFormatBytesPerBlock(MTLPixelFormat)`.
pub const fn mtl_format_bytes_per_block(mtl_format: u32, is_mac_build: bool) -> usize {
    match mtl_format {
        pf::INVALID => 0,
        pf::RGBA8_UNORM => 4,
        pf::R8_UNORM => 1,
        pf::A8_UNORM => 1,
        pf::BGRA8_UNORM => 4,
        pf::B5G6R5_UNORM => 2,
        pf::RGBA16_FLOAT => 8,
        pf::R16_FLOAT => 2,
        pf::RG8_UNORM => 2,
        pf::RGB10A2_UNORM => 4,
        pf::BGR10A2_UNORM => 4,
        pf::ABGR4_UNORM => 2,
        pf::RGBA8_UNORM_SRGB => 4,
        pf::R16_UNORM => 2,
        pf::RG16_UNORM => 4,
        pf::ETC2_RGB8 => 8,
        pf::BC1_RGBA if is_mac_build => 8,
        pf::RGBA16_UNORM => 8,
        pf::RG16_FLOAT => 4,
        pf::STENCIL8 => 1,
        _ => 0,
    }
}

/// Mirrors `skgpu::MtlFormatToCompressionType` and `GrMtlFormatToCompressionType`.
pub const fn mtl_format_to_compression_type(
    mtl_format: u32,
    is_mac_build: bool,
) -> TextureCompressionType {
    match mtl_format {
        pf::ETC2_RGB8 => TextureCompressionType::Etc2Rgb8Unorm,
        pf::BC1_RGBA if is_mac_build => TextureCompressionType::Bc1Rgba8Unorm,
        _ => TextureCompressionType::None,
    }
}

/// Mirrors `GrMtlFormatStencilBits(MTLPixelFormat)`.
pub const fn mtl_format_stencil_bits(mtl_format: u32) -> i32 {
    match mtl_format {
        pf::STENCIL8 => 8,
        _ => 0,
    }
}

/// Mirrors `GrMtlFormatIsBGRA8(GrMTLPixelFormat)`.
pub const fn mtl_format_is_bgra8(mtl_format: u32) -> bool {
    mtl_format == pf::BGRA8_UNORM
}

/// Mirrors `format_is_srgb(MTLPixelFormat)` in `GrMtlCaps.mm`.
pub const fn mtl_format_is_srgb(mtl_format: u32) -> bool {
    matches!(mtl_format, pf::RGBA8_UNORM_SRGB | pf::BGRA8_UNORM_SRGB)
}

/// Mirrors `GrMtlFormatDesc(MTLPixelFormat)` in `GrMtlUtil.mm`.
pub const fn mtl_format_desc(mtl_format: u32, is_mac_build: bool) -> GrColorFormatDesc {
    match mtl_format {
        pf::RGBA8_UNORM => GrColorFormatDesc::make_rgba(8, GrColorTypeEncoding::Unorm),
        pf::R8_UNORM => GrColorFormatDesc::make_r(8, GrColorTypeEncoding::Unorm),
        pf::A8_UNORM => GrColorFormatDesc::make_alpha(8, GrColorTypeEncoding::Unorm),
        pf::BGRA8_UNORM => GrColorFormatDesc::make_rgba(8, GrColorTypeEncoding::Unorm),
        pf::B5G6R5_UNORM => GrColorFormatDesc::make_rgb_3(5, 6, 5, GrColorTypeEncoding::Unorm),
        pf::RGBA16_FLOAT => GrColorFormatDesc::make_rgba(16, GrColorTypeEncoding::Float),
        pf::R16_FLOAT => GrColorFormatDesc::make_r(16, GrColorTypeEncoding::Float),
        pf::RG8_UNORM => GrColorFormatDesc::make_rg(8, GrColorTypeEncoding::Unorm),
        pf::RGB10A2_UNORM => GrColorFormatDesc::make_rgba_rgb_a(10, 2, GrColorTypeEncoding::Unorm),
        pf::BGR10A2_UNORM => GrColorFormatDesc::make_rgba_rgb_a(10, 2, GrColorTypeEncoding::Unorm),
        pf::ABGR4_UNORM => GrColorFormatDesc::make_rgba(4, GrColorTypeEncoding::Unorm),
        pf::RGBA8_UNORM_SRGB => GrColorFormatDesc::make_rgba(8, GrColorTypeEncoding::SrgbUnorm),
        pf::R16_UNORM => GrColorFormatDesc::make_r(16, GrColorTypeEncoding::Unorm),
        pf::RG16_UNORM => GrColorFormatDesc::make_rg(16, GrColorTypeEncoding::Unorm),
        pf::RGBA16_UNORM => GrColorFormatDesc::make_rgba(16, GrColorTypeEncoding::Unorm),
        pf::RG16_FLOAT => GrColorFormatDesc::make_rg(16, GrColorTypeEncoding::Float),
        pf::ETC2_RGB8 => GrColorFormatDesc::invalid(),
        pf::BC1_RGBA if is_mac_build => GrColorFormatDesc::invalid(),
        pf::STENCIL8 => GrColorFormatDesc::invalid(),
        _ => GrColorFormatDesc::invalid(),
    }
}

/// A `(GrColorType, MTLPixelFormat)` testing combination (`GrMtlCaps::getTestingCombinations`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlTestingCombination {
    pub color_type: GrColorType,
    pub mtl_format: u32,
}

pub const TESTING_COMBINATIONS_MAC: [MtlTestingCombination; 27] = [
    MtlTestingCombination { color_type: GrColorType::Alpha8, mtl_format: pf::A8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Alpha8, mtl_format: pf::R8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgr565, mtl_format: pf::B5G6R5_UNORM },
    MtlTestingCombination { color_type: GrColorType::Abgr4444, mtl_format: pf::ABGR4_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba8888, mtl_format: pf::RGBA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba8888Srgb, mtl_format: pf::RGBA8_UNORM_SRGB },
    MtlTestingCombination { color_type: GrColorType::Rgb888x, mtl_format: pf::RGBA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgb888x, mtl_format: pf::ETC2_RGB8 },
    MtlTestingCombination { color_type: GrColorType::Rgba8888, mtl_format: pf::BC1_RGBA },
    MtlTestingCombination { color_type: GrColorType::R8, mtl_format: pf::R8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rg88, mtl_format: pf::RG8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgra8888, mtl_format: pf::BGRA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgr888x, mtl_format: pf::BGRA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba1010102, mtl_format: pf::RGB10A2_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgra1010102, mtl_format: pf::BGR10A2_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgb101010x, mtl_format: pf::RGB10A2_UNORM },
    MtlTestingCombination { color_type: GrColorType::Gray8, mtl_format: pf::R8_UNORM },
    MtlTestingCombination { color_type: GrColorType::AlphaF16, mtl_format: pf::R16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RF16, mtl_format: pf::R16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RgbaF16, mtl_format: pf::RGBA16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RgbaF16Clamped, mtl_format: pf::RGBA16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RgbF16F16F16x, mtl_format: pf::RGBA16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::Alpha16, mtl_format: pf::R16_UNORM },
    MtlTestingCombination { color_type: GrColorType::R16, mtl_format: pf::R16_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rg1616, mtl_format: pf::RG16_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba16161616, mtl_format: pf::RGBA16_UNORM },
    MtlTestingCombination { color_type: GrColorType::RgF16, mtl_format: pf::RG16_FLOAT },
];

pub const TESTING_COMBINATIONS_IOS: [MtlTestingCombination; 26] = [
    MtlTestingCombination { color_type: GrColorType::Alpha8, mtl_format: pf::A8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Alpha8, mtl_format: pf::R8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgr565, mtl_format: pf::B5G6R5_UNORM },
    MtlTestingCombination { color_type: GrColorType::Abgr4444, mtl_format: pf::ABGR4_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba8888, mtl_format: pf::RGBA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba8888Srgb, mtl_format: pf::RGBA8_UNORM_SRGB },
    MtlTestingCombination { color_type: GrColorType::Rgb888x, mtl_format: pf::RGBA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgb888x, mtl_format: pf::ETC2_RGB8 },
    MtlTestingCombination { color_type: GrColorType::R8, mtl_format: pf::R8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rg88, mtl_format: pf::RG8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgra8888, mtl_format: pf::BGRA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgr888x, mtl_format: pf::BGRA8_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba1010102, mtl_format: pf::RGB10A2_UNORM },
    MtlTestingCombination { color_type: GrColorType::Bgra1010102, mtl_format: pf::BGR10A2_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgb101010x, mtl_format: pf::RGB10A2_UNORM },
    MtlTestingCombination { color_type: GrColorType::Gray8, mtl_format: pf::R8_UNORM },
    MtlTestingCombination { color_type: GrColorType::AlphaF16, mtl_format: pf::R16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RF16, mtl_format: pf::R16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RgbaF16, mtl_format: pf::RGBA16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RgbaF16Clamped, mtl_format: pf::RGBA16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::RgbF16F16F16x, mtl_format: pf::RGBA16_FLOAT },
    MtlTestingCombination { color_type: GrColorType::Alpha16, mtl_format: pf::R16_UNORM },
    MtlTestingCombination { color_type: GrColorType::R16, mtl_format: pf::R16_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rg1616, mtl_format: pf::RG16_UNORM },
    MtlTestingCombination { color_type: GrColorType::Rgba16161616, mtl_format: pf::RGBA16_UNORM },
    MtlTestingCombination { color_type: GrColorType::RgF16, mtl_format: pf::RG16_FLOAT },
];

pub const fn testing_combinations(is_mac_build: bool) -> &'static [MtlTestingCombination] {
    if is_mac_build {
        &TESTING_COMBINATIONS_MAC
    } else {
        &TESTING_COMBINATIONS_IOS
    }
}
