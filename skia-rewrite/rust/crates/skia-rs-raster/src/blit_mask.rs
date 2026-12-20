//! Safe Rust port of `src/core/SkBlitMask_opts.cpp` and `src/opts/SkBlitMask_opts.h`.

#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

use skia_rs_color::color::{color_get_a, premultiply_color};

use crate::blit_row::alpha_mul_q;
#[cfg(target_arch = "x86_64")]
use crate::blit_row::{load_u32x16, load_u32x4, load_u32x8, store_u32x16, store_u32x4, store_u32x8};
#[cfg(target_arch = "aarch64")]
use crate::blit_row::{load_u32x4_neon, store_u32x4_neon};

/// `SK_ColorBLACK` = `0xFF000000`.
pub const COLOR_BLACK: u32 = 0xFF00_0000;

/// Exact port of `skvx::approx_scale(x, y)` = `(x * y + x) / 256` = `(x * (y + 1)) >> 8`.
#[inline]
pub const fn approx_scale_u8(x: u8, y: u8) -> u8 {
    (((x as u16) * (y as u16) + (x as u16)) >> 8) as u8
}

/// Exact port of `skvx::div255(x)` = `(x + 127) / 255`.
#[inline]
pub const fn div255_u16(x: u16) -> u8 {
    ((x as u32 + 127) / 255) as u8
}

/// Exact port of `blit_mask_d32_a8_black` for a single row.
///
/// Formula (matching `SkBlitMask_opts.h` both `Sk4px` and NEON):
/// `d' = (aa << 24) + SkAlphaMulQ(d, 256 - aa)`
#[inline]
pub fn blit_mask_d32_a8_row_black(dst: &mut [u32], mask: &[u8]) {
    for (d, &aa) in dst.iter_mut().zip(mask.iter()) {
        let a = aa as u32;
        *d = (a << 24) + alpha_mul_q(*d, 256 - a);
    }
}

/// Exact port of `blit_mask_d32_a8_opaque` for a single row (`pmc` is premul opaque color).
///
/// Formula (matching `SkBlitMask_opts.h` both `Sk4px` and NEON):
/// `d' = SkAlphaMulQ(pmc, aa + 1) + SkAlphaMulQ(d, 256 - aa)`
#[inline]
pub fn blit_mask_d32_a8_row_opaque(dst: &mut [u32], mask: &[u8], pmc: u32) {
    for (d, &aa) in dst.iter_mut().zip(mask.iter()) {
        let a = aa as u32;
        *d = alpha_mul_q(pmc, a + 1) + alpha_mul_q(*d, 256 - a);
    }
}

/// Exact port of `blit_mask_d32_a8_general` for a single row (`pmc` is premul color).
///
/// Formula (matching `SkBlitMask_opts.h` both `Sk4px` and NEON):
/// `left = SkAlphaMulQ(pmc, aa + 1)`
/// `right = SkAlphaMulQ(d, 256 - (left >> 24))`
/// `d' = left + right`
#[inline]
pub fn blit_mask_d32_a8_row_general(dst: &mut [u32], mask: &[u8], pmc: u32) {
    for (d, &aa) in dst.iter_mut().zip(mask.iter()) {
        let left = alpha_mul_q(pmc, aa as u32 + 1);
        let scale = 256 - (left >> 24);
        *d = left + alpha_mul_q(*d, scale);
    }
}

/// Dispatch mode for `blit_mask_d32_a8`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlitMaskMode {
    Black,
    Opaque(u32),
    General(u32),
}

/// Precompute the premultiplied color and specialized mode for `blit_mask_d32_a8`.
#[inline]
pub const fn blit_mask_mode(color: u32, is_bgra: bool) -> BlitMaskMode {
    if color == COLOR_BLACK {
        BlitMaskMode::Black
    } else if color_get_a(color) == 0xFF {
        BlitMaskMode::Opaque(premultiply_color(color, is_bgra))
    } else {
        BlitMaskMode::General(premultiply_color(color, is_bgra))
    }
}

/// Blit a single A8 mask row onto a 32-bit premultiplied destination row.
#[inline]
pub fn blit_mask_d32_a8_row(dst: &mut [u32], mask: &[u8], mode: BlitMaskMode) {
    match mode {
        BlitMaskMode::Black => blit_mask_d32_a8_row_black(dst, mask),
        BlitMaskMode::Opaque(pmc) => blit_mask_d32_a8_row_opaque(dst, mask, pmc),
        BlitMaskMode::General(pmc) => blit_mask_d32_a8_row_general(dst, mask, pmc),
    }
}

