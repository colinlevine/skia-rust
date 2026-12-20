//! Bit-exactness parity tests between AVX2 and scalar paths in `skia-rs-path`.

#[cfg(target_arch = "x86_64")]
mod avx2_tests {
    use skia_rs_geometry::{Matrix, Point, Rect};
    use skia_rs_path::analysis::{
        compute_convexity, compute_first_direction, compute_tight_bounds,
    };
    use skia_rs_path::builder::{
        interpolate_points_into, transform_non_persp_in_place, PathBuilder,
    };
    use skia_rs_path::simd_avx2::{
        all_points_eq_avx2, all_verbs_valid_avx2, compute_convexity_avx2,
        compute_first_direction_avx2, compute_segment_mask_avx2, compute_tight_bounds_avx2,
        find_max_y_avx2, interpolate_points_into_avx2, is_axis_aligned_avx2,
        points_is_finite_avx2, transform_non_persp_in_place_avx2, trimmed_bounds_avx2,
        trimmed_bounds_last_verb_avx2,
    };
    use skia_rs_path::types::{
        all_points_eq, compute_segment_mask, is_axis_aligned, trimmed_bounds, Convexity, Direction,
        FillType, PathIsAType, PathRaw, Verb,
    };

    fn assert_f32_exact(a: f32, b: f32, ctx: &str) {
        if a.is_nan() && b.is_nan() {
            return;
        }
        assert_eq!(a.to_bits(), b.to_bits(), "{ctx}: {a} != {b}");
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
            (((s >> 32) as i32) as f32) * 1e-6
        };
        (0..n).map(|_| Point::new(next(), next())).collect()
    }

    #[test]
    fn trimmed_bounds_and_tight_bounds_avx2_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let lengths: Vec<usize> = (0..=33).chain([64, 65, 128]).collect();
        for &n in &lengths {
            let pts = gen_points(n, 0xCAFE_BABE ^ (n as u64));
            // Build Move + (n-1) Lines [+ optional Close or trailing Move]
            let mut verbs = Vec::new();
            if n > 0 {
                verbs.push(Verb::Move);
                for _ in 1..n {
                    verbs.push(Verb::Line);
                }
            }
            for &suffix in &[None, Some(Verb::Close), Some(Verb::Move)] {
                let mut p = pts.clone();
                let mut v = verbs.clone();
                if let Some(sv) = suffix {
                    if n > 0 {
                        v.push(sv);
                        if sv == Verb::Move {
                            p.push(Point::new(999.0, -999.0));
                        }
                    }
                }
                let s = trimmed_bounds(&p, &v);
                // SAFETY: AVX2 verified above.
                let a = unsafe { trimmed_bounds_avx2(&p, &v) };
                let a2 = unsafe {
                    trimmed_bounds_last_verb_avx2(&p, v.len(), v.last().copied())
                };
                assert_eq!(s.is_some(), a.is_some());
                assert_eq!(s.is_some(), a2.is_some());
                if let (Some(sr), Some(ar), Some(ar2)) = (s, a, a2) {
                    assert_rect_exact(sr, ar, &format!("trimmed_bounds/n={n}/{suffix:?}"));
                    assert_rect_exact(sr, ar2, &format!("trimmed_bounds_lv/n={n}/{suffix:?}"));
                }

                // Tight bounds parity
                let ts = compute_tight_bounds(&p, &v, &[]);
                // SAFETY: AVX2 verified above.
                let ta = unsafe { compute_tight_bounds_avx2(&p, &v, &[]) };
                assert_rect_exact(ts, ta, &format!("tight_bounds/n={n}/{suffix:?}"));
            }

            // Inject NaN / Inf at every index for n <= 33
            if n > 0 && n <= 33 {
                for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                    for pos in 0..n {
                        let mut p = pts.clone();
                        p[pos].x = bad;
                        assert_eq!(
                            trimmed_bounds(&p, &verbs).is_some(),
                            unsafe { trimmed_bounds_avx2(&p, &verbs) }.is_some()
                        );
                        assert!(!unsafe { points_is_finite_avx2(&p) });
                        let ts = compute_tight_bounds(&p, &verbs, &[]);
                        let ta = unsafe { compute_tight_bounds_avx2(&p, &verbs, &[]) };
                        assert_rect_exact(ts, ta, &format!("tight_bounds_bad/n={n}/pos={pos}"));
                    }
                }
                assert!(unsafe { points_is_finite_avx2(&pts) });
            }
        }
    }

    #[test]
    fn verbs_segment_mask_and_predicates_avx2_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let lengths: Vec<usize> = (0..=66).chain([128, 131]).collect();
        for &n in &lengths {
            let mut raw = vec![0u8; n];
            let mut verbs = Vec::with_capacity(n);
            for i in 0..n {
                let b = (i % 6) as u8;
                raw[i] = b;
                verbs.push(Verb::from_u8(b).unwrap());
            }
            assert!(unsafe { all_verbs_valid_avx2(&raw) });
            assert_eq!(
                compute_segment_mask(&verbs),
                unsafe { compute_segment_mask_avx2(&verbs) },
                "seg_mask n={n}"
            );
            if n > 0 {
                for pos in [0, n / 2, n - 1] {
                    let mut bad = raw.clone();
                    bad[pos] = 6;
                    assert!(!unsafe { all_verbs_valid_avx2(&bad) });
                    bad[pos] = 255;
                    assert!(!unsafe { all_verbs_valid_avx2(&bad) });
                }
            }
        }

        // is_axis_aligned & all_points_eq across lengths 0..=33
        for n in 0..=33 {
            // Axis-aligned staircase
            let mut aa = Vec::with_capacity(n);
            let (mut x, mut y) = (0.0_f32, 0.0_f32);
            for i in 0..n {
                if i % 2 == 0 { x += 3.0; } else { y -= 2.0; }
                aa.push(Point::new(x, y));
            }
            assert_eq!(is_axis_aligned(&aa), unsafe { is_axis_aligned_avx2(&aa) });
            assert!(unsafe { is_axis_aligned_avx2(&aa) });
            if n >= 2 {
                for pos in 1..n {
                    let mut broken = aa.clone();
                    broken[pos] = Point::new(broken[pos - 1].x + 1.0, broken[pos - 1].y + 1.0);
                    assert!(!is_axis_aligned(&broken));
                    assert!(!unsafe { is_axis_aligned_avx2(&broken) });
                }
                let mut nan_aa = aa.clone();
                nan_aa[n - 1].x = f32::NAN;
                assert_eq!(is_axis_aligned(&nan_aa), unsafe { is_axis_aligned_avx2(&nan_aa) });
            }

            // all_points_eq
            let eq = vec![Point::new(4.5, -1.25); n];
            assert_eq!(all_points_eq(&eq), unsafe { all_points_eq_avx2(&eq) });
            if n >= 2 {
                for pos in 1..n {
                    let mut neq = eq.clone();
                    neq[pos].y += 0.5;
                    assert!(!all_points_eq(&neq));
                    assert!(!unsafe { all_points_eq_avx2(&neq) });
                }
            }
        }
    }

    #[test]
    fn convexity_first_dir_interpolate_and_transform_avx2_bit_exact() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        // Regular convex N-gons (N = 3..=40, CW & CCW) + concave star polygons + degenerate/NaN
        for n in 3..=40 {
            for &ccw in &[false, true] {
                let mut pts = Vec::with_capacity(n);
                let mut verbs = Vec::with_capacity(n + 1);
                for i in 0..n {
                    let a = (i as f32) * std::f32::consts::TAU / (n as f32);
                    let ang = if ccw { -a } else { a };
                    pts.push(Point::new(ang.cos() * 50.0, ang.sin() * 50.0));
                    verbs.push(if i == 0 { Verb::Move } else { Verb::Line });
                }
                verbs.push(Verb::Close);

                let cs = compute_convexity(&pts, &verbs, &[]);
                // SAFETY: AVX2 verified above.
                let ca = unsafe { compute_convexity_avx2(&pts, &verbs, &[]) };
                assert_eq!(cs, ca, "convexity polygon n={n} ccw={ccw}");

                let bounds = trimmed_bounds(&pts, &verbs).unwrap();
                let raw = PathRaw {
                    points: &pts,
                    verbs: &verbs,
                    conics: &[],
                    bounds,
                    fill_type: FillType::Winding,
                    convexity: Convexity::Unknown,
                    segment_mask: 1,
                };
                let ds = compute_first_direction(&raw);
                let da = unsafe { compute_first_direction_avx2(&raw) };
                assert_eq!(ds, da, "first_dir polygon n={n} ccw={ccw}");

                // Star (concave) when n >= 6
                if n >= 6 {
                    let mut star_pts = pts.clone();
                    for (i, p) in star_pts.iter_mut().enumerate() {
                        if i % 2 == 1 {
                            p.x *= 0.3;
                            p.y *= 0.3;
                        }
                    }
                    assert_eq!(
                        compute_convexity(&star_pts, &verbs, &[]),
                        unsafe { compute_convexity_avx2(&star_pts, &verbs, &[]) },
                        "star convexity n={n}"
                    );
                }
            }
        }

        // Duplicate points, -0.0, Inf, NaN in convexity & find_max_y ties
        let tricky = vec![
            Point::new(0.0, 10.0),
            Point::new(0.0, 10.0),
            Point::new(5.0, 10.0),
            Point::new(10.0, 20.0),
            Point::new(15.0, 20.0), // tie at max y=20 -> must keep index 3
            Point::new(20.0, f32::NAN),
            Point::new(25.0, 20.0),
            Point::new(30.0, -0.0),
        ];
        assert_eq!(unsafe { find_max_y_avx2(&tricky) }, 3);
        let tricky_verbs = vec![
            Verb::Move, Verb::Line, Verb::Line, Verb::Line,
            Verb::Line, Verb::Line, Verb::Line, Verb::Line,
        ];
        assert_eq!(
            compute_convexity(&tricky, &tricky_verbs, &[]),
            unsafe { compute_convexity_avx2(&tricky, &tricky_verbs, &[]) }
        );

        // Interpolation parity for n = 0..=33
        for n in 0..=33 {
            let from = gen_points(n, 111 ^ (n as u64));
            let to = gen_points(n, 222 ^ (n as u64));
            let mut out_s = vec![Point::ZERO; n];
            let mut out_a = vec![Point::ZERO; n];
            interpolate_points_into(&from, &to, 0.375, &mut out_s);
            unsafe { interpolate_points_into_avx2(&from, &to, 0.375, &mut out_a) };
            for i in 0..n {
                assert_f32_exact(out_s[i].x, out_a[i].x, &format!("interp.x n={n} i={i}"));
                assert_f32_exact(out_s[i].y, out_a[i].y, &format!("interp.y n={n} i={i}"));
            }
        }

        // transform_non_persp_in_place parity
        let mut pb = PathBuilder::new(FillType::Winding);
        pb.add_oval(Rect::make_ltrb(0.0, 0.0, 100.0, 50.0), Direction::Cw, 0);
        let mut m = Matrix::identity();
        m.set_rotate(30.0);
        m.post_translate(10.0, -20.0);

        let mut p_s = pb.buf.points.clone();
        let mut p_a = pb.buf.points.clone();
        let (mut t_s, mut d_s, mut i_s, mut c_s) = (
            PathIsAType::Oval,
            Direction::Cw,
            0u8,
            Convexity::ConvexCw,
        );
        let (mut t_a, mut d_a, mut i_a, mut c_a) = (t_s, d_s, i_s, c_s);
        transform_non_persp_in_place(&m, &mut p_s, &mut t_s, &mut d_s, &mut i_s, &mut c_s);
        unsafe {
            transform_non_persp_in_place_avx2(&m, &mut p_a, &mut t_a, &mut d_a, &mut i_a, &mut c_a);
        }
        assert_eq!((t_s, d_s, i_s, c_s), (t_a, d_a, i_a, c_a));
        for k in 0..p_s.len() {
            assert_f32_exact(p_s[k].x, p_a[k].x, "transform_np.x");
            assert_f32_exact(p_s[k].y, p_a[k].y, "transform_np.y");
        }
    }
}
