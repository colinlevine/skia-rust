//! Core Direct3D 12 / DXGI constants, format metadata, color-type mappings,
//! resource state tracking, backend surface/fence metadata, and UTF-16 label encoding.

use std::sync::atomic::{AtomicU32, Ordering};

// ============================================================================
// DXGI_FORMAT constants (matching Windows SDK <dxgiformat.h>)
// ============================================================================

pub const DXGI_FORMAT_UNKNOWN: u32 = 0;
pub const DXGI_FORMAT_R32G32B32A32_FLOAT: u32 = 2;
pub const DXGI_FORMAT_R16G16B16A16_FLOAT: u32 = 10;
pub const DXGI_FORMAT_R16G16B16A16_UNORM: u32 = 11;
pub const DXGI_FORMAT_D32_FLOAT_S8X24_UINT: u32 = 20;
pub const DXGI_FORMAT_R10G10B10A2_UNORM: u32 = 24;
pub const DXGI_FORMAT_R8G8B8A8_UNORM: u32 = 28;
pub const DXGI_FORMAT_R8G8B8A8_UNORM_SRGB: u32 = 29;
pub const DXGI_FORMAT_R16G16_FLOAT: u32 = 34;
pub const DXGI_FORMAT_R16G16_UNORM: u32 = 35;
pub const DXGI_FORMAT_D24_UNORM_S8_UINT: u32 = 45;
pub const DXGI_FORMAT_R8G8_UNORM: u32 = 49;
pub const DXGI_FORMAT_R16_FLOAT: u32 = 54;
pub const DXGI_FORMAT_R16_UNORM: u32 = 56;
pub const DXGI_FORMAT_R8_UNORM: u32 = 61;
pub const DXGI_FORMAT_BC1_UNORM: u32 = 71;
pub const DXGI_FORMAT_B5G6R5_UNORM: u32 = 85;
pub const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
pub const DXGI_FORMAT_B4G4R4A4_UNORM: u32 = 115;

pub const DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN: u32 = 0xFFFF_FFFF;

/// All 15 color/compressed DXGI formats supported in `GrD3DCaps`, in exact upstream priority order.
pub const NUM_DXGI_FORMATS: usize = 15;
pub const DXGI_FORMATS: [u32; NUM_DXGI_FORMATS] = [
    DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8_UNORM,
    DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_B5G6R5_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT,
    DXGI_FORMAT_R16_FLOAT,
    DXGI_FORMAT_R8G8_UNORM,
    DXGI_FORMAT_R10G10B10A2_UNORM,
    DXGI_FORMAT_B4G4R4A4_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
    DXGI_FORMAT_BC1_UNORM,
    DXGI_FORMAT_R16_UNORM,
    DXGI_FORMAT_R16G16_UNORM,
    DXGI_FORMAT_R16G16B16A16_UNORM,
    DXGI_FORMAT_R16G16_FLOAT,
];

// ============================================================================
// D3D12 constants (matching Windows SDK <d3d12.h>)
// ============================================================================

pub const D3D_FEATURE_LEVEL_11_0: u32 = 0xB000;
pub const D3D_FEATURE_LEVEL_11_1: u32 = 0xB100;
pub const D3D_FEATURE_LEVEL_12_0: u32 = 0xC000;
pub const D3D_FEATURE_LEVEL_12_1: u32 = 0xC100;

pub const D3D12_RESOURCE_BINDING_TIER_1: u32 = 1;
pub const D3D12_RESOURCE_BINDING_TIER_2: u32 = 2;
pub const D3D12_RESOURCE_BINDING_TIER_3: u32 = 3;

pub const D3D12_CONSERVATIVE_RASTERIZATION_TIER_NOT_SUPPORTED: u32 = 0;
pub const D3D12_SHADER_MIN_PRECISION_SUPPORT_NONE: u32 = 0;
pub const D3D12_PROGRAMMABLE_SAMPLE_POSITIONS_TIER_NOT_SUPPORTED: u32 = 0;

pub const D3D12_TEXTURE_DATA_PITCH_ALIGNMENT: usize = 256;
pub const D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT: usize = 512;

