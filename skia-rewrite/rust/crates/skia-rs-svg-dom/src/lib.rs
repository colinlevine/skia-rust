#![forbid(unsafe_code)]
//! Safe Rust implementation of Skia's SVG DOM, attribute parser, length & render context logic,
//! shapes, paint servers, text layout, OpenType-SVG decoding helpers, and `SvgTool` validation.

pub mod dom;
pub mod length;
pub mod named_colors;
pub mod paint;
pub mod parser;
pub mod shapes;
pub mod text;
pub mod tool;
pub mod types;

#[cfg(test)]
mod tests {
    use crate::dom::{
        extract_data_uri_base64, format_opentype_color_id, format_opentype_glyph_id,
        lookup_legacy_attr, lookup_tag, LegacyAttrId, LegacyAttrKind,
    };
    use crate::length::{
        compute_viewbox_matrix, resolve_image_dst_rect, resolve_obb_rect,
        resolve_svg_intrinsic_size, resolve_svg_viewport, LengthContext, ObbTransform,
    };
    use crate::named_colors::find_named_color;
    use crate::paint::{
        decide_opacity_action, mask_needs_srgb_to_linear, resolve_dash_effect,
        resolve_gradient_local_matrix, resolve_linear_gradient_points, resolve_paint_alpha,
        resolve_pattern_tile, resolve_radial_gradient, resolve_stop_color4f, resolve_stop_offset,
        should_render_node, OpacityAction,
    };
    use crate::parser::{parse_style_attributes, AttributeParser};
    use crate::shapes::{
        image_should_prepare, resolve_circle, resolve_ellipse, resolve_line,
        resolve_optional_radii, resolve_rect, resolve_use_obb, use_prepare_translation,
    };
    use crate::text::{
        apply_local_pos_attrs, compute_alignment_factor, compute_glyph_xform_linear,
        compute_glyph_xform_on_path, compute_text_path_glyph_offset, filter_xml_space_char,
        find_contour_at_offset, is_allowed_text_child_tag, resolve_font_slant,
        resolve_font_weight, resolve_text_path_start_offset, PosAttrs, PositionAdjustment,
        POS_ATTR_NONE,
    };
    use crate::tool::{validate_svg_tool_args, SvgToolValidation};
    use crate::types::{
        ColorType, Colorspace, DashArrayType, Display, FillRule, FontFamilyType, FontSizeType,
        FontStyle, FontWeight, FuncIriType, IriType, Length, LengthType, LengthUnit, LineCap,
        LineJoin, Matrix3, ObjectBoundingBoxUnits, PaintType, Point, PreserveAspectRatio,
        PreserveAspectRatioAlign, PreserveAspectRatioScale, Rect, Size, SpreadMethod, Tag,
        TextAnchor, Visibility, XmlSpace, SK_COLOR_BLACK,
    };

    #[test]
    fn named_colors_lookup() {
        assert_eq!(find_named_color("red"), Some(0xFFFF_0000));
        assert_eq!(find_named_color("green"), Some(0xFF00_8000));
        assert_eq!(find_named_color("blue"), Some(0xFF00_00FF));
        assert_eq!(find_named_color("aliceblue"), Some(0xFFF0_F8FF));
        assert_eq!(find_named_color("yellowgreen"), Some(0xFF9A_CD32));
        assert_eq!(find_named_color("darkgray"), Some(0xFFA9_A9A9));
        assert_eq!(find_named_color("lightgrey"), Some(0xFFD3_D3D3));
        assert_eq!(find_named_color("Red"), None);
        assert_eq!(find_named_color("notacolor"), None);
    }

    #[test]
    fn parse_lengths_and_units() {
        let cases: &[(&[u8], f32, LengthUnit)] = &[
            (b"42", 42.0, LengthUnit::Number),
            (b"12.5px", 12.5, LengthUnit::Px),
            (b"50%", 50.0, LengthUnit::Percentage),
            (b"12em", 12.0, LengthUnit::Ems),
            (b"5ex", 5.0, LengthUnit::Exs),
            (b"2.5cm", 2.5, LengthUnit::Cm),
            (b"10mm", 10.0, LengthUnit::Mm),
            (b"1in", 1.0, LengthUnit::In),
            (b"12pt", 12.0, LengthUnit::Pt),
            (b"3pc", 3.0, LengthUnit::Pc),
            (b"  -1.5e2px ", -150.0, LengthUnit::Px),
            (b".5", 0.5, LengthUnit::Number),
            (b"5.", 5.0, LengthUnit::Number),
        ];
        for &(input, val, unit) in cases {
            let mut p = AttributeParser::new(input);
            let l = p.parse_length().expect("length");
            assert_eq!(l.unit, unit, "input={:?}", core::str::from_utf8(input));
            assert!((l.value - val).abs() < 1e-5);
            assert!(p.parse_eos_token());
        }

        // Invalid unit fails.
        let mut p = AttributeParser::new(b"10foo");
        assert!(p.parse_length().is_none());

        // "1e+m" must not consume 'e' as exponent; 'e' fails unit match.
        let mut p = AttributeParser::new(b"1e+m");
        assert!(p.parse_length().is_none());
    }

