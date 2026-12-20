//! Safe Rust port of `src/codec/SkMaskSwizzler.cpp`.

use skia_rs_color::color::mul_div_255_round;
use skia_rs_color::image_info::{AlphaType, ColorType};
use skia_rs_color::masks::Masks;
use skia_rs_geometry::IRect;

use crate::sampler::{get_sampled_dimension, get_start_coord};

/// Identifies one of the 21 mask swizzle row procedures in `SkMaskSwizzler`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MaskSwizzleProcId {
    Mask16ToRgbaOpaque = 0,
    Mask16ToBgraOpaque = 1,
    Mask16ToRgbaUnpremul = 2,
    Mask16ToBgraUnpremul = 3,
    Mask16ToRgbaPremul = 4,
    Mask16ToBgraPremul = 5,
    Mask16To565 = 6,

    Mask24ToRgbaOpaque = 7,
    Mask24ToBgraOpaque = 8,
    Mask24ToRgbaUnpremul = 9,
    Mask24ToBgraUnpremul = 10,
    Mask24ToRgbaPremul = 11,
    Mask24ToBgraPremul = 12,
    Mask24To565 = 13,

    Mask32ToRgbaOpaque = 14,
    Mask32ToBgraOpaque = 15,
    Mask32ToRgbaUnpremul = 16,
    Mask32ToBgraUnpremul = 17,
    Mask32ToRgbaPremul = 18,
    Mask32ToBgraPremul = 19,
    Mask32To565 = 20,
}

impl MaskSwizzleProcId {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Mask16ToRgbaOpaque),
            1 => Some(Self::Mask16ToBgraOpaque),
            2 => Some(Self::Mask16ToRgbaUnpremul),
            3 => Some(Self::Mask16ToBgraUnpremul),
            4 => Some(Self::Mask16ToRgbaPremul),
            5 => Some(Self::Mask16ToBgraPremul),
            6 => Some(Self::Mask16To565),
            7 => Some(Self::Mask24ToRgbaOpaque),
            8 => Some(Self::Mask24ToBgraOpaque),
            9 => Some(Self::Mask24ToRgbaUnpremul),
            10 => Some(Self::Mask24ToBgraUnpremul),
            11 => Some(Self::Mask24ToRgbaPremul),
            12 => Some(Self::Mask24ToBgraPremul),
            13 => Some(Self::Mask24To565),
            14 => Some(Self::Mask32ToRgbaOpaque),
            15 => Some(Self::Mask32ToBgraOpaque),
            16 => Some(Self::Mask32ToRgbaUnpremul),
            17 => Some(Self::Mask32ToBgraUnpremul),
            18 => Some(Self::Mask32ToRgbaPremul),
            19 => Some(Self::Mask32ToBgraPremul),
            20 => Some(Self::Mask32To565),
            _ => None,
        }
    }

    /// Source bytes per pixel (2, 3, or 4).
    #[inline]
    pub const fn src_bytes_per_pixel(self) -> usize {
        match self as i32 {
            0..=6 => 2,
            7..=13 => 3,
            _ => 4,
        }
    }

    /// Destination bytes per pixel (2 for RGB565, 4 for RGBA/BGRA8888).
    #[inline]
    pub const fn dst_bytes_per_pixel(self) -> usize {
        match self {
            Self::Mask16To565 | Self::Mask24To565 | Self::Mask32To565 => 2,
            _ => 4,
        }
    }
}

/// Initialization parameters returned for `SkMaskSwizzler::CreateMaskSwizzler`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MaskSwizzlerInit {
    /// `-1` if `proc` is `nullptr` (unsupported color/alpha combo with valid bpp).
    pub proc_id: i32,
    pub src_offset: i32,
    pub subset_width: i32,
}

