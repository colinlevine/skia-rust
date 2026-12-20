//! Safe AVX2 8-wide SIMD execution backend for `skia-rs-skcms` transforms.
//!
//! Processes pixels in L1-resident blocks of up to `BLOCK_VECS * 8 = 64` pixels
//! using safe `core::arch::x86_64` AVX2 value intrinsics inside
//! `#[target_feature(enable = "avx2")]` functions (`#![forbid(unsafe_code)]`).
//!
//! Every stage preserves exact IEEE-754 operation order, rounding, NaN handling,
//! and bit-level parity with scalar `crate::transform::transform`.

use core::arch::x86_64::*;

use crate::math::{f32_from_half, half_from_f32};
use crate::transfer::{CurveRef, TransferFunction};
use crate::transform::{
    build_program, eval_clut, table_lookup, AlphaFormat, ClutData, LoadOp, PixelBuffers,
    PixelFormat, ProfileRef, StoreOp, WorkOp,
};

const LANES: usize = 8;
const BLOCK_VECS: usize = 8;
const BLOCK_PIXELS: usize = BLOCK_VECS * LANES;

// ============================================================================
// Safe AVX2 vector marshaling and math primitives
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn load_u32x8_from_bytes(src: &[u8; 32]) -> __m256i {
    let q0 = i64::from_ne_bytes([src[0], src[1], src[2], src[3], src[4], src[5], src[6], src[7]]);
    let q1 = i64::from_ne_bytes([
        src[8], src[9], src[10], src[11], src[12], src[13], src[14], src[15],
    ]);
    let q2 = i64::from_ne_bytes([
        src[16], src[17], src[18], src[19], src[20], src[21], src[22], src[23],
    ]);
    let q3 = i64::from_ne_bytes([
        src[24], src[25], src[26], src[27], src[28], src[29], src[30], src[31],
    ]);
    _mm256_setr_epi64x(q0, q1, q2, q3)
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_u32x8_to_bytes(v: __m256i, dst: &mut [u8; 32]) {
    let lo = _mm256_castsi256_si128(v);
    let hi = _mm256_extracti128_si256::<1>(v);
    let b0 = _mm_extract_epi64::<0>(lo).to_ne_bytes();
    let b1 = _mm_extract_epi64::<1>(lo).to_ne_bytes();
    let b2 = _mm_extract_epi64::<0>(hi).to_ne_bytes();
    let b3 = _mm_extract_epi64::<1>(hi).to_ne_bytes();
    dst[0..8].copy_from_slice(&b0);
    dst[8..16].copy_from_slice(&b1);
    dst[16..24].copy_from_slice(&b2);
    dst[24..32].copy_from_slice(&b3);
}

#[inline]
#[target_feature(enable = "avx2")]
fn load_m128i_from_bytes(src: &[u8; 16]) -> __m128i {
    let q0 = i64::from_ne_bytes([src[0], src[1], src[2], src[3], src[4], src[5], src[6], src[7]]);
    let q1 = i64::from_ne_bytes([
        src[8], src[9], src[10], src[11], src[12], src[13], src[14], src[15],
    ]);
    _mm_set_epi64x(q1, q0)
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_m128i_to_bytes(v: __m128i, dst: &mut [u8; 16]) {
    let b0 = _mm_extract_epi64::<0>(v).to_ne_bytes();
    let b1 = _mm_extract_epi64::<1>(v).to_ne_bytes();
    dst[0..8].copy_from_slice(&b0);
    dst[8..16].copy_from_slice(&b1);
}

#[inline]
#[target_feature(enable = "avx2")]
fn pack_u32x8_to_u16x8(v: __m256i) -> __m128i {
    let p = _mm256_packus_epi32(v, v);
    let lo = _mm256_castsi256_si128(p);
    let hi = _mm256_extracti128_si256::<1>(p);
    _mm_unpacklo_epi64(lo, hi)
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_u32x8_as_u8x8(v: __m256i, dst: &mut [u8; 8]) {
    let p16 = pack_u32x8_to_u16x8(v);
    let p8 = _mm_packus_epi16(p16, p16);
    let q = _mm_extract_epi64::<0>(p8).to_ne_bytes();
    dst.copy_from_slice(&q);
}

#[inline]
#[target_feature(enable = "avx2")]
fn load_f32x8_from_bytes(src: &[u8; 32]) -> __m256 {
    _mm256_castsi256_ps(load_u32x8_from_bytes(src))
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_f32x8_to_bytes(v: __m256, dst: &mut [u8; 32]) {
    store_u32x8_to_bytes(_mm256_castps_si256(v), dst);
}

#[inline]
#[target_feature(enable = "avx2")]
fn unpack_i32x8(v: __m256i) -> [u32; 8] {
    let lo = _mm256_castsi256_si128(v);
    let hi = _mm256_extracti128_si256::<1>(v);
    [
        _mm_extract_epi32::<0>(lo) as u32,
        _mm_extract_epi32::<1>(lo) as u32,
        _mm_extract_epi32::<2>(lo) as u32,
        _mm_extract_epi32::<3>(lo) as u32,
        _mm_extract_epi32::<0>(hi) as u32,
        _mm_extract_epi32::<1>(hi) as u32,
        _mm_extract_epi32::<2>(hi) as u32,
        _mm_extract_epi32::<3>(hi) as u32,
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
fn unpack_f32x8(v: __m256) -> [f32; 8] {
    let w = unpack_i32x8(_mm256_castps_si256(v));
    [
        f32::from_bits(w[0]),
        f32::from_bits(w[1]),
        f32::from_bits(w[2]),
        f32::from_bits(w[3]),
        f32::from_bits(w[4]),
        f32::from_bits(w[5]),
        f32::from_bits(w[6]),
        f32::from_bits(w[7]),
    ]
}

#[inline]
#[target_feature(enable = "avx2")]
fn pack_f32x8(a: [f32; 8]) -> __m256 {
    _mm256_setr_ps(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7])
}

#[inline]
#[target_feature(enable = "avx2")]
fn strip_sign_avx2(x: __m256) -> (__m256, __m256) {
    let sign_mask = _mm256_set1_ps(f32::from_bits(0x8000_0000));
    let sign = _mm256_and_ps(x, sign_mask);
    (_mm256_xor_ps(x, sign), sign)
}

#[inline]
#[target_feature(enable = "avx2")]
fn apply_sign_avx2(x: __m256, sign: __m256) -> __m256 {
    _mm256_or_ps(sign, x)
}

/// Bit-exact 8-wide match for `crate::math::log2f_`.
#[inline]
#[target_feature(enable = "avx2")]
fn approx_log2_avx2(x: __m256) -> __m256 {
    let bits = _mm256_castps_si256(x);
    let e = _mm256_mul_ps(
        _mm256_cvtepi32_ps(bits),
        _mm256_set1_ps(1.0f32 / (1u32 << 23) as f32),
    );
    let m_bits = _mm256_or_si256(
        _mm256_and_si256(bits, _mm256_set1_epi32(0x007f_ffff)),
        _mm256_set1_epi32(0x3f00_0000),
    );
    let m = _mm256_castsi256_ps(m_bits);

    let t0 = _mm256_sub_ps(e, _mm256_set1_ps(124.225514990f32));
    let t1 = _mm256_sub_ps(t0, _mm256_mul_ps(_mm256_set1_ps(1.498030302f32), m));
    let denom = _mm256_add_ps(_mm256_set1_ps(0.3520887068f32), m);
    _mm256_sub_ps(t1, _mm256_div_ps(_mm256_set1_ps(1.725879990f32), denom))
}

/// Bit-exact 8-wide match for `crate::math::logf_`.
#[inline]
#[target_feature(enable = "avx2")]
fn approx_log_avx2(x: __m256) -> __m256 {
    _mm256_mul_ps(_mm256_set1_ps(0.69314718f32), approx_log2_avx2(x))
}

/// Bit-exact 8-wide match for `crate::math::approx_exp2`.
#[inline]
#[target_feature(enable = "avx2")]
fn approx_exp2_avx2(x: __m256) -> __m256 {
    let fract = _mm256_sub_ps(x, _mm256_floor_ps(x));
    let t0 = _mm256_add_ps(x, _mm256_set1_ps(121.274057500f32));
    let t1 = _mm256_sub_ps(t0, _mm256_mul_ps(_mm256_set1_ps(1.490129070f32), fract));
    let denom = _mm256_sub_ps(_mm256_set1_ps(4.84252568f32), fract);
    let t2 = _mm256_add_ps(t1, _mm256_div_ps(_mm256_set1_ps(27.728023300f32), denom));
    let fbits = _mm256_mul_ps(_mm256_set1_ps((1u32 << 23) as f32), t2);
    // `vmaxps(fbits, 0.0)` returns `0.0` on NaN (matching Rust `NaN as i32 == 0`),
    // and clamps negatives to `0.0`; `vminps(..., F_INF_BITS)` clamps overflow to `+Inf` bits.
    let clamped = _mm256_min_ps(
        _mm256_max_ps(fbits, _mm256_setzero_ps()),
        _mm256_set1_ps(0x7f80_0000u32 as f32),
    );
    _mm256_castsi256_ps(_mm256_cvttps_epi32(clamped))
}

/// Bit-exact 8-wide match for `crate::math::approx_pow`.
#[inline]
#[target_feature(enable = "avx2")]
fn approx_pow_avx2(x: __m256, y: __m256) -> __m256 {
    let zero = _mm256_setzero_ps();
    let one = _mm256_set1_ps(1.0f32);
    let pow_val = approx_exp2_avx2(_mm256_mul_ps(approx_log2_avx2(x), y));
    let is_0_or_1 = _mm256_or_ps(
        _mm256_cmp_ps::<_CMP_EQ_OQ>(x, zero),
        _mm256_cmp_ps::<_CMP_EQ_OQ>(x, one),
    );
    _mm256_blendv_ps(pow_val, x, is_0_or_1)
}

/// Bit-exact 8-wide match for `crate::math::approx_exp`.
#[inline]
#[target_feature(enable = "avx2")]
fn approx_exp_avx2(x: __m256) -> __m256 {
    const LOG2_E: f32 = 1.4426950408889634074f32;
    approx_exp2_avx2(_mm256_mul_ps(_mm256_set1_ps(LOG2_E), x))
}

/// Bit-exact 8-wide match for `max_f(0.0, min_f(x, 1.0))`.
#[inline]
#[target_feature(enable = "avx2")]
fn clamp_01_avx2(x: __m256, zero: __m256, one: __m256) -> __m256 {
    // `_mm256_min_ps(one, x)` == `if x > 1.0 { 1.0 } else { x }` (NaN -> NaN).
    // `_mm256_max_ps(t, zero)` == `if t > 0.0 { t } else { 0.0 }` (NaN -> 0.0).
    _mm256_max_ps(_mm256_min_ps(one, x), zero)
}

/// Bit-exact 8-wide match for `to_fixed(f)` = `((f + 0.5) as i32) as u32`
/// when `f` is non-negative and in fixed-point range.
#[inline]
#[target_feature(enable = "avx2")]
fn to_fixed_avx2(f: __m256) -> __m256i {
    _mm256_cvttps_epi32(_mm256_add_ps(f, _mm256_set1_ps(0.5f32)))
}

#[inline]
#[target_feature(enable = "avx2")]
fn apply_gamma_avx2(g: __m256, x: __m256) -> __m256 {
    let (x_abs, sign) = strip_sign_avx2(x);
    apply_sign_avx2(approx_pow_avx2(x_abs, g), sign)
}

#[inline]
#[target_feature(enable = "avx2")]
fn apply_tf_avx2(tf: &TransferFunction, x: __m256) -> __m256 {
    let (x_abs, sign) = strip_sign_avx2(x);
    let lin = _mm256_add_ps(
        _mm256_mul_ps(_mm256_set1_ps(tf.c), x_abs),
        _mm256_set1_ps(tf.f),
    );
    let base = _mm256_add_ps(
        _mm256_mul_ps(_mm256_set1_ps(tf.a), x_abs),
        _mm256_set1_ps(tf.b),
    );
    let nonlin = _mm256_add_ps(
        approx_pow_avx2(base, _mm256_set1_ps(tf.g)),
        _mm256_set1_ps(tf.e),
    );
    let is_lin = _mm256_cmp_ps::<_CMP_LT_OQ>(x_abs, _mm256_set1_ps(tf.d));
    apply_sign_avx2(_mm256_blendv_ps(nonlin, lin, is_lin), sign)
}

#[inline]
#[target_feature(enable = "avx2")]
fn apply_pq_avx2(tf: &TransferFunction, x: __m256) -> __m256 {
    let (x_abs, sign) = strip_sign_avx2(x);
    let xc = approx_pow_avx2(x_abs, _mm256_set1_ps(tf.c));
    let num_raw = _mm256_add_ps(
        _mm256_set1_ps(tf.a),
        _mm256_mul_ps(_mm256_set1_ps(tf.b), xc),
    );
    // Exact `max_f(num_raw, 0.0)`: `if num_raw < 0.0 { 0.0 } else { num_raw }` -> `vmaxps(0.0, num_raw)`.
    let num = _mm256_max_ps(_mm256_setzero_ps(), num_raw);
    let den = _mm256_add_ps(
        _mm256_set1_ps(tf.d),
        _mm256_mul_ps(_mm256_set1_ps(tf.e), xc),
    );
    let v = approx_pow_avx2(_mm256_div_ps(num, den), _mm256_set1_ps(tf.f));
    apply_sign_avx2(v, sign)
}

#[inline]
#[target_feature(enable = "avx2")]
fn apply_hlg_avx2(tf: &TransferFunction, x: __m256) -> __m256 {
    let r_param = _mm256_set1_ps(tf.a);
    let g_param = _mm256_set1_ps(tf.b);
    let a_param = _mm256_set1_ps(tf.c);
    let b_param = _mm256_set1_ps(tf.d);
    let c_param = _mm256_set1_ps(tf.e);
    let k_param = _mm256_set1_ps(tf.f + 1.0f32);
    let (x_abs, sign) = strip_sign_avx2(x);
    let xr = _mm256_mul_ps(x_abs, r_param);
    let low = approx_pow_avx2(xr, g_param);
    let high = _mm256_add_ps(
        approx_exp_avx2(_mm256_mul_ps(_mm256_sub_ps(x_abs, c_param), a_param)),
        b_param,
    );
    let is_low = _mm256_cmp_ps::<_CMP_LE_OQ>(xr, _mm256_set1_ps(1.0f32));
    let v = _mm256_blendv_ps(high, low, is_low);
    _mm256_mul_ps(k_param, apply_sign_avx2(v, sign))
}

#[inline]
#[target_feature(enable = "avx2")]
fn apply_hlginv_avx2(tf: &TransferFunction, x: __m256) -> __m256 {
    let r_param = _mm256_set1_ps(tf.a);
    let g_param = _mm256_set1_ps(tf.b);
    let a_param = _mm256_set1_ps(tf.c);
    let b_param = _mm256_set1_ps(tf.d);
    let c_param = _mm256_set1_ps(tf.e);
    let k_param = _mm256_set1_ps(tf.f + 1.0f32);
    let (x_abs, sign) = strip_sign_avx2(x);
    let xs = _mm256_div_ps(x_abs, k_param);
    let low = _mm256_mul_ps(r_param, approx_pow_avx2(xs, g_param));
    let high = _mm256_add_ps(
        _mm256_mul_ps(a_param, approx_log_avx2(_mm256_sub_ps(xs, b_param))),
        c_param,
    );
    let is_low = _mm256_cmp_ps::<_CMP_LE_OQ>(xs, _mm256_set1_ps(1.0f32));
    apply_sign_avx2(_mm256_blendv_ps(high, low, is_low), sign)
}

#[inline]
#[target_feature(enable = "avx2")]
fn compute_y_in_xyzd50_avx2(x: __m256, y: __m256, z: __m256) -> __m256 {
    let t0 = _mm256_mul_ps(_mm256_set1_ps(-0.02831655f32), x);
    let t1 = _mm256_mul_ps(_mm256_set1_ps(1.00995452f32), y);
    let t2 = _mm256_mul_ps(_mm256_set1_ps(0.02102382f32), z);
    _mm256_add_ps(_mm256_add_ps(t0, t1), t2)
}

// ============================================================================
// Block Load / Work / Store execution
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
fn exec_load_block(
    op: LoadOp,
    src: &[u8],
    nvecs: usize,
    r: &mut [__m256; BLOCK_VECS],
    g: &mut [__m256; BLOCK_VECS],
    b: &mut [__m256; BLOCK_VECS],
    a: &mut [__m256; BLOCK_VECS],
) {
    let zero = _mm256_setzero_ps();
    let one = _mm256_set1_ps(1.0f32);
    let inv255 = _mm256_set1_ps(1.0f32 / 255.0f32);
    let inv65535 = _mm256_set1_ps(1.0f32 / 65535.0f32);

    match op {
        LoadOp::A8 => {
            let (chunks, _) = src.as_chunks::<8>();
            for v in 0..nvecs {
                let q = i64::from_ne_bytes(chunks[v]);
                let ai = _mm256_cvtepu8_epi32(_mm_cvtsi64_si128(q));
                r[v] = zero;
                g[v] = zero;
                b[v] = zero;
                a[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(ai), inv255);
            }
        }
        LoadOp::G8 => {
            let (chunks, _) = src.as_chunks::<8>();
            for v in 0..nvecs {
                let q = i64::from_ne_bytes(chunks[v]);
                let gi = _mm256_cvtepu8_epi32(_mm_cvtsi64_si128(q));
                let val = _mm256_mul_ps(_mm256_cvtepi32_ps(gi), inv255);
                r[v] = val;
                g[v] = val;
                b[v] = val;
                a[v] = one;
            }
        }
        LoadOp::GA88 => {
            let mask_ff = _mm256_set1_epi32(0xff);
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let uv = _mm256_cvtepu16_epi32(load_m128i_from_bytes(&chunks[v]));
                let val = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(uv, mask_ff)), inv255);
                let av = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<8>(uv), mask_ff)),
                    inv255,
                );
                r[v] = val;
                g[v] = val;
                b[v] = val;
                a[v] = av;
            }
        }
        LoadOp::Rgba4444 => {
            let mask_f = _mm256_set1_epi32(0xf);
            let inv15 = _mm256_set1_ps(1.0f32 / 15.0f32);
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let abgr = _mm256_cvtepu16_epi32(load_m128i_from_bytes(&chunks[v]));
                r[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<12>(abgr), mask_f)),
                    inv15,
                );
                g[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<8>(abgr), mask_f)),
                    inv15,
                );
                b[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<4>(abgr), mask_f)),
                    inv15,
                );
                a[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(abgr, mask_f)), inv15);
            }
        }
        LoadOp::Rgb565 => {
            let m_r = _mm256_set1_epi32(31);
            let m_g = _mm256_set1_epi32(63 << 5);
            let m_b = _mm256_set1_epi32(31 << 11);
            let s_r = _mm256_set1_ps(1.0f32 / 31.0f32);
            let s_g = _mm256_set1_ps(1.0f32 / ((63u32 << 5) as f32));
            let s_b = _mm256_set1_ps(1.0f32 / ((31u32 << 11) as f32));
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let rgb = _mm256_cvtepu16_epi32(load_m128i_from_bytes(&chunks[v]));
                r[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(rgb, m_r)), s_r);
                g[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(rgb, m_g)), s_g);
                b[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(rgb, m_b)), s_b);
                a[v] = one;
            }
        }
        LoadOp::Rgb888 => {
            for v in 0..nvecs {
                let s = &src[v * 24..(v + 1) * 24];
                let ri = _mm256_setr_epi32(
                    s[0] as i32,
                    s[3] as i32,
                    s[6] as i32,
                    s[9] as i32,
                    s[12] as i32,
                    s[15] as i32,
                    s[18] as i32,
                    s[21] as i32,
                );
                let gi = _mm256_setr_epi32(
                    s[1] as i32,
                    s[4] as i32,
                    s[7] as i32,
                    s[10] as i32,
                    s[13] as i32,
                    s[16] as i32,
                    s[19] as i32,
                    s[22] as i32,
                );
                let bi = _mm256_setr_epi32(
                    s[2] as i32,
                    s[5] as i32,
                    s[8] as i32,
                    s[11] as i32,
                    s[14] as i32,
                    s[17] as i32,
                    s[20] as i32,
                    s[23] as i32,
                );
                r[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(ri), inv255);
                g[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(gi), inv255);
                b[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(bi), inv255);
                a[v] = one;
            }
        }
        LoadOp::Rgba8888 => {
            let mask_ff = _mm256_set1_epi32(0xff);
            let (chunks, _) = src.as_chunks::<32>();
            for v in 0..nvecs {
                let px = load_u32x8_from_bytes(&chunks[v]);
                r[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(px, mask_ff)), inv255);
                g[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<8>(px), mask_ff)),
                    inv255,
                );
                b[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<16>(px), mask_ff)),
                    inv255,
                );
                a[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<24>(px)), inv255);
            }
        }
        LoadOp::Rgba1010102 => {
            let mask_3ff = _mm256_set1_epi32(0x3ff);
            let inv1023 = _mm256_set1_ps(1.0f32 / 1023.0f32);
            let inv3 = _mm256_set1_ps(1.0f32 / 3.0f32);
            let (chunks, _) = src.as_chunks::<32>();
            for v in 0..nvecs {
                let px = load_u32x8_from_bytes(&chunks[v]);
                r[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(px, mask_3ff)),
                    inv1023,
                );
                g[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<10>(px), mask_3ff)),
                    inv1023,
                );
                b[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<20>(px), mask_3ff)),
                    inv1023,
                );
                a[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<30>(px)), inv3);
            }
        }
        LoadOp::Rgb101010xXr => {
            let c510 = _mm256_set1_ps(510.0f32);
            for v in 0..nvecs {
                let s = &src[v * 32..(v + 1) * 32];
                let mut rf = [0.0f32; 8];
                let mut gf = [0.0f32; 8];
                let mut bf = [0.0f32; 8];
                for i in 0..8 {
                    let o = i * 4;
                    let rgba = u32::from_ne_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
                    rf[i] = ((rgba & 0x3ff).wrapping_sub(384)) as f32;
                    gf[i] = (((rgba >> 10) & 0x3ff).wrapping_sub(384)) as f32;
                    bf[i] = (((rgba >> 20) & 0x3ff).wrapping_sub(384)) as f32;
                }
                r[v] = _mm256_div_ps(pack_f32x8(rf), c510);
                g[v] = _mm256_div_ps(pack_f32x8(gf), c510);
                b[v] = _mm256_div_ps(pack_f32x8(bf), c510);
                a[v] = one;
            }
        }
        LoadOp::Rgba10101010Xr => {
            let c510 = _mm256_set1_ps(510.0f32);
            #[inline]
            fn xr64(ch: u64) -> f32 {
                // For ch < 384, u64::wrapping_sub(ch, 384) is in [2^64-384, 2^64-1],
                // every value of which rounds in IEEE-754 f32 to exactly 2^64.
                if ch < 384 {
                    18446744073709551616.0f32
                } else {
                    (ch - 384) as f32
                }
            }
            for v in 0..nvecs {
                let s = &src[v * 64..(v + 1) * 64];
                let mut rf = [0.0f32; 8];
                let mut gf = [0.0f32; 8];
                let mut bf = [0.0f32; 8];
                let mut af = [0.0f32; 8];
                for i in 0..8 {
                    let o = i * 8;
                    let rgba = u64::from_ne_bytes([
                        s[o],
                        s[o + 1],
                        s[o + 2],
                        s[o + 3],
                        s[o + 4],
                        s[o + 5],
                        s[o + 6],
                        s[o + 7],
                    ]);
                    rf[i] = xr64((rgba >> 6) & 0x3ff);
                    gf[i] = xr64((rgba >> 22) & 0x3ff);
                    bf[i] = xr64((rgba >> 38) & 0x3ff);
                    af[i] = xr64((rgba >> 54) & 0x3ff);
                }
                r[v] = _mm256_div_ps(pack_f32x8(rf), c510);
                g[v] = _mm256_div_ps(pack_f32x8(gf), c510);
                b[v] = _mm256_div_ps(pack_f32x8(bf), c510);
                a[v] = _mm256_div_ps(pack_f32x8(af), c510);
            }
        }
        LoadOp::Rgb161616Le => {
            for v in 0..nvecs {
                let s = &src[v * 48..(v + 1) * 48];
                let mut ri = [0i32; 8];
                let mut gi = [0i32; 8];
                let mut bi = [0i32; 8];
                for i in 0..8 {
                    let o = i * 6;
                    ri[i] = u16::from_le_bytes([s[o], s[o + 1]]) as i32;
                    gi[i] = u16::from_le_bytes([s[o + 2], s[o + 3]]) as i32;
                    bi[i] = u16::from_le_bytes([s[o + 4], s[o + 5]]) as i32;
                }
                r[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_setr_epi32(
                        ri[0], ri[1], ri[2], ri[3], ri[4], ri[5], ri[6], ri[7],
                    )),
                    inv65535,
                );
                g[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_setr_epi32(
                        gi[0], gi[1], gi[2], gi[3], gi[4], gi[5], gi[6], gi[7],
                    )),
                    inv65535,
                );
                b[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_setr_epi32(
                        bi[0], bi[1], bi[2], bi[3], bi[4], bi[5], bi[6], bi[7],
                    )),
                    inv65535,
                );
                a[v] = one;
            }
        }
        LoadOp::Rgba16161616Le => {
            let mask_ffff = _mm256_set1_epi32(0xffff);
            let (chunks, _) = src.as_chunks::<32>();
            for v in 0..nvecs {
                let lo = _mm256_castsi256_ps(load_u32x8_from_bytes(&chunks[2 * v]));
                let hi = _mm256_castsi256_ps(load_u32x8_from_bytes(&chunks[2 * v + 1]));
                let rg = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_castps_si256(
                    _mm256_shuffle_ps::<0b10_00_10_00>(lo, hi),
                ));
                let ba = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_castps_si256(
                    _mm256_shuffle_ps::<0b11_01_11_01>(lo, hi),
                ));
                r[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(rg, mask_ffff)), inv65535);
                g[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<16>(rg)), inv65535);
                b[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(ba, mask_ffff)), inv65535);
                a[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<16>(ba)), inv65535);
            }
        }
        LoadOp::Rgb161616Be => {
            for v in 0..nvecs {
                let s = &src[v * 48..(v + 1) * 48];
                let mut ri = [0i32; 8];
                let mut gi = [0i32; 8];
                let mut bi = [0i32; 8];
                for i in 0..8 {
                    let o = i * 6;
                    ri[i] = u16::from_be_bytes([s[o], s[o + 1]]) as i32;
                    gi[i] = u16::from_be_bytes([s[o + 2], s[o + 3]]) as i32;
                    bi[i] = u16::from_be_bytes([s[o + 4], s[o + 5]]) as i32;
                }
                r[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_setr_epi32(
                        ri[0], ri[1], ri[2], ri[3], ri[4], ri[5], ri[6], ri[7],
                    )),
                    inv65535,
                );
                g[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_setr_epi32(
                        gi[0], gi[1], gi[2], gi[3], gi[4], gi[5], gi[6], gi[7],
                    )),
                    inv65535,
                );
                b[v] = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(_mm256_setr_epi32(
                        bi[0], bi[1], bi[2], bi[3], bi[4], bi[5], bi[6], bi[7],
                    )),
                    inv65535,
                );
                a[v] = one;
            }
        }
        LoadOp::Rgba16161616Be => {
            let mask_ffff = _mm256_set1_epi32(0xffff);
            let bswap16 = _mm256_setr_epi8(
                1, 0, 3, 2, 5, 4, 7, 6, 9, 8, 11, 10, 13, 12, 15, 14,
                1, 0, 3, 2, 5, 4, 7, 6, 9, 8, 11, 10, 13, 12, 15, 14,
            );
            let (chunks, _) = src.as_chunks::<32>();
            for v in 0..nvecs {
                let lo = _mm256_castsi256_ps(_mm256_shuffle_epi8(
                    load_u32x8_from_bytes(&chunks[2 * v]),
                    bswap16,
                ));
                let hi = _mm256_castsi256_ps(_mm256_shuffle_epi8(
                    load_u32x8_from_bytes(&chunks[2 * v + 1]),
                    bswap16,
                ));
                let rg = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_castps_si256(
                    _mm256_shuffle_ps::<0b10_00_10_00>(lo, hi),
                ));
                let ba = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_castps_si256(
                    _mm256_shuffle_ps::<0b11_01_11_01>(lo, hi),
                ));
                r[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(rg, mask_ffff)), inv65535);
                g[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<16>(rg)), inv65535);
                b[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(ba, mask_ffff)), inv65535);
                a[v] = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<16>(ba)), inv65535);
            }
        }
        LoadOp::RgbHhh => {
            for v in 0..nvecs {
                let s = &src[v * 48..(v + 1) * 48];
                let mut rf = [0.0f32; 8];
                let mut gf = [0.0f32; 8];
                let mut bf = [0.0f32; 8];
                for i in 0..8 {
                    let o = i * 6;
                    rf[i] = f32_from_half(u16::from_ne_bytes([s[o], s[o + 1]]));
                    gf[i] = f32_from_half(u16::from_ne_bytes([s[o + 2], s[o + 3]]));
                    bf[i] = f32_from_half(u16::from_ne_bytes([s[o + 4], s[o + 5]]));
                }
                r[v] = pack_f32x8(rf);
                g[v] = pack_f32x8(gf);
                b[v] = pack_f32x8(bf);
                a[v] = one;
            }
        }
        LoadOp::RgbaHhhh => {
            for v in 0..nvecs {
                let s = &src[v * 64..(v + 1) * 64];
                let mut rf = [0.0f32; 8];
                let mut gf = [0.0f32; 8];
                let mut bf = [0.0f32; 8];
                let mut af = [0.0f32; 8];
                for i in 0..8 {
                    let o = i * 8;
                    rf[i] = f32_from_half(u16::from_ne_bytes([s[o], s[o + 1]]));
                    gf[i] = f32_from_half(u16::from_ne_bytes([s[o + 2], s[o + 3]]));
                    bf[i] = f32_from_half(u16::from_ne_bytes([s[o + 4], s[o + 5]]));
                    af[i] = f32_from_half(u16::from_ne_bytes([s[o + 6], s[o + 7]]));
                }
                r[v] = pack_f32x8(rf);
                g[v] = pack_f32x8(gf);
                b[v] = pack_f32x8(bf);
                a[v] = pack_f32x8(af);
            }
        }
        LoadOp::RgbFff => {
            for v in 0..nvecs {
                let s = &src[v * 96..(v + 1) * 96];
                let mut rf = [0.0f32; 8];
                let mut gf = [0.0f32; 8];
                let mut bf = [0.0f32; 8];
                for i in 0..8 {
                    let o = i * 12;
                    rf[i] = f32::from_ne_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
                    gf[i] = f32::from_ne_bytes([s[o + 4], s[o + 5], s[o + 6], s[o + 7]]);
                    bf[i] = f32::from_ne_bytes([s[o + 8], s[o + 9], s[o + 10], s[o + 11]]);
                }
                r[v] = pack_f32x8(rf);
                g[v] = pack_f32x8(gf);
                b[v] = pack_f32x8(bf);
                a[v] = one;
            }
        }
        LoadOp::RgbaFfff => {
            let (chunks, _) = src.as_chunks::<32>();
            for v in 0..nvecs {
                let p01 = load_f32x8_from_bytes(&chunks[4 * v]);
                let p23 = load_f32x8_from_bytes(&chunks[4 * v + 1]);
                let p45 = load_f32x8_from_bytes(&chunks[4 * v + 2]);
                let p67 = load_f32x8_from_bytes(&chunks[4 * v + 3]);
                let a0 = _mm256_permute2f128_ps::<0x20>(p01, p45);
                let a1 = _mm256_permute2f128_ps::<0x31>(p01, p45);
                let a2 = _mm256_permute2f128_ps::<0x20>(p23, p67);
                let a3 = _mm256_permute2f128_ps::<0x31>(p23, p67);
                let t0 = _mm256_unpacklo_ps(a0, a1);
                let t1 = _mm256_unpackhi_ps(a0, a1);
                let t2 = _mm256_unpacklo_ps(a2, a3);
                let t3 = _mm256_unpackhi_ps(a2, a3);
                r[v] = _mm256_shuffle_ps::<0b01_00_01_00>(t0, t2);
                g[v] = _mm256_shuffle_ps::<0b11_10_11_10>(t0, t2);
                b[v] = _mm256_shuffle_ps::<0b01_00_01_00>(t1, t3);
                a[v] = _mm256_shuffle_ps::<0b11_10_11_10>(t1, t3);
            }
        }
    }
}

