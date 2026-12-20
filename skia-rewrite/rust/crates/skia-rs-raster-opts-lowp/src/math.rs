//! Bit-exact `lowp` fixed-point (`u16`), Q15 (`i16`), float (`f32`), and pixel-format
//! conversion primitives matching `src/opts/SkRasterPipeline_opts.h` (`namespace lowp`).

use crate::ops::{GatherDesc, LOWP_N};

/// Fast division by 255 matching `lowp::div255` in `SkRasterPipeline_opts.h`.
///
/// Uses `(v + 255) >> 8` on non-NEON targets (x86_64/SSE2/AVX2/AVX-512/etc.),
/// and exact rounding on AArch64 NEON (`vrshrq_n_u16(vrsraq_n_u16(v, v, 8), 8)`).
#[inline(always)]
pub const fn div255(v: u16) -> u16 {
    #[cfg(target_arch = "aarch64")]
    {
        div255_accurate(v)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        v.wrapping_add(255) >> 8
    }
}

/// Exact rounded division by 255 matching `lowp::div255_accurate`:
/// `((v + 128) + ((v + 128) >> 8)) >> 8`, exact for all `v in 0..=65025`.
#[inline(always)]
pub const fn div255_accurate(v: u16) -> u16 {
    let v = v.wrapping_add(128);
    v.wrapping_add(v >> 8) >> 8
}

/// `255 - v` with 16-bit wrapping semantics matching `lowp::inv`.
#[inline(always)]
pub const fn inv(v: u16) -> u16 {
    255u16.wrapping_sub(v)
}

/// Convert a float in `[0, 1]` to `u16` in `[0, 255]` matching `lowp::from_float`
/// (fused multiply-add matching Clang AVX2/FMA `vfmadd` contraction).
#[inline(always)]
pub fn from_float(f: f32) -> u16 {
    f.mul_add(255.0f32, 0.5f32) as u16
}

/// Linear interpolation matching `lowp::lerp`: `div255(from * inv(t) + to * t)`.
#[inline(always)]
pub const fn lerp(from: u16, to: u16, t: u16) -> u16 {
    div255(from.wrapping_mul(inv(t)).wrapping_add(to.wrapping_mul(t)))
}

/// Q15 rounded multiply matching `lowp::scaled_mult`:
/// `(a * b + (1 << 14)) >> 15` (bit-exact with x86 `PMULHRSW` / `_mm256_mulhrs_epi16`).
#[inline(always)]
pub const fn scaled_mult(a: i16, b: i16) -> i16 {
    (((a as i32) * (b as i32) + (1 << 14)) >> 15) as i16
}

/// 16-lane Q15 rounded multiply using safe AVX2 `_mm256_mulhrs_epi16` (`VPMULHRSW`),
/// bit-exact with [`scaled_mult`] across all `i16` lane pairs.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
pub fn scaled_mult_16_avx2(a: &[i16; LOWP_N], b: &[i16; LOWP_N]) -> [i16; LOWP_N] {
    use core::arch::x86_64::{_mm256_extract_epi16, _mm256_mulhrs_epi16, _mm256_setr_epi16};
    let va = _mm256_setr_epi16(
        a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9], a[10], a[11], a[12], a[13],
        a[14], a[15],
    );
    let vb = _mm256_setr_epi16(
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13],
        b[14], b[15],
    );
    let vr = _mm256_mulhrs_epi16(va, vb);
    [
        _mm256_extract_epi16::<0>(vr) as i16,
        _mm256_extract_epi16::<1>(vr) as i16,
        _mm256_extract_epi16::<2>(vr) as i16,
        _mm256_extract_epi16::<3>(vr) as i16,
        _mm256_extract_epi16::<4>(vr) as i16,
        _mm256_extract_epi16::<5>(vr) as i16,
        _mm256_extract_epi16::<6>(vr) as i16,
        _mm256_extract_epi16::<7>(vr) as i16,
        _mm256_extract_epi16::<8>(vr) as i16,
        _mm256_extract_epi16::<9>(vr) as i16,
        _mm256_extract_epi16::<10>(vr) as i16,
        _mm256_extract_epi16::<11>(vr) as i16,
        _mm256_extract_epi16::<12>(vr) as i16,
        _mm256_extract_epi16::<13>(vr) as i16,
        _mm256_extract_epi16::<14>(vr) as i16,
        _mm256_extract_epi16::<15>(vr) as i16,
    ]
}

