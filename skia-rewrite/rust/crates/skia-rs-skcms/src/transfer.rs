//! Transfer functions, classification, evaluation, inversion, and curve fitting
//! matching `modules/skcms/skcms.cc`.

use crate::math::{expf_, fabsf_, fmaxf_, fminf_, isfinitef_, log2f_, logf_, minus_1_ulp, powf_};
use crate::matrix::Matrix3x3;

/// Maximum number of 1D curve table entries supported by skcms.
pub const MAX_TABLE_ENTRIES: u32 = 1 << 24; // 16,777,216

/// Classification of an `skcms_TransferFunction`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TFType {
    Invalid = 0,
    SRGBish = 1,
    PQish = 2,
    HLGish = 3,
    HLGinvish = 4,
    PQ = 5,
    HLG = 6,
}

/// 7-parameter transfer function, ABI-identical to `skcms_TransferFunction`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TransferFunction {
    pub g: f32,
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

/// Canonical sRGB transfer function (exact f32 bits matching `skcms.cc`).
pub const SRGB_TRANSFER_FUNCTION: TransferFunction = TransferFunction {
    g: 2.4f32,
    a: (1.0f64 / 1.055f64) as f32,
    b: (0.055f64 / 1.055f64) as f32,
    c: (1.0f64 / 12.92f64) as f32,
    d: 0.04045f32,
    e: 0.0f32,
    f: 0.0f32,
};

/// Canonical inverse sRGB transfer function (exact f32 bits matching `skcms.cc`).
pub const SRGB_INVERSE_TRANSFER_FUNCTION: TransferFunction = TransferFunction {
    g: 0.416666657f32,
    a: 1.137283325f32,
    b: -0.0f32,
    c: 12.920000076f32,
    d: 0.003130805f32,
    e: -0.054969788f32,
    f: -0.0f32,
};

/// Canonical identity transfer function (`x^1`).
pub const IDENTITY_TRANSFER_FUNCTION: TransferFunction = TransferFunction {
    g: 1.0f32,
    a: 1.0f32,
    b: 0.0f32,
    c: 0.0f32,
    d: 0.0f32,
    e: 0.0f32,
    f: 0.0f32,
};

#[inline]
const fn tf_kind_marker(kind: TFType) -> f32 {
    -(kind as i32 as f32)
}

impl TransferFunction {
    /// Bitwise equality matching `memcmp(&a, &b, sizeof(skcms_TransferFunction)) == 0`.
    #[inline]
    pub fn bits_eq(&self, other: &Self) -> bool {
        self.g.to_bits() == other.g.to_bits()
            && self.a.to_bits() == other.a.to_bits()
            && self.b.to_bits() == other.b.to_bits()
            && self.c.to_bits() == other.c.to_bits()
            && self.d.to_bits() == other.d.to_bits()
            && self.e.to_bits() == other.e.to_bits()
            && self.f.to_bits() == other.f.to_bits()
    }

    /// Returns `true` if this is a pure gamma function `x^g` (`g > 0, a == 1, b..f == 0`).
    #[inline]
    pub fn is_gamma(&self) -> bool {
        self.g > 0.0f32
            && self.a == 1.0f32
            && self.b == 0.0f32
            && self.c == 0.0f32
            && self.d == 0.0f32
            && self.e == 0.0f32
            && self.f == 0.0f32
    }

