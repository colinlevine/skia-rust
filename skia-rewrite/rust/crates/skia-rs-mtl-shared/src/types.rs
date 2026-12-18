//! Core Apple Metal ABI constants, enums, and Skia-Metal shared metadata types.
//!
//! All numeric discriminants match Apple's `<Metal/Metal.h>` SDK ABI and Skia's
//! `GrTypesPriv.h` / `SkTextureCompressionType.h` / `SkColor.h` / `Swizzle.h`
//! so both Ganesh Metal (`P6B.10`/`P6B.11`) and Graphite Metal (`P6B.12`) can
//! share a single safe-Rust source of truth.

/// Apple `MTLPixelFormat` raw `NSUInteger` values (ABI-stable across macOS/iOS/tvOS).
pub mod mtl_pixel_format {
    pub const INVALID: u32 = 0;
    pub const A8_UNORM: u32 = 1;
    pub const R8_UNORM: u32 = 10;
    pub const R8_UNORM_SRGB: u32 = 11;
    pub const R8_SNORM: u32 = 12;
    pub const R8_UINT: u32 = 13;
    pub const R8_SINT: u32 = 14;
    pub const R16_UNORM: u32 = 20;
    pub const R16_SNORM: u32 = 22;
    pub const R16_UINT: u32 = 23;
    pub const R16_SINT: u32 = 24;
    pub const R16_FLOAT: u32 = 25;
    pub const RG8_UNORM: u32 = 30;
    pub const RG8_UNORM_SRGB: u32 = 31;
    pub const RG8_SNORM: u32 = 32;
    pub const RG8_UINT: u32 = 33;
    pub const RG8_SINT: u32 = 34;
    pub const B5G6R5_UNORM: u32 = 40;
    pub const A1BGR5_UNORM: u32 = 41;
    pub const ABGR4_UNORM: u32 = 42;
    pub const BGR5A1_UNORM: u32 = 43;
    pub const R32_UINT: u32 = 53;
    pub const R32_SINT: u32 = 54;
    pub const R32_FLOAT: u32 = 55;
    pub const RG16_UNORM: u32 = 60;
    pub const RG16_SNORM: u32 = 62;
    pub const RG16_UINT: u32 = 63;
    pub const RG16_SINT: u32 = 64;
    pub const RG16_FLOAT: u32 = 65;
    pub const RGBA8_UNORM: u32 = 70;
    pub const RGBA8_UNORM_SRGB: u32 = 71;
    pub const RGBA8_SNORM: u32 = 72;
    pub const RGBA8_UINT: u32 = 73;
    pub const RGBA8_SINT: u32 = 74;
    pub const BGRA8_UNORM: u32 = 80;
    pub const BGRA8_UNORM_SRGB: u32 = 81;
    pub const RGB10A2_UNORM: u32 = 90;
    pub const RGB10A2_UINT: u32 = 91;
    pub const RG11B10_FLOAT: u32 = 92;
    pub const RGB9E5_FLOAT: u32 = 93;
    pub const BGR10A2_UNORM: u32 = 94;
    pub const RG32_UINT: u32 = 103;
    pub const RG32_SINT: u32 = 104;
    pub const RG32_FLOAT: u32 = 105;
    pub const RGBA16_UNORM: u32 = 110;
    pub const RGBA16_SNORM: u32 = 112;
    pub const RGBA16_UINT: u32 = 113;
    pub const RGBA16_SINT: u32 = 114;
    pub const RGBA16_FLOAT: u32 = 115;
    pub const RGBA32_UINT: u32 = 123;
    pub const RGBA32_SINT: u32 = 124;
    pub const RGBA32_FLOAT: u32 = 125;
    pub const BC1_RGBA: u32 = 130;
    pub const BC1_RGBA_SRGB: u32 = 131;
    pub const ETC2_RGB8: u32 = 180;
    pub const ETC2_RGB8_SRGB: u32 = 181;
    pub const DEPTH16_UNORM: u32 = 250;
    pub const DEPTH32_FLOAT: u32 = 252;
    pub const STENCIL8: u32 = 253;
    pub const DEPTH24_UNORM_STENCIL8: u32 = 255;
    pub const DEPTH32_FLOAT_STENCIL8: u32 = 260;
    pub const X32_STENCIL8: u32 = 261;
    pub const X24_STENCIL8: u32 = 262;
}

