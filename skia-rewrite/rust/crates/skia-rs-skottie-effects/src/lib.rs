#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia Skottie layer effects and layer styles
//! (Phase 5.18 `skia-rs-skottie-effects`, all 31 files in `modules/skottie/src/effects/`).

pub mod color;
pub mod dispatch;
pub mod filters;
pub mod math;
pub mod shaders;

#[cfg(test)]
mod tests {
    use crate::color::*;
    use crate::dispatch::*;
    use crate::filters::*;
    use crate::math::*;
    use crate::shaders::*;

    fn assert_near(a: f32, b: f32, eps: f32) {
        assert!(
            (a - b).abs() <= eps,
            "expected {} ~= {} (diff {}, eps {})",
            a,
            b,
            (a - b).abs(),
            eps
        );
    }

    #[test]
    fn test_effect_and_style_dispatch() {
        assert_eq!(
            find_effect_kind(Some("ADBE Black&White"), -1),
            EffectKind::BlackAndWhite
        );
        assert_eq!(
            find_effect_kind(Some("ADBE Brightness & Contrast 2"), -1),
            EffectKind::BrightnessContrast
        );
        assert_eq!(find_effect_kind(Some("ADBE Bulge"), -1), EffectKind::Bulge);
        assert_eq!(
            find_effect_kind(Some("ADBE Fractal Noise"), -1),
            EffectKind::FractalNoise
        );
        assert_eq!(
            find_effect_kind(Some("CC Sphere"), -1),
            EffectKind::Sphere
        );
        assert_eq!(find_effect_kind(Some("CC Toner"), -1), EffectKind::CCToner);
        assert_eq!(
            find_effect_kind(Some("SkSL Color Filter"), -1),
            EffectKind::SkSLColorFilter
        );
        assert_eq!(
            find_effect_kind(Some("SkSL Shader"), -1),
            EffectKind::SkSLShader
        );

        // Legacy fallback when mn is missing or unknown
        assert_eq!(find_effect_kind(None, 20), EffectKind::Tint);
        assert_eq!(find_effect_kind(None, 21), EffectKind::Fill);
        assert_eq!(find_effect_kind(None, 23), EffectKind::Tritone);
        assert_eq!(find_effect_kind(None, 25), EffectKind::DropShadow);
        assert_eq!(find_effect_kind(None, 26), EffectKind::RadialWipe);
        assert_eq!(find_effect_kind(None, 29), EffectKind::GaussianBlur);
        assert_eq!(find_effect_kind(Some("Unknown"), -1), EffectKind::Unsupported);

        // Styles
        assert_eq!(find_style_kind(0), StyleKind::Unsupported);
        assert_eq!(find_style_kind(1), StyleKind::DropShadow);
        assert_eq!(find_style_kind(2), StyleKind::InnerShadow);
        assert_eq!(find_style_kind(3), StyleKind::OuterGlow);
        assert_eq!(find_style_kind(4), StyleKind::InnerGlow);
        assert_eq!(find_style_kind(5), StyleKind::Unsupported);
        assert_eq!(find_style_kind(7), StyleKind::ColorOverlay);
        assert_eq!(find_style_kind(99), StyleKind::Unsupported);
    }

    #[test]
    fn test_black_and_white() {
        let c = black_and_white_coeffs([40.0, 60.0, 40.0, 60.0, 20.0, 80.0]);
        assert_near(c[0], 0.4, 1e-6);
        assert_near(c[4], 0.2, 1e-6);
        assert_near(c[5], 0.8, 1e-6);
        assert!(BLACK_AND_WHITE_SKSL.contains("uniform half kR, kY, kG, kC, kB, kM;"));
    }

    #[test]
    fn test_brightness_contrast_modern_and_legacy() {
        let modern = compute_brightness_contrast(75.0, 50.0, 0.0);
        assert!(!modern.is_legacy);
        assert!(modern.has_brightness);
        assert!(modern.has_contrast);
        assert_near(modern.brightness_coeff, 2.0f32.powf(0.5 * 1.8), 1e-5);
        let b = SK_SCALAR_PI * 0.5;
        assert_near(modern.contrast_coeffs[0], -2.0 * b / 3.0, 1e-5);
        assert_near(modern.contrast_coeffs[1], b, 1e-5);
        assert_near(modern.contrast_coeffs[2], 1.0 - b / 3.0, 1e-5);

        let noop = compute_brightness_contrast(0.0, 0.0, 0.0);
        assert!(!noop.has_brightness);
        assert!(!noop.has_contrast);

        let legacy = compute_brightness_contrast(0.0, -100.0, 1.0);
        assert!(legacy.is_legacy);
        assert_near(legacy.legacy_matrix[0], 0.0, 1e-6);
        assert_near(legacy.legacy_matrix[4], 0.5, 1e-6);
        assert_near(legacy.legacy_matrix[18], 1.0, 1e-6);
    }