pub const D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE: u32 = 0x0000_0200;
pub const D3D12_FORMAT_SUPPORT1_RENDER_TARGET: u32 = 0x0000_4000;
pub const D3D12_FORMAT_SUPPORT1_BLENDABLE: u32 = 0x0000_8000;
pub const D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL: u32 = 0x0001_0000;
pub const D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE: u32 = 0x0004_0000;
pub const D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET: u32 = 0x0020_0000;
pub const D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW: u32 = 0x0200_0000;

pub const D3D12_RESOURCE_STATE_COMMON: u32 = 0;
pub const D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER: u32 = 0x1;
pub const D3D12_RESOURCE_STATE_INDEX_BUFFER: u32 = 0x2;
pub const D3D12_RESOURCE_STATE_RENDER_TARGET: u32 = 0x4;
pub const D3D12_RESOURCE_STATE_UNORDERED_ACCESS: u32 = 0x8;
pub const D3D12_RESOURCE_STATE_DEPTH_WRITE: u32 = 0x10;
pub const D3D12_RESOURCE_STATE_DEPTH_READ: u32 = 0x20;
pub const D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE: u32 = 0x40;
pub const D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE: u32 = 0x80;
pub const D3D12_RESOURCE_STATE_STREAM_OUT: u32 = 0x100;
pub const D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT: u32 = 0x200;
pub const D3D12_RESOURCE_STATE_COPY_DEST: u32 = 0x400;
pub const D3D12_RESOURCE_STATE_COPY_SOURCE: u32 = 0x800;
pub const D3D12_RESOURCE_STATE_RESOLVE_DEST: u32 = 0x1000;
pub const D3D12_RESOURCE_STATE_RESOLVE_SOURCE: u32 = 0x2000;
pub const D3D12_RESOURCE_STATE_GENERIC_READ: u32 = 0x1 | 0x2 | 0x40 | 0x80 | 0x200 | 0x800;
pub const D3D12_RESOURCE_STATE_PRESENT: u32 = 0;

pub const D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES: u32 = 0xFFFF_FFFF;

pub const D3D12_HEAP_TYPE_DEFAULT: u32 = 1;
pub const D3D12_HEAP_TYPE_UPLOAD: u32 = 2;
pub const D3D12_HEAP_TYPE_READBACK: u32 = 3;
pub const D3D12_HEAP_TYPE_CUSTOM: u32 = 4;

pub const D3D12_RESOURCE_DIMENSION_UNKNOWN: u32 = 0;
pub const D3D12_RESOURCE_DIMENSION_BUFFER: u32 = 1;
pub const D3D12_RESOURCE_DIMENSION_TEXTURE1D: u32 = 2;
pub const D3D12_RESOURCE_DIMENSION_TEXTURE2D: u32 = 3;
pub const D3D12_RESOURCE_DIMENSION_TEXTURE3D: u32 = 4;

pub const D3D12_TEXTURE_LAYOUT_UNKNOWN: u32 = 0;
pub const D3D12_TEXTURE_LAYOUT_ROW_MAJOR: u32 = 1;

pub const D3D12_RESOURCE_FLAG_NONE: u32 = 0;
pub const D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET: u32 = 0x1;
pub const D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL: u32 = 0x2;
pub const D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS: u32 = 0x4;

pub const D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV: u32 = 0;
pub const D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER: u32 = 1;
pub const D3D12_DESCRIPTOR_HEAP_TYPE_RTV: u32 = 2;
pub const D3D12_DESCRIPTOR_HEAP_TYPE_DSV: u32 = 3;

pub const D3D12_DESCRIPTOR_HEAP_FLAG_NONE: u32 = 0;
pub const D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE: u32 = 0x1;

pub const D3D12_SRV_DIMENSION_TEXTURE2D: u32 = 4;
pub const D3D12_UAV_DIMENSION_TEXTURE2D: u32 = 4;
pub const D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING: u32 = 0x1688;
pub const D3D12_TEXTURE_ADDRESS_MODE_CLAMP: u32 = 3;
pub const D3D12_COMPARISON_FUNC_ALWAYS: u32 = 8;

pub const D3D12_DESCRIPTOR_RANGE_TYPE_SRV: u32 = 0;
pub const D3D12_DESCRIPTOR_RANGE_TYPE_UAV: u32 = 1;
pub const D3D12_DESCRIPTOR_RANGE_TYPE_CBV: u32 = 2;
pub const D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER: u32 = 3;
pub const D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND: u32 = 0xFFFF_FFFF;