/// AVX2-accelerated `blit_mask_d32_a8_row_black` (8-wide AVX2 + 4-wide SSE2 + scalar tail).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn blit_mask_d32_a8_row_black_avx2(dst: &mut [u32], mask: &[u8]) {
    let n = dst.len().min(mask.len());
    let (dst8, dst_rem8) = dst[..n].as_chunks_mut::<8>();
    let (mask8, mask_rem8) = mask[..n].as_chunks::<8>();

    if !dst8.is_empty() {
        let mask_rb = _mm256_set1_epi32(0x00ff_00ff);
        let c256 = _mm256_set1_epi16(256);
        for (dc, mc) in dst8.iter_mut().zip(mask8.iter()) {
            let aa32 = _mm256_setr_epi32(
                mc[0] as i32,
                mc[1] as i32,
                mc[2] as i32,
                mc[3] as i32,
                mc[4] as i32,
                mc[5] as i32,
                mc[6] as i32,
                mc[7] as i32,
            );
            let aa_x2 = _mm256_or_si256(aa32, _mm256_slli_epi32::<16>(aa32));
            let scale_x2 = _mm256_sub_epi16(c256, aa_x2);
            let d = load_u32x8(dc);
            let rb = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(
                _mm256_and_si256(mask_rb, d),
                scale_x2,
            ));
            let ga = _mm256_andnot_si256(
                mask_rb,
                _mm256_mullo_epi16(_mm256_srli_epi16::<8>(d), scale_x2),
            );
            let res = _mm256_add_epi32(_mm256_slli_epi32::<24>(aa32), _mm256_or_si256(rb, ga));
            store_u32x8(res, dc);
        }
    }

    let (dst4, dst_rem4) = dst_rem8.as_chunks_mut::<4>();
    let (mask4, mask_rem4) = mask_rem8.as_chunks::<4>();
    if !dst4.is_empty() {
        let mask_rb = _mm_set1_epi32(0x00ff_00ff);
        let c256 = _mm_set1_epi16(256);
        for (dc, mc) in dst4.iter_mut().zip(mask4.iter()) {
            let aa32 = _mm_setr_epi32(mc[0] as i32, mc[1] as i32, mc[2] as i32, mc[3] as i32);
            let aa_x2 = _mm_or_si128(aa32, _mm_slli_epi32::<16>(aa32));
            let scale_x2 = _mm_sub_epi16(c256, aa_x2);
            let d = load_u32x4(dc);
            let rb = _mm_srli_epi16::<8>(_mm_mullo_epi16(_mm_and_si128(mask_rb, d), scale_x2));
            let ga = _mm_andnot_si128(
                mask_rb,
                _mm_mullo_epi16(_mm_srli_epi16::<8>(d), scale_x2),
            );
            let res = _mm_add_epi32(_mm_slli_epi32::<24>(aa32), _mm_or_si128(rb, ga));
            store_u32x4(res, dc);
        }
    }

    if !dst_rem4.is_empty() {
        blit_mask_d32_a8_row_black(dst_rem4, mask_rem4);
    }
}

