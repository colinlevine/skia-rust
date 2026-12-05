//! JSON numeric conversion and property-scaling helpers
//! (`modules/skottie/src/SkottieJson.cpp`, `SkottieProperty.cpp`).

/// Matches `ParseIntegral<int>(v, &i)` in `SkottieJson.cpp`.
#[inline]
pub fn parse_i32_from_f64(dbl: f64) -> Option<i32> {
    if dbl > (i32::MAX as f64) || dbl < (i32::MIN as f64) {
        return None;
    }
    Some(dbl as i32)
}

/// Matches `ParseIntegral<size_t>(v, &sz)` in `SkottieJson.cpp` on 64-bit platforms.
///
/// Note: in C++ `(double)std::numeric_limits<size_t>::max()` rounds up to `2^64`
/// (`18446744073709551616.0`), so `dbl > max` is checked against `usize::MAX as f64`.
#[inline]
pub fn parse_usize_from_f64(dbl: f64) -> Option<usize> {
    if dbl > (usize::MAX as f64) || dbl < 0.0 {
        return None;
    }
    Some(dbl as usize)
}

/// Converts normalized `[0..1]` SG opacity to Lottie `[0..100]` percent.
#[inline]
pub fn opacity_to_percent(alpha: f32) -> f32 {
    alpha * 100.0
}

/// Converts Lottie `[0..100]` percent to normalized `[0..1]` SG opacity.
#[inline]
pub fn percent_to_opacity(pct: f32) -> f32 {
    pct / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_integral() {
        assert_eq!(parse_i32_from_f64(0.0), Some(0));
        assert_eq!(parse_i32_from_f64(-42.9), Some(-42));
        assert_eq!(parse_i32_from_f64(i32::MAX as f64), Some(i32::MAX));
        assert_eq!(parse_i32_from_f64(i32::MIN as f64), Some(i32::MIN));
        assert_eq!(parse_i32_from_f64((i32::MAX as f64) + 1.0), None);
        assert_eq!(parse_i32_from_f64((i32::MIN as f64) - 1.0), None);

        assert_eq!(parse_usize_from_f64(0.0), Some(0));
        assert_eq!(parse_usize_from_f64(17.0), Some(17));
        assert_eq!(parse_usize_from_f64(-1.0), None);
    }

    #[test]
    fn test_opacity_conversion() {
        assert_eq!(opacity_to_percent(0.5), 50.0);
        assert_eq!(percent_to_opacity(75.0), 0.75);
    }
}
