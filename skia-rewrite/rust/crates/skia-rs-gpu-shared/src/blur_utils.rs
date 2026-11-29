//! Safe Rust port of `src/gpu/BlurUtils.cpp` and `src/gpu/BlurUtils.h`.

use skia_rs_effects::blur_engine::{compute_1d_blur_kernel, kernel_width, sigma_to_radius};
use skia_rs_geometry::{
    float_saturate2int, pin_f32, scalar_round_to_int, ISize, Rect, Vector, SK_SCALAR_ROOT_2_OVER_2,
};

#[inline]
fn next_pow2(value: i32) -> i32 {
    debug_assert!(value > 0);
    let shift = 32 - ((value as u32) - 1).leading_zeros();
    1i32 << shift
}

#[inline]
fn unit_scalar_clamp_to_byte(x: f32) -> u8 {
    (pin_f32(x, 0.0, 1.0) * 255.0_f32 + 0.5_f32) as u8
}

/// IEEE-754 double-precision error function `erf(x)` using the standard fdlibm rational
/// minimax approximation (< 1 ULP in f64, exact to 0 ULP when converted to f32).
pub fn erf_f64(x: f64) -> f64 {
    const TINY: f64 = 1.0e-300;
    const ERX: f64 = 8.45062911510467529297e-01; // erf(1) - 0.8450629... wait: erf(0.84375)? No: erf(1.0) = 0.84270079294971486934
    // Wait: in fdlibm s_erf.c: erx = 8.45062911510467529297e-01 = erf(1) - ... no, erx is erf(1.0)??
    // Let's verify: erf(1.0) = 0.8427007929497149, erf(1.007) ~ 0.8450629!
    // In fdlibm s_erf.c, erx = 0.845062911510467529297 is the exact constant paired with PA/QA
    // centered around |x| - 1.0, because erf(1) = erx + PA0/QA0 = 0.8450629115104675 - 0.002362118560752659 = 0.8427007929497149!
    let _ = TINY;

    // Special cases
    if x.is_nan() {
        return x;
    }
    let sign = if x.is_sign_negative() { -1.0_f64 } else { 1.0_f64 };
    let ax = x.abs();
    if ax >= 6.0_f64 {
        return sign;
    }

    // Coefficients for approximation to erf on [0, 0.84375]
    const EFX: f64 = 1.28379167095512586316e-01;
    const EFX8: f64 = 1.02703333676410069053e+00;
    const PP0: f64 = 1.28379167095512558561e-01;
    const PP1: f64 = -3.25042107247001499370e-01;
    const PP2: f64 = -2.84817495755985104766e-02;
    const PP3: f64 = -5.77027029648944159157e-03;
    const PP4: f64 = -2.37630166566501626084e-05;
    const QQ1: f64 = 3.97917223959155352819e-01;
    const QQ2: f64 = 6.50222499887672944485e-02;
    const QQ3: f64 = 5.08130628187576562776e-03;
    const QQ4: f64 = 1.32494738004321644526e-04;
    const QQ5: f64 = -3.96022827877536812320e-06;

    // Coefficients for approximation to erf in [0.84375, 1.25]
    const PA0: f64 = -2.36211856075265944077e-03;
    const PA1: f64 = 4.14856118683748331666e-01;
    const PA2: f64 = -3.72207876035701323847e-01;
    const PA3: f64 = 3.18346619901161753674e-01;
    const PA4: f64 = -1.10894694282396677476e-01;
    const PA5: f64 = 3.54783043256182359371e-02;
    const PA6: f64 = -2.16637559486879084300e-03;
    const QA1: f64 = 1.06420880400844228286e-01;
    const QA2: f64 = 5.40397917702171048937e-01;
    const QA3: f64 = 7.18286544141962662868e-02;
    const QA4: f64 = 1.26171219808761642112e-01;
    const QA5: f64 = 1.36370839120290507362e-02;
    const QA6: f64 = 1.19844998467991074170e-02;

    // Coefficients for approximation to erfc in [1.25, 1/0.35]
    const RA0: f64 = -9.86494403484714822705e-03;
    const RA1: f64 = -6.93858572707181764372e-01;
    const RA2: f64 = -1.05586262253232909814e+01;
    const RA3: f64 = -6.23753324503260060396e+01;
    const RA4: f64 = -1.62396669462573470355e+02;
    const RA5: f64 = -1.84605092906711035994e+02;
    const RA6: f64 = -8.12874355063065934246e+01;
    const RA7: f64 = -9.81432934416914548592e+00;
    const SA1: f64 = 1.96512716674392571292e+01;
    const SA2: f64 = 1.37657754143519042600e+02;
    const SA3: f64 = 4.34565877475229228821e+02;
    const SA4: f64 = 6.45387271733267880336e+02;
    const SA5: f64 = 4.29008140027567833386e+02;
    const SA6: f64 = 1.08635005541779435134e+02;
    const SA7: f64 = 6.57024977031928170135e+00;
    const SA8: f64 = -6.04244152148580987438e-02;

    // Coefficients for approximation to erfc in [1/0.35, 28]
    const RB0: f64 = -9.86494292470009928597e-03;
    const RB1: f64 = -7.99283237680523006574e-01;
    const RB2: f64 = -1.77579549177547519889e+01;
    const RB3: f64 = -1.60636384855821916062e+02;
    const RB4: f64 = -6.37566443368389627722e+02;
    const RB5: f64 = -1.02509513161107724954e+03;
    const RB6: f64 = -4.83519191608651397019e+02;
    const SB1: f64 = 3.03380607434824582924e+01;
    const SB2: f64 = 3.25792512996573918826e+02;
    const SB3: f64 = 1.53672958608443695994e+03;
    const SB4: f64 = 3.19985821950859553908e+03;
    const SB5: f64 = 2.55305040643316442583e+03;
    const SB6: f64 = 4.74528541206955367215e+02;
    const SB7: f64 = -2.24409524465858183362e+01;

    if ax < 0.84375_f64 {
        if ax < 2.0_f64.powi(-28) {
            return x + EFX * x;
        }
        if ax < 2.0_f64.powi(-56) {
            return 0.125_f64 * (8.0_f64 * x + EFX8 * x);
        }
        let z = x * x;
        let r = PP0 + z * (PP1 + z * (PP2 + z * (PP3 + z * PP4)));
        let s = 1.0_f64 + z * (QQ1 + z * (QQ2 + z * (QQ3 + z * (QQ4 + z * QQ5))));
        let y = r / s;
        return x + x * y;
    }

    if ax < 1.25_f64 {
        let s = ax - 1.0_f64;
        let p = PA0 + s * (PA1 + s * (PA2 + s * (PA3 + s * (PA4 + s * (PA5 + s * PA6)))));
        let q = 1.0_f64
            + s * (QA1 + s * (QA2 + s * (QA3 + s * (QA4 + s * (QA5 + s * QA6)))));
        return sign * (ERX + p / q);
    }

    // 1.25 <= ax < 6.0: compute 1 - erfc(ax)
    let x_hi = f64::from_bits(ax.to_bits() & 0xFFFF_FFFF_0000_0000);
    let s = 1.0_f64 / (ax * ax);
    let (r, ss) = if ax < 2.857142857142857_f64 {
        let r = RA0
            + s * (RA1
                + s * (RA2
                    + s * (RA3 + s * (RA4 + s * (RA5 + s * (RA6 + s * RA7))))));
        let ss = 1.0_f64
            + s * (SA1
                + s * (SA2
                    + s * (SA3
                        + s * (SA4 + s * (SA5 + s * (SA6 + s * (SA7 + s * SA8)))))));
        (r, ss)
    } else {
        let r = RB0
            + s * (RB1 + s * (RB2 + s * (RB3 + s * (RB4 + s * (RB5 + s * RB6)))));
        let ss = 1.0_f64
            + s * (SB1
                + s * (SB2
                    + s * (SB3 + s * (SB4 + s * (SB5 + s * (SB6 + s * SB7))))));
        (r, ss)
    };
    let erfc_ax = (-x_hi * x_hi - 0.5625_f64).exp()
        * ((x_hi - ax) * (x_hi + ax) + r / ss).exp()
        / ax;
    sign * (1.0_f64 - erfc_ax)
}