/// Selects the mask swizzle procedure matching `SkMaskSwizzler::CreateMaskSwizzler`.
/// Returns `None` if `bits_per_pixel` is not 16, 24, or 32.
pub fn select_mask_swizzler(
    dst_ct: ColorType,
    dst_at: AlphaType,
    dst_width: i32,
    src_is_opaque: bool,
    bits_per_pixel: u32,
    subset: Option<IRect>,
) -> Option<MaskSwizzlerInit> {
    let proc: Option<MaskSwizzleProcId> = match bits_per_pixel {
        16 => match dst_ct {
            ColorType::Rgba8888 => {
                if src_is_opaque {
                    Some(MaskSwizzleProcId::Mask16ToRgbaOpaque)
                } else {
                    match dst_at {
                        AlphaType::Unpremul => Some(MaskSwizzleProcId::Mask16ToRgbaUnpremul),
                        AlphaType::Premul => Some(MaskSwizzleProcId::Mask16ToRgbaPremul),
                        _ => None,
                    }
                }
            }
            ColorType::Bgra8888 => {
                if src_is_opaque {
                    Some(MaskSwizzleProcId::Mask16ToBgraOpaque)
                } else {
                    match dst_at {
                        AlphaType::Unpremul => Some(MaskSwizzleProcId::Mask16ToBgraUnpremul),
                        AlphaType::Premul => Some(MaskSwizzleProcId::Mask16ToBgraPremul),
                        _ => None,
                    }
                }
            }
            ColorType::Rgb565 => Some(MaskSwizzleProcId::Mask16To565),
            _ => None,
        },
        24 => match dst_ct {
            ColorType::Rgba8888 => {
                if src_is_opaque {
                    Some(MaskSwizzleProcId::Mask24ToRgbaOpaque)
                } else {
                    match dst_at {
                        AlphaType::Unpremul => Some(MaskSwizzleProcId::Mask24ToRgbaUnpremul),
                        AlphaType::Premul => Some(MaskSwizzleProcId::Mask24ToRgbaPremul),
                        _ => None,
                    }
                }
            }
            ColorType::Bgra8888 => {
                if src_is_opaque {
                    Some(MaskSwizzleProcId::Mask24ToBgraOpaque)
                } else {
                    match dst_at {
                        AlphaType::Unpremul => Some(MaskSwizzleProcId::Mask24ToBgraUnpremul),
                        AlphaType::Premul => Some(MaskSwizzleProcId::Mask24ToBgraPremul),
                        _ => None,
                    }
                }
            }
            ColorType::Rgb565 => Some(MaskSwizzleProcId::Mask24To565),
            _ => None,
        },
        32 => match dst_ct {
            ColorType::Rgba8888 => {
                if src_is_opaque {
                    Some(MaskSwizzleProcId::Mask32ToRgbaOpaque)
                } else {
                    match dst_at {
                        AlphaType::Unpremul => Some(MaskSwizzleProcId::Mask32ToRgbaUnpremul),
                        AlphaType::Premul => Some(MaskSwizzleProcId::Mask32ToRgbaPremul),
                        _ => None,
                    }
                }
            }
            ColorType::Bgra8888 => {
                if src_is_opaque {
                    Some(MaskSwizzleProcId::Mask32ToBgraOpaque)
                } else {
                    match dst_at {
                        AlphaType::Unpremul => Some(MaskSwizzleProcId::Mask32ToBgraUnpremul),
                        AlphaType::Premul => Some(MaskSwizzleProcId::Mask32ToBgraPremul),
                        _ => None,
                    }
                }
            }
            ColorType::Rgb565 => Some(MaskSwizzleProcId::Mask32To565),
            _ => None,
        },
        _ => return None,
    };

    let (src_offset, subset_width) = match subset {
        Some(r) => (r.left, r.width()),
        None => (0, dst_width),
    };

    Some(MaskSwizzlerInit {
        proc_id: proc.map_or(-1, |p| p as i32),
        src_offset,
        subset_width,
    })
}

/// Computes `(x0, dst_width)` for `SkMaskSwizzler::onSetSampleX`.
#[inline]
pub const fn compute_mask_sample_x(src_offset: i32, subset_width: i32, sample_x: i32) -> (i32, i32) {
    let x0 = get_start_coord(sample_x) + src_offset;
    let dst_width = get_sampled_dimension(subset_width, sample_x);
    (x0, dst_width)
}

#[inline]
const fn pack_rgba(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}