    #[test]
    fn parse_colors_hex_rgb_rgba_named_and_vars() {
        let mut p = AttributeParser::new(b"  #f0a  ");
        assert_eq!(p.parse_color_type(), Some(0xFFFF_00AA));

        let mut p = AttributeParser::new(b"#123456");
        assert_eq!(p.parse_color_type(), Some(0xFF12_3456));

        let mut p = AttributeParser::new(b"#1234");
        assert_eq!(p.parse_color_type(), None);

        let mut p = AttributeParser::new(b"rgb(255, 0, 128)");
        assert_eq!(p.parse_color_type(), Some(0xFFFF_0080));

        let mut p = AttributeParser::new(b"rgb(100%, 50%, 0%)");
        assert_eq!(p.parse_color_type(), Some(0xFFFF_8000));

        let mut p = AttributeParser::new(b"rgb(50.5%, 0%, 100%)");
        assert_eq!(p.parse_color_type(), Some(0xFF81_00FF));

        let mut p = AttributeParser::new(b"rgba(10, 20, 30, 0.5)");
        assert_eq!(p.parse_color_type(), Some(0x800A_141E));

        let mut p = AttributeParser::new(b"currentColor");
        let c = p.parse_svg_color().expect("currentColor");
        assert_eq!(c.kind, ColorType::CurrentColor);
        assert!(c.vars.is_empty());

        let mut p = AttributeParser::new(b"var(--color0, var(--color1, red))");
        let c = p.parse_svg_color().expect("nested var");
        assert_eq!(c.kind, ColorType::Color);
        assert_eq!(c.color, 0xFFFF_0000);
        assert_eq!(c.vars, vec!["color0", "color1"]);

        let mut p = AttributeParser::new(b"var(--only)");
        let c = p.parse_svg_color().expect("single var");
        assert_eq!(c.kind, ColorType::Color);
        assert_eq!(c.color, SK_COLOR_BLACK);
        assert_eq!(c.vars, vec!["only"]);

        // CSS escape inside ident
        let mut p = AttributeParser::new(b"\\72 ed");
        assert_eq!(p.parse_color_type(), Some(0xFFFF_0000));
    }

    #[test]
    fn parse_paint_and_func_iri() {
        let mut p = AttributeParser::new(b"none");
        let paint = p.parse_paint().expect("none");
        assert_eq!(paint.kind, PaintType::None);

        let mut p = AttributeParser::new(b"url(#grad1) blue");
        let paint = p.parse_paint().expect("url with fallback");
        assert_eq!(paint.kind, PaintType::Iri);
        let iri = paint.iri.expect("iri");
        assert_eq!(iri.kind, IriType::Local);
        assert_eq!(iri.iri, "grad1");
        assert_eq!(paint.color.kind, ColorType::Color);
        assert_eq!(paint.color.color, 0xFF00_00FF);

        let mut p = AttributeParser::new(b"url(#clip0)");
        let firi = p.parse_func_iri().expect("funciri");
        assert_eq!(firi.kind, FuncIriType::Iri);
        assert_eq!(firi.iri.unwrap().iri, "clip0");

        let mut p = AttributeParser::new(b"data:image/png;base64,AAAA");
        let iri = p.parse_iri().expect("data uri");
        assert_eq!(iri.kind, IriType::DataUri);
        assert_eq!(iri.iri, "data:image/png;base64,AAAA");
    }

