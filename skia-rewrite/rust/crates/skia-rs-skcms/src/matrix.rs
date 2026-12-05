//! 3x3 and 3x4 color matrices and chromatic adaptation / primaries math
//! matching `modules/skcms/skcms.cc`.

use crate::math::isfinitef_;

/// Row-major 3x3 matrix (`vals[row][col]`), ABI-identical to `skcms_Matrix3x3`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Matrix3x3 {
    pub vals: [[f32; 3]; 3],
}

/// Row-major 3x4 matrix (`vals[row][col]`), ABI-identical to `skcms_Matrix3x4`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Matrix3x4 {
    pub vals: [[f32; 4]; 3],
}

/// Canonical sRGB -> XYZD50 gamut matrix from `skcms_sRGB_profile()`.
pub const SRGB_TO_XYZD50: Matrix3x3 = Matrix3x3 {
    vals: [
        [0.436065674f32, 0.385147095f32, 0.143066406f32],
        [0.222488403f32, 0.716873169f32, 0.060607910f32],
        [0.013916016f32, 0.097076416f32, 0.714096069f32],
    ],
};

/// Identity 3x3 matrix (XYZD50 -> XYZD50).
pub const IDENTITY_3X3: Matrix3x3 = Matrix3x3 {
    vals: [
        [1.0f32, 0.0f32, 0.0f32],
        [0.0f32, 1.0f32, 0.0f32],
        [0.0f32, 0.0f32, 1.0f32],
    ],
};

/// Identity 3x4 matrix.
pub const IDENTITY_3X4: Matrix3x4 = Matrix3x4 {
    vals: [
        [1.0f32, 0.0f32, 0.0f32, 0.0f32],
        [0.0f32, 1.0f32, 0.0f32, 0.0f32],
        [0.0f32, 0.0f32, 1.0f32, 0.0f32],
    ],
};

impl Matrix3x3 {
    /// Returns `true` if no entry of the matrix is NaN or +/-inf.
    /// Matches `skcms_Matrix3x3_isfinite`.
    #[inline]
    pub fn is_finite(&self) -> bool {
        for r in 0..3 {
            for c in 0..3 {
                if !isfinitef_(self.vals[r][c]) {
                    return false;
                }
            }
        }
        true
    }

    /// Bitwise equality matching `memcmp(&a, &b, sizeof(skcms_Matrix3x3)) == 0`.
    #[inline]
    pub fn bits_eq(&self, other: &Self) -> bool {
        for r in 0..3 {
            for c in 0..3 {
                if self.vals[r][c].to_bits() != other.vals[r][c].to_bits() {
                    return false;
                }
            }
        }
        true
    }

    /// Computes the matrix inverse in `f64` precision.
    /// Matches `skcms_Matrix3x3_invert`.
    pub fn invert(&self) -> Option<Matrix3x3> {
        let a00 = self.vals[0][0] as f64;
        let a01 = self.vals[1][0] as f64;
        let a02 = self.vals[2][0] as f64;
        let a10 = self.vals[0][1] as f64;
        let a11 = self.vals[1][1] as f64;
        let a12 = self.vals[2][1] as f64;
        let a20 = self.vals[0][2] as f64;
        let a21 = self.vals[1][2] as f64;
        let a22 = self.vals[2][2] as f64;

        let mut b0 = a00 * a11 - a01 * a10;
        let mut b1 = a00 * a12 - a02 * a10;
        let mut b2 = a01 * a12 - a02 * a11;
        let mut b3 = a20;
        let mut b4 = a21;
        let mut b5 = a22;

        let determinant = b0 * b5 - b1 * b4 + b2 * b3;

        if determinant == 0.0 {
            return None;
        }

        let invdet = 1.0 / determinant;
        let flt_max = f32::MAX as f64;
        if invdet > flt_max || invdet < -flt_max || !isfinitef_(invdet as f32) {
            return None;
        }

        b0 *= invdet;
        b1 *= invdet;
        b2 *= invdet;
        b3 *= invdet;
        b4 *= invdet;
        b5 *= invdet;

        let mut dst = Matrix3x3::default();
        dst.vals[0][0] = (a11 * b5 - a12 * b4) as f32;
        dst.vals[1][0] = (a02 * b4 - a01 * b5) as f32;
        dst.vals[2][0] = b2 as f32;
        dst.vals[0][1] = (a12 * b3 - a10 * b5) as f32;
        dst.vals[1][1] = (a00 * b5 - a02 * b3) as f32;
        dst.vals[2][1] = (-b1) as f32;
        dst.vals[0][2] = (a10 * b4 - a11 * b3) as f32;
        dst.vals[1][2] = (a01 * b3 - a00 * b4) as f32;
        dst.vals[2][2] = b0 as f32;

        if dst.is_finite() {
            Some(dst)
        } else {
            None
        }
    }

