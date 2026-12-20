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

        // Verify reset() reuses buffers cleanly with identical output.
        tb.reset(10.0, 20.0);
        tb.append_unichar('A' as i32, 1.5, 2.5);
        assert_eq!(tb.text_bytes(), b"A");
        assert_eq!(tb.pos_x(), "11.5, ");
        assert_eq!(tb.pos_y(), "22.5, ");
    }

    /// Reference (pre-optimization) implementation of `format_c99_g` for exhaustive parity testing.
    fn reference_format_c99_g(val: f64, sig_digits: usize) -> String {
        if val.is_nan() {
            return if val.is_sign_negative() {
                "-nan".to_string()
            } else {
                "nan".to_string()
            };
        }
        if val.is_infinite() {
            return if val.is_sign_negative() {
                "-inf".to_string()
            } else {
                "inf".to_string()
            };
        }
        let mut out = String::with_capacity(24);
        if val.is_sign_negative() {
            out.push('-');
        }
        let abs_val = val.abs();
        if abs_val == 0.0 {
            out.push('0');
            return out;
        }
        let sci = format!("{:.*e}", sig_digits - 1, abs_val);
        let (mantissa, exp_str) = sci.split_once('e').unwrap_or((&sci, "0"));
        let exp: i32 = exp_str.parse().unwrap_or(0);
        let mut digits = Vec::with_capacity(sig_digits);
        for b in mantissa.bytes() {
            if b.is_ascii_digit() {
                digits.push(b);
            }
        }
        if exp < -4 || exp >= sig_digits as i32 {
            out.push(digits[0] as char);
            let mut last = digits.len();
            while last > 1 && digits[last - 1] == b'0' {
                last -= 1;
            }
            if last > 1 {
                out.push('.');
                for &d in &digits[1..last] {
                    out.push(d as char);
                }
            }
            out.push('e');
            out.push(if exp >= 0 { '+' } else { '-' });
            let abs_exp = exp.unsigned_abs();
            if abs_exp < 10 {
                out.push('0');
                out.push((b'0' + abs_exp as u8) as char);
            } else {
                out.push_str(&abs_exp.to_string());
            }
        } else if exp < 0 {
            out.push_str("0.");
            for _ in 0..((-exp - 1) as usize) {
                out.push('0');
            }
            let mut last = digits.len();
            while last > 0 && digits[last - 1] == b'0' {
                last -= 1;
            }
            for &d in &digits[..last] {
                out.push(d as char);
            }
        } else {
            let int_len = (exp as usize) + 1;
            if int_len <= digits.len() {
                for &d in &digits[..int_len] {
                    out.push(d as char);
                }
                let frac = &digits[int_len..];
                let mut last = frac.len();
                while last > 0 && frac[last - 1] == b'0' {
                    last -= 1;
                }
                if last > 0 {
                    out.push('.');
                    for &d in &frac[..last] {
                        out.push(d as char);
                    }
                }
            } else {
                for &d in &digits {
                    out.push(d as char);
                }
                for _ in 0..(int_len - digits.len()) {
                    out.push('0');
                }
            }
        }
        out
    }

    #[test]
    fn test_format_c99_g_exhaustive_byte_exact_parity() {
        let mut edge_vals: Vec<f64> = vec![
            0.0,
            -0.0,
            f64::NAN,
            -f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MIN_POSITIVE,
            -f64::MIN_POSITIVE,
            f64::from_bits(1),                  // smallest positive subnormal f64
            f64::from_bits(1 | (1u64 << 63)),   // smallest negative subnormal f64
            f32::MIN_POSITIVE as f64,
            (f32::from_bits(1)) as f64,         // smallest positive subnormal f32
            f32::MAX as f64,
            -f32::MAX as f64,
            f64::MAX,
            f64::MIN,
            1e-4,
            1e-5,
            1e-3,
            1e-2,
            1e-1,
            1.0,
            10.0,
            1e4,
            1e5,
            1e6,
            1e7,
            1e8,
            1e9,
            1e10,
            999999.0,
            999999.4,
            999999.49,
            999999.499999,
            999999.5,
            999999.500001,
            99999999.0,
            99999999.499999,
            99999999.5,
            0.00009999999,
            0.000099999995,
            0.00009999999999999999,
            0.0001_f32 as f64,
            0.1_f32 as f64,
            0.2_f32 as f64,
            0.3_f32 as f64,
            0.5,
            1.5,
            2.5,
            3.5,
            1.234565,
            1.234575,
            0.123456785,
            0.123456795,
            1.0 / 3.0,
            2.0 / 3.0,
            128.0 / 255.0,
            (128.0_f32 / 255.0_f32) as f64,
        ];

        // Add ±16 ULPs around every power of 10 from 10^-6 to 10^10 (both f32 and f64).
        for exp in -6..=10 {
            let p64 = 10.0_f64.powi(exp);
            let bits64 = p64.to_bits();
            for d in -16i64..=16 {
                let v = f64::from_bits(bits64.wrapping_add(d as u64));
                edge_vals.push(v);
                edge_vals.push(-v);
            }
            let p32 = 10.0_f32.powi(exp);
            let bits32 = p32.to_bits();
            for d in -8i32..=8 {
                let v = f32::from_bits(bits32.wrapping_add(d as u32)) as f64;
                edge_vals.push(v);
                edge_vals.push(-v);
            }
        }

        // Add 20,000 deterministic pseudo-random f32 and f64 values across full dynamic range.
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next_u64 = || -> u64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..10_000 {
            let r = next_u64();
            let f32_val = f32::from_bits(r as u32);
            edge_vals.push(f32_val as f64);
            let exp_sel = ((r >> 32) % 24) as i32 - 8; // 10^-8..10^15
            let mant = ((r >> 40) as f64) / ((1u64 << 24) as f64);
            let signed = if (r & 1) == 0 { 1.0 } else { -1.0 };
            edge_vals.push(signed * (1.0 + mant * 9.0) * 10.0_f64.powi(exp_sel));
        }

        for &val in &edge_vals {
            for sig in [1usize, 4, 6, 8, 9, 12] {
                let expected = reference_format_c99_g(val, sig);
                let got = format_c99_g(val, sig);
                assert_eq!(
                    got, expected,
                    "format_c99_g mismatch for val={val:?} (bits={:#018x}) sig={sig}",
                    val.to_bits()
                );
            }
        }
    }

    #[test]
    fn test_find_first_markup_byte_sse2_vs_scalar() {
        use crate::xml_ops::{find_first_markup_byte, find_first_markup_byte_scalar};

        for len in 0..=99 {
            let clean = vec![b'a'; len];
            assert_eq!(find_first_markup_byte(&clean), None);
            assert_eq!(find_first_markup_byte_scalar(&clean), None);

            for &ch in &[b'<', b'>', b'&'] {
                for pos in 0..len {
                    let mut buf = clean.clone();
                    buf[pos] = ch;
                    assert_eq!(find_first_markup_byte(&buf), Some(pos));
                    assert_eq!(find_first_markup_byte_scalar(&buf), Some(pos));
                }
            }
        }
    }

    #[test]
    fn test_direct_xml_writer_matches_xml_op_list_pretty_and_compact() {
        use crate::paint::{emit_leaf_oval_to, emit_leaf_path_to, emit_leaf_rect_to};
        use crate::xml_ops::{DirectXmlWriter, XmlEmitter};

        let paint = PaintDesc {
            style: PAINT_STYLE_STROKE_AND_FILL,
            color: 0x8012_3456,
            stroke_width: 0.0,
            stroke_cap: 1,
            stroke_join: 0,
            stroke_miter: 4.0,
        };
        let mx = MatrixDesc {
            type_mask: MATRIX_TRANSLATE_MASK,
            sx: 1.0,
            ky: 0.0,
            kx: 0.0,
            sy: 1.0,
            tx: 12.5,
            ty: -4.25,
        };

        for (pretty, flags) in [(true, 0u32), (false, XML_WRITER_NO_PRETTY_FLAG)] {
            let mut ops = XmlOpList::new();
            let mut direct = DirectXmlWriter::new(flags);

            fn emit_doc<E: XmlEmitter>(out: &mut E, paint: &PaintDesc, mx: &MatrixDesc) {
                out.start_element("svg");
                crate::paint::emit_root_svg_attrs_to(out, 200, 100);
                emit_leaf_rect_to(out, paint, mx, 0.0, 5.5, 40.0, 20.0);
                emit_leaf_oval_to(out, paint, &MatrixDesc::IDENTITY, 10.0, 20.0, 5.0, 7.5);
                emit_leaf_path_to(out, paint, mx, "M0 0 L10 10 Z", true);
                out.start_element("text");
                out.attr_str("font-family", "A & B <C> \"Q\"");
                out.text_bytes(b"Hello &amp; world");
                out.end_element();
                out.end_element();
            }

            emit_doc(&mut ops, &paint, &mx);
            emit_doc(&mut direct, &paint, &mx);
            assert_eq!(
                std::str::from_utf8(direct.as_bytes()).unwrap(),
                ops.render_xml(pretty),
                "pretty={pretty}"
            );
        }
    }
}
