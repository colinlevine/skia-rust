//! Core Graphite Metal ABI types, enum discriminants, bitmasks, and constants.
//!
//! All numeric discriminants match Skia's Graphite headers (`TextureFormat.h`,
//! `DrawTypes.h`, `ResourceTypes.h`, `GraphiteTypes.h`, `Blend.h`, `SkTileMode.h`,
//! `SkSamplingOptions.h`) and Apple's `<Metal/Metal.h>` SDK ABI.

pub use skia_rs_mtl_shared::types::{
    mtl_pixel_format as shared_mtl_pixel_format, mtl_resource_options, mtl_texture_usage,
    MtlCompareFunction, MtlGpuFamily, MtlSamplerAddressMode, MtlSamplerMinMagFilter,
    MtlSamplerMipFilter, MtlStencilOperation, MtlStorageMode, MtlTextureType,
    TextureCompressionType,
};

/// Extended Apple `MTLPixelFormat` raw `NSUInteger` values used by Graphite Metal
/// (in addition to `skia_rs_mtl_shared::types::mtl_pixel_format`).
pub mod mtl_pixel_format {
    pub use skia_rs_mtl_shared::types::mtl_pixel_format::*;

    pub const GBGR422: u32 = 240;
    pub const BGRG422: u32 = 241;
    pub const BGRA10_XR: u32 = 552;
    pub const BGRA10_XR_SRGB: u32 = 553;
    pub const BGR10_XR: u32 = 554;
    pub const BGR10_XR_SRGB: u32 = 555;
}

/// `MtlGraphicsPipeline` buffer binding indices (`src/gpu/graphite/mtl/MtlGraphicsPipeline.h`).
pub mod pipeline_bindings {
    pub const INTRINSIC_UNIFORM_BUFFER_INDEX: u32 = 0;
    pub const COMBINED_UNIFORM_INDEX: u32 = 1;
    pub const STATIC_DATA_BUFFER_INDEX: u32 = 2;
    pub const APPEND_DATA_BUFFER_INDEX: u32 = 3;
    pub const STORAGE_BUFFER_INDEX: u32 = 4;
    pub const MAX_NUM_UNIFORM_BUFFERS: u32 = 5;
}

/// Apple `MTLLanguageVersion2_3` (`(2 << 16) + 3`).
pub const MTL_LANGUAGE_VERSION_2_3: u32 = (2 << 16) + 3;

/// `ResourceBindingRequirements::kDefaultMaxStorageBufferBytes` (128 MiB).
pub const DEFAULT_MAX_STORAGE_BUFFER_BYTES: u64 = 128 * 1024 * 1024;

/// `skgpu::graphite::TextureFormat` (`src/gpu/graphite/TextureFormat.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureFormat {
    #[default]
    Unsupported = 0,
    // 1 channel
    R8 = 1,
    R16 = 2,
    R16F = 3,
    R32F = 4,
    A8 = 5,
    // 2 channel
    RG8 = 6,
    RG16 = 7,
    RG16F = 8,
    RG32F = 9,
    // 3 channel
    RGB8 = 10,
    BGR8 = 11,
    B5G6R5 = 12,
    R5G6B5 = 13,
    RGB16 = 14,
    RGB16F = 15,
    RGB32F = 16,
    RGB8Srgb = 17,
    BGR10XR = 18,
    // 4 channel
    RGBA8 = 19,
    RGBA16 = 20,
    RGBA16F = 21,
    RGBA32F = 22,
    RGB10A2 = 23,
    RGBA10x6 = 24,
    RGBA8Srgb = 25,
    BGRA8 = 26,
    BGR10A2 = 27,
    BGRA8Srgb = 28,
    ABGR4 = 29,
    ARGB4 = 30,
    BGRA10x6XR = 31,
    // Compressed
    RGB8Etc2 = 32,
    RGB8Etc2Srgb = 33,
    RGB8Bc1 = 34,
    RGBA8Bc1 = 35,
    RGBA8Bc1Srgb = 36,
    // Multi-planar
    YUV8P2420 = 37,
    YUV8P3420 = 38,
    YUV10x6P2420 = 39,
    YUV8P2422 = 40,
    YUV8P3422 = 41,
    YUV10x6P2422 = 42,
    YUV8P2444 = 43,
    YUV8P3444 = 44,
    YUV10x6P2444 = 45,
    External = 46,
    // Non-color
    S8 = 47,
    D16 = 48,
    D32F = 49,
    D24S8 = 50,
    D32FS8 = 51,
}

