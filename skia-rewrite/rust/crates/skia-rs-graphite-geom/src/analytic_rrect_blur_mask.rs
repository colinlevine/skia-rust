//! Safe Rust port of `src/gpu/graphite/geom/AnalyticRRectBlurMask.cpp`.

use skia_rs_geometry::{scalar_nearly_equal, RRect, V2, SK_SCALAR_NEARLY_ZERO};
use skia_rs_gpu_shared::blur_utils::erf_f32;

pub const CDF_LUT_WIDTH: usize = 256;
pub const CDF_LUT_HEIGHT: usize = 32;
pub const CDF_LUT_RANGE: f32 = 4.0;

#[inline]
pub fn texel_u(i: usize) -> f32 {
    (-(CDF_LUT_RANGE as f64)
        + 2.0 * (CDF_LUT_RANGE as f64) * (i as f64 + 0.5) / (CDF_LUT_WIDTH as f64)) as f32
}

/// Returns `e^-z * I1(z)`, the exponentially scaled modified Bessel function of the first kind
/// of order one, for `z >= 0` (Abramowitz and Stegun 9.8.3 and 9.8.4, `|error| < 2.2e-7`).
pub fn scaled_bessel_i1(z: f64) -> f64 {
    debug_assert!(z >= 0.0);
    if z < 3.75 {
        let y = (z / 3.75) * (z / 3.75);
        return (-z).exp()
            * z
            * (0.5
                + y * (0.87890594
                    + y * (0.51498869
                        + y * (0.15084934
                            + y * (0.02658733 + y * (0.00301532 + y * 0.00032411))))));
    }
    let y = 3.75 / z;
    let p = 0.02282967 + y * (-0.02895312 + y * (0.01787654 - y * 0.00420059));
    (0.39894228
        + y * (-0.03988024
            + y * (-0.00362018 + y * (0.00163801 + y * (-0.01031555 + y * p)))))
        / z.sqrt()
}

/// Fills `row` (`CDF_LUT_WIDTH` texels) with the normalized radial profile of a circle of
/// radius `r` (in units of sigma) convolved with a Gaussian.
pub fn fill_circle_profile_row(r: f64, row: &mut [u8]) {
    debug_assert_eq!(row.len(), CDF_LUT_WIDTH);
    let sqrt2 = 2.0_f64.sqrt();
    let neg_dp_dt = |s: f64| -> f64 {
        r * (-0.5 * (s - r) * (s - r)).exp() * scaled_bessel_i1(r * s)
    };
    let center_coverage = -(-0.5 * r * r).exp_m1(); // P(0)

    let mut s = if r - 12.0 > 0.0 { r - 12.0 } else { 0.0 };
    let mut neg_dp_dt_at_s = neg_dp_dt(s);
    let mut integral = 0.0_f64;

    for i in (0..CDF_LUT_WIDTH).rev() {
        let candidate = r - sqrt2 * (texel_u(i) as f64);
        let t = if candidate > 0.0 { candidate } else { 0.0 };
        if t > s {
            let steps_half = ((t - s) * 16.0).ceil() as i32;
            let n = 2 * if steps_half > 1 { steps_half } else { 1 };
            let h = (t - s) / (n as f64);
            let neg_dp_dt_at_t = neg_dp_dt(t);
            let mut sum = neg_dp_dt_at_s + neg_dp_dt_at_t;
            for k in 1..n {
                let coeff = if (k & 1) != 0 { 4.0 } else { 2.0 };
                sum += coeff * neg_dp_dt(s + (k as f64) * h);
            }
            integral += sum * h / 3.0;
            s = t;
            neg_dp_dt_at_s = neg_dp_dt_at_t;
        }
        let normalized_coverage = ((center_coverage - integral) / center_coverage) as f32;
        let clamped = normalized_coverage.clamp(0.0, 1.0);
        row[i] = (255.0_f64 * (clamped as f64)).round() as u8;
    }
}