#[inline]
pub fn erf_f32(x: f32) -> f32 {
    erf_f64(x as f64) as f32
}

///////////////////////////////////////////////////////////////////////////////
// Rect Blur
///////////////////////////////////////////////////////////////////////////////

/// Exact port of `skgpu::CreateIntegralTable(int width)`.
/// Fills `dst` (length `width`) with the A8 integral table values.
pub fn fill_integral_table(dst: &mut [u8]) {
    let width = dst.len();
    if width == 0 {
        return;
    }
    dst[0] = 255;
    let inv_width = 1.0_f32 / (width as f32);
    for i in 1..width.saturating_sub(1) {
        let mut x = (i as f32 + 0.5_f32) * inv_width;
        x = (-6.0_f32 * x + 3.0_f32) * SK_SCALAR_ROOT_2_OVER_2;
        let integral = 0.5_f32 * (erf_f32(x) + 1.0_f32);
        dst[i] = scalar_round_to_int(255.0_f32 * integral) as u8;
    }
    dst[width - 1] = 0;
}

/// Allocates and computes the A8 integral table of `width` bytes (empty if `width <= 0`).
pub fn create_integral_table(width: i32) -> Vec<u8> {
    if width <= 0 {
        return Vec::new();
    }
    let mut table = vec![0u8; width as usize];
    fill_integral_table(&mut table);
    table
}