pub const TEXTURE_FORMAT_COUNT: usize = 52;

impl TextureFormat {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Unsupported),
            1 => Some(Self::R8),
            2 => Some(Self::R16),
            3 => Some(Self::R16F),
            4 => Some(Self::R32F),
            5 => Some(Self::A8),
            6 => Some(Self::RG8),
            7 => Some(Self::RG16),
            8 => Some(Self::RG16F),
            9 => Some(Self::RG32F),
            10 => Some(Self::RGB8),
            11 => Some(Self::BGR8),
            12 => Some(Self::B5G6R5),
            13 => Some(Self::R5G6B5),
            14 => Some(Self::RGB16),
            15 => Some(Self::RGB16F),
            16 => Some(Self::RGB32F),
            17 => Some(Self::RGB8Srgb),
            18 => Some(Self::BGR10XR),
            19 => Some(Self::RGBA8),
            20 => Some(Self::RGBA16),
            21 => Some(Self::RGBA16F),
            22 => Some(Self::RGBA32F),
            23 => Some(Self::RGB10A2),
            24 => Some(Self::RGBA10x6),
            25 => Some(Self::RGBA8Srgb),
            26 => Some(Self::BGRA8),
            27 => Some(Self::BGR10A2),
            28 => Some(Self::BGRA8Srgb),
            29 => Some(Self::ABGR4),
            30 => Some(Self::ARGB4),
            31 => Some(Self::BGRA10x6XR),
            32 => Some(Self::RGB8Etc2),
            33 => Some(Self::RGB8Etc2Srgb),
            34 => Some(Self::RGB8Bc1),
            35 => Some(Self::RGBA8Bc1),
            36 => Some(Self::RGBA8Bc1Srgb),
            37 => Some(Self::YUV8P2420),
            38 => Some(Self::YUV8P3420),
            39 => Some(Self::YUV10x6P2420),
            40 => Some(Self::YUV8P2422),
            41 => Some(Self::YUV8P3422),
            42 => Some(Self::YUV10x6P2422),
            43 => Some(Self::YUV8P2444),
            44 => Some(Self::YUV8P3444),
            45 => Some(Self::YUV10x6P2444),
            46 => Some(Self::External),
            47 => Some(Self::S8),
            48 => Some(Self::D16),
            49 => Some(Self::D32F),
            50 => Some(Self::D24S8),
            51 => Some(Self::D32FS8),
            _ => None,
        }
    }

    pub const fn compression_type(self) -> TextureCompressionType {
        match self {
            Self::RGB8Etc2 | Self::RGB8Etc2Srgb => TextureCompressionType::Etc2Rgb8Unorm,
            Self::RGB8Bc1 => TextureCompressionType::Bc1Rgb8Unorm,
            Self::RGBA8Bc1 | Self::RGBA8Bc1Srgb => TextureCompressionType::Bc1Rgba8Unorm,
            _ => TextureCompressionType::None,
        }
    }

    pub const fn is_compressed(self) -> bool {
        !matches!(self.compression_type(), TextureCompressionType::None)
    }

    pub const fn has_depth(self) -> bool {
        matches!(self, Self::D16 | Self::D32F | Self::D24S8 | Self::D32FS8)
    }

    pub const fn has_stencil(self) -> bool {
        matches!(self, Self::S8 | Self::D24S8 | Self::D32FS8)
    }

    pub const fn is_depth_or_stencil(self) -> bool {
        self.has_depth() || self.has_stencil()
    }
}

