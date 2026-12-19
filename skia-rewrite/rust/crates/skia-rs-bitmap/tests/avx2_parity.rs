//! Bit-exactness parity tests between AVX2 (+ F16C) and scalar paths in `skia-rs-bitmap`.

#[cfg(target_arch = "x86_64")]
mod avx2_tests {
    use skia_rs_bitmap::mipmap::{
        hq_downsample_level, hq_downsample_level_avx2, hq_downsample_level_avx2_f16c,
    };
    use skia_rs_bitmap::pixmap::{pixmap_fill_rect, pixmap_fill_rect_avx2};
    use skia_rs_color::image_info::{color_type_bytes_per_pixel, ColorType};
    use skia_rs_geometry::IRect;

    fn lcg_fill(buf: &mut [u8], mut seed: u64) {
        for b in buf.iter_mut() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *b = (seed >> 33) as u8;
        }
    }

    #[test]
    fn hq_downsample_avx2_bit_exact_all_formats_and_kernels() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let has_f16c = std::is_x86_feature_detected!("f16c");

        let formats = [
            ColorType::Rgba8888,
            ColorType::Bgra8888,
            ColorType::Rgb888x,
            ColorType::Bgr888x,
            ColorType::Alpha8,
            ColorType::Gray8,
            ColorType::R8Unorm,
            ColorType::Rgb565,
            ColorType::Argb4444,
            ColorType::R8G8Unorm,
            ColorType::A16Unorm,
            ColorType::R16Unorm,
            ColorType::R16G16B16A16Unorm,
            ColorType::Rgba1010102,
            ColorType::Bgra1010102,
            ColorType::Rgb101010x,
            ColorType::Bgr101010x,
            ColorType::RgbaF16,
            ColorType::RgbaF16Norm,
        ];

        // Dimensions exercising all 8 kernels (1x2, 1x3, 2x1, 2x2, 2x3, 3x1, 3x2, 3x3),
        // exact vector widths, half-vector widths, and scalar tails.
        let dims: &[(i32, i32, usize, usize)] = &[
            (1, 2, 0, 0),
            (1, 3, 0, 0),
            (1, 5, 4, 4),
            (2, 1, 0, 0),
            (3, 1, 0, 0),
            (2, 2, 0, 0),
            (2, 3, 0, 0),
            (3, 2, 0, 0),
            (3, 3, 0, 0),
            (4, 4, 0, 0),
            (5, 5, 0, 0),
            (7, 6, 8, 4),
            (8, 9, 0, 8),
            (9, 8, 12, 12),
            (15, 16, 0, 0),
            (16, 15, 0, 0),
            (17, 17, 16, 8),
            (31, 1, 0, 0),
            (32, 1, 0, 0),
            (33, 4, 0, 0),
            (34, 5, 8, 8),
            (63, 7, 0, 0),
            (64, 6, 0, 0),
            (65, 9, 16, 16),
            (66, 8, 0, 0),
            (67, 11, 24, 12),
            (99, 13, 0, 0),
            (100, 12, 0, 0),
        ];

        for (fmt_idx, &ct) in formats.iter().enumerate() {
            let bpp = color_type_bytes_per_pixel(ct) as usize;
            let is_f16 = matches!(ct, ColorType::RgbaF16 | ColorType::RgbaF16Norm);
            for (dim_idx, &(sw, sh, src_pad, dst_pad)) in dims.iter().enumerate() {
                let dw = (sw >> 1).max(1);
                let dh = (sh >> 1).max(1);
                let src_rb = (sw as usize) * bpp + src_pad;
                let dst_rb = (dw as usize) * bpp + dst_pad;
                let mut src = vec![0u8; (sh as usize) * src_rb];
                let seed = ((fmt_idx as u64 + 1) << 32) ^ (dim_idx as u64 + 0x9E37_79B9);
                lcg_fill(&mut src, seed);

                // For F16, mix finite, subnormal, negative, inf, and NaN half values.
                if is_f16 {
                    let specials: [u16; 10] = [
                        0x0000, // +0
                        0x8000, // -0
                        0x0001, // smallest subnormal
                        0x03FF, // largest subnormal
                        0x3C00, // 1.0
                        0xBC00, // -1.0
                        0x7BFF, // max finite 65504
                        0x7C00, // +inf
                        0xFC00, // -inf
                        0x7E01, // NaN with payload
                    ];
                    for (k, chunk) in src.chunks_exact_mut(2).enumerate() {
                        if k % 17 == 0 {
                            chunk.copy_from_slice(&specials[(k / 17) % specials.len()].to_ne_bytes());
                        }
                    }
                }

                let mut dst_scalar = vec![0xA5u8; (dh as usize) * dst_rb];
                let mut dst_avx2 = vec![0xA5u8; (dh as usize) * dst_rb];

                let ok_s = hq_downsample_level(
                    ct, sw, sh, src_rb, &src, dw, dh, dst_rb, &mut dst_scalar,
                );
                let ok_a = unsafe {
                    if has_f16c {
                        hq_downsample_level_avx2_f16c(
                            ct, sw, sh, src_rb, &src, dw, dh, dst_rb, &mut dst_avx2,
                        )
                    } else {
                        hq_downsample_level_avx2(
                            ct, sw, sh, src_rb, &src, dw, dh, dst_rb, &mut dst_avx2,
                        )
                    }
                };
                assert!(ok_s && ok_a);
                assert_eq!(
                    dst_avx2, dst_scalar,
                    "Mismatch for ct={ct:?} src={sw}x{sh} dst={dw}x{dh} pad=({src_pad},{dst_pad})"
                );
            }
        }
    }

    #[test]
    fn hq_downsample_1010102_alpha_wraparound_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        // All-1s 1010102 pixel (alpha=3, channels=1023) triggers 64-bit wrap in K3x3.
        let sw = 21i32;
        let sh = 7i32;
        let dw = sw >> 1;
        let dh = sh >> 1;
        let mut src = vec![0xFFu8; (sw * sh * 4) as usize];
        // Also vary a few pixels
        for (i, px) in src.chunks_exact_mut(4).enumerate() {
            let v: u32 = if i % 3 == 0 {
                0xFFFF_FFFF
            } else {
                ((i as u32 & 3) << 30)
                    | (((i as u32 * 37) & 0x3FF) << 20)
                    | (((i as u32 * 73) & 0x3FF) << 10)
                    | ((i as u32 * 113) & 0x3FF)
            };
            px.copy_from_slice(&v.to_ne_bytes());
        }
        let mut dst_s = vec![0u8; (dw * dh * 4) as usize];
        let mut dst_a = vec![0u8; (dw * dh * 4) as usize];
        hq_downsample_level(
            ColorType::Rgba1010102,
            sw,
            sh,
            (sw * 4) as usize,
            &src,
            dw,
            dh,
            (dw * 4) as usize,
            &mut dst_s,
        );
        unsafe {
            hq_downsample_level_avx2(
                ColorType::Rgba1010102,
                sw,
                sh,
                (sw * 4) as usize,
                &src,
                dw,
                dh,
                (dw * 4) as usize,
                &mut dst_a,
            );
        }
        assert_eq!(dst_a, dst_s);
    }

    #[test]
    fn pixmap_fill_rect_avx2_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let cts = [
            ColorType::Alpha8,
            ColorType::Rgb565,
            ColorType::Rgba8888,
            ColorType::RgbaF16,
            ColorType::RgbaF32,
        ];
        let patterns: [[u8; 16]; 3] = [
            [0x00; 16],
            [0xFF; 16],
            [
                0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD,
                0xEE, 0xF0, 0x0F,
            ],
        ];
        for ct in cts {
            let bpp = color_type_bytes_per_pixel(ct) as usize;
            for &(w, h, pad, clip) in &[
                (1i32, 1i32, 0usize, IRect::from_wh(1, 1)),
                (7, 3, 0, IRect::from_wh(7, 3)),
                (64, 4, 0, IRect::from_wh(64, 4)),
                (73, 5, 16, IRect::make_ltrb(3, 1, 70, 4)),
                (130, 3, 0, IRect::from_wh(130, 3)),
            ] {
                let rb = (w as usize) * bpp + pad;
                for pat in &patterns {
                    let mut buf_s = vec![0x5Au8; (h as usize) * rb];
                    let mut buf_a = vec![0x5Au8; (h as usize) * rb];
                    pixmap_fill_rect(ct, &mut buf_s, rb, clip, pat);
                    unsafe {
                        pixmap_fill_rect_avx2(ct, &mut buf_a, rb, clip, pat);
                    }
                    assert_eq!(buf_a, buf_s, "ct={ct:?} w={w} h={h} pad={pad} clip={clip:?}");
                }
            }
        }
    }
}