    #[test]
    fn test_cc_toner_modes() {
        let black = 0xFF00_0000;
        let white = 0xFFFF_FFFF;
        let red = 0xFFFF_0000;
        let green = 0xFF00_FF00;
        let blue = 0xFF00_00FF;

        let duo = compute_cc_toner(1.0, black, red, green, blue, white, 0.0);
        assert_eq!(duo.colors[0], black);
        assert_eq!(duo.colors[2], 0xFF80_8080);
        assert_eq!(duo.colors[4], white);
        assert_near(duo.weight, 1.0, 1e-6);

        let tri = compute_cc_toner(2.0, black, red, green, blue, white, 25.0);
        assert_eq!(tri.colors[0], black);
        assert_eq!(tri.colors[2], green);
        assert_eq!(tri.colors[4], white);
        assert_near(tri.weight, 0.75, 1e-6);

        let pent = compute_cc_toner(3.0, black, red, green, blue, white, 50.0);
        assert_eq!(pent.colors, [black, red, green, blue, white]);

        let solid = compute_cc_toner(99.0, black, red, green, blue, white, 0.0);
        assert_eq!(solid.colors, [green; 5]);
    }

    #[test]
    fn test_color_overlay_and_fill() {
        let cm = compute_color_overlay_matrix([1.0, 0.5, 0.25, 0.8], 50.0);
        assert_near(cm[0], 0.5, 1e-6);
        assert_near(cm[4], 0.5, 1e-6);
        assert_near(cm[9], 0.25, 1e-6);
        assert_near(cm[14], 0.125, 1e-6);
        assert_near(cm[18], 0.8, 1e-6);

        let filled = compute_fill_color([1.0, 0.0, 0.5, 1.0], 0.5);
        assert_eq!(filled, 0x80FF_0080);
    }

    #[test]
    fn test_hue_saturation() {
        let inactive = compute_hue_saturation(2.0, 90.0, 50.0, 20.0);
        assert!(!inactive.active);

        let p = compute_hue_saturation(1.0, 180.0, 50.0, 50.0);
        assert!(p.active);
        assert!(p.has_hue);
        assert_near(p.hue_matrix[4], 0.5, 1e-6);
        assert!(p.has_sat);
        assert_near(p.chroma_scale, 2.0, 1e-5);
        assert!(p.has_light);
        assert_near(p.light_matrix[0], 0.5, 1e-6);
        assert_near(p.light_matrix[4], 0.5, 1e-6);

        // Max saturation clamp at 126
        let max_sat = compute_hue_saturation(1.0, 0.0, 100.0, -50.0);
        assert_near(max_sat.chroma_scale, 126.0, 1e-5);
        assert_near(max_sat.light_matrix[0], 0.5, 1e-6);
        assert_near(max_sat.light_matrix[4], 0.0, 1e-6);
    }

    #[test]
    fn test_invert_rgb_hsl_yiq() {
        let rgb = compute_invert(1.0);
        assert!(!rgb.is_hsl);
        assert_near(rgb.matrix[0], -1.0, 1e-6);
        assert_near(rgb.matrix[4], 1.0, 1e-6);
        assert_near(rgb.matrix[18], 1.0, 1e-6);

        let hsl = compute_invert(6.0);
        assert!(hsl.is_hsl);
        assert_near(hsl.matrix[4], 0.5, 1e-6);
        assert_near(hsl.matrix[9], 1.0, 1e-6);

        // YIQ invert Y should roughly map white (1,1,1) -> (0,0,0) and black (0,0,0) -> (1,1,1)
        let yiq_y = compute_invert(12.0);
        assert!(!yiq_y.is_hsl);
        assert_near(yiq_y.matrix[4], 1.0, 1e-5);
        assert_near(yiq_y.matrix[9], 1.0, 1e-5);
        assert_near(yiq_y.matrix[14], 1.0, 1e-5);
    }