/// Apple `MTLGPUFamily` values (`NSInteger`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlGpuFamily {
    Apple1 = 1001,
    Apple2 = 1002,
    Apple3 = 1003,
    Apple4 = 1004,
    Apple5 = 1005,
    Apple6 = 1006,
    Apple7 = 1007,
    Apple8 = 1008,
    Apple9 = 1009,
    Mac1 = 2001,
    Mac2 = 2002,
    Common1 = 3001,
    Common2 = 3002,
    Common3 = 3003,
    MacCatalyst1 = 4001,
    MacCatalyst2 = 4002,
}

impl MtlGpuFamily {
    pub const fn from_raw(raw: i32) -> Option<Self> {
        match raw {
            1001 => Some(Self::Apple1),
            1002 => Some(Self::Apple2),
            1003 => Some(Self::Apple3),
            1004 => Some(Self::Apple4),
            1005 => Some(Self::Apple5),
            1006 => Some(Self::Apple6),
            1007 => Some(Self::Apple7),
            1008 => Some(Self::Apple8),
            1009 => Some(Self::Apple9),
            2001 => Some(Self::Mac1),
            2002 => Some(Self::Mac2),
            3001 => Some(Self::Common1),
            3002 => Some(Self::Common2),
            3003 => Some(Self::Common3),
            4001 => Some(Self::MacCatalyst1),
            4002 => Some(Self::MacCatalyst2),
            _ => None,
        }
    }

    pub const fn is_apple(self) -> bool {
        matches!(
            self,
            Self::Apple1
                | Self::Apple2
                | Self::Apple3
                | Self::Apple4
                | Self::Apple5
                | Self::Apple6
                | Self::Apple7
                | Self::Apple8
                | Self::Apple9
        )
    }

    pub const fn is_mac(self) -> bool {
        matches!(
            self,
            Self::Mac1 | Self::Mac2 | Self::MacCatalyst1 | Self::MacCatalyst2
        )
    }

    pub const fn is_common(self) -> bool {
        matches!(self, Self::Common1 | Self::Common2 | Self::Common3)
    }

    pub const fn group(self) -> i32 {
        match self {
            Self::Apple1 | Self::Mac1 | Self::Common1 | Self::MacCatalyst1 => 1,
            Self::Apple2 | Self::Mac2 | Self::Common2 | Self::MacCatalyst2 => 2,
            Self::Apple3 | Self::Common3 => 3,
            Self::Apple4 => 4,
            Self::Apple5 => 5,
            Self::Apple6 => 6,
            Self::Apple7 => 7,
            Self::Apple8 => 8,
            Self::Apple9 => 9,
        }
    }
}

/// Apple `MTLStorageMode` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlStorageMode {
    Shared = 0,
    Managed = 1,
    Private = 2,
    Memoryless = 3,
}

/// Apple `MTLTextureUsage` bitmask constants (`NSUInteger`).
pub mod mtl_texture_usage {
    pub const UNKNOWN: u32 = 0x0000;
    pub const SHADER_READ: u32 = 0x0001;
    pub const SHADER_WRITE: u32 = 0x0002;
    pub const RENDER_TARGET: u32 = 0x0004;
    pub const PIXEL_FORMAT_VIEW: u32 = 0x0010;
}

/// Apple `MTLTextureType` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlTextureType {
    Type2D = 2,
    Type2DMultisample = 4,
}