pub const D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE: u32 = 0;
pub const D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS: u32 = 1;
pub const D3D12_ROOT_PARAMETER_TYPE_CBV: u32 = 2;
pub const D3D12_ROOT_PARAMETER_TYPE_SRV: u32 = 3;
pub const D3D12_ROOT_PARAMETER_TYPE_UAV: u32 = 4;

pub const D3D12_SHADER_VISIBILITY_ALL: u32 = 0;
pub const D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT: u32 = 0x1;

pub const D3D12MA_ALLOCATOR_FLAG_SINGLETHREADED: u32 = 0x1;

// Vendor PCI IDs (matching `GrD3DCaps::D3DVendor`)
pub const D3D_VENDOR_AMD: u32 = 0x1002;
pub const D3D_VENDOR_ARM: u32 = 0x13B5;
pub const D3D_VENDOR_IMAGINATION: u32 = 0x1010;
pub const D3D_VENDOR_INTEL: u32 = 0x8086;
pub const D3D_VENDOR_NVIDIA: u32 = 0x10DE;
pub const D3D_VENDOR_QUALCOMM: u32 = 0x5143;

// SkColorChannelFlag bits (matching `include/core/SkColor.h`)
pub const COLOR_CHANNEL_RED: u32 = 1 << 0;
pub const COLOR_CHANNEL_GREEN: u32 = 1 << 1;
pub const COLOR_CHANNEL_BLUE: u32 = 1 << 2;
pub const COLOR_CHANNEL_ALPHA: u32 = 1 << 3;
pub const COLOR_CHANNEL_RG: u32 = COLOR_CHANNEL_RED | COLOR_CHANNEL_GREEN;
pub const COLOR_CHANNEL_RGB: u32 = COLOR_CHANNEL_RG | COLOR_CHANNEL_BLUE;
pub const COLOR_CHANNEL_RGBA: u32 = COLOR_CHANNEL_RGB | COLOR_CHANNEL_ALPHA;

// GrCaps::MapFlags (matching `src/gpu/ganesh/GrCaps.h`)
pub const GR_MAP_FLAG_CAN_MAP: u32 = 0x1;
pub const GR_MAP_FLAG_SUBSET: u32 = 0x2;
pub const GR_MAP_FLAG_ASYNC_READ: u32 = 0x4;

// SPIR-V uniform handler descriptor set indices (matching `GrSPIRVUniformHandler.h`)
pub const SPIRV_UNIFORM_DESCRIPTOR_SET: u32 = 0;
pub const SPIRV_SAMPLER_TEXTURE_DESCRIPTOR_SET: u32 = 1;

// ============================================================================
// Skia Ganesh Enums (matching exact C++ discriminants)
// ============================================================================

/// Matches `GrColorType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GrColorType {
    Unknown = 0,
    Alpha8 = 1,
    Bgr565 = 2,
    Rgb565 = 3,
    Abgr4444 = 4,
    Rgba8888 = 5,
    Rgba8888Srgb = 6,
    Rgb888x = 7,
    Rg88 = 8,
    Bgra8888 = 9,
    Bgr888x = 10,
    Rgba1010102 = 11,
    Bgra1010102 = 12,
    Rgb101010x = 13,
    Rgba10x6 = 14,
    Gray8 = 15,
    GrayAlpha88 = 16,
    AlphaF16 = 17,
    RgbaF16 = 18,
    RgbF16F16F16x = 19,
    RgbaF16Clamped = 20,
    RgbaF32 = 21,
    Alpha16 = 22,
    Rg1616 = 23,
    RgF16 = 24,
    Rgba16161616 = 25,
    Alpha8xxx = 26,
    AlphaF32xxx = 27,
    Gray8xxx = 28,
    R8xxx = 29,
    Rgb888 = 30,
    R8 = 31,
    R16 = 32,
    RF16 = 33,
    GrayF16 = 34,
    Bgra4444 = 35,
    Argb4444 = 36,
}

pub const GR_COLOR_TYPE_CNT: usize = 37;

