#![forbid(unsafe_code)]

//! Fixed-point 16.16 (`SkFixed`) and 26.6 (`SkFDot6`) arithmetic matching
//! `include/private/SkFixed.h`, `src/core/SkFDot6.h`, and FreeType `FT_MulFix`.

pub const SK_FIXED_1: i32 = 1 << 16;
pub const SK_FIXED_HALF: i32 = 1 << 15;
pub const SK_FIXED_QUARTER: i32 = 1 << 14;
pub const SK_FIXED_MAX: i32 = 0x7FFF_FFFF;

pub const SK_FDOT6_ONE: i32 = 64;
pub const SK_FDOT6_HALF: i32 = 32;

/// Matches `SK_MaxS32FitsInFloat` in `include/private/SkFloatingPoint.h`.
pub const SK_MAX_S32_FITS_IN_FLOAT: i32 = 2_147_483_520;
/// Matches `SK_MinS32FitsInFloat` in `include/private/SkFloatingPoint.h`.
pub const SK_MIN_S32_FITS_IN_FLOAT: i32 = -SK_MAX_S32_FITS_IN_FLOAT;

/// Matches `sk_float_saturate2int(float x)` in `include/private/SkFloatingPoint.h`.
/// Returns `SK_MAX_S32_FITS_IN_FLOAT` for NaN.
#[inline]
pub fn float_saturate_to_int(mut x: f32) -> i32 {
    if x.is_nan() {
        return SK_MAX_S32_FITS_IN_FLOAT;
    }
    let max_f = SK_MAX_S32_FITS_IN_FLOAT as f32;
    let min_f = SK_MIN_S32_FITS_IN_FLOAT as f32;
    if !(x < max_f) {
        x = max_f;
    }
    if !(x > min_f) {
        x = min_f;
    }
    x as i32
}

/// Matches `SkFixedToFloat(x)` / `SkFixedToScalar(x)` on `SkFixed` (`int32_t`).
#[inline]
pub fn fixed_to_scalar(x: i32) -> f32 {
    (x as f32) * 1.525_878_9e-5_f32
}

/// Matches `SkFT_FixedToScalar(FT_Fixed x)` where `FT_Fixed` is `signed long`.
#[inline]
pub fn ft_fixed_to_scalar(x: i64) -> f32 {
    (x as f32) * 1.525_878_9e-5_f32
}

/// Matches `SkScalarToFixed(x)` / `SkFloatToFixed(x)`.
#[inline]
pub fn scalar_to_fixed(x: f32) -> i32 {
    float_saturate_to_int(x * (SK_FIXED_1 as f32))
}

/// Matches `SkFixedRoundToInt(x)`.
#[inline]
pub fn fixed_round_to_int(x: i32) -> i32 {
    x.wrapping_add(SK_FIXED_HALF) >> 16
}

/// Matches `SkFixedFloorToInt(x)`.
#[inline]
pub fn fixed_floor_to_int(x: i32) -> i32 {
    x >> 16
}

/// Matches `SkFixedCeilToInt(x)`.
#[inline]
pub fn fixed_ceil_to_int(x: i32) -> i32 {
    x.wrapping_add(SK_FIXED_1 - 1) >> 16
}

/// Matches `SkFixedToFDot6(x)`.
#[inline]
pub fn fixed_to_fdot6(x: i32) -> i32 {
    x >> 10
}

/// Matches `SkIntToFDot6(x)`.
#[inline]
pub fn int_to_fdot6(x: i32) -> i32 {
    x.wrapping_shl(6)
}

/// Matches `SkFloatToFDot6(x)` / `SkScalarToFDot6(x)` (`(SkFDot6)((x) * 64)`).
#[inline]
pub fn scalar_to_fdot6(x: f32) -> i32 {
    (x * (SK_FDOT6_ONE as f32)) as i32
}

/// Matches `SkFDot6ToFloat(x)` / `SkFDot6ToScalar(x)` (`(float)(x) * 0.015625f`).
#[inline]
pub fn fdot6_to_scalar(x: i32) -> f32 {
    (x as f32) * 0.015_625_f32
}

