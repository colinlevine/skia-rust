//! Safe Rust implementation of Skia's SVG filter graph, context, subregion/colorspace
//! resolution, attribute parsers, and all 14 filter effect primitives (`P5.15`).

#![forbid(unsafe_code)]

pub mod context;
pub mod parser;
pub mod primitives;
pub mod types;

#[cfg(test)]
mod tests {
    use crate::context::{
        any_is_standard_input, colorspace_conversion, filter_needs_final_linear_to_srgb,
        paint_shader_base, resolve_fe_boundary_lengths, resolve_fe_colorspace,
        resolve_filter_subregion, resolve_input_action, source_alpha_color_matrix,
        subregion_lookup_kind, FilterContext,
    };
    use crate::parser::FilterAttrParser;
    use crate::primitives::{
        blend_mode_for_fe_blend, blend_mode_for_fe_composite, compute_distant_light_direction,
        compute_fe_func_table, is_arithmetic_composite, make_color_matrix, make_hue_rotate,
        make_luminance_to_alpha, make_saturate, morphology_is_dilate, resolve_blur_sigma,
        resolve_displacement_scale, resolve_flood_color, resolve_lighting_color,
        resolve_lighting_xyz, resolve_morphology_radius, resolve_offset_delta,
        spot_light_cutoff_angle, turbulence_is_fractal_noise,
    };
    use crate::types::{
        pin_f32, sk_float_round2int, ColorChannel, Colorspace, ColorspaceConversion, FeBlendMode,
        FeColorMatrixType, FeCompositeOperator, FeFuncType, FeInputTypeKind, FeMorphologyOperator,
        FeTurbulenceType, FilterBlendMode, InputAction, Length, LengthUnit, ObjectBoundingBoxUnits,
        PaintShaderBase, Rect, SubregionLookup, IDENTITY_COLOR_MATRIX, SK_COLOR_BLACK,
        SK_COLOR_WHITE, SK_LUM_COEFF_B, SK_LUM_COEFF_G, SK_LUM_COEFF_R,
    };

    fn assert_near(a: f32, b: f32, eps: f32) {
        assert!(
            (a - b).abs() <= eps,
            "expected {a} to be within {eps} of {b} (diff = {})",
            (a - b).abs()
        );
    }

    // ------------------------------------------------------------------------
    // Subregion & FilterContext tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_boundary_defaults() {
        let (x, y, w, h) = resolve_fe_boundary_lengths(None, None, None, None);
        assert_eq!(x, Length::percentage(0.0));
        assert_eq!(y, Length::percentage(0.0));
        assert_eq!(w, Length::percentage(100.0));
        assert_eq!(h, Length::percentage(100.0));