    /// Identifies which transfer function kind is encoded. Matches `skcms_TransferFunction_getType`.
    pub fn get_type(&self) -> TFType {
        if self.g < 0.0f32 {
            if self.g < -128.0f32 {
                return TFType::Invalid;
            }
            let enum_g = -(self.g as i32);
            if (-enum_g) as f32 != self.g {
                return TFType::Invalid;
            }
            return match enum_g {
                2 => TFType::PQish,
                3 => TFType::HLGish,
                4 => TFType::HLGinvish,
                5 => {
                    if self.b != 0.0f32
                        || self.c != 0.0f32
                        || self.d != 0.0f32
                        || self.e != 0.0f32
                        || self.f != 0.0f32
                    {
                        TFType::Invalid
                    } else {
                        TFType::PQ
                    }
                }
                6 => {
                    if self.d != 0.0f32 || self.e != 0.0f32 || self.f != 0.0f32 {
                        TFType::Invalid
                    } else {
                        TFType::HLG
                    }
                }
                _ => TFType::Invalid,
            };
        }

        if isfinitef_(self.a + self.b + self.c + self.d + self.e + self.f + self.g)
            && self.a >= 0.0f32
            && self.c >= 0.0f32
            && self.d >= 0.0f32
            && self.g >= 0.0f32
            && self.a * self.d + self.b >= 0.0f32
        {
            return TFType::SRGBish;
        }

        TFType::Invalid
    }

    #[inline]
    pub fn is_srgbish(&self) -> bool {
        self.get_type() == TFType::SRGBish
    }
    #[inline]
    pub fn is_pqish(&self) -> bool {
        self.get_type() == TFType::PQish
    }
    #[inline]
    pub fn is_hlgish(&self) -> bool {
        self.get_type() == TFType::HLGish
    }
    #[inline]
    pub fn is_pq(&self) -> bool {
        self.get_type() == TFType::PQ
    }
    #[inline]
    pub fn is_hlg(&self) -> bool {
        self.get_type() == TFType::HLG
    }

    /// Matches `skcms_TransferFunction_makePQish`.
    #[inline]
    pub fn make_pqish(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Self {
            g: tf_kind_marker(TFType::PQish),
            a,
            b,
            c,
            d,
            e,
            f,
        }
    }

    /// Matches `skcms_TransferFunction_makeScaledHLGish`.
    #[inline]
    pub fn make_scaled_hlgish(k: f32, r: f32, g: f32, a: f32, b: f32, c: f32) -> Self {
        Self {
            g: tf_kind_marker(TFType::HLGish),
            a: r,
            b: g,
            c: a,
            d: b,
            e: c,
            f: k - 1.0f32,
        }
    }

    /// Matches `skcms_TransferFunction_makeHLGish` (K = 1).
    #[inline]
    pub fn make_hlgish(r: f32, g: f32, a: f32, b: f32, c: f32) -> Self {
        Self::make_scaled_hlgish(1.0f32, r, g, a, b, c)
    }

    /// Matches `skcms_TransferFunction_makePQ`.
    #[inline]
    pub fn make_pq(hdr_reference_white_luminance: f32) -> Self {
        Self {
            g: tf_kind_marker(TFType::PQ),
            a: hdr_reference_white_luminance,
            b: 0.0f32,
            c: 0.0f32,
            d: 0.0f32,
            e: 0.0f32,
            f: 0.0f32,
        }
    }

    /// Matches `skcms_TransferFunction_makeHLG`.
    #[inline]
    pub fn make_hlg(
        hdr_reference_white_luminance: f32,
        peak_luminance: f32,
        system_gamma: f32,
    ) -> Self {
        Self {
            g: tf_kind_marker(TFType::HLG),
            a: hdr_reference_white_luminance,
            b: peak_luminance,
            c: system_gamma,
            d: 0.0f32,
            e: 0.0f32,
            f: 0.0f32,
        }
    }

