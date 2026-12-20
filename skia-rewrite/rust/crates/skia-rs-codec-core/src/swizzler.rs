//! Safe Rust port of `src/codec/SkSwizzler.cpp`.

use skia_rs_color::color::mul_div_255_round;
use skia_rs_color::image_info::{color_type_bytes_per_pixel, AlphaType, ColorType};
use skia_rs_geometry::IRect;

use crate::encoded_info::bits_per_pixel;
use crate::sampler::{get_sampled_dimension, get_start_coord};
use crate::types::{EncodedAlpha, EncodedColor, ZeroInitialized};

/// IEEE-754 half-precision 1.0 (`SK_Half1`).
const SK_HALF_1: u16 = 0x3C00;

/// Identifies every row procedure in `SkSwizzler`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SwizzleProcId {
    Copy = 0,
    Sample1 = 1,
    Sample2 = 2,
    Sample4 = 3,
    Sample6 = 4,
    Sample8 = 5,

    BitToGrayscale = 6,
    BitToN32 = 7,
    BitTo565 = 8,
    BitToF16 = 9,

    SmallIndexTo565 = 10,
    SmallIndexToN32 = 11,

    IndexToN32 = 12,
    IndexToN32SkipZ = 13,
    IndexTo565 = 14,

    GrayToN32 = 15,
    FastGrayToN32 = 16,
    GrayTo565 = 17,

    GrayAlphaToN32Unpremul = 18,
    FastGrayAlphaToN32Unpremul = 19,
    GrayAlphaToN32Premul = 20,
    FastGrayAlphaToN32Premul = 21,
    GrayAlphaToN32UnpremulSkipZ = 22,
    FastGrayAlphaToN32UnpremulSkipZ = 23,
    GrayAlphaToN32PremulSkipZ = 24,
    FastGrayAlphaToN32PremulSkipZ = 25,
    GrayAlphaToA8 = 26,

    BgrTo565 = 27,

    RgbToRgba = 28,
    RgbToBgra = 29,
    FastRgbToRgba = 30,
    FastRgbToBgra = 31,
    RgbTo565 = 32,

    RgbaToRgbaPremul = 33,
    RgbaToBgraPremul = 34,
    FastRgbaToRgbaPremul = 35,
    FastRgbaToBgraPremul = 36,
    RgbaToBgraUnpremul = 37,
    FastRgbaToBgraUnpremul = 38,

    RgbaToRgbaPremulSkipZ = 39,
    FastRgbaToRgbaPremulSkipZ = 40,
    RgbaToBgraPremulSkipZ = 41,
    FastRgbaToBgraPremulSkipZ = 42,
    RgbaToBgraUnpremulSkipZ = 43,
    FastRgbaToBgraUnpremulSkipZ = 44,
    Sample4SkipZ = 45,
    CopySkipZ = 46,

    Rgb16ToRgba = 47,
    Rgb16ToBgra = 48,
    Rgb16To565 = 49,

    Rgba16ToRgbaUnpremul = 50,
    Rgba16ToRgbaPremul = 51,
    Rgba16ToBgraUnpremul = 52,
    Rgba16ToBgraPremul = 53,

    CmykToRgba = 54,
    CmykToBgra = 55,
    FastCmykToRgba = 56,
    FastCmykToBgra = 57,
    CmykTo565 = 58,
}

impl SwizzleProcId {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Copy),
            1 => Some(Self::Sample1),
            2 => Some(Self::Sample2),
            3 => Some(Self::Sample4),
            4 => Some(Self::Sample6),
            5 => Some(Self::Sample8),
            6 => Some(Self::BitToGrayscale),
            7 => Some(Self::BitToN32),
            8 => Some(Self::BitTo565),
            9 => Some(Self::BitToF16),
            10 => Some(Self::SmallIndexTo565),
            11 => Some(Self::SmallIndexToN32),
            12 => Some(Self::IndexToN32),
            13 => Some(Self::IndexToN32SkipZ),
            14 => Some(Self::IndexTo565),
            15 => Some(Self::GrayToN32),
            16 => Some(Self::FastGrayToN32),
            17 => Some(Self::GrayTo565),
            18 => Some(Self::GrayAlphaToN32Unpremul),
            19 => Some(Self::FastGrayAlphaToN32Unpremul),
            20 => Some(Self::GrayAlphaToN32Premul),
            21 => Some(Self::FastGrayAlphaToN32Premul),
            22 => Some(Self::GrayAlphaToN32UnpremulSkipZ),
            23 => Some(Self::FastGrayAlphaToN32UnpremulSkipZ),
            24 => Some(Self::GrayAlphaToN32PremulSkipZ),
            25 => Some(Self::FastGrayAlphaToN32PremulSkipZ),
            26 => Some(Self::GrayAlphaToA8),
            27 => Some(Self::BgrTo565),
            28 => Some(Self::RgbToRgba),
            29 => Some(Self::RgbToBgra),
            30 => Some(Self::FastRgbToRgba),
            31 => Some(Self::FastRgbToBgra),
            32 => Some(Self::RgbTo565),
            33 => Some(Self::RgbaToRgbaPremul),
            34 => Some(Self::RgbaToBgraPremul),
            35 => Some(Self::FastRgbaToRgbaPremul),
            36 => Some(Self::FastRgbaToBgraPremul),
            37 => Some(Self::RgbaToBgraUnpremul),
            38 => Some(Self::FastRgbaToBgraUnpremul),
            39 => Some(Self::RgbaToRgbaPremulSkipZ),
            40 => Some(Self::FastRgbaToRgbaPremulSkipZ),
            41 => Some(Self::RgbaToBgraPremulSkipZ),
            42 => Some(Self::FastRgbaToBgraPremulSkipZ),
            43 => Some(Self::RgbaToBgraUnpremulSkipZ),
            44 => Some(Self::FastRgbaToBgraUnpremulSkipZ),
            45 => Some(Self::Sample4SkipZ),
            46 => Some(Self::CopySkipZ),
            47 => Some(Self::Rgb16ToRgba),
            48 => Some(Self::Rgb16ToBgra),
            49 => Some(Self::Rgb16To565),
            50 => Some(Self::Rgba16ToRgbaUnpremul),
            51 => Some(Self::Rgba16ToRgbaPremul),
            52 => Some(Self::Rgba16ToBgraUnpremul),
            53 => Some(Self::Rgba16ToBgraPremul),
            54 => Some(Self::CmykToRgba),
            55 => Some(Self::CmykToBgra),
            56 => Some(Self::FastCmykToRgba),
            57 => Some(Self::FastCmykToBgra),
            58 => Some(Self::CmykTo565),
            _ => None,
        }
    }

    /// True if `bpp`, `delta_src`, and `offset` are measured in bits (not bytes).
    #[inline]
    pub const fn is_bit_packed(self) -> bool {
        matches!(
            self,
            Self::BitToGrayscale
                | Self::BitToN32
                | Self::BitTo565
                | Self::BitToF16
                | Self::SmallIndexTo565
                | Self::SmallIndexToN32
        )
    }

    /// Returns the number of color table entries required (0 if unused).
    #[inline]
    pub const fn ctable_len(self, bpp: usize) -> usize {
        match self {
            Self::SmallIndexTo565 | Self::SmallIndexToN32 => {
                if bpp <= 8 {
                    1usize << bpp
                } else {
                    256
                }
            }
            Self::IndexToN32 | Self::IndexToN32SkipZ | Self::IndexTo565 => 256,
            _ => 0,
        }
    }

    /// Destination bytes per pixel given `src_bpp` (needed for generic `Copy`).
    #[inline]
    pub const fn dst_bytes_per_pixel(self, src_bpp: usize) -> usize {
        match self {
            Self::Copy => src_bpp,
            Self::Sample1 | Self::BitToGrayscale | Self::GrayAlphaToA8 => 1,
            Self::Sample2
            | Self::BitTo565
            | Self::SmallIndexTo565
            | Self::IndexTo565
            | Self::GrayTo565
            | Self::BgrTo565
            | Self::RgbTo565
            | Self::Rgb16To565
            | Self::CmykTo565 => 2,
            Self::Sample6 => 6,
            Self::Sample8 | Self::BitToF16 => 8,
            _ => 4,
        }
    }
}

/// Initialization parameters returned for `SkSwizzler::Make` / `SkSwizzler::MakeSimple`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SwizzlerInit {
    /// `-1` if there is no fast proc.
    pub fast_proc_id: i32,
    pub slow_proc_id: i32,
    pub src_offset: i32,
    pub src_width: i32,
    pub dst_offset: i32,
    pub dst_width: i32,
    pub src_bpp: i32,
    pub dst_bpp: i32,
}

/// Result of `compute_sample_x` for `SkSwizzler::onSetSampleX`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SwizzlerSampleXResult {
    pub dst_offset_bytes: i32,
    pub swizzle_width: i32,
    pub allocated_width: i32,
    pub src_offset_units: i32,
    pub use_fast_proc: bool,
    pub safety_net_triggered: bool,
}