#[inline]
const fn pack_bgra(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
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

#[inline]
fn read_pixel_16(src: &[u8], byte_offset: usize) -> u32 {
    u16::from_ne_bytes([src[byte_offset], src[byte_offset + 1]]) as u32
}

#[inline]
fn read_pixel_24(src: &[u8], byte_offset: usize) -> u32 {
    (src[byte_offset] as u32)
        | ((src[byte_offset + 1] as u32) << 8)
        | ((src[byte_offset + 2] as u32) << 16)
}

#[inline]
fn read_pixel_32(src: &[u8], byte_offset: usize) -> u32 {
    u32::from_ne_bytes([
        src[byte_offset],
        src[byte_offset + 1],
        src[byte_offset + 2],
        src[byte_offset + 3],
    ])
}

/// Executes a mask swizzle row procedure in safe Rust.
pub fn swizzle_mask_row(
    proc: MaskSwizzleProcId,
    dst: &mut [u8],
    src: &[u8],
    width: usize,
    masks: &Masks,
    start_x: usize,
    sample_x: usize,
) {
    if width == 0 {
        return;
    }
    let src_bpp = proc.src_bytes_per_pixel();
    let stride = src_bpp * sample_x;
    let mut src_pos = src_bpp * start_x;

    match proc {
        MaskSwizzleProcId::Mask16ToRgbaOpaque => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_16(src, src_pos);
                let c = pack_rgba(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask16ToBgraOpaque => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_16(src, src_pos);
                let c = pack_bgra(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask16ToRgbaUnpremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_16(src, src_pos);
                let c = pack_rgba(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask16ToBgraUnpremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_16(src, src_pos);
                let c = pack_bgra(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask16ToRgbaPremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_16(src, src_pos);
                let c = premul_rgba(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask16ToBgraPremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_16(src, src_pos);
                let c = premul_bgra(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask16To565 => {
            for out in dst[..width * 2].chunks_exact_mut(2) {
                let p = read_pixel_16(src, src_pos);
                let c = pack_888_to_rgb16(masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }

        MaskSwizzleProcId::Mask24ToRgbaOpaque => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_24(src, src_pos);
                let c = pack_rgba(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask24ToBgraOpaque => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_24(src, src_pos);
                let c = pack_bgra(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask24ToRgbaUnpremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_24(src, src_pos);
                let c = pack_rgba(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask24ToBgraUnpremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_24(src, src_pos);
                let c = pack_bgra(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask24ToRgbaPremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_24(src, src_pos);
                let c = premul_rgba(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask24ToBgraPremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_24(src, src_pos);
                let c = premul_bgra(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask24To565 => {
            for out in dst[..width * 2].chunks_exact_mut(2) {
                let p = read_pixel_24(src, src_pos);
                let c = pack_888_to_rgb16(masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }

        MaskSwizzleProcId::Mask32ToRgbaOpaque => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_32(src, src_pos);
                let c = pack_rgba(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask32ToBgraOpaque => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_32(src, src_pos);
                let c = pack_bgra(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask32ToRgbaUnpremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_32(src, src_pos);
                let c = pack_rgba(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask32ToBgraUnpremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_32(src, src_pos);
                let c = pack_bgra(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask32ToRgbaPremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_32(src, src_pos);
                let c = premul_rgba(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask32ToBgraPremul => {
            for out in dst[..width * 4].chunks_exact_mut(4) {
                let p = read_pixel_32(src, src_pos);
                let c = premul_bgra(
                    masks.get_alpha(p),
                    masks.get_red(p),
                    masks.get_green(p),
                    masks.get_blue(p),
                );
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
        MaskSwizzleProcId::Mask32To565 => {
            for out in dst[..width * 2].chunks_exact_mut(2) {
                let p = read_pixel_32(src, src_pos);
                let c = pack_888_to_rgb16(masks.get_red(p), masks.get_green(p), masks.get_blue(p));
                out.copy_from_slice(&c.to_ne_bytes());
                src_pos += stride;
            }
        }
    }
}

// ============================================================================
// Safe AVX2 mask swizzle execution (`#![forbid(unsafe_code)]`)
// ============================================================================

#[cfg(target_arch = "x86_64")]
mod avx2_impl {
    use core::arch::x86_64::*;

    use skia_rs_color::masks::{MaskInfo, Masks};
    use skia_rs_color::swizzle::avx2 as swz;

    use super::{
        pack_888_to_rgb16, pack_bgra, pack_rgba, premul_bgra, premul_rgba, read_pixel_16,
        read_pixel_32, swizzle_mask_row, MaskSwizzleProcId,
    };

    /// Returns `Some(-1)` for an absent channel (`size == 0`), or `Some(byte_idx)` for a
    /// byte-aligned 8-bit channel (`mask == 0xFF << (8 * byte_idx)`), or `None` otherwise.
    #[inline]
    const fn byte_channel(info: MaskInfo) -> Option<i8> {
        if info.size == 0 {
            Some(-1)
        } else if info.size == 8 && (info.shift & 7) == 0 && info.mask == (0xFFu32 << info.shift) {
            Some((info.shift >> 3) as i8)
        } else {
            None
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn make_px_shuffle(c0: i8, c1: i8, c2: i8, c3: i8) -> __m256i {
        #[inline]
        const fn lane(c: i8, px_off: i8) -> i8 {
            if c < 0 {
                -1
            } else {
                c + px_off
            }
        }
        _mm256_setr_epi8(
            lane(c0, 0),
            lane(c1, 0),
            lane(c2, 0),
            lane(c3, 0),
            lane(c0, 4),
            lane(c1, 4),
            lane(c2, 4),
            lane(c3, 4),
            lane(c0, 8),
            lane(c1, 8),
            lane(c2, 8),
            lane(c3, 8),
            lane(c0, 12),
            lane(c1, 12),
            lane(c2, 12),
            lane(c3, 12),
            lane(c0, 0),
            lane(c1, 0),
            lane(c2, 0),
            lane(c3, 0),
            lane(c0, 4),
            lane(c1, 4),
            lane(c2, 4),
            lane(c3, 4),
            lane(c0, 8),
            lane(c1, 8),
            lane(c2, 8),
            lane(c3, 8),
            lane(c0, 12),
            lane(c1, 12),
            lane(c2, 12),
            lane(c3, 12),
        )
    }

    #[target_feature(enable = "avx2")]
    fn mask32_byte_aligned_n32<const SWAP_RB: bool, const OPAQUE: bool, const PREMUL: bool>(
        dst: &mut [u8],
        src: &[u8],
        masks: &Masks,
        r_b: i8,
        g_b: i8,
        b_b: i8,
        a_b: i8,
    ) {
        if PREMUL && a_b < 0 {
            dst.fill(0);
            return;
        }
        let (c0, c2) = if SWAP_RB { (b_b, r_b) } else { (r_b, b_b) };
        let shuf = make_px_shuffle(c0, g_b, c2, if OPAQUE { -1 } else { a_b });
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let (m_lo, m_hi, a_lo, a_hi) = swz::premul_masks_256::<false>();
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);

        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src32, src_rem) = src.as_chunks::<32>();
        for (d, s) in dst32.iter_mut().zip(src32.iter()) {
            let mut v = _mm256_shuffle_epi8(swz::load_bytes32(s), shuf);
            if OPAQUE {
                v = _mm256_or_si256(v, alpha_mask);
            } else if PREMUL {
                v = swz::premul_8px::<false>(v, m_lo, m_hi, a_lo, a_hi, c128, c257, alpha_mask);
            }
            swz::store_bytes32(v, d);
        }

        for (out, chunk) in dst_rem.chunks_exact_mut(4).zip(src_rem.chunks_exact(4)) {
            let p = read_pixel_32(chunk, 0);
            let r = masks.get_red(p);
            let g = masks.get_green(p);
            let b = masks.get_blue(p);
            let c = if OPAQUE {
                if SWAP_RB {
                    pack_bgra(0xFF, r, g, b)
                } else {
                    pack_rgba(0xFF, r, g, b)
                }
            } else {
                let a = masks.get_alpha(p);
                match (SWAP_RB, PREMUL) {
                    (false, false) => pack_rgba(a, r, g, b),
                    (true, false) => pack_bgra(a, r, g, b),
                    (false, true) => premul_rgba(a, r, g, b),
                    (true, true) => premul_bgra(a, r, g, b),
                }
            };
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    #[target_feature(enable = "avx2")]
    fn mask32_byte_aligned_565(
        dst: &mut [u8],
        src: &[u8],
        masks: &Masks,
        r_b: i8,
        g_b: i8,
        b_b: i8,
    ) {
        let shuf = make_px_shuffle(r_b, g_b, b_b, -1);
        let mr = _mm256_set1_epi32(0xF800);
        let mg = _mm256_set1_epi32(0x07E0);
        let mb = _mm256_set1_epi32(0x001F);

        let (dst32, dst_rem) = dst.as_chunks_mut::<32>();
        let (src64, src_rem) = src.as_chunks::<64>();
        for (d, s) in dst32.iter_mut().zip(src64.iter()) {
            let (s32, _) = s.as_chunks::<32>();
            let p0 = _mm256_shuffle_epi8(swz::load_bytes32(&s32[0]), shuf);
            let p1 = _mm256_shuffle_epi8(swz::load_bytes32(&s32[1]), shuf);

            let v0 = _mm256_or_si256(
                _mm256_or_si256(
                    _mm256_and_si256(_mm256_slli_epi32::<8>(p0), mr),
                    _mm256_and_si256(_mm256_srli_epi32::<5>(p0), mg),
                ),
                _mm256_and_si256(_mm256_srli_epi32::<19>(p0), mb),
            );
            let v1 = _mm256_or_si256(
                _mm256_or_si256(
                    _mm256_and_si256(_mm256_slli_epi32::<8>(p1), mr),
                    _mm256_and_si256(_mm256_srli_epi32::<5>(p1), mg),
                ),
                _mm256_and_si256(_mm256_srli_epi32::<19>(p1), mb),
            );
            let packed = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packus_epi32(v0, v1));
            swz::store_bytes32(packed, d);
        }

        for (out, chunk) in dst_rem.chunks_exact_mut(2).zip(src_rem.chunks_exact(4)) {
            let p = read_pixel_32(chunk, 0);
            let c = pack_888_to_rgb16(masks.get_red(p), masks.get_green(p), masks.get_blue(p));
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    #[inline]
    const fn is_rgb565_masks(m: &Masks) -> bool {
        m.red.mask == 0xF800
            && m.red.shift == 11
            && m.red.size == 5
            && m.green.mask == 0x07E0
            && m.green.shift == 5
            && m.green.size == 6
            && m.blue.mask == 0x001F
            && m.blue.shift == 0
            && m.blue.size == 5
            && m.alpha.size == 0
    }

    #[inline]
    const fn is_rgb555_masks(m: &Masks) -> bool {
        m.red.mask == 0x7C00
            && m.red.shift == 10
            && m.red.size == 5
            && m.green.mask == 0x03E0
            && m.green.shift == 5
            && m.green.size == 5
            && m.blue.mask == 0x001F
            && m.blue.shift == 0
            && m.blue.size == 5
            && m.alpha.size == 0
    }

    /// 16-bit RGB565 or RGB555 -> RGBA/BGRA (opaque), 16 px/iter AVX2.
    /// Uses exact `(c5 * 527 + 23) >> 6` and `(c6 * 259 + 33) >> 6` matching
    /// `N_BIT_TO_8_BIT_LOOKUP_TABLE` for all 32 / 64 inputs.
    #[target_feature(enable = "avx2")]
    fn mask16_565_or_555_to_n32<const IS_565: bool, const SWAP_RB: bool>(
        dst: &mut [u8],
        src: &[u8],
        masks: &Masks,
    ) {
        let c527 = _mm256_set1_epi16(527);
        let c23 = _mm256_set1_epi16(23);
        let c259 = _mm256_set1_epi16(259);
        let c33 = _mm256_set1_epi16(33);
        let m5 = _mm256_set1_epi16(0x1F);
        let m6 = _mm256_set1_epi16(0x3F);
        let alpha_hi = _mm256_set1_epi16(0xFF00u16 as i16);

        let (dst64, dst_rem) = dst.as_chunks_mut::<64>();
        let (src32, src_rem) = src.as_chunks::<32>();
        for (d, s) in dst64.iter_mut().zip(src32.iter()) {
            let px = swz::load_bytes32(s);
            let (r5, g8) = if IS_565 {
                let r5 = _mm256_srli_epi16::<11>(px);
                let g6 = _mm256_and_si256(_mm256_srli_epi16::<5>(px), m6);
                let g8 = _mm256_srli_epi16::<6>(_mm256_add_epi16(_mm256_mullo_epi16(g6, c259), c33));
                (r5, g8)
            } else {
                let r5 = _mm256_and_si256(_mm256_srli_epi16::<10>(px), m5);
                let g5 = _mm256_and_si256(_mm256_srli_epi16::<5>(px), m5);
                let g8 = _mm256_srli_epi16::<6>(_mm256_add_epi16(_mm256_mullo_epi16(g5, c527), c23));
                (r5, g8)
            };
            let b5 = _mm256_and_si256(px, m5);
            let r8 = _mm256_srli_epi16::<6>(_mm256_add_epi16(_mm256_mullo_epi16(r5, c527), c23));
            let b8 = _mm256_srli_epi16::<6>(_mm256_add_epi16(_mm256_mullo_epi16(b5, c527), c23));

            let (c0, c2) = if SWAP_RB { (b8, r8) } else { (r8, b8) };
            let c0g = _mm256_or_si256(c0, _mm256_slli_epi16::<8>(g8));
            let c2a = _mm256_or_si256(c2, alpha_hi);
            let lo = _mm256_unpacklo_epi16(c0g, c2a);
            let hi = _mm256_unpackhi_epi16(c0g, c2a);
            let o0 = _mm256_permute2x128_si256::<0x20>(lo, hi);
            let o1 = _mm256_permute2x128_si256::<0x31>(lo, hi);

            let (d32, _) = d.as_chunks_mut::<32>();
            swz::store_bytes32(o0, &mut d32[0]);
            swz::store_bytes32(o1, &mut d32[1]);
        }

        for (out, chunk) in dst_rem.chunks_exact_mut(4).zip(src_rem.chunks_exact(2)) {
            let p = read_pixel_16(chunk, 0);
            let c = if SWAP_RB {
                pack_bgra(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p))
            } else {
                pack_rgba(0xFF, masks.get_red(p), masks.get_green(p), masks.get_blue(p))
            };
            out.copy_from_slice(&c.to_ne_bytes());
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn swizzle_mask_row_avx2(
        proc: MaskSwizzleProcId,
        dst: &mut [u8],
        src: &[u8],
        width: usize,
        masks: &Masks,
        start_x: usize,
        sample_x: usize,
    ) {
        if width == 0 {
            return;
        }
        if sample_x == 1 {
            match proc {
                // 32-bit byte-aligned mask fast paths (covers 99% of 32-bit BMP/ICO bitfields)
                MaskSwizzleProcId::Mask32ToRgbaOpaque
                | MaskSwizzleProcId::Mask32ToBgraOpaque
                | MaskSwizzleProcId::Mask32ToRgbaUnpremul
                | MaskSwizzleProcId::Mask32ToBgraUnpremul
                | MaskSwizzleProcId::Mask32ToRgbaPremul
                | MaskSwizzleProcId::Mask32ToBgraPremul
                | MaskSwizzleProcId::Mask32To565 => {
                    if let (Some(rb), Some(gb), Some(bb), Some(ab)) = (
                        byte_channel(masks.red),
                        byte_channel(masks.green),
                        byte_channel(masks.blue),
                        byte_channel(masks.alpha),
                    ) {
                        let s = &src[start_x * 4..start_x * 4 + width * 4];
                        match proc {
                            MaskSwizzleProcId::Mask32ToRgbaOpaque => {
                                mask32_byte_aligned_n32::<false, true, false>(
                                    &mut dst[..width * 4],
                                    s,
                                    masks,
                                    rb,
                                    gb,
                                    bb,
                                    ab,
                                );
                                return;
                            }
                            MaskSwizzleProcId::Mask32ToBgraOpaque => {
                                mask32_byte_aligned_n32::<true, true, false>(
                                    &mut dst[..width * 4],
                                    s,
                                    masks,
                                    rb,
                                    gb,
                                    bb,
                                    ab,
                                );
                                return;
                            }
                            MaskSwizzleProcId::Mask32ToRgbaUnpremul => {
                                mask32_byte_aligned_n32::<false, false, false>(
                                    &mut dst[..width * 4],
                                    s,
                                    masks,
                                    rb,
                                    gb,
                                    bb,
                                    ab,
                                );
                                return;
                            }
                            MaskSwizzleProcId::Mask32ToBgraUnpremul => {
                                mask32_byte_aligned_n32::<true, false, false>(
                                    &mut dst[..width * 4],
                                    s,
                                    masks,
                                    rb,
                                    gb,
                                    bb,
                                    ab,
                                );
                                return;
                            }
                            MaskSwizzleProcId::Mask32ToRgbaPremul => {
                                mask32_byte_aligned_n32::<false, false, true>(
                                    &mut dst[..width * 4],
                                    s,
                                    masks,
                                    rb,
                                    gb,
                                    bb,
                                    ab,
                                );
                                return;
                            }
                            MaskSwizzleProcId::Mask32ToBgraPremul => {
                                mask32_byte_aligned_n32::<true, false, true>(
                                    &mut dst[..width * 4],
                                    s,
                                    masks,
                                    rb,
                                    gb,
                                    bb,
                                    ab,
                                );
                                return;
                            }
                            MaskSwizzleProcId::Mask32To565 => {
                                mask32_byte_aligned_565(
                                    &mut dst[..width * 2],
                                    s,
                                    masks,
                                    rb,
                                    gb,
                                    bb,
                                );
                                return;
                            }
                            _ => unreachable!(),
                        }
                    }
                }

                // 24-bit BGR / RGB opaque fast paths (16 px/iter AVX2)
                MaskSwizzleProcId::Mask24ToRgbaOpaque | MaskSwizzleProcId::Mask24ToBgraOpaque => {
                    if let (Some(rb), Some(gb), Some(bb)) = (
                        byte_channel(masks.red),
                        byte_channel(masks.green),
                        byte_channel(masks.blue),
                    ) {
                        let s = &src[start_x * 3..start_x * 3 + width * 3];
                        let d = &mut dst[..width * 4];
                        let is_bgr = rb == 2 && gb == 1 && bb == 0;
                        let is_rgb = rb == 0 && gb == 1 && bb == 2;
                        if is_bgr || is_rgb {
                            let swap_rb = is_bgr
                                ^ matches!(proc, MaskSwizzleProcId::Mask24ToBgraOpaque);
                            if swap_rb {
                                swz::rgb_to_bgr1_bytes(d, s);
                            } else {
                                swz::rgb_to_rgb1_bytes(d, s);
                            }
                            return;
                        }
                    }
                }
                MaskSwizzleProcId::Mask24ToRgbaPremul | MaskSwizzleProcId::Mask24ToBgraPremul
                    if masks.alpha.size == 0 =>
                {
                    dst[..width * 4].fill(0);
                    return;
                }

                // 16-bit RGB565 / RGB555 fast paths (16 px/iter AVX2)
                MaskSwizzleProcId::Mask16ToRgbaOpaque => {
                    let s = &src[start_x * 2..start_x * 2 + width * 2];
                    if is_rgb565_masks(masks) {
                        mask16_565_or_555_to_n32::<true, false>(&mut dst[..width * 4], s, masks);
                        return;
                    }
                    if is_rgb555_masks(masks) {
                        mask16_565_or_555_to_n32::<false, false>(&mut dst[..width * 4], s, masks);
                        return;
                    }
                }
                MaskSwizzleProcId::Mask16ToBgraOpaque => {
                    let s = &src[start_x * 2..start_x * 2 + width * 2];
                    if is_rgb565_masks(masks) {
                        mask16_565_or_555_to_n32::<true, true>(&mut dst[..width * 4], s, masks);
                        return;
                    }
                    if is_rgb555_masks(masks) {
                        mask16_565_or_555_to_n32::<false, true>(&mut dst[..width * 4], s, masks);
                        return;
                    }
                }
                MaskSwizzleProcId::Mask16To565 if is_rgb565_masks(masks) => {
                    let s = &src[start_x * 2..start_x * 2 + width * 2];
                    dst[..width * 2].copy_from_slice(s);
                    return;
                }
                MaskSwizzleProcId::Mask16ToRgbaPremul | MaskSwizzleProcId::Mask16ToBgraPremul
                    if masks.alpha.size == 0 =>
                {
                    dst[..width * 4].fill(0);
                    return;
                }

                _ => {}
            }
        }

        swizzle_mask_row(proc, dst, src, width, masks, start_x, sample_x);
    }
}

/// Safe AVX2-accelerated mask swizzle entry point (`#![forbid(unsafe_code)]`).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn swizzle_mask_row_avx2(
    proc: MaskSwizzleProcId,
    dst: &mut [u8],
    src: &[u8],
    width: usize,
    masks: &Masks,
    start_x: usize,
    sample_x: usize,
) {
    avx2_impl::swizzle_mask_row_avx2(proc, dst, src, width, masks, start_x, sample_x);
}