/// AVX2-accelerated `blit_mask_d32_a8_row_opaque` (8-wide AVX2 + 4-wide SSE2 + scalar tail).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn blit_mask_d32_a8_row_opaque_avx2(dst: &mut [u32], mask: &[u8], pmc: u32) {
    let n = dst.len().min(mask.len());
    let (dst8, dst_rem8) = dst[..n].as_chunks_mut::<8>();
    let (mask8, mask_rem8) = mask[..n].as_chunks::<8>();

    if !dst8.is_empty() {
        let mask_rb = _mm256_set1_epi32(0x00ff_00ff);
        let c256 = _mm256_set1_epi16(256);
        let c1 = _mm256_set1_epi16(1);
        let pmc_rb = _mm256_set1_epi32((pmc & 0x00ff_00ff) as i32);
        let pmc_ga = _mm256_set1_epi32(((pmc >> 8) & 0x00ff_00ff) as i32);
        for (dc, mc) in dst8.iter_mut().zip(mask8.iter()) {
            let aa32 = _mm256_setr_epi32(
                mc[0] as i32,
                mc[1] as i32,
                mc[2] as i32,
                mc[3] as i32,
                mc[4] as i32,
                mc[5] as i32,
                mc[6] as i32,
                mc[7] as i32,
            );
            let aa_x2 = _mm256_or_si256(aa32, _mm256_slli_epi32::<16>(aa32));
            let aa1_x2 = _mm256_add_epi16(aa_x2, c1);
            let scale_x2 = _mm256_sub_epi16(c256, aa_x2);

            let left_rb = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(pmc_rb, aa1_x2));
            let left_ga = _mm256_andnot_si256(mask_rb, _mm256_mullo_epi16(pmc_ga, aa1_x2));
            let left = _mm256_or_si256(left_rb, left_ga);

            let d = load_u32x8(dc);
            let right_rb = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(
                _mm256_and_si256(mask_rb, d),
                scale_x2,
            ));
            let right_ga = _mm256_andnot_si256(
                mask_rb,
                _mm256_mullo_epi16(_mm256_srli_epi16::<8>(d), scale_x2),
            );
            let right = _mm256_or_si256(right_rb, right_ga);

            store_u32x8(_mm256_add_epi32(left, right), dc);
        }
    }

    let (dst4, dst_rem4) = dst_rem8.as_chunks_mut::<4>();
    let (mask4, mask_rem4) = mask_rem8.as_chunks::<4>();
    if !dst4.is_empty() {
        let mask_rb = _mm_set1_epi32(0x00ff_00ff);
        let c256 = _mm_set1_epi16(256);
        let c1 = _mm_set1_epi16(1);
        let pmc_rb = _mm_set1_epi32((pmc & 0x00ff_00ff) as i32);
        let pmc_ga = _mm_set1_epi32(((pmc >> 8) & 0x00ff_00ff) as i32);
        for (dc, mc) in dst4.iter_mut().zip(mask4.iter()) {
            let aa32 = _mm_setr_epi32(mc[0] as i32, mc[1] as i32, mc[2] as i32, mc[3] as i32);
            let aa_x2 = _mm_or_si128(aa32, _mm_slli_epi32::<16>(aa32));
            let aa1_x2 = _mm_add_epi16(aa_x2, c1);
            let scale_x2 = _mm_sub_epi16(c256, aa_x2);

            let left_rb = _mm_srli_epi16::<8>(_mm_mullo_epi16(pmc_rb, aa1_x2));
            let left_ga = _mm_andnot_si128(mask_rb, _mm_mullo_epi16(pmc_ga, aa1_x2));
            let left = _mm_or_si128(left_rb, left_ga);

            let d = load_u32x4(dc);
            let right_rb = _mm_srli_epi16::<8>(_mm_mullo_epi16(
                _mm_and_si128(mask_rb, d),
                scale_x2,
            ));
            let right_ga = _mm_andnot_si128(
                mask_rb,
                _mm_mullo_epi16(_mm_srli_epi16::<8>(d), scale_x2),
            );
            let right = _mm_or_si128(right_rb, right_ga);

            store_u32x4(_mm_add_epi32(left, right), dc);
        }
    }

    if !dst_rem4.is_empty() {
        blit_mask_d32_a8_row_opaque(dst_rem4, mask_rem4, pmc);
    }
}