#[inline(never)]
#[target_feature(enable = "avx2")]
fn exec_table_block(curve: &CurveRef<'_>, ch: &mut [__m256; BLOCK_VECS], nvecs: usize) {
    for slot in ch.iter_mut().take(nvecs) {
        let mut arr = unpack_f32x8(*slot);
        for val in &mut arr {
            *val = table_lookup(curve, *val);
        }
        *slot = pack_f32x8(arr);
    }
}

#[inline(never)]
#[target_feature(enable = "avx2")]
fn exec_clut_block(
    clut: ClutData<'_>,
    is_a2b: bool,
    nvecs: usize,
    r: &mut [__m256; BLOCK_VECS],
    g: &mut [__m256; BLOCK_VECS],
    b: &mut [__m256; BLOCK_VECS],
    a: &mut [__m256; BLOCK_VECS],
) {
    let one = _mm256_set1_ps(1.0f32);
    for v in 0..nvecs {
        let mut rv = unpack_f32x8(r[v]);
        let mut gv = unpack_f32x8(g[v]);
        let mut bv = unpack_f32x8(b[v]);
        let mut av = unpack_f32x8(a[v]);
        for i in 0..8 {
            if is_a2b {
                let mut a_copy = av[i];
                eval_clut(
                    clut.input_channels,
                    clut.output_channels,
                    clut.grid_points,
                    clut.grid_8,
                    clut.grid_16,
                    &mut rv[i],
                    &mut gv[i],
                    &mut bv[i],
                    &mut a_copy,
                );
            } else {
                eval_clut(
                    clut.input_channels,
                    clut.output_channels,
                    clut.grid_points,
                    clut.grid_8,
                    clut.grid_16,
                    &mut rv[i],
                    &mut gv[i],
                    &mut bv[i],
                    &mut av[i],
                );
            }
        }
        r[v] = pack_f32x8(rv);
        g[v] = pack_f32x8(gv);
        b[v] = pack_f32x8(bv);
        if is_a2b {
            if clut.input_channels == 4 {
                a[v] = one;
            }
        } else {
            a[v] = pack_f32x8(av);
        }
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn exec_work_block(
    op: &WorkOp<'_>,
    nvecs: usize,
    r: &mut [__m256; BLOCK_VECS],
    g: &mut [__m256; BLOCK_VECS],
    b: &mut [__m256; BLOCK_VECS],
    a: &mut [__m256; BLOCK_VECS],
) {
    match *op {
        WorkOp::SwapRb => {
            for v in 0..nvecs {
                core::mem::swap(&mut r[v], &mut b[v]);
            }
        }
        WorkOp::Clamp => {
            let zero = _mm256_setzero_ps();
            let one = _mm256_set1_ps(1.0f32);
            for v in 0..nvecs {
                r[v] = clamp_01_avx2(r[v], zero, one);
                g[v] = clamp_01_avx2(g[v], zero, one);
                b[v] = clamp_01_avx2(b[v], zero, one);
                a[v] = clamp_01_avx2(a[v], zero, one);
            }
        }
        WorkOp::Invert => {
            let one = _mm256_set1_ps(1.0f32);
            for v in 0..nvecs {
                r[v] = _mm256_sub_ps(one, r[v]);
                g[v] = _mm256_sub_ps(one, g[v]);
                b[v] = _mm256_sub_ps(one, b[v]);
                a[v] = _mm256_sub_ps(one, a[v]);
            }
        }
        WorkOp::ForceOpaque => {
            let one = _mm256_set1_ps(1.0f32);
            for slot in a.iter_mut().take(nvecs) {
                *slot = one;
            }
        }
        WorkOp::Premul => {
            for v in 0..nvecs {
                let av = a[v];
                r[v] = _mm256_mul_ps(r[v], av);
                g[v] = _mm256_mul_ps(g[v], av);
                b[v] = _mm256_mul_ps(b[v], av);
            }
        }
        WorkOp::Unpremul => {
            let one = _mm256_set1_ps(1.0f32);
            let inf = _mm256_set1_ps(f32::INFINITY);
            for v in 0..nvecs {
                let inv_a = _mm256_div_ps(one, a[v]);
                let finite = _mm256_cmp_ps::<_CMP_LT_OQ>(inv_a, inf);
                let scale = _mm256_and_ps(inv_a, finite);
                r[v] = _mm256_mul_ps(r[v], scale);
                g[v] = _mm256_mul_ps(g[v], scale);
                b[v] = _mm256_mul_ps(b[v], scale);
            }
        }
        WorkOp::Matrix3x3(ref m) => {
            let m00 = _mm256_set1_ps(m.vals[0][0]);
            let m01 = _mm256_set1_ps(m.vals[0][1]);
            let m02 = _mm256_set1_ps(m.vals[0][2]);
            let m10 = _mm256_set1_ps(m.vals[1][0]);
            let m11 = _mm256_set1_ps(m.vals[1][1]);
            let m12 = _mm256_set1_ps(m.vals[1][2]);
            let m20 = _mm256_set1_ps(m.vals[2][0]);
            let m21 = _mm256_set1_ps(m.vals[2][1]);
            let m22 = _mm256_set1_ps(m.vals[2][2]);
            for v in 0..nvecs {
                let rv = r[v];
                let gv = g[v];
                let bv = b[v];
                let nr = _mm256_add_ps(
                    _mm256_add_ps(_mm256_mul_ps(m00, rv), _mm256_mul_ps(m01, gv)),
                    _mm256_mul_ps(m02, bv),
                );
                let ng = _mm256_add_ps(
                    _mm256_add_ps(_mm256_mul_ps(m10, rv), _mm256_mul_ps(m11, gv)),
                    _mm256_mul_ps(m12, bv),
                );
                let nb = _mm256_add_ps(
                    _mm256_add_ps(_mm256_mul_ps(m20, rv), _mm256_mul_ps(m21, gv)),
                    _mm256_mul_ps(m22, bv),
                );
                r[v] = nr;
                g[v] = ng;
                b[v] = nb;
            }
        }
        WorkOp::Matrix3x4(ref m) => {
            let m00 = _mm256_set1_ps(m.vals[0][0]);
            let m01 = _mm256_set1_ps(m.vals[0][1]);
            let m02 = _mm256_set1_ps(m.vals[0][2]);
            let m03 = _mm256_set1_ps(m.vals[0][3]);
            let m10 = _mm256_set1_ps(m.vals[1][0]);
            let m11 = _mm256_set1_ps(m.vals[1][1]);
            let m12 = _mm256_set1_ps(m.vals[1][2]);
            let m13 = _mm256_set1_ps(m.vals[1][3]);
            let m20 = _mm256_set1_ps(m.vals[2][0]);
            let m21 = _mm256_set1_ps(m.vals[2][1]);
            let m22 = _mm256_set1_ps(m.vals[2][2]);
            let m23 = _mm256_set1_ps(m.vals[2][3]);
            for v in 0..nvecs {
                let rv = r[v];
                let gv = g[v];
                let bv = b[v];
                let nr = _mm256_add_ps(
                    _mm256_add_ps(
                        _mm256_add_ps(_mm256_mul_ps(m00, rv), _mm256_mul_ps(m01, gv)),
                        _mm256_mul_ps(m02, bv),
                    ),
                    m03,
                );
                let ng = _mm256_add_ps(
                    _mm256_add_ps(
                        _mm256_add_ps(_mm256_mul_ps(m10, rv), _mm256_mul_ps(m11, gv)),
                        _mm256_mul_ps(m12, bv),
                    ),
                    m13,
                );
                let nb = _mm256_add_ps(
                    _mm256_add_ps(
                        _mm256_add_ps(_mm256_mul_ps(m20, rv), _mm256_mul_ps(m21, gv)),
                        _mm256_mul_ps(m22, bv),
                    ),
                    m23,
                );
                r[v] = nr;
                g[v] = ng;
                b[v] = nb;
            }
        }
        WorkOp::LabToXyz => {
            let c100 = _mm256_set1_ps(100.0f32);
            let c255 = _mm256_set1_ps(255.0f32);
            let c128 = _mm256_set1_ps(128.0f32);
            let c16 = _mm256_set1_ps(16.0f32);
            let inv116 = _mm256_set1_ps(1.0f32 / 116.0f32);
            let inv500 = _mm256_set1_ps(1.0f32 / 500.0f32);
            let inv200 = _mm256_set1_ps(1.0f32 / 200.0f32);
            let thresh = _mm256_set1_ps(0.008856f32);
            let c16_116 = _mm256_set1_ps(16.0f32 / 116.0f32);
            let inv7787 = _mm256_set1_ps(1.0f32 / 7.787f32);
            let c_x = _mm256_set1_ps(0.9642f32);
            let c_z = _mm256_set1_ps(0.8249f32);
            for v in 0..nvecs {
                let l = _mm256_mul_ps(r[v], c100);
                let la = _mm256_sub_ps(_mm256_mul_ps(g[v], c255), c128);
                let lb = _mm256_sub_ps(_mm256_mul_ps(b[v], c255), c128);
                let y = _mm256_mul_ps(_mm256_add_ps(l, c16), inv116);
                let x = _mm256_add_ps(y, _mm256_mul_ps(la, inv500));
                let z = _mm256_sub_ps(y, _mm256_mul_ps(lb, inv200));

                let x3 = _mm256_mul_ps(_mm256_mul_ps(x, x), x);
                let x = _mm256_blendv_ps(
                    _mm256_mul_ps(_mm256_sub_ps(x, c16_116), inv7787),
                    x3,
                    _mm256_cmp_ps::<_CMP_GT_OQ>(x3, thresh),
                );
                let y3 = _mm256_mul_ps(_mm256_mul_ps(y, y), y);
                let y = _mm256_blendv_ps(
                    _mm256_mul_ps(_mm256_sub_ps(y, c16_116), inv7787),
                    y3,
                    _mm256_cmp_ps::<_CMP_GT_OQ>(y3, thresh),
                );
                let z3 = _mm256_mul_ps(_mm256_mul_ps(z, z), z);
                let z = _mm256_blendv_ps(
                    _mm256_mul_ps(_mm256_sub_ps(z, c16_116), inv7787),
                    z3,
                    _mm256_cmp_ps::<_CMP_GT_OQ>(z3, thresh),
                );
                r[v] = _mm256_mul_ps(x, c_x);
                g[v] = y;
                b[v] = _mm256_mul_ps(z, c_z);
            }
        }
        WorkOp::XyzToLab => {
            let inv_x = _mm256_set1_ps(1.0f32 / 0.9642f32);
            let inv_z = _mm256_set1_ps(1.0f32 / 0.8249f32);
            let thresh = _mm256_set1_ps(0.008856f32);
            let third = _mm256_set1_ps(1.0f32 / 3.0f32);
            let c7787 = _mm256_set1_ps(7.787f32);
            let c16_116 = _mm256_set1_ps(16.0f32 / 116.0f32);
            let c116 = _mm256_set1_ps(116.0f32);
            let c16 = _mm256_set1_ps(16.0f32);
            let c500 = _mm256_set1_ps(500.0f32);
            let c200 = _mm256_set1_ps(200.0f32);
            let c128 = _mm256_set1_ps(128.0f32);
            let inv100 = _mm256_set1_ps(1.0f32 / 100.0f32);
            let inv255 = _mm256_set1_ps(1.0f32 / 255.0f32);
            for v in 0..nvecs {
                let x = _mm256_mul_ps(r[v], inv_x);
                let y = g[v];
                let z = _mm256_mul_ps(b[v], inv_z);

                let x = _mm256_blendv_ps(
                    _mm256_add_ps(_mm256_mul_ps(x, c7787), c16_116),
                    approx_pow_avx2(x, third),
                    _mm256_cmp_ps::<_CMP_GT_OQ>(x, thresh),
                );
                let y = _mm256_blendv_ps(
                    _mm256_add_ps(_mm256_mul_ps(y, c7787), c16_116),
                    approx_pow_avx2(y, third),
                    _mm256_cmp_ps::<_CMP_GT_OQ>(y, thresh),
                );
                let z = _mm256_blendv_ps(
                    _mm256_add_ps(_mm256_mul_ps(z, c7787), c16_116),
                    approx_pow_avx2(z, third),
                    _mm256_cmp_ps::<_CMP_GT_OQ>(z, thresh),
                );

                let l = _mm256_sub_ps(_mm256_mul_ps(y, c116), c16);
                let la = _mm256_mul_ps(_mm256_sub_ps(x, y), c500);
                let lb = _mm256_mul_ps(_mm256_sub_ps(y, z), c200);
                r[v] = _mm256_mul_ps(l, inv100);
                g[v] = _mm256_mul_ps(_mm256_add_ps(la, c128), inv255);
                b[v] = _mm256_mul_ps(_mm256_add_ps(lb, c128), inv255);
            }
        }
        WorkOp::GammaR(gv) => {
            let vg = _mm256_set1_ps(gv);
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_gamma_avx2(vg, *slot);
            }
        }
        WorkOp::GammaG(gv) => {
            let vg = _mm256_set1_ps(gv);
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_gamma_avx2(vg, *slot);
            }
        }
        WorkOp::GammaB(gv) => {
            let vg = _mm256_set1_ps(gv);
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_gamma_avx2(vg, *slot);
            }
        }
        WorkOp::GammaA(gv) => {
            let vg = _mm256_set1_ps(gv);
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_gamma_avx2(vg, *slot);
            }
        }
        WorkOp::GammaRgb(gv) => {
            let vg = _mm256_set1_ps(gv);
            for v in 0..nvecs {
                r[v] = apply_gamma_avx2(vg, r[v]);
                g[v] = apply_gamma_avx2(vg, g[v]);
                b[v] = apply_gamma_avx2(vg, b[v]);
            }
        }
        WorkOp::TfR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_tf_avx2(tf, *slot);
            }
        }
        WorkOp::TfG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_tf_avx2(tf, *slot);
            }
        }
        WorkOp::TfB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_tf_avx2(tf, *slot);
            }
        }
        WorkOp::TfA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_tf_avx2(tf, *slot);
            }
        }
        WorkOp::TfRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_tf_avx2(tf, r[v]);
                g[v] = apply_tf_avx2(tf, g[v]);
                b[v] = apply_tf_avx2(tf, b[v]);
            }
        }
        WorkOp::PqR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_pq_avx2(tf, *slot);
            }
        }
        WorkOp::PqG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_pq_avx2(tf, *slot);
            }
        }
        WorkOp::PqB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_pq_avx2(tf, *slot);
            }
        }
        WorkOp::PqA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_pq_avx2(tf, *slot);
            }
        }
        WorkOp::PqRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_pq_avx2(tf, r[v]);
                g[v] = apply_pq_avx2(tf, g[v]);
                b[v] = apply_pq_avx2(tf, b[v]);
            }
        }
        WorkOp::HlgR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_hlg_avx2(tf, *slot);
            }
        }
        WorkOp::HlgG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_hlg_avx2(tf, *slot);
            }
        }
        WorkOp::HlgB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_hlg_avx2(tf, *slot);
            }
        }
        WorkOp::HlgA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_hlg_avx2(tf, *slot);
            }
        }
        WorkOp::HlgRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_hlg_avx2(tf, r[v]);
                g[v] = apply_hlg_avx2(tf, g[v]);
                b[v] = apply_hlg_avx2(tf, b[v]);
            }
        }
        WorkOp::HlgOotfScale => {
            let p02 = _mm256_set1_ps(0.2f32);
            let k = _mm256_set1_ps(1000.0f32 / 203.0f32);
            for v in 0..nvecs {
                let y = compute_y_in_xyzd50_avx2(r[v], g[v], b[v]);
                let (y_abs, sign) = strip_sign_avx2(y);
                let scale = apply_sign_avx2(approx_pow_avx2(y_abs, p02), sign);
                r[v] = _mm256_mul_ps(_mm256_mul_ps(r[v], scale), k);
                g[v] = _mm256_mul_ps(_mm256_mul_ps(g[v], scale), k);
                b[v] = _mm256_mul_ps(_mm256_mul_ps(b[v], scale), k);
            }
        }
        WorkOp::HlgInvR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_hlginv_avx2(tf, *slot);
            }
        }
        WorkOp::HlgInvG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_hlginv_avx2(tf, *slot);
            }
        }
        WorkOp::HlgInvB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_hlginv_avx2(tf, *slot);
            }
        }
        WorkOp::HlgInvA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_hlginv_avx2(tf, *slot);
            }
        }
        WorkOp::HlgInvRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_hlginv_avx2(tf, r[v]);
                g[v] = apply_hlginv_avx2(tf, g[v]);
                b[v] = apply_hlginv_avx2(tf, b[v]);
            }
        }
        WorkOp::HlgInvOotfScale => {
            let k = _mm256_set1_ps(203.0f32 / 1000.0f32);
            let exp = _mm256_set1_ps(1.0f32 / 1.2f32 - 1.0f32);
            for v in 0..nvecs {
                let rv = _mm256_mul_ps(r[v], k);
                let gv = _mm256_mul_ps(g[v], k);
                let bv = _mm256_mul_ps(b[v], k);
                let y = compute_y_in_xyzd50_avx2(rv, gv, bv);
                let (y_abs, sign) = strip_sign_avx2(y);
                let scale = apply_sign_avx2(approx_pow_avx2(y_abs, exp), sign);
                r[v] = _mm256_mul_ps(rv, scale);
                g[v] = _mm256_mul_ps(gv, scale);
                b[v] = _mm256_mul_ps(bv, scale);
            }
        }
        WorkOp::TableR(ref c) => exec_table_block(c, r, nvecs),
        WorkOp::TableG(ref c) => exec_table_block(c, g, nvecs),
        WorkOp::TableB(ref c) => exec_table_block(c, b, nvecs),
        WorkOp::TableA(ref c) => exec_table_block(c, a, nvecs),
        WorkOp::ClutA2B(a2b) => exec_clut_block(a2b, true, nvecs, r, g, b, a),
        WorkOp::ClutB2A(b2a) => exec_clut_block(b2a, false, nvecs, r, g, b, a),
    }
}

