//! Safe Rust port of `src/gpu/graphite/TextureFormat.cpp` and `src/gpu/graphite/TextureFormat.h`.

use skia_rs_color::image_info::{
    color_type_channel_flags, ColorType, COLOR_CHANNEL_FLAGS_RG, COLOR_CHANNEL_FLAGS_RGB,
    COLOR_CHANNEL_FLAGS_RGBA, COLOR_CHANNEL_FLAG_ALPHA, COLOR_CHANNEL_FLAG_GRAY,
    COLOR_CHANNEL_FLAG_RED,
};
use skia_rs_gpu_shared::data_utils::TextureCompressionType;
use skia_rs_gpu_shared::swizzle::Swizzle;

/// Matches `skgpu::graphite::TextureFormat : uint8_t`.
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
    RGB8sRGB = 17,
    BGR10XR = 18,
    // 4 channel
    RGBA8 = 19,
    RGBA16 = 20,
    RGBA16F = 21,
    RGBA32F = 22,
    RGB10A2 = 23,
    RGBA10x6 = 24,
    RGBA8sRGB = 25,
    BGRA8 = 26,
    BGR10A2 = 27,
    BGRA8sRGB = 28,
    ABGR4 = 29,
    ARGB4 = 30,
    BGRA10x6XR = 31,
    // Compressed
    RGB8ETC2 = 32,
    RGB8ETC2sRGB = 33,
    RGB8BC1 = 34,
    RGBA8BC1 = 35,
    RGBA8BC1sRGB = 36,
    // Multi-planar
    YUV8P2_420 = 37,
    YUV8P3_420 = 38,
    YUV10x6P2_420 = 39,
    YUV8P2_422 = 40,
    YUV8P3_422 = 41,
    YUV10x6P2_422 = 42,
    YUV8P2_444 = 43,
    YUV8P3_444 = 44,
    YUV10x6P2_444 = 45,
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
    #[inline]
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
            17 => Some(Self::RGB8sRGB),
            18 => Some(Self::BGR10XR),
            19 => Some(Self::RGBA8),
            20 => Some(Self::RGBA16),
            21 => Some(Self::RGBA16F),
            22 => Some(Self::RGBA32F),
            23 => Some(Self::RGB10A2),
            24 => Some(Self::RGBA10x6),
            25 => Some(Self::RGBA8sRGB),
            26 => Some(Self::BGRA8),
            27 => Some(Self::BGR10A2),
            28 => Some(Self::BGRA8sRGB),
            29 => Some(Self::ABGR4),
            30 => Some(Self::ARGB4),
            31 => Some(Self::BGRA10x6XR),
            32 => Some(Self::RGB8ETC2),
            33 => Some(Self::RGB8ETC2sRGB),
            34 => Some(Self::RGB8BC1),
            35 => Some(Self::RGBA8BC1),
            36 => Some(Self::RGBA8BC1sRGB),
            37 => Some(Self::YUV8P2_420),
            38 => Some(Self::YUV8P3_420),
            39 => Some(Self::YUV10x6P2_420),
            40 => Some(Self::YUV8P2_422),
            41 => Some(Self::YUV8P3_422),
            42 => Some(Self::YUV10x6P2_422),
            43 => Some(Self::YUV8P2_444),
            44 => Some(Self::YUV8P3_444),
            45 => Some(Self::YUV10x6P2_444),
            46 => Some(Self::External),
            47 => Some(Self::S8),
            48 => Some(Self::D16),
            49 => Some(Self::D32F),
            50 => Some(Self::D24S8),
            51 => Some(Self::D32FS8),
            _ => None,
        }
    }
}

/// Bitmask constants matching `skgpu::graphite::FormatXferOp : uint8_t`.
pub mod format_xfer_op {
    pub const IDENTITY: u8 = 0x0;
    pub const SWAP_RB: u8 = 0x1;
    pub const DROP_ALPHA: u8 = 0x2;
    pub const DISABLED: u8 = 0x4;
}

