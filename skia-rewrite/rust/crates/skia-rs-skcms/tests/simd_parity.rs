//! Bit-exactness parity tests between SIMD (`transform_avx2` on x86_64, `transform_neon` on aarch64)
//! and scalar `transform` in `skia-rs-skcms`.

#[cfg(any(
    target_arch = "x86_64",
    all(target_arch = "aarch64", target_endian = "little")
))]
mod simd_tests {
    use skia_rs_skcms::profile::{SIG_CMYK, SIG_LAB, SIG_RGB, SIG_XYZ};
    use skia_rs_skcms::{
        primaries_to_xyzd50, transform, A2BRef, AlphaFormat, B2ARef, CurveRef, Matrix3x4,
        PixelBuffers, PixelFormat, ProfileRef, TransferFunction, CICP,
        SRGB_INVERSE_TRANSFER_FUNCTION, SRGB_TRANSFER_FUNCTION,
    };

    #[cfg(target_arch = "x86_64")]
    use skia_rs_skcms::transform_avx2;
    #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
    use skia_rs_skcms::transform_neon;

    fn simd_available() -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            std::is_x86_feature_detected!("avx2")
        }
        #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
        {
            std::arch::is_aarch64_feature_detected!("neon")
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_simd<'a>(
        buffers: PixelBuffers<'_>,
        src_fmt: PixelFormat,
        src_alpha: AlphaFormat,
        src_profile: &'a ProfileRef<'a>,
        dst_fmt: PixelFormat,
        dst_alpha: AlphaFormat,
        dst_profile: &'a ProfileRef<'a>,
        same_profile: bool,
        npixels: usize,
    ) -> bool {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: Caller verified AVX2 via `simd_available()`.
        unsafe {
            transform_avx2(
                buffers,
                src_fmt,
                src_alpha,
                src_profile,
                dst_fmt,
                dst_alpha,
                dst_profile,
                same_profile,
                npixels,
            )
        }
        #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
        // SAFETY: Caller verified NEON via `simd_available()`.
        unsafe {
            transform_neon(
                buffers,
                src_fmt,
                src_alpha,
                src_profile,
                dst_fmt,
                dst_alpha,
                dst_profile,
                same_profile,
                npixels,
            )
        }
    }

    fn lcg_bytes(len: usize, mut seed: u64) -> Vec<u8> {
        let mut out = vec![0u8; len];
        for b in &mut out {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *b = (seed >> 33) as u8;
        }
        out
    }

    fn all_pixel_formats() -> [PixelFormat; 42] {
        (0..42)
            .map(|i| PixelFormat::from_u32(i).unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    }

    #[test]
    fn skcms_simd_bit_exact_all_42_formats_and_lengths() {
        if !simd_available() {
            return;
        }
        let srgb = ProfileRef::srgb();
        let p3_m = primaries_to_xyzd50(0.680, 0.320, 0.265, 0.690, 0.150, 0.060, 0.3127, 0.3290)
            .unwrap();
        let mut p3 = srgb;
        p3.to_xyzd50 = p3_m;

        let formats = all_pixel_formats();
        let alphas = [
            AlphaFormat::Opaque,
            AlphaFormat::Unpremul,
            AlphaFormat::PremulAsEncoded,
        ];
        let lengths = [0usize, 1, 3, 4, 7, 8, 9, 15, 16, 17, 63, 64, 65, 73];

        // 1) Every format -> Rgba8888 AND Rgba8888 -> every format across lengths
        for &fmt in &formats {
            for &npixels in &[0usize, 1, 3, 7, 8, 9, 64, 65] {
                let src = lcg_bytes(npixels * fmt.bytes_per_pixel(), 0xA1B2 ^ (fmt as u64));
                let mut dst_s = vec![0xCCu8; npixels * 4];
                let mut dst_v = vec![0xCCu8; npixels * 4];

                let ok_s = transform(
                    PixelBuffers::Separate {
                        src: &src,
                        dst: &mut dst_s,
                    },
                    fmt,
                    AlphaFormat::Unpremul,
                    &srgb,
                    PixelFormat::Rgba8888,
                    AlphaFormat::PremulAsEncoded,
                    &p3,
                    false,
                    npixels,
                );
                let ok_v = run_simd(
                    PixelBuffers::Separate {
                        src: &src,
                        dst: &mut dst_v,
                    },
                    fmt,
                    AlphaFormat::Unpremul,
                    &srgb,
                    PixelFormat::Rgba8888,
                    AlphaFormat::PremulAsEncoded,
                    &p3,
                    false,
                    npixels,
                );
                assert_eq!(ok_s, ok_v, "load {fmt:?} n={npixels}");
                if ok_s {
                    assert_eq!(dst_s, dst_v, "load mismatch {fmt:?} n={npixels}");
                }

                let src_rgba = lcg_bytes(npixels * 4, 0xC3D4 ^ (fmt as u64));
                let mut dst_s2 = vec![0x55u8; npixels * fmt.bytes_per_pixel()];
                let mut dst_v2 = vec![0x55u8; npixels * fmt.bytes_per_pixel()];
                let ok_s2 = transform(
                    PixelBuffers::Separate {
                        src: &src_rgba,
                        dst: &mut dst_s2,
                    },
                    PixelFormat::Rgba8888,
                    AlphaFormat::PremulAsEncoded,
                    &p3,
                    fmt,
                    AlphaFormat::Unpremul,
                    &srgb,
                    false,
                    npixels,
                );
                let ok_v2 = run_simd(
                    PixelBuffers::Separate {
                        src: &src_rgba,
                        dst: &mut dst_v2,
                    },
                    PixelFormat::Rgba8888,
                    AlphaFormat::PremulAsEncoded,
                    &p3,
                    fmt,
                    AlphaFormat::Unpremul,
                    &srgb,
                    false,
                    npixels,
                );
                assert_eq!(ok_s2, ok_v2, "store {fmt:?} n={npixels}");
                if ok_s2 {
                    assert_eq!(dst_s2, dst_v2, "store mismatch {fmt:?} n={npixels}");
                }
            }
        }

        // 2) In-place transforms across all alpha combinations & lengths
        for &sa in &alphas {
            for &da in &alphas {
                for &npixels in &lengths {
                    let mut buf_s = lcg_bytes(npixels * 4, 0x9988 ^ (npixels as u64));
                    if npixels >= 2 {
                        buf_s[3] = 0; // a == 0 for unpremul division edge case
                        buf_s[7] = 255;
                    }
                    let mut buf_v = buf_s.clone();
                    assert!(transform(
                        PixelBuffers::InPlace(&mut buf_s),
                        PixelFormat::Bgra8888,
                        sa,
                        &srgb,
                        PixelFormat::Rgba8888,
                        da,
                        &p3,
                        false,
                        npixels,
                    ));
                    assert!(run_simd(
                        PixelBuffers::InPlace(&mut buf_v),
                        PixelFormat::Bgra8888,
                        sa,
                        &srgb,
                        PixelFormat::Rgba8888,
                        da,
                        &p3,
                        false,
                        npixels,
                    ));
                    assert_eq!(buf_s, buf_v, "inplace {sa:?}->{da:?} n={npixels}");
                }
            }
        }
    }

    #[test]
    fn skcms_simd_bit_exact_hdr_pq_hlg_lab_cmyk_clut_and_edge_floats() {
        if !simd_available() {
            return;
        }
        let srgb = ProfileRef::srgb();
        let xyzd50 = ProfileRef::xyzd50();
        let rec2020_m =
            primaries_to_xyzd50(0.708, 0.292, 0.170, 0.797, 0.131, 0.046, 0.3127, 0.3290)
                .unwrap();

        // Construct F32 pixels with normal, out-of-gamut, negative, -0.0, +0.0, ±Inf, and NaN
        let finite_and_inf_vals: [f32; 16] = [
            0.0, -0.0, 0.01, 0.04045, 0.5, 1.0, 1.5, -0.25,
            0.125, f32::INFINITY, f32::NEG_INFINITY, 0.9999,
            0.2, 0.75, 0.0001, 2.5,
        ];
        let edge_vals_with_nan: [f32; 16] = [
            0.0, -0.0, 0.01, 0.04045, 0.5, 1.0, 1.5, -0.25,
            f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.9999,
            0.2, 0.75, 0.0001, 2.5,
        ];
        let npixels = 19usize;
        let mut src_f32 = vec![0u8; npixels * 16];
        let mut src_f32_nan = vec![0u8; npixels * 16];
        for i in 0..npixels {
            for ch in 0..4 {
                let val = finite_and_inf_vals[(i * 4 + ch) % finite_and_inf_vals.len()];
                let val_nan = edge_vals_with_nan[(i * 4 + ch) % edge_vals_with_nan.len()];
                let o = i * 16 + ch * 4;
                src_f32[o..o + 4].copy_from_slice(&val.to_ne_bytes());
                src_f32_nan[o..o + 4].copy_from_slice(&val_nan.to_ne_bytes());
            }
        }

        // PQ profile
        let mut pq_prof = xyzd50;
        pq_prof.to_xyzd50 = rec2020_m;
        pq_prof.has_cicp = true;
        pq_prof.cicp = CICP {
            color_primaries: 9,
            transfer_characteristics: 16,
            matrix_coefficients: 0,
            video_full_range_flag: 1,
        };

        // HLG profile
        let mut hlg_prof = pq_prof;
        hlg_prof.cicp.transfer_characteristics = 18;

        // Gamma-only profile
        let mut gamma_prof = srgb;
        gamma_prof.trc = [CurveRef::Parametric(TransferFunction {
            g: 2.2,
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 0.0,
            e: 0.0,
            f: 0.0,
        }); 3];

        // Lab A2B / B2A + 8-bit CLUT + 3x4 matrix + Table8 curve profile
        let tbl8: Vec<u8> = (0..=255u8).collect();
        let grid_2x2x2: Vec<u8> = (0..24u8).map(|i| i.wrapping_mul(11)).collect();
        let mut lab_a2b = ProfileRef {
            data_color_space: SIG_RGB,
            pcs: SIG_LAB,
            trc: [CurveRef::Parametric(SRGB_TRANSFER_FUNCTION); 3],
            to_xyzd50: srgb.to_xyzd50,
            a2b: A2BRef {
                input_curves: [
                    CurveRef::Table8(&tbl8),
                    CurveRef::Table8(&tbl8),
                    CurveRef::Table8(&tbl8),
                    CurveRef::Parametric(TransferFunction::default()),
                ],
                grid_8: Some(&grid_2x2x2),
                grid_16: None,
                input_channels: 3,
                grid_points: [2, 2, 2, 0],
                matrix_curves: [CurveRef::Parametric(SRGB_INVERSE_TRANSFER_FUNCTION); 3],
                matrix: Matrix3x4 {
                    vals: [
                        [0.9, 0.05, 0.02, 0.01],
                        [0.02, 0.95, 0.01, -0.01],
                        [0.01, 0.03, 0.92, 0.02],
                    ],
                },
                matrix_channels: 3,
                output_channels: 3,
                output_curves: [CurveRef::Parametric(SRGB_TRANSFER_FUNCTION); 3],
            },
            b2a: B2ARef::default(),
            cicp: CICP::default(),
            has_trc: false,
            has_to_xyzd50: false,
            has_a2b: true,
            has_b2a: false,
            has_cicp: false,
        };
        let lab_b2a = ProfileRef {
            data_color_space: SIG_RGB,
            pcs: SIG_LAB,
            trc: [CurveRef::Parametric(SRGB_TRANSFER_FUNCTION); 3],
            to_xyzd50: srgb.to_xyzd50,
            a2b: A2BRef::default(),
            b2a: B2ARef {
                input_curves: [CurveRef::Parametric(SRGB_TRANSFER_FUNCTION); 3],
                input_channels: 3,
                matrix_channels: 3,
                matrix_curves: [CurveRef::Parametric(SRGB_INVERSE_TRANSFER_FUNCTION); 3],
                matrix: lab_a2b.a2b.matrix,
                output_curves: [
                    CurveRef::Table8(&tbl8),
                    CurveRef::Table8(&tbl8),
                    CurveRef::Table8(&tbl8),
                    CurveRef::Parametric(TransferFunction::default()),
                ],
                grid_8: Some(&grid_2x2x2),
                grid_16: None,
                grid_points: [2, 2, 2, 0],
                output_channels: 3,
            },
            cicp: CICP::default(),
            has_trc: false,
            has_to_xyzd50: false,
            has_a2b: false,
            has_b2a: true,
            has_cicp: false,
        };
        // CMYK 4-channel profile
        let grid_cmyk: Vec<u8> = (0..(16 * 3)).map(|i| (i * 5) as u8).collect();
        let mut cmyk_prof = lab_a2b;
        cmyk_prof.data_color_space = SIG_CMYK;
        cmyk_prof.pcs = SIG_XYZ;
        cmyk_prof.a2b.input_channels = 4;
        cmyk_prof.a2b.grid_points = [2, 2, 2, 2];
        cmyk_prof.a2b.grid_8 = Some(&grid_cmyk);
        cmyk_prof.a2b.input_curves[3] = CurveRef::Table8(&tbl8);
        let _ = &mut lab_a2b;

        let pairs: &[(&str, &ProfileRef<'_>, &ProfileRef<'_>, PixelFormat)] = &[
            ("pq->xyz/f32", &pq_prof, &xyzd50, PixelFormat::RgbaFfff),
            ("xyz->pq/f32", &xyzd50, &pq_prof, PixelFormat::RgbaFfff),
            ("hlg->xyz/f32", &hlg_prof, &xyzd50, PixelFormat::RgbaFfff),
            ("xyz->hlg/f32", &xyzd50, &hlg_prof, PixelFormat::RgbaFfff),
            ("hlg->pq/f32", &hlg_prof, &pq_prof, PixelFormat::RgbaFfff),
            ("gamma->srgb/8888", &gamma_prof, &srgb, PixelFormat::Rgba8888),
            ("srgb->gamma/16le", &srgb, &gamma_prof, PixelFormat::Rgba16161616Le),
            ("srgb->gamma/16be", &srgb, &gamma_prof, PixelFormat::Rgba16161616Be),
            ("lab_a2b->srgb/8888", &lab_a2b, &srgb, PixelFormat::Rgba8888),
            ("srgb->lab_b2a/8888", &srgb, &lab_b2a, PixelFormat::Rgba8888),
            ("cmyk->srgb/8888", &cmyk_prof, &srgb, PixelFormat::Rgba8888),
            ("srgb->xr10/101010x", &srgb, &srgb, PixelFormat::Rgb101010xXr),
            ("srgb->xr10/10101010", &srgb, &srgb, PixelFormat::Rgba10101010Xr),
            ("srgb->hhhh", &srgb, &srgb, PixelFormat::RgbaHhhh),
            ("srgb->hhhh_norm", &srgb, &srgb, PixelFormat::RgbaHhhhNorm),
        ];

        for &(label, sp, dp, dst_fmt) in pairs {
            // For clamped/integer dst formats, also exercise NaN inputs to verify clamp(NaN) == 0.
            let src_buf: &[u8] = if dst_fmt == PixelFormat::RgbaFfff || dst_fmt == PixelFormat::RgbaHhhh {
                &src_f32
            } else {
                &src_f32_nan
            };
            let mut dst_s = vec![0xAAu8; npixels * dst_fmt.bytes_per_pixel()];
            let mut dst_v = vec![0xAAu8; npixels * dst_fmt.bytes_per_pixel()];
            assert!(
                transform(
                    PixelBuffers::Separate {
                        src: src_buf,
                        dst: &mut dst_s
                    },
                    PixelFormat::RgbaFfff,
                    AlphaFormat::Unpremul,
                    sp,
                    dst_fmt,
                    AlphaFormat::Unpremul,
                    dp,
                    false,
                    npixels,
                ),
                "scalar failed for {label}"
            );
            assert!(
                run_simd(
                    PixelBuffers::Separate {
                        src: src_buf,
                        dst: &mut dst_v
                    },
                    PixelFormat::RgbaFfff,
                    AlphaFormat::Unpremul,
                    sp,
                    dst_fmt,
                    AlphaFormat::Unpremul,
                    dp,
                    false,
                    npixels,
                ),
                "simd failed for {label}"
            );
            if dst_fmt == PixelFormat::RgbaFfff {
                for i in 0..(npixels * 4) {
                    let a = f32::from_ne_bytes(dst_s[i * 4..i * 4 + 4].try_into().unwrap());
                    let b = f32::from_ne_bytes(dst_v[i * 4..i * 4 + 4].try_into().unwrap());
                    if a.is_nan() && b.is_nan() {
                        continue;
                    }
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "{label} f32 lane {i}: {a} ({:#010x}) != {b} ({:#010x})",
                        a.to_bits(),
                        b.to_bits()
                    );
                }
            } else {
                assert_eq!(dst_s, dst_v, "{label} bytes mismatch");
            }
        }
    }
}