    /// Multiplies `self * other`. Matches `skcms_Matrix3x3_concat`.
    #[inline]
    pub fn concat(&self, other: &Matrix3x3) -> Matrix3x3 {
        let mut m = Matrix3x3::default();
        for r in 0..3 {
            for c in 0..3 {
                m.vals[r][c] = self.vals[r][0] * other.vals[0][c]
                    + self.vals[r][1] * other.vals[1][c]
                    + self.vals[r][2] * other.vals[2][c];
            }
        }
        m
    }

    /// Matrix-vector multiply `self * v`.
    #[inline]
    pub(crate) fn mv_mul(&self, v: [f32; 3]) -> [f32; 3] {
        let mut dst = [0.0f32; 3];
        for row in 0..3 {
            dst[row] = self.vals[row][0] * v[0]
                + self.vals[row][1] * v[1]
                + self.vals[row][2] * v[2];
        }
        dst
    }
}

impl Matrix3x4 {
    /// Bitwise equality matching `memcmp(&a, &b, sizeof(skcms_Matrix3x4)) == 0`.
    #[inline]
    pub fn bits_eq(&self, other: &Self) -> bool {
        for r in 0..3 {
            for c in 0..4 {
                if self.vals[r][c].to_bits() != other.vals[r][c].to_bits() {
                    return false;
                }
            }
        }
        true
    }
}

#[inline]
fn is_zero_to_one(x: f32) -> bool {
    0.0f32 <= x && x <= 1.0f32
}

#[inline]
fn is_valid_white_point(wx: f32, wy: f32) -> bool {
    is_zero_to_one(wx) && is_zero_to_one(wy) && wy != 0.0f32
}

/// Returns a Bradford chromatic adaptation matrix from `(wx, wy)` to D50.
/// Matches `skcms_AdaptToXYZD50`.
pub fn adapt_to_xyzd50(wx: f32, wy: f32) -> Option<Matrix3x3> {
    if !is_valid_white_point(wx, wy) {
        return None;
    }

    let w_xyz = [wx / wy, 1.0f32, (1.0f32 - wx - wy) / wy];
    let w_xyzd50 = [0.96422f32, 1.0f32, 0.82521f32];

    let xyz_to_lms = Matrix3x3 {
        vals: [
            [0.8951f32, 0.2664f32, -0.1614f32],
            [-0.7502f32, 1.7135f32, 0.0367f32],
            [0.0389f32, -0.0685f32, 1.0296f32],
        ],
    };
    let lms_to_xyz = Matrix3x3 {
        vals: [
            [0.9869929f32, -0.1470543f32, 0.1599627f32],
            [0.4323053f32, 0.5183603f32, 0.0492912f32],
            [-0.0085287f32, 0.0400428f32, 0.9684867f32],
        ],
    };

    let src_cone = xyz_to_lms.mv_mul(w_xyz);
    let dst_cone = xyz_to_lms.mv_mul(w_xyzd50);

    if src_cone[0] == 0.0f32 || src_cone[1] == 0.0f32 || src_cone[2] == 0.0f32 {
        return None;
    }

    let m = Matrix3x3 {
        vals: [
            [dst_cone[0] / src_cone[0], 0.0f32, 0.0f32],
            [0.0f32, dst_cone[1] / src_cone[1], 0.0f32],
            [0.0f32, 0.0f32, dst_cone[2] / src_cone[2]],
        ],
    };
    let m = m.concat(&xyz_to_lms);
    let m = lms_to_xyz.concat(&m);
    if !m.is_finite() {
        return None;
    }
    Some(m)
}

/// Returns a matrix converting RGB color into XYZ adapted to D50 given primaries
/// and white point. Matches `skcms_PrimariesToXYZD50`.
#[allow(clippy::too_many_arguments)]
pub fn primaries_to_xyzd50(
    rx: f32,
    ry: f32,
    gx: f32,
    gy: f32,
    bx: f32,
    by: f32,
    wx: f32,
    wy: f32,
) -> Option<Matrix3x3> {
    if !is_zero_to_one(rx)
        || !is_zero_to_one(ry)
        || !is_zero_to_one(gx)
        || !is_zero_to_one(gy)
        || !is_zero_to_one(bx)
        || !is_zero_to_one(by)
        || !is_valid_white_point(wx, wy)
    {
        return None;
    }

    let primaries = Matrix3x3 {
        vals: [
            [rx, gx, bx],
            [ry, gy, by],
            [1.0f32 - rx - ry, 1.0f32 - gx - gy, 1.0f32 - bx - by],
        ],
    };
    let primaries_inv = primaries.invert()?;

    let w_xyz = [wx / wy, 1.0f32, (1.0f32 - wx - wy) / wy];
    let xyz = primaries_inv.mv_mul(w_xyz);

    let diag = Matrix3x3 {
        vals: [
            [xyz[0], 0.0f32, 0.0f32],
            [0.0f32, xyz[1], 0.0f32],
            [0.0f32, 0.0f32, xyz[2]],
        ],
    };
    let to_xyz = primaries.concat(&diag);
    let dx_to_d50 = adapt_to_xyzd50(wx, wy)?;
    let m = dx_to_d50.concat(&to_xyz);
    if !m.is_finite() {
        return None;
    }
    Some(m)
}