/// Exact port of `skgpu::graphite::TextureFormatName`.
/// Note: upstream returns `"RBGA16"` for `kRGBA16`; preserved verbatim for bit-exact parity.
pub const fn texture_format_name(format: TextureFormat) -> &'static str {
    use TextureFormat as TF;
    match format {
        TF::Unsupported => "Unsupported",
        TF::R8 => "R8",
        TF::R16 => "R16",
        TF::R16F => "R16F",
        TF::R32F => "R32F",
        TF::A8 => "A8",
        TF::RG8 => "RG8",
        TF::RG16 => "RG16",
        TF::RG16F => "RG16F",
        TF::RG32F => "RG32F",
        TF::RGB8 => "RGB8",
        TF::BGR8 => "BGR8",
        TF::B5G6R5 => "B5_G6_R5",
        TF::R5G6B5 => "R5_G6_B5",
        TF::RGB16 => "RGB16",
        TF::RGB16F => "RGB16F",
        TF::RGB32F => "RGB32F",
        TF::RGB8sRGB => "RGB8_sRGB",
        TF::BGR10XR => "BGR10_XR",
        TF::RGBA8 => "RGBA8",
        TF::RGBA16 => "RBGA16",
        TF::RGBA16F => "RGBA16F",
        TF::RGBA32F => "RGBA32F",
        TF::RGB10A2 => "RGB10_A2",
        TF::RGBA10x6 => "RGBA10x6",
        TF::RGBA8sRGB => "RGBA8_sRGB",
        TF::BGRA8 => "BGRA8",
        TF::BGR10A2 => "BGR10_A2",
        TF::BGRA8sRGB => "BGRA8_sRGB",
        TF::ABGR4 => "ABGR4",
        TF::ARGB4 => "ARGB4",
        TF::BGRA10x6XR => "BGRA10x6_XR",
        TF::RGB8ETC2 => "RGB8_ETC2",
        TF::RGB8ETC2sRGB => "RGB8_ETC2_sRGB",
        TF::RGB8BC1 => "RGB8_BC1",
        TF::RGBA8BC1 => "RGBA8_BC1",
        TF::RGBA8BC1sRGB => "RGBA8_BC1_sRGB",
        TF::YUV8P2_420 => "YUV8_P2_420",
        TF::YUV8P3_420 => "YUV8_P3_420",
        TF::YUV10x6P2_420 => "YUV10x6_P2_420",
        TF::YUV8P2_422 => "YUV8_P2_422",
        TF::YUV8P3_422 => "YUV8_P3_422",
        TF::YUV10x6P2_422 => "YUV10x6_P2_422",
        TF::YUV8P2_444 => "YUV8_P2_444",
        TF::YUV8P3_444 => "YUV8_P3_444",
        TF::YUV10x6P2_444 => "YUV10x6_P2_444",
        TF::External => "External",
        TF::S8 => "S8",
        TF::D16 => "D16",
        TF::D32F => "D32F",
        TF::D24S8 => "D24_S8",
        TF::D32FS8 => "D32F_S8",
    }
}

