#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia Skottie core, animators, transforms, camera,
//! layer controller / mask / matte logic, blend modes, JSON scalar/vector helpers,
//! and Skottie utility algorithms (`P5.16`).

pub mod blend_modes;
pub mod camera;
pub mod cubic_bezier;
pub mod json_parse;
pub mod keyframe;
pub mod layer;
pub mod shape_interp;
pub mod transform;
pub mod utils;

/// Exact value of Skia's `SK_FloatPI` (`3.14159265f`).
pub const SK_FLOAT_PI: f32 = 3.14159265_f32;

/// Exact value of Skia's `SK_ScalarNearlyZero` (`1.0 / 4096.0`).
pub const SK_SCALAR_NEARLY_ZERO: f32 = 1.0_f32 / (1 << 12) as f32;

/// Matches Skia's `SkDegreesToRadians(degrees)`.
#[inline]
pub fn degrees_to_radians(degrees: f32) -> f32 {
    degrees * (SK_FLOAT_PI / 180.0_f32)
}

/// Matches Skia's `SkRadiansToDegrees(radians)`.
#[inline]
pub fn radians_to_degrees(radians: f32) -> f32 {
    radians * (180.0_f32 / SK_FLOAT_PI)
}

/// Matches Skia's `SkScalarNearlyEqual(x, y)` with default tolerance `SK_ScalarNearlyZero`.
#[inline]
pub fn scalar_nearly_equal(x: f32, y: f32) -> bool {
    (x - y).abs() <= SK_SCALAR_NEARLY_ZERO
}

/// Matches Skia's `SkTPin<float>(x, lo, hi)` (`std::max(lo, std::min(x, hi))`),
/// returning `lo` when `x` is NaN.
#[inline]
pub fn pin_f32(x: f32, lo: f32, hi: f32) -> f32 {
    let min_xh = if hi < x { hi } else { x };
    if lo < min_xh {
        min_xh
    } else {
        lo
    }
}

/// Matches Skia's `SkTPin<double>(x, lo, hi)` (`std::max(lo, std::min(x, hi))`).
#[inline]
pub fn pin_f64(x: f64, lo: f64, hi: f64) -> f64 {
    let min_xh = if hi < x { hi } else { x };
    if lo < min_xh {
        min_xh
    } else {
        lo
    }
}

/// Matches Skia's `sk_ieee_float_divide(numer, denom)`.
#[inline]
pub fn ieee_float_divide(numer: f32, denom: f32) -> f32 {
    numer / denom
}

/// Exact C99 `std::nextafterf(x, y)` in safe Rust.
#[inline]
pub fn nextafter_f32(x: f32, y: f32) -> f32 {
    if x.is_nan() || y.is_nan() {
        return x + y;
    }
    if x == y {
        return y;
    }
    if x < y {
        x.next_up()
    } else {
        x.next_down()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pin_and_nextafter() {
        assert_eq!(pin_f32(5.0, 0.0, 10.0), 5.0);
        assert_eq!(pin_f32(-1.0, 0.0, 10.0), 0.0);
        assert_eq!(pin_f32(15.0, 0.0, 10.0), 10.0);
        assert_eq!(pin_f32(f32::NAN, 2.0, 10.0), 2.0);

        let below = nextafter_f32(10.0, 0.0);
        assert!(below < 10.0);
        assert_eq!(below.next_up(), 10.0);

        let above = nextafter_f32(0.0, 10.0);
        assert!(above > 0.0);
        assert_eq!(nextafter_f32(5.0, 5.0), 5.0);
    }
}
