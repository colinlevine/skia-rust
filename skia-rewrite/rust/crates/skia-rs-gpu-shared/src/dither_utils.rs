//! Safe Rust port of `src/gpu/DitherUtils.cpp` and `src/gpu/DitherUtils.h`.

/// Computes the dither range `1 / (2^bitdepth - 1)` for `SkColorType` (matching
/// `skgpu::DitherRangeForConfig`).
pub const fn dither_range_for_config(color_type: i32) -> f32 {
    // Discriminants match `include/core/SkColorType.h`:
    //  0: kUnknown
    //  1: kAlpha_8
    //  2: kRGB_565
    //  3: kARGB_4444
    //  4: kRGBA_8888
    //  5: kRGB_888x
    //  6: kBGRA_8888
    //  7: kRGBA_1010102
    //  8: kBGRA_1010102
    //  9: kRGB_101010x
    // 10: kBGR_101010x
    // 11: kBGR_101010x_XR
    // 12: kBGRA_10101010_XR
    // 13: kRGBA_10x6
    // 14: kGray_8
    // 15: kRGBA_F16Norm
    // 16: kRGBA_F16
    // 17: kRGB_F16F16F16x
    // 18: kRGBA_F32
    // 19: kR8G8_unorm
    // 20: kA16_float
    // 21: kR16_float
    // 22: kR16G16_float
    // 23: kA16_unorm
    // 24: kR16_unorm
    // 25: kR16G16_unorm
    // 26: kR16G16B16A16_unorm
    // 27: kSRGBA_8888
    // 28: kR8_unorm
    // 29: kBGR_888x
    match color_type {
        // 4 bit
        3 => 1.0_f32 / 15.0_f32,
        // 6 bit
        2 => 1.0_f32 / 63.0_f32,
        // 8 bit
        1 | 4 | 5 | 6 | 14 | 19 | 27 | 28 | 29 => 1.0_f32 / 255.0_f32,
        // 10 bit
        7 | 8 | 9 | 10 | 11 | 12 | 13 => 1.0_f32 / 1023.0_f32,
        // 16 bit unorm (matches Skia's exact 1 / 32767.f)
        23 | 24 | 25 | 26 => 1.0_f32 / 32767.0_f32,
        // Unknown / Half / Float -> no dithering
        0 | 15 | 16 | 17 | 18 | 20 | 21 | 22 => 0.0_f32,
        _ => 0.0_f32,
    }
}

/// Compile-time generated 8x8 Bayer dither LUT matching `skgpu::MakeDitherLUT()`.
pub const DITHER_LUT: [u8; 64] = build_dither_lut();

const fn build_dither_lut() -> [u8; 64] {
    let mut data = [0u8; 64];
    let mut x = 0usize;
    while x < 8 {
        let mut y = 0usize;
        while y < 8 {
            let m = ((y & 1) << 5)
                | ((x & 1) << 4)
                | ((y & 2) << 2)
                | ((x & 2) << 1)
                | ((y & 4) >> 1)
                | ((x & 4) >> 2);
            let value = (m as f32) * (1.0_f32 / 64.0_f32) - (63.0_f32 / 128.0_f32);
            data[y * 8 + x] = ((value + 0.5_f32) * 255.0_f32 + 0.5_f32) as u8;
            y += 1;
        }
        x += 1;
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dither_ranges() {
        assert_eq!(dither_range_for_config(3), 1.0 / 15.0);
        assert_eq!(dither_range_for_config(2), 1.0 / 63.0);
        assert_eq!(dither_range_for_config(4), 1.0 / 255.0);
        assert_eq!(dither_range_for_config(7), 1.0 / 1023.0);
        assert_eq!(dither_range_for_config(26), 1.0 / 32767.0);
        assert_eq!(dither_range_for_config(16), 0.0);
        assert_eq!(dither_range_for_config(18), 0.0);
    }

    #[test]
    fn dither_lut_properties() {
        // Check corners & symmetry / uniqueness: all 64 Bayer levels are distinct
        let mut sorted = DITHER_LUT;
        sorted.sort();
        for i in 1..64 {
            assert!(sorted[i] > sorted[i - 1], "duplicate dither value at {i}");
        }
        // (0, 0) has m=0 -> value = -63/128 -> (0.5 - 63/128)*255 + 0.5 = 2.492 -> 2
        assert_eq!(DITHER_LUT[0], 2);
    }
}
