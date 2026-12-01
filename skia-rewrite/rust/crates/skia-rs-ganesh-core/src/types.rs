//! Shared Ganesh core enums, color type descriptors, and format helpers matching
//! `include/gpu/ganesh/GrTypes.h` and `include/private/gpu/ganesh/GrTypesPriv.h`.

/// Channel flag constants matching `SkColorChannelFlag` in `include/core/SkColor.h`.
pub const RED_CHANNEL_FLAG: u32 = 1 << 0;
pub const GREEN_CHANNEL_FLAG: u32 = 1 << 1;
pub const BLUE_CHANNEL_FLAG: u32 = 1 << 2;
pub const ALPHA_CHANNEL_FLAG: u32 = 1 << 3;
pub const GRAY_CHANNEL_FLAG: u32 = 1 << 4;
pub const RG_CHANNEL_FLAGS: u32 = RED_CHANNEL_FLAG | GREEN_CHANNEL_FLAG;
pub const RGB_CHANNEL_FLAGS: u32 = RED_CHANNEL_FLAG | GREEN_CHANNEL_FLAG | BLUE_CHANNEL_FLAG;
pub const RGBA_CHANNEL_FLAGS: u32 = RGB_CHANNEL_FLAGS | ALPHA_CHANNEL_FLAG;
pub const GRAY_ALPHA_CHANNEL_FLAGS: u32 = GRAY_CHANNEL_FLAG | ALPHA_CHANNEL_FLAG;

/// Matches `GrBackendApi` in `include/gpu/ganesh/GrTypes.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrBackendApi {
    OpenGL = 0,
    Vulkan = 1,
    Metal = 2,
    Direct3D = 3,
    Mock = 4,
    Unsupported = 5,
}

impl GrBackendApi {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::OpenGL),
            1 => Some(Self::Vulkan),
            2 => Some(Self::Metal),
            3 => Some(Self::Direct3D),
            4 => Some(Self::Mock),
            5 => Some(Self::Unsupported),
            _ => None,
        }
    }

    pub const fn to_str(self) -> &'static str {
        match self {
            Self::OpenGL => "OpenGL",
            Self::Vulkan => "Vulkan",
            Self::Metal => "Metal",
            Self::Direct3D => "Direct3D",
            Self::Mock => "Mock",
            Self::Unsupported => "Unsupported",
        }
    }
}

/// Matches `GrTextureType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrTextureType {
    None = 0,
    Texture2D = 1,
    Rectangle = 2,
    External = 3,
}

impl GrTextureType {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Texture2D),
            2 => Some(Self::Rectangle),
            3 => Some(Self::External),
            _ => None,
        }
    }
}

/// Matches `GrSurfaceOrigin` in `include/gpu/ganesh/GrTypes.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrSurfaceOrigin {
    TopLeft = 0,
    BottomLeft = 1,
}

impl GrSurfaceOrigin {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::TopLeft),
            1 => Some(Self::BottomLeft),
            _ => None,
        }
    }

    pub const fn to_str(self) -> &'static str {
        match self {
            Self::TopLeft => "kTopLeft",
            Self::BottomLeft => "kBottomLeft",
        }
    }
}

/// Matches `SkTextureCompressionType` in `include/core/SkTextureCompressionType.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureCompressionType {
    None = 0,
    Etc2Rgb8Unorm = 1,
    Bc1Rgb8Unorm = 2,
    Bc1Rgba8Unorm = 3,
}

pub const TEXTURE_COMPRESSION_TYPE_COUNT: usize = 4;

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

    pub const fn is_opaque(self) -> bool {
        match self {
            Self::None => true,
            Self::Etc2Rgb8Unorm => true,
            Self::Bc1Rgb8Unorm => true,
            Self::Bc1Rgba8Unorm => false,
        }
    }

    pub const fn block_size_bytes(self) -> usize {
        match self {
            Self::None => 0,
            Self::Etc2Rgb8Unorm | Self::Bc1Rgb8Unorm | Self::Bc1Rgba8Unorm => 8,
        }
    }

    pub const fn to_str(self) -> &'static str {
        match self {
            Self::None => "kNone",
            Self::Etc2Rgb8Unorm => "kETC2_RGB8_UNORM",
            Self::Bc1Rgb8Unorm => "kBC1_RGB8_UNORM",
            Self::Bc1Rgba8Unorm => "kBC1_RGBA8_UNORM",
        }
    }
}

/// Matches `GrColorTypeEncoding` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrColorTypeEncoding {
    Unorm = 0,
    SrgbUnorm = 1,
    Float = 2,
}

/// Matches `GrClampType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrClampType {
    Auto = 0,
    Manual = 1,
    None = 2,
}