    #[test]
    fn test_levels_lut() {
        let mut lut = [0u8; 256];
        let noop = LevelsChannelMapper {
            in_black: 0.0,
            in_white: 1.0,
            out_black: 0.0,
            out_white: 1.0,
            gamma: 1.0,
        };
        let clip = LevelsClipInfo {
            clip_black: 1.0,
            clip_white: 1.0,
        };
        assert!(!build_levels_lut(&noop, &clip, &mut lut));

        // Inverted output
        let inv = LevelsChannelMapper {
            in_black: 0.0,
            in_white: 1.0,
            out_black: 1.0,
            out_white: 0.0,
            gamma: 1.0,
        };
        assert!(build_levels_lut(&inv, &clip, &mut lut));
        assert_eq!(lut[0], 255);
        assert_eq!(lut[255], 0);

        // Degenerate dIn == 0 must not NaN
        let deg = LevelsChannelMapper {
            in_black: 0.5,
            in_white: 0.5,
            out_black: 0.0,
            out_white: 1.0,
            gamma: 1.0,
        };
        assert!(build_levels_lut(&deg, &clip, &mut lut));
        assert_eq!(lut[0], 0);
        assert_eq!(lut[255], 255);

        assert_eq!(easy_levels_channel_mask(1.0), 0b1110);
        assert_eq!(easy_levels_channel_mask(5.0), 0b0001);
        assert_eq!(easy_levels_channel_mask(9.0), 0);
    }

    #[test]
    fn test_shift_channels_and_tint_tritone() {
        let sc = compute_shift_channels(5.0, 3.0, 4.0, 9.0);
        assert!(sc.expand_to_bbox);
        assert_near(sc.matrix[0], SK_LUM_COEFF_R, 1e-6);
        assert_near(sc.matrix[1], SK_LUM_COEFF_G, 1e-6);
        assert_near(sc.matrix[2], SK_LUM_COEFF_B, 1e-6);
        assert_near(sc.matrix[19], 1.0, 1e-6);

        assert_near(compute_tint_weight(40.0), 0.4, 1e-6);
        assert_near(compute_tritone_weight(30.0), 0.7, 1e-6);
    }

    #[test]
    fn test_blurs_shadows_glows_sharpen_transform() {
        let db = compute_directional_blur(180.0, 10.0);
        assert_near(db.rot_deg, 90.0, 1e-6);
        assert_near(db.neg_rot_deg, -90.0, 1e-6);
        assert_near(db.sigma_x, 3.0, 1e-6);

        let ds = compute_drop_shadow(0xFF11_2233, 128.0, 90.0, 10.0, 20.0, 1.0);
        assert_eq!(ds.color_argb, 0x8011_2233);
        assert_near(ds.offset_x, 10.0, 1e-5);
        assert_near(ds.offset_y, 0.0, 1e-5);
        assert_near(ds.sigma, 6.0, 1e-5);
        assert!(ds.shadow_only);

        let gb = compute_gaussian_blur(10.0, 2.0, 1.0);
        assert_near(gb.sigma_x, 3.0, 1e-6);
        assert_near(gb.sigma_y, 0.0, 1e-6);
        assert!(gb.repeat_edge);

        let glow = compute_glow_style(true, [1.0, 0.5, 0.0, 1.0], 80.0, 10.0, 1.0, 50.0);
        assert!(glow.requires_alpha_choke);
        assert_near(glow.mask_cm[18], -1.0, 1e-6);
        assert_near(glow.mask_cm[19], 1.0, 1e-6);
        assert!(glow.choke_cm[18] > 1.0);

        let sh = compute_shadow_style(true, [0.0, 0.0, 0.0, 1.0], 50.0, 0.0, 10.0, 5.0);
        assert!(sh.has_offset);
        assert_near(sh.offset_x, -5.0, 1e-5);
        assert_near(sh.cm[18], -0.5, 1e-6);
        assert_near(sh.cm[19], 0.5, 1e-6);

        let k = compute_sharpen_kernel(80.0);
        assert_near(k[4], 1.8, 1e-6);
        assert_near(k[0], -0.1, 1e-6);
        let sum: f32 = k.iter().sum();
        assert_near(sum, 1.0, 1e-5);

        let tr = compute_transform_effect(75.0, 1.0, 50.0, 200.0);
        assert_near(tr.opacity, 0.75, 1e-6);
        assert_near(tr.scale_x, 200.0, 1e-6);
        assert_near(tr.scale_y, 200.0, 1e-6);
    }

