//! Safe Rust port of `src/core/SkSwizzle.cpp`, `src/core/SkSwizzler_opts.cpp`,
//! and `src/opts/SkSwizzler_opts.inc`.
//!
//! Provides both portable scalar implementations and `#[target_feature(enable = "avx2")]`
//! safe AVX2 SIMD kernels (`pub mod avx2`, `#![forbid(unsafe_code)]`) for 8–32 px/iter
//! throughput across all pixel swizzle, premul, unpremul, CMYK, RGB24, and Gray/GrayA
//! conversions with 100% bit-exact parity.

use skia_rs_geometry::cpp_min_f32;

#[inline]
const fn premul_byte(c: u32, a: u32) -> u32 {
    (c * a + 127) / 255
}

#[inline]
const fn swap_rb_pixel(p: u32) -> u32 {
    let a = (p >> 24) & 0xFF;
    let b = (p >> 16) & 0xFF;
    let g = (p >> 8) & 0xFF;
    let r = p & 0xFF;
    (a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
const fn rgba_to_rgba_premul_pixel(p: u32) -> u32 {
    let a = (p >> 24) & 0xFF;
    let b = premul_byte((p >> 16) & 0xFF, a);
    let g = premul_byte((p >> 8) & 0xFF, a);
    let r = premul_byte(p & 0xFF, a);
    (a << 24) | (b << 16) | (g << 8) | r
}

#[inline]
const fn rgba_to_bgra_premul_pixel(p: u32) -> u32 {
    let a = (p >> 24) & 0xFF;
    let b = premul_byte((p >> 16) & 0xFF, a);
    let g = premul_byte((p >> 8) & 0xFF, a);
    let r = premul_byte(p & 0xFF, a);
    (a << 24) | (r << 16) | (g << 8) | b
}

#[inline]
fn pixel_round_as_rp(n: f32) -> u32 {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86", target_arch = "aarch64"))]
    {
        n.round_ties_even() as u32
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86", target_arch = "aarch64")))]
    {
        (n + 0.5_f32) as u32
    }
}

#[inline]
fn unpremul_simulating_rp(reciprocal_a: f32, c: f32) -> u32 {
    let normalized_c = c * (1.0_f32 / 255.0_f32);
    let answer = cpp_min_f32(255.0_f32, normalized_c * reciprocal_a * 255.0_f32);
    pixel_round_as_rp(answer)
}

#[inline]
fn unpremul_quick(reciprocal_a: f32, c: f32) -> u32 {
    cpp_min_f32(255.0_f32, c * reciprocal_a + 0.5_f32) as u32
}

#[inline]
fn rgba_premul_to_ccca(c00: f32, c08: f32, c16: f32, a: f32, fast_unpremul: bool) -> u32 {
    if fast_unpremul {
        let reciprocal_a = if a != 0.0 { 255.0_f32 / a } else { 0.0_f32 };
        ((a as u32) << 24)
            | (unpremul_quick(reciprocal_a, c16) << 16)
            | (unpremul_quick(reciprocal_a, c08) << 8)
            | unpremul_quick(reciprocal_a, c00)
    } else {
        let normalized_a = a * (1.0_f32 / 255.0_f32);
        let reciprocal_a = if normalized_a != 0.0 {
            1.0_f32 / normalized_a
        } else {
            0.0_f32
        };
        ((a as u32) << 24)
            | (unpremul_simulating_rp(reciprocal_a, c16) << 16)
            | (unpremul_simulating_rp(reciprocal_a, c08) << 8)
            | unpremul_simulating_rp(reciprocal_a, c00)
    }
}

#[inline]
fn rgba_premul_to_rgba_pixel(p: u32, fast_unpremul: bool) -> u32 {
    let a = ((p >> 24) & 0xFF) as f32;
    let b = ((p >> 16) & 0xFF) as f32;
    let g = ((p >> 8) & 0xFF) as f32;
    let r = (p & 0xFF) as f32;
    rgba_premul_to_ccca(r, g, b, a, fast_unpremul)
}

#[inline]
fn rgba_premul_to_bgra_pixel(p: u32, fast_unpremul: bool) -> u32 {
    let a = ((p >> 24) & 0xFF) as f32;
    let b = ((p >> 16) & 0xFF) as f32;
    let g = ((p >> 8) & 0xFF) as f32;
    let r = (p & 0xFF) as f32;
    rgba_premul_to_ccca(b, g, r, a, fast_unpremul)
}

#[inline]
const fn inverted_cmyk_to_rgb1_pixel(p: u32) -> u32 {
    let k = (p >> 24) & 0xFF;
    let y = (p >> 16) & 0xFF;
    let m = (p >> 8) & 0xFF;
    let c = p & 0xFF;
    let b = premul_byte(y, k);
    let g = premul_byte(m, k);
    let r = premul_byte(c, k);
    (0xFFu32 << 24) | (b << 16) | (g << 8) | r
}

#[inline]
const fn inverted_cmyk_to_bgr1_pixel(p: u32) -> u32 {
    let k = (p >> 24) & 0xFF;
    let y = (p >> 16) & 0xFF;
    let m = (p >> 8) & 0xFF;
    let c = p & 0xFF;
    let b = premul_byte(y, k);
    let g = premul_byte(m, k);
    let r = premul_byte(c, k);
    (0xFFu32 << 24) | (r << 16) | (g << 8) | b
}

// ============================================================================
// Portable 32-to-32 swizzlers (disjoint and in-place variants)
// ============================================================================

pub fn rgba_to_bgra(dst: &mut [u32], src: &[u32]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = swap_rb_pixel(s);
    }
}

pub fn rgba_to_bgra_in_place(buf: &mut [u32]) {
    for p in buf.iter_mut() {
        *p = swap_rb_pixel(*p);
    }
}

pub fn rgba_to_rgba_premul(dst: &mut [u32], src: &[u32]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = rgba_to_rgba_premul_pixel(s);
    }
}

pub fn rgba_to_rgba_premul_in_place(buf: &mut [u32]) {
    for p in buf.iter_mut() {
        *p = rgba_to_rgba_premul_pixel(*p);
    }
}

pub fn rgba_to_bgra_premul(dst: &mut [u32], src: &[u32]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = rgba_to_bgra_premul_pixel(s);
    }
}

pub fn rgba_to_bgra_premul_in_place(buf: &mut [u32]) {
    for p in buf.iter_mut() {
        *p = rgba_to_bgra_premul_pixel(*p);
    }
}

pub fn rgba_premul_to_rgba(dst: &mut [u32], src: &[u32], fast_unpremul: bool) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = rgba_premul_to_rgba_pixel(s, fast_unpremul);
    }
}

pub fn rgba_premul_to_rgba_in_place(buf: &mut [u32], fast_unpremul: bool) {
    for p in buf.iter_mut() {
        *p = rgba_premul_to_rgba_pixel(*p, fast_unpremul);
    }
}

pub fn rgba_premul_to_bgra(dst: &mut [u32], src: &[u32], fast_unpremul: bool) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = rgba_premul_to_bgra_pixel(s, fast_unpremul);
    }
}