/// NUL-terminated static byte slices for zero-allocation C `const char*` FFI return.
pub const fn texture_format_name_cstr(format: TextureFormat) -> &'static [u8] {
    use TextureFormat as TF;
    match format {
        TF::Unsupported => b"Unsupported\0",
        TF::R8 => b"R8\0",
        TF::R16 => b"R16\0",
        TF::R16F => b"R16F\0",
        TF::R32F => b"R32F\0",
        TF::A8 => b"A8\0",
        TF::RG8 => b"RG8\0",
        TF::RG16 => b"RG16\0",
        TF::RG16F => b"RG16F\0",
        TF::RG32F => b"RG32F\0",
        TF::RGB8 => b"RGB8\0",
        TF::BGR8 => b"BGR8\0",
        TF::B5G6R5 => b"B5_G6_R5\0",
        TF::R5G6B5 => b"R5_G6_B5\0",
        TF::RGB16 => b"RGB16\0",
        TF::RGB16F => b"RGB16F\0",
        TF::RGB32F => b"RGB32F\0",
        TF::RGB8sRGB => b"RGB8_sRGB\0",
        TF::BGR10XR => b"BGR10_XR\0",
        TF::RGBA8 => b"RGBA8\0",
        TF::RGBA16 => b"RBGA16\0",
        TF::RGBA16F => b"RGBA16F\0",
        TF::RGBA32F => b"RGBA32F\0",
        TF::RGB10A2 => b"RGB10_A2\0",
        TF::RGBA10x6 => b"RGBA10x6\0",
        TF::RGBA8sRGB => b"RGBA8_sRGB\0",
        TF::BGRA8 => b"BGRA8\0",
        TF::BGR10A2 => b"BGR10_A2\0",
        TF::BGRA8sRGB => b"BGRA8_sRGB\0",
        TF::ABGR4 => b"ABGR4\0",
        TF::ARGB4 => b"ARGB4\0",
        TF::BGRA10x6XR => b"BGRA10x6_XR\0",
        TF::RGB8ETC2 => b"RGB8_ETC2\0",
        TF::RGB8ETC2sRGB => b"RGB8_ETC2_sRGB\0",
        TF::RGB8BC1 => b"RGB8_BC1\0",
        TF::RGBA8BC1 => b"RGBA8_BC1\0",
        TF::RGBA8BC1sRGB => b"RGBA8_BC1_sRGB\0",
        TF::YUV8P2_420 => b"YUV8_P2_420\0",
        TF::YUV8P3_420 => b"YUV8_P3_420\0",
        TF::YUV10x6P2_420 => b"YUV10x6_P2_420\0",
        TF::YUV8P2_422 => b"YUV8_P2_422\0",
        TF::YUV8P3_422 => b"YUV8_P3_422\0",
        TF::YUV10x6P2_422 => b"YUV10x6_P2_422\0",
        TF::YUV8P2_444 => b"YUV8_P2_444\0",
        TF::YUV8P3_444 => b"YUV8_P3_444\0",
        TF::YUV10x6P2_444 => b"YUV10x6_P2_444\0",
        TF::External => b"External\0",
        TF::S8 => b"S8\0",
        TF::D16 => b"D16\0",
        TF::D32F => b"D32F\0",
        TF::D24S8 => b"D24_S8\0",
        TF::D32FS8 => b"D32F_S8\0",
    }
}

/// Exact port of `skgpu::graphite::TextureFormatCompressionType`.
pub const fn texture_format_compression_type(format: TextureFormat) -> TextureCompressionType {
    use TextureFormat as TF;
    match format {
        TF::RGB8ETC2 | TF::RGB8ETC2sRGB => TextureCompressionType::ETC2RGB8Unorm,
        TF::RGB8BC1 => TextureCompressionType::BC1RGB8Unorm,
        TF::RGBA8BC1 | TF::RGBA8BC1sRGB => TextureCompressionType::BC1RGBA8Unorm,
        _ => TextureCompressionType::None,
    }
}

/// Exact port of `skgpu::graphite::CompressionTypeToTextureFormat`.
pub const fn compression_type_to_texture_format(ty: TextureCompressionType) -> TextureFormat {
    match ty {
        TextureCompressionType::BC1RGB8Unorm => TextureFormat::RGB8BC1,
        TextureCompressionType::BC1RGBA8Unorm => TextureFormat::RGBA8BC1,
        TextureCompressionType::ETC2RGB8Unorm => TextureFormat::RGB8ETC2,
        TextureCompressionType::None => TextureFormat::Unsupported,
    }
}