/// 32-lane Q15 rounded multiply using safe AVX-512BW `_mm512_mulhrs_epi16` (`VPMULHRSW`),
/// bit-exact with [`scaled_mult`] across all 32 `i16` lane pairs.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
#[inline]
pub fn scaled_mult_32_avx512(
    a0: &[i16; LOWP_N],
    a1: &[i16; LOWP_N],
    b0: &[i16; LOWP_N],
    b1: &[i16; LOWP_N],
) -> ([i16; LOWP_N], [i16; LOWP_N]) {
    use core::arch::x86_64::{
        _mm256_extract_epi16, _mm256_setr_epi16, _mm512_castsi256_si512, _mm512_castsi512_si256,
        _mm512_extracti64x4_epi64, _mm512_inserti64x4, _mm512_mulhrs_epi16,
    };
    let va_lo = _mm256_setr_epi16(
        a0[0], a0[1], a0[2], a0[3], a0[4], a0[5], a0[6], a0[7], a0[8], a0[9], a0[10], a0[11],
        a0[12], a0[13], a0[14], a0[15],
    );
    let va_hi = _mm256_setr_epi16(
        a1[0], a1[1], a1[2], a1[3], a1[4], a1[5], a1[6], a1[7], a1[8], a1[9], a1[10], a1[11],
        a1[12], a1[13], a1[14], a1[15],
    );
    let vb_lo = _mm256_setr_epi16(
        b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7], b0[8], b0[9], b0[10], b0[11],
        b0[12], b0[13], b0[14], b0[15],
    );
    let vb_hi = _mm256_setr_epi16(
        b1[0], b1[1], b1[2], b1[3], b1[4], b1[5], b1[6], b1[7], b1[8], b1[9], b1[10], b1[11],
        b1[12], b1[13], b1[14], b1[15],
    );
    let va = _mm512_inserti64x4::<1>(_mm512_castsi256_si512(va_lo), va_hi);
    let vb = _mm512_inserti64x4::<1>(_mm512_castsi256_si512(vb_lo), vb_hi);
    let vr = _mm512_mulhrs_epi16(va, vb);
    let r_lo = _mm512_castsi512_si256(vr);
    let r_hi = _mm512_extracti64x4_epi64::<1>(vr);
    let out0 = [
        _mm256_extract_epi16::<0>(r_lo) as i16,
        _mm256_extract_epi16::<1>(r_lo) as i16,
        _mm256_extract_epi16::<2>(r_lo) as i16,
        _mm256_extract_epi16::<3>(r_lo) as i16,
        _mm256_extract_epi16::<4>(r_lo) as i16,
        _mm256_extract_epi16::<5>(r_lo) as i16,
        _mm256_extract_epi16::<6>(r_lo) as i16,
        _mm256_extract_epi16::<7>(r_lo) as i16,
        _mm256_extract_epi16::<8>(r_lo) as i16,
        _mm256_extract_epi16::<9>(r_lo) as i16,
        _mm256_extract_epi16::<10>(r_lo) as i16,
        _mm256_extract_epi16::<11>(r_lo) as i16,
        _mm256_extract_epi16::<12>(r_lo) as i16,
        _mm256_extract_epi16::<13>(r_lo) as i16,
        _mm256_extract_epi16::<14>(r_lo) as i16,
        _mm256_extract_epi16::<15>(r_lo) as i16,
    ];
    let out1 = [
        _mm256_extract_epi16::<0>(r_hi) as i16,
        _mm256_extract_epi16::<1>(r_hi) as i16,
        _mm256_extract_epi16::<2>(r_hi) as i16,
        _mm256_extract_epi16::<3>(r_hi) as i16,
        _mm256_extract_epi16::<4>(r_hi) as i16,
        _mm256_extract_epi16::<5>(r_hi) as i16,
        _mm256_extract_epi16::<6>(r_hi) as i16,
        _mm256_extract_epi16::<7>(r_hi) as i16,
        _mm256_extract_epi16::<8>(r_hi) as i16,
        _mm256_extract_epi16::<9>(r_hi) as i16,
        _mm256_extract_epi16::<10>(r_hi) as i16,
        _mm256_extract_epi16::<11>(r_hi) as i16,
        _mm256_extract_epi16::<12>(r_hi) as i16,
        _mm256_extract_epi16::<13>(r_hi) as i16,
        _mm256_extract_epi16::<14>(r_hi) as i16,
        _mm256_extract_epi16::<15>(r_hi) as i16,
    ];
    (out0, out1)
}

