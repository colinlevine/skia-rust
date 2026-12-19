//! Safe AVX2 (+ F16C) SIMD kernels for `SkMipmapHQDownSampler` (`hq_downsample_level`).
//!
//! 100% `#![forbid(unsafe_code)]`, using value-only `core::arch::x86_64` intrinsics inside
//! `#[target_feature(enable = "avx2")]` (and `"avx2,f16c"`) functions.
//! Every kernel is 100% bit-exact with the scalar implementation in `crate::mipmap`.

use core::arch::x86_64::*;

use crate::mipmap::DownsampleKernel;

// ============================================================================
// Safe AVX2 load/store primitives (compile to single vmovdqu on x86_64)
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn load_m256i(b: &[u8; 32]) -> __m256i {
    let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    let q2 = i64::from_ne_bytes([b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23]]);
    let q3 = i64::from_ne_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]);
    _mm256_setr_epi64x(q0, q1, q2, q3)
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_m256i(v: __m256i, out: &mut [u8; 32]) {
    let lo = _mm256_castsi256_si128(v);
    let hi = _mm256_extracti128_si256::<1>(v);
    let b0 = _mm_extract_epi64::<0>(lo).to_ne_bytes();
    let b1 = _mm_extract_epi64::<1>(lo).to_ne_bytes();
    let b2 = _mm_extract_epi64::<0>(hi).to_ne_bytes();
    let b3 = _mm_extract_epi64::<1>(hi).to_ne_bytes();
    *out = [
        b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7],
        b1[0], b1[1], b1[2], b1[3], b1[4], b1[5], b1[6], b1[7],
        b2[0], b2[1], b2[2], b2[3], b2[4], b2[5], b2[6], b2[7],
        b3[0], b3[1], b3[2], b3[3], b3[4], b3[5], b3[6], b3[7],
    ];
}

#[inline]
#[target_feature(enable = "avx2")]
fn load_m128i(b: &[u8; 16]) -> __m128i {
    let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    _mm_set_epi64x(q1, q0)
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_m128i(v: __m128i, out: &mut [u8; 16]) {
    let b0 = _mm_extract_epi64::<0>(v).to_ne_bytes();
    let b1 = _mm_extract_epi64::<1>(v).to_ne_bytes();
    *out = [
        b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7],
        b1[0], b1[1], b1[2], b1[3], b1[4], b1[5], b1[6], b1[7],
    ];
}

#[inline(always)]
fn lo32(c: &[u8; 64]) -> &[u8; 32] {
    let (halves, _) = c.as_chunks::<32>();
    &halves[0]
}

#[inline(always)]
fn hi32(c: &[u8; 64]) -> &[u8; 32] {
    let (halves, _) = c.as_chunks::<32>();
    &halves[1]
}

#[inline(always)]
fn lo16(c: &[u8; 32]) -> &[u8; 16] {
    let (halves, _) = c.as_chunks::<16>();
    &halves[0]
}

#[inline(always)]
fn hi16(c: &[u8; 32]) -> &[u8; 16] {
    let (halves, _) = c.as_chunks::<16>();
    &halves[1]
}

#[inline(always)]
fn first_chunk<const N: usize>(s: &[u8]) -> &[u8; N] {
    let (chunks, _) = s.as_chunks::<N>();
    &chunks[0]
}

#[inline(always)]
fn first_chunk_mut<const N: usize>(s: &mut [u8]) -> &mut [u8; N] {
    let (chunks, _) = s.as_chunks_mut::<N>();
    &mut chunks[0]
}

#[inline]
#[target_feature(enable = "avx2")]
fn pack_u16_to_u8_32(lo: __m256i, hi: __m256i) -> __m256i {
    _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packus_epi16(lo, hi))
}

#[inline]
#[target_feature(enable = "avx2")]
fn pack_u16_to_u8_16(v: __m256i) -> __m128i {
    let p = _mm256_packus_epi16(v, v);
    let lo = _mm256_castsi256_si128(p);
    let hi = _mm256_extracti128_si256::<1>(p);
    _mm_unpacklo_epi64(lo, hi)
}

#[inline]
#[target_feature(enable = "avx2")]
fn pack_u32_to_u16_16(lo: __m256i, hi: __m256i) -> __m256i {
    _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packus_epi32(lo, hi))
}

#[inline]
#[target_feature(enable = "avx2")]
fn pack_u32_to_u16_8(v: __m256i) -> __m128i {
    let p = _mm256_packus_epi32(v, v);
    let lo = _mm256_castsi256_si128(p);
    let hi = _mm256_extracti128_si256::<1>(p);
    _mm_unpacklo_epi64(lo, hi)
}

#[inline]
#[target_feature(enable = "avx2")]
fn add_121_epi16(a: __m256i, b: __m256i, c: __m256i) -> __m256i {
    _mm256_add_epi16(_mm256_add_epi16(a, c), _mm256_slli_epi16::<1>(b))
}

#[inline]
#[target_feature(enable = "avx2")]
fn add_121_epi32(a: __m256i, b: __m256i, c: __m256i) -> __m256i {
    _mm256_add_epi32(_mm256_add_epi32(a, c), _mm256_slli_epi32::<1>(b))
}

#[inline]
#[target_feature(enable = "avx2")]
fn add_121_epi64(a: __m256i, b: __m256i, c: __m256i) -> __m256i {
    _mm256_add_epi64(_mm256_add_epi64(_mm256_add_epi64(a, b), b), c)
}

// ============================================================================
// Filter8888 (Rgba8888, Bgra8888, Rgb888x, Bgr888x) — 8 output px/iter
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn shuf_pair_8888() -> __m256i {
    _mm256_setr_epi8(
        0, 4, 1, 5, 2, 6, 3, 7, 8, 12, 9, 13, 10, 14, 11, 15,
        0, 4, 1, 5, 2, 6, 3, 7, 8, 12, 9, 13, 10, 14, 11, 15,
    )
}

#[inline]
#[target_feature(enable = "avx2")]
fn shuf_odd_u16_8888() -> __m256i {
    _mm256_setr_epi8(
        4, -1, 5, -1, 6, -1, 7, -1, 12, -1, 13, -1, 14, -1, 15, -1,
        4, -1, 5, -1, 6, -1, 7, -1, 12, -1, 13, -1, 14, -1, 15, -1,
    )
}

#[inline]
#[target_feature(enable = "avx2")]
fn hpair_8888(v: __m256i, shuf: __m256i, ones: __m256i) -> __m256i {
    _mm256_maddubs_epi16(_mm256_shuffle_epi8(v, shuf), ones)
}

#[inline]
#[target_feature(enable = "avx2")]
fn h121_8888(v0: __m256i, v1: __m256i, shuf_p: __m256i, w12: __m256i, shuf_o: __m256i) -> __m256i {
    let lm = _mm256_maddubs_epi16(_mm256_shuffle_epi8(v0, shuf_p), w12);
    let rt = _mm256_shuffle_epi8(v1, shuf_o);
    _mm256_add_epi16(lm, rt)
}

#[inline]
fn scalar_8888_tail_2x1(p0: &[u8], dst: &mut [u8], start: usize, dst_w: usize) {
    for i in start..dst_w {
        let s = i * 8;
        let d = i * 4;
        for c in 0..4 {
            dst[d + c] = ((p0[s + c] as u16 + p0[s + 4 + c] as u16) >> 1) as u8;
        }
    }
}

#[inline]
fn scalar_8888_tail_2x2(p0: &[u8], p1: &[u8], dst: &mut [u8], start: usize, dst_w: usize) {
    for i in start..dst_w {
        let s = i * 8;
        let d = i * 4;
        for c in 0..4 {
            let sum = p0[s + c] as u16
                + p1[s + c] as u16
                + p0[s + 4 + c] as u16
                + p1[s + 4 + c] as u16;
            dst[d + c] = (sum >> 2) as u8;
        }
    }
}

#[inline]
fn scalar_8888_tail_2x3(
    p0: &[u8],
    p1: &[u8],
    p2: &[u8],
    dst: &mut [u8],
    start: usize,
    dst_w: usize,
) {
    for i in start..dst_w {
        let s = i * 8;
        let d = i * 4;
        for c in 0..4 {
            let left = p0[s + c] as u16 + 2 * p1[s + c] as u16 + p2[s + c] as u16;
            let right = p0[s + 4 + c] as u16 + 2 * p1[s + 4 + c] as u16 + p2[s + 4 + c] as u16;
            dst[d + c] = ((left + right) >> 3) as u8;
        }
    }
}

#[inline]
fn scalar_8888_tail_3x1(p0: &[u8], dst: &mut [u8], start: usize, dst_w: usize) {
    for i in start..dst_w {
        let s = i * 8;
        let d = i * 4;
        for c in 0..4 {
            let sum = p0[s + c] as u16 + 2 * p0[s + 4 + c] as u16 + p0[s + 8 + c] as u16;
            dst[d + c] = (sum >> 2) as u8;
        }
    }
}

#[inline]
fn scalar_8888_tail_3x2(p0: &[u8], p1: &[u8], dst: &mut [u8], start: usize, dst_w: usize) {
    for i in start..dst_w {
        let s = i * 8;
        let d = i * 4;
        for c in 0..4 {
            let a = p0[s + c] as u16 + p1[s + c] as u16;
            let b = 2 * (p0[s + 4 + c] as u16 + p1[s + 4 + c] as u16);
            let r = p0[s + 8 + c] as u16 + p1[s + 8 + c] as u16;
            dst[d + c] = ((a + b + r) >> 3) as u8;
        }
    }
}

#[inline]
fn scalar_8888_tail_3x3(
    p0: &[u8],
    p1: &[u8],
    p2: &[u8],
    dst: &mut [u8],
    start: usize,
    dst_w: usize,
) {
    for i in start..dst_w {
        let s = i * 8;
        let d = i * 4;
        for c in 0..4 {
            let a = p0[s + c] as u16 + 2 * p1[s + c] as u16 + p2[s + c] as u16;
            let b = (p0[s + 4 + c] as u16 + 2 * p1[s + 4 + c] as u16 + p2[s + 4 + c] as u16) << 1;
            let r = p0[s + 8 + c] as u16 + 2 * p1[s + 8 + c] as u16 + p2[s + 8 + c] as u16;
            dst[d + c] = ((a + b + r) >> 4) as u8;
        }
    }
}

