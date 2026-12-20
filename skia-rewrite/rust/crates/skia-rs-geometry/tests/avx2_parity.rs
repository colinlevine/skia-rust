//! Bit-exactness parity tests between AVX2 and scalar paths in `skia-rs-geometry`.

#[cfg(target_arch = "x86_64")]
mod avx2_tests {
    use skia_rs_geometry::{all_finite, all_finite_avx2, Matrix, Point, Point3, Rect};

    fn assert_f32_exact(a: f32, b: f32, ctx: &str) {
        if a.is_nan() && b.is_nan() {
            return;
        }
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "{ctx}: {a} ({:#010x}) != {b} ({:#010x})",
            a.to_bits(),
            b.to_bits()
        );
    }

    fn assert_pt_exact(a: Point, b: Point, ctx: &str) {
        assert_f32_exact(a.x, b.x, &format!("{ctx}.x"));
        assert_f32_exact(a.y, b.y, &format!("{ctx}.y"));
    }

    fn assert_pt3_exact(a: Point3, b: Point3, ctx: &str) {
        assert_f32_exact(a.x, b.x, &format!("{ctx}.x"));
        assert_f32_exact(a.y, b.y, &format!("{ctx}.y"));
        assert_f32_exact(a.z, b.z, &format!("{ctx}.z"));
    }

    fn assert_rect_exact(a: Rect, b: Rect, ctx: &str) {
        assert_f32_exact(a.left, b.left, &format!("{ctx}.left"));
        assert_f32_exact(a.top, b.top, &format!("{ctx}.top"));
        assert_f32_exact(a.right, b.right, &format!("{ctx}.right"));
        assert_f32_exact(a.bottom, b.bottom, &format!("{ctx}.bottom"));
    }

    fn gen_points(n: usize, seed: u64) -> Vec<Point> {
        let mut s = seed;
        let mut next = || -> f32 {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let i = ((s >> 32) as i32) as f32;
            i * 1e-6
        };
        (0..n).map(|_| Point::new(next(), next())).collect()
    }

    fn test_matrices() -> Vec<(&'static str, Matrix)> {
        let mut rot = Matrix::identity();
        rot.set_rotate_pivot(37.5, 12.25, -4.5);

        let mut rot90 = Matrix::identity();
        rot90.set_rotate(90.0);

        let mut skew = Matrix::identity();
        skew.set_skew(0.375, -1.125);
        skew.post_translate(-13.5, 29.25);

        let persp = Matrix::make_all(
            1.25, -0.5, 10.0,
            0.75, 2.0, -5.0,
            0.002, -0.003, 1.5,
        );

        let persp_zero_w = Matrix::make_all(
            2.0, 0.5, 3.0,
            -0.5, 1.5, -2.0,
            1.0, -1.0, 0.0, // z == 0 when x == y
        );

        vec![
            ("identity", Matrix::identity()),
            ("translate", Matrix::translate(13.5, -27.25)),
            ("scale", Matrix::scale_translate(2.5, -0.75, 0.0, 0.0)),
            ("scale_trans", Matrix::scale_translate(-1.333, 3.7, 101.25, -42.5)),
            ("rotate", rot),
            ("rotate90", rot90),
            ("skew", skew),
            ("persp", persp),
            ("persp_zero_w", persp_zero_w),
        ]
    }

    #[test]
    fn matrix_map_points_and_vectors_avx2_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let matrices = test_matrices();
        let lengths: Vec<usize> = (0..=33).chain([64, 65, 127, 128]).collect();

        for (name, m) in &matrices {
            for &n in &lengths {
                let mut src = gen_points(n, 0x1234_5678 ^ (n as u64));
                // Inject tricky values (zero, neg-zero, x==y for zero w in persp_zero_w)
                if n >= 3 {
                    src[0] = Point::new(0.0, 0.0);
                    src[1] = Point::new(-0.0, 5.0);
                    src[2] = Point::new(3.5, 3.5);
                }
                if n >= 9 {
                    src[7] = Point::new(f32::INFINITY, -1.0);
                    src[8] = Point::new(f32::NAN, 2.0);
                }

                let mut dst_scalar = vec![Point::ZERO; n];
                let mut dst_avx2 = vec![Point::ZERO; n];
                m.map_points(&mut dst_scalar, &src);
                // SAFETY: AVX2 verified above.
                unsafe { m.map_points_avx2(&mut dst_avx2, &src) };
                for i in 0..n {
                    assert_pt_exact(
                        dst_scalar[i],
                        dst_avx2[i],
                        &format!("map_points/{name}/n={n}/i={i}"),
                    );
                }

                // In-place parity
                let mut ip_scalar = src.clone();
                let mut ip_avx2 = src.clone();
                m.map_points_in_place(&mut ip_scalar);
                // SAFETY: AVX2 verified above.
                unsafe { m.map_points_in_place_avx2(&mut ip_avx2) };
                for i in 0..n {
                    assert_pt_exact(
                        ip_scalar[i],
                        ip_avx2[i],
                        &format!("map_points_in_place/{name}/n={n}/i={i}"),
                    );
                }

                // map_vectors out-of-place & in-place
                let mut v_scalar = vec![Point::ZERO; n];
                let mut v_avx2 = vec![Point::ZERO; n];
                m.map_vectors(&mut v_scalar, &src);
                // SAFETY: AVX2 verified above.
                unsafe { m.map_vectors_avx2(&mut v_avx2, &src) };
                for i in 0..n {
                    assert_pt_exact(
                        v_scalar[i],
                        v_avx2[i],
                        &format!("map_vectors/{name}/n={n}/i={i}"),
                    );
                }

                let mut vip_scalar = src.clone();
                let mut vip_avx2 = src.clone();
                m.map_vectors_in_place(&mut vip_scalar);
                // SAFETY: AVX2 verified above.
                unsafe { m.map_vectors_in_place_avx2(&mut vip_avx2) };
                for i in 0..n {
                    assert_pt_exact(
                        vip_scalar[i],
                        vip_avx2[i],
                        &format!("map_vectors_in_place/{name}/n={n}/i={i}"),
                    );
                }

                // map_points_to_homogeneous
                let mut h_scalar = vec![Point3::default(); n];
                let mut h_avx2 = vec![Point3::default(); n];
                m.map_points_to_homogeneous(&mut h_scalar, &src);
                // SAFETY: AVX2 verified above.
                unsafe { m.map_points_to_homogeneous_avx2(&mut h_avx2, &src) };
                for i in 0..n {
                    assert_pt3_exact(
                        h_scalar[i],
                        h_avx2[i],
                        &format!("map_points_to_homogeneous/{name}/n={n}/i={i}"),
                    );
                }
            }
        }
    }

    #[test]
    fn matrix_map_rect_avx2_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let rects = [
            Rect::make_empty(),
            Rect::make_ltrb(0.0, 0.0, 10.0, 20.0),
            Rect::make_ltrb(-15.5, 4.25, 33.75, -8.5), // unsorted
            Rect::make_ltrb(1e30, -1e30, 1e30, 1e30),  // overflow on scale
            Rect::make_ltrb(f32::NAN, 0.0, 10.0, 10.0),
            Rect::make_ltrb(0.0, f32::INFINITY, 10.0, 10.0),
            Rect::make_ltrb(-0.0, 0.0, 0.0, -0.0),
        ];

        for (name, m) in test_matrices() {
            for (ri, &r) in rects.iter().enumerate() {
                if m.is_scale_translate() {
                    let s = m.map_rect_scale_translate(r);
                    // SAFETY: AVX2 verified above.
                    let a = unsafe { m.map_rect_scale_translate_avx2(r) };
                    assert_rect_exact(s, a, &format!("map_rect_st/{name}/r={ri}"));
                }
                let s = m.map_rect_non_perspective(r);
                // SAFETY: AVX2 verified above.
                let a = unsafe { m.map_rect_non_perspective_avx2(r) };
                match (s, a) {
                    (None, None) => {}
                    (Some((sr, ss)), Some((ar, as_))) => {
                        assert_eq!(ss, as_, "stays_rect/{name}/r={ri}");
                        assert_rect_exact(sr, ar, &format!("map_rect_np/{name}/r={ri}"));
                    }
                    _ => panic!("map_rect_np Some/None mismatch for {name}/r={ri}"),
                }
            }
        }
    }

    #[test]
    fn rect_bounds_and_all_finite_avx2_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let lengths: Vec<usize> = (0..=33).chain([64, 65, 127, 128]).collect();

        for &n in &lengths {
            let pts = gen_points(n, 0xDEAD_BEEF ^ (n as u64));
            let s = Rect::bounds(&pts);
            // SAFETY: AVX2 verified above.
            let a = unsafe { Rect::bounds_avx2(&pts) };
            match (s, a) {
                (Some(sr), Some(ar)) => {
                    assert_rect_exact(sr, ar, &format!("rect_bounds/finite/n={n}"));
                }
                _ => panic!("expected finite bounds for n={n}"),
            }

            // Test non-finite injection at every position (both x and y) for n <= 33
            if n <= 33 {
                for bad_val in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                    for pos in 0..n {
                        for is_y in [false, true] {
                            let mut bad = pts.clone();
                            if is_y {
                                bad[pos].y = bad_val;
                            } else {
                                bad[pos].x = bad_val;
                            }
                            assert!(Rect::bounds(&bad).is_none());
                            // SAFETY: AVX2 verified above.
                            assert!(
                                unsafe { Rect::bounds_avx2(&bad) }.is_none(),
                                "bounds_avx2 failed to reject {bad_val} at pos={pos}, is_y={is_y}, n={n}"
                            );
                        }
                    }
                }
            }

            // all_finite parity
            let floats: Vec<f32> = pts.iter().flat_map(|p| [p.x, p.y]).collect();
            assert_eq!(all_finite(&floats), unsafe { all_finite_avx2(&floats) });
            if !floats.is_empty() {
                for pos in [0, floats.len() / 2, floats.len() - 1] {
                    for bad_val in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                        let mut bad_f = floats.clone();
                        bad_f[pos] = bad_val;
                        assert!(!all_finite(&bad_f));
                        assert!(!unsafe { all_finite_avx2(&bad_f) });
                    }
                }
            }
        }
    }
}
