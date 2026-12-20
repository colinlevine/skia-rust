//! Scalar-vs-AVX2 bit-exact parity tests for `skia-rs-pdf-device::bitmap`.

#[cfg(target_arch = "x86_64")]
mod avx2_bitmap_tests {
    use skia_rs_pdf_device::bitmap::{
        bgra_to_rgb24_avx2, bgra_to_rgb24_scalar, extract_bgra_alpha_chunks,
        extract_bgra_alpha_chunks_avx2, extract_bgra_rgb_chunks, extract_bgra_rgb_chunks_avx2,
        extract_bgra_rgb_chunks_opaque, extract_bgra_rgb_chunks_opaque_avx2,
        extract_rgba_rgb_chunks, extract_rgba_rgb_chunks_avx2, extract_rgba_rgb_chunks_opaque,
        extract_rgba_rgb_chunks_opaque_avx2, is_all_opaque_u32, is_all_opaque_u32_avx2,
        rgba_to_rgb24_avx2, rgba_to_rgb24_scalar, u32_to_a8_avx2, u32_to_a8_scalar,
    };

    fn make_pixels(len: usize, seed_init: u64) -> Vec<u32> {
        let mut seed = seed_init;
        (0..len)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (seed >> 32) as u32
            })
            .collect()
    }

    #[test]
    fn test_bgra_rgba_rgb24_and_a8_lengths_0_to_67_plus_multichunk() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }

        let mut lengths: Vec<usize> = (0..=67).collect();
        lengths.extend_from_slice(&[127, 128, 129, 1023, 1024, 1025, 2600, 4091, 4092, 4093, 9000]);

        for len in lengths {
            let src = make_pixels(len, 0x1234_5678_9ABC_DEF0 ^ (len as u64));

            // 1. BGRA -> RGB24
            let mut rgb_scalar = vec![0xAAu8; len * 3];
            let mut rgb_avx2 = vec![0x55u8; len * 3];
            bgra_to_rgb24_scalar(&src, &mut rgb_scalar);
            unsafe { bgra_to_rgb24_avx2(&src, &mut rgb_avx2) };
            assert_eq!(rgb_avx2, rgb_scalar, "BGRA->RGB24 mismatch at len={len}");

            // 2. RGBA -> RGB24
            let mut rgba_scalar = vec![0xAAu8; len * 3];
            let mut rgba_avx2 = vec![0x55u8; len * 3];
            rgba_to_rgb24_scalar(&src, &mut rgba_scalar);
            unsafe { rgba_to_rgb24_avx2(&src, &mut rgba_avx2) };
            assert_eq!(rgba_avx2, rgba_scalar, "RGBA->RGB24 mismatch at len={len}");

            // 3. BGRA/RGBA -> A8
            let mut a8_scalar = vec![0xAAu8; len];
            let mut a8_avx2 = vec![0x55u8; len];
            u32_to_a8_scalar(&src, &mut a8_scalar);
            unsafe { u32_to_a8_avx2(&src, &mut a8_avx2) };
            assert_eq!(a8_avx2, a8_scalar, "U32->A8 mismatch at len={len}");

            // 4. Chunked opaque BGRA/RGBA & A8
            let mut c_bgra_s = Vec::new();
            let mut c_bgra_a = Vec::new();
            let mut sizes_s = Vec::new();
            let mut sizes_a = Vec::new();
            extract_bgra_rgb_chunks_opaque(&src, |c| {
                sizes_s.push(c.len());
                c_bgra_s.extend_from_slice(c);
            });
            unsafe {
                extract_bgra_rgb_chunks_opaque_avx2(&src, |c| {
                    sizes_a.push(c.len());
                    c_bgra_a.extend_from_slice(c);
                });
            }
            assert_eq!(sizes_a, sizes_s, "BGRA opaque chunk sizes at len={len}");
            assert_eq!(c_bgra_a, c_bgra_s, "BGRA opaque chunks at len={len}");

            let mut c_rgba_s = Vec::new();
            let mut c_rgba_a = Vec::new();
            extract_rgba_rgb_chunks_opaque(&src, |c| c_rgba_s.extend_from_slice(c));
            unsafe { extract_rgba_rgb_chunks_opaque_avx2(&src, |c| c_rgba_a.extend_from_slice(c)) };
            assert_eq!(c_rgba_a, c_rgba_s, "RGBA opaque chunks at len={len}");

            let mut c_a8_s = Vec::new();
            let mut c_a8_a = Vec::new();
            extract_bgra_alpha_chunks(&src, |c| c_a8_s.extend_from_slice(c));
            unsafe { extract_bgra_alpha_chunks_avx2(&src, |c| c_a8_a.extend_from_slice(c)) };
            assert_eq!(c_a8_a, c_a8_s, "A8 chunks at len={len}");
        }
    }

    #[test]
    fn test_is_all_opaque_u32_avx2_all_lengths_and_positions() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }

        for len in 0..=67usize {
            let mut pixels: Vec<u32> = make_pixels(len, 0xCAFE_BABE ^ (len as u64))
                .into_iter()
                .map(|p| p | 0xFF00_0000)
                .collect();

            // All opaque -> both must return true
            assert!(is_all_opaque_u32(&pixels));
            assert!(unsafe { is_all_opaque_u32_avx2(&pixels) });

            // Set single pixel to alpha = 0xFE, 0x80, or 0x00 at EVERY index
            for pos in 0..len {
                let saved = pixels[pos];
                for alpha in [0xFEu32, 0x80, 0x01, 0x00] {
                    pixels[pos] = (saved & 0x00FF_FFFF) | (alpha << 24);
                    let s = is_all_opaque_u32(&pixels);
                    let a = unsafe { is_all_opaque_u32_avx2(&pixels) };
                    assert!(!s, "scalar should be false at len={len}, pos={pos}, alpha={alpha:#x}");
                    assert_eq!(a, s, "avx2 mismatch at len={len}, pos={pos}, alpha={alpha:#x}");
                }
                pixels[pos] = saved;
            }
        }

        // Large buffer with single non-opaque pixel at very end
        let mut big = vec![0xFF11_2233u32; 4099];
        assert!(unsafe { is_all_opaque_u32_avx2(&big) });
        big[4098] = 0xFE11_2233;
        assert!(!unsafe { is_all_opaque_u32_avx2(&big) });
    }

    #[test]
    fn test_non_opaque_rgb_extraction_bgra_and_rgba_avx2_parity() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }

        for &(w, h) in &[(1, 1), (7, 3), (8, 4), (9, 5), (17, 13), (65, 40)] {
            let mut bgra: Vec<u32> = make_pixels(w * h, (w * 997 + h) as u64)
                .into_iter()
                .map(|p| if (p >> 24) == 0 { p | 0x8000_0000 } else { p })
                .collect();

            // Sprinkle alpha==0 pixels at corners, edges, 8-pixel boundaries, and chunk boundaries
            bgra[0] = 0;
            bgra[w - 1] = 0;
            bgra[(h - 1) * w] = 0;
            bgra[w * h - 1] = 0;
            if w * h > 15 {
                bgra[7] = 0x0012_3456; // alpha==0 with non-zero RGB
                bgra[8] = 0;
                bgra[15] = 0;
            }
            if w * h > 1025 {
                bgra[1023] = 0;
                bgra[1024] = 0;
            }

            // Construct exact equivalent RGBA pixels (swap R and B bytes)
            let rgba: Vec<u32> = bgra
                .iter()
                .map(|&p| {
                    let a = p & 0xFF00_0000;
                    let r = (p >> 16) & 0xFF;
                    let g = (p >> 8) & 0xFF;
                    let b = p & 0xFF;
                    a | (b << 16) | (g << 8) | r
                })
                .collect();

            let mut bgra_s = Vec::new();
            let mut bgra_a = Vec::new();
            let mut rgba_s = Vec::new();
            let mut rgba_a = Vec::new();

            extract_bgra_rgb_chunks(&bgra, w, h, |c| bgra_s.extend_from_slice(c));
            unsafe { extract_bgra_rgb_chunks_avx2(&bgra, w, h, |c| bgra_a.extend_from_slice(c)) };
            extract_rgba_rgb_chunks(&rgba, w, h, |c| rgba_s.extend_from_slice(c));
            unsafe { extract_rgba_rgb_chunks_avx2(&rgba, w, h, |c| rgba_a.extend_from_slice(c)) };

            assert_eq!(bgra_a, bgra_s, "BGRA non-opaque mismatch for {w}x{h}");
            assert_eq!(rgba_s, bgra_s, "RGBA vs BGRA scalar mismatch for {w}x{h}");
            assert_eq!(rgba_a, rgba_s, "RGBA non-opaque avx2 mismatch for {w}x{h}");
        }
    }
}