#[target_feature(enable = "avx2")]
pub(crate) fn downsample_8888_avx2(
    kernel: DownsampleKernel,
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    dst_rb: usize,
) {
    let shuf_p = shuf_pair_8888();
    let ones = _mm256_set1_epi8(1);
    let w12 = _mm256_set1_epi16(0x0201);
    let shuf_o = shuf_odd_u16_8888();
    let n8 = dst_w / 8;
    let has4 = (dst_w & 4) != 0;
    let tail_start = n8 * 8 + if has4 { 4 } else { 0 };
    let vec8_dst_bytes = n8 * 32;
    let vec8_src_bytes = n8 * 64;

    match kernel {
        DownsampleKernel::K2x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec8_dst_bytes].as_chunks_mut::<32>().0[..n8];
                let s0_chunks = &p0[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                for k in 0..n8 {
                    let c0 = &s0_chunks[k];
                    let s0 = _mm256_srli_epi16::<1>(hpair_8888(load_m256i(lo32(c0)), shuf_p, ones));
                    let s1 = _mm256_srli_epi16::<1>(hpair_8888(load_m256i(hi32(c0)), shuf_p, ones));
                    store_m256i(pack_u16_to_u8_32(s0, s1), &mut d_chunks[k]);
                }
                if has4 {
                    let s0 = _mm256_srli_epi16::<1>(hpair_8888(
                        load_m256i(first_chunk::<32>(&p0[vec8_src_bytes..])),
                        shuf_p,
                        ones,
                    ));
                    store_m128i(pack_u16_to_u8_16(s0), first_chunk_mut::<16>(&mut dst_row[vec8_dst_bytes..]));
                }
                scalar_8888_tail_2x1(p0, dst_row, tail_start, dst_w);
            }
        }
        DownsampleKernel::K2x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec8_dst_bytes].as_chunks_mut::<32>().0[..n8];
                let s0_chunks = &p0[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s1_chunks = &p1[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                for k in 0..n8 {
                    let c0 = &s0_chunks[k];
                    let c1 = &s1_chunks[k];
                    let lo = _mm256_srli_epi16::<2>(_mm256_add_epi16(
                        hpair_8888(load_m256i(lo32(c0)), shuf_p, ones),
                        hpair_8888(load_m256i(lo32(c1)), shuf_p, ones),
                    ));
                    let hi = _mm256_srli_epi16::<2>(_mm256_add_epi16(
                        hpair_8888(load_m256i(hi32(c0)), shuf_p, ones),
                        hpair_8888(load_m256i(hi32(c1)), shuf_p, ones),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has4 {
                    let s = _mm256_srli_epi16::<2>(_mm256_add_epi16(
                        hpair_8888(load_m256i(first_chunk::<32>(&p0[vec8_src_bytes..])), shuf_p, ones),
                        hpair_8888(load_m256i(first_chunk::<32>(&p1[vec8_src_bytes..])), shuf_p, ones),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec8_dst_bytes..]));
                }
                scalar_8888_tail_2x2(p0, p1, dst_row, tail_start, dst_w);
            }
        }
        DownsampleKernel::K2x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec8_dst_bytes].as_chunks_mut::<32>().0[..n8];
                let s0_chunks = &p0[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s1_chunks = &p1[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s2_chunks = &p2[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                for k in 0..n8 {
                    let c0 = &s0_chunks[k];
                    let c1 = &s1_chunks[k];
                    let c2 = &s2_chunks[k];
                    let lo = _mm256_srli_epi16::<3>(add_121_epi16(
                        hpair_8888(load_m256i(lo32(c0)), shuf_p, ones),
                        hpair_8888(load_m256i(lo32(c1)), shuf_p, ones),
                        hpair_8888(load_m256i(lo32(c2)), shuf_p, ones),
                    ));
                    let hi = _mm256_srli_epi16::<3>(add_121_epi16(
                        hpair_8888(load_m256i(hi32(c0)), shuf_p, ones),
                        hpair_8888(load_m256i(hi32(c1)), shuf_p, ones),
                        hpair_8888(load_m256i(hi32(c2)), shuf_p, ones),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has4 {
                    let s = _mm256_srli_epi16::<3>(add_121_epi16(
                        hpair_8888(load_m256i(first_chunk::<32>(&p0[vec8_src_bytes..])), shuf_p, ones),
                        hpair_8888(load_m256i(first_chunk::<32>(&p1[vec8_src_bytes..])), shuf_p, ones),
                        hpair_8888(load_m256i(first_chunk::<32>(&p2[vec8_src_bytes..])), shuf_p, ones),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec8_dst_bytes..]));
                }
                scalar_8888_tail_2x3(p0, p1, p2, dst_row, tail_start, dst_w);
            }
        }
        DownsampleKernel::K3x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec8_dst_bytes].as_chunks_mut::<32>().0[..n8];
                let s0a = &p0[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s0b = &p0[4..4 + vec8_src_bytes].as_chunks::<64>().0[..n8];
                for k in 0..n8 {
                    let c0a = &s0a[k];
                    let c0b = &s0b[k];
                    let lo = _mm256_srli_epi16::<2>(h121_8888(
                        load_m256i(lo32(c0a)),
                        load_m256i(lo32(c0b)),
                        shuf_p,
                        w12,
                        shuf_o,
                    ));
                    let hi = _mm256_srli_epi16::<2>(h121_8888(
                        load_m256i(hi32(c0a)),
                        load_m256i(hi32(c0b)),
                        shuf_p,
                        w12,
                        shuf_o,
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has4 {
                    let s = _mm256_srli_epi16::<2>(h121_8888(
                        load_m256i(first_chunk::<32>(&p0[vec8_src_bytes..])),
                        load_m256i(first_chunk::<32>(&p0[vec8_src_bytes + 4..])),
                        shuf_p,
                        w12,
                        shuf_o,
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec8_dst_bytes..]));
                }
                scalar_8888_tail_3x1(p0, dst_row, tail_start, dst_w);
            }
        }
        DownsampleKernel::K3x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec8_dst_bytes].as_chunks_mut::<32>().0[..n8];
                let s0a = &p0[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s0b = &p0[4..4 + vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s1a = &p1[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s1b = &p1[4..4 + vec8_src_bytes].as_chunks::<64>().0[..n8];
                for k in 0..n8 {
                    let (c0a, c0b, c1a, c1b) = (&s0a[k], &s0b[k], &s1a[k], &s1b[k]);
                    let lo = _mm256_srli_epi16::<3>(_mm256_add_epi16(
                        h121_8888(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), shuf_p, w12, shuf_o),
                        h121_8888(load_m256i(lo32(c1a)), load_m256i(lo32(c1b)), shuf_p, w12, shuf_o),
                    ));
                    let hi = _mm256_srli_epi16::<3>(_mm256_add_epi16(
                        h121_8888(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), shuf_p, w12, shuf_o),
                        h121_8888(load_m256i(hi32(c1a)), load_m256i(hi32(c1b)), shuf_p, w12, shuf_o),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has4 {
                    let s = _mm256_srli_epi16::<3>(_mm256_add_epi16(
                        h121_8888(
                            load_m256i(first_chunk::<32>(&p0[vec8_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p0[vec8_src_bytes + 4..])),
                            shuf_p,
                            w12,
                            shuf_o,
                        ),
                        h121_8888(
                            load_m256i(first_chunk::<32>(&p1[vec8_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p1[vec8_src_bytes + 4..])),
                            shuf_p,
                            w12,
                            shuf_o,
                        ),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec8_dst_bytes..]));
                }
                scalar_8888_tail_3x2(p0, p1, dst_row, tail_start, dst_w);
            }
        }
        DownsampleKernel::K3x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec8_dst_bytes].as_chunks_mut::<32>().0[..n8];
                let s0a = &p0[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s0b = &p0[4..4 + vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s1a = &p1[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s1b = &p1[4..4 + vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s2a = &p2[..vec8_src_bytes].as_chunks::<64>().0[..n8];
                let s2b = &p2[4..4 + vec8_src_bytes].as_chunks::<64>().0[..n8];
                for k in 0..n8 {
                    let (c0a, c0b, c1a, c1b, c2a, c2b) =
                        (&s0a[k], &s0b[k], &s1a[k], &s1b[k], &s2a[k], &s2b[k]);
                    let lo = _mm256_srli_epi16::<4>(add_121_epi16(
                        h121_8888(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), shuf_p, w12, shuf_o),
                        h121_8888(load_m256i(lo32(c1a)), load_m256i(lo32(c1b)), shuf_p, w12, shuf_o),
                        h121_8888(load_m256i(lo32(c2a)), load_m256i(lo32(c2b)), shuf_p, w12, shuf_o),
                    ));
                    let hi = _mm256_srli_epi16::<4>(add_121_epi16(
                        h121_8888(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), shuf_p, w12, shuf_o),
                        h121_8888(load_m256i(hi32(c1a)), load_m256i(hi32(c1b)), shuf_p, w12, shuf_o),
                        h121_8888(load_m256i(hi32(c2a)), load_m256i(hi32(c2b)), shuf_p, w12, shuf_o),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has4 {
                    let s = _mm256_srli_epi16::<4>(add_121_epi16(
                        h121_8888(
                            load_m256i(first_chunk::<32>(&p0[vec8_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p0[vec8_src_bytes + 4..])),
                            shuf_p,
                            w12,
                            shuf_o,
                        ),
                        h121_8888(
                            load_m256i(first_chunk::<32>(&p1[vec8_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p1[vec8_src_bytes + 4..])),
                            shuf_p,
                            w12,
                            shuf_o,
                        ),
                        h121_8888(
                            load_m256i(first_chunk::<32>(&p2[vec8_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p2[vec8_src_bytes + 4..])),
                            shuf_p,
                            w12,
                            shuf_o,
                        ),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec8_dst_bytes..]));
                }
                scalar_8888_tail_3x3(p0, p1, p2, dst_row, tail_start, dst_w);
            }
        }
        DownsampleKernel::K1x2 | DownsampleKernel::K1x3 => unreachable!(),
    }
}

// ============================================================================
// Filter8 (Alpha8, Gray8, R8Unorm) — 32 output px/iter
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn h121_8(v0: __m256i, v1: __m256i, w12: __m256i) -> __m256i {
    _mm256_add_epi16(_mm256_maddubs_epi16(v0, w12), _mm256_srli_epi16::<8>(v1))
}

#[target_feature(enable = "avx2")]
pub(crate) fn downsample_8_avx2(
    kernel: DownsampleKernel,
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    dst_rb: usize,
) {
    let ones = _mm256_set1_epi8(1);
    let w12 = _mm256_set1_epi16(0x0201);
    let n32 = dst_w / 32;
    let has16 = (dst_w & 16) != 0;
    let tail_start = n32 * 32 + if has16 { 16 } else { 0 };
    let vec_dst_bytes = n32 * 32;
    let vec_src_bytes = n32 * 64;

    match kernel {
        DownsampleKernel::K2x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n32];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n32];
                for k in 0..n32 {
                    let c0 = &s0_chunks[k];
                    let lo = _mm256_srli_epi16::<1>(_mm256_maddubs_epi16(load_m256i(lo32(c0)), ones));
                    let hi = _mm256_srli_epi16::<1>(_mm256_maddubs_epi16(load_m256i(hi32(c0)), ones));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has16 {
                    let s = _mm256_srli_epi16::<1>(_mm256_maddubs_epi16(
                        load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                        ones,
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    dst_row[i] = ((p0[i * 2] as u16 + p0[i * 2 + 1] as u16) >> 1) as u8;
                }
            }
        }
        DownsampleKernel::K2x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n32];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<64>().0[..n32];
                for k in 0..n32 {
                    let (c0, c1) = (&s0_chunks[k], &s1_chunks[k]);
                    let lo = _mm256_srli_epi16::<2>(_mm256_add_epi16(
                        _mm256_maddubs_epi16(load_m256i(lo32(c0)), ones),
                        _mm256_maddubs_epi16(load_m256i(lo32(c1)), ones),
                    ));
                    let hi = _mm256_srli_epi16::<2>(_mm256_add_epi16(
                        _mm256_maddubs_epi16(load_m256i(hi32(c0)), ones),
                        _mm256_maddubs_epi16(load_m256i(hi32(c1)), ones),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has16 {
                    let s = _mm256_srli_epi16::<2>(_mm256_add_epi16(
                        _mm256_maddubs_epi16(load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])), ones),
                        _mm256_maddubs_epi16(load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])), ones),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    dst_row[i] = ((p0[s] as u16
                        + p1[s] as u16
                        + p0[s + 1] as u16
                        + p1[s + 1] as u16)
                        >> 2) as u8;
                }
            }
        }
        DownsampleKernel::K2x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n32];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s2_chunks = &p2[..vec_src_bytes].as_chunks::<64>().0[..n32];
                for k in 0..n32 {
                    let (c0, c1, c2) = (&s0_chunks[k], &s1_chunks[k], &s2_chunks[k]);
                    let lo = _mm256_srli_epi16::<3>(add_121_epi16(
                        _mm256_maddubs_epi16(load_m256i(lo32(c0)), ones),
                        _mm256_maddubs_epi16(load_m256i(lo32(c1)), ones),
                        _mm256_maddubs_epi16(load_m256i(lo32(c2)), ones),
                    ));
                    let hi = _mm256_srli_epi16::<3>(add_121_epi16(
                        _mm256_maddubs_epi16(load_m256i(hi32(c0)), ones),
                        _mm256_maddubs_epi16(load_m256i(hi32(c1)), ones),
                        _mm256_maddubs_epi16(load_m256i(hi32(c2)), ones),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has16 {
                    let s = _mm256_srli_epi16::<3>(add_121_epi16(
                        _mm256_maddubs_epi16(load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])), ones),
                        _mm256_maddubs_epi16(load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])), ones),
                        _mm256_maddubs_epi16(load_m256i(first_chunk::<32>(&p2[vec_src_bytes..])), ones),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let l = p0[s] as u16 + 2 * p1[s] as u16 + p2[s] as u16;
                    let r = p0[s + 1] as u16 + 2 * p1[s + 1] as u16 + p2[s + 1] as u16;
                    dst_row[i] = ((l + r) >> 3) as u8;
                }
            }
        }
        DownsampleKernel::K3x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n32];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s0b = &p0[1..1 + vec_src_bytes].as_chunks::<64>().0[..n32];
                for k in 0..n32 {
                    let (c0a, c0b) = (&s0a[k], &s0b[k]);
                    let lo = _mm256_srli_epi16::<2>(h121_8(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), w12));
                    let hi = _mm256_srli_epi16::<2>(h121_8(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), w12));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has16 {
                    let s = _mm256_srli_epi16::<2>(h121_8(
                        load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                        load_m256i(first_chunk::<32>(&p0[vec_src_bytes + 1..])),
                        w12,
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    dst_row[i] =
                        ((p0[s] as u16 + 2 * p0[s + 1] as u16 + p0[s + 2] as u16) >> 2) as u8;
                }
            }
        }
        DownsampleKernel::K3x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n32];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s0b = &p0[1..1 + vec_src_bytes].as_chunks::<64>().0[..n32];
                let s1a = &p1[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s1b = &p1[1..1 + vec_src_bytes].as_chunks::<64>().0[..n32];
                for k in 0..n32 {
                    let (c0a, c0b, c1a, c1b) = (&s0a[k], &s0b[k], &s1a[k], &s1b[k]);
                    let lo = _mm256_srli_epi16::<3>(_mm256_add_epi16(
                        h121_8(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), w12),
                        h121_8(load_m256i(lo32(c1a)), load_m256i(lo32(c1b)), w12),
                    ));
                    let hi = _mm256_srli_epi16::<3>(_mm256_add_epi16(
                        h121_8(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), w12),
                        h121_8(load_m256i(hi32(c1a)), load_m256i(hi32(c1b)), w12),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has16 {
                    let s = _mm256_srli_epi16::<3>(_mm256_add_epi16(
                        h121_8(
                            load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p0[vec_src_bytes + 1..])),
                            w12,
                        ),
                        h121_8(
                            load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p1[vec_src_bytes + 1..])),
                            w12,
                        ),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let a = p0[s] as u16 + p1[s] as u16;
                    let b = 2 * (p0[s + 1] as u16 + p1[s + 1] as u16);
                    let r = p0[s + 2] as u16 + p1[s + 2] as u16;
                    dst_row[i] = ((a + b + r) >> 3) as u8;
                }
            }
        }
        DownsampleKernel::K3x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n32];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s0b = &p0[1..1 + vec_src_bytes].as_chunks::<64>().0[..n32];
                let s1a = &p1[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s1b = &p1[1..1 + vec_src_bytes].as_chunks::<64>().0[..n32];
                let s2a = &p2[..vec_src_bytes].as_chunks::<64>().0[..n32];
                let s2b = &p2[1..1 + vec_src_bytes].as_chunks::<64>().0[..n32];
                for k in 0..n32 {
                    let (c0a, c0b, c1a, c1b, c2a, c2b) =
                        (&s0a[k], &s0b[k], &s1a[k], &s1b[k], &s2a[k], &s2b[k]);
                    let lo = _mm256_srli_epi16::<4>(add_121_epi16(
                        h121_8(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), w12),
                        h121_8(load_m256i(lo32(c1a)), load_m256i(lo32(c1b)), w12),
                        h121_8(load_m256i(lo32(c2a)), load_m256i(lo32(c2b)), w12),
                    ));
                    let hi = _mm256_srli_epi16::<4>(add_121_epi16(
                        h121_8(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), w12),
                        h121_8(load_m256i(hi32(c1a)), load_m256i(hi32(c1b)), w12),
                        h121_8(load_m256i(hi32(c2a)), load_m256i(hi32(c2b)), w12),
                    ));
                    store_m256i(pack_u16_to_u8_32(lo, hi), &mut d_chunks[k]);
                }
                if has16 {
                    let s = _mm256_srli_epi16::<4>(add_121_epi16(
                        h121_8(
                            load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p0[vec_src_bytes + 1..])),
                            w12,
                        ),
                        h121_8(
                            load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p1[vec_src_bytes + 1..])),
                            w12,
                        ),
                        h121_8(
                            load_m256i(first_chunk::<32>(&p2[vec_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p2[vec_src_bytes + 1..])),
                            w12,
                        ),
                    ));
                    store_m128i(pack_u16_to_u8_16(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let a = p0[s] as u16 + 2 * p1[s] as u16 + p2[s] as u16;
                    let b = (p0[s + 1] as u16 + 2 * p1[s + 1] as u16 + p2[s + 1] as u16) << 1;
                    let r = p0[s + 2] as u16 + 2 * p1[s + 2] as u16 + p2[s + 2] as u16;
                    dst_row[i] = ((a + b + r) >> 4) as u8;
                }
            }
        }
        DownsampleKernel::K1x2 | DownsampleKernel::K1x3 => unreachable!(),
    }
}