/// Apple `MTLResourceOptions` bitmask constants (`NSUInteger`).
pub mod mtl_resource_options {
    pub const STORAGE_MODE_SHIFT: u32 = 4;
    pub const STORAGE_MODE_SHARED: u32 = 0 << STORAGE_MODE_SHIFT;
    pub const STORAGE_MODE_MANAGED: u32 = 1 << STORAGE_MODE_SHIFT;
    pub const STORAGE_MODE_PRIVATE: u32 = 2 << STORAGE_MODE_SHIFT;
    pub const STORAGE_MODE_MEMORYLESS: u32 = 3 << STORAGE_MODE_SHIFT;
}

/// Apple `MTLCompareFunction` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlCompareFunction {
    Never = 0,
    Less = 1,
    Equal = 2,
    LessEqual = 3,
    Greater = 4,
    NotEqual = 5,
    GreaterEqual = 6,
    Always = 7,
}

/// Apple `MTLStencilOperation` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlStencilOperation {
    Keep = 0,
    Zero = 1,
    Replace = 2,
    IncrementClamp = 3,
    DecrementClamp = 4,
    Invert = 5,
    IncrementWrap = 6,
    DecrementWrap = 7,
}

/// Apple `MTLSamplerMinMagFilter` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlSamplerMinMagFilter {
    Nearest = 0,
    Linear = 1,
}

/// Apple `MTLSamplerMipFilter` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlSamplerMipFilter {
    NotMipmapped = 0,
    Nearest = 1,
    Linear = 2,
}

/// Apple `MTLSamplerAddressMode` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlSamplerAddressMode {
    ClampToEdge = 0,
    MirrorClampToEdge = 1,
    Repeat = 2,
    MirrorRepeat = 3,
    ClampToZero = 4,
    ClampToBorderColor = 5,
}

/// Apple `MTLLanguageVersion` constants.
pub mod mtl_language_version {
    pub const V2_0: u32 = 2 << 16;
}

/// `GrMtlErrorCode` values.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlErrorCode {
    Timeout = 1,
}

/// `SkColorChannelFlag` bitmasks matching `include/core/SkColor.h`.
pub mod color_channel_flags {
    pub const NONE: u32 = 0;
    pub const RED: u32 = 1 << 0;
    pub const GREEN: u32 = 1 << 1;
    pub const BLUE: u32 = 1 << 2;
    pub const ALPHA: u32 = 1 << 3;
    pub const GRAY: u32 = 0x10;
    pub const RG: u32 = RED | GREEN;
    pub const RGB: u32 = RG | BLUE;
    pub const RGBA: u32 = RGB | ALPHA;
}

/// `SkTextureCompressionType` matching `include/core/SkTextureCompressionType.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureCompressionType {
    None = 0,
    Etc2Rgb8Unorm = 1,
    Bc1Rgb8Unorm = 2,
    Bc1Rgba8Unorm = 3,
}

impl TextureCompressionType {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Etc2Rgb8Unorm),
            2 => Some(Self::Bc1Rgb8Unorm),
            3 => Some(Self::Bc1Rgba8Unorm),
            _ => None,
        }
    }

    /// Mirrors `SkTextureCompressionTypeIsOpaque`.
    pub const fn is_opaque(self) -> bool {
        match self {
            Self::None => true,
            Self::Etc2Rgb8Unorm | Self::Bc1Rgb8Unorm => true,
            Self::Bc1Rgba8Unorm => false,
        }
    }
}

/// `GrColorType` matching `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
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

pub const GR_COLOR_TYPE_COUNT: usize = 37;