        let custom_x = Length::new(10.0, LengthUnit::Px);
        let custom_h = Length::new(50.0, LengthUnit::Number);
        let (x2, y2, w2, h2) = resolve_fe_boundary_lengths(Some(custom_x), None, None, Some(custom_h));
        assert_eq!(x2, custom_x);
        assert_eq!(y2, Length::percentage(0.0));
        assert_eq!(w2, Length::percentage(100.0));
        assert_eq!(h2, custom_h);
    }

    #[test]
    fn test_any_is_standard_input() {
        assert!(!any_is_standard_input(&[], true));
        assert!(!any_is_standard_input(
            &[FeInputTypeKind::FilterPrimitiveReference],
            true
        ));
        assert!(any_is_standard_input(
            &[FeInputTypeKind::SourceGraphic],
            false
        ));
        assert!(any_is_standard_input(&[FeInputTypeKind::SourceAlpha], false));
        assert!(any_is_standard_input(&[FeInputTypeKind::FillPaint], false));
        assert!(any_is_standard_input(&[FeInputTypeKind::StrokePaint], false));
        assert!(any_is_standard_input(
            &[FeInputTypeKind::BackgroundImage],
            false
        ));
        assert!(any_is_standard_input(
            &[FeInputTypeKind::BackgroundAlpha],
            false
        ));
        assert!(any_is_standard_input(&[FeInputTypeKind::Unspecified], true));
        assert!(!any_is_standard_input(
            &[FeInputTypeKind::Unspecified],
            false
        ));
    }

    #[test]
    fn test_resolve_filter_subregion_union_and_overrides() {
        let region = Rect::from_xywh(-10.0, -10.0, 120.0, 120.0);
        let sub1 = Rect::from_xywh(10.0, 20.0, 30.0, 40.0);
        let sub2 = Rect::from_xywh(25.0, 5.0, 50.0, 30.0);
        let bounds = Rect::from_xywh(1.0, 2.0, 3.0, 4.0);

        // No inputs => filter effects region
        let r_empty = resolve_filter_subregion(
            region,
            &[],
            &[],
            true,
            bounds,
            false,
            false,
            false,
            false,
        );
        assert_eq!(r_empty, region);

        // Two primitive refs => union of sub1 (10,20,40,60) and sub2 (25,5,75,35) = (10,5,75,60)
        let r_union = resolve_filter_subregion(
            region,
            &[
                FeInputTypeKind::FilterPrimitiveReference,
                FeInputTypeKind::FilterPrimitiveReference,
            ],
            &[sub1, sub2],
            false,
            bounds,
            false,
            false,
            false,
            false,
        );
        assert_eq!(r_union, Rect::from_ltrb(10.0, 5.0, 75.0, 60.0));

        // Partial overrides: x and height from bounds, y and width from union
        let r_partial = resolve_filter_subregion(
            region,
            &[
                FeInputTypeKind::FilterPrimitiveReference,
                FeInputTypeKind::FilterPrimitiveReference,
            ],
            &[sub1, sub2],
            false,
            bounds,
            true,
            false,
            false,
            true,
        );
        assert_eq!(r_partial, Rect::from_xywh(1.0, 5.0, 65.0, 4.0));

        // Standard input forces filter effects region
        let r_std = resolve_filter_subregion(
            region,
            &[
                FeInputTypeKind::FilterPrimitiveReference,
                FeInputTypeKind::SourceAlpha,
            ],
            &[sub1, region],
            false,
            bounds,
            false,
            false,
            false,
            false,
        );
        assert_eq!(r_std, region);
    }

    #[test]
    fn test_rect_join_empty_semantics() {
        let mut a = Rect::empty();
        let b = Rect::from_xywh(5.0, 6.0, 10.0, 20.0);
        a.join(b);
        assert_eq!(a, b);
        a.join(Rect::empty());
        assert_eq!(a, b);
        a.join(Rect::from_ltrb(100.0, 100.0, 50.0, 50.0)); // inverted = empty
        assert_eq!(a, b);
    }

    #[test]
    fn test_filter_context_lifecycle() {
        let region = Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        let mut fctx: FilterContext<u32> =
            FilterContext::new(region, ObjectBoundingBoxUnits::UserSpaceOnUse);
        assert!(fctx.previous_result_is_source_graphic());
        assert_eq!(fctx.filter_effects_region(), region);
        assert_eq!(
            fctx.filter_primitive_subregion(FeInputTypeKind::Unspecified, None),
            region
        );
        assert_eq!(
            fctx.filter_primitive_subregion(FeInputTypeKind::FilterPrimitiveReference, Some("a")),
            region
        );

        let sub_a = Rect::from_xywh(10.0, 10.0, 20.0, 20.0);
        fctx.register_result("a".to_string(), Some(42), sub_a, Colorspace::LinearRgb);
        fctx.set_previous_result(Some(42), sub_a, Colorspace::LinearRgb);

        assert!(!fctx.previous_result_is_source_graphic());
        assert_eq!(fctx.find_result_by_id("a").unwrap().filter, Some(42));
        assert_eq!(
            fctx.filter_primitive_subregion(FeInputTypeKind::FilterPrimitiveReference, Some("a")),
            sub_a
        );
        assert_eq!(
            fctx.filter_primitive_subregion(FeInputTypeKind::Unspecified, None),
            sub_a
        );
        assert_eq!(
            fctx.filter_primitive_subregion(FeInputTypeKind::SourceGraphic, None),
            region
        );
    }

    #[test]
    fn test_colorspace_and_context_actions() {
        assert_eq!(resolve_fe_colorspace(Colorspace::Auto), Colorspace::SRgb);
        assert_eq!(resolve_fe_colorspace(Colorspace::SRgb), Colorspace::SRgb);
        assert_eq!(
            resolve_fe_colorspace(Colorspace::LinearRgb),
            Colorspace::LinearRgb
        );

        assert!(!filter_needs_final_linear_to_srgb(Colorspace::SRgb));
        assert!(filter_needs_final_linear_to_srgb(Colorspace::LinearRgb));

        assert_eq!(
            colorspace_conversion(Colorspace::SRgb, Colorspace::SRgb),
            ColorspaceConversion::None
        );
        assert_eq!(
            colorspace_conversion(Colorspace::SRgb, Colorspace::LinearRgb),
            ColorspaceConversion::SRgbToLinear
        );
        assert_eq!(
            colorspace_conversion(Colorspace::LinearRgb, Colorspace::SRgb),
            ColorspaceConversion::LinearToSRgb
        );

        assert_eq!(
            subregion_lookup_kind(FeInputTypeKind::FilterPrimitiveReference),
            SubregionLookup::ById
        );
        assert_eq!(
            subregion_lookup_kind(FeInputTypeKind::Unspecified),
            SubregionLookup::PreviousResult
        );
        assert_eq!(
            subregion_lookup_kind(FeInputTypeKind::SourceGraphic),
            SubregionLookup::FilterEffectsRegion
        );

        assert_eq!(
            resolve_input_action(FeInputTypeKind::SourceAlpha),
            InputAction::SourceAlpha
        );
        assert_eq!(
            resolve_input_action(FeInputTypeKind::BackgroundImage),
            InputAction::Unhandled
        );

        assert_eq!(
            paint_shader_base(true, 0.5),
            PaintShaderBase::UseExistingShaderWithAlphaBlend
        );
        assert_eq!(
            paint_shader_base(true, 1.0),
            PaintShaderBase::UseExistingShader
        );
        assert_eq!(
            paint_shader_base(false, 0.5),
            PaintShaderBase::UseSolidColorShader
        );

        let sa = source_alpha_color_matrix();
        assert_eq!(sa[18], 1.0);
        assert_eq!(sa[0], 0.0);
        assert_eq!(sa[6], 0.0);
        assert_eq!(sa[12], 0.0);
    }

    // ------------------------------------------------------------------------
    // FeColorMatrix tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_color_matrix_types() {
        // Empty values -> identity except luminanceToAlpha
        assert_eq!(
            make_color_matrix(FeColorMatrixType::Matrix, &[]),
            IDENTITY_COLOR_MATRIX
        );
        assert_eq!(
            make_color_matrix(FeColorMatrixType::Saturate, &[]),
            IDENTITY_COLOR_MATRIX
        );
        assert_eq!(
            make_color_matrix(FeColorMatrixType::HueRotate, &[]),
            IDENTITY_COLOR_MATRIX
        );

        // Luminance to alpha even with empty values
        let lum = make_color_matrix(FeColorMatrixType::LuminanceToAlpha, &[]);
        assert_eq!(lum, make_luminance_to_alpha());
        assert_eq!(lum[15], SK_LUM_COEFF_R);
        assert_eq!(lum[16], SK_LUM_COEFF_G);
        assert_eq!(lum[17], SK_LUM_COEFF_B);
        assert_eq!(lum[18], 0.0);

        // Matrix with < 20 elements -> identity
        assert_eq!(
            make_color_matrix(FeColorMatrixType::Matrix, &[1.0; 19]),
            IDENTITY_COLOR_MATRIX
        );
        // Matrix with >= 20 elements -> copies first 20
        let custom: Vec<f32> = (0..22).map(|i| i as f32).collect();
        let m = make_color_matrix(FeColorMatrixType::Matrix, &custom);
        assert_eq!(m[0], 0.0);
        assert_eq!(m[19], 19.0);

        // Saturate(1.0) -> identity
        let sat1 = make_saturate(1.0);
        for i in 0..20 {
            assert_near(sat1[i], IDENTITY_COLOR_MATRIX[i], 1e-6);
        }
        // Saturate(0.0) -> grayscale
        let sat0 = make_saturate(0.0);
        assert_near(sat0[0], 0.213, 1e-6);
        assert_near(sat0[1], 0.715, 1e-6);
        assert_near(sat0[2], 0.072, 1e-6);
        assert_near(sat0[5], 0.213, 1e-6);
        assert_near(sat0[18], 1.0, 1e-6);

        // HueRotate(0) -> identity
        let h0 = make_hue_rotate(0.0);
        for i in 0..20 {
            assert_near(h0[i], IDENTITY_COLOR_MATRIX[i], 1e-6);
        }
        // HueRotate(360) -> identity
        let h360 = make_hue_rotate(360.0);
        for i in 0..20 {
            assert_near(h360[i], IDENTITY_COLOR_MATRIX[i], 1e-5);
        }
        // HueRotate(90) row sums = 1.0
        let h90 = make_hue_rotate(90.0);
        assert_near(h90[0] + h90[1] + h90[2], 1.0, 1e-5);
        assert_near(h90[5] + h90[6] + h90[7], 1.0, 1e-5);
        assert_near(h90[10] + h90[11] + h90[12], 1.0, 1e-5);
        assert_eq!(h90[18], 1.0);
    }

    // ------------------------------------------------------------------------
    // FeComponentTransfer LUT tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_component_transfer_luts() {
        // Identity -> None
        assert!(compute_fe_func_table(FeFuncType::Identity, 1.0, 0.0, 1.0, 1.0, 0.0, &[]).is_none());

        // Linear: identity slope=1, intercept=0
        let lin_id = compute_fe_func_table(FeFuncType::Linear, 1.0, 0.0, 1.0, 1.0, 0.0, &[]).unwrap();
        for (i, &v) in lin_id.iter().enumerate() {
            assert_eq!(v, i as u8);
        }

        // Linear: invert slope=-1, intercept=1
        let lin_inv = compute_fe_func_table(FeFuncType::Linear, -1.0, 1.0, 1.0, 1.0, 0.0, &[]).unwrap();
        assert_eq!(lin_inv[0], 255);
        assert_eq!(lin_inv[128], 127);
        assert_eq!(lin_inv[255], 0);

        // Gamma: exponent=2.0, offset=0.0
        let gamma = compute_fe_func_table(FeFuncType::Gamma, 1.0, 0.0, 1.0, 2.0, 0.0, &[]).unwrap();
        assert_eq!(gamma[0], 0);
        assert_eq!(gamma[255], 255);
        // (128/255)^2 * 255 ≈ 64.25 -> 64
        assert_eq!(gamma[128], 64);

        // Table: too few or too many -> None
        assert!(compute_fe_func_table(FeFuncType::Table, 1.0, 0.0, 1.0, 1.0, 0.0, &[0.5]).is_none());
        let too_many = vec![0.5; 256];
        assert!(
            compute_fe_func_table(FeFuncType::Table, 1.0, 0.0, 1.0, 1.0, 0.0, &too_many).is_none()
        );

        // Table: [0.0, 1.0] -> identity
        let tbl_id =
            compute_fe_func_table(FeFuncType::Table, 1.0, 0.0, 1.0, 1.0, 0.0, &[0.0, 1.0]).unwrap();
        for (i, &v) in tbl_id.iter().enumerate() {
            assert_eq!(v, i as u8);
        }

        // Discrete: [0.0, 0.5, 1.0]
        let disc = compute_fe_func_table(
            FeFuncType::Discrete,
            1.0,
            0.0,
            1.0,
            1.0,
            0.0,
            &[0.0, 0.5, 1.0],
        )
        .unwrap();
        assert_eq!(disc[0], 0);
        assert_eq!(disc[126], 0);
        assert_eq!(disc[127], 128);
        assert_eq!(disc[254], 128);
        assert_eq!(disc[255], 255);

        // Clamping out-of-range & NaN table values
        assert_eq!(pin_f32(f32::NAN, 0.0, 1.0), 0.0);
        assert_eq!(sk_float_round2int(0.5), 1);
        assert_eq!(sk_float_round2int(0.49999997), 0);
    }

    // ------------------------------------------------------------------------
    // Blend, Composite, Displacement, Flood, Blur, Light, Morphology, Offset, Turbulence
    // ------------------------------------------------------------------------

    #[test]
    fn test_blend_and_composite_modes() {
        assert_eq!(
            blend_mode_for_fe_blend(FeBlendMode::Normal),
            FilterBlendMode::SrcOver
        );
        assert_eq!(
            blend_mode_for_fe_blend(FeBlendMode::Multiply),
            FilterBlendMode::Multiply
        );
        assert_eq!(
            blend_mode_for_fe_blend(FeBlendMode::Screen),
            FilterBlendMode::Screen
        );
        assert_eq!(
            blend_mode_for_fe_blend(FeBlendMode::Darken),
            FilterBlendMode::Darken
        );
        assert_eq!(
            blend_mode_for_fe_blend(FeBlendMode::Lighten),
            FilterBlendMode::Lighten
        );

        assert_eq!(
            blend_mode_for_fe_composite(FeCompositeOperator::Over),
            FilterBlendMode::SrcOver
        );
        assert_eq!(
            blend_mode_for_fe_composite(FeCompositeOperator::In),
            FilterBlendMode::SrcIn
        );
        assert_eq!(
            blend_mode_for_fe_composite(FeCompositeOperator::Out),
            FilterBlendMode::SrcOut
        );
        assert_eq!(
            blend_mode_for_fe_composite(FeCompositeOperator::Atop),
            FilterBlendMode::SrcATop
        );
        assert_eq!(
            blend_mode_for_fe_composite(FeCompositeOperator::Xor),
            FilterBlendMode::Xor
        );
        assert!(is_arithmetic_composite(FeCompositeOperator::Arithmetic));
        assert!(!is_arithmetic_composite(FeCompositeOperator::Over));
    }

    #[test]
    fn test_displacement_flood_blur_morphology_offset_turbulence() {
        // Displacement scale
        assert_eq!(
            resolve_displacement_scale(20.0, ObjectBoundingBoxUnits::UserSpaceOnUse, 100.0, 100.0),
            20.0
        );
        assert_near(
            resolve_displacement_scale(
                100.0,
                ObjectBoundingBoxUnits::ObjectBoundingBox,
                200.0,
                200.0,
            ),
            200.0,
            1e-4,
        );

        // Flood color
        assert_eq!(resolve_flood_color(false, true, 0xFFFF0000, 0.5), SK_COLOR_BLACK);
        assert_eq!(resolve_flood_color(true, false, 0xFFFF0000, 0.5), SK_COLOR_BLACK);
        assert_eq!(resolve_flood_color(true, true, 0xFF112233, 0.5), 0x80112233);
        assert_eq!(resolve_flood_color(true, true, 0xFF112233, 1.0), 0xFF112233);

        // Blur, Morphology, Offset
        assert_eq!(resolve_blur_sigma(3.0, 4.0, 2.0, 0.5), (6.0, 2.0));
        assert_eq!(resolve_morphology_radius(2.0, 5.0, 3.0, 2.0), (6.0, 10.0));
        assert!(morphology_is_dilate(FeMorphologyOperator::Dilate));
        assert!(!morphology_is_dilate(FeMorphologyOperator::Erode));
        assert_eq!(resolve_offset_delta(10.0, -5.0, 2.0, 4.0), (20.0, -20.0));

        // Turbulence
        assert!(turbulence_is_fractal_noise(FeTurbulenceType::FractalNoise));
        assert!(!turbulence_is_fractal_noise(FeTurbulenceType::Turbulence));
    }

    #[test]
    fn test_light_sources_and_lighting() {
        let dir0 = compute_distant_light_direction(0.0, 0.0);
        assert_near(dir0.x, 1.0, 1e-6);
        assert_near(dir0.y, 0.0, 1e-6);
        assert_near(dir0.z, 0.0, 1e-6);

        let dir90 = compute_distant_light_direction(90.0, 0.0);
        assert_near(dir90.x, 0.0, 1e-6);
        assert_near(dir90.y, 1.0, 1e-6);
        assert_near(dir90.z, 0.0, 1e-6);

        let dir_up = compute_distant_light_direction(45.0, 90.0);
        assert_near(dir_up.x, 0.0, 1e-6);
        assert_near(dir_up.y, 0.0, 1e-6);
        assert_near(dir_up.z, 1.0, 1e-6);

        assert_eq!(resolve_lighting_color(false, 0xFF123456), SK_COLOR_WHITE);
        assert_eq!(resolve_lighting_color(true, 0xFF123456), 0xFF123456);

        let xyz = resolve_lighting_xyz(1.0, 2.0, 3.0, 1.0, 1.0, 0.0, 0.0);
        assert_near(xyz.x, 1.0, 1e-6);
        assert_near(xyz.y, 2.0, 1e-6);
        assert_near(xyz.z, 3.0, 1e-5);

        let xyz_obb = resolve_lighting_xyz(0.5, 0.25, 0.5, 100.0, 100.0, 10.0, 20.0);
        assert_near(xyz_obb.x, 60.0, 1e-5);
        assert_near(xyz_obb.y, 45.0, 1e-5);
        assert_near(xyz_obb.z, 50.0, 1e-4);

        assert_eq!(spot_light_cutoff_angle(None), 180.0);
        assert_eq!(spot_light_cutoff_angle(Some(45.0)), 45.0);
    }

    // ------------------------------------------------------------------------
    // Attribute parser tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_filter_attribute_parsers() {
        // FeInputType
        assert_eq!(
            FilterAttrParser::new(b"SourceGraphic").parse_fe_input_type(),
            Some((FeInputTypeKind::SourceGraphic, None))
        );
        assert_eq!(
            FilterAttrParser::new(b"SourceAlpha").parse_fe_input_type(),
            Some((FeInputTypeKind::SourceAlpha, None))
        );
        assert_eq!(
            FilterAttrParser::new(b"FillPaint").parse_fe_input_type(),
            Some((FeInputTypeKind::FillPaint, None))
        );
        assert_eq!(
            FilterAttrParser::new(b"myResult1").parse_fe_input_type(),
            Some((FeInputTypeKind::FilterPrimitiveReference, Some(&b"myResult1"[..])))
        );
        assert_eq!(FilterAttrParser::new(b"").parse_fe_input_type(), None);
        // Trailing chars after known keyword fail EOS
        assert_eq!(
            FilterAttrParser::new(b"SourceGraphic2").parse_fe_input_type(),
            None
        );

        // FeBlend::Mode
        assert_eq!(
            FilterAttrParser::new(b"multiply").parse_fe_blend_mode(),
            Some(FeBlendMode::Multiply)
        );
        assert_eq!(FilterAttrParser::new(b"invalid").parse_fe_blend_mode(), None);

        // FeColorMatrixType
        assert_eq!(
            FilterAttrParser::new(b"hueRotate").parse_fe_color_matrix_type(),
            Some(FeColorMatrixType::HueRotate)
        );
        assert_eq!(
            FilterAttrParser::new(b"luminanceToAlpha").parse_fe_color_matrix_type(),
            Some(FeColorMatrixType::LuminanceToAlpha)
        );

        // FeFuncType
        assert_eq!(
            FilterAttrParser::new(b"discrete").parse_fe_func_type(),
            Some(FeFuncType::Discrete)
        );
        assert_eq!(
            FilterAttrParser::new(b"gamma").parse_fe_func_type(),
            Some(FeFuncType::Gamma)
        );

        // FeCompositeOperator
        assert_eq!(
            FilterAttrParser::new(b"arithmetic").parse_fe_composite_operator(),
            Some(FeCompositeOperator::Arithmetic)
        );
        assert_eq!(
            FilterAttrParser::new(b"atop").parse_fe_composite_operator(),
            Some(FeCompositeOperator::Atop)
        );

        // ChannelSelector
        assert_eq!(
            FilterAttrParser::new(b"R").parse_fe_channel_selector(),
            Some(ColorChannel::R)
        );
        assert_eq!(
            FilterAttrParser::new(b"A").parse_fe_channel_selector(),
            Some(ColorChannel::A)
        );
        assert_eq!(FilterAttrParser::new(b"r").parse_fe_channel_selector(), None);

        // Morphology Operator
        assert_eq!(
            FilterAttrParser::new(b"dilate").parse_fe_morphology_operator(),
            Some(FeMorphologyOperator::Dilate)
        );
        assert_eq!(
            FilterAttrParser::new(b"erode").parse_fe_morphology_operator(),
            Some(FeMorphologyOperator::Erode)
        );

        // TurbulenceType & BaseFrequency
        assert_eq!(
            FilterAttrParser::new(b"fractalNoise").parse_fe_turbulence_type(),
            Some(FeTurbulenceType::FractalNoise)
        );
        assert_eq!(
            FilterAttrParser::new(b"turbulence").parse_fe_turbulence_type(),
            Some(FeTurbulenceType::Turbulence)
        );
        assert_eq!(
            FilterAttrParser::new(b"0.05").parse_fe_turbulence_base_frequency(),
            Some((0.05, 0.05))
        );
        assert_eq!(
            FilterAttrParser::new(b"0.05, 0.1").parse_fe_turbulence_base_frequency(),
            Some((0.05, 0.1))
        );
        assert_eq!(
            FilterAttrParser::new(b"0.05 0.1 extra").parse_fe_turbulence_base_frequency(),
            None
        );

        // Number pair (stdDeviation / radius / kernelUnitLength)
        assert_eq!(FilterAttrParser::new(b"4").parse_number_pair(), Some((4.0, 4.0)));
        assert_eq!(
            FilterAttrParser::new(b"4, 8.5").parse_number_pair(),
            Some((4.0, 8.5))
        );
        assert_eq!(FilterAttrParser::new(b"1 2 3").parse_number_pair(), Some((1.0, 2.0)));
        assert_eq!(FilterAttrParser::new(b"").parse_number_pair(), None);
        assert_eq!(FilterAttrParser::new(b"abc").parse_number_pair(), None);
    }
}