/// `skgpu::graphite::SampleCount` (`include/gpu/graphite/GraphiteTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SampleCount {
    #[default]
    K1 = 1,
    K2 = 2,
    K4 = 4,
    K8 = 8,
    K16 = 16,
}

impl SampleCount {
    pub const fn to_sample_count(n: u32) -> Self {
        if n >= 16 {
            Self::K16
        } else if n >= 8 {
            Self::K8
        } else if n >= 4 {
            Self::K4
        } else if n >= 2 {
            Self::K2
        } else {
            Self::K1
        }
    }

    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::K1),
            2 => Some(Self::K2),
            4 => Some(Self::K4),
            8 => Some(Self::K8),
            16 => Some(Self::K16),
            _ => None,
        }
    }

    pub const fn to_key_bits(self) -> u32 {
        match self {
            Self::K1 => 0,
            Self::K2 => 1,
            Self::K4 => 2,
            Self::K8 => 3,
            Self::K16 => 4,
        }
    }

    pub const fn from_key_bits(bits: u32) -> Option<Self> {
        match bits {
            0 => Some(Self::K1),
            1 => Some(Self::K2),
            2 => Some(Self::K4),
            3 => Some(Self::K8),
            4 => Some(Self::K16),
            _ => None,
        }
    }
}

pub const NUM_SAMPLE_KEY_BITS: u32 = 3;

/// `skgpu::graphite::TextureUsage` bitmask (`src/gpu/graphite/ResourceTypes.h`).
pub mod texture_usage {
    pub const NONE: u8 = 0x00;
    pub const RENDER: u8 = 0x01;
    pub const MSRTSS: u8 = 0x02;
    pub const SAMPLE: u8 = 0x04;
    pub const COPY_SRC: u8 = 0x08;
    pub const COPY_DST: u8 = 0x10;
    pub const STORAGE: u8 = 0x20;
    pub const HOST_COPY: u8 = 0x40;
    pub const READ: u8 = 0x80;
}

/// `skgpu::graphite::Tiling` (`src/gpu/graphite/ResourceTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tiling {
    #[default]
    Optimal = 0,
    Linear = 1,
}

/// `skgpu::graphite::MTLFeatureFlag` (`src/gpu/graphite/mtl/MtlGraphiteUtils.h`).
pub mod mtl_feature_flag {
    pub const NOT_AVAILABLE: u8 = 0x00;
    pub const ATOMIC: u8 = 0x01;
    pub const FILTER: u8 = 0x02;
    pub const WRITE: u8 = 0x04;
    pub const COLOR: u8 = 0x08;
    pub const BLEND: u8 = 0x10;
    pub const MSAA: u8 = 0x20;
    pub const SPARSE: u8 = 0x40;
    pub const RESOLVE: u8 = 0x80;
    pub const ALL: u8 = FILTER | WRITE | COLOR | BLEND | MSAA | RESOLVE;
}

/// `skgpu::graphite::LoadOp` (`src/gpu/graphite/ResourceTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum LoadOp {
    #[default]
    Load = 0,
    Clear = 1,
    Discard = 2,
}

impl LoadOp {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Load),
            1 => Some(Self::Clear),
            2 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// `skgpu::graphite::StoreOp` (`src/gpu/graphite/ResourceTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum StoreOp {
    #[default]
    Store = 0,
    Discard = 1,
}

impl StoreOp {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Store),
            1 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// Apple `MTLLoadAction` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlLoadAction {
    #[default]
    DontCare = 0,
    Load = 1,
    Clear = 2,
}

/// Apple `MTLStoreAction` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlStoreAction {
    #[default]
    DontCare = 0,
    Store = 1,
    MultisampleResolve = 2,
    StoreAndMultisampleResolve = 3,
}

/// `skgpu::graphite::PrimitiveType` (`src/gpu/graphite/DrawTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum PrimitiveType {
    #[default]
    Triangles = 0,
    TriangleStrip = 1,
    Points = 2,
}