impl GrColorType {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Unknown),
            1 => Some(Self::Alpha8),
            2 => Some(Self::Bgr565),
            3 => Some(Self::Rgb565),
            4 => Some(Self::Abgr4444),
            5 => Some(Self::Rgba8888),
            6 => Some(Self::Rgba8888Srgb),
            7 => Some(Self::Rgb888x),
            8 => Some(Self::Rg88),
            9 => Some(Self::Bgra8888),
            10 => Some(Self::Bgr888x),
            11 => Some(Self::Rgba1010102),
            12 => Some(Self::Bgra1010102),
            13 => Some(Self::Rgb101010x),
            14 => Some(Self::Rgba10x6),
            15 => Some(Self::Gray8),
            16 => Some(Self::GrayAlpha88),
            17 => Some(Self::AlphaF16),
            18 => Some(Self::RgbaF16),
            19 => Some(Self::RgbF16F16F16x),
            20 => Some(Self::RgbaF16Clamped),
            21 => Some(Self::RgbaF32),
            22 => Some(Self::Alpha16),
            23 => Some(Self::Rg1616),
            24 => Some(Self::RgF16),
            25 => Some(Self::Rgba16161616),
            26 => Some(Self::Alpha8xxx),
            27 => Some(Self::AlphaF32xxx),
            28 => Some(Self::Gray8xxx),
            29 => Some(Self::R8xxx),
            30 => Some(Self::Rgb888),
            31 => Some(Self::R8),
            32 => Some(Self::R16),
            33 => Some(Self::RF16),
            34 => Some(Self::GrayF16),
            35 => Some(Self::Bgra4444),
            36 => Some(Self::Argb4444),
            _ => None,
        }
    }

    /// Mirrors `GrColorTypeBytesPerPixel`.
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Unknown => 0,
            Self::Alpha8 | Self::Gray8 | Self::R8 => 1,
            Self::Bgr565
            | Self::Rgb565
            | Self::Abgr4444
            | Self::Rg88
            | Self::GrayAlpha88
            | Self::AlphaF16
            | Self::Alpha16
            | Self::R16
            | Self::RF16
            | Self::GrayF16
            | Self::Bgra4444
            | Self::Argb4444 => 2,
            Self::Rgb888 => 3,
            Self::Rgba8888
            | Self::Rgba8888Srgb
            | Self::Rgb888x
            | Self::Bgra8888
            | Self::Bgr888x
            | Self::Rgba1010102
            | Self::Bgra1010102
            | Self::Rgb101010x
            | Self::Alpha8xxx
            | Self::Gray8xxx
            | Self::R8xxx
            | Self::Rg1616
            | Self::RgF16 => 4,
            Self::Rgba10x6
            | Self::RgbaF16
            | Self::RgbF16F16F16x
            | Self::RgbaF16Clamped
            | Self::Rgba16161616 => 8,
            Self::RgbaF32 | Self::AlphaF32xxx => 16,
        }
    }
}

/// `GrColorTypeEncoding` matching `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrColorTypeEncoding {
    Unorm = 0,
    SrgbUnorm = 1,
    Float = 2,
}

/// `GrColorFormatDesc` value representation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GrColorFormatDesc {
    pub r_bits: i32,
    pub g_bits: i32,
    pub b_bits: i32,
    pub a_bits: i32,
    pub gray_bits: i32,
    pub encoding: GrColorTypeEncoding,
}

impl GrColorFormatDesc {
    pub const fn invalid() -> Self {
        Self {
            r_bits: 0,
            g_bits: 0,
            b_bits: 0,
            a_bits: 0,
            gray_bits: 0,
            encoding: GrColorTypeEncoding::Unorm,
        }
    }

    pub const fn make_rgba(rgba: i32, encoding: GrColorTypeEncoding) -> Self {
        Self {
            r_bits: rgba,
            g_bits: rgba,
            b_bits: rgba,
            a_bits: rgba,
            gray_bits: 0,
            encoding,
        }
    }

    pub const fn make_rgba_rgb_a(rgb: i32, a: i32, encoding: GrColorTypeEncoding) -> Self {
        Self {
            r_bits: rgb,
            g_bits: rgb,
            b_bits: rgb,
            a_bits: a,
            gray_bits: 0,
            encoding,
        }
    }

    pub const fn make_rgb_3(r: i32, g: i32, b: i32, encoding: GrColorTypeEncoding) -> Self {
        Self {
            r_bits: r,
            g_bits: g,
            b_bits: b,
            a_bits: 0,
            gray_bits: 0,
            encoding,
        }
    }