/// Exact port of `skgpu::graphite::TextureFormatBytesPerBlock`.
pub const fn texture_format_bytes_per_block(format: TextureFormat) -> i32 {
    use TextureFormat as TF;
    match format {
        TF::Unsupported => 0,
        TF::R8 | TF::A8 | TF::S8 => 1,
        TF::R16 | TF::R16F | TF::RG8 | TF::B5G6R5 | TF::R5G6B5 | TF::ABGR4 | TF::ARGB4
        | TF::D16 => 2,
        TF::RGB8 | TF::BGR8 | TF::RGB8sRGB => 3,
        TF::R32F
        | TF::RG16
        | TF::RG16F
        | TF::BGR10XR
        | TF::RGBA8
        | TF::RGB10A2
        | TF::RGBA8sRGB
        | TF::BGRA8
        | TF::BGR10A2
        | TF::BGRA8sRGB
        | TF::D32F
        | TF::D24S8
        | TF::External => 4,
        TF::D32FS8 => 5,
        TF::RGB16
        | TF::RGB16F
        | TF::YUV10x6P2_420
        | TF::YUV10x6P2_422
        | TF::YUV10x6P2_444 => 6,
        TF::RG32F
        | TF::RGBA16
        | TF::RGBA16F
        | TF::RGBA10x6
        | TF::BGRA10x6XR
        | TF::RGB8ETC2
        | TF::RGB8ETC2sRGB
        | TF::RGB8BC1
        | TF::RGBA8BC1
        | TF::RGBA8BC1sRGB => 8,
        TF::RGB32F => 12,
        TF::RGBA32F => 16,
        TF::YUV8P2_420
        | TF::YUV8P3_420
        | TF::YUV8P2_422
        | TF::YUV8P3_422
        | TF::YUV8P2_444
        | TF::YUV8P3_444 => 3,
    }
}

/// Exact port of `skgpu::graphite::TextureFormatChannelMask`.
pub const fn texture_format_channel_mask(format: TextureFormat) -> u32 {
    use TextureFormat as TF;
    match format {
        TF::A8 => COLOR_CHANNEL_FLAG_ALPHA,
        TF::R8 | TF::R16 | TF::R16F | TF::R32F => COLOR_CHANNEL_FLAG_RED,
        TF::RG8 | TF::RG16 | TF::RG16F | TF::RG32F => COLOR_CHANNEL_FLAGS_RG,
        TF::RGB8
        | TF::BGR8
        | TF::B5G6R5
        | TF::R5G6B5
        | TF::RGB16
        | TF::RGB16F
        | TF::RGB32F
        | TF::RGB8sRGB
        | TF::BGR10XR
        | TF::RGB8ETC2
        | TF::RGB8ETC2sRGB
        | TF::RGB8BC1
        | TF::YUV8P2_420
        | TF::YUV8P3_420
        | TF::YUV10x6P2_420
        | TF::YUV8P2_422
        | TF::YUV8P3_422
        | TF::YUV10x6P2_422
        | TF::YUV8P2_444
        | TF::YUV8P3_444
        | TF::YUV10x6P2_444 => COLOR_CHANNEL_FLAGS_RGB,
        TF::RGBA8
        | TF::RGBA16
        | TF::RGBA16F
        | TF::RGBA32F
        | TF::RGB10A2
        | TF::RGBA10x6
        | TF::RGBA8sRGB
        | TF::BGRA8
        | TF::BGR10A2
        | TF::BGRA8sRGB
        | TF::ABGR4
        | TF::ARGB4
        | TF::BGRA10x6XR
        | TF::RGBA8BC1
        | TF::RGBA8BC1sRGB
        | TF::External => COLOR_CHANNEL_FLAGS_RGBA,
        TF::S8 | TF::D16 | TF::D32F | TF::D24S8 | TF::D32FS8 | TF::Unsupported => 0,
    }
}

/// Exact port of `skgpu::graphite::TextureFormatIsFloatingPoint`.
pub const fn texture_format_is_floating_point(format: TextureFormat) -> bool {
    use TextureFormat as TF;
    matches!(
        format,
        TF::R16F
            | TF::R32F
            | TF::RG16F
            | TF::RG32F
            | TF::RGB16F
            | TF::RGB32F
            | TF::RGBA16F
            | TF::RGBA32F
            | TF::D32F
            | TF::D32FS8
    )
}

/// Exact port of `skgpu::graphite::TextureFormatAutoClamps`.
pub const fn texture_format_auto_clamps(format: TextureFormat) -> bool {
    use TextureFormat as TF;
    !(texture_format_is_floating_point(format)
        || matches!(format, TF::BGR10XR | TF::BGRA10x6XR | TF::S8))
}