    #[test]
    fn test_wipes_gradient_corner_pin_motion_tile() {
        let cp = compute_corner_pin_quads(100.0, 50.0, [1.0, 2.0], [3.0, 4.0], [5.0, 6.0], [7.0, 8.0]);
        assert_eq!(cp.src, [0.0, 0.0, 100.0, 0.0, 100.0, 50.0, 0.0, 50.0]);
        assert_eq!(cp.dst, [1.0, 2.0, 3.0, 4.0, 7.0, 8.0, 5.0, 6.0]);

        let gr = compute_gradient_ramp(7.0, [0.0, 0.0], [3.0, 4.0]);
        assert!(!gr.is_linear);
        assert_near(gr.end_radius, 5.0, 1e-6);

        let lw = compute_linear_wipe(50.0, 90.0, 10.0, 100.0, 100.0);
        assert_eq!(lw.kind, WipeMaskKind::MaskShader);
        assert_near(lw.pos[1] - lw.pos[0], 10.0 / 120.0, 1e-5);

        let rw = compute_radial_wipe(25.0, 90.0, 1.0, 0.0);
        assert_eq!(rw.kind, WipeMaskKind::MaskShader);
        assert_near(rw.start_angle, 0.0, 1e-5);
        assert_near(rw.end_angle, 90.0, 1e-5);
        assert!(!rw.swap_colors);

        let vb = compute_venetian_blinds(50.0, 0.0, 20.0, 0.0, 100.0, 100.0);
        assert_eq!(vb.kind, WipeMaskKind::MaskShader);
        assert_near(vb.g01, 0.0, 1e-6);
        assert_near(vb.g23, 1.0, 1e-6);

        let mt = compute_motion_tile(200.0, 100.0, [100.0, 50.0], 50.0, 50.0, 100.0, 100.0, 90.0, false);
        assert_eq!(mt.tile_rect, [50.0, 25.0, 100.0, 50.0]);
        assert!(mt.has_phase);
        assert_near(mt.phase_shift[1], 12.5, 1e-5);
    }

    #[test]
    fn test_bulge_displacement_fractal_noise_sphere_sksl() {
        let b0 = compute_bulge_uniforms([50.0, 50.0], [100.0, 100.0], 0.0);
        assert!(!b0.active);
        let b1 = compute_bulge_uniforms([50.0, 50.0], [100.0, 50.0], 2.0);
        assert!(b1.active);
        assert_near(b1.radius_inv[0], 0.01, 1e-6);
        assert_near(b1.radius_inv[1], 0.02, 1e-6);
        assert_near(b1.selector, 1.0, 1e-6);

        assert_eq!(displacement_to_pos(0.0), 2);
        assert_eq!(displacement_to_selector(1.0), 0);
        let dm = compute_displacement_uniforms(0, 1, [10.0, 20.0], 0, [100.0, 100.0], [50.0, 50.0]);
        assert!(dm.active);
        assert_near(dm.selector_matrix[0], 20.0, 1e-6);
        assert_near(dm.selector_matrix[5], 40.0, 1e-6);
        assert_near(dm.displ_matrix[2], 25.0, 1e-6);
        assert_near(dm.displ_matrix[5], 25.0, 1e-6);

        let (bin, loops) = fractal_noise_bin(5.0);
        assert_eq!((bin, loops), (1, 8));
        let fn_sksl = build_fractal_noise_sksl(bin, 1, 2);
        assert!(fn_sksl.contains("for (float i = 0; i < 8; ++i)"));
        let fn_out = compute_fractal_noise(&FractalNoiseInput {
            offset: [10.0, 20.0],
            sub_offset: [0.0, 0.0],
            fractal_type: 3.0,
            noise_type: 2.0,
            rotation: 0.0,
            uniform_scaling: 1.0,
            scale: 100.0,
            scale_width: 100.0,
            scale_height: 100.0,
            complexity: 6.0,
            sub_influence: 50.0,
            sub_scale: 50.0,
            sub_rotation: 0.0,
            evolution: 0.0,
            cycle_evolution: 0.0,
            cycle_revolutions: 1.0,
            random_seed: 42.0,
        });
        assert_eq!(fn_out.filter, 1);
        assert_eq!(fn_out.fractal, 2); // case 3 -> TurbulentSmooth (2)
        assert_near(fn_out.octaves, 6.0, 1e-6);
        assert_near(fn_out.persistence, 0.5, 1e-6);
        assert_near(fn_out.shader_matrix[0], 64.0, 1e-5);
        assert_near(fn_out.sub_matrix_uniform[0], 2.0, 1e-5);

        let sph_sksl = build_sphere_sksl(true);
        assert!(sph_sksl.contains("uniform half3 l_vec;"));
        let sph = compute_sphere(&SphereInput {
            offset: [50.0, 50.0],
            radius: 40.0,
            rot_x: 0.0,
            rot_y: 0.0,
            rot_z: 0.0,
            rot_order: 1.0,
            render: 1.0,
            light_color: [1.0, 1.0, 1.0],
            light_intensity: 100.0,
            light_height: 100.0,
            light_direction: 90.0,
            ambient: 50.0,
            diffuse: 80.0,
            specular: 20.0,
            roughness: 0.25,
        });
        assert_eq!(sph.side, 0);
        assert!(sph.has_fancy_light);
        assert_near(sph.light_vec[2], 1.0, 1e-5);
        assert_near(sph.specular_exp, 4.0, 1e-5);
        assert_eq!(sph.bounds_ltrb, [10.0, 10.0, 90.0, 90.0]);

        assert_eq!(classify_sksl_prop(0), SkSLPropKind::Uniform);
        assert_eq!(classify_sksl_prop(98), SkSLPropKind::Image);
        assert_eq!(classify_sksl_prop(99), SkSLPropKind::Layer);
        assert!(is_valid_sksl_uniform_copy(3, 3, 4, 16));
        assert!(!is_valid_sksl_uniform_copy(3, 2, 4, 16));
    }