/// Exact port of `skgpu::ComputeIntegralTableWidth(float sixSigma)`.
pub fn compute_integral_table_width(six_sigma: f32) -> i32 {
    if !six_sigma.is_finite() {
        return 0;
    }
    if six_sigma > (i32::MAX / 4 + 1) as f32 {
        return 0;
    }
    let min_width = 2 * (six_sigma.ceil() as i32);
    if min_width <= 32 {
        return 32;
    }
    next_pow2(min_width).max(32)
}

///////////////////////////////////////////////////////////////////////////////
// Circle Blur
///////////////////////////////////////////////////////////////////////////////

fn make_unnormalized_half_kernel(half_kernel: &mut [f32], sigma: f32) -> f32 {
    let inv_sigma = 1.0_f32 / sigma;
    let b = -0.5_f32 * inv_sigma * inv_sigma;
    let mut tot = 0.0_f32;
    let mut t = 0.5_f32;
    for slot in half_kernel.iter_mut() {
        let value = (t * t * b).exp();
        tot += value;
        *slot = value;
        t += 1.0_f32;
    }
    tot
}

fn make_half_kernel_and_summed_table(
    half_kernel: &mut [f32],
    summed_half_kernel: &mut [f32],
    sigma: f32,
) {
    let tot = 2.0_f32 * make_unnormalized_half_kernel(half_kernel, sigma);
    let mut sum = 0.0_f32;
    for (hk, shk) in half_kernel.iter_mut().zip(summed_half_kernel.iter_mut()) {
        *hk /= tot;
        sum += *hk;
        *shk = sum;
    }
}

fn apply_kernel_in_y(
    results: &mut [f32],
    first_x: f32,
    circle_r: f32,
    summed_half_kernel_table: &[f32],
) {
    let half_kernel_size = summed_half_kernel_table.len() as i32;
    let mut x = first_x;
    for res in results.iter_mut() {
        if x < -circle_r || x > circle_r {
            *res = 0.0;
            x += 1.0_f32;
            continue;
        }
        let mut y = (circle_r * circle_r - x * x).sqrt();
        y -= 0.5_f32;
        let y_int = float_saturate2int(y.floor());
        debug_assert!(y_int >= -1);
        if y < 0.0 {
            *res = (y + 0.5_f32) * summed_half_kernel_table[0];
        } else if y_int >= half_kernel_size - 1 {
            *res = 0.5_f32;
        } else {
            let y_frac = y - (y_int as f32);
            let idx = y_int as usize;
            *res = (1.0_f32 - y_frac) * summed_half_kernel_table[idx]
                + y_frac * summed_half_kernel_table[idx + 1];
        }
        x += 1.0_f32;
    }
}