impl GrColorType {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Unknown,
            1 => Self::Alpha8,
            2 => Self::Bgr565,
            3 => Self::Rgb565,
            4 => Self::Abgr4444,
            5 => Self::Rgba8888,
            6 => Self::Rgba8888Srgb,
            7 => Self::Rgb888x,
            8 => Self::Rg88,
            9 => Self::Bgra8888,
            10 => Self::Bgr888x,
            11 => Self::Rgba1010102,
            12 => Self::Bgra1010102,
            13 => Self::Rgb101010x,
            14 => Self::Rgba10x6,
            15 => Self::Gray8,
            16 => Self::GrayAlpha88,
            17 => Self::AlphaF16,
            18 => Self::RgbaF16,
            19 => Self::RgbF16F16F16x,
            20 => Self::RgbaF16Clamped,
            21 => Self::RgbaF32,
            22 => Self::Alpha16,
            23 => Self::Rg1616,
            24 => Self::RgF16,
            25 => Self::Rgba16161616,
            26 => Self::Alpha8xxx,
            27 => Self::AlphaF32xxx,
            28 => Self::Gray8xxx,
            29 => Self::R8xxx,
            30 => Self::Rgb888,
            31 => Self::R8,
            32 => Self::R16,
            33 => Self::RF16,
            34 => Self::GrayF16,
            35 => Self::Bgra4444,
            36 => Self::Argb4444,
            _ => Self::Unknown,
        }
    }

    pub const fn as_index(self) -> usize {
        self as i32 as usize
    }
}

/// Matches `SkTextureCompressionType` in `include/core/SkTextureCompressionType.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum TextureCompressionType {
    None = 0,
    Etc2Rgb8Unorm = 1,
    Bc1Rgb8Unorm = 2,
    Bc1Rgba8Unorm = 3,
}

impl TextureCompressionType {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Etc2Rgb8Unorm,
            2 => Self::Bc1Rgb8Unorm,
            3 => Self::Bc1Rgba8Unorm,
            _ => Self::None,
        }
    }

    pub const fn is_opaque(self) -> bool {
        matches!(self, Self::Etc2Rgb8Unorm | Self::Bc1Rgb8Unorm)
    }
}

/// Matches `GrColorTypeEncoding` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum ColorTypeEncoding {
    Unorm = 0,
    SrgbUnorm = 1,
    Float = 2,
}

/// Matches `GrColorFormatDesc` channel bit counts and encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorFormatDesc {
    pub r_bits: i32,
    pub g_bits: i32,
    pub b_bits: i32,
    pub a_bits: i32,
    pub gray_bits: i32,
    pub encoding: ColorTypeEncoding,
    pub is_valid: bool,
}

impl ColorFormatDesc {
    pub const fn invalid() -> Self {
        Self {
            r_bits: 0,
            g_bits: 0,
            b_bits: 0,
            a_bits: 0,
            gray_bits: 0,
            encoding: ColorTypeEncoding::Unorm,
            is_valid: false,
        }
    }

    pub const fn make_rgba(rgba: i32, encoding: ColorTypeEncoding) -> Self {
        Self {
            r_bits: rgba,
            g_bits: rgba,
            b_bits: rgba,
            a_bits: rgba,
            gray_bits: 0,
            encoding,
            is_valid: true,
        }
    }

    pub const fn make_rgba_split(rgb: i32, a: i32, encoding: ColorTypeEncoding) -> Self {
        Self {
            r_bits: rgb,
            g_bits: rgb,
            b_bits: rgb,
            a_bits: a,
            gray_bits: 0,
            encoding,
            is_valid: true,
        }
    }

    pub const fn make_rgb(r: i32, g: i32, b: i32, encoding: ColorTypeEncoding) -> Self {
        Self {
            r_bits: r,
            g_bits: g,
            b_bits: b,
            a_bits: 0,
            gray_bits: 0,
            encoding,
            is_valid: true,
        }
    }

    pub const fn make_r(r: i32, encoding: ColorTypeEncoding) -> Self {
        Self {
            r_bits: r,
            g_bits: 0,
            b_bits: 0,
            a_bits: 0,
            gray_bits: 0,
            encoding,
            is_valid: true,
        }
    }