    #[test]
    fn parse_transforms() {
        let mut p = AttributeParser::new(b"translate(10, 20) scale(2) rotate(90)");
        let m = p.parse_transform().expect("transform");
        // translate(10,20) * scale(2,2) * rotate(90):
        // rotate(90) = [0, -1, 0; 1, 0, 0]
        // scale(2) * rotate(90) = [0, -2, 0; 2, 0, 0]
        // translate(10,20) * ... = [0, -2, 10; 2, 0, 20]
        assert!((m.m[0] - 0.0).abs() < 1e-5);
        assert!((m.m[1] - (-2.0)).abs() < 1e-5);
        assert!((m.m[2] - 10.0).abs() < 1e-5);
        assert!((m.m[3] - 2.0).abs() < 1e-5);
        assert!((m.m[4] - 0.0).abs() < 1e-5);
        assert!((m.m[5] - 20.0).abs() < 1e-5);

        let mut p = AttributeParser::new(b"matrix(1, 2, 3, 4, 5, 6)");
        let m = p.parse_transform().expect("matrix");
        assert_eq!(m.m, [1.0, 3.0, 5.0, 2.0, 4.0, 6.0, 0.0, 0.0, 1.0]);

        let mut p = AttributeParser::new(b"skewX(45), skewY(0)");
        let m = p.parse_transform().expect("skew");
        assert!((m.m[1] - 1.0).abs() < 1e-4);

        // rotate with 2 args (missing cy) must fail
        let mut p = AttributeParser::new(b"rotate(45 10)");
        assert!(p.parse_transform().is_none());
    }

    #[test]
    fn parse_points_viewbox_par_enums_and_style() {
        let mut p = AttributeParser::new(b" 0,0 10-5 20,30 ");
        let pts = p.parse_points().expect("points");
        assert_eq!(
            pts,
            vec![Point::new(0.0, 0.0), Point::new(10.0, -5.0), Point::new(20.0, 30.0)]
        );

        let mut p = AttributeParser::new(b" 10 20 100 200 ");
        assert_eq!(p.parse_view_box(), Some(Rect::from_xywh(10.0, 20.0, 100.0, 200.0)));

        let mut p = AttributeParser::new(b"defer xMaxYMin slice");
        let par = p
            .parse_preserve_aspect_ratio(PreserveAspectRatio::default())
            .expect("par");
        assert_eq!(par.align, PreserveAspectRatioAlign::XMaxYMin);
        assert_eq!(par.scale, PreserveAspectRatioScale::Slice);

        let mut p = AttributeParser::new(b"xMinYMid");
        let par = p
            .parse_preserve_aspect_ratio(PreserveAspectRatio::default())
            .expect("par default scale");
        assert_eq!(par.align, PreserveAspectRatioAlign::XMinYMid);
        assert_eq!(par.scale, PreserveAspectRatioScale::Meet);

        assert_eq!(AttributeParser::new(b"round").parse_line_cap(), Some(LineCap::Round));
        assert_eq!(AttributeParser::new(b"bevel").parse_line_join(), Some(LineJoin::Bevel));
        assert_eq!(AttributeParser::new(b"evenodd").parse_fill_rule(), Some(FillRule::EvenOdd));
        assert_eq!(AttributeParser::new(b"hidden").parse_visibility(), Some(Visibility::Hidden));
        assert_eq!(AttributeParser::new(b"reflect").parse_spread_method(), Some(SpreadMethod::Reflect));
        assert_eq!(AttributeParser::new(b"preserve").parse_xml_space(), Some(XmlSpace::Preserve));
        assert_eq!(AttributeParser::new(b"linearRGB").parse_colorspace(), Some(Colorspace::LinearRgb));
        assert_eq!(AttributeParser::new(b"none").parse_display(), Some(Display::None));
        assert_eq!(
            AttributeParser::new(b"objectBoundingBox").parse_obb_units(),
            Some(ObjectBoundingBoxUnits::ObjectBoundingBox)
        );
        assert_eq!(AttributeParser::new(b"italic").parse_font_style(), Some(FontStyle::Italic));
        assert_eq!(AttributeParser::new(b"700").parse_font_weight(), Some(FontWeight::W700));
        assert_eq!(AttributeParser::new(b"middle").parse_text_anchor(), Some(TextAnchor::Middle));

        let ff = AttributeParser::new(b"Arial, Helvetica, sans-serif")
            .parse_font_family()
            .expect("font family");
        assert_eq!(ff.kind, FontFamilyType::Family);
        assert_eq!(ff.family, "Arial");

        let fs = AttributeParser::new(b"16px").parse_font_size().expect("font size");
        assert_eq!(fs.kind, FontSizeType::Length);
        assert_eq!(fs.size, Length::new(16.0, LengthUnit::Px));

        let da = AttributeParser::new(b"5, 3 2").parse_dash_array().expect("dash array");
        assert_eq!(da.kind, DashArrayType::DashArray);
        assert_eq!(da.dashes.len(), 3);

        let pairs = parse_style_attributes(b" fill: red ; stroke-width : 2px ; ");
        assert_eq!(pairs, vec![(&b"fill"[..], &b"red"[..]), (&b"stroke-width"[..], &b"2px"[..])]);
    }