impl PrimitiveType {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Triangles),
            1 => Some(Self::TriangleStrip),
            2 => Some(Self::Points),
            _ => None,
        }
    }
}

/// Apple `MTLPrimitiveType` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlPrimitiveType {
    Point = 0,
    Line = 1,
    LineStrip = 2,
    #[default]
    Triangle = 3,
    TriangleStrip = 4,
}

/// Apple `MTLIndexType` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlIndexType {
    #[default]
    UInt16 = 0,
    UInt32 = 1,
}

/// `skgpu::graphite::UniformSlot` (`src/gpu/graphite/DrawTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum UniformSlot {
    #[default]
    CombinedUniforms = 0,
    Storage = 1,
}

impl UniformSlot {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::CombinedUniforms),
            1 => Some(Self::Storage),
            _ => None,
        }
    }
}

/// `skgpu::graphite::AccessPattern` (`src/gpu/graphite/ResourceTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AccessPattern {
    #[default]
    GpuOnly = 0,
    HostVisible = 1,
    GpuOnlyCopySrc = 2,
}

impl AccessPattern {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::GpuOnly),
            1 => Some(Self::HostVisible),
            2 => Some(Self::GpuOnlyCopySrc),
            _ => None,
        }
    }
}

/// `skgpu::graphite::CompareOp` (`src/gpu/graphite/DrawTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CompareOp {
    #[default]
    Always = 0,
    Never = 1,
    Greater = 2,
    GEqual = 3,
    Less = 4,
    LEqual = 5,
    Equal = 6,
    NotEqual = 7,
}

impl CompareOp {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Always),
            1 => Some(Self::Never),
            2 => Some(Self::Greater),
            3 => Some(Self::GEqual),
            4 => Some(Self::Less),
            5 => Some(Self::LEqual),
            6 => Some(Self::Equal),
            7 => Some(Self::NotEqual),
            _ => None,
        }
    }
}

/// `skgpu::graphite::StencilOp` (`src/gpu/graphite/DrawTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum StencilOp {
    #[default]
    Keep = 0,
    Zero = 1,
    Replace = 2,
    Invert = 3,
    IncWrap = 4,
    DecWrap = 5,
    IncClamp = 6,
    DecClamp = 7,
}

impl StencilOp {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Keep),
            1 => Some(Self::Zero),
            2 => Some(Self::Replace),
            3 => Some(Self::Invert),
            4 => Some(Self::IncWrap),
            5 => Some(Self::DecWrap),
            6 => Some(Self::IncClamp),
            7 => Some(Self::DecClamp),
            _ => None,
        }
    }
}

/// `skgpu::graphite::VertexAttribType` (`src/gpu/graphite/DrawTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum VertexAttribType {
    #[default]
    Float = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    Half = 4,
    Half2 = 5,
    Half4 = 6,
    Int2 = 7,
    Int3 = 8,
    Int4 = 9,
    UInt2 = 10,
    Byte = 11,
    Byte2 = 12,
    Byte4 = 13,
    UByte = 14,
    UByte2 = 15,
    UByte4 = 16,
    UByteNorm = 17,
    UByte4Norm = 18,
    Short2 = 19,
    Short4 = 20,
    UShort2 = 21,
    UShort2Norm = 22,
    Int = 23,
    UInt = 24,
    UShortNorm = 25,
    UShort4Norm = 26,
}

pub const VERTEX_ATTRIB_TYPE_COUNT: usize = 27;

