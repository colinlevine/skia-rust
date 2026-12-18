//! Bit-exact `highp` (`f32` / `i32` / `u32` / IEEE 754 `f16`) math, transcendental,
//! transfer-function, and pixel-format primitives matching `src/opts/SkRasterPipeline_opts.h`.

use crate::ops::{GatherDesc, TransferFn, HIGHP_N};

pub const SK_FLOAT_PI: f32 = core::f32::consts::PI;

/// Multiply-add matching AVX2 `_mm256_fmadd_ps(f, m, a)`.
#[inline(always)]
pub fn mad(f: f32, m: f32, a: f32) -> f32 {
    f.mul_add(m, a)
}

/// Negative multiply-add matching AVX2 `_mm256_fnmadd_ps(f, m, a)`.
#[inline(always)]
pub fn nmad(f: f32, m: f32, a: f32) -> f32 {
    (-f).mul_add(m, a)
}

/// `min(a, b)` matching x86 `_mm256_min_ps` (second operand wins on NaN).
#[inline(always)]
pub fn min_f(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

/// `max(a, b)` matching x86 `_mm256_max_ps` (second operand wins on NaN).
#[inline(always)]
pub fn max_f(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

/// Clamp `v` to `[0.0, 1.0]` matching `clamp_01_(v) = min(max(0.0f, v), 1.0f)`.
#[inline(always)]
pub fn clamp_01_f(v: f32) -> f32 {
    min_f(max_f(0.0, v), 1.0)
}

/// Exclusive clamp to `(0, limit)` matching `clamp_ex(v, limit)`.
#[inline(always)]
pub fn clamp_ex_f(v: f32, limit: f32) -> f32 {
    let inclusive_z = f32::MIN_POSITIVE;
    let inclusive_l = if limit > inclusive_z {
        f32::from_bits(limit.to_bits().wrapping_sub(1))
    } else {
        inclusive_z
    };
    min_f(max_f(inclusive_z, v), inclusive_l)
}

/// Bitwise float absolute value matching `abs_(F)`.
#[inline(always)]
pub fn abs_f(v: f32) -> f32 {
    f32::from_bits(v.to_bits() & 0x7fff_ffff)
}

#[inline(always)]
pub fn floor_f(v: f32) -> f32 {
    v.floor()
}

#[inline(always)]
pub fn ceil_f(v: f32) -> f32 {
    v.ceil()
}

#[inline(always)]
pub fn fract_f(v: f32) -> f32 {
    v - v.floor()
}

#[inline(always)]
pub fn sqrt_f(v: f32) -> f32 {
    v.sqrt()
}

#[inline(always)]
pub fn rcp_fast(v: f32) -> f32 {
    1.0 / v
}

#[inline(always)]
pub fn rcp_precise(v: f32) -> f32 {
    1.0 / v
}

#[inline(always)]
pub fn rsqrt_f(v: f32) -> f32 {
    1.0 / v.sqrt()
}

/// Round to nearest integer (ties to even), matching x86 `_mm256_cvtps_epi32` / ARM64 `vcvtnq_s32_f32`.
///
/// Uses the IEEE-754 magic-add (`+ 1.5 * 2^23 = 12582912.0`, bits `0x4b40_0000`) fast path for
/// `|v| <= 4_194_303.0` (`2^22 - 1`), which stays strictly inside `[2^23, 2^24)` (ULP == 1.0)
/// and is bit-exact with `v.round_ties_even() as i32` across every finite, signed, and tie value.
#[inline(always)]
pub fn iround_i32(v: f32) -> i32 {
    if abs_f(v) <= 4_194_303.0 {
        const MAGIC_F: f32 = 12_582_912.0; // 1.5 * 2^23
        const MAGIC_BITS: u32 = 0x4b40_0000;
        (v + MAGIC_F).to_bits().wrapping_sub(MAGIC_BITS) as i32
    } else {
        v.round_ties_even() as i32
    }
}

/// Round to nearest `u32` (ties to even), matching `round(F)`.
#[inline(always)]
pub fn round_u32(v: f32) -> u32 {
    (v.round_ties_even() as i32) as u32
}

/// Truncate float to `u32` via signed `i32`, matching `trunc_(F)`.
#[inline(always)]
pub fn trunc_u32(v: f32) -> u32 {
    (v as i32) as u32
}

/// Convert float to clamped rounded unorm integer matching `to_unorm(v, scale, bias, maxI)`.
///
/// Uses the IEEE-754 magic-add (`+ 1.5 * 2^23 = 12582912.0`, bits `0x4b40_0000`) trick
/// on `clamped` in `[0.0, max_i]` (`max_i <= 65535 < 2^22`), which is provably bit-exact
/// round-ties-to-even (matching x86 `vcvtps2dq`) and auto-vectorizes to `vaddps + vpsubd`
/// with zero scalar fallback.
#[inline(always)]
pub fn to_unorm(v: f32, scale: f32, bias: f32, max_i: i32) -> u32 {
    let clamped = min_f(max_f(0.0, mad(v, scale, bias)), max_i as f32);
    const MAGIC_F: f32 = 12_582_912.0; // 1.5 * 2^23
    const MAGIC_BITS: u32 = 0x4b40_0000;
    (clamped + MAGIC_F).to_bits().wrapping_sub(MAGIC_BITS)
}

/// Convert float in `[0, 1]` to clamped rounded unorm integer in `[0, scale]`.
#[inline(always)]
pub fn to_unorm_simple(v: f32, scale: i32) -> u32 {
    to_unorm(v, scale as f32, 0.0, scale)
}

#[inline(always)]
pub fn inv_f(x: f32) -> f32 {
    1.0 - x
}

#[inline(always)]
pub fn two_f(x: f32) -> f32 {
    x + x
}

#[inline(always)]
pub fn lerp_f(from: f32, to: f32, t: f32) -> f32 {
    mad(to - from, t, from)
}

#[inline(always)]
pub fn strip_sign(x: f32) -> (f32, u32) {
    let bits = x.to_bits();
    let sign = bits & 0x8000_0000;
    (f32::from_bits(bits ^ sign), sign)
}

#[inline(always)]
pub fn apply_sign(x: f32, sign: u32) -> f32 {
    f32::from_bits(sign | x.to_bits())
}

#[inline(always)]
pub fn cond_mask(cond: bool) -> i32 {
    if cond { -1 } else { 0 }
}

/// Bitmask select matching x86 `_mm256_blendv_ps` (checks sign bit of `c`).
#[inline(always)]
pub fn if_then_else_f(c: i32, t: f32, e: f32) -> f32 {
    if c < 0 { t } else { e }
}

/// Bitmask select matching x86 `_mm256_blendv_ps` for `i32` (checks sign bit of `c`).
#[inline(always)]
pub fn if_then_else_i32(c: i32, t: i32, e: i32) -> i32 {
    if c < 0 { t } else { e }
}

// ============================================================================
// Exact `SkRasterPipeline_opts.h` transcendental & exponential approximations
// ============================================================================

/// Fast approximate `log2(x)` matching `SkRasterPipeline_opts.h` line 1711.
#[inline(always)]
pub fn approx_log2(x: f32) -> f32 {
    let bits = x.to_bits();
    let e = ((bits as i32) as f32) * (1.0 / ((1u32 << 23) as f32));
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f00_0000);
    nmad(m, 1.498030302_f32, e - 124.225514990_f32) - 1.725879990_f32 / (0.3520887068_f32 + m)
}

/// Fast approximate `ln(x)` matching `SkRasterPipeline_opts.h` line 1721.
#[inline(always)]
pub fn approx_log(x: f32) -> f32 {
    const LN2: f32 = 0.69314718_f32;
    LN2 * approx_log2(x)
}

/// Fast approximate `2^x` matching `SkRasterPipeline_opts.h` line 1726.
#[inline(always)]
pub fn approx_pow2(x: f32) -> f32 {
    const K_INFINITY_BITS: f32 = 0x7f80_0000u32 as f32;
    let f = fract_f(x);
    let mut approx = nmad(f, 1.490129070_f32, x + 121.274057500_f32);
    approx += 27.728023300_f32 / (4.84252568_f32 - f);
    approx *= (1u32 << 23) as f32;
    approx = min_f(max_f(approx, 0.0), K_INFINITY_BITS);
    f32::from_bits(round_u32(approx))
}

/// Fast approximate `exp(x)` matching `SkRasterPipeline_opts.h` line 1738.
#[inline(always)]
pub fn approx_exp(x: f32) -> f32 {
    const LOG2_E: f32 = 1.4426950408889634074_f32;
    approx_pow2(LOG2_E * x)
}

/// Fast approximate `x^y` matching `SkRasterPipeline_opts.h` line 1743.
#[inline(always)]
pub fn approx_powf(x: f32, y: f32) -> f32 {
    if x == 0.0 || x == 1.0 {
        x
    } else {
        approx_pow2(approx_log2(x) * y)
    }
}

/// Degree-5 minimax polynomial for `sin(x * 2 * pi)` on `[-1/4, 1/4]` (`SkRasterPipeline_opts.h` line 2201).
#[inline(always)]
pub fn sin5q_f(x: f32) -> f32 {
    const A: f32 = 6.28230858_f32;
    const B: f32 = -41.1693687_f32;
    const C: f32 = 74.4388885_f32;
    let x2 = x * x;
    x * mad(mad(x2, C, B), x2, A)
}

#[inline(always)]
pub fn sin_f(mut x: f32) -> f32 {
    const ONE_OVER_PI2: f32 = 1.0 / (2.0 * SK_FLOAT_PI);
    x = mad(x, -ONE_OVER_PI2, 0.25);
    x = 0.25 - abs_f(x - floor_f(x + 0.5));
    sin5q_f(x)
}

#[inline(always)]
pub fn cos_f(x: f32) -> f32 {
    const ONE_OVER_PI2: f32 = 1.0 / (2.0 * SK_FLOAT_PI);
    let fl = floor_f(mad(x, ONE_OVER_PI2, 0.5));
    let t = x.mul_add(ONE_OVER_PI2, -fl);
    sin5q_f(0.25 - abs_f(t))
}

#[inline(always)]
pub fn tan_f(mut x: f32) -> f32 {
    const PI: f32 = SK_FLOAT_PI;
    x = mad(fract_f(mad(x, 1.0 / PI, 0.5)), PI, -PI / 2.0);
    let neg = x < 0.0;
    if neg {
        x = -x;
    }
    let use_quotient = x > (PI / 8.0);
    if use_quotient {
        x -= PI / 4.0;
    }
    const C4: f32 = 62.0 / 2835.0;
    const C3: f32 = 17.0 / 315.0;
    const C2: f32 = 2.0 / 15.0;
    const C1: f32 = 1.0 / 3.0;
    const C0: f32 = 1.0;
    let x2 = x * x;
    x *= mad(x2, mad(x2, mad(x2, mad(x2, C4, C3), C2), C1), C0);
    if use_quotient {
        x = (1.0 + x) / (1.0 - x);
    }
    if neg {
        x = -x;
    }
    x
}

#[inline(always)]
pub fn approx_atan_unit(x: f32) -> f32 {
    const C4: f32 = 0.14130025741326729_f32;
    const C3: f32 = -0.34312835980675116_f32;
    const C2: f32 = -0.016172900528248768_f32;
    const C1: f32 = 1.0037696976200385_f32;
    const C0: f32 = -0.00014758242182738969_f32;
    mad(x, mad(x, mad(x, mad(x, C4, C3), C2), C1), C0)
}

#[inline(always)]
pub fn atan_f(mut x: f32) -> f32 {
    let neg = x < 0.0;
    if neg {
        x = -x;
    }
    let flip = x > 1.0;
    if flip {
        x = 1.0 / x;
    }
    x = approx_atan_unit(x);
    if flip {
        x = SK_FLOAT_PI / 2.0 - x;
    }
    if neg {
        x = -x;
    }
    x
}

#[inline(always)]
pub fn asin_f(mut x: f32) -> f32 {
    let neg = x < 0.0;
    if neg {
        x = -x;
    }
    const C3: f32 = -0.018_729_3;
    const C2: f32 = 0.074_261_0;
    const C1: f32 = -0.212_114_4;
    const C0: f32 = 1.570_728_8;
    let poly = mad(x, mad(x, mad(x, C3, C2), C1), C0);
    x = nmad(sqrt_f(1.0 - x), poly, SK_FLOAT_PI / 2.0);
    if neg {
        x = -x;
    }
    x
}

#[inline(always)]
pub fn acos_f(x: f32) -> f32 {
    SK_FLOAT_PI / 2.0 - asin_f(x)
}

#[inline(always)]
pub fn atan2_f(y0: f32, x0: f32) -> f32 {
    let flip = abs_f(y0) > abs_f(x0);
    let y = if flip { x0 } else { y0 };
    let x = if flip { y0 } else { x0 };
    let mut arg = y / x;

    let neg = arg < 0.0;
    if neg {
        arg = -arg;
    }

    let mut r = approx_atan_unit(arg);
    if flip {
        r = SK_FLOAT_PI / 2.0 - r;
    }
    if neg {
        r = -r;
    }

    if y0 >= 0.0 && x0 < 0.0 {
        r += SK_FLOAT_PI;
    }
    if y0 < 0.0 && x0 <= 0.0 {
        r -= SK_FLOAT_PI;
    }
    r
}

// ============================================================================
// Exact IEEE 754 binary16 (half-float) conversions matching F16C / ARM64
// ============================================================================

/// Convert IEEE 754 binary16 (`u16`) to `f32`, bit-exact with x86 `vcvtph2ps` / ARM64 `vcvt_f32_f16`.
#[inline(always)]
pub fn from_half(h: u16) -> f32 {
    let sign = ((h as u32) & 0x8000) << 16;
    let exp = ((h >> 10) & 0x1F) as u32;
    let mant = (h & 0x03FF) as u32;

    if exp == 0 {
        if mant == 0 {
            f32::from_bits(sign)
        } else {
            // Subnormal half: normalize to binary32 normal.
            let mut m = mant;
            let mut e: u32 = 127 - 15 + 1;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            f32::from_bits(sign | (e << 23) | (m << 13))
        }
    } else if exp == 31 {
        if mant == 0 {
            f32::from_bits(sign | 0x7F80_0000)
        } else {
            // Quiet NaN preserving payload bits.
            f32::from_bits(sign | 0x7FC0_0000 | (mant << 13))
        }
    } else {
        f32::from_bits(sign | ((exp + (127 - 15)) << 23) | (mant << 13))
    }
}

/// Convert `f32` to IEEE 754 binary16 (`u16`) with round-to-nearest-even,
/// bit-exact with x86 `vcvtps2ph` / ARM64 `vcvt_f16_f32`.
#[inline(always)]
pub fn to_half(f: f32) -> u16 {
    let bits = f.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mant = bits & 0x007F_FFFF;

    if exp == 255 {
        if mant == 0 {
            // +/- Infinity
            return sign | 0x7C00;
        }
        // Quiet NaN preserving payload bits
        return sign | 0x7E00 | ((mant >> 13) as u16);
    }

    if exp > 142 {
        // Overflow to +/- Infinity
        return sign | 0x7C00;
    }

    if exp >= 113 {
        // Normal half range (unbiased exponent -14..=15)
        let h_exp = (exp - 112) as u32;
        let h_mant = mant >> 13;
        let rem = mant & 0x1FFF;
        let round_up = rem > 0x1000 || (rem == 0x1000 && (h_mant & 1) != 0);
        let mut h = (h_exp << 10) | h_mant;
        if round_up {
            h += 1;
        }
        return sign | (h as u16);
    }

    if exp >= 102 {
        // Subnormal half range (unbiased exponent -25..=-15)
        let shift = (113 - exp) as u32; // 1..=11
        let total_shift = 13 + shift; // 14..=24
        let full_mant = 0x0080_0000 | mant;
        let h_mant = full_mant >> total_shift;
        let half = 1u32 << (total_shift - 1);
        let rem = full_mant & ((1u32 << total_shift) - 1);
        let round_up = rem > half || (rem == half && (h_mant & 1) != 0);
        let mut h = h_mant;
        if round_up {
            h += 1;
        }
        return sign | (h as u16);
    }

    // Underflow to +/- 0.0
    sign
}

// ============================================================================
// Transfer functions (`skcms_TransferFunction`)
// ============================================================================

#[inline(always)]
pub fn eval_parametric(tf: &TransferFn, v: f32) -> f32 {
    let (v, sign) = strip_sign(v);
    let r = if v <= tf.d {
        mad(tf.c, v, tf.f)
    } else {
        approx_powf(mad(tf.a, v, tf.b), tf.g) + tf.e
    };
    apply_sign(r, sign)
}

#[inline(always)]
pub fn eval_gamma(g: f32, v: f32) -> f32 {
    let (v, sign) = strip_sign(v);
    apply_sign(approx_powf(v, g), sign)
}

#[inline(always)]
pub fn eval_pqish(tf: &TransferFn, v: f32) -> f32 {
    let (v, sign) = strip_sign(v);
    let vc = approx_powf(v, tf.c);
    let r = approx_powf(max_f(mad(tf.b, vc, tf.a), 0.0) / mad(tf.e, vc, tf.d), tf.f);
    apply_sign(r, sign)
}

#[inline(always)]
pub fn eval_hlgish(tf: &TransferFn, v: f32) -> f32 {
    let (v, sign) = strip_sign(v);
    let r_p = tf.a;
    let g_p = tf.b;
    let a_p = tf.c;
    let b_p = tf.d;
    let c_p = tf.e;
    let k_p = tf.f + 1.0;

    let r = if v * r_p <= 1.0 {
        approx_powf(v * r_p, g_p)
    } else {
        approx_exp((v - c_p) * a_p) + b_p
    };
    k_p * apply_sign(r, sign)
}

#[inline(always)]
pub fn eval_hlginvish(tf: &TransferFn, v: f32) -> f32 {
    let (mut v, sign) = strip_sign(v);
    let r_p = tf.a;
    let g_p = tf.b;
    let a_p = tf.c;
    let b_p = tf.d;
    let c_p = tf.e;
    let k_p = tf.f + 1.0;

    v /= k_p;
    let r = if v <= 1.0 {
        r_p * approx_powf(v, g_p)
    } else {
        a_p * approx_log(v - b_p) + c_p
    };
    apply_sign(r, sign)
}

// ============================================================================
// CSS color & misc helpers
// ============================================================================

#[inline(always)]
pub fn mod_f(x: f32, y: f32) -> f32 {
    nmad(y, floor_f(x * (1.0 / y)), x)
}

#[inline(always)]
pub fn css_hsl_to_srgb_scalar(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = mod_f(h, 360.0);
    let s = s * 0.01;
    let l = l * 0.01;
    let k0 = mod_f(0.0 + h * (1.0 / 30.0), 12.0);
    let k1 = mod_f(8.0 + h * (1.0 / 30.0), 12.0);
    let k2 = mod_f(4.0 + h * (1.0 / 30.0), 12.0);
    let a = s * min_f(l, 1.0 - l);
    (
        l - a * max_f(-1.0, min_f(min_f(k0 - 3.0, 9.0 - k0), 1.0)),
        l - a * max_f(-1.0, min_f(min_f(k1 - 3.0, 9.0 - k1), 1.0)),
        l - a * max_f(-1.0, min_f(min_f(k2 - 3.0, 9.0 - k2), 1.0)),
    )
}

#[inline(always)]
pub fn bicubic_wts(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    mad(t, mad(t, mad(t, d, c), b), a)
}

#[inline(always)]
pub fn alpha_coverage_from_rgb_coverage(a: f32, da: f32, cr: f32, cg: f32, cb: f32) -> f32 {
    if a < da {
        min_f(cr, min_f(cg, cb))
    } else {
        max_f(cr, max_f(cg, cb))
    }
}

#[inline(always)]
pub fn compute_perlin_vector(sample: u32, x: f32, y: f32) -> f32 {
    #[cfg(target_endian = "big")]
    let (sample_lo, sample_hi) = (sample >> 16, sample & 0xFFFF);
    #[cfg(target_endian = "little")]
    let (sample_lo, sample_hi) = (sample & 0xFFFF, sample >> 16);

    let vec_x = mad(sample_lo as f32, 2.0 / 65535.0, -1.0);
    let vec_y = mad(sample_hi as f32, 2.0 / 65535.0, -1.0);
    mad(vec_x, x, vec_y * y)
}

// ============================================================================
// Pixel format unpack / pack helpers (`SkRasterPipeline_opts.h` lines 2109-2178)
// ============================================================================

#[inline(always)]
pub fn from_byte(b: u8) -> f32 {
    (b as f32) * (1.0 / 255.0)
}

#[inline(always)]
pub fn from_short(s: u16) -> f32 {
    (s as f32) * (1.0 / 65535.0)
}

#[inline(always)]
pub fn from_565(px: u16) -> (f32, f32, f32) {
    let wide = px as u32;
    let r = ((wide & (31 << 11)) as f32) * (1.0 / ((31 << 11) as f32));
    let g = ((wide & (63 << 5)) as f32) * (1.0 / ((63 << 5) as f32));
    let b = ((wide & 31) as f32) * (1.0 / 31.0);
    (r, g, b)
}

#[inline(always)]
pub fn from_4444(px: u16) -> (f32, f32, f32, f32) {
    let wide = px as u32;
    let r = ((wide & (15 << 12)) as f32) * (1.0 / ((15 << 12) as f32));
    let g = ((wide & (15 << 8)) as f32) * (1.0 / ((15 << 8) as f32));
    let b = ((wide & (15 << 4)) as f32) * (1.0 / ((15 << 4) as f32));
    let a = ((wide & 15) as f32) * (1.0 / 15.0);
    (r, g, b, a)
}

#[inline(always)]
pub fn from_8888(px: u32) -> (f32, f32, f32, f32) {
    let r = ((px & 0xFF) as f32) * (1.0 / 255.0);
    let g = (((px >> 8) & 0xFF) as f32) * (1.0 / 255.0);
    let b = (((px >> 16) & 0xFF) as f32) * (1.0 / 255.0);
    let a = ((px >> 24) as f32) * (1.0 / 255.0);
    (r, g, b, a)
}

#[inline(always)]
pub fn from_88(px: u16) -> (f32, f32) {
    let wide = px as u32;
    let r = ((wide & 0xFF) as f32) * (1.0 / 255.0);
    let g = (((wide >> 8) & 0xFF) as f32) * (1.0 / 255.0);
    (r, g)
}

#[inline(always)]
pub fn from_1010102(rgba: u32) -> (f32, f32, f32, f32) {
    let r = ((rgba & 0x3FF) as f32) * (1.0 / 1023.0);
    let g = (((rgba >> 10) & 0x3FF) as f32) * (1.0 / 1023.0);
    let b = (((rgba >> 20) & 0x3FF) as f32) * (1.0 / 1023.0);
    let a = ((rgba >> 30) as f32) * (1.0 / 3.0);
    (r, g, b, a)
}

#[inline(always)]
pub fn from_1010102_xr(rgba: u32) -> (f32, f32, f32, f32) {
    let r = (((rgba & 0x3FF) as f32) - 384.0) * (1.0 / 510.0);
    let g = ((((rgba >> 10) & 0x3FF) as f32) - 384.0) * (1.0 / 510.0);
    let b = ((((rgba >> 20) & 0x3FF) as f32) - 384.0) * (1.0 / 510.0);
    let a = ((rgba >> 30) as f32) * (1.0 / 3.0);
    (r, g, b, a)
}

#[inline(always)]
pub fn from_10101010_xr(px: u64) -> (f32, f32, f32, f32) {
    let r = ((((px >> 6) & 0x3FF) as f32) - 384.0) * (1.0 / 510.0);
    let g = ((((px >> 22) & 0x3FF) as f32) - 384.0) * (1.0 / 510.0);
    let b = ((((px >> 38) & 0x3FF) as f32) - 384.0) * (1.0 / 510.0);
    let a = ((((px >> 54) & 0x3FF) as f32) - 384.0) * (1.0 / 510.0);
    (r, g, b, a)
}

#[inline(always)]
pub fn from_10x6(px: u64) -> (f32, f32, f32, f32) {
    let r = (((px >> 6) & 0x3FF) as f32) * (1.0 / 1023.0);
    let g = (((px >> 22) & 0x3FF) as f32) * (1.0 / 1023.0);
    let b = (((px >> 38) & 0x3FF) as f32) * (1.0 / 1023.0);
    let a = (((px >> 54) & 0x3FF) as f32) * (1.0 / 1023.0);
    (r, g, b, a)
}

#[inline(always)]
pub fn from_1616(px: u32) -> (f32, f32) {
    let r = ((px & 0xFFFF) as f32) * (1.0 / 65535.0);
    let g = (((px >> 16) & 0xFFFF) as f32) * (1.0 / 65535.0);
    (r, g)
}

#[inline(always)]
pub fn from_16161616(px: u64) -> (f32, f32, f32, f32) {
    let r = ((px & 0xFFFF) as f32) * (1.0 / 65535.0);
    let g = (((px >> 16) & 0xFFFF) as f32) * (1.0 / 65535.0);
    let b = (((px >> 32) & 0xFFFF) as f32) * (1.0 / 65535.0);
    let a = (((px >> 48) & 0xFFFF) as f32) * (1.0 / 65535.0);
    (r, g, b, a)
}

/// Compute clamped linear texel indices matching `ix_and_ptr` (`SkRasterPipeline_opts.h` line 2349).
#[inline(always)]
pub fn compute_gather_indices(
    desc: &GatherDesc,
    x: &[f32; HIGHP_N],
    y: &[f32; HIGHP_N],
    count: usize,
) -> [u32; HIGHP_N] {
    let round_down = u32::from(desc.round_down_at_integer);
    let stride = desc.stride as u32;
    let mut ix = [0u32; HIGHP_N];
    for i in 0..count {
        let cx = clamp_ex_f(x[i], desc.width);
        let cy = clamp_ex_f(y[i], desc.height);
        let rx = f32::from_bits(cx.to_bits().wrapping_sub(round_down));
        let ry = f32::from_bits(cy.to_bits().wrapping_sub(round_down));
        let tx = trunc_u32(rx);
        let ty = trunc_u32(ry);
        ix[i] = ty.wrapping_mul(stride).wrapping_add(tx);
    }
    ix
}