#[inline]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
fn exec_store_block(
    op: StoreOp,
    dst: &mut [u8],
    nvecs: usize,
    r: &[__m256; BLOCK_VECS],
    g: &[__m256; BLOCK_VECS],
    b: &[__m256; BLOCK_VECS],
    a: &[__m256; BLOCK_VECS],
) {
    let c255 = _mm256_set1_ps(255.0f32);
    let c65535 = _mm256_set1_ps(65535.0f32);

    match op {
        StoreOp::A8 => {
            let (chunks, _) = dst.as_chunks_mut::<8>();
            for v in 0..nvecs {
                store_u32x8_as_u8x8(to_fixed_avx2(_mm256_mul_ps(a[v], c255)), &mut chunks[v]);
            }
        }
        StoreOp::G8 => {
            let (chunks, _) = dst.as_chunks_mut::<8>();
            for v in 0..nvecs {
                store_u32x8_as_u8x8(to_fixed_avx2(_mm256_mul_ps(g[v], c255)), &mut chunks[v]);
            }
        }
        StoreOp::GA88 => {
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let gv = to_fixed_avx2(_mm256_mul_ps(g[v], c255));
                let av = to_fixed_avx2(_mm256_mul_ps(a[v], c255));
                let ga = _mm256_or_si256(gv, _mm256_slli_epi32::<8>(av));
                store_m128i_to_bytes(pack_u32x8_to_u16x8(ga), &mut chunks[v]);
            }
        }
        StoreOp::Rgba4444 => {
            let c15 = _mm256_set1_ps(15.0f32);
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rv = to_fixed_avx2(_mm256_mul_ps(r[v], c15));
                let gv = to_fixed_avx2(_mm256_mul_ps(g[v], c15));
                let bv = to_fixed_avx2(_mm256_mul_ps(b[v], c15));
                let av = to_fixed_avx2(_mm256_mul_ps(a[v], c15));
                let packed = _mm256_or_si256(
                    _mm256_or_si256(_mm256_slli_epi32::<12>(rv), _mm256_slli_epi32::<8>(gv)),
                    _mm256_or_si256(_mm256_slli_epi32::<4>(bv), av),
                );
                store_m128i_to_bytes(pack_u32x8_to_u16x8(packed), &mut chunks[v]);
            }
        }
        StoreOp::Rgb565 => {
            let c31 = _mm256_set1_ps(31.0f32);
            let c63 = _mm256_set1_ps(63.0f32);
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rv = to_fixed_avx2(_mm256_mul_ps(r[v], c31));
                let gv = to_fixed_avx2(_mm256_mul_ps(g[v], c63));
                let bv = to_fixed_avx2(_mm256_mul_ps(b[v], c31));
                let packed = _mm256_or_si256(
                    _mm256_or_si256(rv, _mm256_slli_epi32::<5>(gv)),
                    _mm256_slli_epi32::<11>(bv),
                );
                store_m128i_to_bytes(pack_u32x8_to_u16x8(packed), &mut chunks[v]);
            }
        }
        StoreOp::Rgb888 => {
            for v in 0..nvecs {
                let rv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(r[v], c255)));
                let gv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(g[v], c255)));
                let bv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(b[v], c255)));
                let d = &mut dst[v * 24..(v + 1) * 24];
                for i in 0..8 {
                    let o = i * 3;
                    d[o] = rv[i] as u8;
                    d[o + 1] = gv[i] as u8;
                    d[o + 2] = bv[i] as u8;
                }
            }
        }
        StoreOp::Rgba8888 => {
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let rv = to_fixed_avx2(_mm256_mul_ps(r[v], c255));
                let gv = to_fixed_avx2(_mm256_mul_ps(g[v], c255));
                let bv = to_fixed_avx2(_mm256_mul_ps(b[v], c255));
                let av = to_fixed_avx2(_mm256_mul_ps(a[v], c255));
                let packed = _mm256_or_si256(
                    _mm256_or_si256(rv, _mm256_slli_epi32::<8>(gv)),
                    _mm256_or_si256(_mm256_slli_epi32::<16>(bv), _mm256_slli_epi32::<24>(av)),
                );
                store_u32x8_to_bytes(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgba1010102 => {
            let c1023 = _mm256_set1_ps(1023.0f32);
            let c3 = _mm256_set1_ps(3.0f32);
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let rv = to_fixed_avx2(_mm256_mul_ps(r[v], c1023));
                let gv = to_fixed_avx2(_mm256_mul_ps(g[v], c1023));
                let bv = to_fixed_avx2(_mm256_mul_ps(b[v], c1023));
                let av = to_fixed_avx2(_mm256_mul_ps(a[v], c3));
                let packed = _mm256_or_si256(
                    _mm256_or_si256(rv, _mm256_slli_epi32::<10>(gv)),
                    _mm256_or_si256(_mm256_slli_epi32::<20>(bv), _mm256_slli_epi32::<30>(av)),
                );
                store_u32x8_to_bytes(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgb101010xXr => {
            let zero = _mm256_setzero_ps();
            let c510 = _mm256_set1_ps(510.0f32);
            let c384 = _mm256_set1_ps(384.0f32);
            let c1023 = _mm256_set1_ps(1023.0f32);
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let rv = to_fixed_avx2(_mm256_max_ps(
                    _mm256_min_ps(c1023, _mm256_add_ps(_mm256_mul_ps(r[v], c510), c384)),
                    zero,
                ));
                let gv = to_fixed_avx2(_mm256_max_ps(
                    _mm256_min_ps(c1023, _mm256_add_ps(_mm256_mul_ps(g[v], c510), c384)),
                    zero,
                ));
                let bv = to_fixed_avx2(_mm256_max_ps(
                    _mm256_min_ps(c1023, _mm256_add_ps(_mm256_mul_ps(b[v], c510), c384)),
                    zero,
                ));
                let packed = _mm256_or_si256(
                    _mm256_or_si256(rv, _mm256_slli_epi32::<10>(gv)),
                    _mm256_slli_epi32::<20>(bv),
                );
                store_u32x8_to_bytes(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgba10101010Xr => {
            let zero = _mm256_setzero_ps();
            let c510 = _mm256_set1_ps(510.0f32);
            let c384 = _mm256_set1_ps(384.0f32);
            let c1023 = _mm256_set1_ps(1023.0f32);
            for v in 0..nvecs {
                let rv = unpack_i32x8(to_fixed_avx2(_mm256_max_ps(
                    _mm256_min_ps(c1023, _mm256_add_ps(_mm256_mul_ps(r[v], c510), c384)),
                    zero,
                )));
                let gv = unpack_i32x8(to_fixed_avx2(_mm256_max_ps(
                    _mm256_min_ps(c1023, _mm256_add_ps(_mm256_mul_ps(g[v], c510), c384)),
                    zero,
                )));
                let bv = unpack_i32x8(to_fixed_avx2(_mm256_max_ps(
                    _mm256_min_ps(c1023, _mm256_add_ps(_mm256_mul_ps(b[v], c510), c384)),
                    zero,
                )));
                let av = unpack_i32x8(to_fixed_avx2(_mm256_max_ps(
                    _mm256_min_ps(c1023, _mm256_add_ps(_mm256_mul_ps(a[v], c510), c384)),
                    zero,
                )));
                let d = &mut dst[v * 64..(v + 1) * 64];
                for i in 0..8 {
                    let word = ((rv[i] as u64) << 6)
                        | ((gv[i] as u64) << 22)
                        | ((bv[i] as u64) << 38)
                        | ((av[i] as u64) << 54);
                    let o = i * 8;
                    d[o..o + 8].copy_from_slice(&word.to_ne_bytes());
                }
            }
        }
        StoreOp::Rgb161616Le => {
            for v in 0..nvecs {
                let rv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(r[v], c65535)));
                let gv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(g[v], c65535)));
                let bv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(b[v], c65535)));
                let d = &mut dst[v * 48..(v + 1) * 48];
                for i in 0..8 {
                    let o = i * 6;
                    d[o..o + 2].copy_from_slice(&(rv[i] as u16).to_le_bytes());
                    d[o + 2..o + 4].copy_from_slice(&(gv[i] as u16).to_le_bytes());
                    d[o + 4..o + 6].copy_from_slice(&(bv[i] as u16).to_le_bytes());
                }
            }
        }
        StoreOp::Rgba16161616Le => {
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let rv = to_fixed_avx2(_mm256_mul_ps(r[v], c65535));
                let gv = to_fixed_avx2(_mm256_mul_ps(g[v], c65535));
                let bv = to_fixed_avx2(_mm256_mul_ps(b[v], c65535));
                let av = to_fixed_avx2(_mm256_mul_ps(a[v], c65535));
                let rg = _mm256_or_si256(rv, _mm256_slli_epi32::<16>(gv));
                let ba = _mm256_or_si256(bv, _mm256_slli_epi32::<16>(av));
                let lo_mix = _mm256_unpacklo_epi32(rg, ba);
                let hi_mix = _mm256_unpackhi_epi32(rg, ba);
                let out0 = _mm256_permute2x128_si256::<0x20>(lo_mix, hi_mix);
                let out1 = _mm256_permute2x128_si256::<0x31>(lo_mix, hi_mix);
                store_u32x8_to_bytes(out0, &mut chunks[2 * v]);
                store_u32x8_to_bytes(out1, &mut chunks[2 * v + 1]);
            }
        }
        StoreOp::Rgb161616Be => {
            for v in 0..nvecs {
                let rv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(r[v], c65535)));
                let gv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(g[v], c65535)));
                let bv = unpack_i32x8(to_fixed_avx2(_mm256_mul_ps(b[v], c65535)));
                let d = &mut dst[v * 48..(v + 1) * 48];
                for i in 0..8 {
                    let o = i * 6;
                    d[o..o + 2].copy_from_slice(&(rv[i] as u16).to_be_bytes());
                    d[o + 2..o + 4].copy_from_slice(&(gv[i] as u16).to_be_bytes());
                    d[o + 4..o + 6].copy_from_slice(&(bv[i] as u16).to_be_bytes());
                }
            }
        }
        StoreOp::Rgba16161616Be => {
            let bswap16 = _mm256_setr_epi8(
                1, 0, 3, 2, 5, 4, 7, 6, 9, 8, 11, 10, 13, 12, 15, 14,
                1, 0, 3, 2, 5, 4, 7, 6, 9, 8, 11, 10, 13, 12, 15, 14,
            );
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let rv = to_fixed_avx2(_mm256_mul_ps(r[v], c65535));
                let gv = to_fixed_avx2(_mm256_mul_ps(g[v], c65535));
                let bv = to_fixed_avx2(_mm256_mul_ps(b[v], c65535));
                let av = to_fixed_avx2(_mm256_mul_ps(a[v], c65535));
                let rg = _mm256_or_si256(rv, _mm256_slli_epi32::<16>(gv));
                let ba = _mm256_or_si256(bv, _mm256_slli_epi32::<16>(av));
                let lo_mix = _mm256_unpacklo_epi32(rg, ba);
                let hi_mix = _mm256_unpackhi_epi32(rg, ba);
                let out0 = _mm256_shuffle_epi8(
                    _mm256_permute2x128_si256::<0x20>(lo_mix, hi_mix),
                    bswap16,
                );
                let out1 = _mm256_shuffle_epi8(
                    _mm256_permute2x128_si256::<0x31>(lo_mix, hi_mix),
                    bswap16,
                );
                store_u32x8_to_bytes(out0, &mut chunks[2 * v]);
                store_u32x8_to_bytes(out1, &mut chunks[2 * v + 1]);
            }
        }
        StoreOp::RgbHhh => {
            for v in 0..nvecs {
                let rv = unpack_f32x8(r[v]);
                let gv = unpack_f32x8(g[v]);
                let bv = unpack_f32x8(b[v]);
                let d = &mut dst[v * 48..(v + 1) * 48];
                for i in 0..8 {
                    let o = i * 6;
                    d[o..o + 2].copy_from_slice(&half_from_f32(rv[i]).to_ne_bytes());
                    d[o + 2..o + 4].copy_from_slice(&half_from_f32(gv[i]).to_ne_bytes());
                    d[o + 4..o + 6].copy_from_slice(&half_from_f32(bv[i]).to_ne_bytes());
                }
            }
        }
        StoreOp::RgbaHhhh => {
            for v in 0..nvecs {
                let rv = unpack_f32x8(r[v]);
                let gv = unpack_f32x8(g[v]);
                let bv = unpack_f32x8(b[v]);
                let av = unpack_f32x8(a[v]);
                let d = &mut dst[v * 64..(v + 1) * 64];
                for i in 0..8 {
                    let o = i * 8;
                    d[o..o + 2].copy_from_slice(&half_from_f32(rv[i]).to_ne_bytes());
                    d[o + 2..o + 4].copy_from_slice(&half_from_f32(gv[i]).to_ne_bytes());
                    d[o + 4..o + 6].copy_from_slice(&half_from_f32(bv[i]).to_ne_bytes());
                    d[o + 6..o + 8].copy_from_slice(&half_from_f32(av[i]).to_ne_bytes());
                }
            }
        }
        StoreOp::RgbFff => {
            for v in 0..nvecs {
                let rv = unpack_f32x8(r[v]);
                let gv = unpack_f32x8(g[v]);
                let bv = unpack_f32x8(b[v]);
                let d = &mut dst[v * 96..(v + 1) * 96];
                for i in 0..8 {
                    let o = i * 12;
                    d[o..o + 4].copy_from_slice(&rv[i].to_ne_bytes());
                    d[o + 4..o + 8].copy_from_slice(&gv[i].to_ne_bytes());
                    d[o + 8..o + 12].copy_from_slice(&bv[i].to_ne_bytes());
                }
            }
        }
        StoreOp::RgbaFfff => {
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let t0 = _mm256_unpacklo_ps(r[v], g[v]);
                let t1 = _mm256_unpackhi_ps(r[v], g[v]);
                let t2 = _mm256_unpacklo_ps(b[v], a[v]);
                let t3 = _mm256_unpackhi_ps(b[v], a[v]);
                let a0 = _mm256_shuffle_ps::<0b01_00_01_00>(t0, t2);
                let a1 = _mm256_shuffle_ps::<0b11_10_11_10>(t0, t2);
                let a2 = _mm256_shuffle_ps::<0b01_00_01_00>(t1, t3);
                let a3 = _mm256_shuffle_ps::<0b11_10_11_10>(t1, t3);
                store_f32x8_to_bytes(_mm256_permute2f128_ps::<0x20>(a0, a1), &mut chunks[4 * v]);
                store_f32x8_to_bytes(
                    _mm256_permute2f128_ps::<0x20>(a2, a3),
                    &mut chunks[4 * v + 1],
                );
                store_f32x8_to_bytes(
                    _mm256_permute2f128_ps::<0x31>(a0, a1),
                    &mut chunks[4 * v + 2],
                );
                store_f32x8_to_bytes(
                    _mm256_permute2f128_ps::<0x31>(a2, a3),
                    &mut chunks[4 * v + 3],
                );
            }
        }
    }
}

