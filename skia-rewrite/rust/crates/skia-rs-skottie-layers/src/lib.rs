#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia Skottie layers (`AudioLayer`, `FootageLayer`,
//! `NullLayer`, `PrecompLayer`, `SolidLayer`, `TextLayer`), all 12 shape layer
//! geometry/modifier/paint/dispatch modules (`Ellipse`, `FillStroke`, `Gradient`,
//! `MergePaths`, `OffsetPaths`, `Polystar`, `PuckerBloat`, `Rectangle`,
//! `Repeater`, `RoundCorners`, `ShapeLayer`, `TrimPaths`), and all 7 text engine
//! modules (`Font`, `RangeSelector`, `TextAdapter`, `TextAnimator`, `TextShaper`,
//! `TextValue`, `Unicode`) (`P5.17`).

pub mod layers;
pub mod shapes;
pub mod text;

/// Exact value of Skia's `SK_FloatPI` (`3.14159265f`).
pub const SK_FLOAT_PI: f32 = 3.14159265_f32;

/// Exact value of Skia's `SK_ScalarNearlyZero` (`1.0 / 4096.0`).
pub const SK_SCALAR_NEARLY_ZERO: f32 = 1.0_f32 / (1 << 12) as f32;

/// Exact value of Skia's `SK_ScalarSinCosNearlyZero` (`1.0 / 65536.0`).
pub const SK_SCALAR_SIN_COS_NEARLY_ZERO: f32 = 1.0_f32 / (1 << 16) as f32;

/// Exact value of Skia's `kBlurSizeToSigma` (`0.3f`).
pub const BLUR_SIZE_TO_SIGMA: f32 = 0.3_f32;

/// Exact value of Skia's `SK_MaxS32FitsInFloat`.
pub const MAX_S32_FITS_IN_FLOAT: f32 = 2147483520.0_f32;

/// Exact value of Skia's `SK_MinS32FitsInFloat`.
pub const MIN_S32_FITS_IN_FLOAT: f32 = -2147483520.0_f32;

/// Matches Skia's `SkDegreesToRadians(degrees)`.
#[inline]
pub fn degrees_to_radians(degrees: f32) -> f32 {
    degrees * (SK_FLOAT_PI / 180.0_f32)
}

/// Matches Skia's `SkScalarNearlyEqual(x, y)` with default tolerance `SK_ScalarNearlyZero`.
#[inline]
pub fn scalar_nearly_equal(x: f32, y: f32) -> bool {
    (x - y).abs() <= SK_SCALAR_NEARLY_ZERO
}

/// Matches Skia's `SkScalarNearlyZero(x)` with default tolerance `SK_ScalarNearlyZero`.
#[inline]
pub fn scalar_nearly_zero(x: f32) -> bool {
    x.abs() <= SK_SCALAR_NEARLY_ZERO
}

/// Matches Skia's `SkScalarSinSnapToZero`.
#[inline]
pub fn sin_snap_to_zero(radians: f32) -> f32 {
    let v = radians.sin();
    if v.abs() <= SK_SCALAR_SIN_COS_NEARLY_ZERO {
        0.0
    } else {
        v
    }
}

/// Matches Skia's `SkScalarCosSnapToZero`.
#[inline]
pub fn cos_snap_to_zero(radians: f32) -> f32 {
    let v = radians.cos();
    if v.abs() <= SK_SCALAR_SIN_COS_NEARLY_ZERO {
        0.0
    } else {
        v
    }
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

/// Matches Skia's `SkTPin<int>(x, lo, hi)`.
#[inline]
pub fn pin_i32(x: i32, lo: i32, hi: i32) -> i32 {
    x.clamp(lo, hi)
}

/// Matches Skia's `sk_ieee_float_divide(numer, denom)`.
#[inline]
pub fn ieee_float_divide(numer: f32, denom: f32) -> f32 {
    numer / denom
}

/// Matches Skia's `sk_float_round2int(x)` = `sk_float_saturate2int(floor(x + 0.5f))`.
#[inline]
pub fn sk_float_round2int(x: f32) -> i32 {
    let r = (x + 0.5_f32).floor();
    let r = if r < MAX_S32_FITS_IN_FLOAT {
        r
    } else {
        MAX_S32_FITS_IN_FLOAT
    };
    let r = if r > MIN_S32_FITS_IN_FLOAT {
        r
    } else {
        MIN_S32_FITS_IN_FLOAT
    };
    r as i32
}

/// Matches `a + (b - a) * t` (note: used in PuckerBloat & TextAnimator).
#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Single-precision 2-term dot product matching Skia's `sdot(a, b, c, d)` in `SkMatrix`.
#[inline]
pub fn sdot2(a: f32, b: f32, c: f32, d: f32) -> f32 {
    a * b + c * d
}

/// Exact 3x3 row-major matrix multiplication (`a * b`) matching Skia's `SkMatrix::setConcat`.
pub fn mat3_mul(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
    let mut out = [0.0_f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            let sum = (a[r * 3] as f64) * (b[c] as f64)
                + (a[r * 3 + 1] as f64) * (b[3 + c] as f64)
                + (a[r * 3 + 2] as f64) * (b[6 + c] as f64);
            out[r * 3 + c] = sum as f32;
        }
    }
    out
}