// ============================================================================
// 2-bpp u32-expanded formats: Filter565, Filter4444, Filter88, Filter16
// ============================================================================

#[derive(Copy, Clone)]
pub(crate) enum Format16 {
    Rgb565,
    Argb4444,
    R8G8,
    U16,
}

#[inline]
#[target_feature(enable = "avx2")]
fn expand_16x8(x: __m256i, fmt: Format16) -> __m256i {
    match fmt {
        Format16::Rgb565 => {
            let g = _mm256_set1_epi32(0x07E0);
            _mm256_or_si256(_mm256_andnot_si256(g, x), _mm256_slli_epi32::<16>(_mm256_and_si256(g, x)))
        }
        Format16::Argb4444 => {
            let m0 = _mm256_set1_epi32(0x0F0F);
            let m1 = _mm256_set1_epi32(0xF0F0);
            _mm256_or_si256(_mm256_and_si256(x, m0), _mm256_slli_epi32::<12>(_mm256_and_si256(x, m1)))
        }
        Format16::R8G8 => {
            let m0 = _mm256_set1_epi32(0x00FF);
            let m1 = _mm256_set1_epi32(0xFF00);
            _mm256_or_si256(_mm256_and_si256(x, m0), _mm256_slli_epi32::<8>(_mm256_and_si256(x, m1)))
        }
        Format16::U16 => x,
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn compact_16x8(x: __m256i, fmt: Format16) -> __m256i {
    match fmt {
        Format16::Rgb565 => {
            let g = _mm256_set1_epi32(0x07E0);
            let rb = _mm256_set1_epi32(0xF81F);
            _mm256_or_si256(
                _mm256_and_si256(x, rb),
                _mm256_and_si256(_mm256_srli_epi32::<16>(x), g),
            )
        }
        Format16::Argb4444 => {
            let m0 = _mm256_set1_epi32(0x0F0F);
            let m1 = _mm256_set1_epi32(0xF0F0);
            _mm256_or_si256(
                _mm256_and_si256(x, m0),
                _mm256_and_si256(_mm256_srli_epi32::<12>(x), m1),
            )
        }
        Format16::R8G8 => {
            let m0 = _mm256_set1_epi32(0x00FF);
            let m1 = _mm256_set1_epi32(0xFF00);
            _mm256_or_si256(
                _mm256_and_si256(x, m0),
                _mm256_and_si256(_mm256_srli_epi32::<8>(x), m1),
            )
        }
        Format16::U16 => _mm256_and_si256(x, _mm256_set1_epi32(0xFFFF)),
    }
}

#[inline]
fn expand_16_scalar(x: u16, fmt: Format16) -> u32 {
    let x = x as u32;
    match fmt {
        Format16::Rgb565 => (x & !0x07E0) | ((x & 0x07E0) << 16),
        Format16::Argb4444 => (x & 0x0F0F) | ((x & 0xF0F0) << 12),
        Format16::R8G8 => (x & 0xFF) | ((x & 0xFF00) << 8),
        Format16::U16 => x,
    }
}

#[inline]
fn compact_16_scalar(x: u32, fmt: Format16) -> u16 {
    match fmt {
        Format16::Rgb565 => (((x & !0x07E0) & 0xFFFF) | ((x >> 16) & 0x07E0)) as u16,
        Format16::Argb4444 => ((x & 0x0F0F) | ((x >> 12) & 0xF0F0)) as u16,
        Format16::R8G8 => ((x & 0xFF) | ((x >> 8) & 0xFF00)) as u16,
        Format16::U16 => x as u16,
    }
}

#[inline]
fn load_u16_exp(row: &[u8], idx: usize, fmt: Format16) -> u32 {
    let o = idx * 2;
    expand_16_scalar(u16::from_ne_bytes([row[o], row[o + 1]]), fmt)
}

#[inline]
fn store_u16_comp(row: &mut [u8], idx: usize, v: u32, fmt: Format16) {
    let o = idx * 2;
    let b = compact_16_scalar(v, fmt).to_ne_bytes();
    row[o] = b[0];
    row[o + 1] = b[1];
}

#[inline]
#[target_feature(enable = "avx2")]
fn hpair_16(v: __m256i, mask_ffff: __m256i, fmt: Format16) -> __m256i {
    let e = expand_16x8(_mm256_and_si256(v, mask_ffff), fmt);
    let o = expand_16x8(_mm256_srli_epi32::<16>(v), fmt);
    _mm256_add_epi32(e, o)
}

#[inline]
#[target_feature(enable = "avx2")]
fn h121_16(v0: __m256i, v1: __m256i, mask_ffff: __m256i, fmt: Format16) -> __m256i {
    let e = expand_16x8(_mm256_and_si256(v0, mask_ffff), fmt);
    let m = expand_16x8(_mm256_srli_epi32::<16>(v0), fmt);
    let r = expand_16x8(_mm256_srli_epi32::<16>(v1), fmt);
    add_121_epi32(e, m, r)
}

#[target_feature(enable = "avx2")]
pub(crate) fn downsample_16bit_avx2(
    fmt: Format16,
    kernel: DownsampleKernel,
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    dst_rb: usize,
) {
    let mask_ffff = _mm256_set1_epi32(0xFFFF);
    let n16 = dst_w / 16;
    let has8 = (dst_w & 8) != 0;
    let tail_start = n16 * 16 + if has8 { 8 } else { 0 };
    let vec_dst_bytes = n16 * 32;
    let vec_src_bytes = n16 * 64;

    match kernel {
        DownsampleKernel::K2x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 2];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n16];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n16];
                for k in 0..n16 {
                    let c0 = &s0_chunks[k];
                    let lo = compact_16x8(_mm256_srli_epi32::<1>(hpair_16(load_m256i(lo32(c0)), mask_ffff, fmt)), fmt);
                    let hi = compact_16x8(_mm256_srli_epi32::<1>(hpair_16(load_m256i(hi32(c0)), mask_ffff, fmt)), fmt);
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has8 {
                    let s = compact_16x8(
                        _mm256_srli_epi32::<1>(hpair_16(
                            load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                            mask_ffff,
                            fmt,
                        )),
                        fmt,
                    );
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let c = load_u16_exp(p0, s, fmt).wrapping_add(load_u16_exp(p0, s + 1, fmt));
                    store_u16_comp(dst_row, i, c >> 1, fmt);
                }
            }
        }
        DownsampleKernel::K2x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 2];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n16];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<64>().0[..n16];
                for k in 0..n16 {
                    let (c0, c1) = (&s0_chunks[k], &s1_chunks[k]);
                    let lo = compact_16x8(
                        _mm256_srli_epi32::<2>(_mm256_add_epi32(
                            hpair_16(load_m256i(lo32(c0)), mask_ffff, fmt),
                            hpair_16(load_m256i(lo32(c1)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    let hi = compact_16x8(
                        _mm256_srli_epi32::<2>(_mm256_add_epi32(
                            hpair_16(load_m256i(hi32(c0)), mask_ffff, fmt),
                            hpair_16(load_m256i(hi32(c1)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has8 {
                    let s = compact_16x8(
                        _mm256_srli_epi32::<2>(_mm256_add_epi32(
                            hpair_16(load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])), mask_ffff, fmt),
                            hpair_16(load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let c = load_u16_exp(p0, s, fmt)
                        .wrapping_add(load_u16_exp(p1, s, fmt))
                        .wrapping_add(load_u16_exp(p0, s + 1, fmt))
                        .wrapping_add(load_u16_exp(p1, s + 1, fmt));
                    store_u16_comp(dst_row, i, c >> 2, fmt);
                }
            }
        }
        DownsampleKernel::K2x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 2];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n16];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s2_chunks = &p2[..vec_src_bytes].as_chunks::<64>().0[..n16];
                for k in 0..n16 {
                    let (c0, c1, c2) = (&s0_chunks[k], &s1_chunks[k], &s2_chunks[k]);
                    let lo = compact_16x8(
                        _mm256_srli_epi32::<3>(add_121_epi32(
                            hpair_16(load_m256i(lo32(c0)), mask_ffff, fmt),
                            hpair_16(load_m256i(lo32(c1)), mask_ffff, fmt),
                            hpair_16(load_m256i(lo32(c2)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    let hi = compact_16x8(
                        _mm256_srli_epi32::<3>(add_121_epi32(
                            hpair_16(load_m256i(hi32(c0)), mask_ffff, fmt),
                            hpair_16(load_m256i(hi32(c1)), mask_ffff, fmt),
                            hpair_16(load_m256i(hi32(c2)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has8 {
                    let s = compact_16x8(
                        _mm256_srli_epi32::<3>(add_121_epi32(
                            hpair_16(load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])), mask_ffff, fmt),
                            hpair_16(load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])), mask_ffff, fmt),
                            hpair_16(load_m256i(first_chunk::<32>(&p2[vec_src_bytes..])), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let l = load_u16_exp(p0, s, fmt)
                        .wrapping_add(load_u16_exp(p1, s, fmt) << 1)
                        .wrapping_add(load_u16_exp(p2, s, fmt));
                    let r = load_u16_exp(p0, s + 1, fmt)
                        .wrapping_add(load_u16_exp(p1, s + 1, fmt) << 1)
                        .wrapping_add(load_u16_exp(p2, s + 1, fmt));
                    store_u16_comp(dst_row, i, l.wrapping_add(r) >> 3, fmt);
                }
            }
        }
        DownsampleKernel::K3x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 2];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n16];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s0b = &p0[2..2 + vec_src_bytes].as_chunks::<64>().0[..n16];
                for k in 0..n16 {
                    let (c0a, c0b) = (&s0a[k], &s0b[k]);
                    let lo = compact_16x8(
                        _mm256_srli_epi32::<2>(h121_16(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), mask_ffff, fmt)),
                        fmt,
                    );
                    let hi = compact_16x8(
                        _mm256_srli_epi32::<2>(h121_16(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), mask_ffff, fmt)),
                        fmt,
                    );
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has8 {
                    let s = compact_16x8(
                        _mm256_srli_epi32::<2>(h121_16(
                            load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                            load_m256i(first_chunk::<32>(&p0[vec_src_bytes + 2..])),
                            mask_ffff,
                            fmt,
                        )),
                        fmt,
                    );
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let c = load_u16_exp(p0, s, fmt)
                        .wrapping_add(load_u16_exp(p0, s + 1, fmt) << 1)
                        .wrapping_add(load_u16_exp(p0, s + 2, fmt));
                    store_u16_comp(dst_row, i, c >> 2, fmt);
                }
            }
        }
        DownsampleKernel::K3x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 2];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n16];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s0b = &p0[2..2 + vec_src_bytes].as_chunks::<64>().0[..n16];
                let s1a = &p1[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s1b = &p1[2..2 + vec_src_bytes].as_chunks::<64>().0[..n16];
                for k in 0..n16 {
                    let (c0a, c0b, c1a, c1b) = (&s0a[k], &s0b[k], &s1a[k], &s1b[k]);
                    let lo = compact_16x8(
                        _mm256_srli_epi32::<3>(_mm256_add_epi32(
                            h121_16(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), mask_ffff, fmt),
                            h121_16(load_m256i(lo32(c1a)), load_m256i(lo32(c1b)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    let hi = compact_16x8(
                        _mm256_srli_epi32::<3>(_mm256_add_epi32(
                            h121_16(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), mask_ffff, fmt),
                            h121_16(load_m256i(hi32(c1a)), load_m256i(hi32(c1b)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has8 {
                    let s = compact_16x8(
                        _mm256_srli_epi32::<3>(_mm256_add_epi32(
                            h121_16(
                                load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                                load_m256i(first_chunk::<32>(&p0[vec_src_bytes + 2..])),
                                mask_ffff,
                                fmt,
                            ),
                            h121_16(
                                load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])),
                                load_m256i(first_chunk::<32>(&p1[vec_src_bytes + 2..])),
                                mask_ffff,
                                fmt,
                            ),
                        )),
                        fmt,
                    );
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let a = load_u16_exp(p0, s, fmt).wrapping_add(load_u16_exp(p1, s, fmt));
                    let b = load_u16_exp(p0, s + 1, fmt)
                        .wrapping_add(load_u16_exp(p1, s + 1, fmt))
                        << 1;
                    let r = load_u16_exp(p0, s + 2, fmt).wrapping_add(load_u16_exp(p1, s + 2, fmt));
                    store_u16_comp(dst_row, i, a.wrapping_add(b).wrapping_add(r) >> 3, fmt);
                }
            }
        }
        DownsampleKernel::K3x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 2];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n16];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s0b = &p0[2..2 + vec_src_bytes].as_chunks::<64>().0[..n16];
                let s1a = &p1[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s1b = &p1[2..2 + vec_src_bytes].as_chunks::<64>().0[..n16];
                let s2a = &p2[..vec_src_bytes].as_chunks::<64>().0[..n16];
                let s2b = &p2[2..2 + vec_src_bytes].as_chunks::<64>().0[..n16];
                for k in 0..n16 {
                    let (c0a, c0b, c1a, c1b, c2a, c2b) =
                        (&s0a[k], &s0b[k], &s1a[k], &s1b[k], &s2a[k], &s2b[k]);
                    let lo = compact_16x8(
                        _mm256_srli_epi32::<4>(add_121_epi32(
                            h121_16(load_m256i(lo32(c0a)), load_m256i(lo32(c0b)), mask_ffff, fmt),
                            h121_16(load_m256i(lo32(c1a)), load_m256i(lo32(c1b)), mask_ffff, fmt),
                            h121_16(load_m256i(lo32(c2a)), load_m256i(lo32(c2b)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    let hi = compact_16x8(
                        _mm256_srli_epi32::<4>(add_121_epi32(
                            h121_16(load_m256i(hi32(c0a)), load_m256i(hi32(c0b)), mask_ffff, fmt),
                            h121_16(load_m256i(hi32(c1a)), load_m256i(hi32(c1b)), mask_ffff, fmt),
                            h121_16(load_m256i(hi32(c2a)), load_m256i(hi32(c2b)), mask_ffff, fmt),
                        )),
                        fmt,
                    );
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has8 {
                    let s = compact_16x8(
                        _mm256_srli_epi32::<4>(add_121_epi32(
                            h121_16(
                                load_m256i(first_chunk::<32>(&p0[vec_src_bytes..])),
                                load_m256i(first_chunk::<32>(&p0[vec_src_bytes + 2..])),
                                mask_ffff,
                                fmt,
                            ),
                            h121_16(
                                load_m256i(first_chunk::<32>(&p1[vec_src_bytes..])),
                                load_m256i(first_chunk::<32>(&p1[vec_src_bytes + 2..])),
                                mask_ffff,
                                fmt,
                            ),
                            h121_16(
                                load_m256i(first_chunk::<32>(&p2[vec_src_bytes..])),
                                load_m256i(first_chunk::<32>(&p2[vec_src_bytes + 2..])),
                                mask_ffff,
                                fmt,
                            ),
                        )),
                        fmt,
                    );
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let a = load_u16_exp(p0, s, fmt)
                        .wrapping_add(load_u16_exp(p1, s, fmt) << 1)
                        .wrapping_add(load_u16_exp(p2, s, fmt));
                    let b = load_u16_exp(p0, s + 1, fmt)
                        .wrapping_add(load_u16_exp(p1, s + 1, fmt) << 1)
                        .wrapping_add(load_u16_exp(p2, s + 1, fmt))
                        << 1;
                    let r = load_u16_exp(p0, s + 2, fmt)
                        .wrapping_add(load_u16_exp(p1, s + 2, fmt) << 1)
                        .wrapping_add(load_u16_exp(p2, s + 2, fmt));
                    store_u16_comp(dst_row, i, a.wrapping_add(b).wrapping_add(r) >> 4, fmt);
                }
            }
        }
        DownsampleKernel::K1x2 | DownsampleKernel::K1x3 => unreachable!(),
    }
}

// ============================================================================
// Filter16161616 (R16G16B16A16Unorm) — 4 output px/iter
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn hpair_16161616(c: &[u8; 32]) -> __m256i {
    let lo = load_m128i(lo16(c));
    let hi = load_m128i(hi16(c));
    let even = _mm256_cvtepu16_epi32(_mm_unpacklo_epi64(lo, hi));
    let odd = _mm256_cvtepu16_epi32(_mm_unpackhi_epi64(lo, hi));
    _mm256_add_epi32(even, odd)
}

#[inline]
#[target_feature(enable = "avx2")]
fn h121_16161616(ca: &[u8; 32], cb: &[u8; 32]) -> __m256i {
    let lo0 = load_m128i(lo16(ca));
    let hi0 = load_m128i(hi16(ca));
    let lo1 = load_m128i(lo16(cb));
    let hi1 = load_m128i(hi16(cb));
    let e = _mm256_cvtepu16_epi32(_mm_unpacklo_epi64(lo0, hi0));
    let m = _mm256_cvtepu16_epi32(_mm_unpackhi_epi64(lo0, hi0));
    let r = _mm256_cvtepu16_epi32(_mm_unpackhi_epi64(lo1, hi1));
    add_121_epi32(e, m, r)
}

#[inline]
fn load_u16x4(row: &[u8], idx: usize) -> [u32; 4] {
    let o = idx * 8;
    [
        u16::from_ne_bytes([row[o], row[o + 1]]) as u32,
        u16::from_ne_bytes([row[o + 2], row[o + 3]]) as u32,
        u16::from_ne_bytes([row[o + 4], row[o + 5]]) as u32,
        u16::from_ne_bytes([row[o + 6], row[o + 7]]) as u32,
    ]
}

#[inline]
fn store_u16x4(row: &mut [u8], idx: usize, v: [u32; 4]) {
    let o = idx * 8;
    let b0 = (v[0] as u16).to_ne_bytes();
    let b1 = (v[1] as u16).to_ne_bytes();
    let b2 = (v[2] as u16).to_ne_bytes();
    let b3 = (v[3] as u16).to_ne_bytes();
    row[o] = b0[0];
    row[o + 1] = b0[1];
    row[o + 2] = b1[0];
    row[o + 3] = b1[1];
    row[o + 4] = b2[0];
    row[o + 5] = b2[1];
    row[o + 6] = b3[0];
    row[o + 7] = b3[1];
}

#[target_feature(enable = "avx2")]
pub(crate) fn downsample_16161616_avx2(
    kernel: DownsampleKernel,
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    dst_rb: usize,
) {
    let n4 = dst_w / 4;
    let has2 = (dst_w & 2) != 0;
    let tail_start = n4 * 4 + if has2 { 2 } else { 0 };
    let vec_dst_bytes = n4 * 32;
    let vec_src_bytes = n4 * 64;

    match kernel {
        DownsampleKernel::K2x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n4];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n4];
                for k in 0..n4 {
                    let c0 = &s0_chunks[k];
                    let lo = _mm256_srli_epi32::<1>(hpair_16161616(lo32(c0)));
                    let hi = _mm256_srli_epi32::<1>(hpair_16161616(hi32(c0)));
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has2 {
                    let s = _mm256_srli_epi32::<1>(hpair_16161616(first_chunk::<32>(&p0[vec_src_bytes..])));
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let a = load_u16x4(p0, i * 2);
                    let b = load_u16x4(p0, i * 2 + 1);
                    store_u16x4(dst_row, i, [(a[0] + b[0]) >> 1, (a[1] + b[1]) >> 1, (a[2] + b[2]) >> 1, (a[3] + b[3]) >> 1]);
                }
            }
        }
        DownsampleKernel::K2x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n4];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<64>().0[..n4];
                for k in 0..n4 {
                    let (c0, c1) = (&s0_chunks[k], &s1_chunks[k]);
                    let lo = _mm256_srli_epi32::<2>(_mm256_add_epi32(hpair_16161616(lo32(c0)), hpair_16161616(lo32(c1))));
                    let hi = _mm256_srli_epi32::<2>(_mm256_add_epi32(hpair_16161616(hi32(c0)), hpair_16161616(hi32(c1))));
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has2 {
                    let s = _mm256_srli_epi32::<2>(_mm256_add_epi32(
                        hpair_16161616(first_chunk::<32>(&p0[vec_src_bytes..])),
                        hpair_16161616(first_chunk::<32>(&p1[vec_src_bytes..])),
                    ));
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a, b, c, d) = (load_u16x4(p0, s), load_u16x4(p1, s), load_u16x4(p0, s + 1), load_u16x4(p1, s + 1));
                    store_u16x4(dst_row, i, [
                        (a[0] + b[0] + c[0] + d[0]) >> 2,
                        (a[1] + b[1] + c[1] + d[1]) >> 2,
                        (a[2] + b[2] + c[2] + d[2]) >> 2,
                        (a[3] + b[3] + c[3] + d[3]) >> 2,
                    ]);
                }
            }
        }
        DownsampleKernel::K2x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n4];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s2_chunks = &p2[..vec_src_bytes].as_chunks::<64>().0[..n4];
                for k in 0..n4 {
                    let (c0, c1, c2) = (&s0_chunks[k], &s1_chunks[k], &s2_chunks[k]);
                    let lo = _mm256_srli_epi32::<3>(add_121_epi32(
                        hpair_16161616(lo32(c0)),
                        hpair_16161616(lo32(c1)),
                        hpair_16161616(lo32(c2)),
                    ));
                    let hi = _mm256_srli_epi32::<3>(add_121_epi32(
                        hpair_16161616(hi32(c0)),
                        hpair_16161616(hi32(c1)),
                        hpair_16161616(hi32(c2)),
                    ));
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has2 {
                    let s = _mm256_srli_epi32::<3>(add_121_epi32(
                        hpair_16161616(first_chunk::<32>(&p0[vec_src_bytes..])),
                        hpair_16161616(first_chunk::<32>(&p1[vec_src_bytes..])),
                        hpair_16161616(first_chunk::<32>(&p2[vec_src_bytes..])),
                    ));
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a0, a1, a2) = (load_u16x4(p0, s), load_u16x4(p1, s), load_u16x4(p2, s));
                    let (b0, b1, b2) = (load_u16x4(p0, s + 1), load_u16x4(p1, s + 1), load_u16x4(p2, s + 1));
                    let mut out = [0u32; 4];
                    for k in 0..4 {
                        out[k] = ((a0[k] + 2 * a1[k] + a2[k]) + (b0[k] + 2 * b1[k] + b2[k])) >> 3;
                    }
                    store_u16x4(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K3x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n4];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s0b = &p0[8..8 + vec_src_bytes].as_chunks::<64>().0[..n4];
                for k in 0..n4 {
                    let (c0a, c0b) = (&s0a[k], &s0b[k]);
                    let lo = _mm256_srli_epi32::<2>(h121_16161616(lo32(c0a), lo32(c0b)));
                    let hi = _mm256_srli_epi32::<2>(h121_16161616(hi32(c0a), hi32(c0b)));
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has2 {
                    let s = _mm256_srli_epi32::<2>(h121_16161616(
                        first_chunk::<32>(&p0[vec_src_bytes..]),
                        first_chunk::<32>(&p0[vec_src_bytes + 8..]),
                    ));
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a, b, c) = (load_u16x4(p0, s), load_u16x4(p0, s + 1), load_u16x4(p0, s + 2));
                    store_u16x4(dst_row, i, [
                        (a[0] + 2 * b[0] + c[0]) >> 2,
                        (a[1] + 2 * b[1] + c[1]) >> 2,
                        (a[2] + 2 * b[2] + c[2]) >> 2,
                        (a[3] + 2 * b[3] + c[3]) >> 2,
                    ]);
                }
            }
        }
        DownsampleKernel::K3x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n4];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s0b = &p0[8..8 + vec_src_bytes].as_chunks::<64>().0[..n4];
                let s1a = &p1[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s1b = &p1[8..8 + vec_src_bytes].as_chunks::<64>().0[..n4];
                for k in 0..n4 {
                    let (c0a, c0b, c1a, c1b) = (&s0a[k], &s0b[k], &s1a[k], &s1b[k]);
                    let lo = _mm256_srli_epi32::<3>(_mm256_add_epi32(
                        h121_16161616(lo32(c0a), lo32(c0b)),
                        h121_16161616(lo32(c1a), lo32(c1b)),
                    ));
                    let hi = _mm256_srli_epi32::<3>(_mm256_add_epi32(
                        h121_16161616(hi32(c0a), hi32(c0b)),
                        h121_16161616(hi32(c1a), hi32(c1b)),
                    ));
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has2 {
                    let s = _mm256_srli_epi32::<3>(_mm256_add_epi32(
                        h121_16161616(
                            first_chunk::<32>(&p0[vec_src_bytes..]),
                            first_chunk::<32>(&p0[vec_src_bytes + 8..]),
                        ),
                        h121_16161616(
                            first_chunk::<32>(&p1[vec_src_bytes..]),
                            first_chunk::<32>(&p1[vec_src_bytes + 8..]),
                        ),
                    ));
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a0, b0, c0) = (load_u16x4(p0, s), load_u16x4(p0, s + 1), load_u16x4(p0, s + 2));
                    let (a1, b1, c1) = (load_u16x4(p1, s), load_u16x4(p1, s + 1), load_u16x4(p1, s + 2));
                    let mut out = [0u32; 4];
                    for k in 0..4 {
                        out[k] = ((a0[k] + a1[k]) + 2 * (b0[k] + b1[k]) + (c0[k] + c1[k])) >> 3;
                    }
                    store_u16x4(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K3x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<32>().0[..n4];
                let s0a = &p0[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s0b = &p0[8..8 + vec_src_bytes].as_chunks::<64>().0[..n4];
                let s1a = &p1[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s1b = &p1[8..8 + vec_src_bytes].as_chunks::<64>().0[..n4];
                let s2a = &p2[..vec_src_bytes].as_chunks::<64>().0[..n4];
                let s2b = &p2[8..8 + vec_src_bytes].as_chunks::<64>().0[..n4];
                for k in 0..n4 {
                    let (c0a, c0b, c1a, c1b, c2a, c2b) =
                        (&s0a[k], &s0b[k], &s1a[k], &s1b[k], &s2a[k], &s2b[k]);
                    let lo = _mm256_srli_epi32::<4>(add_121_epi32(
                        h121_16161616(lo32(c0a), lo32(c0b)),
                        h121_16161616(lo32(c1a), lo32(c1b)),
                        h121_16161616(lo32(c2a), lo32(c2b)),
                    ));
                    let hi = _mm256_srli_epi32::<4>(add_121_epi32(
                        h121_16161616(hi32(c0a), hi32(c0b)),
                        h121_16161616(hi32(c1a), hi32(c1b)),
                        h121_16161616(hi32(c2a), hi32(c2b)),
                    ));
                    store_m256i(pack_u32_to_u16_16(lo, hi), &mut d_chunks[k]);
                }
                if has2 {
                    let s = _mm256_srli_epi32::<4>(add_121_epi32(
                        h121_16161616(
                            first_chunk::<32>(&p0[vec_src_bytes..]),
                            first_chunk::<32>(&p0[vec_src_bytes + 8..]),
                        ),
                        h121_16161616(
                            first_chunk::<32>(&p1[vec_src_bytes..]),
                            first_chunk::<32>(&p1[vec_src_bytes + 8..]),
                        ),
                        h121_16161616(
                            first_chunk::<32>(&p2[vec_src_bytes..]),
                            first_chunk::<32>(&p2[vec_src_bytes + 8..]),
                        ),
                    ));
                    store_m128i(pack_u32_to_u16_8(s), first_chunk_mut::<16>(&mut dst_row[vec_dst_bytes..]));
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a0, b0, c0) = (load_u16x4(p0, s), load_u16x4(p0, s + 1), load_u16x4(p0, s + 2));
                    let (a1, b1, c1) = (load_u16x4(p1, s), load_u16x4(p1, s + 1), load_u16x4(p1, s + 2));
                    let (a2, b2, c2) = (load_u16x4(p2, s), load_u16x4(p2, s + 1), load_u16x4(p2, s + 2));
                    let mut out = [0u32; 4];
                    for k in 0..4 {
                        let va = a0[k] + 2 * a1[k] + a2[k];
                        let vb = (b0[k] + 2 * b1[k] + b2[k]) << 1;
                        let vc = c0[k] + 2 * c1[k] + c2[k];
                        out[k] = (va + vb + vc) >> 4;
                    }
                    store_u16x4(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K1x2 | DownsampleKernel::K1x3 => unreachable!(),
    }
}

// ============================================================================
// Filter1010102 (Rgba1010102, Bgra1010102, Rgb101010x, Bgr101010x) — 4 px/iter
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn expand_1010102_x4(x: __m256i, m3ff: __m256i, m3: __m256i) -> __m256i {
    let c0 = _mm256_and_si256(x, m3ff);
    let c1 = _mm256_slli_epi64::<20>(_mm256_and_si256(_mm256_srli_epi64::<10>(x), m3ff));
    let c2 = _mm256_slli_epi64::<40>(_mm256_and_si256(_mm256_srli_epi64::<20>(x), m3ff));
    let c3 = _mm256_slli_epi64::<60>(_mm256_and_si256(_mm256_srli_epi64::<30>(x), m3));
    _mm256_or_si256(_mm256_or_si256(c0, c1), _mm256_or_si256(c2, c3))
}

#[inline]
#[target_feature(enable = "avx2")]
fn compact_1010102_x4(x: __m256i, m3ff: __m256i, m3: __m256i) -> __m128i {
    let c0 = _mm256_and_si256(x, m3ff);
    let c1 = _mm256_slli_epi64::<10>(_mm256_and_si256(_mm256_srli_epi64::<20>(x), m3ff));
    let c2 = _mm256_slli_epi64::<20>(_mm256_and_si256(_mm256_srli_epi64::<40>(x), m3ff));
    let c3 = _mm256_slli_epi64::<30>(_mm256_and_si256(_mm256_srli_epi64::<60>(x), m3));
    let packed = _mm256_or_si256(_mm256_or_si256(c0, c1), _mm256_or_si256(c2, c3));
    let shuf = _mm256_shuffle_epi32::<0b00_00_10_00>(packed);
    let lo = _mm256_castsi256_si128(shuf);
    let hi = _mm256_extracti128_si256::<1>(shuf);
    _mm_unpacklo_epi64(lo, hi)
}

#[inline]
fn load_1010102_scalar(row: &[u8], idx: usize) -> u64 {
    let o = idx * 4;
    let x = u32::from_ne_bytes([row[o], row[o + 1], row[o + 2], row[o + 3]]) as u64;
    (x & 0x3FF)
        | (((x >> 10) & 0x3FF) << 20)
        | (((x >> 20) & 0x3FF) << 40)
        | (((x >> 30) & 0x3) << 60)
}

#[inline]
fn store_1010102_scalar(row: &mut [u8], idx: usize, x: u64) {
    let c = ((x & 0x3FF)
        | (((x >> 20) & 0x3FF) << 10)
        | (((x >> 40) & 0x3FF) << 20)
        | (((x >> 60) & 0x3) << 30)) as u32;
    let b = c.to_ne_bytes();
    let o = idx * 4;
    row[o] = b[0];
    row[o + 1] = b[1];
    row[o + 2] = b[2];
    row[o + 3] = b[3];
}

#[inline]
#[target_feature(enable = "avx2")]
fn hpair_1010102(v: __m256i, mlo: __m256i, m3ff: __m256i, m3: __m256i) -> __m256i {
    let e = expand_1010102_x4(_mm256_and_si256(v, mlo), m3ff, m3);
    let o = expand_1010102_x4(_mm256_srli_epi64::<32>(v), m3ff, m3);
    _mm256_add_epi64(e, o)
}

#[inline]
#[target_feature(enable = "avx2")]
fn h121_1010102(v0: __m256i, v1: __m256i, mlo: __m256i, m3ff: __m256i, m3: __m256i) -> __m256i {
    let e = expand_1010102_x4(_mm256_and_si256(v0, mlo), m3ff, m3);
    let m = expand_1010102_x4(_mm256_srli_epi64::<32>(v0), m3ff, m3);
    let r = expand_1010102_x4(_mm256_srli_epi64::<32>(v1), m3ff, m3);
    add_121_epi64(e, m, r)
}

#[target_feature(enable = "avx2")]
pub(crate) fn downsample_1010102_avx2(
    kernel: DownsampleKernel,
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    dst_rb: usize,
) {
    let mlo = _mm256_set1_epi64x(0xFFFF_FFFFi64);
    let m3ff = _mm256_set1_epi64x(0x3FF);
    let m3 = _mm256_set1_epi64x(0x3);
    let n4 = dst_w / 4;
    let tail_start = n4 * 4;
    let vec_dst_bytes = n4 * 16;
    let vec_src_bytes = n4 * 32;

    match kernel {
        DownsampleKernel::K2x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n4];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<32>().0[..n4];
                for k in 0..n4 {
                    let s = _mm256_srli_epi64::<1>(hpair_1010102(load_m256i(&s0_chunks[k]), mlo, m3ff, m3));
                    store_m128i(compact_1010102_x4(s, m3ff, m3), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let c = load_1010102_scalar(p0, i * 2).wrapping_add(load_1010102_scalar(p0, i * 2 + 1));
                    store_1010102_scalar(dst_row, i, c >> 1);
                }
            }
        }
        DownsampleKernel::K2x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n4];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<32>().0[..n4];
                for k in 0..n4 {
                    let s = _mm256_srli_epi64::<2>(_mm256_add_epi64(
                        hpair_1010102(load_m256i(&s0_chunks[k]), mlo, m3ff, m3),
                        hpair_1010102(load_m256i(&s1_chunks[k]), mlo, m3ff, m3),
                    ));
                    store_m128i(compact_1010102_x4(s, m3ff, m3), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let c = load_1010102_scalar(p0, s)
                        .wrapping_add(load_1010102_scalar(p1, s))
                        .wrapping_add(load_1010102_scalar(p0, s + 1))
                        .wrapping_add(load_1010102_scalar(p1, s + 1));
                    store_1010102_scalar(dst_row, i, c >> 2);
                }
            }
        }
        DownsampleKernel::K2x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n4];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s2_chunks = &p2[..vec_src_bytes].as_chunks::<32>().0[..n4];
                for k in 0..n4 {
                    let s = _mm256_srli_epi64::<3>(add_121_epi64(
                        hpair_1010102(load_m256i(&s0_chunks[k]), mlo, m3ff, m3),
                        hpair_1010102(load_m256i(&s1_chunks[k]), mlo, m3ff, m3),
                        hpair_1010102(load_m256i(&s2_chunks[k]), mlo, m3ff, m3),
                    ));
                    store_m128i(compact_1010102_x4(s, m3ff, m3), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let l = load_1010102_scalar(p0, s)
                        .wrapping_add(load_1010102_scalar(p1, s).wrapping_shl(1))
                        .wrapping_add(load_1010102_scalar(p2, s));
                    let r = load_1010102_scalar(p0, s + 1)
                        .wrapping_add(load_1010102_scalar(p1, s + 1).wrapping_shl(1))
                        .wrapping_add(load_1010102_scalar(p2, s + 1));
                    store_1010102_scalar(dst_row, i, l.wrapping_add(r) >> 3);
                }
            }
        }
        DownsampleKernel::K3x1 => {
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n4];
                let s0a = &p0[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s0b = &p0[4..4 + vec_src_bytes].as_chunks::<32>().0[..n4];
                for k in 0..n4 {
                    let s = _mm256_srli_epi64::<2>(h121_1010102(
                        load_m256i(&s0a[k]),
                        load_m256i(&s0b[k]),
                        mlo,
                        m3ff,
                        m3,
                    ));
                    store_m128i(compact_1010102_x4(s, m3ff, m3), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let c = load_1010102_scalar(p0, s)
                        .wrapping_add(load_1010102_scalar(p0, s + 1).wrapping_shl(1))
                        .wrapping_add(load_1010102_scalar(p0, s + 2));
                    store_1010102_scalar(dst_row, i, c >> 2);
                }
            }
        }
        DownsampleKernel::K3x2 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n4];
                let s0a = &p0[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s0b = &p0[4..4 + vec_src_bytes].as_chunks::<32>().0[..n4];
                let s1a = &p1[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s1b = &p1[4..4 + vec_src_bytes].as_chunks::<32>().0[..n4];
                for k in 0..n4 {
                    let s = _mm256_srli_epi64::<3>(_mm256_add_epi64(
                        h121_1010102(load_m256i(&s0a[k]), load_m256i(&s0b[k]), mlo, m3ff, m3),
                        h121_1010102(load_m256i(&s1a[k]), load_m256i(&s1b[k]), mlo, m3ff, m3),
                    ));
                    store_m128i(compact_1010102_x4(s, m3ff, m3), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let a = load_1010102_scalar(p0, s).wrapping_add(load_1010102_scalar(p1, s));
                    let b = load_1010102_scalar(p0, s + 1)
                        .wrapping_add(load_1010102_scalar(p1, s + 1))
                        .wrapping_shl(1);
                    let r = load_1010102_scalar(p0, s + 2).wrapping_add(load_1010102_scalar(p1, s + 2));
                    store_1010102_scalar(dst_row, i, a.wrapping_add(b).wrapping_add(r) >> 3);
                }
            }
        }
        DownsampleKernel::K3x3 => {
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 4];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n4];
                let s0a = &p0[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s0b = &p0[4..4 + vec_src_bytes].as_chunks::<32>().0[..n4];
                let s1a = &p1[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s1b = &p1[4..4 + vec_src_bytes].as_chunks::<32>().0[..n4];
                let s2a = &p2[..vec_src_bytes].as_chunks::<32>().0[..n4];
                let s2b = &p2[4..4 + vec_src_bytes].as_chunks::<32>().0[..n4];
                for k in 0..n4 {
                    let s = _mm256_srli_epi64::<4>(add_121_epi64(
                        h121_1010102(load_m256i(&s0a[k]), load_m256i(&s0b[k]), mlo, m3ff, m3),
                        h121_1010102(load_m256i(&s1a[k]), load_m256i(&s1b[k]), mlo, m3ff, m3),
                        h121_1010102(load_m256i(&s2a[k]), load_m256i(&s2b[k]), mlo, m3ff, m3),
                    ));
                    store_m128i(compact_1010102_x4(s, m3ff, m3), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let a = load_1010102_scalar(p0, s)
                        .wrapping_add(load_1010102_scalar(p1, s).wrapping_shl(1))
                        .wrapping_add(load_1010102_scalar(p2, s));
                    let b = load_1010102_scalar(p0, s + 1)
                        .wrapping_add(load_1010102_scalar(p1, s + 1).wrapping_shl(1))
                        .wrapping_add(load_1010102_scalar(p2, s + 1))
                        .wrapping_shl(1);
                    let r = load_1010102_scalar(p0, s + 2)
                        .wrapping_add(load_1010102_scalar(p1, s + 2).wrapping_shl(1))
                        .wrapping_add(load_1010102_scalar(p2, s + 2));
                    store_1010102_scalar(dst_row, i, a.wrapping_add(b).wrapping_add(r) >> 4);
                }
            }
        }
        DownsampleKernel::K1x2 | DownsampleKernel::K1x3 => unreachable!(),
    }
}

// ============================================================================
// FilterRgbaF16 (RgbaF16, RgbaF16Norm) — 2 output px/iter (AVX2 + F16C)
// Preserves exact IEEE-754 addition parenthesization & NaN canonicalization.
// ============================================================================

#[inline]
#[target_feature(enable = "avx2,f16c")]
fn add_121_ps(a: __m256, b: __m256, c: __m256) -> __m256 {
    _mm256_add_ps(_mm256_add_ps(_mm256_add_ps(a, b), b), c)
}

#[inline]
#[target_feature(enable = "avx2,f16c")]
fn load_f16_pair_even_odd(c: &[u8; 32]) -> (__m256, __m256) {
    let lo = load_m128i(lo16(c));
    let hi = load_m128i(hi16(c));
    (
        _mm256_cvtph_ps(_mm_unpacklo_epi64(lo, hi)),
        _mm256_cvtph_ps(_mm_unpackhi_epi64(lo, hi)),
    )
}

#[inline]
#[target_feature(enable = "avx2,f16c")]
fn load_f16_right(cb: &[u8; 32]) -> __m256 {
    let lo1 = load_m128i(lo16(cb));
    let hi1 = load_m128i(hi16(cb));
    _mm256_cvtph_ps(_mm_unpackhi_epi64(lo1, hi1))
}

#[inline]
#[target_feature(enable = "avx2,f16c")]
fn cvtps_ph_exact(v: __m256) -> __m128i {
    let h = _mm256_cvtps_ph::<_MM_FROUND_TO_NEAREST_INT>(v);
    let nan_mask = _mm256_cmp_ps::<_CMP_UNORD_Q>(v, v);
    if _mm256_movemask_ps(nan_mask) == 0 {
        h
    } else {
        let m = _mm256_castps_si256(nan_mask);
        let m16 = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packs_epi32(m, m));
        let m16_128 = _mm256_castsi256_si128(m16);
        let qnan = _mm_set1_epi16(0x7E00u16 as i16);
        _mm_or_si128(_mm_andnot_si128(m16_128, h), _mm_and_si128(m16_128, qnan))
    }
}

#[inline]
fn load_f16x4_scalar(row: &[u8], idx: usize) -> [f32; 4] {
    use skia_rs_math::half::half_to_float;
    let o = idx * 8;
    [
        half_to_float(u16::from_ne_bytes([row[o], row[o + 1]])),
        half_to_float(u16::from_ne_bytes([row[o + 2], row[o + 3]])),
        half_to_float(u16::from_ne_bytes([row[o + 4], row[o + 5]])),
        half_to_float(u16::from_ne_bytes([row[o + 6], row[o + 7]])),
    ]
}

#[inline]
fn store_f16x4_scalar(row: &mut [u8], idx: usize, v: [f32; 4]) {
    use skia_rs_math::half::float_to_half;
    let o = idx * 8;
    let b0 = float_to_half(v[0]).to_ne_bytes();
    let b1 = float_to_half(v[1]).to_ne_bytes();
    let b2 = float_to_half(v[2]).to_ne_bytes();
    let b3 = float_to_half(v[3]).to_ne_bytes();
    row[o] = b0[0];
    row[o + 1] = b0[1];
    row[o + 2] = b1[0];
    row[o + 3] = b1[1];
    row[o + 4] = b2[0];
    row[o + 5] = b2[1];
    row[o + 6] = b3[0];
    row[o + 7] = b3[1];
}

#[target_feature(enable = "avx2,f16c")]
pub(crate) fn downsample_rgba_f16_avx2_f16c(
    kernel: DownsampleKernel,
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    dst_rb: usize,
) {
    let n2 = dst_w / 2;
    let tail_start = n2 * 2;
    let vec_dst_bytes = n2 * 16;
    let vec_src_bytes = n2 * 32;

    match kernel {
        DownsampleKernel::K2x1 => {
            let half = _mm256_set1_ps(0.5_f32);
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n2];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<32>().0[..n2];
                for k in 0..n2 {
                    let (e, o) = load_f16_pair_even_odd(&s0_chunks[k]);
                    let res = _mm256_mul_ps(_mm256_add_ps(e, o), half);
                    store_m128i(cvtps_ph_exact(res), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let (a, b) = (load_f16x4_scalar(p0, i * 2), load_f16x4_scalar(p0, i * 2 + 1));
                    store_f16x4_scalar(dst_row, i, [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5, (a[3] + b[3]) * 0.5]);
                }
            }
        }
        DownsampleKernel::K2x2 => {
            let qtr = _mm256_set1_ps(0.25_f32);
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n2];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<32>().0[..n2];
                for k in 0..n2 {
                    let (c00, c01) = load_f16_pair_even_odd(&s0_chunks[k]);
                    let (c10, c11) = load_f16_pair_even_odd(&s1_chunks[k]);
                    let sum = _mm256_add_ps(_mm256_add_ps(_mm256_add_ps(c00, c10), c01), c11);
                    store_m128i(cvtps_ph_exact(_mm256_mul_ps(sum, qtr)), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (c00, c10, c01, c11) = (
                        load_f16x4_scalar(p0, s),
                        load_f16x4_scalar(p1, s),
                        load_f16x4_scalar(p0, s + 1),
                        load_f16x4_scalar(p1, s + 1),
                    );
                    let mut out = [0.0f32; 4];
                    for k in 0..4 {
                        out[k] = (((c00[k] + c10[k]) + c01[k]) + c11[k]) * 0.25;
                    }
                    store_f16x4_scalar(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K2x3 => {
            let eighth = _mm256_set1_ps(0.125_f32);
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n2];
                let s0_chunks = &p0[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s1_chunks = &p1[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s2_chunks = &p2[..vec_src_bytes].as_chunks::<32>().0[..n2];
                for k in 0..n2 {
                    let (c00, c01) = load_f16_pair_even_odd(&s0_chunks[k]);
                    let (c10, c11) = load_f16_pair_even_odd(&s1_chunks[k]);
                    let (c20, c21) = load_f16_pair_even_odd(&s2_chunks[k]);
                    let left = add_121_ps(c00, c10, c20);
                    let right = add_121_ps(c01, c11, c21);
                    let res = _mm256_mul_ps(_mm256_add_ps(left, right), eighth);
                    store_m128i(cvtps_ph_exact(res), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a0, a1, a2) = (load_f16x4_scalar(p0, s), load_f16x4_scalar(p1, s), load_f16x4_scalar(p2, s));
                    let (b0, b1, b2) = (load_f16x4_scalar(p0, s + 1), load_f16x4_scalar(p1, s + 1), load_f16x4_scalar(p2, s + 1));
                    let mut out = [0.0f32; 4];
                    for k in 0..4 {
                        let l = ((a0[k] + a1[k]) + a1[k]) + a2[k];
                        let r = ((b0[k] + b1[k]) + b1[k]) + b2[k];
                        out[k] = (l + r) * 0.125;
                    }
                    store_f16x4_scalar(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K3x1 => {
            let qtr = _mm256_set1_ps(0.25_f32);
            for y in 0..dst_h {
                let p0 = &src[y * 2 * src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n2];
                let s0a = &p0[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s0b = &p0[8..8 + vec_src_bytes].as_chunks::<32>().0[..n2];
                for k in 0..n2 {
                    let (e, m) = load_f16_pair_even_odd(&s0a[k]);
                    let r = load_f16_right(&s0b[k]);
                    let res = _mm256_mul_ps(add_121_ps(e, m, r), qtr);
                    store_m128i(cvtps_ph_exact(res), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a, b, c) = (load_f16x4_scalar(p0, s), load_f16x4_scalar(p0, s + 1), load_f16x4_scalar(p0, s + 2));
                    let mut out = [0.0f32; 4];
                    for k in 0..4 {
                        out[k] = (((a[k] + b[k]) + b[k]) + c[k]) * 0.25;
                    }
                    store_f16x4_scalar(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K3x2 => {
            let eighth = _mm256_set1_ps(0.125_f32);
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n2];
                let s0a = &p0[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s0b = &p0[8..8 + vec_src_bytes].as_chunks::<32>().0[..n2];
                let s1a = &p1[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s1b = &p1[8..8 + vec_src_bytes].as_chunks::<32>().0[..n2];
                for k in 0..n2 {
                    let (e0, m0) = load_f16_pair_even_odd(&s0a[k]);
                    let r0 = load_f16_right(&s0b[k]);
                    let (e1, m1) = load_f16_pair_even_odd(&s1a[k]);
                    let r1 = load_f16_right(&s1b[k]);
                    let a = _mm256_add_ps(e0, e1);
                    let b = _mm256_add_ps(_mm256_add_ps(_mm256_add_ps(m0, m0), m1), m1);
                    let c = _mm256_add_ps(r0, r1);
                    let res = _mm256_mul_ps(_mm256_add_ps(_mm256_add_ps(a, b), c), eighth);
                    store_m128i(cvtps_ph_exact(res), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a0, b0, c0) = (load_f16x4_scalar(p0, s), load_f16x4_scalar(p0, s + 1), load_f16x4_scalar(p0, s + 2));
                    let (a1, b1, c1) = (load_f16x4_scalar(p1, s), load_f16x4_scalar(p1, s + 1), load_f16x4_scalar(p1, s + 2));
                    let mut out = [0.0f32; 4];
                    for k in 0..4 {
                        let a = a0[k] + a1[k];
                        let b = ((b0[k] + b0[k]) + b1[k]) + b1[k];
                        let c = c0[k] + c1[k];
                        out[k] = ((a + b) + c) * 0.125;
                    }
                    store_f16x4_scalar(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K3x3 => {
            let two = _mm256_set1_ps(2.0_f32);
            let sixteenth = _mm256_set1_ps(0.0625_f32);
            for y in 0..dst_h {
                let src_off = y * 2 * src_rb;
                let p0 = &src[src_off..];
                let p1 = &src[src_off + src_rb..];
                let p2 = &src[src_off + src_rb * 2..];
                let dst_row = &mut dst[y * dst_rb..y * dst_rb + dst_w * 8];
                let d_chunks = &mut dst_row[..vec_dst_bytes].as_chunks_mut::<16>().0[..n2];
                let s0a = &p0[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s0b = &p0[8..8 + vec_src_bytes].as_chunks::<32>().0[..n2];
                let s1a = &p1[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s1b = &p1[8..8 + vec_src_bytes].as_chunks::<32>().0[..n2];
                let s2a = &p2[..vec_src_bytes].as_chunks::<32>().0[..n2];
                let s2b = &p2[8..8 + vec_src_bytes].as_chunks::<32>().0[..n2];
                for k in 0..n2 {
                    let (e0, m0) = load_f16_pair_even_odd(&s0a[k]);
                    let r0 = load_f16_right(&s0b[k]);
                    let (e1, m1) = load_f16_pair_even_odd(&s1a[k]);
                    let r1 = load_f16_right(&s1b[k]);
                    let (e2, m2) = load_f16_pair_even_odd(&s2a[k]);
                    let r2 = load_f16_right(&s2b[k]);
                    let a = add_121_ps(e0, e1, e2);
                    let b = _mm256_mul_ps(add_121_ps(m0, m1, m2), two);
                    let c = add_121_ps(r0, r1, r2);
                    let res = _mm256_mul_ps(_mm256_add_ps(_mm256_add_ps(a, b), c), sixteenth);
                    store_m128i(cvtps_ph_exact(res), &mut d_chunks[k]);
                }
                for i in tail_start..dst_w {
                    let s = i * 2;
                    let (a0, b0, c0) = (load_f16x4_scalar(p0, s), load_f16x4_scalar(p0, s + 1), load_f16x4_scalar(p0, s + 2));
                    let (a1, b1, c1) = (load_f16x4_scalar(p1, s), load_f16x4_scalar(p1, s + 1), load_f16x4_scalar(p1, s + 2));
                    let (a2, b2, c2) = (load_f16x4_scalar(p2, s), load_f16x4_scalar(p2, s + 1), load_f16x4_scalar(p2, s + 2));
                    let mut out = [0.0f32; 4];
                    for k in 0..4 {
                        let a = ((a0[k] + a1[k]) + a1[k]) + a2[k];
                        let b = (((b0[k] + b1[k]) + b1[k]) + b2[k]) * 2.0;
                        let c = ((c0[k] + c1[k]) + c1[k]) + c2[k];
                        out[k] = ((a + b) + c) * 0.0625;
                    }
                    store_f16x4_scalar(dst_row, i, out);
                }
            }
        }
        DownsampleKernel::K1x2 | DownsampleKernel::K1x3 => unreachable!(),
    }
}