/// AVX2-accelerated `blit_mask_d32_a8_row_general` (8-wide AVX2 + 4-wide SSE2 + scalar tail).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn blit_mask_d32_a8_row_general_avx2(dst: &mut [u32], mask: &[u8], pmc: u32) {
    let n = dst.len().min(mask.len());
    let (dst8, dst_rem8) = dst[..n].as_chunks_mut::<8>();
    let (mask8, mask_rem8) = mask[..n].as_chunks::<8>();

    if !dst8.is_empty() {
        let mask_rb = _mm256_set1_epi32(0x00ff_00ff);
        let c256 = _mm256_set1_epi16(256);
        let c1 = _mm256_set1_epi16(1);
        let pmc_rb = _mm256_set1_epi32((pmc & 0x00ff_00ff) as i32);
        let pmc_ga = _mm256_set1_epi32(((pmc >> 8) & 0x00ff_00ff) as i32);
        for (dc, mc) in dst8.iter_mut().zip(mask8.iter()) {
            let aa32 = _mm256_setr_epi32(
                mc[0] as i32,
                mc[1] as i32,
                mc[2] as i32,
                mc[3] as i32,
                mc[4] as i32,
                mc[5] as i32,
                mc[6] as i32,
                mc[7] as i32,
            );
            let aa_x2 = _mm256_or_si256(aa32, _mm256_slli_epi32::<16>(aa32));
            let aa1_x2 = _mm256_add_epi16(aa_x2, c1);

            let left_rb = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(pmc_rb, aa1_x2));
            let left_ga = _mm256_andnot_si256(mask_rb, _mm256_mullo_epi16(pmc_ga, aa1_x2));
            let left = _mm256_or_si256(left_rb, left_ga);

            let left_a = _mm256_srli_epi32::<24>(left);
            let left_a_x2 = _mm256_or_si256(left_a, _mm256_slli_epi32::<16>(left_a));
            let scale_x2 = _mm256_sub_epi16(c256, left_a_x2);

            let d = load_u32x8(dc);
            let right_rb = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(
                _mm256_and_si256(mask_rb, d),
                scale_x2,
            ));
            let right_ga = _mm256_andnot_si256(
                mask_rb,
                _mm256_mullo_epi16(_mm256_srli_epi16::<8>(d), scale_x2),
            );
            let right = _mm256_or_si256(right_rb, right_ga);

            store_u32x8(_mm256_add_epi32(left, right), dc);
        }
    }

    let (dst4, dst_rem4) = dst_rem8.as_chunks_mut::<4>();
    let (mask4, mask_rem4) = mask_rem8.as_chunks::<4>();
    if !dst4.is_empty() {
        let mask_rb = _mm_set1_epi32(0x00ff_00ff);
        let c256 = _mm_set1_epi16(256);
        let c1 = _mm_set1_epi16(1);
        let pmc_rb = _mm_set1_epi32((pmc & 0x00ff_00ff) as i32);
        let pmc_ga = _mm_set1_epi32(((pmc >> 8) & 0x00ff_00ff) as i32);
        for (dc, mc) in dst4.iter_mut().zip(mask4.iter()) {
            let aa32 = _mm_setr_epi32(mc[0] as i32, mc[1] as i32, mc[2] as i32, mc[3] as i32);
            let aa_x2 = _mm_or_si128(aa32, _mm_slli_epi32::<16>(aa32));
            let aa1_x2 = _mm_add_epi16(aa_x2, c1);

            let left_rb = _mm_srli_epi16::<8>(_mm_mullo_epi16(pmc_rb, aa1_x2));
            let left_ga = _mm_andnot_si128(mask_rb, _mm_mullo_epi16(pmc_ga, aa1_x2));
            let left = _mm_or_si128(left_rb, left_ga);

            let left_a = _mm_srli_epi32::<24>(left);
            let left_a_x2 = _mm_or_si128(left_a, _mm_slli_epi32::<16>(left_a));
            let scale_x2 = _mm_sub_epi16(c256, left_a_x2);

            let d = load_u32x4(dc);
            let right_rb = _mm_srli_epi16::<8>(_mm_mullo_epi16(
                _mm_and_si128(mask_rb, d),
                scale_x2,
            ));
            let right_ga = _mm_andnot_si128(
                mask_rb,
                _mm_mullo_epi16(_mm_srli_epi16::<8>(d), scale_x2),
            );
            let right = _mm_or_si128(right_rb, right_ga);

            store_u32x4(_mm_add_epi32(left, right), dc);
        }
    }

    if !dst_rem4.is_empty() {
        blit_mask_d32_a8_row_general(dst_rem4, mask_rem4, pmc);
    }
}

/// AVX2-accelerated single A8 mask row blit onto a 32-bit premultiplied destination row.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn blit_mask_d32_a8_row_avx2(dst: &mut [u32], mask: &[u8], mode: BlitMaskMode) {
    match mode {
        BlitMaskMode::Black => blit_mask_d32_a8_row_black_avx2(dst, mask),
        BlitMaskMode::Opaque(pmc) => blit_mask_d32_a8_row_opaque_avx2(dst, mask, pmc),
        BlitMaskMode::General(pmc) => blit_mask_d32_a8_row_general_avx2(dst, mask, pmc),
    }
}