    #[test]
    fn length_viewbox_and_shapes() {
        let lctx = LengthContext::with_default_dpi(Size::new(200.0, 100.0));
        assert_eq!(lctx.resolve(Length::new(50.0, LengthUnit::Percentage), LengthType::Horizontal), 100.0);
        assert_eq!(lctx.resolve(Length::new(50.0, LengthUnit::Percentage), LengthType::Vertical), 50.0);
        assert!((lctx.resolve(Length::new(1.0, LengthUnit::In), LengthType::Horizontal) - 90.0).abs() < 1e-5);

        let vb_m = compute_viewbox_matrix(
            Rect::from_xywh(0.0, 0.0, 100.0, 100.0),
            Rect::from_xywh(0.0, 0.0, 200.0, 100.0),
            PreserveAspectRatio::default(),
        );
        // xMidYMid meet: scale=1, transX=50, transY=0
        assert!((vb_m.m[0] - 1.0).abs() < 1e-5);
        assert!((vb_m.m[2] - 50.0).abs() < 1e-5);
        assert!((vb_m.m[5] - 0.0).abs() < 1e-5);

        let sv = resolve_svg_viewport(
            false,
            Length::number(10.0),
            Length::number(20.0),
            Length::number(200.0),
            Length::number(100.0),
            Some(Rect::from_xywh(0.0, 0.0, 50.0, 50.0)),
            PreserveAspectRatio::default(),
            lctx,
        );
        assert!(sv.should_render);
        assert_eq!(sv.new_viewport, Size::new(50.0, 50.0));

        assert_eq!(
            resolve_svg_intrinsic_size(
                Length::new(100.0, LengthUnit::Percentage),
                Length::number(50.0),
                lctx
            ),
            Size::new(0.0, 0.0)
        );
        assert_eq!(
            resolve_svg_intrinsic_size(Length::number(80.0), Length::number(40.0), lctx),
            Size::new(80.0, 40.0)
        );

        let img_dst = resolve_image_dst_rect(
            Rect::from_xywh(0.0, 0.0, 50.0, 50.0),
            Rect::from_xywh(10.0, 20.0, 100.0, 50.0),
            PreserveAspectRatio::default(),
        );
        assert_eq!(img_dst, Rect::from_xywh(35.0, 20.0, 50.0, 50.0));

        // Optional radii + rect clamping
        assert_eq!(resolve_optional_radii(Some(Length::number(15.0)), None, lctx), (15.0, 15.0));
        assert_eq!(resolve_optional_radii(None, Some(Length::number(8.0)), lctx), (8.0, 8.0));
        let rr = resolve_rect(
            Length::number(0.0),
            Length::number(0.0),
            Length::number(20.0),
            Length::number(10.0),
            Some(Length::number(15.0)),
            None,
            lctx,
        );
        assert_eq!(rr.rx, 10.0);
        assert_eq!(rr.ry, 5.0);

        let circ = resolve_circle(Length::number(10.0), Length::number(20.0), Length::number(5.0), lctx);
        assert!(circ.should_draw());
        assert_eq!(circ.bounds(), Rect::from_xywh(5.0, 15.0, 10.0, 10.0));

        let ell = resolve_ellipse(
            Length::number(10.0),
            Length::number(20.0),
            Some(Length::number(4.0)),
            None,
            lctx,
        );
        assert_eq!(ell, Rect::from_xywh(6.0, 16.0, 8.0, 8.0));
        assert!(resolve_ellipse(Length::number(0.0), Length::number(0.0), None, None, lctx).is_empty());

        let (p0, p1) = resolve_line(
            Length::number(1.0),
            Length::number(2.0),
            Length::number(3.0),
            Length::number(4.0),
            lctx,
        );
        assert_eq!((p0, p1), (Point::new(1.0, 2.0), Point::new(3.0, 4.0)));

        assert!(image_should_prepare(true, 10.0, 10.0));
        assert!(!image_should_prepare(false, 10.0, 10.0));
        assert_eq!(use_prepare_translation(0.0, 0.0), None);
        assert_eq!(use_prepare_translation(5.0, 0.0), Some((5.0, 0.0)));
        assert_eq!(
            resolve_use_obb(Rect::from_xywh(1.0, 2.0, 3.0, 4.0), Length::number(10.0), Length::number(20.0), lctx),
            Rect::from_xywh(11.0, 22.0, 3.0, 4.0)
        );
    }