/// Exact port of `skgpu::graphite::TextureFormatIsDepthOrStencil`.
pub const fn texture_format_is_depth_or_stencil(format: TextureFormat) -> bool {
    use TextureFormat as TF;
    matches!(format, TF::S8 | TF::D16 | TF::D32F | TF::D24S8 | TF::D32FS8)
}

/// Exact port of `skgpu::graphite::TextureFormatHasDepth`.
pub const fn texture_format_has_depth(format: TextureFormat) -> bool {
    use TextureFormat as TF;
    matches!(format, TF::D16 | TF::D32F | TF::D24S8 | TF::D32FS8)
}

/// Exact port of `skgpu::graphite::TextureFormatHasStencil`.
pub const fn texture_format_has_stencil(format: TextureFormat) -> bool {
    use TextureFormat as TF;
    matches!(format, TF::S8 | TF::D24S8 | TF::D32FS8)
}

/// Exact port of `skgpu::graphite::TextureFormatIsMultiplanar`.
pub const fn texture_format_is_multiplanar(format: TextureFormat) -> bool {
    use TextureFormat as TF;
    matches!(
        format,
        TF::YUV8P2_420
            | TF::YUV8P3_420
            | TF::YUV10x6P2_420
            | TF::YUV8P2_422
            | TF::YUV8P3_422
            | TF::YUV10x6P2_422
            | TF::YUV8P2_444
            | TF::YUV8P3_444
            | TF::YUV10x6P2_444
    )
}

#[inline]
pub const fn color_type_is_alpha_only(ct: ColorType) -> bool {
    color_type_channel_flags(ct) == COLOR_CHANNEL_FLAG_ALPHA
}

/// Exact port of `skgpu::graphite::ReadSwizzleForColorType`.
pub const fn read_swizzle_for_color_type(ct: ColorType, format: TextureFormat) -> Swizzle {
    let color_channels = color_type_channel_flags(ct);
    let format_channels = texture_format_channel_mask(format);

    if color_type_is_alpha_only(ct) {
        if format_channels != COLOR_CHANNEL_FLAG_ALPHA {
            if (format_channels & COLOR_CHANNEL_FLAG_ALPHA) != 0 {
                Swizzle::from_bytes(*b"000a")
            } else {
                debug_assert!((format_channels & COLOR_CHANNEL_FLAG_RED) != 0);
                Swizzle::from_bytes(*b"000r")
            }
        } else {
            Swizzle::RGBA()
        }
    } else {
        let mut swizzle = if (color_channels & COLOR_CHANNEL_FLAG_GRAY) != 0 {
            debug_assert!((format_channels & COLOR_CHANNEL_FLAG_RED) != 0);
            Swizzle::RRRA()
        } else {
            Swizzle::RGBA()
        };

        if (color_channels & COLOR_CHANNEL_FLAG_ALPHA) == 0
            && (format_channels & COLOR_CHANNEL_FLAG_ALPHA) != 0
        {
            swizzle = Swizzle::concat(swizzle, Swizzle::RGB1());
        }

        swizzle
    }
}

/// Exact port of `skgpu::graphite::WriteSwizzleForColorType`.
pub const fn write_swizzle_for_color_type(ct: ColorType, format: TextureFormat) -> Option<Swizzle> {
    if matches!(format, TextureFormat::External)
        || texture_format_is_depth_or_stencil(format)
        || texture_format_is_multiplanar(format)
        || !matches!(
            texture_format_compression_type(format),
            TextureCompressionType::None
        )
    {
        return None;
    }

    let color_channels = color_type_channel_flags(ct);
    let format_channels = texture_format_channel_mask(format);

    if color_type_is_alpha_only(ct) {
        if format_channels != COLOR_CHANNEL_FLAG_ALPHA {
            if (format_channels & COLOR_CHANNEL_FLAG_ALPHA) != 0 {
                Some(Swizzle::from_bytes(*b"000a"))
            } else {
                debug_assert!((format_channels & COLOR_CHANNEL_FLAG_RED) != 0);
                Some(Swizzle::from_bytes(*b"a000"))
            }
        } else {
            Some(Swizzle::RGBA())
        }
    } else {
        if ((color_channels & format_channels) != format_channels)
            || ((color_channels & COLOR_CHANNEL_FLAG_GRAY) != 0)
        {
            return None;
        }
        Some(Swizzle::RGBA())
    }
}