fn eval_at(
    eval_x: f32,
    circle_r: f32,
    half_kernel: &[f32],
    y_kernel_evaluations: &[f32],
) -> u8 {
    let half_kernel_size = half_kernel.len();
    let mut acc = 0.0_f32;
    let mut x = eval_x - (half_kernel_size as f32);
    for i in 0..half_kernel_size {
        if x >= -circle_r && x <= circle_r {
            let vertical_eval = y_kernel_evaluations[i];
            acc += vertical_eval * half_kernel[half_kernel_size - i - 1];
        }
        x += 1.0_f32;
    }
    for i in 0..half_kernel_size {
        if x >= -circle_r && x <= circle_r {
            let vertical_eval = y_kernel_evaluations[i + half_kernel_size];
            acc += vertical_eval * half_kernel[i];
        }
        x += 1.0_f32;
    }
    unit_scalar_clamp_to_byte(2.0_f32 * acc)
}

/// Validates and computes `CreateCircleProfile`, writing into `dst` (length `profile_width`).
/// Returns `false` if allocation limits would overflow or `profile_width <= 0`.
pub fn fill_circle_profile(sigma: f32, radius: f32, dst: &mut [u8]) -> bool {
    let profile_width = dst.len() as i32;
    if profile_width <= 0 {
        return false;
    }
    let num_steps = profile_width;

    let mut half_kernel_size = float_saturate2int((6.0_f32 * sigma).ceil());
    half_kernel_size = ((half_kernel_size + 1) & !1) >> 1;

    const ALLOC_LIMIT: i32 = i32::MAX >> 2;
    if num_steps > ALLOC_LIMIT || half_kernel_size > (ALLOC_LIMIT - num_steps) || half_kernel_size <= 0 {
        return false;
    }

    let hk = half_kernel_size as usize;
    let num_y_steps = (num_steps as usize) + 2 * hk;
    let mut half_kernel = vec![0.0_f32; hk];
    let mut summed_kernel = vec![0.0_f32; hk];
    let mut y_evals = vec![0.0_f32; num_y_steps];

    make_half_kernel_and_summed_table(&mut half_kernel, &mut summed_kernel, sigma);

    let first_x = -(half_kernel_size as f32) + 0.5_f32;
    apply_kernel_in_y(&mut y_evals, first_x, radius, &summed_kernel);

    for i in 0..(num_steps as usize - 1) {
        let eval_x = (i as f32) + 0.5_f32;
        dst[i] = eval_at(eval_x, radius, &half_kernel, &y_evals[i..]);
    }
    dst[num_steps as usize - 1] = 0;
    true
}

/// Exact check whether `CreateCircleProfile` will succeed for given parameters (before allocation).
pub fn can_alloc_circle_profile(sigma: f32, profile_width: i32) -> bool {
    if profile_width <= 0 {
        return false;
    }
    let mut half_kernel_size = float_saturate2int((6.0_f32 * sigma).ceil());
    half_kernel_size = ((half_kernel_size + 1) & !1) >> 1;
    const ALLOC_LIMIT: i32 = i32::MAX >> 2;
    profile_width <= ALLOC_LIMIT && half_kernel_size <= (ALLOC_LIMIT - profile_width) && half_kernel_size > 0
}