/// 16-lane Q15 rounded multiply using safe AArch64 NEON `vqrdmulhq_s16`,
/// matching upstream `SkRasterPipeline_opts.h` NEON `scaled_mult`.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[inline]
pub fn scaled_mult_16_neon(a: &[i16; LOWP_N], b: &[i16; LOWP_N]) -> [i16; LOWP_N] {
    use core::arch::aarch64::{
        int16x8_t, vdupq_n_s16, vgetq_lane_s16, vqrdmulhq_s16, vsetq_lane_s16,
    };
    #[target_feature(enable = "neon")]
    #[inline]
    fn load_s16x8(s: &[i16]) -> int16x8_t {
        let v = vdupq_n_s16(s[0]);
        let v = vsetq_lane_s16::<1>(s[1], v);
        let v = vsetq_lane_s16::<2>(s[2], v);
        let v = vsetq_lane_s16::<3>(s[3], v);
        let v = vsetq_lane_s16::<4>(s[4], v);
        let v = vsetq_lane_s16::<5>(s[5], v);
        let v = vsetq_lane_s16::<6>(s[6], v);
        vsetq_lane_s16::<7>(s[7], v)
    }
    let r0 = vqrdmulhq_s16(load_s16x8(&a[0..8]), load_s16x8(&b[0..8]));
    let r1 = vqrdmulhq_s16(load_s16x8(&a[8..16]), load_s16x8(&b[8..16]));
    [
        vgetq_lane_s16::<0>(r0),
        vgetq_lane_s16::<1>(r0),
        vgetq_lane_s16::<2>(r0),
        vgetq_lane_s16::<3>(r0),
        vgetq_lane_s16::<4>(r0),
        vgetq_lane_s16::<5>(r0),
        vgetq_lane_s16::<6>(r0),
        vgetq_lane_s16::<7>(r0),
        vgetq_lane_s16::<0>(r1),
        vgetq_lane_s16::<1>(r1),
        vgetq_lane_s16::<2>(r1),
        vgetq_lane_s16::<3>(r1),
        vgetq_lane_s16::<4>(r1),
        vgetq_lane_s16::<5>(r1),
        vgetq_lane_s16::<6>(r1),
        vgetq_lane_s16::<7>(r1),
    ]
}

/// 16-lane exact `div255` using safe AArch64 NEON `vrshrq_n_u16(vrsraq_n_u16(v, v, 8), 8)`,
/// bit-exact with upstream NEON `lowp::div255` and `div255_accurate`.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[inline]
pub fn div255_16_neon(v: &[u16; LOWP_N]) -> [u16; LOWP_N] {
    use core::arch::aarch64::{
        uint16x8_t, vdupq_n_u16, vgetq_lane_u16, vrshrq_n_u16, vrsraq_n_u16, vsetq_lane_u16,
    };
    #[target_feature(enable = "neon")]
    #[inline]
    fn load_u16x8(s: &[u16]) -> uint16x8_t {
        let v = vdupq_n_u16(s[0]);
        let v = vsetq_lane_u16::<1>(s[1], v);
        let v = vsetq_lane_u16::<2>(s[2], v);
        let v = vsetq_lane_u16::<3>(s[3], v);
        let v = vsetq_lane_u16::<4>(s[4], v);
        let v = vsetq_lane_u16::<5>(s[5], v);
        let v = vsetq_lane_u16::<6>(s[6], v);
        vsetq_lane_u16::<7>(s[7], v)
    }
    let v0 = load_u16x8(&v[0..8]);
    let v1 = load_u16x8(&v[8..16]);
    let r0 = vrshrq_n_u16::<8>(vrsraq_n_u16::<8>(v0, v0));
    let r1 = vrshrq_n_u16::<8>(vrsraq_n_u16::<8>(v1, v1));
    [
        vgetq_lane_u16::<0>(r0),
        vgetq_lane_u16::<1>(r0),
        vgetq_lane_u16::<2>(r0),
        vgetq_lane_u16::<3>(r0),
        vgetq_lane_u16::<4>(r0),
        vgetq_lane_u16::<5>(r0),
        vgetq_lane_u16::<6>(r0),
        vgetq_lane_u16::<7>(r0),
        vgetq_lane_u16::<0>(r1),
        vgetq_lane_u16::<1>(r1),
        vgetq_lane_u16::<2>(r1),
        vgetq_lane_u16::<3>(r1),
        vgetq_lane_u16::<4>(r1),
        vgetq_lane_u16::<5>(r1),
        vgetq_lane_u16::<6>(r1),
        vgetq_lane_u16::<7>(r1),
    ]
}

