//! Portable math approximations and IEEE-754 half-float conversions matching
//! `modules/skcms/skcms.cc` and `modules/skcms/src/Transform_inl.h`.

/// Matches `skcms_internals.h` `fabsf_`.
#[inline(always)]
pub fn fabsf_(x: f32) -> f32 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

/// Matches `skcms.cc` `fmaxf_`.
#[inline(always)]
pub fn fmaxf_(x: f32, y: f32) -> f32 {
    if x > y {
        x
    } else {
        y
    }
}

/// Matches `skcms.cc` `fminf_`.
#[inline(always)]
pub fn fminf_(x: f32, y: f32) -> f32 {
    if x < y {
        x
    } else {
        y
    }
}

/// Matches `Transform_inl.h` `min_`: `if_then_else(x > y, y, x)`.
/// Preserves exact NaN semantics used by `clamp` (`max_(0, min_(NaN, 1)) == 0`).
#[inline(always)]
pub fn min_f(x: f32, y: f32) -> f32 {
    if x > y {
        y
    } else {
        x
    }
}

/// Matches `Transform_inl.h` `max_`: `if_then_else(x < y, y, x)`.
#[inline(always)]
pub fn max_f(x: f32, y: f32) -> f32 {
    if x < y {
        y
    } else {
        x
    }
}

/// Matches `skcms.cc` `isfinitef_`.
#[inline(always)]
pub fn isfinitef_(x: f32) -> bool {
    0.0f32 == x * 0.0f32
}

/// Matches `skcms.cc` / `Transform_inl.h` `minus_1_ulp`.
#[inline(always)]
pub fn minus_1_ulp(x: f32) -> f32 {
    f32::from_bits(x.to_bits().wrapping_sub(1))
}

/// Matches `Transform_inl.h` `strip_sign`.
#[inline(always)]
pub fn strip_sign(x: f32) -> (f32, u32) {
    let bits = x.to_bits();
    let sign = bits & 0x8000_0000;
    (f32::from_bits(bits ^ sign), sign)
}

/// Matches `Transform_inl.h` `apply_sign`.
#[inline(always)]
pub fn apply_sign(x: f32, sign: u32) -> f32 {
    f32::from_bits(sign | x.to_bits())
}

/// Matches `skcms.cc` `log2f_` and `Transform_inl.h` `approx_log2`.
#[inline(always)]
pub fn log2f_(x: f32) -> f32 {
    let bits = x.to_bits() as i32;
    let e = (bits as f32) * (1.0f32 / (1u32 << 23) as f32);
    let m = f32::from_bits(((bits & 0x007f_ffff) | 0x3f00_0000) as u32);

    e - 124.225514990f32
        - 1.498030302f32 * m
        - 1.725879990f32 / (0.3520887068f32 + m)
}

/// Matches `skcms.cc` `logf_` and `Transform_inl.h` `approx_log`.
#[inline(always)]
pub fn logf_(x: f32) -> f32 {
    const LN2: f32 = 0.69314718f32;
    LN2 * log2f_(x)
}

/// Matches `skcms.cc` `exp2f_` (scalar helper with explicit range clamping).
#[inline(always)]
pub fn exp2f_(x: f32) -> f32 {
    if x > 128.0f32 {
        return f32::INFINITY;
    } else if x < -127.0f32 {
        return 0.0f32;
    }
    let fract = x - x.floor();

    let fbits = (1.0f32 * (1u32 << 23) as f32)
        * (x + 121.274057500f32
            - 1.490129070f32 * fract
            + 27.728023300f32 / (4.84252568f32 - fract));

    if fbits >= (i32::MAX as f32) {
        return f32::INFINITY;
    } else if fbits < 0.0f32 {
        return 0.0f32;
    }

    let bits = fbits as i32;
    f32::from_bits(bits as u32)
}

/// Matches `skcms.cc` exported `powf_`.
#[inline]
pub fn powf_(x: f32, y: f32) -> f32 {
    if x <= 0.0f32 {
        return 0.0f32;
    }
    if x == 1.0f32 {
        return 1.0f32;
    }
    exp2f_(log2f_(x) * y)
}