/// Exact port of `skgpu::CreateHalfPlaneProfile(int profileWidth)`.
pub fn fill_half_plane_profile(dst: &mut [u8]) {
    let profile_width = dst.len();
    debug_assert!((profile_width & 1) == 0);
    if profile_width == 0 {
        return;
    }

    let sigma = (profile_width as f32) / 6.0_f32;
    let half_kernel_size = profile_width / 2;
    let mut half_kernel = vec![0.0_f32; half_kernel_size];

    let tot = 2.0_f32 * make_unnormalized_half_kernel(&mut half_kernel, sigma);
    let mut sum = 0.0_f32;
    for i in 0..half_kernel_size {
        let idx = half_kernel_size - i - 1;
        half_kernel[idx] /= tot;
        sum += half_kernel[idx];
        dst[profile_width - i - 1] = unit_scalar_clamp_to_byte(sum);
    }
    for i in 0..half_kernel_size {
        sum += half_kernel[i];
        dst[half_kernel_size - i - 1] = unit_scalar_clamp_to_byte(sum);
    }
    dst[profile_width - 1] = 0;
}

///////////////////////////////////////////////////////////////////////////////
// RRect Blur
///////////////////////////////////////////////////////////////////////////////

fn eval_v(top: f32, y: i32, integral: &[u8], six_sigma: f32) -> u8 {
    if top < 0.0 {
        return 0;
    }
    let integral_size = integral.len() as i32;
    let f_t = (top - (y as f32) - 0.5_f32) * ((integral_size as f32) / six_sigma);
    if f_t < 0.0 {
        return 255;
    } else if f_t >= (integral_size - 1) as f32 {
        return 0;
    }
    let lower = f_t as i32;
    let frac = f_t - (lower as f32);
    let idx = lower as usize;
    debug_assert!(idx + 1 < integral.len());
    ((integral[idx] as f32) * (1.0_f32 - frac) + (integral[idx + 1] as f32) * frac) as u8
}

fn eval_h(
    x: i32,
    y: i32,
    top_vec: &[f32],
    kernel: &[f32],
    integral: &[u8],
    six_sigma: f32,
) -> u8 {
    let kernel_size = kernel.len() as i32;
    debug_assert!(x >= 0 && (x as usize) < top_vec.len());
    debug_assert!(kernel_size % 2 == 1);

    let mut accum = 0.0_f32;
    let mut x_sample_loc = x - (kernel_size / 2);
    for &k in kernel {
        if x_sample_loc >= 0 && (x_sample_loc as usize) < top_vec.len() {
            accum += k * (eval_v(top_vec[x_sample_loc as usize], y, integral, six_sigma) as f32);
        }
        x_sample_loc += 1;
    }
    (accum + 0.5_f32) as u8
}