impl VertexAttribType {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Float2),
            2 => Some(Self::Float3),
            3 => Some(Self::Float4),
            4 => Some(Self::Half),
            5 => Some(Self::Half2),
            6 => Some(Self::Half4),
            7 => Some(Self::Int2),
            8 => Some(Self::Int3),
            9 => Some(Self::Int4),
            10 => Some(Self::UInt2),
            11 => Some(Self::Byte),
            12 => Some(Self::Byte2),
            13 => Some(Self::Byte4),
            14 => Some(Self::UByte),
            15 => Some(Self::UByte2),
            16 => Some(Self::UByte4),
            17 => Some(Self::UByteNorm),
            18 => Some(Self::UByte4Norm),
            19 => Some(Self::Short2),
            20 => Some(Self::Short4),
            21 => Some(Self::UShort2),
            22 => Some(Self::UShort2Norm),
            23 => Some(Self::Int),
            24 => Some(Self::UInt),
            25 => Some(Self::UShortNorm),
            26 => Some(Self::UShort4Norm),
            _ => None,
        }
    }

    /// Mirrors `VertexAttribTypeSize`.
    pub const fn size_bytes(self) -> usize {
        match self {
            Self::Byte | Self::UByte | Self::UByteNorm => 1,
            Self::Half | Self::Byte2 | Self::UByte2 | Self::UShortNorm => 2,
            Self::Float
            | Self::Half2
            | Self::Byte4
            | Self::UByte4
            | Self::UByte4Norm
            | Self::Short2
            | Self::UShort2
            | Self::UShort2Norm
            | Self::Int
            | Self::UInt => 4,
            Self::Float2 | Self::Half4 | Self::Int2 | Self::UInt2 | Self::Short4 | Self::UShort4Norm => 8,
            Self::Float3 | Self::Int3 => 12,
            Self::Float4 | Self::Int4 => 16,
        }
    }

    /// Mirrors `Attribute::sizeAlign4()`.
    pub const fn size_align4(self) -> usize {
        (self.size_bytes() + 3) & !3
    }
}

/// SDK-independent vertex format ID emitted by `skia-rs-graphite-mtl` and mapped
/// directly to Apple's `MTLVertexFormat*` constants in `GraphiteMtl_rust.mm`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlVertexFormatId {
    #[default]
    Invalid = 0,
    Float = 1,
    Float2 = 2,
    Float3 = 3,
    Float4 = 4,
    Half = 5,
    Half2 = 6,
    Half4 = 7,
    Int2 = 8,
    Int3 = 9,
    Int4 = 10,
    UInt2 = 11,
    Char = 12,
    Char2 = 13,
    Char4 = 14,
    UChar = 15,
    UChar2 = 16,
    UChar4 = 17,
    UCharNormalized = 18,
    UChar4Normalized = 19,
    Short2 = 20,
    Short4 = 21,
    UShort2 = 22,
    UShort2Normalized = 23,
    Int = 24,
    UInt = 25,
    UShortNormalized = 26,
    UShort4Normalized = 27,
}

/// Apple `MTLVertexStepFunction` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlVertexStepFunction {
    #[default]
    Constant = 0,
    PerVertex = 1,
    PerInstance = 2,
}

/// `skgpu::BlendEquation` (`src/gpu/Blend.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendEquation {
    #[default]
    Add = 0,
    Subtract = 1,
    ReverseSubtract = 2,
    Screen = 3,
    Overlay = 4,
    Darken = 5,
    Lighten = 6,
    ColorDodge = 7,
    ColorBurn = 8,
    HardLight = 9,
    SoftLight = 10,
    Difference = 11,
    Exclusion = 12,
    Multiply = 13,
    HslHue = 14,
    HslSaturation = 15,
    HslColor = 16,
    HslLuminosity = 17,
    Illegal = 18,
}

impl BlendEquation {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Add),
            1 => Some(Self::Subtract),
            2 => Some(Self::ReverseSubtract),
            3 => Some(Self::Screen),
            4 => Some(Self::Overlay),
            5 => Some(Self::Darken),
            6 => Some(Self::Lighten),
            7 => Some(Self::ColorDodge),
            8 => Some(Self::ColorBurn),
            9 => Some(Self::HardLight),
            10 => Some(Self::SoftLight),
            11 => Some(Self::Difference),
            12 => Some(Self::Exclusion),
            13 => Some(Self::Multiply),
            14 => Some(Self::HslHue),
            15 => Some(Self::HslSaturation),
            16 => Some(Self::HslColor),
            17 => Some(Self::HslLuminosity),
            18 => Some(Self::Illegal),
            _ => None,
        }
    }
}