/// Safe AVX-512F+BW+VL `blit_mask_d32_a8_row_black` (16-wide ZMM + AVX2/SSE2/scalar tail).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
pub fn blit_mask_d32_a8_row_black_avx512(dst: &mut [u32], mask: &[u8]) {
    let n = dst.len().min(mask.len());
    let (dst16, dst_rem16) = dst[..n].as_chunks_mut::<16>();
    let (mask16, mask_rem16) = mask[..n].as_chunks::<16>();

    if !dst16.is_empty() {
        let mask_rb = _mm512_set1_epi32(0x00ff_00ff);
        let c256 = _mm512_set1_epi16(256);
        for (dc, mc) in dst16.iter_mut().zip(mask16.iter()) {
            let aa32 = _mm512_setr_epi32(
                mc[0] as i32, mc[1] as i32, mc[2] as i32, mc[3] as i32,
                mc[4] as i32, mc[5] as i32, mc[6] as i32, mc[7] as i32,
                mc[8] as i32, mc[9] as i32, mc[10] as i32, mc[11] as i32,
                mc[12] as i32, mc[13] as i32, mc[14] as i32, mc[15] as i32,
            );
            let aa_x2 = _mm512_or_si512(aa32, _mm512_slli_epi32::<16>(aa32));
            let scale_x2 = _mm512_sub_epi16(c256, aa_x2);
            let d = load_u32x16(dc);
            let rb = _mm512_srli_epi16::<8>(_mm512_mullo_epi16(
                _mm512_and_si512(mask_rb, d),
                scale_x2,
            ));
            let ga = _mm512_andnot_si512(
                mask_rb,
                _mm512_mullo_epi16(_mm512_srli_epi16::<8>(d), scale_x2),
            );
            let res = _mm512_add_epi32(_mm512_slli_epi32::<24>(aa32), _mm512_or_si512(rb, ga));
            store_u32x16(res, dc);
        }
    }

    if !dst_rem16.is_empty() {
        blit_mask_d32_a8_row_black_avx2(dst_rem16, mask_rem16);
    }
}

/// Safe AVX-512F+BW+VL `blit_mask_d32_a8_row_opaque` (16-wide ZMM + AVX2/SSE2/scalar tail).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
pub fn blit_mask_d32_a8_row_opaque_avx512(dst: &mut [u32], mask: &[u8], pmc: u32) {
    let n = dst.len().min(mask.len());
    let (dst16, dst_rem16) = dst[..n].as_chunks_mut::<16>();
    let (mask16, mask_rem16) = mask[..n].as_chunks::<16>();

    if !dst16.is_empty() {
        let mask_rb = _mm512_set1_epi32(0x00ff_00ff);
        let c256 = _mm512_set1_epi16(256);
        let c1 = _mm512_set1_epi16(1);
        let pmc_rb = _mm512_set1_epi32((pmc & 0x00ff_00ff) as i32);
        let pmc_ga = _mm512_set1_epi32(((pmc >> 8) & 0x00ff_00ff) as i32);
        for (dc, mc) in dst16.iter_mut().zip(mask16.iter()) {
            let aa32 = _mm512_setr_epi32(
                mc[0] as i32, mc[1] as i32, mc[2] as i32, mc[3] as i32,
                mc[4] as i32, mc[5] as i32, mc[6] as i32, mc[7] as i32,
                mc[8] as i32, mc[9] as i32, mc[10] as i32, mc[11] as i32,
                mc[12] as i32, mc[13] as i32, mc[14] as i32, mc[15] as i32,
            );
            let aa_x2 = _mm512_or_si512(aa32, _mm512_slli_epi32::<16>(aa32));
            let aa1_x2 = _mm512_add_epi16(aa_x2, c1);
            let scale_x2 = _mm512_sub_epi16(c256, aa_x2);

            let left = _mm512_or_si512(
                _mm512_srli_epi16::<8>(_mm512_mullo_epi16(pmc_rb, aa1_x2)),
                _mm512_andnot_si512(mask_rb, _mm512_mullo_epi16(pmc_ga, aa1_x2)),
            );
            let d = load_u32x16(dc);
            let right = _mm512_or_si512(
                _mm512_srli_epi16::<8>(_mm512_mullo_epi16(
                    _mm512_and_si512(mask_rb, d),
                    scale_x2,
                )),
                _mm512_andnot_si512(
                    mask_rb,
                    _mm512_mullo_epi16(_mm512_srli_epi16::<8>(d), scale_x2),
                ),
            );
            store_u32x16(_mm512_add_epi32(left, right), dc);
        }
    }

    if !dst_rem16.is_empty() {
        blit_mask_d32_a8_row_opaque_avx2(dst_rem16, mask_rem16, pmc);
    }
}