/// Exact port of `skgpu::CreateRRectBlurMask`.
/// Writes an A8 mask of size `dimensions` into `dst` (with stride `row_bytes`).
/// Returns `false` if the integral table cannot be created.
pub fn fill_rrect_blur_mask(
    rrect_rect: Rect,
    simple_radii: Vector,
    dimensions: ISize,
    sigma: f32,
    dst: &mut [u8],
    row_bytes: usize,
) -> bool {
    let radius = sigma_to_radius(sigma);
    let kernel_size = kernel_width(radius) as usize;

    let w = dimensions.width as usize;
    let h = dimensions.height as usize;
    if w == 0 || h == 0 {
        return false;
    }

    let half_width_plus_1 = (w / 2) + 1;
    let half_height_plus_1 = (h / 2) + 1;

    let mut kernel = vec![0.0_f32; kernel_size];
    compute_1d_blur_kernel(sigma, radius, &mut kernel);

    let table_width = compute_integral_table_width(6.0_f32 * sigma);
    let integral = create_integral_table(table_width);
    if integral.is_empty() {
        return false;
    }

    let mut top_vec = Vec::with_capacity(w);
    for x in 0..w {
        let xf = x as f32;
        if xf < rrect_rect.left || xf > rrect_rect.right {
            top_vec.push(-1.0_f32);
        } else if xf + 0.5_f32 < rrect_rect.left + simple_radii.x {
            let x_dist = rrect_rect.left + simple_radii.x - xf - 0.5_f32;
            let hh = (simple_radii.x * simple_radii.x - x_dist * x_dist).sqrt();
            top_vec.push(rrect_rect.top + simple_radii.x - hh + 3.0_f32 * sigma);
        } else {
            top_vec.push(rrect_rect.top + 3.0_f32 * sigma);
        }
    }

    let six_sigma = 6.0_f32 * sigma;
    let mut row_buf = vec![0u8; w];
    for y in 0..half_height_plus_1 {
        for x in 0..half_width_plus_1 {
            let v = eval_h(x as i32, y as i32, &top_vec, &kernel, &integral, six_sigma);
            row_buf[x] = v;
            row_buf[w - x - 1] = v;
        }
        let top_off = y * row_bytes;
        dst[top_off..top_off + w].copy_from_slice(&row_buf);
        let bot_off = (h - y - 1) * row_bytes;
        dst[bot_off..bot_off + w].copy_from_slice(&row_buf);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erf_accuracy() {
        // Known high-precision reference values
        let cases: [(f64, f64); 10] = [
            (0.0, 0.0),
            (0.25, 0.2763263901682369),
            (0.5, 0.52049987781304652),
            (0.84375, 0.76722566123234159),
            (1.0, 0.84270079294971489),
            (1.25, 0.92290012825645817),
            (2.0, 0.99532226501895271),
            (2.85, 0.9999443437200386),
            (3.0, 0.99997790950300136),
            (-1.5, -0.96610514647531076),
        ];
        for (x, expected) in cases {
            let got = erf_f64(x);
            assert!(
                (got - expected).abs() < 1e-14,
                "erf({x}) = {got}, expected {expected}"
            );
        }
        assert_eq!(erf_f64(10.0), 1.0);
        assert_eq!(erf_f64(-10.0), -1.0);
        assert!(erf_f64(f64::NAN).is_nan());
    }

    #[test]
    fn integral_table_monotonic_and_endpoints() {
        assert_eq!(compute_integral_table_width(f32::NAN), 0);
        assert_eq!(compute_integral_table_width(f32::INFINITY), 0);
        assert_eq!(compute_integral_table_width(1.0), 32);
        assert_eq!(compute_integral_table_width(20.0), 64);

        let tbl = create_integral_table(64);
        assert_eq!(tbl.len(), 64);
        assert_eq!(tbl[0], 255);
        assert_eq!(tbl[63], 0);
        // Should be monotonically non-increasing
        for w in tbl.windows(2) {
            assert!(w[0] >= w[1], "not monotonic: {} < {}", w[0], w[1]);
        }
        // Center near 127..128
        assert!((tbl[31] as i32 - 128).abs() <= 10);
    }

    #[test]
    fn circle_and_half_plane_profiles() {
        let mut hp = vec![0u8; 32];
        fill_half_plane_profile(&mut hp);
        assert_eq!(hp[31], 0);
        assert!(hp[0] >= 250);
        assert_eq!(hp[16], 128);
        assert!(hp[15] > hp[16]);

        let mut cp = vec![0u8; 32];
        assert!(fill_circle_profile(2.0, 10.0, &mut cp));
        assert_eq!(cp[31], 0);
        assert!(cp[0] > 200);
    }

    #[test]
    fn rrect_blur_mask_symmetric() {
        let sigma = 2.0_f32;
        let dims = ISize { width: 31, height: 31 };
        let rrect = Rect::make_ltrb(6.0, 6.0, 25.0, 25.0);
        let radii = Vector::new(4.0, 4.0);
        let mut buf = vec![0u8; 31 * 31];
        assert!(fill_rrect_blur_mask(rrect, radii, dims, sigma, &mut buf, 31));
        // Center should be bright (~255), corners dark
        assert!(buf[15 * 31 + 15] > 240);
        assert!(buf[0] < 30);
        // Check 4-way symmetry
        for y in 0..31 {
            for x in 0..31 {
                assert_eq!(buf[y * 31 + x], buf[y * 31 + (30 - x)]);
                assert_eq!(buf[y * 31 + x], buf[(30 - y) * 31 + x]);
            }
        }
    }
}