    /// Evaluates the transfer function at `x`. Matches `skcms_TransferFunction_eval`.
    pub fn eval(&self, x: f32) -> f32 {
        let sign = if x < 0.0f32 { -1.0f32 } else { 1.0f32 };
        let x = x * sign;

        match self.get_type() {
            TFType::Invalid => 0.0f32,
            TFType::HLG => {
                const A: f32 = 0.17883277f32;
                const B: f32 = 0.28466892f32;
                const C: f32 = 0.55991073f32;
                sign * if x <= 0.5f32 {
                    x * x / 3.0f32
                } else {
                    (expf_((x - C) / A) + B) / 12.0f32
                }
            }
            TFType::HLGish => {
                let k = self.f + 1.0f32;
                k * sign
                    * if x * self.a <= 1.0f32 {
                        powf_(x * self.a, self.b)
                    } else {
                        expf_((x - self.e) * self.c) + self.d
                    }
            }
            TFType::HLGinvish => {
                let k = self.f + 1.0f32;
                let x = x / k;
                sign * if x <= 1.0f32 {
                    self.a * powf_(x, self.b)
                } else {
                    self.c * logf_(x - self.d) + self.e
                }
            }
            TFType::SRGBish => {
                sign * if x < self.d {
                    self.c * x + self.f
                } else {
                    powf_(self.a * x + self.b, self.g) + self.e
                }
            }
            TFType::PQ => {
                const C1: f32 = 107.0f32 / 128.0f32;
                const C2: f32 = 2413.0f32 / 128.0f32;
                const C3: f32 = 2392.0f32 / 128.0f32;
                const M1: f32 = 1305.0f32 / 8192.0f32;
                const M2: f32 = 2523.0f32 / 32.0f32;
                let p = powf_(x, 1.0f32 / M2);
                powf_((p - C1) / (C2 - C3 * p), 1.0f32 / M1)
            }
            TFType::PQish => {
                sign * powf_(
                    (self.a + self.b * powf_(x, self.c)) / (self.d + self.e * powf_(x, self.c)),
                    self.f,
                )
            }
        }
    }

    /// Inverts this transfer function if possible. Matches `skcms_TransferFunction_invert`.
    pub fn invert(&self) -> Option<TransferFunction> {
        match self.get_type() {
            TFType::Invalid | TFType::PQ | TFType::HLG => return None,
            TFType::PQish => {
                return Some(TransferFunction {
                    g: tf_kind_marker(TFType::PQish),
                    a: -self.a,
                    b: self.d,
                    c: 1.0f32 / self.f,
                    d: self.b,
                    e: -self.e,
                    f: 1.0f32 / self.c,
                });
            }
            TFType::HLGish => {
                return Some(TransferFunction {
                    g: tf_kind_marker(TFType::HLGinvish),
                    a: 1.0f32 / self.a,
                    b: 1.0f32 / self.b,
                    c: 1.0f32 / self.c,
                    d: self.d,
                    e: self.e,
                    f: self.f,
                });
            }
            TFType::HLGinvish => {
                return Some(TransferFunction {
                    g: tf_kind_marker(TFType::HLGish),
                    a: 1.0f32 / self.a,
                    b: 1.0f32 / self.b,
                    c: 1.0f32 / self.c,
                    d: self.d,
                    e: self.e,
                    f: self.f,
                });
            }
            TFType::SRGBish => {}
        }

        let mut inv = TransferFunction::default();

        let d_l = self.c * self.d + self.f;
        let d_r = powf_(self.a * self.d + self.b, self.g) + self.e;
        if fabsf_(d_l - d_r) > 1.0f32 / 512.0f32 {
            return None;
        }
        inv.d = d_l;

        if inv.d > 0.0f32 {
            inv.c = 1.0f32 / self.c;
            inv.f = -self.f / self.c;
        }

        let k = powf_(self.a, -self.g);
        inv.g = 1.0f32 / self.g;
        inv.a = k;
        inv.b = -k * self.e;
        inv.e = -self.b / self.a;

        if inv.a < 0.0f32 {
            return None;
        }
        if inv.a * inv.d + inv.b < 0.0f32 {
            inv.b = -inv.a * inv.d;
        }

        if inv.get_type() != TFType::SRGBish {
            return None;
        }

        let mut s = self.eval(1.0f32);
        if !isfinitef_(s) {
            return None;
        }

        let sign = if s < 0.0f32 { -1.0f32 } else { 1.0f32 };
        s *= sign;
        if s < inv.d {
            inv.f = 1.0f32 - sign * inv.c * s;
        } else {
            inv.e = 1.0f32 - sign * powf_(inv.a * s + inv.b, inv.g);
        }

        if inv.get_type() == TFType::SRGBish {
            Some(inv)
        } else {
            None
        }
    }
}