/// Exact 4x4 column-major matrix multiplication (`a * b`) matching Skia's `SkM44::setConcat`.
pub fn mat4_mul(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = a[r] * b[c * 4]
                + a[4 + r] * b[c * 4 + 1]
                + a[8 + r] * b[c * 4 + 2]
                + a[12 + r] * b[c * 4 + 3];
        }
    }
    out
}

/// Exact 4x4 column-major identity matrix.
#[inline]
pub const fn mat4_identity() -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ]
}

/// Exact 4x4 column-major translation matrix matching `SkM44::Translate(x, y, z)`.
#[inline]
pub const fn mat4_translate(x: f32, y: f32, z: f32) -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        x, y, z, 1.0,
    ]
}

/// Exact 4x4 column-major scale matrix matching `SkM44::Scale(x, y, z)`.
#[inline]
pub const fn mat4_scale(x: f32, y: f32, z: f32) -> [f32; 16] {
    [
        x, 0.0, 0.0, 0.0,
        0.0, y, 0.0, 0.0,
        0.0, 0.0, z, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ]
}

/// Exact 4x4 column-major rotation matrix around a unit axis matching `SkM44::Rotate(axis, rad)`.
pub fn mat4_rotate_unit(axis: [f32; 3], radians: f32) -> [f32; 16] {
    let x = axis[0];
    let y = axis[1];
    let z = axis[2];
    let s = radians.sin();
    let c = radians.cos();
    let t = 1.0 - c;
    // Column-major layout: col 0, col 1, col 2, col 3.
    [
        t * x * x + c,     t * x * y + s * z, t * x * z - s * y, 0.0,
        t * x * y - s * z, t * y * y + c,     t * y * z + s * x, 0.0,
        t * x * z + s * y, t * y * z - s * x, t * z * z + c,     0.0,
        0.0,               0.0,               0.0,               1.0,
    ]
}

/// Exact 3x3 row-major identity matrix.
#[inline]
pub const fn mat3_identity() -> [f32; 9] {
    [
        1.0, 0.0, 0.0,
        0.0, 1.0, 0.0,
        0.0, 0.0, 1.0,
    ]
}

/// Exact 3x3 row-major rotation matrix around `(0, 0)` matching `SkMatrix::RotateDeg(deg)`.
#[inline]
pub fn mat3_rotate_deg(degrees: f32) -> [f32; 9] {
    let rad = degrees_to_radians(degrees);
    let s = sin_snap_to_zero(rad);
    let c = cos_snap_to_zero(rad);
    [
        c, -s, 0.0,
        s,  c, 0.0,
        0.0, 0.0, 1.0,
    ]
}

/// Exact 3x3 row-major rotation matrix around `(px, py)` matching `SkMatrix::RotateDeg(deg, pivot)`.
#[inline]
pub fn mat3_rotate_deg_pivot(degrees: f32, px: f32, py: f32) -> [f32; 9] {
    let rad = degrees_to_radians(degrees);
    let s = sin_snap_to_zero(rad);
    let c = cos_snap_to_zero(rad);
    let one_minus_c = 1.0 - c;
    [
        c, -s, sdot2(s, py, one_minus_c, px),
        s,  c, sdot2(-s, px, one_minus_c, py),
        0.0, 0.0, 1.0,
    ]
}

/// Maps a 2D point by an affine 3x3 row-major matrix matching `SkMatrix::mapPoint`.
#[inline]
pub fn mat3_map_point_affine(m: [f32; 9], pt: [f32; 2]) -> [f32; 2] {
    [
        m[0] * pt[0] + m[1] * pt[1] + m[2],
        m[3] * pt[0] + m[4] * pt[1] + m[5],
    ]
}

/// Cubic ease-in / ease-out curve evaluation matching Skia's `SkCubicMap` bit-for-bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CubicMapType {
    Line = 0,
    CubeRoot = 1,
    Solver = 2,
}

#[derive(Debug, Clone, Copy)]
pub struct CubicMap {
    pub coeff: [[f32; 2]; 3],
    pub map_type: CubicMapType,
}

impl CubicMap {
    #[inline]
    fn coeff_nearly_zero(delta: f32) -> bool {
        delta.abs() <= 0.0000001_f32
    }

    #[inline]
    fn nearly_zero_nonneg(x: f32) -> bool {
        x <= 0.0000000001_f32
    }

    #[inline]
    fn eval_poly2(t: f32, m: f32, b: f32) -> f32 {
        m.mul_add(t, b)
    }