/// Exact port of `skgpu::graphite::PreferredTextureFormats`.
pub const fn preferred_texture_formats(ct: ColorType) -> &'static [TextureFormat] {
    use TextureFormat as TF;
    match ct {
        ColorType::Unknown => &[],
        ColorType::Alpha8 => &[TF::R8],
        ColorType::Rgb565 => &[TF::B5G6R5, TF::R5G6B5],
        ColorType::Argb4444 => &[TF::ABGR4, TF::ARGB4],
        ColorType::Rgba8888 => &[TF::RGBA8, TF::BGRA8],
        ColorType::Rgb888x => &[TF::RGB8, TF::RGBA8, TF::BGRA8, TF::BGR8],
        ColorType::Bgra8888 => &[TF::BGRA8, TF::RGBA8],
        ColorType::Bgr888x => &[TF::BGR8, TF::BGRA8, TF::RGBA8, TF::RGB8],
        ColorType::Rgba1010102 => &[TF::RGB10A2, TF::BGR10A2],
        ColorType::Bgra1010102 => &[TF::BGR10A2, TF::RGB10A2],
        ColorType::Rgb101010x => &[TF::RGB10A2, TF::BGR10A2],
        ColorType::Bgr101010x => &[TF::BGR10A2, TF::RGB10A2],
        ColorType::Bgr101010xXr => &[TF::BGR10XR],
        ColorType::Bgra10101010Xr => &[TF::BGRA10x6XR],
        ColorType::Rgba10x6 => &[TF::RGBA10x6],
        ColorType::Gray8 => &[TF::R8],
        ColorType::RgbaF16Norm => &[TF::RGBA16F],
        ColorType::RgbaF16 => &[TF::RGBA16F],
        ColorType::RgbF16F16F16x => &[TF::RGBA16F],
        ColorType::RgbaF32 => &[TF::RGBA32F],
        ColorType::R8G8Unorm => &[TF::RG8],
        ColorType::A16Float => &[TF::R16F],
        ColorType::R16Float => &[TF::R16F],
        ColorType::R16G16Float => &[TF::RG16F],
        ColorType::A16Unorm => &[TF::R16],
        ColorType::R16Unorm => &[TF::R16],
        ColorType::R16G16Unorm => &[TF::RG16],
        ColorType::R16G16B16A16Unorm => &[TF::RGBA16],
        ColorType::Srgba8888 => &[TF::RGBA8sRGB, TF::BGRA8sRGB],
        ColorType::R8Unorm => &[TF::R8],
    }
}