/// Matches `GrColorFormatDesc` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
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

    pub const fn rgba(rgba: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: rgba, g_bits: rgba, b_bits: rgba, a_bits: rgba, gray_bits: 0, encoding }
    }

    pub const fn rgba_split(rgb: i32, a: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: rgb, g_bits: rgb, b_bits: rgb, a_bits: a, gray_bits: 0, encoding }
    }

    pub const fn rgb(rgb: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: rgb, g_bits: rgb, b_bits: rgb, a_bits: 0, gray_bits: 0, encoding }
    }

    pub const fn rgb_split(r: i32, g: i32, b: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: r, g_bits: g, b_bits: b, a_bits: 0, gray_bits: 0, encoding }
    }

    pub const fn alpha(a: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: 0, g_bits: 0, b_bits: 0, a_bits: a, gray_bits: 0, encoding }
    }

    pub const fn r(r: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: r, g_bits: 0, b_bits: 0, a_bits: 0, gray_bits: 0, encoding }
    }

    pub const fn rg(rg: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: rg, g_bits: rg, b_bits: 0, a_bits: 0, gray_bits: 0, encoding }
    }

    pub const fn gray(gray_bits: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: 0, g_bits: 0, b_bits: 0, a_bits: 0, gray_bits, encoding }
    }

    pub const fn gray_alpha(gray_alpha: i32, encoding: GrColorTypeEncoding) -> Self {
        Self { r_bits: 0, g_bits: 0, b_bits: 0, a_bits: 0, gray_bits: gray_alpha, encoding }
    }
}

/// Matches `GrColorType` in `include/private/gpu/ganesh/GrTypesPriv.h`.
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
            | Self::Argb4444
            | Self::Bgra4444 => 2,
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
            | Self::RgbaF16Clamped
            | Self::RgbF16F16F16x
            | Self::Rgba16161616 => 8,
            Self::RgbaF32 | Self::AlphaF32xxx => 16,
        }
    }

    pub const fn channel_flags(self) -> u32 {
        match self {
            Self::Unknown => 0,
            Self::Alpha8
            | Self::AlphaF16
            | Self::Alpha8xxx
            | Self::AlphaF32xxx
            | Self::Alpha16 => ALPHA_CHANNEL_FLAG,
            Self::Bgr565
            | Self::Rgb565
            | Self::Rgb888x
            | Self::Bgr888x
            | Self::Rgb101010x
            | Self::RgbF16F16F16x
            | Self::Rgb888 => RGB_CHANNEL_FLAGS,
            Self::Abgr4444
            | Self::Rgba8888
            | Self::Rgba8888Srgb
            | Self::Bgra8888
            | Self::Rgba1010102
            | Self::Bgra1010102
            | Self::Rgba10x6
            | Self::RgbaF16
            | Self::RgbaF16Clamped
            | Self::RgbaF32
            | Self::Rgba16161616
            | Self::Argb4444
            | Self::Bgra4444 => RGBA_CHANNEL_FLAGS,
            Self::Rg88 | Self::Rg1616 | Self::RgF16 => RG_CHANNEL_FLAGS,
            Self::Gray8 | Self::Gray8xxx | Self::GrayF16 => GRAY_CHANNEL_FLAG,
            Self::GrayAlpha88 => GRAY_ALPHA_CHANNEL_FLAGS,
            Self::R8xxx | Self::R8 | Self::R16 | Self::RF16 => RED_CHANNEL_FLAG,
        }
    }

    pub const fn desc(self) -> GrColorFormatDesc {
        use GrColorTypeEncoding::*;
        match self {
            Self::Unknown => GrColorFormatDesc::invalid(),
            Self::Alpha8 => GrColorFormatDesc::alpha(8, Unorm),
            Self::Bgr565 | Self::Rgb565 => GrColorFormatDesc::rgb_split(5, 6, 5, Unorm),
            Self::Abgr4444 | Self::Argb4444 | Self::Bgra4444 => GrColorFormatDesc::rgba(4, Unorm),
            Self::Rgba8888 | Self::Bgra8888 => GrColorFormatDesc::rgba(8, Unorm),
            Self::Rgba8888Srgb => GrColorFormatDesc::rgba(8, SrgbUnorm),
            Self::Rgb888x | Self::Bgr888x | Self::Rgb888 => GrColorFormatDesc::rgb(8, Unorm),
            Self::Rg88 => GrColorFormatDesc::rg(8, Unorm),
            Self::Rgba1010102 | Self::Bgra1010102 => GrColorFormatDesc::rgba_split(10, 2, Unorm),
            Self::Rgb101010x => GrColorFormatDesc::rgb(10, Unorm),
            Self::Rgba10x6 => GrColorFormatDesc::rgba(10, Unorm),
            Self::Gray8 | Self::Gray8xxx => GrColorFormatDesc::gray(8, Unorm),
            Self::GrayAlpha88 => GrColorFormatDesc::gray_alpha(8, Unorm),
            Self::AlphaF16 => GrColorFormatDesc::alpha(16, Float),
            Self::RgbaF16 | Self::RgbaF16Clamped => GrColorFormatDesc::rgba(16, Float),
            Self::RgbF16F16F16x => GrColorFormatDesc::rgb(16, Float),
            Self::RgbaF32 => GrColorFormatDesc::rgba(32, Float),
            Self::Alpha8xxx => GrColorFormatDesc::alpha(8, Unorm),
            Self::AlphaF32xxx => GrColorFormatDesc::alpha(32, Float),
            Self::R8xxx | Self::R8 => GrColorFormatDesc::r(8, Unorm),
            Self::Alpha16 => GrColorFormatDesc::alpha(16, Unorm),
            Self::Rg1616 => GrColorFormatDesc::rg(16, Unorm),
            Self::Rgba16161616 => GrColorFormatDesc::rgba(16, Unorm),
            Self::RgF16 => GrColorFormatDesc::rg(16, Float),
            Self::R16 => GrColorFormatDesc::r(16, Unorm),
            Self::RF16 => GrColorFormatDesc::r(16, Float),
            Self::GrayF16 => GrColorFormatDesc::gray(16, Float),
        }
    }

    pub const fn clamp_type(self) -> GrClampType {
        match self.desc().encoding {
            GrColorTypeEncoding::Unorm | GrColorTypeEncoding::SrgbUnorm => GrClampType::Auto,
            GrColorTypeEncoding::Float => {
                if matches!(self, Self::RgbaF16Clamped) {
                    GrClampType::Manual
                } else {
                    GrClampType::None
                }
            }
        }
    }

    pub const fn is_alpha_only(self) -> bool {
        self.channel_flags() == ALPHA_CHANNEL_FLAG
    }

    pub const fn has_alpha(self) -> bool {
        (self.channel_flags() & ALPHA_CHANNEL_FLAG) != 0
    }

    pub const fn to_str(self) -> &'static str {
        match self {
            Self::Unknown => "kUnknown",
            Self::Alpha8 => "kAlpha_8",
            Self::Bgr565 => "kBGR_565",
            Self::Rgb565 => "kRGB_565",
            Self::Abgr4444 => "kABGR_4444",
            Self::Rgba8888 => "kRGBA_8888",
            Self::Rgba8888Srgb => "kRGBA_8888_SRGB",
            Self::Rgb888x => "kRGB_888x",
            Self::Rg88 => "kRG_88",
            Self::Bgra8888 => "kBGRA_8888",
            Self::Bgr888x => "kBGR_888x",
            Self::Rgba1010102 => "kRGBA_1010102",
            Self::Bgra1010102 => "kBGRA_1010102",
            Self::Rgb101010x => "kRGB_101010x",
            Self::Rgba10x6 => "kRGBA_10x6",
            Self::Gray8 => "kGray_8",
            Self::GrayAlpha88 => "kGrayAlpha_88",
            Self::AlphaF16 => "kAlpha_F16",
            Self::RgbaF16 => "kRGBA_F16",
            Self::RgbaF16Clamped => "kRGBA_F16_Clamped",
            Self::RgbF16F16F16x => "kRGB_F16F16F16x",
            Self::RgbaF32 => "kRGBA_F32",
            Self::Alpha8xxx => "kAlpha_8xxx",
            Self::AlphaF32xxx => "kAlpha_F32xxx",
            Self::Gray8xxx => "kGray_8xxx",
            Self::R8xxx => "kR_8xxx",
            Self::Alpha16 => "kAlpha_16",
            Self::Rg1616 => "kRG_1616",
            Self::Rgba16161616 => "kRGBA_16161616",
            Self::RgF16 => "kRG_F16",
            Self::Rgb888 => "kRGB_888",
            Self::R8 => "kR_8",
            Self::R16 => "kR_16",
            Self::RF16 => "kR_F16",
            Self::GrayF16 => "kGray_F16",
            Self::Argb4444 => "kARGB_4444",
            Self::Bgra4444 => "kBGRA_4444",
        }
    }
}