/// Fills a `CDF_LUT_WIDTH * CDF_LUT_HEIGHT` (256 x 32) R8 lookup table matching `create_cdf_lut()`.
/// `row_bytes` may be >= `CDF_LUT_WIDTH`.
pub fn fill_cdf_lut(dst: &mut [u8], row_bytes: usize) {
    debug_assert!(row_bytes >= CDF_LUT_WIDTH);
    debug_assert!(dst.len() >= row_bytes * (CDF_LUT_HEIGHT - 1) + CDF_LUT_WIDTH);

    // Row 0: Gaussian CDF of a straight edge (half-plane).
    {
        let half_plane_row = &mut dst[0..CDF_LUT_WIDTH];
        for (i, px) in half_plane_row.iter_mut().enumerate() {
            let cdf = 0.5_f32 + 0.5_f32 * erf_f32(texel_u(i));
            *px = (cdf * 255.0_f32).round() as u8;
        }
    }

    // Rows [1, CDF_LUT_HEIGHT - 2]: blurred circles.
    for j in 1..(CDF_LUT_HEIGHT - 1) {
        let w = (j as f64) / ((CDF_LUT_HEIGHT - 1) as f64);
        let row_start = j * row_bytes;
        fill_circle_profile_row((1.0 - w) / w, &mut dst[row_start..row_start + CDF_LUT_WIDTH]);
    }

    // Last row: point blur.
    {
        let row_start = (CDF_LUT_HEIGHT - 1) * row_bytes;
        let point_row = &mut dst[row_start..row_start + CDF_LUT_WIDTH];
        for (i, px) in point_row.iter_mut().enumerate() {
            let u = texel_u(i);
            *px = (255.0_f64 * ((-u * u).exp() as f64)).round() as u8;
        }
    }
}

/// Matches `AnalyticRRectBlurMask::isCircleBlur()`.
pub fn is_circle_blur(rrect: &RRect, local_sigma: V2) -> bool {
    if !rrect.is_nearly_simple_circular(SK_SCALAR_NEARLY_ZERO)
        || !scalar_nearly_equal(local_sigma.x, local_sigma.y, SK_SCALAR_NEARLY_ZERO)
    {
        return false;
    }

    let diameter = (rrect.radii[0].x as f64 * 2.0) as f32;
    scalar_nearly_equal(diameter, rrect.rect.width(), SK_SCALAR_NEARLY_ZERO)
        && scalar_nearly_equal(diameter, rrect.rect.height(), SK_SCALAR_NEARLY_ZERO)
}

/// Matches `AnalyticRRectBlurMask::circleParams()`.
pub fn circle_params(rrect: &RRect, local_sigma: V2) -> V2 {
    debug_assert!(is_circle_blur(rrect, local_sigma));
    let sigma = local_sigma.x;
    let radius = rrect.radii[0].x;

    let w = sigma / (sigma + radius);
    let lut_row = (w * ((CDF_LUT_HEIGHT - 1) as f32) + 0.5) / (CDF_LUT_HEIGHT as f32);

    let r = radius / sigma;
    let center_coverage = -(-0.5_f32 * r * r).exp_m1();

    V2 {
        x: lut_row,
        y: center_coverage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_geometry::Rect as SkRect;

    #[test]
    fn cdf_lut_properties() {
        let mut lut = vec![0u8; CDF_LUT_WIDTH * CDF_LUT_HEIGHT];
        fill_cdf_lut(&mut lut, CDF_LUT_WIDTH);

        // Row 0: monotonic from ~0 to 255, midpoint ~128
        assert_eq!(lut[0], 0);
        assert_eq!(lut[CDF_LUT_WIDTH - 1], 255);
        assert!((lut[CDF_LUT_WIDTH / 2] as i32 - 128).abs() <= 5);
        for i in 1..CDF_LUT_WIDTH {
            assert!(lut[i] >= lut[i - 1]);
        }

        // Middle circle rows: non-decreasing from outside to center
        for j in 1..(CDF_LUT_HEIGHT - 1) {
            let row = &lut[j * CDF_LUT_WIDTH..(j + 1) * CDF_LUT_WIDTH];
            assert_eq!(row[CDF_LUT_WIDTH - 1], 255);
            for i in 1..CDF_LUT_WIDTH {
                assert!(row[i] >= row[i - 1]);
            }
        }

        // Last row: symmetric Gaussian centered at u=0
        let last = &lut[(CDF_LUT_HEIGHT - 1) * CDF_LUT_WIDTH..];
        assert!(last[CDF_LUT_WIDTH / 2] >= 250);
        assert_eq!(last[0], 0);
        assert_eq!(last[CDF_LUT_WIDTH - 1], 0);
    }

    #[test]
    fn circle_blur_detection_and_params() {
        let mut circ = RRect::make_empty();
        circ.set_oval(SkRect::make_ltrb(0.0, 0.0, 40.0, 40.0));
        assert!(is_circle_blur(&circ, V2 { x: 5.0, y: 5.0 }));
        assert!(!is_circle_blur(&circ, V2 { x: 5.0, y: 6.0 }));

        let p = circle_params(&circ, V2 { x: 5.0, y: 5.0 });
        assert!(p.x > 0.0 && p.x < 1.0);
        // r = 20 / 5 = 4 -> 1 - exp(-8) ~ 0.9996645
        assert!((p.y - (1.0 - (-8.0_f32).exp())).abs() < 1e-6);
    }
}