/// Matches `SkFDot6ToFloat` when given an `FT_Pos` (`i64`) that fits in `i32`.
#[inline]
pub fn ft_pos_fdot6_to_scalar(x: i64) -> f32 {
    (x as f32) * 0.015_625_f32
}

/// Matches `SkFDot6Floor(x)` (`x >> 6`).
#[inline]
pub fn fdot6_floor(x: i32) -> i32 {
    x >> 6
}

/// Matches `SkFDot6Floor` on 64-bit `FT_Pos`.
#[inline]
pub fn ft_pos_fdot6_floor(x: i64) -> i64 {
    x >> 6
}

/// Matches `SkFDot6Ceil(x)`.
#[inline]
pub fn fdot6_ceil(x: i32) -> i32 {
    x.wrapping_add(63) >> 6
}

/// Matches `SkFDot6Round(x)`.
#[inline]
pub fn fdot6_round(x: i32) -> i32 {
    x.wrapping_add(SK_FDOT6_HALF) >> 6
}

/// Matches `SkTFitsIn<int32_t>(v)` / `SkTFitsIn<SkFDot6>(v)`.
#[inline]
pub fn fits_in_i32(v: i64) -> bool {
    v >= (i32::MIN as i64) && v <= (i32::MAX as i64)
}

/// Matches FreeType's `FT_MulFix(a, b)` (`ftcalc.c` 64-bit implementation).
#[inline]
pub fn ft_mul_fix(a: i64, b: i64) -> i64 {
    let ab = (a as i128) * (b as i128);
    let mut s: i128 = 1;
    let abs_ab = if ab < 0 {
        s = -1;
        -ab
    } else {
        ab
    };
    let res = (abs_ab + 0x8000) >> 16;
    (res * s) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_roundtrip_and_rounding() {
        assert_eq!(scalar_to_fixed(1.0), SK_FIXED_1);
        assert_eq!(scalar_to_fixed(-2.5), -163840);
        assert_eq!(fixed_to_scalar(SK_FIXED_1), 1.0);
        assert_eq!(fixed_to_scalar(SK_FIXED_HALF), 0.5);
        assert_eq!(fixed_round_to_int(SK_FIXED_HALF), 1);
        assert_eq!(fixed_round_to_int(SK_FIXED_HALF - 1), 0);
        assert_eq!(fixed_floor_to_int(-1), -1);
        assert_eq!(fixed_ceil_to_int(1), 1);
        assert_eq!(float_saturate_to_int(f32::NAN), SK_MAX_S32_FITS_IN_FLOAT);
        assert_eq!(float_saturate_to_int(1e20), SK_MAX_S32_FITS_IN_FLOAT);
        assert_eq!(float_saturate_to_int(-1e20), SK_MIN_S32_FITS_IN_FLOAT);
    }

    #[test]
    fn fdot6_operations() {
        assert_eq!(int_to_fdot6(10), 640);
        assert_eq!(scalar_to_fdot6(10.5), 672);
        assert_eq!(fdot6_to_scalar(672), 10.5);
        assert_eq!(fixed_to_fdot6(SK_FIXED_1), SK_FDOT6_ONE);
        assert_eq!(fixed_to_fdot6(SK_FIXED_HALF), SK_FDOT6_HALF);
        assert_eq!(fdot6_floor(63), 0);
        assert_eq!(fdot6_floor(-1), -1);
        assert_eq!(fdot6_ceil(1), 1);
        assert_eq!(fdot6_ceil(64), 1);
        assert_eq!(fdot6_round(32), 1);
        assert_eq!(fdot6_round(31), 0);
    }

    #[test]
    fn ft_mul_fix_exact() {
        assert_eq!(ft_mul_fix(2048, 65536), 2048);
        assert_eq!(ft_mul_fix(2048, 32768), 1024);
        assert_eq!(ft_mul_fix(-1000, 65536), -1000);
        assert_eq!(ft_mul_fix(1, 0x8000), 1);
        assert_eq!(ft_mul_fix(-1, 0x8000), -1);
    }
}