fn compute_geometry(
    dst_width_in: i32,
    subset: Option<IRect>,
    frame: Option<IRect>,
) -> (i32, i32, i32, i32) {
    let mut src_offset = 0;
    let mut src_width = dst_width_in;
    let mut dst_offset = 0;
    let mut dst_width = src_width;
    if let Some(sub) = subset {
        src_offset = sub.left;
        src_width = sub.width();
        dst_width = src_width;
    } else if let Some(fr) = frame {
        dst_offset = fr.left;
        src_width = fr.width();
    }
    (src_offset, src_width, dst_offset, dst_width)
}

/// Exact port of `SkSwizzler::MakeSimple` selection and initialization.
pub fn select_simple_swizzler(
    src_bpp: i32,
    dst_ct: ColorType,
    dst_width: i32,
    subset: Option<IRect>,
    frame: Option<IRect>,
) -> Option<SwizzlerInit> {
    let proc = match src_bpp {
        1 => SwizzleProcId::Sample1,
        2 => SwizzleProcId::Sample2,
        4 => SwizzleProcId::Sample4,
        6 => SwizzleProcId::Sample6,
        8 => SwizzleProcId::Sample8,
        _ => return None,
    };
    let (src_offset, src_width, dst_offset, dst_width_out) =
        compute_geometry(dst_width, subset, frame);
    Some(SwizzlerInit {
        fast_proc_id: SwizzleProcId::Copy as i32,
        slow_proc_id: proc as i32,
        src_offset,
        src_width,
        dst_offset,
        dst_width: dst_width_out,
        src_bpp,
        dst_bpp: color_type_bytes_per_pixel(dst_ct),
    })
}

/// Exact port of `SkSwizzler::Make` selection and initialization.
pub fn select_swizzler(
    encoded_color: EncodedColor,
    encoded_alpha: EncodedAlpha,
    encoded_bpc: u8,
    has_ctable: bool,
    dst_ct: ColorType,
    dst_at: AlphaType,
    dst_width: i32,
    zero_init: ZeroInitialized,
    subset: Option<IRect>,
    frame: Option<IRect>,
) -> Option<SwizzlerInit> {
    if encoded_color == EncodedColor::Palette && !has_ctable {
        return None;
    }

    let mut fast_proc: Option<SwizzleProcId> = None;
    let proc: SwizzleProcId;
    let premultiply =
        (encoded_alpha != EncodedAlpha::Opaque) && (dst_at == AlphaType::Premul);
    let skip_z = zero_init == ZeroInitialized::Yes;

    match encoded_color {
        EncodedColor::Gray => match encoded_bpc {
            1 => {
                proc = match dst_ct {
                    ColorType::Rgba8888 | ColorType::Bgra8888 => SwizzleProcId::BitToN32,
                    ColorType::Rgb565 => SwizzleProcId::BitTo565,
                    ColorType::Gray8 => SwizzleProcId::BitToGrayscale,
                    ColorType::RgbaF16 => SwizzleProcId::BitToF16,
                    _ => return None,
                };
            }
            8 => match dst_ct {
                ColorType::Rgba8888 | ColorType::Bgra8888 => {
                    proc = SwizzleProcId::GrayToN32;
                    fast_proc = Some(SwizzleProcId::FastGrayToN32);
                }
                ColorType::Gray8 => {
                    proc = SwizzleProcId::Sample1;
                    fast_proc = Some(SwizzleProcId::Copy);
                }
                ColorType::Rgb565 => {
                    proc = SwizzleProcId::GrayTo565;
                }
                _ => return None,
            },
            _ => return None,
        },
        EncodedColor::XAlpha | EncodedColor::GrayAlpha => match dst_ct {
            ColorType::Rgba8888 | ColorType::Bgra8888 => {
                if premultiply {
                    if skip_z {
                        proc = SwizzleProcId::GrayAlphaToN32PremulSkipZ;
                        fast_proc = Some(SwizzleProcId::FastGrayAlphaToN32PremulSkipZ);
                    } else {
                        proc = SwizzleProcId::GrayAlphaToN32Premul;
                        fast_proc = Some(SwizzleProcId::FastGrayAlphaToN32Premul);
                    }
                } else if skip_z {
                    proc = SwizzleProcId::GrayAlphaToN32UnpremulSkipZ;
                    fast_proc = Some(SwizzleProcId::FastGrayAlphaToN32UnpremulSkipZ);
                } else {
                    proc = SwizzleProcId::GrayAlphaToN32Unpremul;
                    fast_proc = Some(SwizzleProcId::FastGrayAlphaToN32Unpremul);
                }
            }
            ColorType::Alpha8 => {
                proc = SwizzleProcId::GrayAlphaToA8;
            }
            _ => return None,
        },
        EncodedColor::Palette => match encoded_bpc {
            1 | 2 | 4 => {
                proc = match dst_ct {
                    ColorType::Rgba8888 | ColorType::Bgra8888 | ColorType::Bgr101010xXr => {
                        SwizzleProcId::SmallIndexToN32
                    }
                    ColorType::Rgb565 => SwizzleProcId::SmallIndexTo565,
                    _ => return None,
                };
            }
            8 => {
                proc = match dst_ct {
                    ColorType::Rgba8888 | ColorType::Bgra8888 => {
                        if skip_z {
                            SwizzleProcId::IndexToN32SkipZ
                        } else {
                            SwizzleProcId::IndexToN32
                        }
                    }
                    ColorType::Bgr101010xXr => SwizzleProcId::IndexToN32,
                    ColorType::Rgb565 => SwizzleProcId::IndexTo565,
                    _ => return None,
                };
            }
            _ => return None,
        },
        EncodedColor::Rgb565 | EncodedColor::Rgb => match dst_ct {
            ColorType::Rgba8888 => {
                if encoded_bpc == 16 {
                    proc = SwizzleProcId::Rgb16ToRgba;
                } else {
                    proc = SwizzleProcId::RgbToRgba;
                    fast_proc = Some(SwizzleProcId::FastRgbToRgba);
                }
            }
            ColorType::Bgra8888 => {
                if encoded_bpc == 16 {
                    proc = SwizzleProcId::Rgb16ToBgra;
                } else {
                    proc = SwizzleProcId::RgbToBgra;
                    fast_proc = Some(SwizzleProcId::FastRgbToBgra);
                }
            }
            ColorType::Rgb565 => {
                if encoded_bpc == 16 {
                    proc = SwizzleProcId::Rgb16To565;
                } else {
                    proc = SwizzleProcId::RgbTo565;
                }
            }
            _ => return None,
        },
        EncodedColor::Rgba => match dst_ct {
            ColorType::Rgba8888 => {
                if encoded_bpc == 16 {
                    proc = if premultiply {
                        SwizzleProcId::Rgba16ToRgbaPremul
                    } else {
                        SwizzleProcId::Rgba16ToRgbaUnpremul
                    };
                } else if premultiply {
                    if skip_z {
                        proc = SwizzleProcId::RgbaToRgbaPremulSkipZ;
                        fast_proc = Some(SwizzleProcId::FastRgbaToRgbaPremulSkipZ);
                    } else {
                        proc = SwizzleProcId::RgbaToRgbaPremul;
                        fast_proc = Some(SwizzleProcId::FastRgbaToRgbaPremul);
                    }
                } else if skip_z {
                    proc = SwizzleProcId::Sample4SkipZ;
                    fast_proc = Some(SwizzleProcId::CopySkipZ);
                } else {
                    proc = SwizzleProcId::Sample4;
                    fast_proc = Some(SwizzleProcId::Copy);
                }
            }
            ColorType::Bgra8888 => {
                if encoded_bpc == 16 {
                    proc = if premultiply {
                        SwizzleProcId::Rgba16ToBgraPremul
                    } else {
                        SwizzleProcId::Rgba16ToBgraUnpremul
                    };
                } else if premultiply {
                    if skip_z {
                        proc = SwizzleProcId::RgbaToBgraPremulSkipZ;
                        fast_proc = Some(SwizzleProcId::FastRgbaToBgraPremulSkipZ);
                    } else {
                        proc = SwizzleProcId::RgbaToBgraPremul;
                        fast_proc = Some(SwizzleProcId::FastRgbaToBgraPremul);
                    }
                } else if skip_z {
                    proc = SwizzleProcId::RgbaToBgraUnpremulSkipZ;
                    fast_proc = Some(SwizzleProcId::FastRgbaToBgraUnpremulSkipZ);
                } else {
                    proc = SwizzleProcId::RgbaToBgraUnpremul;
                    fast_proc = Some(SwizzleProcId::FastRgbaToBgraUnpremul);
                }
            }
            _ => return None,
        },
        EncodedColor::Bgr => match dst_ct {
            ColorType::Bgra8888 => {
                proc = SwizzleProcId::RgbToRgba;
                fast_proc = Some(SwizzleProcId::FastRgbToRgba);
            }
            ColorType::Rgba8888 => {
                proc = SwizzleProcId::RgbToBgra;
                fast_proc = Some(SwizzleProcId::FastRgbToBgra);
            }
            ColorType::Rgb565 => {
                proc = SwizzleProcId::BgrTo565;
            }
            _ => return None,
        },
        EncodedColor::Bgrx => match dst_ct {
            ColorType::Bgra8888 => {
                proc = SwizzleProcId::RgbToRgba;
            }
            ColorType::Rgba8888 => {
                proc = SwizzleProcId::RgbToBgra;
            }
            ColorType::Rgb565 => {
                proc = SwizzleProcId::BgrTo565;
            }
            _ => return None,
        },
        EncodedColor::Bgra => match dst_ct {
            ColorType::Bgra8888 => {
                if premultiply {
                    if skip_z {
                        proc = SwizzleProcId::RgbaToRgbaPremulSkipZ;
                        fast_proc = Some(SwizzleProcId::FastRgbaToRgbaPremulSkipZ);
                    } else {
                        proc = SwizzleProcId::RgbaToRgbaPremul;
                        fast_proc = Some(SwizzleProcId::FastRgbaToRgbaPremul);
                    }
                } else if skip_z {
                    proc = SwizzleProcId::Sample4SkipZ;
                    fast_proc = Some(SwizzleProcId::CopySkipZ);
                } else {
                    proc = SwizzleProcId::Sample4;
                    fast_proc = Some(SwizzleProcId::Copy);
                }
            }
            ColorType::Rgba8888 => {
                if premultiply {
                    if skip_z {
                        proc = SwizzleProcId::RgbaToBgraPremulSkipZ;
                        fast_proc = Some(SwizzleProcId::FastRgbaToBgraPremulSkipZ);
                    } else {
                        proc = SwizzleProcId::RgbaToBgraPremul;
                        fast_proc = Some(SwizzleProcId::FastRgbaToBgraPremul);
                    }
                } else if skip_z {
                    proc = SwizzleProcId::RgbaToBgraUnpremulSkipZ;
                    fast_proc = Some(SwizzleProcId::FastRgbaToBgraUnpremulSkipZ);
                } else {
                    proc = SwizzleProcId::RgbaToBgraUnpremul;
                    fast_proc = Some(SwizzleProcId::FastRgbaToBgraUnpremul);
                }
            }
            _ => return None,
        },
        EncodedColor::InvertedCmyk => match dst_ct {
            ColorType::Rgba8888 => {
                proc = SwizzleProcId::CmykToRgba;
                fast_proc = Some(SwizzleProcId::FastCmykToRgba);
            }
            ColorType::Bgra8888 => {
                proc = SwizzleProcId::CmykToBgra;
                fast_proc = Some(SwizzleProcId::FastCmykToBgra);
            }
            ColorType::Rgb565 => {
                proc = SwizzleProcId::CmykTo565;
            }
            _ => return None,
        },
        _ => return None,
    }

    let bpp_bits = bits_per_pixel(encoded_color, encoded_bpc);
    let src_bpp = if (bpp_bits & 7) == 0 {
        (bpp_bits / 8) as i32
    } else {
        bpp_bits as i32
    };
    let dst_bpp = color_type_bytes_per_pixel(dst_ct);
    let (src_offset, src_width, dst_offset, dst_width_out) =
        compute_geometry(dst_width, subset, frame);

    Some(SwizzlerInit {
        fast_proc_id: fast_proc.map_or(-1, |p| p as i32),
        slow_proc_id: proc as i32,
        src_offset,
        src_width,
        dst_offset,
        dst_width: dst_width_out,
        src_bpp,
        dst_bpp,
    })
}

