#![forbid(unsafe_code)]
//! Safe Rust implementation of Skia's SVG canvas/device writer (`src/svg/SkSVGCanvas.cpp` and
//! `src/svg/SkSVGDevice.cpp`).

pub mod clip;
pub mod format;
pub mod paint;
pub mod resource_bucket;
pub mod text;
pub mod xml_ops;

use clip::{ClipStackDiff, ClipStackTracker};
use resource_bucket::ResourceBucket;

/// Combined per-device mutable state held by `SkSVGDevice` via the FFI boundary.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SvgWriterState {
    pub resources: ResourceBucket,
    pub clip_stack: ClipStackTracker,
}

impl SvgWriterState {
    pub const fn new() -> Self {
        Self {
            resources: ResourceBucket::new(),
            clip_stack: ClipStackTracker::new(),
        }
    }

    pub fn sync_clip_stack(&mut self, new_gen_ids: &[u32]) -> ClipStackDiff {
        self.clip_stack.sync(new_gen_ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::{emit_clip_path_def_ops, ClipElementKind};
    use crate::format::{
        base64_encode, detect_image_signature, encode_data_uri, format_c99_g, format_scalar,
        is_jpeg, is_png, is_relative_path_encoding, requires_viewport_reset,
        should_convert_text_to_paths, svg_cap, svg_color, svg_join, svg_opacity, svg_transform,
        xml_stream_flags, ImageSignature, FLAG_CONVERT_TEXT_TO_PATHS, FLAG_NO_PRETTY_XML,
        FLAG_RELATIVE_PATH_ENCODING, MATRIX_AFFINE_MASK, MATRIX_PERSPECTIVE_MASK,
        MATRIX_SCALE_MASK, MATRIX_TRANSLATE_MASK, TILE_MODE_CLAMP, TILE_MODE_REPEAT,
        XML_WRITER_NO_PRETTY_FLAG,
    };
    use crate::paint::{
        emit_annotation_ops, emit_bitmap_def_ops, emit_color_filter_ops, emit_gradient_def_ops,
        emit_image_pattern_ops, emit_oval_attrs, emit_paint_and_transform_attrs, emit_paint_attrs,
        emit_rect_attrs, emit_root_svg_attrs, emit_text_font_attrs, emit_viewport_reset_rect_attrs,
        lookup_color_filter_blend_mode, FilterCompositeKind, GradientDesc, GradientKind,
        GradientStop, MatrixDesc, PaintDesc, BLEND_MODE_COLOR, BLEND_MODE_COLOR_BURN,
        BLEND_MODE_COLOR_DODGE, BLEND_MODE_DARKEN, BLEND_MODE_DIFFERENCE, BLEND_MODE_DST_ATOP,
        BLEND_MODE_DST_IN, BLEND_MODE_DST_OUT, BLEND_MODE_DST_OVER, BLEND_MODE_EXCLUSION,
        BLEND_MODE_HARD_LIGHT, BLEND_MODE_HUE, BLEND_MODE_LIGHTEN, BLEND_MODE_LUMINOSITY,
        BLEND_MODE_MODULATE, BLEND_MODE_MULTIPLY, BLEND_MODE_OVERLAY, BLEND_MODE_PLUS,
        BLEND_MODE_SATURATION, BLEND_MODE_SCREEN, BLEND_MODE_SOFT_LIGHT, BLEND_MODE_SRC,
        BLEND_MODE_SRC_ATOP, BLEND_MODE_SRC_IN, BLEND_MODE_SRC_OUT, BLEND_MODE_SRC_OVER,
        BLEND_MODE_XOR, FONT_SLANT_ITALIC, FONT_SLANT_OBLIQUE, FONT_SLANT_UPRIGHT,
        PAINT_STYLE_FILL, PAINT_STYLE_STROKE, PAINT_STYLE_STROKE_AND_FILL,
    };
    use crate::resource_bucket::{format_clip_id, format_hash_ref, format_url_ref, ResourceBucket};
    use crate::text::SvgTextBuilder;
    use crate::xml_ops::XmlOpList;

    #[test]
    fn test_svg_color_named_html4() {
        let cases = [
            (0xFF00_0000, "black"),
            (0x8000_0000, "black"), // alpha ignored by svg_color
            (0xFF00_0080, "navy"),
            (0xFF00_00FF, "blue"),
            (0xFF00_8000, "green"),
            (0xFF00_8080, "teal"),
            (0xFF00_FF00, "lime"),
            (0xFF00_FFFF, "aqua"),
            (0xFF80_0000, "maroon"),
            (0xFF80_0080, "purple"),
            (0xFF80_8000, "olive"),
            (0xFF80_8080, "gray"),
            (0xFFC0_C0C0, "silver"),
            (0xFFFF_0000, "red"),
            (0xFFFF_00FF, "fuchsia"),
            (0xFFFF_FF00, "yellow"),
            (0xFFFF_FFFF, "white"),
        ];
        for (color, expected) in cases {
            assert_eq!(svg_color(color), expected, "color={:#010X}", color);
        }
    }

    #[test]
    fn test_svg_color_hex_short_and_long() {
        // Matches SVGDevice_fill_rect_custom_hex and SVGDevice_fill_stroke_rect_hex
        assert_eq!(svg_color(0xFFAA_BCDE), "#AABCDE");
        assert_eq!(svg_color(0xFFAA_BBCC), "#ABC");
        assert_eq!(svg_color(0xFFAA_1123), "#AA1123");
        assert_eq!(svg_color(0xFF00_BBAC), "#00BBAC");
        assert_eq!(svg_color(0xFF12_3456), "#123456");
        assert_eq!(svg_color(0xFF11_2233), "#123");
        assert_eq!(svg_color(0xFF00_0011), "#001");
        assert_eq!(svg_color(0xFF00_0001), "#000001");
    }

    #[test]
    fn test_svg_opacity() {
        assert_eq!(svg_opacity(0xFF00_0000), 1.0);
        assert_eq!(svg_opacity(0x00FF_FFFF), 0.0);
        assert_eq!(format_scalar(svg_opacity(0x3300_0000)), "0.2");
        assert!((svg_opacity(0x8000_0000) - (128.0 / 255.0)).abs() < 1e-6);
    }

    #[test]
    fn test_svg_cap_and_join() {
        assert_eq!(svg_cap(0), None);
        assert_eq!(svg_cap(1), Some("round"));
        assert_eq!(svg_cap(2), Some("square"));

        assert_eq!(svg_join(0), None);
        assert_eq!(svg_join(1), Some("round"));
        assert_eq!(svg_join(2), Some("bevel"));
    }

    #[test]
    fn test_format_c99_g() {
        assert_eq!(format_c99_g(0.0, 6), "0");
        assert_eq!(format_c99_g(-0.0, 6), "-0");
        assert_eq!(format_c99_g(1.0, 6), "1");
        assert_eq!(format_c99_g(123.456, 6), "123.456");
        assert_eq!(format_c99_g(123456.0, 6), "123456");
        assert_eq!(format_c99_g(1234567.0, 6), "1.23457e+06");
        assert_eq!(format_c99_g(0.0001, 6), "0.0001");
        assert_eq!(format_c99_g(0.00009, 6), "9e-05");
        assert_eq!(format_c99_g(0.2_f32 as f64, 8), "0.2");
        assert_eq!(format_c99_g(1.0 / 3.0, 8), "0.33333333");
        assert_eq!(format_c99_g(f64::INFINITY, 6), "inf");
        assert_eq!(format_c99_g(f64::NEG_INFINITY, 6), "-inf");
        assert_eq!(format_c99_g(f64::NAN, 6), "nan");
    }

    #[test]
    fn test_svg_transform_variants() {
        assert_eq!(
            svg_transform(MATRIX_TRANSLATE_MASK, 1.0, 0.0, 0.0, 1.0, 12.5, -3.25),
            "translate(12.5 -3.25)"
        );
        assert_eq!(
            svg_transform(MATRIX_SCALE_MASK, 2.0, 0.0, 0.0, 0.5, 0.0, 0.0),
            "scale(2 0.5)"
        );
        assert_eq!(
            svg_transform(
                MATRIX_TRANSLATE_MASK | MATRIX_SCALE_MASK,
                2.0,
                0.0,
                0.0,
                3.0,
                10.0,
                20.0
            ),
            "matrix(2 0 0 3 10 20)"
        );
        assert_eq!(
            svg_transform(MATRIX_AFFINE_MASK, 0.0, 1.0, -1.0, 0.0, 50.0, 60.0),
            "matrix(0 1 -1 0 50 60)"
        );
        assert_eq!(
            svg_transform(MATRIX_PERSPECTIVE_MASK, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
            ""
        );
    }

    #[test]
    fn test_flags_and_viewport_reset() {
        assert_eq!(xml_stream_flags(0), 0);
        assert_eq!(
            xml_stream_flags(FLAG_NO_PRETTY_XML),
            XML_WRITER_NO_PRETTY_FLAG
        );
        assert!(!is_relative_path_encoding(0));
        assert!(is_relative_path_encoding(FLAG_RELATIVE_PATH_ENCODING));
        assert!(!should_convert_text_to_paths(0, false));
        assert!(should_convert_text_to_paths(
            FLAG_CONVERT_TEXT_TO_PATHS,
            false
        ));
        assert!(should_convert_text_to_paths(0, true));

        assert!(!requires_viewport_reset(TILE_MODE_CLAMP, TILE_MODE_CLAMP));
        assert!(requires_viewport_reset(TILE_MODE_REPEAT, TILE_MODE_CLAMP));
        assert!(requires_viewport_reset(TILE_MODE_CLAMP, TILE_MODE_REPEAT));
        assert!(requires_viewport_reset(TILE_MODE_REPEAT, TILE_MODE_REPEAT));
    }

    #[test]
    fn test_resource_bucket_and_ids() {
        let mut bucket = ResourceBucket::new();
        assert_eq!(bucket.add_gradient(), "gradient_0");
        assert_eq!(bucket.add_gradient(), "gradient_1");
        assert_eq!(bucket.add_path(), "path_0");
        assert_eq!(bucket.add_image(), "img_0");
        assert_eq!(bucket.add_image(), "img_1");
        assert_eq!(bucket.add_pattern(), "pattern_0");
        assert_eq!(bucket.add_color_filter(), "cfilter_0");

        assert_eq!(format_clip_id(0x1a2b), "cl_1a2b");
        assert_eq!(format_url_ref("cl_1a2b"), "url(#cl_1a2b)");
        assert_eq!(format_hash_ref("img_0"), "#img_0");
    }

    #[test]
    fn test_image_signatures_and_data_uri() {
        let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0];
        let other = [0x47, 0x49, 0x46, 0x38];
        assert!(is_png(&png));
        assert!(!is_jpeg(&png));
        assert_eq!(detect_image_signature(&png), ImageSignature::Png);
        assert!(is_jpeg(&jpg));
        assert!(!is_png(&jpg));
        assert_eq!(detect_image_signature(&jpg), ImageSignature::Jpeg);
        assert_eq!(detect_image_signature(&other), ImageSignature::Other);

        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(
            encode_data_uri(b"foo", false),
            "data:image/png;base64,Zm9v"
        );
        assert_eq!(
            encode_data_uri(b"foo", true),
            "data:image/jpeg;base64,Zm9v"
        );
    }

    #[test]
    fn test_paint_attributes_fill_stroke_and_hairline() {
        // Default opaque black fill emits NO fill attribute.
        let mut ops = XmlOpList::new();
        ops.start_element("rect");
        emit_paint_attrs(
            &mut ops,
            &PaintDesc {
                style: PAINT_STYLE_FILL,
                color: 0xFF00_0000,
                stroke_width: 0.0,
                stroke_cap: 0,
                stroke_join: 0,
                stroke_miter: 4.0,
            },
            "black",
            "",
        );
        ops.end_element();
        assert_eq!(ops.render_xml(false), "<rect/>");

        // Semi-transparent black fill emits fill-opacity only.
        let mut ops = XmlOpList::new();
        ops.start_element("rect");
        emit_paint_attrs(
            &mut ops,
            &PaintDesc {
                style: PAINT_STYLE_FILL,
                color: 0x3300_0000,
                stroke_width: 0.0,
                stroke_cap: 0,
                stroke_join: 0,
                stroke_miter: 4.0,
            },
            "black",
            "",
        );
        ops.end_element();
        assert_eq!(ops.render_xml(false), "<rect fill-opacity=\"0.2\"/>");

        // Hairline stroke with round cap, miter join, semi-transparent red, and filter.
        let mut ops = XmlOpList::new();
        ops.start_element("path");
        emit_paint_and_transform_attrs(
            &mut ops,
            &PaintDesc {
                style: PAINT_STYLE_STROKE,
                color: 0x33FF_0000,
                stroke_width: 0.0,
                stroke_cap: 1,
                stroke_join: 0,
                stroke_miter: 4.0,
            },
            "red",
            "url(#cfilter_0)",
            &MatrixDesc {
                type_mask: MATRIX_TRANSLATE_MASK,
                sx: 1.0,
                ky: 0.0,
                kx: 0.0,
                sy: 1.0,
                tx: 5.0,
                ty: 10.0,
            },
        );
        ops.end_element();
        assert_eq!(
            ops.render_xml(false),
            "<path fill=\"none\" filter=\"url(#cfilter_0)\" stroke=\"red\" vector-effect=\"non-scaling-stroke\" stroke-width=\"1\" stroke-linecap=\"round\" stroke-miterlimit=\"4\" stroke-opacity=\"0.2\" transform=\"translate(5 10)\"/>"
        );

        // StrokeAndFill with bevel join omits stroke-miterlimit.
        let mut ops = XmlOpList::new();
        ops.start_element("rect");
        emit_paint_attrs(
            &mut ops,
            &PaintDesc {
                style: PAINT_STYLE_STROKE_AND_FILL,
                color: 0xFF00_00FF,
                stroke_width: 2.5,
                stroke_cap: 2,
                stroke_join: 2,
                stroke_miter: 4.0,
            },
            "blue",
            "",
        );
        ops.end_element();
        assert_eq!(
            ops.render_xml(false),
            "<rect fill=\"blue\" stroke=\"blue\" stroke-width=\"2.5\" stroke-linecap=\"square\" stroke-linejoin=\"bevel\"/>"
        );
    }

    #[test]
    fn test_color_filter_all_blend_modes() {
        // Unsupported modes return None.
        assert_eq!(lookup_color_filter_blend_mode(0), None); // kClear
        assert_eq!(lookup_color_filter_blend_mode(2), None); // kDst
        assert_eq!(lookup_color_filter_blend_mode(99), None);

        // Verify all 27 supported blend modes match SVGDevice_ColorFilters.
        let all_supported = [
            BLEND_MODE_SRC,
            BLEND_MODE_SRC_OVER,
            BLEND_MODE_DST_OVER,
            BLEND_MODE_SRC_IN,
            BLEND_MODE_DST_IN,
            BLEND_MODE_SRC_OUT,
            BLEND_MODE_DST_OUT,
            BLEND_MODE_SRC_ATOP,
            BLEND_MODE_DST_ATOP,
            BLEND_MODE_XOR,
            BLEND_MODE_PLUS,
            BLEND_MODE_MODULATE,
            BLEND_MODE_SCREEN,
            BLEND_MODE_OVERLAY,
            BLEND_MODE_DARKEN,
            BLEND_MODE_LIGHTEN,
            BLEND_MODE_COLOR_DODGE,
            BLEND_MODE_COLOR_BURN,
            BLEND_MODE_HARD_LIGHT,
            BLEND_MODE_SOFT_LIGHT,
            BLEND_MODE_DIFFERENCE,
            BLEND_MODE_EXCLUSION,
            BLEND_MODE_MULTIPLY,
            BLEND_MODE_HUE,
            BLEND_MODE_SATURATION,
            BLEND_MODE_COLOR,
            BLEND_MODE_LUMINOSITY,
        ];
        for bm in all_supported {
            assert!(
                lookup_color_filter_blend_mode(bm).is_some(),
                "blend_mode={} should be supported",
                bm
            );
        }

        // Verify alpha mask decision for Porter-Duff modes with kDA / kZero srcCoeff.
        assert!(!lookup_color_filter_blend_mode(BLEND_MODE_SRC_IN)
            .unwrap()
            .needs_alpha_mask);
        assert!(!lookup_color_filter_blend_mode(BLEND_MODE_DST_IN)
            .unwrap()
            .needs_alpha_mask);
        assert!(!lookup_color_filter_blend_mode(BLEND_MODE_DST_OUT)
            .unwrap()
            .needs_alpha_mask);
        assert!(!lookup_color_filter_blend_mode(BLEND_MODE_SRC_ATOP)
            .unwrap()
            .needs_alpha_mask);
        assert!(!lookup_color_filter_blend_mode(BLEND_MODE_MODULATE)
            .unwrap()
            .needs_alpha_mask);
        assert!(lookup_color_filter_blend_mode(BLEND_MODE_SRC)
            .unwrap()
            .needs_alpha_mask);
        assert!(lookup_color_filter_blend_mode(BLEND_MODE_PLUS)
            .unwrap()
            .needs_alpha_mask);

        // Verify exact XML output for kPlus (arithmetic + alpha mask).
        let mut ops = XmlOpList::new();
        let mut bucket = ResourceBucket::new();
        let url = emit_color_filter_ops(&mut ops, &mut bucket, 0x33FF_0000, BLEND_MODE_PLUS);
        assert_eq!(url.as_deref(), Some("url(#cfilter_0)"));
        assert_eq!(
            ops.render_xml(false),
            "<filter id=\"cfilter_0\" x=\"0%\" y=\"0%\" width=\"100%\" height=\"100%\"><feFlood flood-color=\"red\" flood-opacity=\"0.2\" result=\"flood\"/><feComposite operator=\"arithmetic\" k1=\"0\" k2=\"1\" k3=\"1\" k4=\"0\" in=\"flood\" in2=\"SourceGraphic\"/><feComposite in2=\"SourceAlpha\" operator=\"in\"/></filter>"
        );

        // Verify exact XML output for kDstIn (swapped inputs, no alpha mask).
        let mut ops = XmlOpList::new();
        let url = emit_color_filter_ops(&mut ops, &mut bucket, 0xFFFF_0000, BLEND_MODE_DST_IN);
        assert_eq!(url.as_deref(), Some("url(#cfilter_1)"));
        assert_eq!(
            ops.render_xml(false),
            "<filter id=\"cfilter_1\" x=\"0%\" y=\"0%\" width=\"100%\" height=\"100%\"><feFlood flood-color=\"red\" flood-opacity=\"1\" result=\"flood\"/><feComposite operator=\"in\" in=\"SourceGraphic\" in2=\"flood\"/></filter>"
        );

        // Verify kSrc skips stage 2 and emits stage 3 alpha mask.
        assert_eq!(
            lookup_color_filter_blend_mode(BLEND_MODE_SRC).unwrap().kind,
            FilterCompositeKind::None
        );
    }

    #[test]
    fn test_gradients_linear_radial_conical() {
        let mut bucket = ResourceBucket::new();
        let stops = [
            GradientStop {
                color: 0xFFFF_0000,
                offset: 0.0,
            },
            GradientStop {
                color: 0x3300_00FF,
                offset: 1.0,
            },
        ];

        let mut ops = XmlOpList::new();
        let url = emit_gradient_def_ops(
            &mut ops,
            &mut bucket,
            &GradientDesc {
                kind: GradientKind::Linear,
                p0: [0.0, 10.0],
                p1: [100.0, 20.0],
                r0: 0.0,
                r1: 0.0,
                local_matrix: MatrixDesc::IDENTITY,
                stops: &stops,
            },
        );
        assert_eq!(url, "url(#gradient_0)");
        assert_eq!(
            ops.render_xml(false),
            "<linearGradient id=\"gradient_0\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"10\" x2=\"100\" y2=\"20\"><stop offset=\"0\" stop-color=\"red\"/><stop offset=\"1\" stop-color=\"blue\" stop-opacity=\"0.2\"/></linearGradient>"
        );

        // Conical gradient emits fx, fy, fr, cx, cy, r, and gradientTransform.
        let mut ops = XmlOpList::new();
        let url = emit_gradient_def_ops(
            &mut ops,
            &mut bucket,
            &GradientDesc {
                kind: GradientKind::Conical,
                p0: [50.0, 60.0],
                p1: [10.0, 20.0],
                r0: 40.0,
                r1: 5.0,
                local_matrix: MatrixDesc {
                    type_mask: MATRIX_SCALE_MASK,
                    sx: 2.0,
                    ky: 0.0,
                    kx: 0.0,
                    sy: 2.0,
                    tx: 0.0,
                    ty: 0.0,
                },
                stops: &stops,
            },
        );
        assert_eq!(url, "url(#gradient_1)");
        assert_eq!(
            ops.render_xml(false),
            "<radialGradient id=\"gradient_1\" gradientUnits=\"userSpaceOnUse\" fx=\"10\" fy=\"20\" fr=\"5\" cx=\"50\" cy=\"60\" r=\"40\" gradientTransform=\"scale(2 2)\"><stop offset=\"0\" stop-color=\"red\"/><stop offset=\"1\" stop-color=\"blue\" stop-opacity=\"0.2\"/></radialGradient>"
        );
    }

    #[test]
    fn test_image_pattern_and_bitmap_def_and_annotation() {
        let mut bucket = ResourceBucket::new();
        let mut ops = XmlOpList::new();
        let url = emit_image_pattern_ops(
            &mut ops,
            &mut bucket,
            3,
            4,
            TILE_MODE_REPEAT,
            TILE_MODE_CLAMP,
            "data:image/png;base64,AAAA",
        );
        assert_eq!(url, "url(#pattern_0)");
        assert_eq!(
            ops.render_xml(false),
            "<pattern id=\"pattern_0\" patternUnits=\"userSpaceOnUse\" patternContentUnits=\"userSpaceOnUse\" width=\"3\" height=\"100%\" x=\"0\" y=\"0\"><image id=\"img_0\" x=\"0\" y=\"0\" width=\"3\" height=\"4\" xlink:href=\"data:image/png;base64,AAAA\"/></pattern>"
        );

        let mut ops = XmlOpList::new();
        let href = emit_bitmap_def_ops(&mut ops, &mut bucket, 16, 8, b"foo");
        assert_eq!(href, "#img_1");
        assert_eq!(
            ops.render_xml(false),
            "<defs><image id=\"img_1\" width=\"16\" height=\"8\" xlink:href=\"data:image/png;base64,Zm9v\"/></defs>"
        );

        let mut ops = XmlOpList::new();
        emit_annotation_ops(&mut ops, "http://www.gooogle.com", 72.0, 72.0, 288.0, 72.0);
        assert_eq!(
            ops.render_xml(false),
            "<a xlink:href=\"http://www.gooogle.com\"><rect fill-opacity=\"0.0\" x=\"72\" y=\"72\" width=\"288\" height=\"72\"/></a>"
        );
    }

    #[test]
    fn test_root_rect_oval_and_font_attrs() {
        let mut ops = XmlOpList::new();
        ops.start_element("svg");
        emit_root_svg_attrs(&mut ops, 100, 200);
        ops.start_element("rect");
        emit_rect_attrs(&mut ops, 0.0, 5.0, 10.0, 20.0);
        ops.end_element();
        ops.start_element("rect");
        emit_viewport_reset_rect_attrs(&mut ops);
        ops.end_element();
        ops.start_element("ellipse");
        emit_oval_attrs(&mut ops, 50.0, 50.0, 25.0, 12.5);
        ops.end_element();
        ops.start_element("text");
        emit_text_font_attrs(
            &mut ops,
            16.0,
            700,
            5,
            FONT_SLANT_ITALIC,
            &["Arial", "Helvetica", "Arial"],
        );
        ops.end_element();
        ops.start_element("text");
        emit_text_font_attrs(&mut ops, 12.0, 400, 3, FONT_SLANT_OBLIQUE, &[]);
        ops.end_element();
        ops.start_element("text");
        emit_text_font_attrs(&mut ops, 12.0, 400, 5, FONT_SLANT_UPRIGHT, &["Sans"]);
        ops.end_element();
        ops.end_element();

        assert_eq!(
            ops.render_xml(false),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"100\" height=\"200\"><rect y=\"5\" width=\"10\" height=\"20\"/><rect x=\"0\" y=\"0\" width=\"100%\" height=\"100%\"/><ellipse cx=\"50\" cy=\"50\" rx=\"25\" ry=\"12.5\"/><text font-size=\"16\" font-style=\"italic\" font-weight=\"600\" font-family=\"Arial, Helvetica\"/><text font-size=\"12\" font-style=\"oblique\" font-stretch=\"condensed\"/><text font-size=\"12\" font-family=\"Sans\"/></svg>"
        );
    }

    #[test]
    fn test_clip_stack_diff_and_emit() {
        let mut state = SvgWriterState::new();
        let d1 = state.sync_clip_stack(&[10, 20, 30]);
        assert_eq!(d1.pop_count, 0);
        assert_eq!(d1.push_start_index, 0);

        let d2 = state.sync_clip_stack(&[10, 20, 40, 50]);
        assert_eq!(d2.pop_count, 1);
        assert_eq!(d2.push_start_index, 2);

        let d3 = state.sync_clip_stack(&[10]);
        assert_eq!(d3.pop_count, 3);
        assert_eq!(d3.push_start_index, 1);

        let d4 = state.sync_clip_stack(&[]);
        assert_eq!(d4.pop_count, 1);
        assert_eq!(d4.push_start_index, 0);

        let mut ops = XmlOpList::new();
        let u1 = emit_clip_path_def_ops(&mut ops, 0x2a, ClipElementKind::Empty);
        let u2 = emit_clip_path_def_ops(
            &mut ops,
            0x2b,
            ClipElementKind::RRect {
                x: 0.0,
                y: 1.0,
                width: 10.0,
                height: 20.0,
                rx: 2.0,
                ry: 3.0,
            },
        );
        let u3 = emit_clip_path_def_ops(
            &mut ops,
            0x2c,
            ClipElementKind::Path {
                d: "M0 0L10 10Z",
                is_even_odd: true,
            },
        );
        let u4 = emit_clip_path_def_ops(&mut ops, 0x2d, ClipElementKind::Shader);
        assert_eq!(u1, "url(#cl_2a)");
        assert_eq!(u2, "url(#cl_2b)");
        assert_eq!(u3, "url(#cl_2c)");
        assert_eq!(u4, "url(#cl_2d)");
        assert_eq!(
            ops.render_xml(false),
            "<clipPath id=\"cl_2a\"><rect/></clipPath><clipPath id=\"cl_2b\"><rect y=\"1\" width=\"10\" height=\"20\" rx=\"2\" ry=\"3\"/></clipPath><clipPath id=\"cl_2c\"><path d=\"M0 0L10 10Z\" clip-rule=\"evenodd\"/></clipPath><clipPath id=\"cl_2d\"/>"
        );
    }

    #[test]
    fn test_svg_text_builder_whitespace_and_escaping() {
        // Matches SVGDevice_whitespace_pos test cases!
        let cases = [
            ("abcd", "abcd"),
            ("ab cd", "ab cd"),
            ("ab \t\t cd", "ab cd"),
            (" abcd", "abcd"),
            ("  abcd", "abcd"),
            (" \t\t abcd", "abcd"),
            ("abcd ", "abcd "),
            ("abcd  ", "abcd "),
            ("abcd\t  ", "abcd\t"),
            ("\t\t  \t ab \t\t  \t cd \t\t   \t  ", "ab cd "),
        ];
        for (input, expected) in cases {
            let mut tb = SvgTextBuilder::new(10.0, 20.0);
            for (i, ch) in input.chars().enumerate() {
                tb.append_unichar(ch as i32, i as f32 * 5.0, 0.0);
            }
            assert_eq!(
                std::str::from_utf8(tb.text_bytes()).unwrap(),
                expected,
                "input={:?}",
                input
            );
            assert_eq!(tb.pos_y(), "20, ");
        }

        // XML entity escaping + null unichar skipping + varying Y positions.
        let mut tb = SvgTextBuilder::new(1.0, 2.0);
        tb.append_unichar('&' as i32, 0.0, 0.0);
        tb.append_unichar(0, 10.0, 10.0); // discarded
        tb.append_unichar('<' as i32, 5.0, 3.0);
        tb.append_unichar('>' as i32, 10.0, 4.0);
        tb.append_unichar('"' as i32, 15.0, 5.0);
        tb.append_unichar('\'' as i32, 20.0, 6.0);
        assert_eq!(
            std::str::from_utf8(tb.text_bytes()).unwrap(),
            "&amp;&lt;&gt;&quot;&apos;"
        );
        assert_eq!(tb.pos_x(), "1, 6, 11, 16, 21, ");
        assert_eq!(tb.pos_y(), "2, 5, 6, 7, 8, ");
    }
}