/// `skgpu::BlendCoeff` (`src/gpu/Blend.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendCoeff {
    #[default]
    Zero = 0,
    One = 1,
    SC = 2,
    ISC = 3,
    DC = 4,
    IDC = 5,
    SA = 6,
    ISA = 7,
    DA = 8,
    IDA = 9,
    ConstC = 10,
    IConstC = 11,
    S2C = 12,
    IS2C = 13,
    S2A = 14,
    IS2A = 15,
    Illegal = 16,
}

impl BlendCoeff {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Zero),
            1 => Some(Self::One),
            2 => Some(Self::SC),
            3 => Some(Self::ISC),
            4 => Some(Self::DC),
            5 => Some(Self::IDC),
            6 => Some(Self::SA),
            7 => Some(Self::ISA),
            8 => Some(Self::DA),
            9 => Some(Self::IDA),
            10 => Some(Self::ConstC),
            11 => Some(Self::IConstC),
            12 => Some(Self::S2C),
            13 => Some(Self::IS2C),
            14 => Some(Self::S2A),
            15 => Some(Self::IS2A),
            16 => Some(Self::Illegal),
            _ => None,
        }
    }
}

/// Apple `MTLBlendFactor` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlBlendFactor {
    #[default]
    Zero = 0,
    One = 1,
    SourceColor = 2,
    OneMinusSourceColor = 3,
    SourceAlpha = 4,
    OneMinusSourceAlpha = 5,
    DestinationColor = 6,
    OneMinusDestinationColor = 7,
    DestinationAlpha = 8,
    OneMinusDestinationAlpha = 9,
    SourceAlphaSaturated = 10,
    BlendColor = 11,
    OneMinusBlendColor = 12,
    BlendAlpha = 13,
    OneMinusBlendAlpha = 14,
    Source1Color = 15,
    OneMinusSource1Color = 16,
    Source1Alpha = 17,
    OneMinusSource1Alpha = 18,
}

/// Apple `MTLBlendOperation` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlBlendOperation {
    #[default]
    Add = 0,
    Subtract = 1,
    ReverseSubtract = 2,
}

/// Apple `MTLColorWriteMask` (`NSUInteger`).
pub mod mtl_color_write_mask {
    pub const NONE: u32 = 0;
    pub const ALL: u32 = 0xF;
}

/// `SkTileMode` (`include/core/SkTileMode.h`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum TileMode {
    #[default]
    Clamp = 0,
    Repeat = 1,
    Mirror = 2,
    Decal = 3,
}

impl TileMode {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Clamp),
            1 => Some(Self::Repeat),
            2 => Some(Self::Mirror),
            3 => Some(Self::Decal),
            _ => None,
        }
    }
}

/// `SkFilterMode` (`include/core/SkSamplingOptions.h`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum FilterMode {
    #[default]
    Nearest = 0,
    Linear = 1,
}

impl FilterMode {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Nearest),
            1 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// `SkMipmapMode` (`include/core/SkSamplingOptions.h`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MipmapMode {
    #[default]
    None = 0,
    Nearest = 1,
    Linear = 2,
}

impl MipmapMode {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Nearest),
            2 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Apple `MTLCommandBufferStatus` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MtlCommandBufferStatus {
    #[default]
    NotEnqueued = 0,
    Enqueued = 1,
    Committed = 2,
    Scheduled = 3,
    Completed = 4,
    Error = 5,
}

impl MtlCommandBufferStatus {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::NotEnqueued),
            1 => Some(Self::Enqueued),
            2 => Some(Self::Committed),
            3 => Some(Self::Scheduled),
            4 => Some(Self::Completed),
            5 => Some(Self::Error),
            _ => None,
        }
    }
}