/// 16-lane precise reciprocal using safe AArch64 NEON `vrecpeq_f32` + 2 Newton-Raphson
/// `vrecpsq_f32` steps, matching upstream NEON `rcp_precise` bit-for-bit.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[inline]
pub fn rcp_precise_16_neon(z: &[f32; LOWP_N]) -> [f32; LOWP_N] {
    use core::arch::aarch64::{
        vdupq_n_f32, vgetq_lane_f32, vmulq_f32, vrecpeq_f32, vrecpsq_f32, vsetq_lane_f32,
    };
    let mut out = [0.0f32; LOWP_N];
    for c in 0..4 {
        let base = c * 4;
        let v = vdupq_n_f32(z[base]);
        let v = vsetq_lane_f32::<1>(z[base + 1], v);
        let v = vsetq_lane_f32::<2>(z[base + 2], v);
        let v = vsetq_lane_f32::<3>(z[base + 3], v);
        let e0 = vrecpeq_f32(v);
        let e1 = vmulq_f32(vrecpsq_f32(v, e0), e0);
        let r = vmulq_f32(vrecpsq_f32(v, e1), e1);
        out[base] = vgetq_lane_f32::<0>(r);
        out[base + 1] = vgetq_lane_f32::<1>(r);
        out[base + 2] = vgetq_lane_f32::<2>(r);
        out[base + 3] = vgetq_lane_f32::<3>(r);
    }
    out
}

/// Signed-to-unsigned wrapping addition matching `lowp::constrained_add`.
#[inline(always)]
pub const fn constrained_add(a: i16, b: u16) -> u16 {
    b.wrapping_add(a as u16)
}

/// `min(x, y)` matching `lowp::min(F, F) = if_then_else(x < y, x, y)`.
#[inline(always)]
pub fn min_f(x: f32, y: f32) -> f32 {
    if x < y {
        x
    } else {
        y
    }
}

/// `max(x, y)` matching `lowp::max(F, F) = if_then_else(x < y, y, x)`.
#[inline(always)]
pub fn max_f(x: f32, y: f32) -> f32 {
    if x < y {
        y
    } else {
        x
    }
}

/// Clamp `v` to `[0.0, 1.0]` matching `lowp::clamp_01_`: `min(max(0, v), 1)`.
/// Maps `NaN` to `0.0`.
#[inline(always)]
pub fn clamp_01_f(v: f32) -> f32 {
    min_f(max_f(0.0f32, v), 1.0f32)
}

/// Bitwise float absolute value matching `lowp::abs_`.
#[inline(always)]
pub fn abs_f(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff)
}

/// Multiply-add matching `lowp::mad(f, m, a)` (fused multiply-add matching
/// Clang AVX2/FMA `vfmadd` contraction in `SkOpts_ml3.cpp`).
#[inline(always)]
pub fn mad(f: f32, m: f32, a: f32) -> f32 {
    f.mul_add(m, a)
}

/// Reinterpret two `[u16; 16]` registers as one `[f32; 16]` register (`lowp::join<F>`).
#[inline(always)]
pub fn join_f32(lo: &[u16; LOWP_N], hi: &[u16; LOWP_N]) -> [f32; LOWP_N] {
    let mut out = [0.0f32; LOWP_N];
    let mut i = 0;
    while i < 8 {
        let b0 = lo[2 * i].to_ne_bytes();
        let b1 = lo[2 * i + 1].to_ne_bytes();
        out[i] = f32::from_ne_bytes([b0[0], b0[1], b1[0], b1[1]]);

        let c0 = hi[2 * i].to_ne_bytes();
        let c1 = hi[2 * i + 1].to_ne_bytes();
        out[8 + i] = f32::from_ne_bytes([c0[0], c0[1], c1[0], c1[1]]);
        i += 1;
    }
    out
}