/// Exact port of `SkSwizzler::onSetSampleX`.
pub fn compute_sample_x(
    sample_x: i32,
    src_offset: i32,
    dst_offset: i32,
    src_width: i32,
    dst_width: i32,
    src_bpp: i32,
    dst_bpp: i32,
    has_fast_proc: bool,
) -> SwizzlerSampleXResult {
    let mut dst_offset_bytes = (dst_offset / sample_x) * dst_bpp;
    let swizzle_width = get_sampled_dimension(src_width, sample_x);
    let allocated_width = get_sampled_dimension(dst_width, sample_x);

    let frame_sample_x = if src_width < dst_width {
        src_width / swizzle_width
    } else {
        sample_x
    };
    let src_offset_units = (get_start_coord(frame_sample_x) + src_offset) * src_bpp;

    let mut safety_net_triggered = false;
    if dst_offset_bytes > 0 {
        let dst_swizzle_bytes = (swizzle_width as usize) * (dst_bpp as usize);
        let dst_allocated_bytes = (allocated_width as usize) * (dst_bpp as usize);
        if (dst_offset_bytes as usize) + dst_swizzle_bytes > dst_allocated_bytes {
            safety_net_triggered = true;
            dst_offset_bytes = (dst_allocated_bytes - dst_swizzle_bytes) as i32;
        }
    }

    SwizzlerSampleXResult {
        dst_offset_bytes,
        swizzle_width,
        allocated_width,
        src_offset_units,
        use_fast_proc: sample_x == 1 && has_fast_proc,
        safety_net_triggered,
    }
}

// ============================================================================
// Pixel packing helpers (exact bit-for-bit parity with SkColorData / SkCodecPriv)
// ============================================================================

#[inline]
const fn pack_rgba(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}