/// Safe AVX-512F+BW+VL `blit_mask_d32_a8_row_general` (16-wide ZMM + AVX2/SSE2/scalar tail).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
pub fn blit_mask_d32_a8_row_general_avx512(dst: &mut [u32], mask: &[u8], pmc: u32) {
    let n = dst.len().min(mask.len());
    let (dst16, dst_rem16) = dst[..n].as_chunks_mut::<16>();
    let (mask16, mask_rem16) = mask[..n].as_chunks::<16>();

    if !dst16.is_empty() {
        let mask_rb = _mm512_set1_epi32(0x00ff_00ff);
        let c256 = _mm512_set1_epi16(256);
        let c1 = _mm512_set1_epi16(1);
        let pmc_rb = _mm512_set1_epi32((pmc & 0x00ff_00ff) as i32);
        let pmc_ga = _mm512_set1_epi32(((pmc >> 8) & 0x00ff_00ff) as i32);
        for (dc, mc) in dst16.iter_mut().zip(mask16.iter()) {
            let aa32 = _mm512_setr_epi32(
                mc[0] as i32, mc[1] as i32, mc[2] as i32, mc[3] as i32,
                mc[4] as i32, mc[5] as i32, mc[6] as i32, mc[7] as i32,
                mc[8] as i32, mc[9] as i32, mc[10] as i32, mc[11] as i32,
                mc[12] as i32, mc[13] as i32, mc[14] as i32, mc[15] as i32,
            );
            let aa_x2 = _mm512_or_si512(aa32, _mm512_slli_epi32::<16>(aa32));
            let aa1_x2 = _mm512_add_epi16(aa_x2, c1);

            let left = _mm512_or_si512(
                _mm512_srli_epi16::<8>(_mm512_mullo_epi16(pmc_rb, aa1_x2)),
                _mm512_andnot_si512(mask_rb, _mm512_mullo_epi16(pmc_ga, aa1_x2)),
            );
            let left_a = _mm512_srli_epi32::<24>(left);
            let left_a_x2 = _mm512_or_si512(left_a, _mm512_slli_epi32::<16>(left_a));
            let scale_x2 = _mm512_sub_epi16(c256, left_a_x2);

            let d = load_u32x16(dc);
            let right = _mm512_or_si512(
                _mm512_srli_epi16::<8>(_mm512_mullo_epi16(
                    _mm512_and_si512(mask_rb, d),
                    scale_x2,
                )),
                _mm512_andnot_si512(
                    mask_rb,
                    _mm512_mullo_epi16(_mm512_srli_epi16::<8>(d), scale_x2),
                ),
            );
            store_u32x16(_mm512_add_epi32(left, right), dc);
        }
    }

    if !dst_rem16.is_empty() {
        blit_mask_d32_a8_row_general_avx2(dst_rem16, mask_rem16, pmc);
    }
}

/// Safe AArch64 NEON `blit_mask_d32_a8_row_black` (4-wide NEON + scalar tail).
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
pub fn blit_mask_d32_a8_row_black_neon(dst: &mut [u32], mask: &[u8]) {
    use core::arch::aarch64::{
        vaddq_u32, vandq_u32, vbicq_u32, vdupq_n_u16, vdupq_n_u32, vmulq_u16, vorrq_u32,
        vreinterpretq_u16_u32, vreinterpretq_u32_u16, vsetq_lane_u32, vshlq_n_u32, vshrq_n_u16,
        vsubq_u16,
    };
    let n = dst.len().min(mask.len());
    let (dst4, dst_rem4) = dst[..n].as_chunks_mut::<4>();
    let (mask4, mask_rem4) = mask[..n].as_chunks::<4>();

    if !dst4.is_empty() {
        let mask_rb = vdupq_n_u32(0x00ff_00ff);
        let c256 = vdupq_n_u16(256);
        for (dc, mc) in dst4.iter_mut().zip(mask4.iter()) {
            let aa32 = vdupq_n_u32(mc[0] as u32);
            let aa32 = vsetq_lane_u32::<1>(mc[1] as u32, aa32);
            let aa32 = vsetq_lane_u32::<2>(mc[2] as u32, aa32);
            let aa32 = vsetq_lane_u32::<3>(mc[3] as u32, aa32);
            let aa_x2 = vreinterpretq_u16_u32(vorrq_u32(aa32, vshlq_n_u32::<16>(aa32)));
            let scale_x2 = vsubq_u16(c256, aa_x2);
            let d = load_u32x4_neon(dc);
            let rb = vreinterpretq_u32_u16(vshrq_n_u16::<8>(vmulq_u16(
                vreinterpretq_u16_u32(vandq_u32(mask_rb, d)),
                scale_x2,
            )));
            let ga = vbicq_u32(
                vreinterpretq_u32_u16(vmulq_u16(
                    vshrq_n_u16::<8>(vreinterpretq_u16_u32(d)),
                    scale_x2,
                )),
                mask_rb,
            );
            let res = vaddq_u32(vshlq_n_u32::<24>(aa32), vorrq_u32(rb, ga));
            store_u32x4_neon(res, dc);
        }
    }

    if !dst_rem4.is_empty() {
        blit_mask_d32_a8_row_black(dst_rem4, mask_rem4);
    }
}