/// Exact port of `skgpu::graphite::TextureFormatColorTypeInfo`.
pub const fn texture_format_color_type_info(format: TextureFormat) -> (ColorType, u8) {
    use format_xfer_op as X;
    use TextureFormat as TF;
    match format {
        TF::Unsupported => (ColorType::Unknown, X::DISABLED),

        TF::R8 => (ColorType::R8Unorm, X::IDENTITY),
        TF::R16 => (ColorType::R16Unorm, X::IDENTITY),
        TF::R16F => (ColorType::R16Float, X::IDENTITY),
        TF::R32F => (ColorType::R16Float, X::DISABLED),
        TF::A8 => (ColorType::Alpha8, X::IDENTITY),
        TF::RG8 => (ColorType::R8G8Unorm, X::IDENTITY),
        TF::RG16 => (ColorType::R16G16Unorm, X::IDENTITY),
        TF::RG16F => (ColorType::R16G16Float, X::IDENTITY),
        TF::RG32F => (ColorType::R16G16Float, X::DISABLED),
        TF::RGB8 => (ColorType::Rgb888x, X::DROP_ALPHA),
        TF::BGR8 => (ColorType::Bgr888x, X::DROP_ALPHA),
        TF::B5G6R5 => (ColorType::Rgb565, X::IDENTITY),
        TF::R5G6B5 => (ColorType::Rgb565, X::SWAP_RB),
        TF::RGB16 => (ColorType::R16G16B16A16Unorm, X::DROP_ALPHA),
        TF::RGB16F => (ColorType::RgbF16F16F16x, X::DROP_ALPHA),
        TF::RGB32F => (ColorType::RgbaF32, X::DROP_ALPHA),
        TF::RGB8sRGB => (ColorType::Srgba8888, X::DROP_ALPHA),
        TF::BGR10XR => (ColorType::Bgr101010xXr, X::IDENTITY),
        TF::RGBA8 => (ColorType::Rgba8888, X::IDENTITY),
        TF::RGBA16 => (ColorType::R16G16B16A16Unorm, X::IDENTITY),
        TF::RGBA16F => (ColorType::RgbaF16, X::IDENTITY),
        TF::RGBA32F => (ColorType::RgbaF32, X::IDENTITY),
        TF::RGB10A2 => (ColorType::Rgba1010102, X::IDENTITY),
        TF::RGBA10x6 => (ColorType::Rgba10x6, X::IDENTITY),
        TF::RGBA8sRGB => (ColorType::Srgba8888, X::IDENTITY),
        TF::BGRA8 => (ColorType::Bgra8888, X::IDENTITY),
        TF::BGR10A2 => (ColorType::Bgra1010102, X::IDENTITY),
        TF::BGRA8sRGB => (ColorType::Srgba8888, X::SWAP_RB),
        TF::ABGR4 => (ColorType::Argb4444, X::IDENTITY),
        TF::ARGB4 => (ColorType::Argb4444, X::SWAP_RB),
        TF::BGRA10x6XR => (ColorType::Bgra10101010Xr, X::IDENTITY),

        TF::RGB8ETC2 => (ColorType::Rgb888x, X::DISABLED),
        TF::RGB8ETC2sRGB => (ColorType::Srgba8888, X::DISABLED),
        TF::RGB8BC1 => (ColorType::Rgb888x, X::DISABLED),
        TF::RGBA8BC1 => (ColorType::Rgba8888, X::DISABLED),
        TF::RGBA8BC1sRGB => (ColorType::Srgba8888, X::DISABLED),
        TF::YUV8P2_420 => (ColorType::Rgb888x, X::DISABLED),
        TF::YUV8P3_420 => (ColorType::Rgb888x, X::DISABLED),
        TF::YUV10x6P2_420 => (ColorType::Rgba10x6, X::DISABLED),
        TF::YUV8P2_422 => (ColorType::Rgb888x, X::DISABLED),
        TF::YUV8P3_422 => (ColorType::Rgb888x, X::DISABLED),
        TF::YUV10x6P2_422 => (ColorType::Rgba10x6, X::DISABLED),
        TF::YUV8P2_444 => (ColorType::Rgb888x, X::DISABLED),
        TF::YUV8P3_444 => (ColorType::Rgb888x, X::DISABLED),
        TF::YUV10x6P2_444 => (ColorType::Rgba10x6, X::DISABLED),
        TF::External => (ColorType::Rgba8888, X::DISABLED),

        TF::S8 | TF::D16 | TF::D32F | TF::D24S8 | TF::D32FS8 => (ColorType::Unknown, X::DISABLED),
    }
}