/// AVX2-accelerated equivalent of `crate::transform::transform`, bit-exact across
/// all 42 `PixelFormat` values, all 3 `AlphaFormat` modes, and all ICC profiles.
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
pub fn transform_avx2<'a>(
    buffers: PixelBuffers<'_>,
    src_fmt: PixelFormat,
    src_alpha: AlphaFormat,
    src_profile: &'a ProfileRef<'a>,
    dst_fmt: PixelFormat,
    dst_alpha: AlphaFormat,
    dst_profile: &'a ProfileRef<'a>,
    same_profile: bool,
    npixels: usize,
) -> bool {
    let Some(compiled) = build_program(
        &buffers,
        src_fmt,
        src_alpha,
        src_profile,
        dst_fmt,
        dst_alpha,
        dst_profile,
        same_profile,
        npixels,
    ) else {
        return false;
    };

    if npixels == 0 {
        return true;
    }

    let active_ops = &compiled.prog.ops[..compiled.prog.len];
    let load_op = compiled.load_op;
    let store_op = compiled.store_op;
    let src_bpp = compiled.src_bpp;
    let dst_bpp = compiled.dst_bpp;

    let zero = _mm256_setzero_ps();
    let mut r = [zero; BLOCK_VECS];
    let mut g = [zero; BLOCK_VECS];
    let mut b = [zero; BLOCK_VECS];
    let mut a = [zero; BLOCK_VECS];

    match buffers {
        PixelBuffers::Separate { src, dst } => {
            let mut done = 0usize;
            while npixels - done >= BLOCK_PIXELS {
                let s = &src[done * src_bpp..(done + BLOCK_PIXELS) * src_bpp];
                let d = &mut dst[done * dst_bpp..(done + BLOCK_PIXELS) * dst_bpp];
                exec_load_block(load_op, s, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, d, BLOCK_VECS, &r, &g, &b, &a);
                done += BLOCK_PIXELS;
            }
            let rem = npixels - done;
            let full_vecs = rem / LANES;
            if full_vecs > 0 {
                let count = full_vecs * LANES;
                let s = &src[done * src_bpp..(done + count) * src_bpp];
                let d = &mut dst[done * dst_bpp..(done + count) * dst_bpp];
                exec_load_block(load_op, s, full_vecs, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, full_vecs, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, d, full_vecs, &r, &g, &b, &a);
                done += count;
            }
            let tail = npixels - done;
            if tail > 0 {
                let mut tmp = [0u8; 16 * LANES];
                let src_tail = tail * src_bpp;
                let dst_tail = tail * dst_bpp;
                tmp[..src_tail].copy_from_slice(&src[done * src_bpp..done * src_bpp + src_tail]);
                exec_load_block(load_op, &tmp, 1, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, 1, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, &mut tmp, 1, &r, &g, &b, &a);
                dst[done * dst_bpp..done * dst_bpp + dst_tail].copy_from_slice(&tmp[..dst_tail]);
            }
        }
        PixelBuffers::InPlace(buf) => {
            let mut done = 0usize;
            while npixels - done >= BLOCK_PIXELS {
                let chunk = &mut buf[done * src_bpp..(done + BLOCK_PIXELS) * src_bpp];
                exec_load_block(load_op, chunk, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, chunk, BLOCK_VECS, &r, &g, &b, &a);
                done += BLOCK_PIXELS;
            }
            let rem = npixels - done;
            let full_vecs = rem / LANES;
            if full_vecs > 0 {
                let count = full_vecs * LANES;
                let chunk = &mut buf[done * src_bpp..(done + count) * src_bpp];
                exec_load_block(load_op, chunk, full_vecs, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, full_vecs, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, chunk, full_vecs, &r, &g, &b, &a);
                done += count;
            }
            let tail = npixels - done;
            if tail > 0 {
                let mut tmp = [0u8; 16 * LANES];
                let tail_bytes = tail * src_bpp;
                let off = done * src_bpp;
                tmp[..tail_bytes].copy_from_slice(&buf[off..off + tail_bytes]);
                exec_load_block(load_op, &tmp, 1, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, 1, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, &mut tmp, 1, &r, &g, &b, &a);
                buf[off..off + tail_bytes].copy_from_slice(&tmp[..tail_bytes]);
            }
        }
    }

    true
}