/// Safe AArch64 NEON `blit_mask_d32_a8_row_opaque` (4-wide NEON + scalar tail).
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
pub fn blit_mask_d32_a8_row_opaque_neon(dst: &mut [u32], mask: &[u8], pmc: u32) {
    use core::arch::aarch64::{
        vaddq_u16, vaddq_u32, vandq_u32, vbicq_u32, vdupq_n_u16, vdupq_n_u32, vmulq_u16,
        vorrq_u32, vreinterpretq_u16_u32, vreinterpretq_u32_u16, vsetq_lane_u32, vshlq_n_u32,
        vshrq_n_u16, vsubq_u16,
    };
    let n = dst.len().min(mask.len());
    let (dst4, dst_rem4) = dst[..n].as_chunks_mut::<4>();
    let (mask4, mask_rem4) = mask[..n].as_chunks::<4>();

    if !dst4.is_empty() {
        let mask_rb = vdupq_n_u32(0x00ff_00ff);
        let c256 = vdupq_n_u16(256);
        let c1 = vdupq_n_u16(1);
        let pmc_rb = vreinterpretq_u16_u32(vdupq_n_u32(pmc & 0x00ff_00ff));
        let pmc_ga = vreinterpretq_u16_u32(vdupq_n_u32((pmc >> 8) & 0x00ff_00ff));
        for (dc, mc) in dst4.iter_mut().zip(mask4.iter()) {
            let aa32 = vdupq_n_u32(mc[0] as u32);
            let aa32 = vsetq_lane_u32::<1>(mc[1] as u32, aa32);
            let aa32 = vsetq_lane_u32::<2>(mc[2] as u32, aa32);
            let aa32 = vsetq_lane_u32::<3>(mc[3] as u32, aa32);
            let aa_x2 = vreinterpretq_u16_u32(vorrq_u32(aa32, vshlq_n_u32::<16>(aa32)));
            let aa1_x2 = vaddq_u16(aa_x2, c1);
            let scale_x2 = vsubq_u16(c256, aa_x2);

            let left = vorrq_u32(
                vreinterpretq_u32_u16(vshrq_n_u16::<8>(vmulq_u16(pmc_rb, aa1_x2))),
                vbicq_u32(vreinterpretq_u32_u16(vmulq_u16(pmc_ga, aa1_x2)), mask_rb),
            );
            let d = load_u32x4_neon(dc);
            let right = vorrq_u32(
                vreinterpretq_u32_u16(vshrq_n_u16::<8>(vmulq_u16(
                    vreinterpretq_u16_u32(vandq_u32(mask_rb, d)),
                    scale_x2,
                ))),
                vbicq_u32(
                    vreinterpretq_u32_u16(vmulq_u16(
                        vshrq_n_u16::<8>(vreinterpretq_u16_u32(d)),
                        scale_x2,
                    )),
                    mask_rb,
                ),
            );
            store_u32x4_neon(vaddq_u32(left, right), dc);
        }
    }

    if !dst_rem4.is_empty() {
        blit_mask_d32_a8_row_opaque(dst_rem4, mask_rem4, pmc);
    }
}