/// Matches `skcms.cc` `expf_`.
#[inline(always)]
pub fn expf_(x: f32) -> f32 {
    const LOG2_E: f32 = 1.4426950408889634074f32;
    exp2f_(LOG2_E * x)
}

/// Matches `Transform_inl.h` `approx_exp2`.
#[inline(always)]
pub fn approx_exp2(x: f32) -> f32 {
    const F_INF_BITS: f32 = 0x7f80_0000u32 as f32; // 2139095040.0f32
    let fract = x - x.floor();

    let fbits = (1.0f32 * (1u32 << 23) as f32)
        * (x + 121.274057500f32
            - 1.490129070f32 * fract
            + 27.728023300f32 / (4.84252568f32 - fract));
    let clamped = min_f(max_f(fbits, 0.0f32), F_INF_BITS);
    let bits = clamped as i32;
    f32::from_bits(bits as u32)
}

/// Matches `Transform_inl.h` `approx_pow`.
#[inline(always)]
pub fn approx_pow(x: f32, y: f32) -> f32 {
    if x == 0.0f32 || x == 1.0f32 {
        x
    } else {
        approx_exp2(log2f_(x) * y)
    }
}

/// Matches `Transform_inl.h` `approx_exp`.
#[inline(always)]
pub fn approx_exp(x: f32) -> f32 {
    const LOG2_E: f32 = 1.4426950408889634074f32;
    approx_exp2(LOG2_E * x)
}

/// Exact IEEE-754 binary16 -> binary32 conversion, bit-exact with x86-64 F16C
/// `vcvtph2ps` and ARM NEON `vcvt_f32_f16`.
#[inline(always)]
pub fn f32_from_half(h: u16) -> f32 {
    let s = ((h as u32) & 0x8000) << 16;
    let e = ((h as u32) >> 10) & 0x1f;
    let m = (h as u32) & 0x03ff;

    if e == 0 {
        if m == 0 {
            f32::from_bits(s)
        } else {
            // Subnormal half: (-1)^s * m * 2^-24
            let shift = m.leading_zeros() - 21; // in 1..=10
            let exp32 = (113 - shift) << 23;
            let mant32 = ((m << shift) & 0x03ff) << 13;
            f32::from_bits(s | exp32 | mant32)
        }
    } else if e == 31 {
        if m == 0 {
            f32::from_bits(s | 0x7f80_0000)
        } else {
            // Quiet NaN preserving sign and payload (matches x86 vcvtph2ps).
            f32::from_bits(s | 0x7fc0_0000 | (m << 13))
        }
    } else {
        let exp32 = (e + (127 - 15)) << 23;
        f32::from_bits(s | exp32 | (m << 13))
    }
}

/// Exact IEEE-754 binary32 -> binary16 conversion with round-to-nearest-even,
/// bit-exact with x86-64 F16C `vcvtps2ph(..., _MM_FROUND_CUR_DIRECTION)` and
/// ARM NEON `vcvt_f16_f32`.
#[inline(always)]
pub fn half_from_f32(f: f32) -> u16 {
    let bits = f.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;

    if exp == 255 {
        if mant == 0 {
            return sign | 0x7c00; // Inf
        }
        // Quiet NaN preserving top 10 payload bits (matches vcvtps2ph).
        return sign | 0x7e00 | ((mant >> 13) as u16);
    }

    if exp > 142 {
        // Overflow to infinity
        return sign | 0x7c00;
    }

    if exp >= 113 {
        // Normal half-float (unbiased exp in -14..=15)
        let h_exp = (exp - 112) as u32;
        let round_bias = 0x0fffu32 + ((mant >> 13) & 1);
        let rounded = ((h_exp << 23) | mant) + round_bias;
        return sign | ((rounded >> 13) as u16);
    }

    if exp >= 102 {
        // Subnormal half-float (or rounds up to smallest subnormal / normal)
        let sig = 0x0080_0000u32 | mant;
        let shift = (126 - exp) as u32; // in 14..=24
        let half = 1u32 << (shift - 1);
        let mask = (1u32 << shift) - 1;
        let rem = sig & mask;
        let mut h_mant = sig >> shift;
        if rem > half || (rem == half && (h_mant & 1) != 0) {
            h_mant += 1;
        }
        return sign | (h_mant as u16);
    }

    // Underflow to signed zero
    sign
}
