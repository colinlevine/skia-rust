//! Safe Rust port of `src/gpu/GradientBitmap.cpp` and `src/gpu/GradientBitmap.h`.

use skia_rs_math::half::{float_to_half, half_to_float};

/// IEEE-754 `frexp(f32)` matching C++ `std::frexp(float, &exp)`.
pub fn frexp_f32(value: f32) -> (f32, i32) {
    if value == 0.0 || !value.is_finite() {
        return (value, 0);
    }
    let bits = value.to_bits();
    let exp_bits = (bits >> 23) & 0xFF;
    if exp_bits == 0 {
        // Subnormal: scale up by 2^25 into normal range.
        const SCALE: f32 = (1u32 << 25) as f32;
        let (m, e) = frexp_f32(value * SCALE);
        return (m, e - 25);
    }
    let exp = (exp_bits as i32) - 126;
    let mant_bits = (bits & 0x807F_FFFF) | (126u32 << 23);
    (f32::from_bits(mant_bits), exp)
}

/// IEEE-754 `ldexp(f32, i32)` matching C++ `std::ldexp(float, exp)`.
pub fn ldexp_f32(mut x: f32, mut exp: i32) -> f32 {
    if x == 0.0 || !x.is_finite() || exp == 0 {
        return x;
    }
    while exp > 127 {
        x *= f32::from_bits(0x7F00_0000); // 2^127
        exp -= 127;
    }
    while exp < -126 {
        x *= f32::from_bits(0x0080_0000); // 2^-126
        exp += 126;
    }
    let scale = f32::from_bits(((exp + 127) as u32) << 23);
    x * scale
}

/// Exact port of `skgpu::EncodeGradientStopToHalf`.
pub fn encode_gradient_stop_to_half(offset: f32) -> Option<(f32, f32)> {
    let (mant, exp) = frexp_f32(offset);
    let half_e = float_to_half(exp as f32);
    if (half_to_float(half_e) as i32) != exp {
        return None;
    }
    debug_assert!((ldexp_f32(half_to_float(float_to_half(mant)), exp) - offset).abs() < 0.001_f32);
    Some((mant, exp as f32))
}

/// Packs premul colors (row 0) and encoded stop offsets (row 1) into F16 RGBA pixels,
/// matching `skgpu::CreateGradientColorAndOffsetBitmap`.
///
/// `row0_f16` and `row1_f16` each have length `num_stops * 4` (`u16` half-floats).
/// Returns `false` if any stop offset cannot be encoded to F16.
pub fn fill_gradient_color_and_offset_rows(
    colors: &[[f32; 4]],
    offsets: Option<&[f32]>,
    row0_f16: &mut [u16],
    row1_f16: &mut [u16],
) -> bool {
    let num_stops = colors.len();
    debug_assert_eq!(row0_f16.len(), num_stops * 4);
    debug_assert_eq!(row1_f16.len(), num_stops * 4);

    for i in 0..num_stops {
        // Match C++: unpremulColor = colors[i].unpremul(); bitmap.erase(unpremulColor, ...)
        // where erase() calls color.premul() and converts to RGBA_F16.
        let c = colors[i];
        let a = c[3];
        let (pr, pg, pb, pa) = if a == 0.0_f32 {
            (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32)
        } else {
            let inv_a = 1.0_f32 / a;
            let ur = c[0] * inv_a;
            let ug = c[1] * inv_a;
            let ub = c[2] * inv_a;
            (ur * a, ug * a, ub * a, a)
        };

        let base = i * 4;
        row0_f16[base] = float_to_half(pr);
        row0_f16[base + 1] = float_to_half(pg);
        row0_f16[base + 2] = float_to_half(pb);
        row0_f16[base + 3] = float_to_half(pa);

        let offset = match offsets {
            Some(offs) => offs[i],
            None => (i as f32) / ((num_stops - 1) as f32),
        };
        let Some((mantissa, exponent)) = encode_gradient_stop_to_half(offset) else {
            return false;
        };

        // SkColor4f{mantissa, exponent, 0, 1}.premul() -> {mantissa, exponent, 0, 1}
        row1_f16[base] = float_to_half(mantissa);
        row1_f16[base + 1] = float_to_half(exponent);
        row1_f16[base + 2] = float_to_half(0.0_f32);
        row1_f16[base + 3] = float_to_half(1.0_f32);
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frexp_ldexp_roundtrip() {
        for &v in &[0.0f32, 1.0, 0.5, 0.25, 0.75, 1e-6, 1e-38, 1e-42, -0.375] {
            let (m, e) = frexp_f32(v);
            if v != 0.0 {
                assert!(m.abs() >= 0.5 && m.abs() < 1.0, "v={v} m={m} e={e}");
            } else {
                assert_eq!((m, e), (0.0, 0));
            }
            let r = ldexp_f32(m, e);
            assert_eq!(r.to_bits(), v.to_bits(), "roundtrip failed for {v}");
        }
    }

    #[test]
    fn encode_gradient_stops_and_bitmap() {
        let (m, e) = encode_gradient_stop_to_half(0.5).unwrap();
        assert_eq!(m, 0.5);
        assert_eq!(e, 0.0);

        let (m2, e2) = encode_gradient_stop_to_half(1.0).unwrap();
        assert_eq!(m2, 0.5);
        assert_eq!(e2, 1.0);

        let colors = [
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.5, 0.0, 0.5],
            [0.0, 0.0, 0.0, 0.0],
        ];
        let mut r0 = vec![0u16; 12];
        let mut r1 = vec![0u16; 12];
        assert!(fill_gradient_color_and_offset_rows(&colors, None, &mut r0, &mut r1));
        assert_eq!(half_to_float(r0[0]), 1.0);
        assert_eq!(half_to_float(r0[8]), 0.0);
        assert_eq!(half_to_float(r1[0]), 0.0);
        assert_eq!(half_to_float(r1[4]), 0.5);
        assert_eq!(half_to_float(r1[8]), 0.5);
        assert_eq!(half_to_float(r1[9]), 1.0);
    }
}