    pub const fn make_alpha(a: i32, encoding: GrColorTypeEncoding) -> Self {
        Self {
            r_bits: 0,
            g_bits: 0,
            b_bits: 0,
            a_bits: a,
            gray_bits: 0,
            encoding,
        }
    }

    pub const fn make_r(r: i32, encoding: GrColorTypeEncoding) -> Self {
        Self {
            r_bits: r,
            g_bits: 0,
            b_bits: 0,
            a_bits: 0,
            gray_bits: 0,
            encoding,
        }
    }

    pub const fn make_rg(rg: i32, encoding: GrColorTypeEncoding) -> Self {
        Self {
            r_bits: rg,
            g_bits: rg,
            b_bits: 0,
            a_bits: 0,
            gray_bits: 0,
            encoding,
        }
    }

    pub const fn is_valid(&self) -> bool {
        self.r_bits != 0
            || self.g_bits != 0
            || self.b_bits != 0
            || self.a_bits != 0
            || self.gray_bits != 0
    }
}

/// Compact 16-bit `skgpu::Swizzle` key encoding (`src/gpu/Swizzle.h`).
///
/// Each 4-bit nibble encodes `'r'=0, 'g'=1, 'b'=2, 'a'=3, '0'=4, '1'=5`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SwizzleKey(pub u16);

impl SwizzleKey {
    pub const RGBA: Self = Self(0x3210);
    pub const RGB1: Self = Self(0x5210);
    pub const ZERO_ZERO_ZERO_R: Self = Self(0x0444);
    pub const A_ZERO_ZERO_ZERO: Self = Self(0x4443);
    pub const RRR1: Self = Self(0x5000);

    pub const fn from_chars(c: [char; 4]) -> Self {
        let mut key = 0u16;
        let mut i = 0usize;
        while i < 4 {
            let v = match c[i] {
                'r' => 0u16,
                'g' => 1u16,
                'b' => 2u16,
                'a' => 3u16,
                '0' => 4u16,
                '1' => 5u16,
                _ => 0u16,
            };
            key |= v << (4 * i);
            i += 1;
        }
        Self(key)
    }

    pub const fn to_chars(self) -> [char; 4] {
        let mut out = ['r'; 4];
        let mut i = 0usize;
        while i < 4 {
            let nibble = (self.0 >> (4 * i)) & 0xf;
            out[i] = match nibble {
                0 => 'r',
                1 => 'g',
                2 => 'b',
                3 => 'a',
                4 => '0',
                5 => '1',
                _ => 'r',
            };
            i += 1;
        }
        out
    }
}

impl Default for SwizzleKey {
    fn default() -> Self {
        Self::RGBA
    }
}

/// Mirrors `GrMtlTextureSpec` (`src/gpu/ganesh/mtl/GrMtlTypesPriv.h`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlTextureSpec {
    pub format: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

/// Mirrors `GrMtlSurfaceInfo` (`include/gpu/ganesh/mtl/GrMtlTypes.h`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlSurfaceInfo {
    pub sample_count: u32,
    pub level_count: u32,
    pub is_protected: bool,
    pub format: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

impl Default for MtlSurfaceInfo {
    fn default() -> Self {
        Self {
            sample_count: 1,
            level_count: 0,
            is_protected: false,
            format: mtl_pixel_format::INVALID,
            usage: mtl_texture_usage::UNKNOWN,
            storage_mode: MtlStorageMode::Shared as u32,
        }
    }
}

/// Mirrors `GrMtlTextureSpecToSurfaceInfo` (`src/gpu/ganesh/mtl/GrMtlTypesPriv.mm`).
pub const fn texture_spec_to_surface_info(
    spec: MtlTextureSpec,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> MtlSurfaceInfo {
    MtlSurfaceInfo {
        sample_count,
        level_count,
        is_protected,
        format: spec.format,
        usage: spec.usage,
        storage_mode: spec.storage_mode,
    }
}