    pub const fn make_rg(rg: i32, encoding: ColorTypeEncoding) -> Self {
        Self {
            r_bits: rg,
            g_bits: rg,
            b_bits: 0,
            a_bits: 0,
            gray_bits: 0,
            encoding,
            is_valid: true,
        }
    }
}

/// Matches `GrGpuBufferType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GrGpuBufferType {
    Vertex = 0,
    Index = 1,
    DrawIndirect = 2,
    XferCpuToGpu = 3,
    XferGpuToCpu = 4,
    Uniform = 5,
}

impl GrGpuBufferType {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Vertex),
            1 => Some(Self::Index),
            2 => Some(Self::DrawIndirect),
            3 => Some(Self::XferCpuToGpu),
            4 => Some(Self::XferGpuToCpu),
            5 => Some(Self::Uniform),
            _ => None,
        }
    }
}

/// Matches `GrAccessPattern` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GrAccessPattern {
    Dynamic = 0,
    Static = 1,
    Stream = 2,
}

impl GrAccessPattern {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Static,
            2 => Self::Stream,
            _ => Self::Dynamic,
        }
    }
}

/// Matches `GrMipmapStatus` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GrMipmapStatus {
    NotAllocated = 0,
    Dirty = 1,
    Valid = 2,
}

/// Matches `GrGpuBuffer::MapType` in `src/gpu/ganesh/GrGpuBuffer.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum BufferMapType {
    Read = 0,
    WriteDiscard = 1,
}

impl BufferMapType {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Read,
            _ => Self::WriteDiscard,
        }
    }
}

/// Matches `GrCaps::SurfaceReadPixelsSupport` in `src/gpu/ganesh/GrCaps.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum SurfaceReadPixelsSupport {
    Supported = 0,
    CopyToTexture2D = 1,
    Unsupported = 2,
}

// ============================================================================
// Swizzle encoding (matching `skgpu::Swizzle::asKey()`)
// ============================================================================

const fn swizzle_char_to_idx(c: u8) -> u16 {
    match c {
        b'r' => 0,
        b'g' => 1,
        b'b' => 2,
        b'a' => 3,
        b'0' => 4,
        b'1' => 5,
        _ => 0,
    }
}

pub const fn swizzle_key(bytes: &[u8; 4]) -> u16 {
    (swizzle_char_to_idx(bytes[0]))
        | (swizzle_char_to_idx(bytes[1]) << 4)
        | (swizzle_char_to_idx(bytes[2]) << 8)
        | (swizzle_char_to_idx(bytes[3]) << 12)
}

pub const SWIZZLE_RGBA: u16 = swizzle_key(b"rgba");
pub const SWIZZLE_RGB1: u16 = swizzle_key(b"rgb1");
pub const SWIZZLE_000R: u16 = swizzle_key(b"000r");
pub const SWIZZLE_A000: u16 = swizzle_key(b"a000");
pub const SWIZZLE_RRR1: u16 = swizzle_key(b"rrr1");
pub const SWIZZLE_ARGB: u16 = swizzle_key(b"argb");
pub const SWIZZLE_GBAR: u16 = swizzle_key(b"gbar");

// ============================================================================
// DXGI format query utilities (`GrD3DUtil.cpp`, `GrD3DUtil.h`, `GrD3DCaps.h`)
// ============================================================================

/// Returns the index in `DXGI_FORMATS` (`0..15`) if `format` is one of the 15 caps formats.
pub const fn dxgi_format_index(format: u32) -> Option<usize> {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => Some(0),
        DXGI_FORMAT_R8_UNORM => Some(1),
        DXGI_FORMAT_B8G8R8A8_UNORM => Some(2),
        DXGI_FORMAT_B5G6R5_UNORM => Some(3),
        DXGI_FORMAT_R16G16B16A16_FLOAT => Some(4),
        DXGI_FORMAT_R16_FLOAT => Some(5),
        DXGI_FORMAT_R8G8_UNORM => Some(6),
        DXGI_FORMAT_R10G10B10A2_UNORM => Some(7),
        DXGI_FORMAT_B4G4R4A4_UNORM => Some(8),
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Some(9),
        DXGI_FORMAT_BC1_UNORM => Some(10),
        DXGI_FORMAT_R16_UNORM => Some(11),
        DXGI_FORMAT_R16G16_UNORM => Some(12),
        DXGI_FORMAT_R16G16B16A16_UNORM => Some(13),
        DXGI_FORMAT_R16G16_FLOAT => Some(14),
        _ => None,
    }
}