    #[inline]
    fn eval_poly3(t: f32, a: f32, b: f32, c: f32) -> f32 {
        Self::eval_poly2(t, Self::eval_poly2(t, a, b), c)
    }

    #[inline]
    fn eval_poly4(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
        Self::eval_poly3(t, Self::eval_poly2(t, a, b), c, d)
    }

    fn cubic_solver(a: f32, b: f32, c: f32, d: f32) -> f32 {
        let mut t = -d;
        for _ in 0..8 {
            let f = Self::eval_poly4(t, a, b, c, d);
            if f.abs() <= 0.00005_f32 {
                break;
            }
            let fp = Self::eval_poly3(t, 3.0 * a, 2.0 * b, c);
            let fpp = Self::eval_poly2(t, 3.0 * a + 3.0 * a, 2.0 * b);
            let numer = 2.0 * fp * f;
            let denom = (2.0 * fp).mul_add(fp, -(f * fpp));
            t -= numer / denom;
        }
        t
    }

    pub fn new(mut p1: [f32; 2], mut p2: [f32; 2]) -> Self {
        p1[0] = if p1[0] > 0.0 { p1[0] } else { 0.0 };
        p1[0] = if p1[0] < 1.0 { p1[0] } else { 1.0 };
        p2[0] = if p2[0] > 0.0 { p2[0] } else { 0.0 };
        p2[0] = if p2[0] < 1.0 { p2[0] } else { 1.0 };

        let s1 = [p1[0] * 3.0, p1[1] * 3.0];
        let s2 = [p2[0] * 3.0, p2[1] * 3.0];

        let coeff = [
            [1.0 + s1[0] - s2[0], 1.0 + s1[1] - s2[1]],
            [s2[0] - s1[0] - s1[0], s2[1] - s1[1] - s1[1]],
            s1,
        ];

        let map_type = if scalar_nearly_equal(p1[0], p1[1]) && scalar_nearly_equal(p2[0], p2[1]) {
            CubicMapType::Line
        } else if Self::coeff_nearly_zero(coeff[1][0]) && Self::coeff_nearly_zero(coeff[2][0]) {
            CubicMapType::CubeRoot
        } else {
            CubicMapType::Solver
        };

        Self { coeff, map_type }
    }

    pub fn compute_y_from_x(&self, x: f32) -> f32 {
        // Match C++ SkTPin(x, 0.0f, 1.0f) NaN behavior: NaN -> 0.0f.
        let x = pin_f32(x, 0.0, 1.0);
        if Self::nearly_zero_nonneg(x) || Self::nearly_zero_nonneg(1.0 - x) {
            return x;
        }
        if self.map_type == CubicMapType::Line {
            return x;
        }
        let t = if self.map_type == CubicMapType::CubeRoot {
            (x / self.coeff[0][0]).powf(1.0_f32 / 3.0)
        } else {
            Self::cubic_solver(self.coeff[0][0], self.coeff[1][0], self.coeff[2][0], -x)
        };
        let a = self.coeff[0][1];
        let b = self.coeff[1][1];
        let c = self.coeff[2][1];
        ((a * t + b) * t + c) * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_math_helpers() {
        assert_eq!(pin_f32(5.0, 0.0, 10.0), 5.0);
        assert_eq!(pin_f32(-2.0, 0.0, 10.0), 0.0);
        assert_eq!(pin_f32(12.0, 0.0, 10.0), 10.0);
        assert_eq!(pin_f32(f32::NAN, 3.0, 10.0), 3.0);

        assert_eq!(sk_float_round2int(2.4), 2);
        assert_eq!(sk_float_round2int(2.5), 3);
        assert_eq!(sk_float_round2int(-0.6), -1);
        assert_eq!(sk_float_round2int(-0.4), 0);

        assert_eq!(sin_snap_to_zero(0.0), 0.0);
        assert_eq!(cos_snap_to_zero(degrees_to_radians(90.0)), 0.0);
    }

    #[test]
    fn test_cubic_map() {
        let lin = CubicMap::new([0.0, 0.0], [1.0, 1.0]);
        assert_eq!(lin.map_type, CubicMapType::Line);
        assert_eq!(lin.compute_y_from_x(0.25), 0.25);
        assert_eq!(lin.compute_y_from_x(-5.0), 0.0);
        assert_eq!(lin.compute_y_from_x(5.0), 1.0);
        assert_eq!(lin.compute_y_from_x(f32::NAN), 0.0);

        let smooth = CubicMap::new([0.5, 0.0], [0.5, 1.0]);
        assert!((smooth.compute_y_from_x(0.5) - 0.5).abs() < 1e-4);
        assert!(smooth.compute_y_from_x(0.25) < 0.25);
        assert!(smooth.compute_y_from_x(0.75) > 0.75);
    }
}