pub fn rgba_premul_to_bgra_in_place(buf: &mut [u32], fast_unpremul: bool) {
    for p in buf.iter_mut() {
        *p = rgba_premul_to_bgra_pixel(*p, fast_unpremul);
    }
}

pub fn inverted_cmyk_to_rgb1(dst: &mut [u32], src: &[u32]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = inverted_cmyk_to_rgb1_pixel(s);
    }
}

pub fn inverted_cmyk_to_rgb1_in_place(buf: &mut [u32]) {
    for p in buf.iter_mut() {
        *p = inverted_cmyk_to_rgb1_pixel(*p);
    }
}

pub fn inverted_cmyk_to_bgr1(dst: &mut [u32], src: &[u32]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = inverted_cmyk_to_bgr1_pixel(s);
    }
}

pub fn inverted_cmyk_to_bgr1_in_place(buf: &mut [u32]) {
    for p in buf.iter_mut() {
        *p = inverted_cmyk_to_bgr1_pixel(*p);
    }
}

// ============================================================================
// Portable 8-bit packed to 32-bit swizzlers
// ============================================================================

pub fn rgb_to_rgb1(dst: &mut [u32], src: &[u8]) {
    for (d, chunk) in dst.iter_mut().zip(src.chunks_exact(3)) {
        let r = chunk[0] as u32;
        let g = chunk[1] as u32;
        let b = chunk[2] as u32;
        *d = (0xFFu32 << 24) | (b << 16) | (g << 8) | r;
    }
}

pub fn rgb_to_bgr1(dst: &mut [u32], src: &[u8]) {
    for (d, chunk) in dst.iter_mut().zip(src.chunks_exact(3)) {
        let r = chunk[0] as u32;
        let g = chunk[1] as u32;
        let b = chunk[2] as u32;
        *d = (0xFFu32 << 24) | (r << 16) | (g << 8) | b;
    }
}

pub fn gray_to_rgb1(dst: &mut [u32], src: &[u8]) {
    for (d, &g) in dst.iter_mut().zip(src.iter()) {
        let g = g as u32;
        *d = (0xFFu32 << 24) | (g << 16) | (g << 8) | g;
    }
}

pub fn graya_to_rgba(dst: &mut [u32], src: &[u8]) {
    for (d, chunk) in dst.iter_mut().zip(src.chunks_exact(2)) {
        let g = chunk[0] as u32;
        let a = chunk[1] as u32;
        *d = (a << 24) | (g << 16) | (g << 8) | g;
    }
}

pub fn graya_to_rgba_premul(dst: &mut [u32], src: &[u8]) {
    for (d, chunk) in dst.iter_mut().zip(src.chunks_exact(2)) {
        let g = premul_byte(chunk[0] as u32, chunk[1] as u32);
        let a = chunk[1] as u32;
        *d = (a << 24) | (g << 16) | (g << 8) | g;
    }
}

// ============================================================================
// Portable byte-slice swizzlers (unaligned safe entry points)
// ============================================================================

pub fn rgba_to_bgra_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let p = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
        d.copy_from_slice(&swap_rb_pixel(p).to_ne_bytes());
    }
}

pub fn rgba_to_rgba_premul_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let p = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
        d.copy_from_slice(&rgba_to_rgba_premul_pixel(p).to_ne_bytes());
    }
}

pub fn rgba_to_bgra_premul_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let p = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
        d.copy_from_slice(&rgba_to_bgra_premul_pixel(p).to_ne_bytes());
    }
}

pub fn inverted_cmyk_to_rgb1_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let p = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
        d.copy_from_slice(&inverted_cmyk_to_rgb1_pixel(p).to_ne_bytes());
    }
}

pub fn inverted_cmyk_to_bgr1_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let p = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
        d.copy_from_slice(&inverted_cmyk_to_bgr1_pixel(p).to_ne_bytes());
    }
}

pub fn rgb_to_rgb1_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, chunk) in dst.chunks_exact_mut(4).zip(src.chunks_exact(3)) {
        d[0] = chunk[0];
        d[1] = chunk[1];
        d[2] = chunk[2];
        d[3] = 0xFF;
    }
}

pub fn rgb_to_bgr1_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, chunk) in dst.chunks_exact_mut(4).zip(src.chunks_exact(3)) {
        d[0] = chunk[2];
        d[1] = chunk[1];
        d[2] = chunk[0];
        d[3] = 0xFF;
    }
}

pub fn gray_to_rgb1_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, &g) in dst.chunks_exact_mut(4).zip(src.iter()) {
        d[0] = g;
        d[1] = g;
        d[2] = g;
        d[3] = 0xFF;
    }
}

pub fn graya_to_rgba_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, chunk) in dst.chunks_exact_mut(4).zip(src.chunks_exact(2)) {
        let g = chunk[0];
        d[0] = g;
        d[1] = g;
        d[2] = g;
        d[3] = chunk[1];
    }
}

pub fn graya_to_rgba_premul_bytes(dst: &mut [u8], src: &[u8]) {
    for (d, chunk) in dst.chunks_exact_mut(4).zip(src.chunks_exact(2)) {
        let g = premul_byte(chunk[0] as u32, chunk[1] as u32) as u8;
        d[0] = g;
        d[1] = g;
        d[2] = g;
        d[3] = chunk[1];
    }
}

// ============================================================================
// Safe AVX2 SIMD kernels (`#![forbid(unsafe_code)]`, value-only intrinsics)
// ============================================================================

#[cfg(target_arch = "x86_64")]
pub mod avx2 {
    use core::arch::x86_64::*;