/// Reinterpret one `[f32; 16]` register back into two `[u16; 16]` registers (`lowp::split`).
#[inline(always)]
pub fn split_f32(v: &[f32; LOWP_N], lo: &mut [u16; LOWP_N], hi: &mut [u16; LOWP_N]) {
    let mut i = 0;
    while i < 8 {
        let b = v[i].to_ne_bytes();
        lo[2 * i] = u16::from_ne_bytes([b[0], b[1]]);
        lo[2 * i + 1] = u16::from_ne_bytes([b[2], b[3]]);

        let c = v[8 + i].to_ne_bytes();
        hi[2 * i] = u16::from_ne_bytes([c[0], c[1]]);
        hi[2 * i + 1] = u16::from_ne_bytes([c[2], c[3]]);
        i += 1;
    }
}

/// Unpack 16 packed `RGBA_8888` (`0xAABBGGRR`) pixels into `(r, g, b, a)` `[u16; 16]`.
#[inline(always)]
pub fn from_8888(
    rgba: &[u32; LOWP_N],
    r: &mut [u16; LOWP_N],
    g: &mut [u16; LOWP_N],
    b: &mut [u16; LOWP_N],
    a: &mut [u16; LOWP_N],
) {
    for i in 0..LOWP_N {
        let px = rgba[i];
        r[i] = (px & 0xFF) as u16;
        g[i] = ((px >> 8) & 0xFF) as u16;
        b[i] = ((px >> 16) & 0xFF) as u16;
        a[i] = (px >> 24) as u16;
    }
}

/// Pack `(r, g, b, a)` `[u16; 16]` (clamped to `255`) into `RGBA_8888` (`0xAABBGGRR`).
#[inline(always)]
pub fn to_8888(
    r: &[u16; LOWP_N],
    g: &[u16; LOWP_N],
    b: &[u16; LOWP_N],
    a: &[u16; LOWP_N],
    out: &mut [u32; LOWP_N],
) {
    for i in 0..LOWP_N {
        let rv = r[i].min(255) as u32;
        let gv = g[i].min(255) as u32;
        let bv = b[i].min(255) as u32;
        let av = a[i].min(255) as u32;
        out[i] = rv | (gv << 8) | (bv << 16) | (av << 24);
    }
}

/// Unpack 16 `RGB_565` pixels (`15|rrrrr gggggg bbbbb|0`) into `(r, g, b)`.
#[inline(always)]
pub fn from_565(
    rgb: &[u16; LOWP_N],
    r: &mut [u16; LOWP_N],
    g: &mut [u16; LOWP_N],
    b: &mut [u16; LOWP_N],
) {
    for i in 0..LOWP_N {
        let px = rgb[i];
        let r5 = (px >> 11) & 31;
        let g6 = (px >> 5) & 63;
        let b5 = px & 31;
        r[i] = (r5 << 3) | (r5 >> 2);
        g[i] = (g6 << 2) | (g6 >> 4);
        b[i] = (b5 << 3) | (b5 >> 2);
    }
}

/// Pack `(r, g, b)` into `RGB_565` matching `lowp::store_565_` exact integer rounding.
#[inline(always)]
pub fn to_565(
    r: &[u16; LOWP_N],
    g: &[u16; LOWP_N],
    b: &[u16; LOWP_N],
    out: &mut [u16; LOWP_N],
) {
    for i in 0..LOWP_N {
        let rv = r[i].min(255);
        let gv = g[i].min(255);
        let bv = b[i].min(255);
        let r5 = (rv * 9 + 36) / 74;
        let g6 = (gv * 21 + 42) / 85;
        let b5 = (bv * 9 + 36) / 74;
        out[i] = (r5 << 11) | (g6 << 5) | b5;
    }
}

/// Unpack 16 `ARGB_4444` pixels (`15|rrrr gggg bbbb aaaa|0`) into `(r, g, b, a)`.
#[inline(always)]
pub fn from_4444(
    rgba: &[u16; LOWP_N],
    r: &mut [u16; LOWP_N],
    g: &mut [u16; LOWP_N],
    b: &mut [u16; LOWP_N],
    a: &mut [u16; LOWP_N],
) {
    for i in 0..LOWP_N {
        let px = rgba[i];
        let r4 = (px >> 12) & 15;
        let g4 = (px >> 8) & 15;
        let b4 = (px >> 4) & 15;
        let a4 = px & 15;
        r[i] = (r4 << 4) | r4;
        g[i] = (g4 << 4) | g4;
        b[i] = (b4 << 4) | b4;
        a[i] = (a4 << 4) | a4;
    }
}

