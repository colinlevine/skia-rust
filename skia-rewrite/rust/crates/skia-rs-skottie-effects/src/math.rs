//! Exact Skia-compatible math, color, PRNG, and matrix utilities for Skottie effects.

pub const SK_SCALAR_PI: f32 = 3.14159265f32;
pub const SK_SCALAR_NEARLY_ZERO: f32 = 1.0f32 / 4096.0f32;
pub const SK_SCALAR_SIN_COS_NEARLY_ZERO: f32 = 1.0f32 / 65536.0f32;
pub const SK_SCALAR_MAX: f32 = 3.402823466e+38f32;

/// `skottie::internal::kBlurSizeToSigma` from `SkottiePriv.h`.
pub const K_BLUR_SIZE_TO_SIGMA: f32 = 0.3f32;

/// ITU-R BT.709 luminance coefficients (`SK_LUM_COEFF_{R,G,B}`).
pub const SK_LUM_COEFF_R: f32 = 0.2126f32;
pub const SK_LUM_COEFF_G: f32 = 0.7152f32;
pub const SK_LUM_COEFF_B: f32 = 0.0722f32;

const SK_MAX_S32_FITS_IN_FLOAT: f32 = 2147483520.0f32;
const SK_MIN_S32_FITS_IN_FLOAT: f32 = -2147483648.0f32;

/// Matches `SkTPin(x, lo, hi)` = `std::max(lo, std::min(x, hi))`.
/// Returns `lo` if `x` is NaN.
#[inline]
pub fn sk_tpin(x: f32, lo: f32, hi: f32) -> f32 {
    if x.is_nan() || x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Matches `SkTPin<int>(x, lo, hi)`.
#[inline]
pub fn sk_tpin_i32(x: i32, lo: i32, hi: i32) -> i32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Matches `SkTPin<size_t>(x, lo, hi)`.
#[inline]
pub fn sk_tpin_usize(x: usize, lo: usize, hi: usize) -> usize {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Matches `sk_float_round(x)` = `(float)std::floor((double)x + 0.5)`.
#[inline]
pub fn sk_float_round(x: f32) -> f32 {
    ((x as f64) + 0.5).floor() as f32
}

/// Matches `sk_float_saturate2int(x)`.
#[inline]
pub fn sk_float_saturate2int(x: f32) -> i32 {
    if x.is_nan() {
        return SK_MAX_S32_FITS_IN_FLOAT as i32;
    }
    let clamped = if x < SK_MAX_S32_FITS_IN_FLOAT {
        x
    } else {
        SK_MAX_S32_FITS_IN_FLOAT
    };
    let clamped = if clamped > SK_MIN_S32_FITS_IN_FLOAT {
        clamped
    } else {
        SK_MIN_S32_FITS_IN_FLOAT
    };
    clamped as i32
}

/// Matches `SkScalarRoundToInt(x)`.
#[inline]
pub fn sk_scalar_round_to_int(x: f32) -> i32 {
    sk_float_saturate2int(sk_float_round(x))
}

/// Matches `SkScalarTruncToInt(x)`.
#[inline]
pub fn sk_scalar_trunc_to_int(x: f32) -> i32 {
    sk_float_saturate2int(x)
}

/// Matches `SkScalarNearlyZero(x, SK_ScalarNearlyZero)`.
#[inline]
pub fn sk_scalar_nearly_zero(x: f32) -> bool {
    x.abs() <= SK_SCALAR_NEARLY_ZERO
}

/// Matches `SkScalarNearlyEqual(x, y, SK_ScalarNearlyZero)`.
#[inline]
pub fn sk_scalar_nearly_equal(x: f32, y: f32) -> bool {
    (x - y).abs() <= SK_SCALAR_NEARLY_ZERO
}

/// Matches `SkDegreesToRadians(deg)`.
#[inline]
pub fn sk_degrees_to_radians(deg: f32) -> f32 {
    deg * (SK_SCALAR_PI / 180.0f32)
}

/// Matches `SkScalarSinSnapToZero(rad)`.
#[inline]
pub fn sk_scalar_sin_snap_to_zero(rad: f32) -> f32 {
    let v = rad.sin();
    if v.abs() <= SK_SCALAR_SIN_COS_NEARLY_ZERO {
        0.0f32
    } else {
        v
    }
}

/// Matches `SkScalarCosSnapToZero(rad)`.
#[inline]
pub fn sk_scalar_cos_snap_to_zero(rad: f32) -> f32 {
    let v = rad.cos();
    if v.abs() <= SK_SCALAR_SIN_COS_NEARLY_ZERO {
        0.0f32
    } else {
        v
    }
}

/// Matches `Sk4f_fromL32(uint32_t px)` (little-endian byte unpack * (1/255.0f)).
#[inline]
pub fn sk4f_from_l32(px: u32) -> [f32; 4] {
    let bytes = px.to_le_bytes();
    let inv = 1.0f32 / 255.0f32;
    [
        (bytes[0] as f32) * inv,
        (bytes[1] as f32) * inv,
        (bytes[2] as f32) * inv,
        (bytes[3] as f32) * inv,
    ]
}

/// Matches `Sk4f_toL32(const skvx::float4& px)`.
#[inline]
pub fn sk4f_to_l32(px: [f32; 4]) -> u32 {
    let mut bytes = [0u8; 4];
    for i in 0..4 {
        let v = sk_tpin(px[i] * 255.0f32 + 0.5f32, 0.0f32, 255.0f32);
        bytes[i] = v as u8;
    }
    u32::from_le_bytes(bytes)
}

/// Matches `SkColor4f::toSkColor()`: swaps R and B into BGRA little-endian (= 0xAARRGGBB).
#[inline]
pub fn color4f_to_sk_color(rgba: [f32; 4]) -> u32 {
    sk4f_to_l32([rgba[2], rgba[1], rgba[0], rgba[3]])
}

/// Matches `SkColorSetA(color, a)`.
#[inline]
pub fn sk_color_set_a(color: u32, a: u32) -> u32 {
    (color & 0x00FF_FFFF) | ((a & 0xFF) << 24)
}

/// Matches `CCTonerAdapter::lerpColor(c0, c1, t)`.
#[inline]
pub fn lerp_color_l32(c0: u32, c1: u32, t: f32) -> u32 {
    let a = sk4f_from_l32(c0);
    let b = sk4f_from_l32(c1);
    let out = [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ];
    sk4f_to_l32(out)
}

/// Matches `SkColorMatrix::setConcat(outer, inner)`.
/// Note: `m.preConcat(x)` is `color_matrix_concat(&m, &x)`;
///       `m.postConcat(x)` is `color_matrix_concat(&x, &m)`.
pub fn color_matrix_concat(outer: &[f32; 20], inner: &[f32; 20]) -> [f32; 20] {
    let mut out = [0.0f32; 20];
    let mut idx = 0;
    let mut j = 0;
    while j < 20 {
        for i in 0..4 {
            out[idx] = outer[j] * inner[i]
                + outer[j + 1] * inner[i + 5]
                + outer[j + 2] * inner[i + 10]
                + outer[j + 3] * inner[i + 15];
            idx += 1;
        }
        out[idx] = outer[j] * inner[4]
            + outer[j + 1] * inner[9]
            + outer[j + 2] * inner[14]
            + outer[j + 3] * inner[19]
            + outer[j + 4];
        idx += 1;
        j += 5;
    }
    out
}

/// 3x3 row-major matrix multiplication (`SkMatrix * SkMatrix`).
#[inline]
pub fn mat3_mul(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] =
                a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
        }
    }
    out
}