/// Safe AArch64 NEON `blit_mask_d32_a8_row_general` (4-wide NEON + scalar tail).
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
pub fn blit_mask_d32_a8_row_general_neon(dst: &mut [u32], mask: &[u8], pmc: u32) {
    use core::arch::aarch64::{
        vaddq_u16, vaddq_u32, vandq_u32, vbicq_u32, vdupq_n_u16, vdupq_n_u32, vmulq_u16,
        vorrq_u32, vreinterpretq_u16_u32, vreinterpretq_u32_u16, vsetq_lane_u32, vshlq_n_u32,
        vshrq_n_u16, vshrq_n_u32, vsubq_u16,
    };
    let n = dst.len().min(mask.len());
    let (dst4, dst_rem4) = dst[..n].as_chunks_mut::<4>();
    let (mask4, mask_rem4) = mask[..n].as_chunks::<4>();

    if !dst4.is_empty() {
        let mask_rb = vdupq_n_u32(0x00ff_00ff);
        let c256 = vdupq_n_u16(256);
        let c1 = vdupq_n_u16(1);
        let pmc_rb = vreinterpretq_u16_u32(vdupq_n_u32(pmc & 0x00ff_00ff));
        let pmc_ga = vreinterpretq_u16_u32(vdupq_n_u32((pmc >> 8) & 0x00ff_00ff));
        for (dc, mc) in dst4.iter_mut().zip(mask4.iter()) {
            let aa32 = vdupq_n_u32(mc[0] as u32);
            let aa32 = vsetq_lane_u32::<1>(mc[1] as u32, aa32);
            let aa32 = vsetq_lane_u32::<2>(mc[2] as u32, aa32);
            let aa32 = vsetq_lane_u32::<3>(mc[3] as u32, aa32);
            let aa_x2 = vreinterpretq_u16_u32(vorrq_u32(aa32, vshlq_n_u32::<16>(aa32)));
            let aa1_x2 = vaddq_u16(aa_x2, c1);

            let left = vorrq_u32(
                vreinterpretq_u32_u16(vshrq_n_u16::<8>(vmulq_u16(pmc_rb, aa1_x2))),
                vbicq_u32(vreinterpretq_u32_u16(vmulq_u16(pmc_ga, aa1_x2)), mask_rb),
            );
            let left_a = vshrq_n_u32::<24>(left);
            let left_a_x2 = vreinterpretq_u16_u32(vorrq_u32(left_a, vshlq_n_u32::<16>(left_a)));
            let scale_x2 = vsubq_u16(c256, left_a_x2);

            let d = load_u32x4_neon(dc);
            let right = vorrq_u32(
                vreinterpretq_u32_u16(vshrq_n_u16::<8>(vmulq_u16(
                    vreinterpretq_u16_u32(vandq_u32(mask_rb, d)),
                    scale_x2,
                ))),
                vbicq_u32(
                    vreinterpretq_u32_u16(vmulq_u16(
                        vshrq_n_u16::<8>(vreinterpretq_u16_u32(d)),
                        scale_x2,
                    )),
                    mask_rb,
                ),
            );
            store_u32x4_neon(vaddq_u32(left, right), dc);
        }
    }

    if !dst_rem4.is_empty() {
        blit_mask_d32_a8_row_general(dst_rem4, mask_rem4, pmc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blit_row::color32;

    #[test]
    fn blit_mask_matches_anti_h_for_black_opaque_and_translucent() {
        // Mirrors Skia's CoreBlittersTest: blitAntiH and blitMask must be bit-identical
        // for all 256 mask alpha values across black, opaque, and translucent colors.
        let bg_colors = [
            0xFFFF_FFFFu32,
            0xFF00_0000,
            0xFF88_8888,
            0xFFFF_0000,
            0xFF00_FF00,
            0xFF00_00FF,
            0xFF3F_557F,
        ];
        let paint_colors = [
            0xFF00_0000u32,
            0xFFFF_FFFF,
            0xFFFF_0000,
            0xFF3F_557F,
            0x00FF_0000,
            0x0A3F_557F,
            0x64FF_8040,
            0xC83F_557F,
            0xF512_3456,
        ];

        for is_bgra in [true, false] {
            for &bg_color in &bg_colors {
                let bg_pm = premultiply_color(bg_color, is_bgra);
                for &paint_color in &paint_colors {
                    let pmc = premultiply_color(paint_color, is_bgra);
                    let src_a = color_get_a(paint_color);
                    let mode = blit_mask_mode(paint_color, is_bgra);

                    for aa in 0u8..=255 {
                        let mut dst_mask = [bg_pm; 19];
                        let mask = [aa; 19];
                        blit_mask_d32_a8_row(&mut dst_mask, &mask, mode);

                        let mut dst_anti = [bg_pm; 19];
                        if paint_color == COLOR_BLACK {
                            if aa == 255 {
                                dst_anti.fill(0xFF00_0000);
                            } else if aa > 0 {
                                let src = (aa as u32) << 24;
                                let dst_scale = 256 - aa as u32;
                                for d in &mut dst_anti {
                                    *d = src + alpha_mul_q(*d, dst_scale);
                                }
                            }
                        } else if src_a == 0xFF {
                            if aa == 255 {
                                dst_anti.fill(pmc);
                            } else if aa > 0 {
                                let sc = alpha_mul_q(pmc, aa as u32 + 1);
                                color32(&mut dst_anti, sc);
                            }
                        } else if src_a > 0 && aa > 0 {
                            let sc = alpha_mul_q(pmc, aa as u32 + 1);
                            color32(&mut dst_anti, sc);
                        }

                        assert_eq!(
                            dst_mask, dst_anti,
                            "mismatch is_bgra={is_bgra} bg={bg_color:#010x} paint={paint_color:#010x} aa={aa}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn approx_scale_exact_at_endpoints() {
        for x in 0u8..=255 {
            assert_eq!(approx_scale_u8(x, 0), 0);
            assert_eq!(approx_scale_u8(x, 255), x);
            assert_eq!(approx_scale_u8(0, x), 0);
            assert_eq!(approx_scale_u8(255, x), x);
        }
    }
}