/// Matches `GrDxgiFormatIsCompressed`.
pub const fn dxgi_format_is_compressed(format: u32) -> bool {
    format == DXGI_FORMAT_BC1_UNORM
}

/// Matches `GrD3DCaps::isFormatSRGB`.
pub const fn dxgi_format_is_srgb(format: u32) -> bool {
    format == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
}

/// Matches `GrD3DBackendFormatData::compressionType`.
pub const fn dxgi_format_compression_type(format: u32) -> TextureCompressionType {
    match format {
        DXGI_FORMAT_BC1_UNORM => TextureCompressionType::Bc1Rgba8Unorm,
        _ => TextureCompressionType::None,
    }
}

/// Matches `GrDxgiFormatChannels`.
pub const fn dxgi_format_channels(format: u32) -> u32 {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_R16G16B16A16_FLOAT
        | DXGI_FORMAT_R10G10B10A2_UNORM
        | DXGI_FORMAT_B4G4R4A4_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        | DXGI_FORMAT_BC1_UNORM
        | DXGI_FORMAT_R16G16B16A16_UNORM => COLOR_CHANNEL_RGBA,
        DXGI_FORMAT_R8_UNORM | DXGI_FORMAT_R16_FLOAT | DXGI_FORMAT_R16_UNORM => COLOR_CHANNEL_RED,
        DXGI_FORMAT_B5G6R5_UNORM => COLOR_CHANNEL_RGB,
        DXGI_FORMAT_R8G8_UNORM | DXGI_FORMAT_R16G16_UNORM | DXGI_FORMAT_R16G16_FLOAT => {
            COLOR_CHANNEL_RG
        }
        DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => 0,
        _ => 0,
    }
}

/// Matches `GrDxgiFormatBytesPerBlock`.
pub const fn dxgi_format_bytes_per_block(format: u32) -> usize {
    match format {
        DXGI_FORMAT_R8_UNORM => 1,
        DXGI_FORMAT_B5G6R5_UNORM
        | DXGI_FORMAT_R16_FLOAT
        | DXGI_FORMAT_R8G8_UNORM
        | DXGI_FORMAT_B4G4R4A4_UNORM
        | DXGI_FORMAT_R16_UNORM => 2,
        DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_R10G10B10A2_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        | DXGI_FORMAT_R16G16_UNORM
        | DXGI_FORMAT_R16G16_FLOAT
        | DXGI_FORMAT_D24_UNORM_S8_UINT => 4,
        DXGI_FORMAT_R16G16B16A16_FLOAT
        | DXGI_FORMAT_BC1_UNORM
        | DXGI_FORMAT_R16G16B16A16_UNORM
        | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => 8,
        _ => 0,
    }
}

/// Matches `GrDxgiFormatStencilBits`.
pub const fn dxgi_format_stencil_bits(format: u32) -> i32 {
    match format {
        DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => 8,
        _ => 0,
    }
}

/// Matches `GrD3DCaps::GetStencilFormatTotalBitCount`.
pub const fn dxgi_format_stencil_total_bits(format: u32) -> i32 {
    match format {
        DXGI_FORMAT_D24_UNORM_S8_UINT => 32,
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT => 64,
        _ => 0,
    }
}