/// Exact port of `skgpu::graphite::AreColorTypeAndFormatCompatible`.
pub const fn are_color_type_and_format_compatible(
    target_color_type: ColorType,
    format: TextureFormat,
) -> bool {
    let (base_ct, _) = texture_format_color_type_info(format);
    if !matches!(base_ct, ColorType::Unknown) && (base_ct as i32) == (target_color_type as i32) {
        return true;
    }

    let preferred = preferred_texture_formats(target_color_type);
    let mut i = 0;
    while i < preferred.len() {
        if (preferred[i] as u8) == (format as u8) {
            return true;
        }
        i += 1;
    }

    if matches!(target_color_type, ColorType::Rgb888x)
        && are_color_type_and_format_compatible(ColorType::Rgba8888, format)
    {
        return true;
    }
    if matches!(target_color_type, ColorType::Bgr888x)
        && are_color_type_and_format_compatible(ColorType::Bgra8888, format)
    {
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_formats_roundtrip_and_properties() {
        for i in 0..TEXTURE_FORMAT_COUNT {
            let tf = TextureFormat::from_u8(i as u8).unwrap();
            let name = texture_format_name(tf);
            assert!(!name.is_empty());
            let cstr = texture_format_name_cstr(tf);
            assert_eq!(&cstr[..cstr.len() - 1], name.as_bytes());
            assert_eq!(cstr[cstr.len() - 1], 0);
        }
        assert_eq!(TextureFormat::from_u8(TEXTURE_FORMAT_COUNT as u8), None);
        assert_eq!(texture_format_name(TextureFormat::RGBA16), "RBGA16");
    }

    #[test]
    fn format_classification() {
        assert!(texture_format_is_depth_or_stencil(TextureFormat::D24S8));
        assert!(texture_format_has_depth(TextureFormat::D24S8));
        assert!(texture_format_has_stencil(TextureFormat::D24S8));
        assert!(!texture_format_has_depth(TextureFormat::S8));
        assert!(texture_format_has_stencil(TextureFormat::S8));
        assert!(texture_format_has_depth(TextureFormat::D32F));
        assert!(!texture_format_has_stencil(TextureFormat::D32F));
        assert!(texture_format_is_floating_point(TextureFormat::RGBA16F));
        assert!(!texture_format_auto_clamps(TextureFormat::RGBA16F));
        assert!(!texture_format_auto_clamps(TextureFormat::BGR10XR));
        assert!(!texture_format_auto_clamps(TextureFormat::BGRA10x6XR));
        assert!(!texture_format_auto_clamps(TextureFormat::S8));
        assert!(texture_format_auto_clamps(TextureFormat::RGBA8));
        assert!(texture_format_is_multiplanar(TextureFormat::YUV8P2_420));
        assert!(!texture_format_is_multiplanar(TextureFormat::External));
    }

    #[test]
    fn swizzles_and_compatibility() {
        assert_eq!(
            read_swizzle_for_color_type(ColorType::Alpha8, TextureFormat::R8),
            Swizzle::from_bytes(*b"000r")
        );
        assert_eq!(
            read_swizzle_for_color_type(ColorType::Alpha8, TextureFormat::A8),
            Swizzle::RGBA()
        );
        assert_eq!(
            read_swizzle_for_color_type(ColorType::Gray8, TextureFormat::R8),
            Swizzle::RRRA()
        );
        assert_eq!(
            read_swizzle_for_color_type(ColorType::Rgb888x, TextureFormat::RGBA8),
            Swizzle::RGB1()
        );
        assert_eq!(
            write_swizzle_for_color_type(ColorType::Alpha8, TextureFormat::R8),
            Some(Swizzle::from_bytes(*b"a000"))
        );
        assert_eq!(
            write_swizzle_for_color_type(ColorType::Gray8, TextureFormat::R8),
            None
        );
        assert_eq!(
            write_swizzle_for_color_type(ColorType::Rgb888x, TextureFormat::RGBA8),
            None
        );
        assert_eq!(
            write_swizzle_for_color_type(ColorType::Rgba8888, TextureFormat::RGBA8),
            Some(Swizzle::RGBA())
        );
        assert!(are_color_type_and_format_compatible(
            ColorType::Rgb888x,
            TextureFormat::External
        ));
        assert!(are_color_type_and_format_compatible(
            ColorType::Bgr888x,
            TextureFormat::BGRA8
        ));
        assert!(!are_color_type_and_format_compatible(
            ColorType::Rgba8888,
            TextureFormat::D24S8
        ));
    }
}