    // --- Safe load / store primitives (each compiles to a single vmovdqu) ---

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn load_u32x8(w: &[u32; 8]) -> __m256i {
        _mm256_setr_epi32(
            w[0] as i32,
            w[1] as i32,
            w[2] as i32,
            w[3] as i32,
            w[4] as i32,
            w[5] as i32,
            w[6] as i32,
            w[7] as i32,
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn store_u32x8(v: __m256i, out: &mut [u32; 8]) {
        let lo = _mm256_castsi256_si128(v);
        let hi = _mm256_extracti128_si256::<1>(v);
        *out = [
            _mm_extract_epi32::<0>(lo) as u32,
            _mm_extract_epi32::<1>(lo) as u32,
            _mm_extract_epi32::<2>(lo) as u32,
            _mm_extract_epi32::<3>(lo) as u32,
            _mm_extract_epi32::<0>(hi) as u32,
            _mm_extract_epi32::<1>(hi) as u32,
            _mm_extract_epi32::<2>(hi) as u32,
            _mm_extract_epi32::<3>(hi) as u32,
        ];
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn load_u32x4(w: &[u32; 4]) -> __m128i {
        _mm_setr_epi32(w[0] as i32, w[1] as i32, w[2] as i32, w[3] as i32)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn store_u32x4(v: __m128i, out: &mut [u32; 4]) {
        *out = [
            _mm_extract_epi32::<0>(v) as u32,
            _mm_extract_epi32::<1>(v) as u32,
            _mm_extract_epi32::<2>(v) as u32,
            _mm_extract_epi32::<3>(v) as u32,
        ];
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn load_bytes32(s: &[u8; 32]) -> __m256i {
        let (qs, _) = s.as_chunks::<8>();
        _mm256_setr_epi64x(
            i64::from_ne_bytes(qs[0]),
            i64::from_ne_bytes(qs[1]),
            i64::from_ne_bytes(qs[2]),
            i64::from_ne_bytes(qs[3]),
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn store_bytes32(v: __m256i, out: &mut [u8; 32]) {
        let lo = _mm256_castsi256_si128(v);
        let hi = _mm256_extracti128_si256::<1>(v);
        let (qs, _) = out.as_chunks_mut::<8>();
        qs[0] = _mm_extract_epi64::<0>(lo).to_ne_bytes();
        qs[1] = _mm_extract_epi64::<1>(lo).to_ne_bytes();
        qs[2] = _mm_extract_epi64::<0>(hi).to_ne_bytes();
        qs[3] = _mm_extract_epi64::<1>(hi).to_ne_bytes();
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn load_bytes16(s: &[u8; 16]) -> __m128i {
        let (ws, _) = s.as_chunks::<4>();
        _mm_setr_epi32(
            i32::from_ne_bytes(ws[0]),
            i32::from_ne_bytes(ws[1]),
            i32::from_ne_bytes(ws[2]),
            i32::from_ne_bytes(ws[3]),
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn store_bytes16(v: __m128i, out: &mut [u8; 16]) {
        let (qs, _) = out.as_chunks_mut::<8>();
        qs[0] = _mm_extract_epi64::<0>(v).to_ne_bytes();
        qs[1] = _mm_extract_epi64::<1>(v).to_ne_bytes();
    }

    // --- Exact (c * a + 127) / 255 == ((c * a + 128) * 257) >> 16 ---

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn scale_u16_256(x: __m256i, y: __m256i, c128: __m256i, c257: __m256i) -> __m256i {
        _mm256_mulhi_epu16(_mm256_add_epi16(_mm256_mullo_epi16(x, y), c128), c257)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn scale_u16_128(x: __m128i, y: __m128i, c128: __m128i, c257: __m128i) -> __m128i {
        _mm_mulhi_epu16(_mm_add_epi16(_mm_mullo_epi16(x, y), c128), c257)
    }

    // --- RGBA <-> BGRA ---

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn swap_rb_mask_256() -> __m256i {
        _mm256_setr_epi8(
            2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
            2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15,
        )
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_bgra(dst: &mut [u32], src: &[u32]) {
        let n = dst.len().min(src.len());
        let mask = swap_rb_mask_256();
        let (dst_c, dst_rem) = dst[..n].as_chunks_mut::<8>();
        let (src_c, src_rem) = src[..n].as_chunks::<8>();
        for (d, s) in dst_c.iter_mut().zip(src_c.iter()) {
            store_u32x8(_mm256_shuffle_epi8(load_u32x8(s), mask), d);
        }
        let (dst4, dst_t) = dst_rem.as_chunks_mut::<4>();
        let (src4, src_t) = src_rem.as_chunks::<4>();
        if !dst4.is_empty() {
            let mask128 = _mm256_castsi256_si128(mask);
            store_u32x4(_mm_shuffle_epi8(load_u32x4(&src4[0]), mask128), &mut dst4[0]);
        }
        super::rgba_to_bgra(dst_t, src_t);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_bgra_in_place(buf: &mut [u32]) {
        let mask = swap_rb_mask_256();
        let (chunks, rem) = buf.as_chunks_mut::<8>();
        for c in chunks.iter_mut() {
            store_u32x8(_mm256_shuffle_epi8(load_u32x8(c), mask), c);
        }
        let (c4, tail) = rem.as_chunks_mut::<4>();
        if !c4.is_empty() {
            let mask128 = _mm256_castsi256_si128(mask);
            store_u32x4(_mm_shuffle_epi8(load_u32x4(&c4[0]), mask128), &mut c4[0]);
        }
        super::rgba_to_bgra_in_place(tail);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_bgra_bytes(dst: &mut [u8], src: &[u8]) {
        let n_bytes = dst.len().min(src.len()) & !3;
        let mask = swap_rb_mask_256();
        let (dst_c, dst_rem) = dst[..n_bytes].as_chunks_mut::<32>();
        let (src_c, src_rem) = src[..n_bytes].as_chunks::<32>();
        for (d, s) in dst_c.iter_mut().zip(src_c.iter()) {
            store_bytes32(_mm256_shuffle_epi8(load_bytes32(s), mask), d);
        }
        let (dst16, dst_t) = dst_rem.as_chunks_mut::<16>();
        let (src16, src_t) = src_rem.as_chunks::<16>();
        if !dst16.is_empty() {
            let mask128 = _mm256_castsi256_si128(mask);
            store_bytes16(_mm_shuffle_epi8(load_bytes16(&src16[0]), mask128), &mut dst16[0]);
        }
        super::rgba_to_bgra_bytes(dst_t, src_t);
    }

    // --- Premul & Inverted CMYK (8 px/iter AVX2 + 4 px 128-bit tail) ---

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn premul_masks_256<const SWAP_RB: bool>() -> (__m256i, __m256i, __m256i, __m256i) {
        let (m_lo, m_hi) = if SWAP_RB {
            (
                _mm256_setr_epi8(
                    2, -1, 1, -1, 0, -1, -1, -1, 6, -1, 5, -1, 4, -1, -1, -1,
                    2, -1, 1, -1, 0, -1, -1, -1, 6, -1, 5, -1, 4, -1, -1, -1,
                ),
                _mm256_setr_epi8(
                    10, -1, 9, -1, 8, -1, -1, -1, 14, -1, 13, -1, 12, -1, -1, -1,
                    10, -1, 9, -1, 8, -1, -1, -1, 14, -1, 13, -1, 12, -1, -1, -1,
                ),
            )
        } else {
            (
                _mm256_setr_epi8(
                    0, -1, 1, -1, 2, -1, -1, -1, 4, -1, 5, -1, 6, -1, -1, -1,
                    0, -1, 1, -1, 2, -1, -1, -1, 4, -1, 5, -1, 6, -1, -1, -1,
                ),
                _mm256_setr_epi8(
                    8, -1, 9, -1, 10, -1, -1, -1, 12, -1, 13, -1, 14, -1, -1, -1,
                    8, -1, 9, -1, 10, -1, -1, -1, 12, -1, 13, -1, 14, -1, -1, -1,
                ),
            )
        };
        let a_lo = _mm256_setr_epi8(
            3, -1, 3, -1, 3, -1, -1, -1, 7, -1, 7, -1, 7, -1, -1, -1,
            3, -1, 3, -1, 3, -1, -1, -1, 7, -1, 7, -1, 7, -1, -1, -1,
        );
        let a_hi = _mm256_setr_epi8(
            11, -1, 11, -1, 11, -1, -1, -1, 15, -1, 15, -1, 15, -1, -1, -1,
            11, -1, 11, -1, 11, -1, -1, -1, 15, -1, 15, -1, 15, -1, -1, -1,
        );
        (m_lo, m_hi, a_lo, a_hi)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    #[allow(clippy::too_many_arguments)]
    pub fn premul_8px<const OPAQUE_ALPHA: bool>(
        v: __m256i,
        m_lo: __m256i,
        m_hi: __m256i,
        a_lo: __m256i,
        a_hi: __m256i,
        c128: __m256i,
        c257: __m256i,
        alpha_mask: __m256i,
    ) -> __m256i {
        let lo = scale_u16_256(
            _mm256_shuffle_epi8(v, m_lo),
            _mm256_shuffle_epi8(v, a_lo),
            c128,
            c257,
        );
        let hi = scale_u16_256(
            _mm256_shuffle_epi8(v, m_hi),
            _mm256_shuffle_epi8(v, a_hi),
            c128,
            c257,
        );
        let rgb0 = _mm256_packus_epi16(lo, hi);
        if OPAQUE_ALPHA {
            _mm256_or_si256(rgb0, alpha_mask)
        } else {
            _mm256_or_si256(rgb0, _mm256_and_si256(v, alpha_mask))
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    #[allow(clippy::too_many_arguments)]
    pub fn premul_4px<const OPAQUE_ALPHA: bool>(
        v: __m128i,
        m_lo: __m128i,
        m_hi: __m128i,
        a_lo: __m128i,
        a_hi: __m128i,
        c128: __m128i,
        c257: __m128i,
        alpha_mask: __m128i,
    ) -> __m128i {
        let lo = scale_u16_128(
            _mm_shuffle_epi8(v, m_lo),
            _mm_shuffle_epi8(v, a_lo),
            c128,
            c257,
        );
        let hi = scale_u16_128(
            _mm_shuffle_epi8(v, m_hi),
            _mm_shuffle_epi8(v, a_hi),
            c128,
            c257,
        );
        let rgb0 = _mm_packus_epi16(lo, hi);
        if OPAQUE_ALPHA {
            _mm_or_si128(rgb0, alpha_mask)
        } else {
            _mm_or_si128(rgb0, _mm_and_si128(v, alpha_mask))
        }
    }

    #[target_feature(enable = "avx2")]
    fn premul_u32<const SWAP_RB: bool, const OPAQUE_ALPHA: bool>(dst: &mut [u32], src: &[u32]) {
        let n = dst.len().min(src.len());
        let (m_lo, m_hi, a_lo, a_hi) = premul_masks_256::<SWAP_RB>();
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);

        let (dst_c, dst_rem) = dst[..n].as_chunks_mut::<8>();
        let (src_c, src_rem) = src[..n].as_chunks::<8>();
        for (d, s) in dst_c.iter_mut().zip(src_c.iter()) {
            let out = premul_8px::<OPAQUE_ALPHA>(
                load_u32x8(s),
                m_lo,
                m_hi,
                a_lo,
                a_hi,
                c128,
                c257,
                alpha_mask,
            );
            store_u32x8(out, d);
        }

        let (dst4, dst_t) = dst_rem.as_chunks_mut::<4>();
        let (src4, src_t) = src_rem.as_chunks::<4>();
        if !dst4.is_empty() {
            let out = premul_4px::<OPAQUE_ALPHA>(
                load_u32x4(&src4[0]),
                _mm256_castsi256_si128(m_lo),
                _mm256_castsi256_si128(m_hi),
                _mm256_castsi256_si128(a_lo),
                _mm256_castsi256_si128(a_hi),
                _mm256_castsi256_si128(c128),
                _mm256_castsi256_si128(c257),
                _mm256_castsi256_si128(alpha_mask),
            );
            store_u32x4(out, &mut dst4[0]);
        }

        match (SWAP_RB, OPAQUE_ALPHA) {
            (false, false) => super::rgba_to_rgba_premul(dst_t, src_t),
            (true, false) => super::rgba_to_bgra_premul(dst_t, src_t),
            (false, true) => super::inverted_cmyk_to_rgb1(dst_t, src_t),
            (true, true) => super::inverted_cmyk_to_bgr1(dst_t, src_t),
        }
    }

    #[target_feature(enable = "avx2")]
    fn premul_u32_in_place<const SWAP_RB: bool, const OPAQUE_ALPHA: bool>(buf: &mut [u32]) {
        let (m_lo, m_hi, a_lo, a_hi) = premul_masks_256::<SWAP_RB>();
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);

        let (chunks, rem) = buf.as_chunks_mut::<8>();
        for c in chunks.iter_mut() {
            let out = premul_8px::<OPAQUE_ALPHA>(
                load_u32x8(c),
                m_lo,
                m_hi,
                a_lo,
                a_hi,
                c128,
                c257,
                alpha_mask,
            );
            store_u32x8(out, c);
        }

        let (c4, tail) = rem.as_chunks_mut::<4>();
        if !c4.is_empty() {
            let out = premul_4px::<OPAQUE_ALPHA>(
                load_u32x4(&c4[0]),
                _mm256_castsi256_si128(m_lo),
                _mm256_castsi256_si128(m_hi),
                _mm256_castsi256_si128(a_lo),
                _mm256_castsi256_si128(a_hi),
                _mm256_castsi256_si128(c128),
                _mm256_castsi256_si128(c257),
                _mm256_castsi256_si128(alpha_mask),
            );
            store_u32x4(out, &mut c4[0]);
        }

        match (SWAP_RB, OPAQUE_ALPHA) {
            (false, false) => super::rgba_to_rgba_premul_in_place(tail),
            (true, false) => super::rgba_to_bgra_premul_in_place(tail),
            (false, true) => super::inverted_cmyk_to_rgb1_in_place(tail),
            (true, true) => super::inverted_cmyk_to_bgr1_in_place(tail),
        }
    }

    #[target_feature(enable = "avx2")]
    fn premul_bytes<const SWAP_RB: bool, const OPAQUE_ALPHA: bool>(dst: &mut [u8], src: &[u8]) {
        let n_bytes = dst.len().min(src.len()) & !3;
        let (m_lo, m_hi, a_lo, a_hi) = premul_masks_256::<SWAP_RB>();
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);

        let (dst_c, dst_rem) = dst[..n_bytes].as_chunks_mut::<32>();
        let (src_c, src_rem) = src[..n_bytes].as_chunks::<32>();
        for (d, s) in dst_c.iter_mut().zip(src_c.iter()) {
            let out = premul_8px::<OPAQUE_ALPHA>(
                load_bytes32(s),
                m_lo,
                m_hi,
                a_lo,
                a_hi,
                c128,
                c257,
                alpha_mask,
            );
            store_bytes32(out, d);
        }

        let (dst16, dst_t) = dst_rem.as_chunks_mut::<16>();
        let (src16, src_t) = src_rem.as_chunks::<16>();
        if !dst16.is_empty() {
            let out = premul_4px::<OPAQUE_ALPHA>(
                load_bytes16(&src16[0]),
                _mm256_castsi256_si128(m_lo),
                _mm256_castsi256_si128(m_hi),
                _mm256_castsi256_si128(a_lo),
                _mm256_castsi256_si128(a_hi),
                _mm256_castsi256_si128(c128),
                _mm256_castsi256_si128(c257),
                _mm256_castsi256_si128(alpha_mask),
            );
            store_bytes16(out, &mut dst16[0]);
        }

        match (SWAP_RB, OPAQUE_ALPHA) {
            (false, false) => super::rgba_to_rgba_premul_bytes(dst_t, src_t),
            (true, false) => super::rgba_to_bgra_premul_bytes(dst_t, src_t),
            (false, true) => super::inverted_cmyk_to_rgb1_bytes(dst_t, src_t),
            (true, true) => super::inverted_cmyk_to_bgr1_bytes(dst_t, src_t),
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_rgba_premul(dst: &mut [u32], src: &[u32]) {
        premul_u32::<false, false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_rgba_premul_in_place(buf: &mut [u32]) {
        premul_u32_in_place::<false, false>(buf);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_rgba_premul_bytes(dst: &mut [u8], src: &[u8]) {
        premul_bytes::<false, false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_bgra_premul(dst: &mut [u32], src: &[u32]) {
        premul_u32::<true, false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_bgra_premul_in_place(buf: &mut [u32]) {
        premul_u32_in_place::<true, false>(buf);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_to_bgra_premul_bytes(dst: &mut [u8], src: &[u8]) {
        premul_bytes::<true, false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn inverted_cmyk_to_rgb1(dst: &mut [u32], src: &[u32]) {
        premul_u32::<false, true>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn inverted_cmyk_to_rgb1_in_place(buf: &mut [u32]) {
        premul_u32_in_place::<false, true>(buf);
    }

    #[target_feature(enable = "avx2")]
    pub fn inverted_cmyk_to_rgb1_bytes(dst: &mut [u8], src: &[u8]) {
        premul_bytes::<false, true>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn inverted_cmyk_to_bgr1(dst: &mut [u32], src: &[u32]) {
        premul_u32::<true, true>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn inverted_cmyk_to_bgr1_in_place(buf: &mut [u32]) {
        premul_u32_in_place::<true, true>(buf);
    }

    #[target_feature(enable = "avx2")]
    pub fn inverted_cmyk_to_bgr1_bytes(dst: &mut [u8], src: &[u8]) {
        premul_bytes::<true, true>(dst, src);
    }

    // --- Unpremul (8 px/iter AVX2 — upstream C++ is scalar on x86_64!) ---

    #[inline]
    #[target_feature(enable = "avx2")]
    #[allow(clippy::too_many_arguments)]
    fn unpremul_8px<const SWAP_RB: bool, const FAST: bool>(
        v: __m256i,
        mask_ff: __m256i,
        alpha_mask: __m256i,
        zero: __m256,
        one: __m256,
        half: __m256,
        f255: __m256,
        inv255: __m256,
    ) -> __m256i {
        let r_f = _mm256_cvtepi32_ps(_mm256_and_si256(v, mask_ff));
        let g_f = _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<8>(v), mask_ff));
        let b_f = _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<16>(v), mask_ff));
        let a_f = _mm256_cvtepi32_ps(_mm256_srli_epi32::<24>(v));

        let (r_out, g_out, b_out) = if FAST {
            let nz = _mm256_cmp_ps::<_CMP_NEQ_OQ>(a_f, zero);
            let recip = _mm256_and_ps(nz, _mm256_div_ps(f255, a_f));
            let ro = _mm256_cvttps_epi32(_mm256_min_ps(
                _mm256_add_ps(_mm256_mul_ps(r_f, recip), half),
                f255,
            ));
            let go = _mm256_cvttps_epi32(_mm256_min_ps(
                _mm256_add_ps(_mm256_mul_ps(g_f, recip), half),
                f255,
            ));
            let bo = _mm256_cvttps_epi32(_mm256_min_ps(
                _mm256_add_ps(_mm256_mul_ps(b_f, recip), half),
                f255,
            ));
            (ro, go, bo)
        } else {
            let norm_a = _mm256_mul_ps(a_f, inv255);
            let nz = _mm256_cmp_ps::<_CMP_NEQ_OQ>(norm_a, zero);
            let recip = _mm256_and_ps(nz, _mm256_div_ps(one, norm_a));
            let rn = _mm256_min_ps(
                _mm256_mul_ps(_mm256_mul_ps(_mm256_mul_ps(r_f, inv255), recip), f255),
                f255,
            );
            let gn = _mm256_min_ps(
                _mm256_mul_ps(_mm256_mul_ps(_mm256_mul_ps(g_f, inv255), recip), f255),
                f255,
            );
            let bn = _mm256_min_ps(
                _mm256_mul_ps(_mm256_mul_ps(_mm256_mul_ps(b_f, inv255), recip), f255),
                f255,
            );
            let ro = _mm256_cvttps_epi32(_mm256_round_ps::<
                { _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC },
            >(rn));
            let go = _mm256_cvttps_epi32(_mm256_round_ps::<
                { _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC },
            >(gn));
            let bo = _mm256_cvttps_epi32(_mm256_round_ps::<
                { _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC },
            >(bn));
            (ro, go, bo)
        };

        let (c00, c16) = if SWAP_RB {
            (b_out, r_out)
        } else {
            (r_out, b_out)
        };
        _mm256_or_si256(
            _mm256_or_si256(c00, _mm256_slli_epi32::<8>(g_out)),
            _mm256_or_si256(
                _mm256_slli_epi32::<16>(c16),
                _mm256_and_si256(v, alpha_mask),
            ),
        )
    }

    #[target_feature(enable = "avx2")]
    fn unpremul_u32<const SWAP_RB: bool, const FAST: bool>(dst: &mut [u32], src: &[u32]) {
        let n = dst.len().min(src.len());
        let mask_ff = _mm256_set1_epi32(0xFF);
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let zero = _mm256_setzero_ps();
        let one = _mm256_set1_ps(1.0_f32);
        let half = _mm256_set1_ps(0.5_f32);
        let f255 = _mm256_set1_ps(255.0_f32);
        let inv255 = _mm256_set1_ps(1.0_f32 / 255.0_f32);

        let (dst_c, dst_rem) = dst[..n].as_chunks_mut::<8>();
        let (src_c, src_rem) = src[..n].as_chunks::<8>();
        for (d, s) in dst_c.iter_mut().zip(src_c.iter()) {
            let out = unpremul_8px::<SWAP_RB, FAST>(
                load_u32x8(s),
                mask_ff,
                alpha_mask,
                zero,
                one,
                half,
                f255,
                inv255,
            );
            store_u32x8(out, d);
        }

        if SWAP_RB {
            super::rgba_premul_to_bgra(dst_rem, src_rem, FAST);
        } else {
            super::rgba_premul_to_rgba(dst_rem, src_rem, FAST);
        }
    }

    #[target_feature(enable = "avx2")]
    fn unpremul_u32_in_place<const SWAP_RB: bool, const FAST: bool>(buf: &mut [u32]) {
        let mask_ff = _mm256_set1_epi32(0xFF);
        let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let zero = _mm256_setzero_ps();
        let one = _mm256_set1_ps(1.0_f32);
        let half = _mm256_set1_ps(0.5_f32);
        let f255 = _mm256_set1_ps(255.0_f32);
        let inv255 = _mm256_set1_ps(1.0_f32 / 255.0_f32);

        let (chunks, rem) = buf.as_chunks_mut::<8>();
        for c in chunks.iter_mut() {
            let out = unpremul_8px::<SWAP_RB, FAST>(
                load_u32x8(c),
                mask_ff,
                alpha_mask,
                zero,
                one,
                half,
                f255,
                inv255,
            );
            store_u32x8(out, c);
        }

        if SWAP_RB {
            super::rgba_premul_to_bgra_in_place(rem, FAST);
        } else {
            super::rgba_premul_to_rgba_in_place(rem, FAST);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_premul_to_rgba(dst: &mut [u32], src: &[u32], fast_unpremul: bool) {
        if fast_unpremul {
            unpremul_u32::<false, true>(dst, src);
        } else {
            unpremul_u32::<false, false>(dst, src);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_premul_to_rgba_in_place(buf: &mut [u32], fast_unpremul: bool) {
        if fast_unpremul {
            unpremul_u32_in_place::<false, true>(buf);
        } else {
            unpremul_u32_in_place::<false, false>(buf);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_premul_to_bgra(dst: &mut [u32], src: &[u32], fast_unpremul: bool) {
        if fast_unpremul {
            unpremul_u32::<true, true>(dst, src);
        } else {
            unpremul_u32::<true, false>(dst, src);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn rgba_premul_to_bgra_in_place(buf: &mut [u32], fast_unpremul: bool) {
        if fast_unpremul {
            unpremul_u32_in_place::<true, true>(buf);
        } else {
            unpremul_u32_in_place::<true, false>(buf);
        }
    }

    // --- RGB24 -> RGB1 / BGR1 (16 px/iter AVX2 vpalignr, zero overread!) ---

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn rgb24_expand_masks<const SWAP_RB: bool>() -> (__m256i, __m256i) {
        if SWAP_RB {
            (
                _mm256_setr_epi8(
                    2, 1, 0, -1, 5, 4, 3, -1, 8, 7, 6, -1, 11, 10, 9, -1,
                    2, 1, 0, -1, 5, 4, 3, -1, 8, 7, 6, -1, 11, 10, 9, -1,
                ),
                _mm256_setr_epi8(
                    2, 1, 0, -1, 5, 4, 3, -1, 8, 7, 6, -1, 11, 10, 9, -1,
                    6, 5, 4, -1, 9, 8, 7, -1, 12, 11, 10, -1, 15, 14, 13, -1,
                ),
            )
        } else {
            (
                _mm256_setr_epi8(
                    0, 1, 2, -1, 3, 4, 5, -1, 6, 7, 8, -1, 9, 10, 11, -1,
                    0, 1, 2, -1, 3, 4, 5, -1, 6, 7, 8, -1, 9, 10, 11, -1,
                ),
                _mm256_setr_epi8(
                    0, 1, 2, -1, 3, 4, 5, -1, 6, 7, 8, -1, 9, 10, 11, -1,
                    4, 5, 6, -1, 7, 8, 9, -1, 10, 11, 12, -1, 13, 14, 15, -1,
                ),
            )
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    pub fn rgb24_expand_16px_zero_alpha(
        s: &[u8; 48],
        m0: __m256i,
        m1: __m256i,
    ) -> (__m256i, __m256i) {
        let (c, _) = s.as_chunks::<16>();
        let c0 = load_bytes16(&c[0]);
        let c1 = load_bytes16(&c[1]);
        let c2 = load_bytes16(&c[2]);
        let l1 = _mm_alignr_epi8::<12>(c1, c0);
        let l2 = _mm_alignr_epi8::<8>(c2, c1);
        let v0 = _mm256_set_m128i(l1, c0);
        let v1 = _mm256_set_m128i(c2, l2);
        (_mm256_shuffle_epi8(v0, m0), _mm256_shuffle_epi8(v1, m1))
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn rgb24_expand_16px(
        s: &[u8; 48],
        m0: __m256i,
        m1: __m256i,
        alpha: __m256i,
    ) -> (__m256i, __m256i) {
        let (o0, o1) = rgb24_expand_16px_zero_alpha(s, m0, m1);
        (_mm256_or_si256(o0, alpha), _mm256_or_si256(o1, alpha))
    }

    #[target_feature(enable = "avx2")]
    fn rgb_to_x1_u32<const SWAP_RB: bool>(dst: &mut [u32], src: &[u8]) {
        let n = dst.len().min(src.len() / 3);
        let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let (m0, m1) = rgb24_expand_masks::<SWAP_RB>();

        let (dst16, mut dst_rem) = dst[..n].as_chunks_mut::<16>();
        let (src48, mut src_rem) = src[..n * 3].as_chunks::<48>();
        for (d, s) in dst16.iter_mut().zip(src48.iter()) {
            let (o0, o1) = rgb24_expand_16px(s, m0, m1, alpha);
            let (d8, _) = d.as_chunks_mut::<8>();
            store_u32x8(o0, &mut d8[0]);
            store_u32x8(o1, &mut d8[1]);
        }

        // 4-pixel 128-bit tail while >= 6 pixels (18 >= 16 source bytes) remain.
        let m128 = _mm256_castsi256_si128(m0);
        let a128 = _mm256_castsi256_si128(alpha);
        while dst_rem.len() >= 6 {
            let (s16, _) = src_rem.as_chunks::<16>();
            let (d4, rest_d) = dst_rem.split_at_mut(4);
            let o = _mm_or_si128(_mm_shuffle_epi8(load_bytes16(&s16[0]), m128), a128);
            let (d4_arr, _) = d4.as_chunks_mut::<4>();
            store_u32x4(o, &mut d4_arr[0]);
            dst_rem = rest_d;
            src_rem = &src_rem[12..];
        }

        if SWAP_RB {
            super::rgb_to_bgr1(dst_rem, src_rem);
        } else {
            super::rgb_to_rgb1(dst_rem, src_rem);
        }
    }

    #[target_feature(enable = "avx2")]
    fn rgb_to_x1_bytes<const SWAP_RB: bool>(dst: &mut [u8], src: &[u8]) {
        let n = (dst.len() / 4).min(src.len() / 3);
        let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let (m0, m1) = rgb24_expand_masks::<SWAP_RB>();

        let (dst64, mut dst_rem) = dst[..n * 4].as_chunks_mut::<64>();
        let (src48, mut src_rem) = src[..n * 3].as_chunks::<48>();
        for (d, s) in dst64.iter_mut().zip(src48.iter()) {
            let (o0, o1) = rgb24_expand_16px(s, m0, m1, alpha);
            let (d32, _) = d.as_chunks_mut::<32>();
            store_bytes32(o0, &mut d32[0]);
            store_bytes32(o1, &mut d32[1]);
        }

        let m128 = _mm256_castsi256_si128(m0);
        let a128 = _mm256_castsi256_si128(alpha);
        while dst_rem.len() >= 24 {
            let (s16, _) = src_rem.as_chunks::<16>();
            let (d16, rest_d) = dst_rem.split_at_mut(16);
            let o = _mm_or_si128(_mm_shuffle_epi8(load_bytes16(&s16[0]), m128), a128);
            let (d16_arr, _) = d16.as_chunks_mut::<16>();
            store_bytes16(o, &mut d16_arr[0]);
            dst_rem = rest_d;
            src_rem = &src_rem[12..];
        }

        if SWAP_RB {
            super::rgb_to_bgr1_bytes(dst_rem, src_rem);
        } else {
            super::rgb_to_rgb1_bytes(dst_rem, src_rem);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn rgb_to_rgb1(dst: &mut [u32], src: &[u8]) {
        rgb_to_x1_u32::<false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgb_to_bgr1(dst: &mut [u32], src: &[u8]) {
        rgb_to_x1_u32::<true>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgb_to_rgb1_bytes(dst: &mut [u8], src: &[u8]) {
        rgb_to_x1_bytes::<false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn rgb_to_bgr1_bytes(dst: &mut [u8], src: &[u8]) {
        rgb_to_x1_bytes::<true>(dst, src);
    }

    // --- Gray8 -> RGB1 (16 px/iter AVX2 vbroadcasti128 + vpshufb, ZERO cross-lane permutes!) ---

    #[inline]
    #[target_feature(enable = "avx2")]
    fn gray_expand_masks_16px() -> (__m256i, __m256i) {
        (
            _mm256_setr_epi8(
                0, 0, 0, -1, 1, 1, 1, -1, 2, 2, 2, -1, 3, 3, 3, -1,
                4, 4, 4, -1, 5, 5, 5, -1, 6, 6, 6, -1, 7, 7, 7, -1,
            ),
            _mm256_setr_epi8(
                8, 8, 8, -1, 9, 9, 9, -1, 10, 10, 10, -1, 11, 11, 11, -1,
                12, 12, 12, -1, 13, 13, 13, -1, 14, 14, 14, -1, 15, 15, 15, -1,
            ),
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn gray_expand_16px_avx2(
        s: &[u8; 16],
        m0: __m256i,
        m1: __m256i,
        alpha: __m256i,
    ) -> (__m256i, __m256i) {
        let g = _mm256_broadcastsi128_si256(load_bytes16(s));
        (
            _mm256_or_si256(_mm256_shuffle_epi8(g, m0), alpha),
            _mm256_or_si256(_mm256_shuffle_epi8(g, m1), alpha),
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn gray_expand_8px(s: &[u8; 8]) -> __m256i {
        let g = _mm256_cvtepu8_epi32(_mm_cvtsi64_si128(i64::from_ne_bytes(*s)));
        let rgb = _mm256_mullo_epi32(g, _mm256_set1_epi32(0x0001_0101));
        _mm256_or_si256(rgb, _mm256_set1_epi32(0xFF00_0000u32 as i32))
    }

    #[target_feature(enable = "avx2")]
    pub fn gray_to_rgb1(dst: &mut [u32], src: &[u8]) {
        let n = dst.len().min(src.len());
        let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let (m0, m1) = gray_expand_masks_16px();

        let (dst16, mut dst_rem) = dst[..n].as_chunks_mut::<16>();
        let (src16, mut src_rem) = src[..n].as_chunks::<16>();
        for (d, s) in dst16.iter_mut().zip(src16.iter()) {
            let (o0, o1) = gray_expand_16px_avx2(s, m0, m1, alpha);
            let (d8, _) = d.as_chunks_mut::<8>();
            store_u32x8(o0, &mut d8[0]);
            store_u32x8(o1, &mut d8[1]);
        }

        if dst_rem.len() >= 8 {
            let (d8, rest_d) = dst_rem.split_at_mut(8);
            let (s8, rest_s) = src_rem.split_at(8);
            let (s8_arr, _) = s8.as_chunks::<8>();
            let (d8_arr, _) = d8.as_chunks_mut::<8>();
            store_u32x8(gray_expand_8px(&s8_arr[0]), &mut d8_arr[0]);
            dst_rem = rest_d;
            src_rem = rest_s;
        }

        super::gray_to_rgb1(dst_rem, src_rem);
    }

    #[target_feature(enable = "avx2")]
    pub fn gray_to_rgb1_bytes(dst: &mut [u8], src: &[u8]) {
        let n = (dst.len() / 4).min(src.len());
        let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let (m0, m1) = gray_expand_masks_16px();

        let (dst64, mut dst_rem) = dst[..n * 4].as_chunks_mut::<64>();
        let (src16, mut src_rem) = src[..n].as_chunks::<16>();
        for (d, s) in dst64.iter_mut().zip(src16.iter()) {
            let (o0, o1) = gray_expand_16px_avx2(s, m0, m1, alpha);
            let (d32, _) = d.as_chunks_mut::<32>();
            store_bytes32(o0, &mut d32[0]);
            store_bytes32(o1, &mut d32[1]);
        }

        if src_rem.len() >= 8 {
            let (d32, rest_d) = dst_rem.split_at_mut(32);
            let (s8, rest_s) = src_rem.split_at(8);
            let (s8_arr, _) = s8.as_chunks::<8>();
            let (d32_arr, _) = d32.as_chunks_mut::<32>();
            store_bytes32(gray_expand_8px(&s8_arr[0]), &mut d32_arr[0]);
            dst_rem = rest_d;
            src_rem = rest_s;
        }

        super::gray_to_rgb1_bytes(dst_rem, src_rem);
    }

    // --- GrayA -> RGBA / rgbA (16 px/iter AVX2 + 8 px 128-bit) ---

    #[inline]
    #[target_feature(enable = "avx2")]
    fn graya_expand_16px<const PREMUL: bool>(
        ga: __m256i,
        mask_00ff: __m256i,
        c128: __m256i,
        c257: __m256i,
    ) -> (__m256i, __m256i) {
        let (gg, ga_out) = if PREMUL {
            let g0 = _mm256_and_si256(ga, mask_00ff);
            let a0 = _mm256_srli_epi16::<8>(ga);
            let g_pm = scale_u16_256(g0, a0, c128, c257);
            (
                _mm256_or_si256(g_pm, _mm256_slli_epi16::<8>(g_pm)),
                _mm256_or_si256(g_pm, _mm256_slli_epi16::<8>(a0)),
            )
        } else {
            (
                _mm256_or_si256(_mm256_and_si256(ga, mask_00ff), _mm256_slli_epi16::<8>(ga)),
                ga,
            )
        };
        let lo = _mm256_unpacklo_epi16(gg, ga_out);
        let hi = _mm256_unpackhi_epi16(gg, ga_out);
        (
            _mm256_permute2x128_si256::<0x20>(lo, hi),
            _mm256_permute2x128_si256::<0x31>(lo, hi),
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn graya_expand_8px<const PREMUL: bool>(
        ga: __m128i,
        mask_00ff: __m128i,
        c128: __m128i,
        c257: __m128i,
    ) -> (__m128i, __m128i) {
        let (gg, ga_out) = if PREMUL {
            let g0 = _mm_and_si128(ga, mask_00ff);
            let a0 = _mm_srli_epi16::<8>(ga);
            let g_pm = scale_u16_128(g0, a0, c128, c257);
            (
                _mm_or_si128(g_pm, _mm_slli_epi16::<8>(g_pm)),
                _mm_or_si128(g_pm, _mm_slli_epi16::<8>(a0)),
            )
        } else {
            (
                _mm_or_si128(_mm_and_si128(ga, mask_00ff), _mm_slli_epi16::<8>(ga)),
                ga,
            )
        };
        (_mm_unpacklo_epi16(gg, ga_out), _mm_unpackhi_epi16(gg, ga_out))
    }

    #[target_feature(enable = "avx2")]
    fn graya_to_rgba_u32<const PREMUL: bool>(dst: &mut [u32], src: &[u8]) {
        let n = dst.len().min(src.len() / 2);
        let mask_00ff = _mm256_set1_epi16(0x00FF);
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);

        let (dst16, mut dst_rem) = dst[..n].as_chunks_mut::<16>();
        let (src32, mut src_rem) = src[..n * 2].as_chunks::<32>();
        for (d, s) in dst16.iter_mut().zip(src32.iter()) {
            let (o0, o1) = graya_expand_16px::<PREMUL>(load_bytes32(s), mask_00ff, c128, c257);
            let (d8, _) = d.as_chunks_mut::<8>();
            store_u32x8(o0, &mut d8[0]);
            store_u32x8(o1, &mut d8[1]);
        }

        if dst_rem.len() >= 8 {
            let (d8, rest_d) = dst_rem.split_at_mut(8);
            let (s16, rest_s) = src_rem.split_at(16);
            let (s16_arr, _) = s16.as_chunks::<16>();
            let (o0, o1) = graya_expand_8px::<PREMUL>(
                load_bytes16(&s16_arr[0]),
                _mm256_castsi256_si128(mask_00ff),
                _mm256_castsi256_si128(c128),
                _mm256_castsi256_si128(c257),
            );
            let (d4, _) = d8.as_chunks_mut::<4>();
            store_u32x4(o0, &mut d4[0]);
            store_u32x4(o1, &mut d4[1]);
            dst_rem = rest_d;
            src_rem = rest_s;
        }

        if PREMUL {
            super::graya_to_rgba_premul(dst_rem, src_rem);
        } else {
            super::graya_to_rgba(dst_rem, src_rem);
        }
    }

    #[target_feature(enable = "avx2")]
    fn graya_to_rgba_bytes_impl<const PREMUL: bool>(dst: &mut [u8], src: &[u8]) {
        let n = (dst.len() / 4).min(src.len() / 2);
        let mask_00ff = _mm256_set1_epi16(0x00FF);
        let c128 = _mm256_set1_epi16(128);
        let c257 = _mm256_set1_epi16(257);

        let (dst64, mut dst_rem) = dst[..n * 4].as_chunks_mut::<64>();
        let (src32, mut src_rem) = src[..n * 2].as_chunks::<32>();
        for (d, s) in dst64.iter_mut().zip(src32.iter()) {
            let (o0, o1) = graya_expand_16px::<PREMUL>(load_bytes32(s), mask_00ff, c128, c257);
            let (d32, _) = d.as_chunks_mut::<32>();
            store_bytes32(o0, &mut d32[0]);
            store_bytes32(o1, &mut d32[1]);
        }

        if src_rem.len() >= 16 {
            let (d32, rest_d) = dst_rem.split_at_mut(32);
            let (s16, rest_s) = src_rem.split_at(16);
            let (s16_arr, _) = s16.as_chunks::<16>();
            let (o0, o1) = graya_expand_8px::<PREMUL>(
                load_bytes16(&s16_arr[0]),
                _mm256_castsi256_si128(mask_00ff),
                _mm256_castsi256_si128(c128),
                _mm256_castsi256_si128(c257),
            );
            let (d16, _) = d32.as_chunks_mut::<16>();
            store_bytes16(o0, &mut d16[0]);
            store_bytes16(o1, &mut d16[1]);
            dst_rem = rest_d;
            src_rem = rest_s;
        }

        if PREMUL {
            super::graya_to_rgba_premul_bytes(dst_rem, src_rem);
        } else {
            super::graya_to_rgba_bytes(dst_rem, src_rem);
        }
    }

    #[target_feature(enable = "avx2")]
    pub fn graya_to_rgba(dst: &mut [u32], src: &[u8]) {
        graya_to_rgba_u32::<false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn graya_to_rgba_premul(dst: &mut [u32], src: &[u8]) {
        graya_to_rgba_u32::<true>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn graya_to_rgba_bytes(dst: &mut [u8], src: &[u8]) {
        graya_to_rgba_bytes_impl::<false>(dst, src);
    }

    #[target_feature(enable = "avx2")]
    pub fn graya_to_rgba_premul_bytes(dst: &mut [u8], src: &[u8]) {
        graya_to_rgba_bytes_impl::<true>(dst, src);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_and_premul() {
        let src = [0x80_10_20_FFu32, 0xFF_01_02_03u32];
        let mut dst = [0u32; 2];
        rgba_to_bgra(&mut dst, &src);
        assert_eq!(dst, [0x80_FF_20_10, 0xFF_03_02_01]);

        let mut inplace = src;
        rgba_to_bgra_in_place(&mut inplace);
        assert_eq!(inplace, dst);

        rgba_to_rgba_premul(&mut dst, &src);
        assert_eq!(dst[0], 0x80_08_10_80);
        assert_eq!(dst[1], 0xFF_01_02_03);

        let mut unp = [0u32; 2];
        rgba_premul_to_rgba(&mut unp, &dst, false);
        assert_eq!(unp[1], 0xFF_01_02_03);
        assert_eq!((unp[0] >> 24) & 0xFF, 0x80);
        assert_eq!(unp[0] & 0xFF, 0xFF);
    }

    #[test]
    fn rgb_gray_cmyk_swizzlers() {
        let rgb = [10u8, 20, 30, 40, 50, 60];
        let mut out = [0u32; 2];
        rgb_to_rgb1(&mut out, &rgb);
        assert_eq!(out, [0xFF_1E_14_0A, 0xFF_3C_32_28]);
        rgb_to_bgr1(&mut out, &rgb);
        assert_eq!(out, [0xFF_0A_14_1E, 0xFF_28_32_3C]);

        gray_to_rgb1(&mut out, &[0x42, 0xAB]);
        assert_eq!(out, [0xFF_42_42_42, 0xFF_AB_AB_AB]);

        graya_to_rgba(&mut out, &[0x80, 0x40, 0xFF, 0x00]);
        assert_eq!(out, [0x40_80_80_80, 0x00_FF_FF_FF]);

        graya_to_rgba_premul(&mut out, &[0xFF, 0x80, 0xFF, 0x00]);
        assert_eq!(out, [0x80_80_80_80, 0x00_00_00_00]);

        inverted_cmyk_to_rgb1(&mut out, &[0xFF_10_20_30, 0x00_FF_FF_FF]);
        assert_eq!(out, [0xFF_10_20_30, 0xFF_00_00_00]);
    }
}