    #[test]
    fn test_all_29_effect_match_names() {
        let cases = [
            ("ADBE Black&White", EffectKind::BlackAndWhite),
            ("ADBE Brightness & Contrast 2", EffectKind::BrightnessContrast),
            ("ADBE Bulge", EffectKind::Bulge),
            ("ADBE Corner Pin", EffectKind::CornerPin),
            ("ADBE Displacement Map", EffectKind::DisplacementMap),
            ("ADBE Drop Shadow", EffectKind::DropShadow),
            ("ADBE Easy Levels2", EffectKind::EasyLevels),
            ("ADBE Fill", EffectKind::Fill),
            ("ADBE Fractal Noise", EffectKind::FractalNoise),
            ("ADBE Gaussian Blur 2", EffectKind::GaussianBlur),
            ("ADBE Geometry2", EffectKind::Transform),
            ("ADBE HUE SATURATION", EffectKind::HueSaturation),
            ("ADBE Invert", EffectKind::Invert),
            ("ADBE Linear Wipe", EffectKind::LinearWipe),
            ("ADBE Motion Blur", EffectKind::DirectionalBlur),
            ("ADBE Pro Levels2", EffectKind::ProLevels),
            ("ADBE Radial Wipe", EffectKind::RadialWipe),
            ("ADBE Ramp", EffectKind::Gradient),
            ("ADBE Sharpen", EffectKind::Sharpen),
            ("ADBE Shift Channels", EffectKind::ShiftChannels),
            ("ADBE Threshold2", EffectKind::Threshold),
            ("ADBE Tile", EffectKind::MotionTile),
            ("ADBE Tint", EffectKind::Tint),
            ("ADBE Tritone", EffectKind::Tritone),
            ("ADBE Venetian Blinds", EffectKind::VenetianBlinds),
            ("CC Sphere", EffectKind::Sphere),
            ("CC Toner", EffectKind::CCToner),
            ("SkSL Color Filter", EffectKind::SkSLColorFilter),
            ("SkSL Shader", EffectKind::SkSLShader),
        ];
        assert_eq!(cases.len(), 29);
        for (name, expected) in cases {
            assert_eq!(find_effect_kind(Some(name), -1), expected);
        }
    }