/// Pack `(r, g, b, a)` into `ARGB_4444` matching `lowp::store_4444_`.
#[inline(always)]
pub fn to_4444(
    r: &[u16; LOWP_N],
    g: &[u16; LOWP_N],
    b: &[u16; LOWP_N],
    a: &[u16; LOWP_N],
    out: &mut [u16; LOWP_N],
) {
    for i in 0..LOWP_N {
        let r4 = (r[i].min(255) + 8) / 17;
        let g4 = (g[i].min(255) + 8) / 17;
        let b4 = (b[i].min(255) + 8) / 17;
        let a4 = (a[i].min(255) + 8) / 17;
        out[i] = (r4 << 12) | (g4 << 8) | (b4 << 4) | a4;
    }
}

/// Unpack 16 `RG_88` pixels (`15|gggggggg rrrrrrrr|0`) into `(r, g)`.
#[inline(always)]
pub fn from_88(rg: &[u16; LOWP_N], r: &mut [u16; LOWP_N], g: &mut [u16; LOWP_N]) {
    for i in 0..LOWP_N {
        let px = rg[i];
        r[i] = px & 0xFF;
        g[i] = px >> 8;
    }
}

/// Pack `(r, g)` into `RG_88` matching `lowp::store_88_`.
#[inline(always)]
pub fn to_88(r: &[u16; LOWP_N], g: &[u16; LOWP_N], out: &mut [u16; LOWP_N]) {
    for i in 0..LOWP_N {
        out[i] = r[i].min(255) | (g[i].min(255) << 8);
    }
}

/// Derive alpha coverage from RGB coverage (`lowp::alpha_coverage_from_rgb_coverage`).
#[inline(always)]
pub const fn alpha_coverage_from_rgb_coverage(a: u16, da: u16, cr: u16, cg: u16, cb: u16) -> u16 {
    if a < da {
        let m = if cg < cb { cg } else { cb };
        if cr < m {
            cr
        } else {
            m
        }
    } else {
        let m = if cg > cb { cg } else { cb };
        if cr > m {
            cr
        } else {
            m
        }
    }
}

/// Round floating-point gradient `(R, G, B, A)` to `u16` matching `lowp::round_F_to_U16`.
#[inline(always)]
pub fn round_f_to_u16(
    rf: &[f32; LOWP_N],
    gf: &[f32; LOWP_N],
    bf: &[f32; LOWP_N],
    af: &[f32; LOWP_N],
    r: &mut [u16; LOWP_N],
    g: &mut [u16; LOWP_N],
    b: &mut [u16; LOWP_N],
    a: &mut [u16; LOWP_N],
) {
    for i in 0..LOWP_N {
        r[i] = from_float(clamp_01_f(rf[i]));
        g[i] = from_float(clamp_01_f(gf[i]));
        b[i] = from_float(clamp_01_f(bf[i]));
        // Upstream assumes alpha is already in [0, 1].
        a[i] = from_float(af[i]);
    }
}

/// Compute clamped linear texel indices for `gather_*` matching `lowp::ix_and_ptr`.
#[inline(always)]
pub fn compute_gather_indices(
    desc: &GatherDesc,
    x: &[f32; LOWP_N],
    y: &[f32; LOWP_N],
    count: usize,
) -> [u32; LOWP_N] {
    let z = f32::MIN_POSITIVE;
    let w = if desc.width > z {
        f32::from_bits(desc.width.to_bits().wrapping_sub(1))
    } else {
        z
    };
    let h = if desc.height > z {
        f32::from_bits(desc.height.to_bits().wrapping_sub(1))
    } else {
        z
    };
    let round_down = u32::from(desc.round_down_at_integer);
    let stride = desc.stride as u32;

    let mut ix = [0u32; LOWP_N];
    for i in 0..count {
        let cx = min_f(max_f(z, x[i]), w);
        let cy = min_f(max_f(z, y[i]), h);
        let rx = f32::from_bits(cx.to_bits().wrapping_sub(round_down));
        let ry = f32::from_bits(cy.to_bits().wrapping_sub(round_down));
        let tx = (rx as i32) as u32;
        let ty = (ry as i32) as u32;
        ix[i] = ty.wrapping_mul(stride).wrapping_add(tx);
    }
    ix
}