    #[test]
    fn paint_gradients_dash_and_obb() {
        assert!(should_render_node(Visibility::Visible, false, Display::None));
        assert!(!should_render_node(Visibility::Hidden, false, Display::Inline));
        assert!(!should_render_node(Visibility::Visible, true, Display::None));

        assert_eq!(decide_opacity_action(1.0, true, true, false, false), OpacityAction::None);
        assert_eq!(decide_opacity_action(0.5, true, true, false, false), OpacityAction::Defer(0.5));
        assert_eq!(decide_opacity_action(0.5, true, true, true, false), OpacityAction::SaveLayer(0.5));
        assert_eq!(decide_opacity_action(-0.2, false, true, false, false), OpacityAction::SaveLayer(0.0));

        assert_eq!(resolve_paint_alpha(1.0, 0.5, 0.5), 0.25);

        let lctx = LengthContext::with_default_dpi(Size::new(100.0, 100.0));
        let (intervals, phase) = resolve_dash_effect(
            &[Length::number(4.0), Length::number(2.0), Length::number(1.0)],
            Length::number(3.0),
            lctx,
        );
        assert_eq!(intervals, vec![4.0, 2.0, 1.0, 4.0, 2.0, 1.0]);
        assert_eq!(phase, 3.0);

        assert!((resolve_stop_offset(Length::new(50.0, LengthUnit::Percentage)) - 0.5).abs() < 1e-6);
        assert_eq!(resolve_stop_offset(Length::number(1.5)), 1.0);
        let c4 = resolve_stop_color4f(0xFFFF_0000, 0.5);
        assert_eq!(c4, [1.0, 0.0, 0.0, 0.5]);

        let obbt = ObbTransform::from_obb(
            Rect::from_xywh(10.0, 20.0, 100.0, 50.0),
            ObjectBoundingBoxUnits::ObjectBoundingBox,
        );
        let obb_r = resolve_obb_rect(
            Length::new(10.0, LengthUnit::Percentage),
            Length::new(20.0, LengthUnit::Percentage),
            Length::new(50.0, LengthUnit::Percentage),
            Length::new(50.0, LengthUnit::Percentage),
            ObjectBoundingBoxUnits::ObjectBoundingBox,
            lctx,
            obbt,
        );
        assert_eq!(obb_r, Rect::from_xywh(20.0, 30.0, 50.0, 25.0));

        let lm = resolve_gradient_local_matrix(obbt, Matrix3::identity());
        assert_eq!(lm.m, [100.0, 0.0, 10.0, 0.0, 50.0, 20.0, 0.0, 0.0, 1.0]);

        let (gp0, gp1) = resolve_linear_gradient_points(
            Length::new(0.0, LengthUnit::Percentage),
            Length::new(0.0, LengthUnit::Percentage),
            Length::new(100.0, LengthUnit::Percentage),
            Length::new(0.0, LengthUnit::Percentage),
            ObjectBoundingBoxUnits::ObjectBoundingBox,
            lctx,
        );
        assert_eq!((gp0, gp1), (Point::new(0.0, 0.0), Point::new(1.0, 0.0)));

        let rg = resolve_radial_gradient(
            Length::new(50.0, LengthUnit::Percentage),
            Length::new(50.0, LengthUnit::Percentage),
            Length::new(50.0, LengthUnit::Percentage),
            None,
            None,
            ObjectBoundingBoxUnits::ObjectBoundingBox,
            lctx,
        );
        assert!(!rg.use_solid_last_color);
        assert!(!rg.use_conical);
        assert_eq!(rg.center, Point::new(0.5, 0.5));

        assert!(mask_needs_srgb_to_linear(Colorspace::LinearRgb));
        assert!(!mask_needs_srgb_to_linear(Colorspace::SRgb));
        assert_eq!(
            resolve_pattern_tile(None, None, Some(Length::number(10.0)), Some(Length::number(20.0)), lctx),
            Rect::from_xywh(0.0, 0.0, 10.0, 20.0)
        );
    }