    #[test]
    fn test_edge_cases_and_clamping() {
        // GlowStyles choke=100% clamps alpha_scale at 1e6 instead of infinity
        let glow_max = compute_glow_style(false, [1.0, 1.0, 1.0, 1.0], 100.0, 10.0, 1.0, 100.0);
        assert!(glow_max.requires_alpha_choke);
        assert_near(glow_max.choke_cm[18], 1e6, 1.0);

        // RadialWipe wraparound & all 3 alignments
        let rw_wrap = compute_radial_wipe(50.0, 300.0, 1.0, 10.0);
        assert_eq!(rw_wrap.kind, WipeMaskKind::MaskShader);
        assert!(rw_wrap.swap_colors);
        assert!(rw_wrap.start_angle < rw_wrap.end_angle);
        assert_near(rw_wrap.mask_sigma, 3.0, 1e-6);

        let rw_ccw = compute_radial_wipe(25.0, 90.0, 2.0, 0.0);
        assert_eq!(rw_ccw.kind, WipeMaskKind::MaskShader);
        let rw_both = compute_radial_wipe(25.0, 90.0, 3.0, 0.0);
        assert_eq!(rw_both.kind, WipeMaskKind::MaskShader);
        assert_eq!(compute_radial_wipe(100.0, 0.0, 1.0, 0.0).kind, WipeMaskKind::Hidden);
        assert_eq!(compute_radial_wipe(0.0, 0.0, 1.0, 0.0).kind, WipeMaskKind::FullVisible);

        // VenetianBlinds collapsed feather (large feather relative to width)
        let vb_collapsed = compute_venetian_blinds(20.0, 45.0, 5.0, 50.0, 200.0, 100.0);
        assert_eq!(vb_collapsed.kind, WipeMaskKind::MaskShader);
        assert!(vb_collapsed.g01 > 0.0 && vb_collapsed.g01 <= vb_collapsed.g23 && vb_collapsed.g23 < 1.0);

        // DisplacementMap const+const is inactive
        let dm_const = compute_displacement_uniforms(8, 9, [10.0, 10.0], 1, [100.0, 50.0], [50.0, 25.0]);
        assert!(!dm_const.active);
        // Stretch mode matrix
        let dm_stretch = compute_displacement_uniforms(4, 3, [5.0, 5.0], 1, [100.0, 50.0], [50.0, 25.0]);
        assert!(dm_stretch.active);
        assert_near(dm_stretch.displ_matrix[0], 2.0, 1e-6);
        assert_near(dm_stretch.displ_matrix[4], 2.0, 1e-6);
        assert!(!dm_stretch.displ_tile_repeat);

        // FractalNoise octave bins & cycling
        assert_eq!(fractal_noise_bin(10.0), (0, 20));
        assert_eq!(fractal_noise_bin(5.0), (1, 8));
        assert_eq!(fractal_noise_bin(3.5), (2, 4));
        assert_eq!(fractal_noise_bin(2.5), (3, 3));
        assert_eq!(fractal_noise_bin(1.5), (4, 2));
        assert_eq!(fractal_noise_bin(1.0), (5, 1));
        for filter in 0..3 {
            for fractal in 0..4 {
                let src = build_fractal_noise_sksl(5, filter, fractal);
                assert!(src.contains("float filter(float2 xy)"));
                assert!(src.contains("float fractal(float n)"));
            }
        }
        let mut rng = SkRandom::new(0);
        let r0 = rng.next_range_u(0, 100);
        assert!(r0 <= 100);

        // Sphere all 6 rotation orders preserve unit determinant (orthogonal rotation)
        for order in 1..=6 {
            let sph = compute_sphere(&SphereInput {
                offset: [0.0, 0.0],
                radius: 50.0,
                rot_x: 30.0,
                rot_y: 45.0,
                rot_z: 60.0,
                rot_order: order as f32,
                render: 2.0,
                light_color: [1.0, 1.0, 1.0],
                light_intensity: 0.0,
                light_height: 0.0,
                light_direction: 0.0,
                ambient: 100.0,
                diffuse: 0.0,
                specular: 0.0,
                roughness: 0.5,
            });
            assert_eq!(sph.side, 1);
            assert!(!sph.has_fancy_light);
            let m = sph.rot_matrix;
            let det = m[0] * (m[4] * m[8] - m[5] * m[7])
                - m[1] * (m[3] * m[8] - m[5] * m[6])
                + m[2] * (m[3] * m[7] - m[4] * m[6]);
            assert_near(det, 1.0, 1e-5);
        }
    }
}