/// Matches `GrDxgiFormatDesc`.
pub const fn dxgi_format_color_desc(format: u32) -> ColorFormatDesc {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM => {
            ColorFormatDesc::make_rgba(8, ColorTypeEncoding::Unorm)
        }
        DXGI_FORMAT_R8_UNORM => ColorFormatDesc::make_r(8, ColorTypeEncoding::Unorm),
        DXGI_FORMAT_B5G6R5_UNORM => ColorFormatDesc::make_rgb(5, 6, 5, ColorTypeEncoding::Unorm),
        DXGI_FORMAT_R16G16B16A16_FLOAT => ColorFormatDesc::make_rgba(16, ColorTypeEncoding::Float),
        DXGI_FORMAT_R16_FLOAT => ColorFormatDesc::make_r(16, ColorTypeEncoding::Float),
        DXGI_FORMAT_R8G8_UNORM => ColorFormatDesc::make_rg(8, ColorTypeEncoding::Unorm),
        DXGI_FORMAT_R10G10B10A2_UNORM => {
            ColorFormatDesc::make_rgba_split(10, 2, ColorTypeEncoding::Unorm)
        }
        DXGI_FORMAT_B4G4R4A4_UNORM => ColorFormatDesc::make_rgba(4, ColorTypeEncoding::Unorm),
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => {
            ColorFormatDesc::make_rgba(8, ColorTypeEncoding::SrgbUnorm)
        }
        DXGI_FORMAT_R16_UNORM => ColorFormatDesc::make_r(16, ColorTypeEncoding::Unorm),
        DXGI_FORMAT_R16G16_UNORM => ColorFormatDesc::make_rg(16, ColorTypeEncoding::Unorm),
        DXGI_FORMAT_R16G16B16A16_UNORM => ColorFormatDesc::make_rgba(16, ColorTypeEncoding::Unorm),
        DXGI_FORMAT_R16G16_FLOAT => ColorFormatDesc::make_rg(16, ColorTypeEncoding::Float),
        _ => ColorFormatDesc::invalid(),
    }
}

/// Matches `GrDxgiFormatToStr`.
pub const fn dxgi_format_name(format: u32) -> &'static str {
    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => "R8G8B8A8_UNORM",
        DXGI_FORMAT_R8_UNORM => "R8_UNORM",
        DXGI_FORMAT_B8G8R8A8_UNORM => "B8G8R8A8_UNORM",
        DXGI_FORMAT_B5G6R5_UNORM => "R5G6B5_UNORM",
        DXGI_FORMAT_R16G16B16A16_FLOAT => "R16G16B16A16_FLOAT",
        DXGI_FORMAT_R16_FLOAT => "R16_FLOAT",
        DXGI_FORMAT_R8G8_UNORM => "R8G8_UNORM",
        DXGI_FORMAT_R10G10B10A2_UNORM => "R10G10B10A2_UNORM",
        DXGI_FORMAT_B4G4R4A4_UNORM => "B4G4R4A4_UNORM",
        DXGI_FORMAT_R32G32B32A32_FLOAT => "R32G32B32A32_FLOAT",
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => "R8G8B8A8_UNORM_SRGB",
        DXGI_FORMAT_BC1_UNORM => "BC1_UNORM",
        DXGI_FORMAT_R16_UNORM => "R16_UNORM",
        DXGI_FORMAT_R16G16_UNORM => "R16G16_UNORM",
        DXGI_FORMAT_R16G16B16A16_UNORM => "R16G16B16A16_UNORM",
        DXGI_FORMAT_R16G16_FLOAT => "R16G16_FLOAT",
        DXGI_FORMAT_D24_UNORM_S8_UINT => "D24_UNORM_S8_UINT",
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT => "D32_FLOAT_S8X24_UINT",
        _ => "Unknown",
    }
}

// ============================================================================
// TypesPriv & TypesMinimal & BackendSurface/Semaphore metadata
// ============================================================================

/// Matches `GrD3DTextureResourceSpec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D3dTextureResourceSpec {
    pub format: u32,
    pub sample_quality_pattern: u32,
}

impl Default for D3dTextureResourceSpec {
    fn default() -> Self {
        Self {
            format: DXGI_FORMAT_UNKNOWN,
            sample_quality_pattern: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        }
    }
}

/// Matches `GrD3DSurfaceInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D3dSurfaceInfo {
    pub sample_count: u32,
    pub level_count: u32,
    pub is_protected: bool,
    pub format: u32,
    pub sample_quality_pattern: u32,
}

impl Default for D3dSurfaceInfo {
    fn default() -> Self {
        Self {
            sample_count: 1,
            level_count: 0,
            is_protected: false,
            format: DXGI_FORMAT_UNKNOWN,
            sample_quality_pattern: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
        }
    }
}