#[inline]
pub fn mat3_identity() -> [f32; 9] {
    [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
}

#[inline]
pub fn mat3_translate(dx: f32, dy: f32) -> [f32; 9] {
    [1.0, 0.0, dx, 0.0, 1.0, dy, 0.0, 0.0, 1.0]
}

#[inline]
pub fn mat3_scale(sx: f32, sy: f32) -> [f32; 9] {
    [sx, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 1.0]
}

/// Matches `SkMatrix::RotateDeg(deg)`.
#[inline]
pub fn mat3_rotate_deg(deg: f32) -> [f32; 9] {
    let rad = sk_degrees_to_radians(deg);
    let sin = sk_scalar_sin_snap_to_zero(rad);
    let cos = sk_scalar_cos_snap_to_zero(rad);
    [cos, -sin, 0.0, sin, cos, 0.0, 0.0, 0.0, 1.0]
}

/// 3x3 row-major rotation matrix matching `SkM44::Rotate(unit_axis, radians)` upper-left 3x3.
pub fn rot3_axis(axis: [f32; 3], radians: f32) -> [f32; 9] {
    let x = axis[0];
    let y = axis[1];
    let z = axis[2];
    let c = radians.cos();
    let s = radians.sin();
    let t = 1.0f32 - c;
    [
        t * x * x + c,
        t * x * y - s * z,
        t * x * z + s * y,
        t * x * y + s * z,
        t * y * y + c,
        t * y * z - s * x,
        t * x * z - s * y,
        t * y * z + s * x,
        t * z * z + c,
    ]
}

/// Exact port of Skia's `SkRandom` (Marsaglia MWC PRNG from `src/core/SkRandom.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkRandom {
    k: u32,
    j: u32,
}

impl SkRandom {
    const K_MUL: u32 = 1664525;
    const K_ADD: u32 = 1013904223;
    const K_K_MUL: u32 = 30345;
    const K_J_MUL: u32 = 18000;

    #[inline]
    fn next_lcg(seed: u32) -> u32 {
        Self::K_MUL.wrapping_mul(seed).wrapping_add(Self::K_ADD)
    }

    pub fn new(seed: u32) -> Self {
        let mut k = Self::next_lcg(seed);
        if k == 0 {
            k = Self::next_lcg(k);
        }
        let mut j = Self::next_lcg(k);
        if j == 0 {
            j = Self::next_lcg(j);
        }
        Self { k, j }
    }

    pub fn next_u(&mut self) -> u32 {
        self.k = Self::K_K_MUL
            .wrapping_mul(self.k & 0xffff)
            .wrapping_add(self.k >> 16);
        self.j = Self::K_J_MUL
            .wrapping_mul(self.j & 0xffff)
            .wrapping_add(self.j >> 16);
        self.k.rotate_left(16).wrapping_add(self.j)
    }

    pub fn next_range_u(&mut self, min: u32, max: u32) -> u32 {
        let range = max.wrapping_sub(min).wrapping_add(1);
        if range == 0 {
            self.next_u()
        } else {
            min.wrapping_add(self.next_u() % range)
        }
    }
}