    #[test]
    fn dom_text_and_tool_logic() {
        assert_eq!(lookup_tag("svg"), Some(Tag::Svg));
        assert_eq!(lookup_tag("a"), Some(Tag::G));
        assert_eq!(lookup_tag("feGaussianBlur"), Some(Tag::FeGaussianBlur));
        assert_eq!(lookup_tag("unknownTag"), None);

        assert_eq!(lookup_legacy_attr("viewBox"), Some((LegacyAttrId::ViewBox, LegacyAttrKind::ViewBox)));
        assert_eq!(lookup_legacy_attr("style"), Some((LegacyAttrId::Unknown, LegacyAttrKind::Style)));
        assert_eq!(lookup_legacy_attr("nope"), None);

        assert_eq!(
            extract_data_uri_base64(b"data:image/", b"data:image/png;base64,ABC="),
            Some(&b"ABC="[..])
        );
        assert_eq!(extract_data_uri_base64(b"data:image/", b"http://example.com"), None);
        assert_eq!(format_opentype_color_id(3), "color3");
        assert_eq!(format_opentype_glyph_id(42), "glyph42");

        assert_eq!(resolve_font_weight(FontWeight::Bold), 700);
        assert_eq!(resolve_font_slant(FontStyle::Italic), 1);
        assert_eq!(compute_alignment_factor(TextAnchor::Middle), -0.5);
        assert_eq!(filter_xml_space_char(b'\n' as i32, XmlSpace::Default, false), None);
        assert_eq!(filter_xml_space_char(b' ' as i32, XmlSpace::Default, true), None);
        assert_eq!(filter_xml_space_char(b'\t' as i32, XmlSpace::Preserve, true), Some(b' ' as i32));

        let parent = apply_local_pos_attrs(PosAttrs::none(), 1, &[1.0, 2.0], &[], &[], &[], &[10.0]);
        assert_eq!(parent.x, 2.0);
        assert_eq!(parent.y, POS_ATTR_NONE);
        assert_eq!(parent.rotate, 10.0);
        assert!(parent.implicit_rotate);

        let child = apply_local_pos_attrs(parent, 0, &[20.0], &[], &[], &[], &[45.0]);
        assert_eq!(child.x, 20.0);
        assert_eq!(child.rotate, 45.0);
        assert!(!child.implicit_rotate);

        let lctx = LengthContext::with_default_dpi(Size::new(100.0, 100.0));
        assert_eq!(
            resolve_text_path_start_offset(Length::new(25.0, LengthUnit::Percentage), 200.0, lctx),
            50.0
        );
        assert_eq!(find_contour_at_offset(&[10.0, 20.0], 15.0), Some((1, 5.0)));
        assert_eq!(find_contour_at_offset(&[10.0], -1.0), None);
        assert_eq!(find_contour_at_offset(&[10.0], 10.0), None);

        let xf = compute_glyph_xform_linear(
            Point::new(10.0, 20.0),
            Point::new(5.0, 0.0),
            PositionAdjustment::default(),
            Point::new(10.0, 0.0),
            -0.5,
        );
        assert!((xf.tx - 10.0).abs() < 1e-5);
        assert!((xf.ty - 20.0).abs() < 1e-5);

        let off = compute_text_path_glyph_offset(
            Point::new(0.0, 0.0),
            Point::new(4.0, 0.0),
            PositionAdjustment::default(),
            Point::new(0.0, 0.0),
            0.0,
            6.0,
        );
        assert_eq!(off, 7.0);
        let pxf = compute_glyph_xform_on_path(Matrix3::translate(10.0, 20.0), 6.0, PositionAdjustment::default());
        assert_eq!(pxf.tx, 7.0);
        assert_eq!(pxf.ty, 20.0);

        assert!(is_allowed_text_child_tag(Tag::TSpan));
        assert!(!is_allowed_text_child_tag(Tag::Rect));

        assert_eq!(validate_svg_tool_args(true, true, 1024, 1024), SvgToolValidation::Ok);
        assert_eq!(validate_svg_tool_args(false, true, 1024, 1024), SvgToolValidation::MissingInputOrOutput);
        assert_eq!(validate_svg_tool_args(true, true, 0, 1024), SvgToolValidation::InvalidDimensions);
    }
}