/// Matches `GrD3DTextureResourceSpecToSurfaceInfo` (`GrD3DTypesPriv.cpp`).
pub const fn texture_resource_spec_to_surface_info(
    spec: D3dTextureResourceSpec,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> D3dSurfaceInfo {
    D3dSurfaceInfo {
        sample_count,
        level_count,
        is_protected,
        format: spec.format,
        sample_quality_pattern: spec.sample_quality_pattern,
    }
}

/// Safe atomic `D3D12_RESOURCE_STATES` tracker mirroring `GrD3DResourceState`.
#[derive(Debug)]
pub struct D3dResourceStateTracker {
    state: AtomicU32,
}

impl D3dResourceStateTracker {
    pub const fn new(initial: u32) -> Self {
        Self {
            state: AtomicU32::new(initial),
        }
    }

    pub fn get(&self) -> u32 {
        self.state.load(Ordering::SeqCst)
    }

    pub fn set(&self, state: u32) {
        self.state.store(state, Ordering::SeqCst);
    }
}

/// Pure metadata portion of `GrD3DTextureResourceInfo` (matching `GrD3DTypes.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D3dTextureResourceInfoMeta {
    pub resource_ptr: usize,
    pub resource_state: u32,
    pub format: u32,
    pub sample_count: u32,
    pub level_count: u32,
    pub sample_quality_pattern: u32,
    pub is_protected: bool,
}

impl Default for D3dTextureResourceInfoMeta {
    fn default() -> Self {
        Self {
            resource_ptr: 0,
            resource_state: D3D12_RESOURCE_STATE_COMMON,
            format: DXGI_FORMAT_UNKNOWN,
            sample_count: 1,
            level_count: 0,
            sample_quality_pattern: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
            is_protected: false,
        }
    }
}

impl D3dTextureResourceInfoMeta {
    /// Produces a snapshot with the current dynamic `resource_state`.
    pub const fn snap_with_state(self, current_state: u32) -> Self {
        Self {
            resource_state: current_state,
            ..self
        }
    }

    /// Matches `GrD3DBackendSurfaceInfo::operator==` (ignores `resource_state` and compares
    /// resource pointer, format, sample count, level count, quality pattern, protected, and
    /// requires the same shared state object identity).
    pub const fn equals_backend_surface(
        self,
        other: Self,
        same_state_object: bool,
    ) -> bool {
        same_state_object
            && self.resource_ptr == other.resource_ptr
            && self.format == other.format
            && self.sample_count == other.sample_count
            && self.level_count == other.level_count
            && self.sample_quality_pattern == other.sample_quality_pattern
            && self.is_protected == other.is_protected
    }

    /// Whether `GrBackendTextures::MakeD3D` should mark the texture as mipmapped.
    pub const fn is_mipmapped(self) -> bool {
        self.level_count > 1
    }

    /// Clamped sample count for `GrBackendRenderTargets::MakeD3D` (`std::max(1U, sample_count)`).
    pub const fn clamped_rt_sample_count(self) -> u32 {
        if self.sample_count > 1 {
            self.sample_count
        } else {
            1
        }
    }
}

/// Metadata for `GrD3DFenceInfo` (`GrD3DBackendSemaphore.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct D3dFenceMeta {
    pub fence_ptr: usize,
    pub value: u64,
}

// ============================================================================
// UTF-8 -> UTF-16 label encoding (`GrD3DMultiByteToWide` & `_Skia_` prefixing)
// ============================================================================

/// Encodes a UTF-8 byte slice to UTF-16 code units (lossily replacing invalid UTF-8 with U+FFFD,
/// matching Windows `MultiByteToWideChar(CP_UTF8, 0, ...)`).
pub fn utf8_bytes_to_utf16(input: &[u8]) -> Vec<u16> {
    if input.is_empty() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(input);
    text.encode_utf16().collect()
}

/// Encodes a resource debug label with the Skia D3D prefix `"_Skia_"` as UTF-16 code units.
/// Returns an empty `Vec` if `label` is empty.
pub fn format_skia_d3d_label_utf16(label: &[u8]) -> Vec<u16> {
    if label.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(6 + label.len());
    for unit in "_Skia_".encode_utf16() {
        out.push(unit);
    }
    let text = String::from_utf8_lossy(label);
    out.extend(text.encode_utf16());
    out
}

/// Aligns `value` up to a multiple of `alignment` (`alignment` must be > 0).
pub const fn align_to(value: usize, alignment: usize) -> usize {
    if alignment == 0 {
        return value;
    }
    ((value + alignment - 1) / alignment) * alignment
}