#[inline]
const fn pack_bgra(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
const fn pack_gray_n32(a: u8, gray: u8) -> u32 {
    let g = gray as u32;
    ((a as u32) << 24) | (g << 16) | (g << 8) | g
}

#[inline]
const fn premul_rgba(a: u8, mut r: u8, mut g: u8, mut b: u8) -> u32 {
    if a != 255 {
        r = mul_div_255_round(r as u32, a as u32) as u8;
        g = mul_div_255_round(g as u32, a as u32) as u8;
        b = mul_div_255_round(b as u32, a as u32) as u8;
    }
    pack_rgba(a, r, g, b)
}

#[inline]
const fn premul_bgra(a: u8, mut r: u8, mut g: u8, mut b: u8) -> u32 {
    if a != 255 {
        r = mul_div_255_round(r as u32, a as u32) as u8;
        g = mul_div_255_round(g as u32, a as u32) as u8;
        b = mul_div_255_round(b as u32, a as u32) as u8;
    }
    pack_bgra(a, r, g, b)
}

#[inline]
const fn pack_888_to_rgb16(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

/// Exact port of `SkPixel32ToPixel16(SkPMColor c)`.
#[inline]
const fn pixel32_to_pixel16(c: u32, pmcolor_is_bgra: bool) -> u16 {
    let (r_shift, b_shift) = if pmcolor_is_bgra { (16, 0) } else { (0, 16) };
    let r = ((c >> (r_shift + 3)) & 0x1F) << 11;
    let g = ((c >> (8 + 2)) & 0x3F) << 5;
    let b = (c >> (b_shift + 3)) & 0x1F;
    (r | g | b) as u16
}

// ============================================================================
// Leading-zero skipping helpers
// ============================================================================

#[inline]
fn skip_leading_gray_alpha_zeros(
    src: &[u8],
    offset: usize,
    delta_src: usize,
    width: usize,
) -> (usize, usize, usize) {
    let mut skipped = 0usize;
    let mut pos = offset;
    while skipped < width && src[pos] == 0 && src[pos + 1] == 0 {
        skipped += 1;
        pos += delta_src;
    }
    (skipped * 4, pos, width - skipped)
}

#[inline]
fn skip_leading_8888_zeros(
    src: &[u8],
    offset: usize,
    delta_src: usize,
    width: usize,
) -> (usize, usize, usize) {
    let mut skipped = 0usize;
    let mut pos = offset;
    while skipped < width
        && src[pos] == 0
        && src[pos + 1] == 0
        && src[pos + 2] == 0
        && src[pos + 3] == 0
    {
        skipped += 1;
        pos += delta_src;
    }
    (skipped * 4, pos, width - skipped)
}

// ============================================================================
// Row swizzle execution
// ============================================================================

/// Executes any `SkSwizzler` row procedure completely in safe Rust.
#[allow(clippy::too_many_arguments)]
pub fn swizzle_row(
    proc: SwizzleProcId,
    dst: &mut [u8],
    src: &[u8],
    dst_width: usize,
    bpp: usize,
    delta_src: usize,
    offset: usize,
    ctable: &[u32],
    pmcolor_is_bgra: bool,
) {
    if dst_width == 0 {
        return;
    }

    match proc {
        SwizzleProcId::Copy => {
            let len = dst_width * bpp;
            dst[..len].copy_from_slice(&src[offset..offset + len]);
        }
        SwizzleProcId::Sample1 => {
            let mut pos = offset;
            for d in &mut dst[..dst_width] {
                *d = src[pos];
                pos += delta_src;
            }
        }
        SwizzleProcId::Sample2 => {
            let mut pos = offset;
            for out in dst[..dst_width * 2].chunks_exact_mut(2) {
                out.copy_from_slice(&src[pos..pos + 2]);
                pos += delta_src;
            }
        }
        SwizzleProcId::Sample4 => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                out.copy_from_slice(&src[pos..pos + 4]);
                pos += delta_src;
            }
        }
        SwizzleProcId::Sample6 => {
            let mut pos = offset;
            for out in dst[..dst_width * 6].chunks_exact_mut(6) {
                out.copy_from_slice(&src[pos..pos + 6]);
                pos += delta_src;
            }
        }
        SwizzleProcId::Sample8 => {
            let mut pos = offset;
            for out in dst[..dst_width * 8].chunks_exact_mut(8) {
                out.copy_from_slice(&src[pos..pos + 8]);
                pos += delta_src;
            }
        }

        // kBit
        SwizzleProcId::BitToGrayscale => {
            if delta_src == 1 && (offset & 7) == 0 {
                let start_byte = offset >> 3;
                let full_bytes = dst_width >> 3;
                let (dst_blocks, dst_tail) = dst[..dst_width].as_chunks_mut::<8>();
                for (block, &b) in dst_blocks.iter_mut().zip(&src[start_byte..start_byte + full_bytes])
                {
                    block[0] = if (b & 0x80) != 0 { 0xFF } else { 0x00 };
                    block[1] = if (b & 0x40) != 0 { 0xFF } else { 0x00 };
                    block[2] = if (b & 0x20) != 0 { 0xFF } else { 0x00 };
                    block[3] = if (b & 0x10) != 0 { 0xFF } else { 0x00 };
                    block[4] = if (b & 0x08) != 0 { 0xFF } else { 0x00 };
                    block[5] = if (b & 0x04) != 0 { 0xFF } else { 0x00 };
                    block[6] = if (b & 0x02) != 0 { 0xFF } else { 0x00 };
                    block[7] = if (b & 0x01) != 0 { 0xFF } else { 0x00 };
                }
                if !dst_tail.is_empty() {
                    let b = src[start_byte + full_bytes];
                    for (i, d) in dst_tail.iter_mut().enumerate() {
                        *d = if ((b >> (7 - i)) & 1) != 0 { 0xFF } else { 0x00 };
                    }
                }
                return;
            }
            let mut byte_idx = offset / 8;
            let mut bit_idx = offset % 8;
            let mut curr_byte = src[byte_idx];
            dst[0] = if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                0xFF
            } else {
                0x00
            };
            for d in &mut dst[1..dst_width] {
                let bit_offset = bit_idx + delta_src;
                bit_idx = bit_offset % 8;
                byte_idx += bit_offset / 8;
                curr_byte = src[byte_idx];
                *d = if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                    0xFF
                } else {
                    0x00
                };
            }
        }
        SwizzleProcId::BitToN32 => {
            let white = 0xFFFF_FFFFu32.to_ne_bytes();
            let black = 0xFF00_0000u32.to_ne_bytes();
            if delta_src == 1 && (offset & 7) == 0 {
                let start_byte = offset >> 3;
                let full_bytes = dst_width >> 3;
                let (dst_blocks, dst_tail) = dst[..dst_width * 4].as_chunks_mut::<32>();
                for (block, &b) in dst_blocks.iter_mut().zip(&src[start_byte..start_byte + full_bytes])
                {
                    let (px, _) = block.as_chunks_mut::<4>();
                    px[0] = if (b & 0x80) != 0 { white } else { black };
                    px[1] = if (b & 0x40) != 0 { white } else { black };
                    px[2] = if (b & 0x20) != 0 { white } else { black };
                    px[3] = if (b & 0x10) != 0 { white } else { black };
                    px[4] = if (b & 0x08) != 0 { white } else { black };
                    px[5] = if (b & 0x04) != 0 { white } else { black };
                    px[6] = if (b & 0x02) != 0 { white } else { black };
                    px[7] = if (b & 0x01) != 0 { white } else { black };
                }
                if !dst_tail.is_empty() {
                    let b = src[start_byte + full_bytes];
                    for (i, out) in dst_tail.chunks_exact_mut(4).enumerate() {
                        out.copy_from_slice(if ((b >> (7 - i)) & 1) != 0 {
                            &white
                        } else {
                            &black
                        });
                    }
                }
                return;
            }
            let mut byte_idx = offset / 8;
            let mut bit_idx = offset % 8;
            let mut curr_byte = src[byte_idx];
            dst[0..4].copy_from_slice(if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                &white
            } else {
                &black
            });
            for out in dst[4..dst_width * 4].chunks_exact_mut(4) {
                let bit_offset = bit_idx + delta_src;
                bit_idx = bit_offset % 8;
                byte_idx += bit_offset / 8;
                curr_byte = src[byte_idx];
                out.copy_from_slice(if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                    &white
                } else {
                    &black
                });
            }
        }
        SwizzleProcId::BitTo565 => {
            let white = 0xFFFFu16.to_ne_bytes();
            let black = 0x0000u16.to_ne_bytes();
            let mut byte_idx = offset / 8;
            let mut bit_idx = offset % 8;
            let mut curr_byte = src[byte_idx];
            dst[0..2].copy_from_slice(if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                &white
            } else {
                &black
            });
            for out in dst[2..dst_width * 2].chunks_exact_mut(2) {
                let bit_offset = bit_idx + delta_src;
                bit_idx = bit_offset % 8;
                byte_idx += bit_offset / 8;
                curr_byte = src[byte_idx];
                out.copy_from_slice(if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                    &white
                } else {
                    &black
                });
            }
        }
        SwizzleProcId::BitToF16 => {
            let half1 = SK_HALF_1 as u64;
            let white = (half1 | (half1 << 16) | (half1 << 32) | (half1 << 48)).to_ne_bytes();
            let black = (half1 << 48).to_ne_bytes();
            let mut byte_idx = offset / 8;
            let mut bit_idx = offset % 8;
            let mut curr_byte = src[byte_idx];
            dst[0..8].copy_from_slice(if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                &white
            } else {
                &black
            });
            for out in dst[8..dst_width * 8].chunks_exact_mut(8) {
                let bit_offset = bit_idx + delta_src;
                bit_idx = bit_offset % 8;
                byte_idx += bit_offset / 8;
                curr_byte = src[byte_idx];
                out.copy_from_slice(if ((curr_byte >> (7 - bit_idx)) & 1) != 0 {
                    &white
                } else {
                    &black
                });
            }
        }

        // kIndex1, kIndex2, kIndex4
        SwizzleProcId::SmallIndexTo565 => {
            let mask = ((1u32 << bpp) - 1) as u8;
            let mut byte_idx = offset / 8;
            let mut bit_idx = offset % 8;
            let mut curr_byte = src[byte_idx];
            let mut index = ((curr_byte >> (8 - bpp - bit_idx)) & mask) as usize;
            dst[0..2]
                .copy_from_slice(&pixel32_to_pixel16(ctable[index], pmcolor_is_bgra).to_ne_bytes());
            for out in dst[2..dst_width * 2].chunks_exact_mut(2) {
                let bit_offset = bit_idx + delta_src;
                bit_idx = bit_offset % 8;
                byte_idx += bit_offset / 8;
                curr_byte = src[byte_idx];
                index = ((curr_byte >> (8 - bpp - bit_idx)) & mask) as usize;
                out.copy_from_slice(
                    &pixel32_to_pixel16(ctable[index], pmcolor_is_bgra).to_ne_bytes(),
                );
            }
        }
        SwizzleProcId::SmallIndexToN32 => {
            let mask = ((1u32 << bpp) - 1) as u8;
            let mut byte_idx = offset / 8;
            let mut bit_idx = offset % 8;
            let mut curr_byte = src[byte_idx];
            let mut index = ((curr_byte >> (8 - bpp - bit_idx)) & mask) as usize;
            dst[0..4].copy_from_slice(&ctable[index].to_ne_bytes());
            for out in dst[4..dst_width * 4].chunks_exact_mut(4) {
                let bit_offset = bit_idx + delta_src;
                bit_idx = bit_offset % 8;
                byte_idx += bit_offset / 8;
                curr_byte = src[byte_idx];
                index = ((curr_byte >> (8 - bpp - bit_idx)) & mask) as usize;
                out.copy_from_slice(&ctable[index].to_ne_bytes());
            }
        }

        // kIndex8
        SwizzleProcId::IndexToN32 => {
            if delta_src == 1 && ctable.len() >= 256 {
                let table: &[u32; 256] = ctable[..256].try_into().unwrap();
                for (out, &idx) in dst[..dst_width * 4]
                    .chunks_exact_mut(4)
                    .zip(&src[offset..offset + dst_width])
                {
                    out.copy_from_slice(&table[idx as usize].to_ne_bytes());
                }
            } else {
                let mut pos = offset;
                for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                    let c = ctable[src[pos] as usize];
                    out.copy_from_slice(&c.to_ne_bytes());
                    pos += delta_src;
                }
            }
        }
        SwizzleProcId::IndexToN32SkipZ => {
            if delta_src == 1 && ctable.len() >= 256 {
                let table: &[u32; 256] = ctable[..256].try_into().unwrap();
                for (out, &idx) in dst[..dst_width * 4]
                    .chunks_exact_mut(4)
                    .zip(&src[offset..offset + dst_width])
                {
                    let c = table[idx as usize];
                    if c != 0 {
                        out.copy_from_slice(&c.to_ne_bytes());
                    }
                }
            } else {
                let mut pos = offset;
                for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                    let c = ctable[src[pos] as usize];
                    if c != 0 {
                        out.copy_from_slice(&c.to_ne_bytes());
                    }
                    pos += delta_src;
                }
            }
        }
        SwizzleProcId::IndexTo565 => {
            if delta_src == 1 && ctable.len() >= 256 {
                let table: &[u32; 256] = ctable[..256].try_into().unwrap();
                for (out, &idx) in dst[..dst_width * 2]
                    .chunks_exact_mut(2)
                    .zip(&src[offset..offset + dst_width])
                {
                    let c = pixel32_to_pixel16(table[idx as usize], pmcolor_is_bgra);
                    out.copy_from_slice(&c.to_ne_bytes());
                }
            } else {
                let mut pos = offset;
                for out in dst[..dst_width * 2].chunks_exact_mut(2) {
                    let c = pixel32_to_pixel16(ctable[src[pos] as usize], pmcolor_is_bgra);
                    out.copy_from_slice(&c.to_ne_bytes());
                    pos += delta_src;
                }
            }
        }

        // kGray
        SwizzleProcId::GrayToN32 => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_gray_n32(0xFF, src[pos]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::FastGrayToN32 => {
            for (out, &g) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width].iter())
            {
                let c = pack_gray_n32(0xFF, g);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::GrayTo565 => {
            let mut pos = offset;
            for out in dst[..dst_width * 2].chunks_exact_mut(2) {
                let g = src[pos];
                let c = pack_888_to_rgb16(g, g, g);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }

        // kGrayAlpha
        SwizzleProcId::GrayAlphaToN32Unpremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_gray_n32(src[pos + 1], src[pos]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::FastGrayAlphaToN32Unpremul => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 2].chunks_exact(2))
            {
                let c = pack_gray_n32(chunk[1], chunk[0]);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::GrayAlphaToN32Premul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let a = src[pos + 1];
                let pm = mul_div_255_round(a as u32, src[pos] as u32) as u8;
                let c = pack_gray_n32(a, pm);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::FastGrayAlphaToN32Premul => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 2].chunks_exact(2))
            {
                let a = chunk[1];
                let pm = mul_div_255_round(a as u32, chunk[0] as u32) as u8;
                let c = pack_gray_n32(a, pm);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::GrayAlphaToN32UnpremulSkipZ => {
            let (dst_off, src_off, rem) =
                skip_leading_gray_alpha_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::GrayAlphaToN32Unpremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::FastGrayAlphaToN32UnpremulSkipZ => {
            let (dst_off, src_off, rem) =
                skip_leading_gray_alpha_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::FastGrayAlphaToN32Unpremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::GrayAlphaToN32PremulSkipZ => {
            let (dst_off, src_off, rem) =
                skip_leading_gray_alpha_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::GrayAlphaToN32Premul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::FastGrayAlphaToN32PremulSkipZ => {
            let (dst_off, src_off, rem) =
                skip_leading_gray_alpha_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::FastGrayAlphaToN32Premul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::GrayAlphaToA8 => {
            let mut pos = offset;
            for d in &mut dst[..dst_width] {
                *d = src[pos + 1];
                pos += delta_src;
            }
        }

        // kBGR / kRGB
        SwizzleProcId::BgrTo565 => {
            let mut pos = offset;
            for out in dst[..dst_width * 2].chunks_exact_mut(2) {
                let c = pack_888_to_rgb16(src[pos + 2], src[pos + 1], src[pos]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::RgbToRgba => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_rgba(0xFF, src[pos], src[pos + 1], src[pos + 2]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::RgbToBgra => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_bgra(0xFF, src[pos], src[pos + 1], src[pos + 2]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::FastRgbToRgba => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 3].chunks_exact(3))
            {
                let c = pack_rgba(0xFF, chunk[0], chunk[1], chunk[2]);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::FastRgbToBgra => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 3].chunks_exact(3))
            {
                let c = pack_bgra(0xFF, chunk[0], chunk[1], chunk[2]);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::RgbTo565 => {
            let mut pos = offset;
            for out in dst[..dst_width * 2].chunks_exact_mut(2) {
                let c = pack_888_to_rgb16(src[pos], src[pos + 1], src[pos + 2]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }

        // kRGBA / kBGRA (8-bit)
        SwizzleProcId::RgbaToRgbaPremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = premul_rgba(src[pos + 3], src[pos], src[pos + 1], src[pos + 2]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::RgbaToBgraPremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = premul_bgra(src[pos + 3], src[pos], src[pos + 1], src[pos + 2]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::FastRgbaToRgbaPremul => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 4].chunks_exact(4))
            {
                let c = premul_rgba(chunk[3], chunk[0], chunk[1], chunk[2]);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::FastRgbaToBgraPremul => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 4].chunks_exact(4))
            {
                let c = premul_bgra(chunk[3], chunk[0], chunk[1], chunk[2]);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::RgbaToBgraUnpremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_bgra(src[pos + 3], src[pos], src[pos + 1], src[pos + 2]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::FastRgbaToBgraUnpremul => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 4].chunks_exact(4))
            {
                let c = pack_bgra(chunk[3], chunk[0], chunk[1], chunk[2]);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }

        // SkipLeading8888ZerosThen variants
        SwizzleProcId::RgbaToRgbaPremulSkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::RgbaToRgbaPremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::FastRgbaToRgbaPremulSkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::FastRgbaToRgbaPremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::RgbaToBgraPremulSkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::RgbaToBgraPremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::FastRgbaToBgraPremulSkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::FastRgbaToBgraPremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::RgbaToBgraUnpremulSkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::RgbaToBgraUnpremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::FastRgbaToBgraUnpremulSkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::FastRgbaToBgraUnpremul,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::Sample4SkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::Sample4,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }
        SwizzleProcId::CopySkipZ => {
            let (dst_off, src_off, rem) = skip_leading_8888_zeros(src, offset, delta_src, dst_width);
            swizzle_row(
                SwizzleProcId::Copy,
                &mut dst[dst_off..],
                &src[src_off..],
                rem,
                bpp,
                delta_src,
                0,
                ctable,
                pmcolor_is_bgra,
            );
        }

        // 16-bit per component (big-endian high bytes at even indices)
        SwizzleProcId::Rgb16ToRgba => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_rgba(0xFF, src[pos], src[pos + 2], src[pos + 4]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::Rgb16ToBgra => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_bgra(0xFF, src[pos], src[pos + 2], src[pos + 4]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::Rgb16To565 => {
            let mut pos = offset;
            for out in dst[..dst_width * 2].chunks_exact_mut(2) {
                let c = pack_888_to_rgb16(src[pos], src[pos + 2], src[pos + 4]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::Rgba16ToRgbaUnpremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_rgba(src[pos + 6], src[pos], src[pos + 2], src[pos + 4]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::Rgba16ToRgbaPremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = premul_rgba(src[pos + 6], src[pos], src[pos + 2], src[pos + 4]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::Rgba16ToBgraUnpremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = pack_bgra(src[pos + 6], src[pos], src[pos + 2], src[pos + 4]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::Rgba16ToBgraPremul => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let c = premul_bgra(src[pos + 6], src[pos], src[pos + 2], src[pos + 4]);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }

        // kInvertedCMYK
        SwizzleProcId::CmykToRgba => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let k = src[pos + 3] as u32;
                let r = mul_div_255_round(src[pos] as u32, k) as u8;
                let g = mul_div_255_round(src[pos + 1] as u32, k) as u8;
                let b = mul_div_255_round(src[pos + 2] as u32, k) as u8;
                let c = pack_rgba(0xFF, r, g, b);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::CmykToBgra => {
            let mut pos = offset;
            for out in dst[..dst_width * 4].chunks_exact_mut(4) {
                let k = src[pos + 3] as u32;
                let r = mul_div_255_round(src[pos] as u32, k) as u8;
                let g = mul_div_255_round(src[pos + 1] as u32, k) as u8;
                let b = mul_div_255_round(src[pos + 2] as u32, k) as u8;
                let c = pack_bgra(0xFF, r, g, b);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
        SwizzleProcId::FastCmykToRgba => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 4].chunks_exact(4))
            {
                let k = chunk[3] as u32;
                let r = mul_div_255_round(chunk[0] as u32, k) as u8;
                let g = mul_div_255_round(chunk[1] as u32, k) as u8;
                let b = mul_div_255_round(chunk[2] as u32, k) as u8;
                let c = pack_rgba(0xFF, r, g, b);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::FastCmykToBgra => {
            for (out, chunk) in dst[..dst_width * 4]
                .chunks_exact_mut(4)
                .zip(src[offset..offset + dst_width * 4].chunks_exact(4))
            {
                let k = chunk[3] as u32;
                let r = mul_div_255_round(chunk[0] as u32, k) as u8;
                let g = mul_div_255_round(chunk[1] as u32, k) as u8;
                let b = mul_div_255_round(chunk[2] as u32, k) as u8;
                let c = pack_bgra(0xFF, r, g, b);
                out.copy_from_slice(&c.to_ne_bytes());
            }
        }
        SwizzleProcId::CmykTo565 => {
            let mut pos = offset;
            for out in dst[..dst_width * 2].chunks_exact_mut(2) {
                let k = src[pos + 3] as u32;
                let r = mul_div_255_round(src[pos] as u32, k) as u8;
                let g = mul_div_255_round(src[pos + 1] as u32, k) as u8;
                let b = mul_div_255_round(src[pos + 2] as u32, k) as u8;
                let c = pack_888_to_rgb16(r, g, b);
                out.copy_from_slice(&c.to_ne_bytes());
                pos += delta_src;
            }
        }
    }
}

// ============================================================================
// Safe AVX2 row swizzle execution (`#![forbid(unsafe_code)]`)
// ============================================================================

#[cfg(target_arch = "x86_64")]
mod avx2_impl {
    use core::arch::x86_64::*;

    use skia_rs_color::color::mul_div_255_round;
    use skia_rs_color::swizzle::avx2 as swz;

    use super::{
        pack_888_to_rgb16, pack_bgra, pack_rgba, premul_bgra, premul_rgba,
        skip_leading_8888_zeros, skip_leading_gray_alpha_zeros, swizzle_row, SwizzleProcId,
    };

    #[inline]
    #[target_feature(enable = "avx2")]
    fn skip_leading_8888_zeros_avx2(
        src: &[u8],
        offset: usize,
        delta_src: usize,
        width: usize,
    ) -> (usize, usize, usize) {
        if delta_src != 4 {
            return skip_leading_8888_zeros(src, offset, delta_src, width);
        }
        let s = &src[offset..offset + width * 4];
        let zero = _mm256_setzero_si256();
        let (chunks, rem) = s.as_chunks::<32>();
        let mut skipped = 0usize;
        for c in chunks {
            let eq = _mm256_cmpeq_epi32(swz::load_bytes32(c), zero);
            let mask = _mm256_movemask_epi8(eq) as u32;
            if mask == 0xFFFF_FFFF {
                skipped += 8;
            } else {
                skipped += ((!mask).trailing_zeros() / 4) as usize;
                return (skipped * 4, offset + skipped * 4, width - skipped);
            }
        }
        for px in rem.chunks_exact(4) {
            if px == [0, 0, 0, 0] {
                skipped += 1;
            } else {
                break;
            }
        }
        (skipped * 4, offset + skipped * 4, width - skipped)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn skip_leading_gray_alpha_zeros_avx2(
        src: &[u8],
        offset: usize,
        delta_src: usize,
        width: usize,
    ) -> (usize, usize, usize) {
        if delta_src != 2 {
            return skip_leading_gray_alpha_zeros(src, offset, delta_src, width);
        }
        let s = &src[offset..offset + width * 2];
        let zero = _mm256_setzero_si256();
        let (chunks, rem) = s.as_chunks::<32>();
        let mut skipped = 0usize;
        for c in chunks {
            let eq = _mm256_cmpeq_epi16(swz::load_bytes32(c), zero);
            let mask = _mm256_movemask_epi8(eq) as u32;
            if mask == 0xFFFF_FFFF {
                skipped += 16;
            } else {
                skipped += ((!mask).trailing_zeros() / 2) as usize;
                return (skipped * 4, offset + skipped * 2, width - skipped);
            }
        }
        for px in rem.chunks_exact(2) {
            if px == [0, 0] {
                skipped += 1;
            } else {
                break;
            }
        }
        (skipped * 4, offset + skipped * 2, width - skipped)
    }

    /// Pack 16 `[r, g, b, _]` 32-bit pixels (`p0` = px 0..8, `p1` = px 8..16) into 16 RGB565 u16s.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack_rgba_16px_to_565(p0: __m256i, p1: __m256i) -> __m256i {
        let mr = _mm256_set1_epi32(0xF800);
        let mg = _mm256_set1_epi32(0x07E0);
        let mb = _mm256_set1_epi32(0x001F);

        let r0 = _mm256_and_si256(_mm256_slli_epi32::<8>(p0), mr);
        let g0 = _mm256_and_si256(_mm256_srli_epi32::<5>(p0), mg);
        let b0 = _mm256_and_si256(_mm256_srli_epi32::<19>(p0), mb);
        let v0 = _mm256_or_si256(_mm256_or_si256(r0, g0), b0);

        let r1 = _mm256_and_si256(_mm256_slli_epi32::<8>(p1), mr);
        let g1 = _mm256_and_si256(_mm256_srli_epi32::<5>(p1), mg);
        let b1 = _mm256_and_si256(_mm256_srli_epi32::<19>(p1), mb);
        let v1 = _mm256_or_si256(_mm256_or_si256(r1, g1), b1);

        _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packus_epi32(v0, v1))
    }

    /// BGRX (4 bpp, alpha ignored) -> BGRA (`SWAP_RB = false`) or RGBA (`SWAP_RB = true`), 8 px/iter.
    #[target_feature(enable = "avx2")]
    fn rgbx_to_opaque_avx2<const SWAP_RB: bool>(dst: &mut [u8], src: &[u8]) {
        let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let swap = swz::swap_rb_mask_256();
        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src32, src_rem) = src.as_chunks::<32>();
        for (d, s) in dst32.iter_mut().zip(src32.iter()) {
            let v = swz::load_bytes32(s);
            let v = if SWAP_RB {
                _mm256_shuffle_epi8(v, swap)
            } else {
                v
            };
            swz::store_bytes32(_mm256_or_si256(v, alpha), d);
        }
        for (out, chunk) in dst_rem.chunks_exact_mut(4).zip(src_rem.chunks_exact(4)) {
            let c = if SWAP_RB {
                pack_bgra(0xFF, chunk[0], chunk[1], chunk[2])
            } else {
                pack_rgba(0xFF, chunk[0], chunk[1], chunk[2])
            };
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    /// GrayAlpha (2 bpp) -> A8 (1 bpp), 32 px/iter.
    #[target_feature(enable = "avx2")]
    fn gray_alpha_to_a8_avx2(dst: &mut [u8], src: &[u8]) {
        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src64, src_rem) = src.as_chunks::<64>();
        for (d, s) in dst32.iter_mut().zip(src64.iter()) {
            let (s32, _) = s.as_chunks::<32>();
            let a0 = _mm256_srli_epi16::<8>(swz::load_bytes32(&s32[0]));
            let a1 = _mm256_srli_epi16::<8>(swz::load_bytes32(&s32[1]));
            let packed = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packus_epi16(a0, a1));
            swz::store_bytes32(packed, d);
        }
        for (d, chunk) in dst_rem.iter_mut().zip(src_rem.chunks_exact(2)) {
            *d = chunk[1];
        }
    }

    /// Gray8 (1 bpp) -> RGB565 (2 bpp), 16 px/iter.
    #[target_feature(enable = "avx2")]
    fn gray_to_565_avx2(dst: &mut [u8], src: &[u8]) {
        let mg = _mm256_set1_epi16(0x07E0);
        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src16, src_rem) = src.as_chunks::<16>();
        for (d, s) in dst32.iter_mut().zip(src16.iter()) {
            let g16 = _mm256_cvtepu8_epi16(swz::load_bytes16(s));
            let rb = _mm256_srli_epi16::<3>(g16);
            let g6 = _mm256_and_si256(_mm256_slli_epi16::<3>(g16), mg);
            let out = _mm256_or_si256(_mm256_or_si256(_mm256_slli_epi16::<11>(rb), g6), rb);
            swz::store_bytes32(out, d);
        }
        for (out, &g) in dst_rem.chunks_exact_mut(2).zip(src_rem.iter()) {
            out.copy_from_slice(&pack_888_to_rgb16(g, g, g).to_ne_bytes());
        }
    }

    /// RGB24 / BGR24 (3 bpp) -> RGB565 (2 bpp), 16 px/iter.
    #[target_feature(enable = "avx2")]
    fn rgb24_to_565_avx2<const IS_BGR: bool>(dst: &mut [u8], src: &[u8]) {
        let (m0, m1) = swz::rgb24_expand_masks::<IS_BGR>();
        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src48, src_rem) = src.as_chunks::<48>();
        for (d, s) in dst32.iter_mut().zip(src48.iter()) {
            let (p0, p1) = swz::rgb24_expand_16px_zero_alpha(s, m0, m1);
            swz::store_bytes32(pack_rgba_16px_to_565(p0, p1), d);
        }
        for (out, chunk) in dst_rem.chunks_exact_mut(2).zip(src_rem.chunks_exact(3)) {
            let c = if IS_BGR {
                pack_888_to_rgb16(chunk[2], chunk[1], chunk[0])
            } else {
                pack_888_to_rgb16(chunk[0], chunk[1], chunk[2])
            };
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    /// BGRX (4 bpp) -> RGB565 (2 bpp), 16 px/iter.
    #[target_feature(enable = "avx2")]
    fn bgrx_to_565_avx2(dst: &mut [u8], src: &[u8]) {
        let swap = swz::swap_rb_mask_256();
        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src64, src_rem) = src.as_chunks::<64>();
        for (d, s) in dst32.iter_mut().zip(src64.iter()) {
            let (s32, _) = s.as_chunks::<32>();
            let p0 = _mm256_shuffle_epi8(swz::load_bytes32(&s32[0]), swap);
            let p1 = _mm256_shuffle_epi8(swz::load_bytes32(&s32[1]), swap);
            swz::store_bytes32(pack_rgba_16px_to_565(p0, p1), d);
        }
        for (out, chunk) in dst_rem.chunks_exact_mut(2).zip(src_rem.chunks_exact(4)) {
            let c = pack_888_to_rgb16(chunk[2], chunk[1], chunk[0]);
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    /// Inverted CMYK (4 bpp) -> RGB565 (2 bpp), 16 px/iter.
    #[target_feature(enable = "avx2")]
    fn cmyk_to_565_avx2(dst: &mut [u8], src: &[u8]) {
        let (m_lo, m_hi, a_lo, a_hi) = swz::premul_masks_256::<false>();
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src64, src_rem) = src.as_chunks::<64>();
        for (d, s) in dst32.iter_mut().zip(src64.iter()) {
            let (s32, _) = s.as_chunks::<32>();
            let p0 = swz::premul_8px::<true>(
                swz::load_bytes32(&s32[0]),
                m_lo,
                m_hi,
                a_lo,
                a_hi,
                c128,
                c257,
                alpha_mask,
            );
            let p1 = swz::premul_8px::<true>(
                swz::load_bytes32(&s32[1]),
                m_lo,
                m_hi,
                a_lo,
                a_hi,
                c128,
                c257,
                alpha_mask,
            );
            swz::store_bytes32(pack_rgba_16px_to_565(p0, p1), d);
        }
        for (out, chunk) in dst_rem.chunks_exact_mut(2).zip(src_rem.chunks_exact(4)) {
            let k = chunk[3] as u32;
            let r = mul_div_255_round(chunk[0] as u32, k) as u8;
            let g = mul_div_255_round(chunk[1] as u32, k) as u8;
            let b = mul_div_255_round(chunk[2] as u32, k) as u8;
            out.copy_from_slice(&pack_888_to_rgb16(r, g, b).to_ne_bytes());
        }
    }

    /// 16-bit BE RGB (6 bpp) -> RGBA / BGRA (4 bpp), 8 px/iter.
    #[target_feature(enable = "avx2")]
    fn rgb16_to_n32_avx2<const SWAP_RB: bool>(dst: &mut [u8], src: &[u8]) {
        let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let (shuf0, shuf1) = if SWAP_RB {
            (
                _mm256_setr_epi8(
                    4, 2, 0, -1, 10, 8, 6, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                    4, 2, 0, -1, 10, 8, 6, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                ),
                _mm256_setr_epi8(
                    4, 2, 0, -1, 10, 8, 6, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                    8, 6, 4, -1, 14, 12, 10, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                ),
            )
        } else {
            (
                _mm256_setr_epi8(
                    0, 2, 4, -1, 6, 8, 10, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                    0, 2, 4, -1, 6, 8, 10, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                ),
                _mm256_setr_epi8(
                    0, 2, 4, -1, 6, 8, 10, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                    4, 6, 8, -1, 10, 12, 14, -1, -1, -1, -1, -1, -1, -1, -1, -1,
                ),
            )
        };
        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src48, src_rem) = src.as_chunks::<48>();
        for (d, s) in dst32.iter_mut().zip(src48.iter()) {
            let (c, _) = s.as_chunks::<16>();
            let c0 = swz::load_bytes16(&c[0]);
            let c1 = swz::load_bytes16(&c[1]);
            let c2 = swz::load_bytes16(&c[2]);
            let l1 = _mm_alignr_epi8::<12>(c1, c0);
            let l2 = _mm_alignr_epi8::<8>(c2, c1);
            let s0 = _mm256_shuffle_epi8(_mm256_set_m128i(l1, c0), shuf0);
            let s1 = _mm256_shuffle_epi8(_mm256_set_m128i(c2, l2), shuf1);
            let packed = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_unpacklo_epi64(s0, s1));
            swz::store_bytes32(_mm256_or_si256(packed, alpha), d);
        }
        for (out, chunk) in dst_rem.chunks_exact_mut(4).zip(src_rem.chunks_exact(6)) {
            let c = if SWAP_RB {
                pack_bgra(0xFF, chunk[0], chunk[2], chunk[4])
            } else {
                pack_rgba(0xFF, chunk[0], chunk[2], chunk[4])
            };
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    /// 16-bit BE RGBA (8 bpp) -> RGBA / BGRA (4 bpp, unpremul or premul), 8 px/iter.
    #[target_feature(enable = "avx2")]
    fn rgba16_to_n32_avx2<const SWAP_RB: bool, const PREMUL: bool>(dst: &mut [u8], src: &[u8]) {
        let shuf = if SWAP_RB {
            _mm256_setr_epi8(
                4, 2, 0, 6, 12, 10, 8, 14, -1, -1, -1, -1, -1, -1, -1, -1,
                4, 2, 0, 6, 12, 10, 8, 14, -1, -1, -1, -1, -1, -1, -1, -1,
            )
        } else {
            _mm256_setr_epi8(
                0, 2, 4, 6, 8, 10, 12, 14, -1, -1, -1, -1, -1, -1, -1, -1,
                0, 2, 4, 6, 8, 10, 12, 14, -1, -1, -1, -1, -1, -1, -1, -1,
            )
        };
        let (m_lo, m_hi, a_lo, a_hi) = swz::premul_masks_256::<false>();
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);

        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src64, src_rem) = src.as_chunks::<64>();
        for (d, s) in dst32.iter_mut().zip(src64.iter()) {
            let (s32, _) = s.as_chunks::<32>();
            let s0 = _mm256_shuffle_epi8(swz::load_bytes32(&s32[0]), shuf);
            let s1 = _mm256_shuffle_epi8(swz::load_bytes32(&s32[1]), shuf);
            let mut px8 =
                _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_unpacklo_epi64(s0, s1));
            if PREMUL {
                px8 = swz::premul_8px::<false>(
                    px8, m_lo, m_hi, a_lo, a_hi, c128, c257, alpha_mask,
                );
            }
            swz::store_bytes32(px8, d);
        }
        for (out, chunk) in dst_rem.chunks_exact_mut(4).zip(src_rem.chunks_exact(8)) {
            let c = match (SWAP_RB, PREMUL) {
                (false, false) => pack_rgba(chunk[6], chunk[0], chunk[2], chunk[4]),
                (true, false) => pack_bgra(chunk[6], chunk[0], chunk[2], chunk[4]),
                (false, true) => premul_rgba(chunk[6], chunk[0], chunk[2], chunk[4]),
                (true, true) => premul_bgra(chunk[6], chunk[0], chunk[2], chunk[4]),
            };
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    #[target_feature(enable = "avx2")]
    #[allow(clippy::too_many_arguments)]
    pub fn swizzle_row_avx2(
        proc: SwizzleProcId,
        dst: &mut [u8],
        src: &[u8],
        dst_width: usize,
        bpp: usize,
        delta_src: usize,
        offset: usize,
        ctable: &[u32],
        pmcolor_is_bgra: bool,
    ) {
        if dst_width == 0 {
            return;
        }

        match proc {
            // Fast 1x-sampled procs (directly dispatched to safe AVX2 kernels)
            SwizzleProcId::FastGrayToN32 => {
                swz::gray_to_rgb1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width],
                );
            }
            SwizzleProcId::FastGrayAlphaToN32Unpremul => {
                swz::graya_to_rgba_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 2],
                );
            }
            SwizzleProcId::FastGrayAlphaToN32Premul => {
                swz::graya_to_rgba_premul_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 2],
                );
            }
            SwizzleProcId::FastRgbToRgba => {
                swz::rgb_to_rgb1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 3],
                );
            }
            SwizzleProcId::FastRgbToBgra => {
                swz::rgb_to_bgr1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 3],
                );
            }
            SwizzleProcId::FastRgbaToRgbaPremul => {
                swz::rgba_to_rgba_premul_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::FastRgbaToBgraPremul => {
                swz::rgba_to_bgra_premul_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::FastRgbaToBgraUnpremul => {
                swz::rgba_to_bgra_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::FastCmykToRgba => {
                swz::inverted_cmyk_to_rgb1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::FastCmykToBgra => {
                swz::inverted_cmyk_to_bgr1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }

            // SkipZ variants with AVX2 leading-zero scan + AVX2 row swizzle
            SwizzleProcId::GrayAlphaToN32UnpremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_gray_alpha_zeros_avx2(src, offset, delta_src, dst_width);
                swizzle_row_avx2(
                    SwizzleProcId::GrayAlphaToN32Unpremul,
                    &mut dst[dst_off..],
                    &src[src_off..],
                    rem,
                    bpp,
                    delta_src,
                    0,
                    ctable,
                    pmcolor_is_bgra,
                );
            }
            SwizzleProcId::FastGrayAlphaToN32UnpremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_gray_alpha_zeros_avx2(src, offset, delta_src, dst_width);
                if rem > 0 {
                    swz::graya_to_rgba_bytes(
                        &mut dst[dst_off..dst_off + rem * 4],
                        &src[src_off..src_off + rem * 2],
                    );
                }
            }
            SwizzleProcId::GrayAlphaToN32PremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_gray_alpha_zeros_avx2(src, offset, delta_src, dst_width);
                swizzle_row_avx2(
                    SwizzleProcId::GrayAlphaToN32Premul,
                    &mut dst[dst_off..],
                    &src[src_off..],
                    rem,
                    bpp,
                    delta_src,
                    0,
                    ctable,
                    pmcolor_is_bgra,
                );
            }
            SwizzleProcId::FastGrayAlphaToN32PremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_gray_alpha_zeros_avx2(src, offset, delta_src, dst_width);
                if rem > 0 {
                    swz::graya_to_rgba_premul_bytes(
                        &mut dst[dst_off..dst_off + rem * 4],
                        &src[src_off..src_off + rem * 2],
                    );
                }
            }
            SwizzleProcId::RgbaToRgbaPremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                swizzle_row_avx2(
                    SwizzleProcId::RgbaToRgbaPremul,
                    &mut dst[dst_off..],
                    &src[src_off..],
                    rem,
                    bpp,
                    delta_src,
                    0,
                    ctable,
                    pmcolor_is_bgra,
                );
            }
            SwizzleProcId::FastRgbaToRgbaPremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                if rem > 0 {
                    swz::rgba_to_rgba_premul_bytes(
                        &mut dst[dst_off..dst_off + rem * 4],
                        &src[src_off..src_off + rem * 4],
                    );
                }
            }
            SwizzleProcId::RgbaToBgraPremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                swizzle_row_avx2(
                    SwizzleProcId::RgbaToBgraPremul,
                    &mut dst[dst_off..],
                    &src[src_off..],
                    rem,
                    bpp,
                    delta_src,
                    0,
                    ctable,
                    pmcolor_is_bgra,
                );
            }
            SwizzleProcId::FastRgbaToBgraPremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                if rem > 0 {
                    swz::rgba_to_bgra_premul_bytes(
                        &mut dst[dst_off..dst_off + rem * 4],
                        &src[src_off..src_off + rem * 4],
                    );
                }
            }
            SwizzleProcId::RgbaToBgraUnpremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                swizzle_row_avx2(
                    SwizzleProcId::RgbaToBgraUnpremul,
                    &mut dst[dst_off..],
                    &src[src_off..],
                    rem,
                    bpp,
                    delta_src,
                    0,
                    ctable,
                    pmcolor_is_bgra,
                );
            }
            SwizzleProcId::FastRgbaToBgraUnpremulSkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                if rem > 0 {
                    swz::rgba_to_bgra_bytes(
                        &mut dst[dst_off..dst_off + rem * 4],
                        &src[src_off..src_off + rem * 4],
                    );
                }
            }
            SwizzleProcId::Sample4SkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                swizzle_row(
                    SwizzleProcId::Sample4,
                    &mut dst[dst_off..],
                    &src[src_off..],
                    rem,
                    bpp,
                    delta_src,
                    0,
                    ctable,
                    pmcolor_is_bgra,
                );
            }
            SwizzleProcId::CopySkipZ => {
                let (dst_off, src_off, rem) =
                    skip_leading_8888_zeros_avx2(src, offset, delta_src, dst_width);
                if rem > 0 {
                    let len = rem * bpp;
                    dst[dst_off..dst_off + len].copy_from_slice(&src[src_off..src_off + len]);
                }
            }

            // SampleX == 1 AVX2 fast paths for procs that upstream C++ leaves scalar!
            SwizzleProcId::GrayToN32 if delta_src == 1 => {
                swz::gray_to_rgb1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width],
                );
            }
            SwizzleProcId::GrayTo565 if delta_src == 1 => {
                gray_to_565_avx2(&mut dst[..dst_width * 2], &src[offset..offset + dst_width]);
            }
            SwizzleProcId::GrayAlphaToN32Unpremul if delta_src == 2 => {
                swz::graya_to_rgba_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 2],
                );
            }
            SwizzleProcId::GrayAlphaToN32Premul if delta_src == 2 => {
                swz::graya_to_rgba_premul_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 2],
                );
            }
            SwizzleProcId::GrayAlphaToA8 if delta_src == 2 => {
                gray_alpha_to_a8_avx2(&mut dst[..dst_width], &src[offset..offset + dst_width * 2]);
            }
            SwizzleProcId::RgbToRgba if delta_src == 3 => {
                swz::rgb_to_rgb1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 3],
                );
            }
            SwizzleProcId::RgbToRgba if delta_src == 4 => {
                rgbx_to_opaque_avx2::<false>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::RgbToBgra if delta_src == 3 => {
                swz::rgb_to_bgr1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 3],
                );
            }
            SwizzleProcId::RgbToBgra if delta_src == 4 => {
                rgbx_to_opaque_avx2::<true>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::RgbTo565 if delta_src == 3 => {
                rgb24_to_565_avx2::<false>(
                    &mut dst[..dst_width * 2],
                    &src[offset..offset + dst_width * 3],
                );
            }
            SwizzleProcId::BgrTo565 if delta_src == 3 => {
                rgb24_to_565_avx2::<true>(
                    &mut dst[..dst_width * 2],
                    &src[offset..offset + dst_width * 3],
                );
            }
            SwizzleProcId::BgrTo565 if delta_src == 4 => {
                bgrx_to_565_avx2(&mut dst[..dst_width * 2], &src[offset..offset + dst_width * 4]);
            }
            SwizzleProcId::RgbaToRgbaPremul if delta_src == 4 => {
                swz::rgba_to_rgba_premul_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::RgbaToBgraPremul if delta_src == 4 => {
                swz::rgba_to_bgra_premul_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::RgbaToBgraUnpremul if delta_src == 4 => {
                swz::rgba_to_bgra_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::Rgb16ToRgba if delta_src == 6 => {
                rgb16_to_n32_avx2::<false>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 6],
                );
            }
            SwizzleProcId::Rgb16ToBgra if delta_src == 6 => {
                rgb16_to_n32_avx2::<true>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 6],
                );
            }
            SwizzleProcId::Rgba16ToRgbaUnpremul if delta_src == 8 => {
                rgba16_to_n32_avx2::<false, false>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 8],
                );
            }
            SwizzleProcId::Rgba16ToBgraUnpremul if delta_src == 8 => {
                rgba16_to_n32_avx2::<true, false>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 8],
                );
            }
            SwizzleProcId::Rgba16ToRgbaPremul if delta_src == 8 => {
                rgba16_to_n32_avx2::<false, true>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 8],
                );
            }
            SwizzleProcId::Rgba16ToBgraPremul if delta_src == 8 => {
                rgba16_to_n32_avx2::<true, true>(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 8],
                );
            }
            SwizzleProcId::CmykToRgba if delta_src == 4 => {
                swz::inverted_cmyk_to_rgb1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::CmykToBgra if delta_src == 4 => {
                swz::inverted_cmyk_to_bgr1_bytes(
                    &mut dst[..dst_width * 4],
                    &src[offset..offset + dst_width * 4],
                );
            }
            SwizzleProcId::CmykTo565 if delta_src == 4 => {
                cmyk_to_565_avx2(&mut dst[..dst_width * 2], &src[offset..offset + dst_width * 4]);
            }

            _ => {
                swizzle_row(
                    proc,
                    dst,
                    src,
                    dst_width,
                    bpp,
                    delta_src,
                    offset,
                    ctable,
                    pmcolor_is_bgra,
                );
            }
        }
    }
}

/// Safe AVX2-accelerated row swizzle entry point (`#![forbid(unsafe_code)]`).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
pub fn swizzle_row_avx2(
    proc: SwizzleProcId,
    dst: &mut [u8],
    src: &[u8],
    dst_width: usize,
    bpp: usize,
    delta_src: usize,
    offset: usize,
    ctable: &[u32],
    pmcolor_is_bgra: bool,
) {
    avx2_impl::swizzle_row_avx2(
        proc,
        dst,
        src,
        dst_width,
        bpp,
        delta_src,
        offset,
        ctable,
        pmcolor_is_bgra,
    );
}