/// Safe borrowed representation of an `skcms_Curve`.
#[derive(Clone, Copy, Debug)]
pub enum CurveRef<'a> {
    Parametric(TransferFunction),
    /// 8-bit table (`entries == slice.len()`, valid when `2 <= entries <= MAX_TABLE_ENTRIES`).
    Table8(&'a [u8]),
    /// Big-endian 16-bit table (`2 * entries == slice.len()`, valid when `2 <= entries <= MAX_TABLE_ENTRIES`).
    Table16(&'a [u8]),
    /// Malformed table entry count (e.g. `1` or `> MAX_TABLE_ENTRIES` or null data pointer).
    InvalidTable(u32),
}

impl<'a> CurveRef<'a> {
    #[inline]
    pub fn table_entries(&self) -> u32 {
        match *self {
            CurveRef::Parametric(_) => 0,
            CurveRef::Table8(s) => s.len() as u32,
            CurveRef::Table16(s) => (s.len() / 2) as u32,
            CurveRef::InvalidTable(n) => n,
        }
    }
}

/// Evaluates a curve at `x`. Matches `eval_curve` in `skcms.cc`.
pub fn eval_curve(curve: &CurveRef<'_>, x: f32) -> f32 {
    match *curve {
        CurveRef::Parametric(tf) => tf.eval(x),
        CurveRef::Table8(table) => {
            let n = table.len();
            if n < 2 {
                return 0.0f32;
            }
            let ix = fmaxf_(0.0f32, fminf_(x, 1.0f32)) * ((n - 1) as f32);
            let lo = (ix as i32) as usize;
            let hi = (minus_1_ulp(ix + 1.0f32) as i32) as usize;
            let t = ix - (lo as f32);
            let l = (table[lo] as f32) * (1.0f32 / 255.0f32);
            let h = (table[hi] as f32) * (1.0f32 / 255.0f32);
            l + (h - l) * t
        }
        CurveRef::Table16(table) => {
            let n = table.len() / 2;
            if n < 2 {
                return 0.0f32;
            }
            let ix = fmaxf_(0.0f32, fminf_(x, 1.0f32)) * ((n - 1) as f32);
            let lo = (ix as i32) as usize;
            let hi = (minus_1_ulp(ix + 1.0f32) as i32) as usize;
            let t = ix - (lo as f32);
            let le_l = u16::from_be_bytes([table[2 * lo], table[2 * lo + 1]]);
            let le_h = u16::from_be_bytes([table[2 * hi], table[2 * hi + 1]]);
            let l = (le_l as f32) * (1.0f32 / 65535.0f32);
            let h = (le_h as f32) * (1.0f32 / 65535.0f32);
            l + (h - l) * t
        }
        CurveRef::InvalidTable(_) => 0.0f32,
    }
}

/// Matches `skcms_MaxRoundtripError`.
pub fn max_roundtrip_error(curve: &CurveRef<'_>, inv_tf: &TransferFunction) -> f32 {
    let table_entries = curve.table_entries();
    if table_entries == 1 || table_entries > MAX_TABLE_ENTRIES || matches!(curve, CurveRef::InvalidTable(_)) {
        return f32::INFINITY;
    }
    let n = if table_entries > 256 {
        table_entries
    } else {
        256
    };
    let dx = 1.0f32 / ((n - 1) as f32);
    let mut err = 0.0f32;
    for i in 0..n {
        let x = (i as f32) * dx;
        let y = eval_curve(curve, x);
        err = fmaxf_(err, fabsf_(x - inv_tf.eval(y)));
    }
    err
}

/// Matches `skcms_AreApproximateInverses`.
pub fn are_approximate_inverses(curve: &CurveRef<'_>, inv_tf: &TransferFunction) -> bool {
    max_roundtrip_error(curve, inv_tf) < (1.0f32 / 512.0f32)
}

fn fit_linear(curve: &CurveRef<'_>, n: i32, tol: f32) -> (i32, f32, f32) {
    let dx = 1.0f32 / ((n - 1) as f32);
    let mut lin_points = 1i32;
    let f_val = 0.0f32;
    let mut c = 0.0f32;

    let mut slope_min = -f32::INFINITY;
    let mut slope_max = f32::INFINITY;
    for i in 1..n {
        let x = (i as f32) * dx;
        let y = eval_curve(curve, x);

        let slope_max_i = (y + tol - f_val) / x;
        let slope_min_i = (y - tol - f_val) / x;
        if slope_max_i < slope_min || slope_max < slope_min_i {
            break;
        }
        slope_max = fminf_(slope_max, slope_max_i);
        slope_min = fmaxf_(slope_min, slope_min_i);

        let cur_slope = (y - f_val) / x;
        if slope_min <= cur_slope && cur_slope <= slope_max {
            lin_points = i + 1;
            c = cur_slope;
        }
    }

    let d = ((lin_points - 1) as f32) * dx;
    (lin_points, c, d)
}

fn rg_nonlinear(x: f32, curve: &CurveRef<'_>, tf: &TransferFunction, df_dp: &mut [f32; 3]) -> f32 {
    let y = eval_curve(curve, x);

    let g = tf.g;
    let a = tf.a;
    let b = tf.b;
    let c = tf.c;
    let d = tf.d;
    let f = tf.f;

    let big_y = fmaxf_(a * y + b, 0.0f32);
    let big_d = a * d + b;

    df_dp[0] = logf_(big_y) * powf_(big_y, g) - logf_(big_d) * powf_(big_d, g);
    df_dp[1] = y * g * powf_(big_y, g - 1.0f32) - d * g * powf_(big_d, g - 1.0f32);
    df_dp[2] = g * powf_(big_y, g - 1.0f32) - g * powf_(big_d, g - 1.0f32);

    let f_inv = powf_(big_y, g) - powf_(big_d, g) + c * d + f;
    x - f_inv
}

fn gauss_newton_step(
    curve: &CurveRef<'_>,
    tf: &mut TransferFunction,
    x0: f32,
    dx: f32,
    n: i32,
) -> bool {
    let mut lhs = Matrix3x3::default();
    let mut rhs = [0.0f32; 3];

    for i in 0..n {
        let x = x0 + (i as f32) * dx;
        let mut df_dp = [0.0f32; 3];
        let resid = rg_nonlinear(x, curve, tf, &mut df_dp);

        for r in 0..3 {
            for c in 0..3 {
                lhs.vals[r][c] += df_dp[r] * df_dp[c];
            }
            rhs[r] += df_dp[r] * resid;
        }
    }

    for k in 0..3 {
        if lhs.vals[0][k] == 0.0f32
            && lhs.vals[1][k] == 0.0f32
            && lhs.vals[2][k] == 0.0f32
            && lhs.vals[k][0] == 0.0f32
            && lhs.vals[k][1] == 0.0f32
            && lhs.vals[k][2] == 0.0f32
        {
            lhs.vals[k][k] = 1.0f32;
        }
    }

    let Some(lhs_inv) = lhs.invert() else {
        return false;
    };

    let dp = lhs_inv.mv_mul(rhs);
    tf.g += dp[0];
    tf.a += dp[1];
    tf.b += dp[2];
    isfinitef_(tf.g) && isfinitef_(tf.a) && isfinitef_(tf.b)
}

fn max_roundtrip_error_checked(curve: &CurveRef<'_>, tf_inv: &TransferFunction) -> f32 {
    let Some(tf) = tf_inv.invert() else {
        return f32::INFINITY;
    };
    if tf.get_type() != TFType::SRGBish {
        return f32::INFINITY;
    }
    let Some(tf_inv_again) = tf.invert() else {
        return f32::INFINITY;
    };
    max_roundtrip_error(curve, &tf_inv_again)
}

fn fixup_tf(tf: &mut TransferFunction) -> bool {
    if tf.a < 0.0f32 {
        return false;
    }
    if tf.a * tf.d + tf.b < 0.0f32 {
        tf.b = -tf.a * tf.d;
    }
    tf.e = tf.c * tf.d + tf.f - powf_(tf.a * tf.d + tf.b, tf.g);
    isfinitef_(tf.e)
}

fn fit_nonlinear(curve: &CurveRef<'_>, l: i32, n: i32, tf: &mut TransferFunction) -> bool {
    if !fixup_tf(tf) {
        return false;
    }

    let dx = 1.0f32 / ((n - 1) as f32);
    let mut best_tf = *tf;
    let mut best_max_error = f32::INFINITY;

    let init_error = max_roundtrip_error_checked(curve, tf);
    if init_error < best_max_error {
        best_max_error = init_error;
        best_tf = *tf;
    }

    for _ in 0..8 {
        if !gauss_newton_step(curve, tf, (l as f32) * dx, dx, n - l) || !fixup_tf(tf) {
            *tf = best_tf;
            return isfinitef_(best_max_error);
        }

        let max_error = max_roundtrip_error_checked(curve, tf);
        if max_error < best_max_error {
            best_max_error = max_error;
            best_tf = *tf;
        }
    }

    *tf = best_tf;
    isfinitef_(best_max_error)
}

/// Approximates a table-based `CurveRef` with an invertible sRGBish
/// `TransferFunction`, returning `(approx, max_error)`.
/// Matches `skcms_ApproximateCurve`.
pub fn approximate_curve(curve: &CurveRef<'_>) -> Option<(TransferFunction, f32)> {
    let entries = curve.table_entries();
    if entries == 0 || entries == 1 || entries > MAX_TABLE_ENTRIES || matches!(curve, CurveRef::InvalidTable(_)) {
        return None;
    }

    let n = entries as i32;
    let dx = 1.0f32 / ((n - 1) as f32);

    let mut best_err = f32::INFINITY;
    let mut best_approx = TransferFunction::default();
    let tolerances = [1.5f32 / 65535.0f32, 1.0f32 / 512.0f32];

    for &tol in &tolerances {
        let mut tf = TransferFunction::default();
        tf.f = 0.0f32;
        let (l, c, d) = fit_linear(curve, n, tol);
        tf.c = c;
        tf.d = d;

        if l == n {
            tf.g = 1.0f32;
            tf.a = tf.c;
            tf.b = tf.f;
            tf.c = 0.0f32;
            tf.d = 0.0f32;
            tf.e = 0.0f32;
            tf.f = 0.0f32;
        } else if l == n - 1 {
            tf.g = 1.0f32;
            let y_last = eval_curve(curve, ((n - 1) as f32) * dx);
            let y_prev = eval_curve(curve, ((n - 2) as f32) * dx);
            tf.a = (y_last - y_prev) / dx;
            tf.b = y_prev - tf.a * ((n - 2) as f32) * dx;
            tf.e = 0.0f32;
        } else {
            let mid = (l + n) / 2;
            let mid_x = (mid as f32) / ((n - 1) as f32);
            let mid_y = eval_curve(curve, mid_x);
            tf.g = log2f_(mid_y) / log2f_(mid_x);
            tf.a = 1.0f32;
            tf.b = 0.0f32;
            tf.e = tf.c * tf.d + tf.f - powf_(tf.a * tf.d + tf.b, tf.g);

            let Some(mut tf_inv) = tf.invert() else {
                continue;
            };
            if !fit_nonlinear(curve, l, n, &mut tf_inv) {
                continue;
            }
            let Some(tf_sync) = tf_inv.invert() else {
                continue;
            };
            tf = tf_sync;
        }

        if tf.get_type() != TFType::SRGBish {
            continue;
        }

        let Some(tf_inv) = tf.invert() else {
            continue;
        };

        let err = max_roundtrip_error(curve, &tf_inv);
        if best_err > err {
            best_err = err;
            best_approx = tf;
        }
    }

    if isfinitef_(best_err) {
        Some((best_approx, best_err))
    } else {
        None
    }
}