/// Matches `GrMipmapStatus` in `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrMipmapStatus {
    NotAllocated = 0,
    Dirty = 1,
    Valid = 2,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_type_roundtrip_and_properties() {
        for v in 0..(GR_COLOR_TYPE_COUNT as u32) {
            let ct = GrColorType::from_u32(v).expect("valid color type");
            assert_eq!(ct as u32, v);
            assert!(!ct.to_str().is_empty());
        }
        assert!(GrColorType::from_u32(GR_COLOR_TYPE_COUNT as u32).is_none());
        assert_eq!(GrColorType::Rgba8888.bytes_per_pixel(), 4);
        assert_eq!(GrColorType::Rgb888.bytes_per_pixel(), 3);
        assert_eq!(GrColorType::RgbaF32.bytes_per_pixel(), 16);
        assert_eq!(GrColorType::RgbaF16Clamped.clamp_type(), GrClampType::Manual);
        assert_eq!(GrColorType::RgbaF16.clamp_type(), GrClampType::None);
        assert_eq!(GrColorType::Rgba8888Srgb.clamp_type(), GrClampType::Auto);
        assert!(GrColorType::Alpha8.is_alpha_only());
        assert!(!GrColorType::Rgba8888.is_alpha_only());
        assert!(GrColorType::Rgba8888.has_alpha());
    }
}
