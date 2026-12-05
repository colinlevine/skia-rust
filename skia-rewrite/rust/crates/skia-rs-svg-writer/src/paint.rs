//! SVG paint, color filter, gradient, image pattern, font, rect/oval, bitmap, and annotation
//! XML emitters matching `src/svg/SkSVGDevice.cpp` byte-for-byte.

use std::collections::HashSet;

use crate::format::{
    encode_data_uri, svg_cap, svg_color, svg_join, svg_opacity, svg_transform, MATRIX_IDENTITY_MASK,
    TILE_MODE_REPEAT,
};
use crate::resource_bucket::{format_hash_ref, format_url_ref, ResourceBucket};
use crate::xml_ops::XmlOpList;

/// `SkPaint::Style` numeric values (`include/core/SkPaint.h`).
pub const PAINT_STYLE_FILL: u32 = 0;
pub const PAINT_STYLE_STROKE: u32 = 1;
pub const PAINT_STYLE_STROKE_AND_FILL: u32 = 2;

/// `SkPaint::Join::kMiter_Join`.
pub const PAINT_JOIN_MITER: u32 = 0;

/// `SkFontStyle::Slant` numeric values (`include/core/SkFontStyle.h`).
pub const FONT_SLANT_UPRIGHT: u32 = 0;
pub const FONT_SLANT_ITALIC: u32 = 1;
pub const FONT_SLANT_OBLIQUE: u32 = 2;

/// `SkBlendMode` numeric values (`include/core/SkBlendMode.h`).
pub const BLEND_MODE_SRC: u32 = 1;
pub const BLEND_MODE_SRC_OVER: u32 = 3;
pub const BLEND_MODE_DST_OVER: u32 = 4;
pub const BLEND_MODE_SRC_IN: u32 = 5;
pub const BLEND_MODE_DST_IN: u32 = 6;
pub const BLEND_MODE_SRC_OUT: u32 = 7;
pub const BLEND_MODE_DST_OUT: u32 = 8;
pub const BLEND_MODE_SRC_ATOP: u32 = 9;
pub const BLEND_MODE_DST_ATOP: u32 = 10;
pub const BLEND_MODE_XOR: u32 = 11;
pub const BLEND_MODE_PLUS: u32 = 12;
pub const BLEND_MODE_MODULATE: u32 = 13;
pub const BLEND_MODE_SCREEN: u32 = 14;
pub const BLEND_MODE_OVERLAY: u32 = 15;
pub const BLEND_MODE_DARKEN: u32 = 16;
pub const BLEND_MODE_LIGHTEN: u32 = 17;
pub const BLEND_MODE_COLOR_DODGE: u32 = 18;
pub const BLEND_MODE_COLOR_BURN: u32 = 19;
pub const BLEND_MODE_HARD_LIGHT: u32 = 20;
pub const BLEND_MODE_SOFT_LIGHT: u32 = 21;
pub const BLEND_MODE_DIFFERENCE: u32 = 22;
pub const BLEND_MODE_EXCLUSION: u32 = 23;
pub const BLEND_MODE_MULTIPLY: u32 = 24;
pub const BLEND_MODE_HUE: u32 = 25;
pub const BLEND_MODE_SATURATION: u32 = 26;
pub const BLEND_MODE_COLOR: u32 = 27;
pub const BLEND_MODE_LUMINOSITY: u32 = 28;

/// POD description of an `SkPaint` for SVG attribute emission.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintDesc {
    pub style: u32,
    pub color: u32,
    pub stroke_width: f32,
    pub stroke_cap: u32,
    pub stroke_join: u32,
    pub stroke_miter: f32,
}

/// POD description of an `SkMatrix` for SVG transform emission.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatrixDesc {
    pub type_mask: u32,
    pub sx: f32,
    pub ky: f32,
    pub kx: f32,
    pub sy: f32,
    pub tx: f32,
    pub ty: f32,
}

impl MatrixDesc {
    pub const IDENTITY: Self = Self {
        type_mask: MATRIX_IDENTITY_MASK,
        sx: 1.0,
        ky: 0.0,
        kx: 0.0,
        sy: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    #[inline]
    pub const fn is_identity(&self) -> bool {
        self.type_mask == MATRIX_IDENTITY_MASK
    }
}

/// Emits root `<svg>` attributes matching `SkSVGDevice::SkSVGDevice`.
pub fn emit_root_svg_attrs(ops: &mut XmlOpList, width: i32, height: i32) {
    ops.attr_str("xmlns", "http://www.w3.org/2000/svg");
    ops.attr_str("xmlns:xlink", "http://www.w3.org/1999/xlink");
    ops.attr_s32("width", width);
    ops.attr_s32("height", height);
}

/// Emits paint attributes matching `SkSVGDevice::AutoElement::addPaint` and optional `transform`.
pub fn emit_paint_and_transform_attrs(
    ops: &mut XmlOpList,
    paint: &PaintDesc,
    paint_server: &str,
    color_filter: &str,
    matrix: &MatrixDesc,
) {
    emit_paint_attrs(ops, paint, paint_server, color_filter);
    emit_transform_attr(ops, matrix);
}

/// Emits SVG fill/filter/stroke attributes matching `SkSVGDevice::AutoElement::addPaint`.
pub fn emit_paint_attrs(
    ops: &mut XmlOpList,
    paint: &PaintDesc,
    paint_server: &str,
    color_filter: &str,
) {
    let alpha = ((paint.color >> 24) & 0xff) as u8;

    if paint.style == PAINT_STYLE_FILL || paint.style == PAINT_STYLE_STROKE_AND_FILL {
        if paint_server != "black" {
            ops.attr_str("fill", paint_server);
        }
        if alpha != 0xff {
            ops.attr_scalar("fill-opacity", svg_opacity(paint.color));
        }
    } else {
        ops.attr_str("fill", "none");
    }

    if !color_filter.is_empty() {
        ops.attr_str("filter", color_filter);
    }

    if paint.style == PAINT_STYLE_STROKE || paint.style == PAINT_STYLE_STROKE_AND_FILL {
        ops.attr_str("stroke", paint_server);

        let mut stroke_width = paint.stroke_width;
        if stroke_width == 0.0 {
            stroke_width = 1.0;
            ops.attr_str("vector-effect", "non-scaling-stroke");
        }
        ops.attr_scalar("stroke-width", stroke_width);

        if let Some(cap) = svg_cap(paint.stroke_cap) {
            ops.attr_str("stroke-linecap", cap);
        }
        if let Some(join) = svg_join(paint.stroke_join) {
            ops.attr_str("stroke-linejoin", join);
        }
        if paint.stroke_join == PAINT_JOIN_MITER {
            ops.attr_scalar("stroke-miterlimit", paint.stroke_miter);
        }
        if alpha != 0xff {
            ops.attr_scalar("stroke-opacity", svg_opacity(paint.color));
        }
    }
}

/// Emits `transform` attribute if `matrix` is non-identity.
pub fn emit_transform_attr(ops: &mut XmlOpList, matrix: &MatrixDesc) {
    if !matrix.is_identity() {
        ops.attr_str(
            "transform",
            svg_transform(
                matrix.type_mask,
                matrix.sx,
                matrix.ky,
                matrix.kx,
                matrix.sy,
                matrix.tx,
                matrix.ty,
            ),
        );
    }
}

/// Emits rect geometry attributes matching `SkSVGDevice::AutoElement::addRectAttributes`.
pub fn emit_rect_attrs(ops: &mut XmlOpList, x: f32, y: f32, width: f32, height: f32) {
    if x != 0.0 {
        ops.attr_scalar("x", x);
    }
    if y != 0.0 {
        ops.attr_scalar("y", y);
    }
    ops.attr_scalar("width", width);
    ops.attr_scalar("height", height);
}

/// Emits viewport-reset inner `<rect>` attributes (`x="0" y="0" width="100%" height="100%"`).
pub fn emit_viewport_reset_rect_attrs(ops: &mut XmlOpList) {
    ops.attr_s32("x", 0);
    ops.attr_s32("y", 0);
    ops.attr_str("width", "100%");
    ops.attr_str("height", "100%");
}

/// Emits `<ellipse>` attributes matching `SkSVGDevice::drawOval`.
pub fn emit_oval_attrs(ops: &mut XmlOpList, cx: f32, cy: f32, rx: f32, ry: f32) {
    ops.attr_scalar("cx", cx);
    ops.attr_scalar("cy", cy);
    ops.attr_scalar("rx", rx);
    ops.attr_scalar("ry", ry);
}

/// Composite stage kind for SVG color filter blend mode mapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FilterCompositeKind {
    None,
    Composite {
        op: &'static str,
        swap_inputs: bool,
        coeffs: Option<[f32; 4]>,
    },
    Blend {
        mode: &'static str,
    },
}

/// Specification for mapping an `SkBlendMode` into SVG `<filter>` primitives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendModeFilterSpec {
    pub kind: FilterCompositeKind,
    pub needs_alpha_mask: bool,
}

/// Exact port of `gBlendModeInfoMap` and `needs_alpha_mask` in
/// `SkSVGDevice::AutoElement::addColorFilterResources`.
pub const fn lookup_color_filter_blend_mode(blend_mode: u32) -> Option<BlendModeFilterSpec> {
    // Porter-Duff modes whose SkBlendMode_AsCoeff srcCoeff is kDA or kZero do NOT need an
    // alpha-mask stage: kSrcIn (kDA), kDstIn (kZero), kDstOut (kZero), kSrcATop (kDA),
    // kModulate (kZero). All other supported modes need the SourceAlpha mask stage.
    match blend_mode {
        BLEND_MODE_SRC => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::None,
            needs_alpha_mask: true,
        }),
        BLEND_MODE_SRC_OVER => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "over",
                swap_inputs: false,
                coeffs: None,
            },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_SRC_IN => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "in",
                swap_inputs: false,
                coeffs: None,
            },
            needs_alpha_mask: false,
        }),
        BLEND_MODE_SRC_OUT => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "out",
                swap_inputs: false,
                coeffs: None,
            },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_SRC_ATOP => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "atop",
                swap_inputs: false,
                coeffs: None,
            },
            needs_alpha_mask: false,
        }),
        BLEND_MODE_DST_OVER => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "over",
                swap_inputs: true,
                coeffs: None,
            },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_DST_IN => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "in",
                swap_inputs: true,
                coeffs: None,
            },
            needs_alpha_mask: false,
        }),
        BLEND_MODE_DST_OUT => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "out",
                swap_inputs: true,
                coeffs: None,
            },
            needs_alpha_mask: false,
        }),
        BLEND_MODE_DST_ATOP => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "atop",
                swap_inputs: true,
                coeffs: None,
            },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_XOR => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "xor",
                swap_inputs: false,
                coeffs: None,
            },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_PLUS => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "arithmetic",
                swap_inputs: false,
                coeffs: Some([0.0, 1.0, 1.0, 0.0]),
            },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_MODULATE => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Composite {
                op: "arithmetic",
                swap_inputs: false,
                coeffs: Some([1.0, 0.0, 0.0, 0.0]),
            },
            needs_alpha_mask: false,
        }),
        BLEND_MODE_MULTIPLY => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "multiply" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_SCREEN => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "screen" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_DARKEN => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "darken" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_LIGHTEN => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "lighten" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_OVERLAY => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "overlay" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_COLOR_DODGE => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend {
                mode: "color-dodge",
            },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_COLOR_BURN => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "color-burn" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_HARD_LIGHT => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "hard-light" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_SOFT_LIGHT => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "soft-light" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_DIFFERENCE => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "difference" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_EXCLUSION => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "exclusion" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_HUE => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "hue" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_SATURATION => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "saturation" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_COLOR => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "color" },
            needs_alpha_mask: true,
        }),
        BLEND_MODE_LUMINOSITY => Some(BlendModeFilterSpec {
            kind: FilterCompositeKind::Blend { mode: "luminosity" },
            needs_alpha_mask: true,
        }),
        _ => None,
    }
}

/// Emits `<filter>` elements matching `SkSVGDevice::AutoElement::addColorFilterResources`.
/// Returns `Some("url(#cfilter_N)")` on success or `None` if `blend_mode` is unsupported.
pub fn emit_color_filter_ops(
    ops: &mut XmlOpList,
    bucket: &mut ResourceBucket,
    filter_color: u32,
    blend_mode: u32,
) -> Option<String> {
    let spec = lookup_color_filter_blend_mode(blend_mode)?;
    let filter_id = bucket.add_color_filter();

    ops.start_element("filter");
    ops.attr_str("id", &filter_id);
    ops.attr_str("x", "0%");
    ops.attr_str("y", "0%");
    ops.attr_str("width", "100%");
    ops.attr_str("height", "100%");

    // 1. feFlood
    ops.start_element("feFlood");
    ops.attr_str("flood-color", svg_color(filter_color));
    ops.attr_scalar("flood-opacity", svg_opacity(filter_color));
    ops.attr_str("result", "flood");
    ops.end_element();

    // 2. optional compositing stage
    match spec.kind {
        FilterCompositeKind::Composite {
            op,
            swap_inputs,
            coeffs,
        } => {
            ops.start_element("feComposite");
            ops.attr_str("operator", op);
            if let Some([k1, k2, k3, k4]) = coeffs {
                ops.attr_scalar("k1", k1);
                ops.attr_scalar("k2", k2);
                ops.attr_scalar("k3", k3);
                ops.attr_scalar("k4", k4);
            }
            ops.attr_str("in", if swap_inputs { "SourceGraphic" } else { "flood" });
            ops.attr_str("in2", if swap_inputs { "flood" } else { "SourceGraphic" });
            ops.end_element();
        }
        FilterCompositeKind::Blend { mode } => {
            ops.start_element("feBlend");
            ops.attr_str("mode", mode);
            ops.attr_str("in", "flood");
            ops.attr_str("in2", "SourceGraphic");
            ops.end_element();
        }
        FilterCompositeKind::None => {}
    }

    // 3. optional SourceAlpha mask stage
    if spec.needs_alpha_mask {
        ops.start_element("feComposite");
        ops.attr_str("in2", "SourceAlpha");
        ops.attr_str("operator", "in");
        ops.end_element();
    }

    ops.end_element();

    Some(format_url_ref(&filter_id))
}

/// Supported SVG gradient kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GradientKind {
    Linear = 0,
    Radial = 1,
    Conical = 2,
}

impl GradientKind {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Linear),
            1 => Some(Self::Radial),
            2 => Some(Self::Conical),
            _ => None,
        }
    }
}

/// Single gradient stop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub color: u32,
    pub offset: f32,
}

/// Parameters for `emit_gradient_def_ops`.
#[derive(Debug, Clone, PartialEq)]
pub struct GradientDesc<'a> {
    pub kind: GradientKind,
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub r0: f32,
    pub r1: f32,
    pub local_matrix: MatrixDesc,
    pub stops: &'a [GradientStop],
}

/// Emits `<linearGradient>` / `<radialGradient>` matching `SkSVGDevice::AutoElement::addGradientDef`.
/// Returns `"url(#gradient_N)"`.
pub fn emit_gradient_def_ops(
    ops: &mut XmlOpList,
    bucket: &mut ResourceBucket,
    desc: &GradientDesc<'_>,
) -> String {
    let id = bucket.add_gradient();
    let elem_name = match desc.kind {
        GradientKind::Linear => "linearGradient",
        GradientKind::Radial | GradientKind::Conical => "radialGradient",
    };

    ops.start_element(elem_name);
    ops.attr_str("id", &id);
    ops.attr_str("gradientUnits", "userSpaceOnUse");

    match desc.kind {
        GradientKind::Linear => {
            ops.attr_scalar("x1", desc.p0[0]);
            ops.attr_scalar("y1", desc.p0[1]);
            ops.attr_scalar("x2", desc.p1[0]);
            ops.attr_scalar("y2", desc.p1[1]);
        }
        GradientKind::Conical => {
            ops.attr_scalar("fx", desc.p1[0]);
            ops.attr_scalar("fy", desc.p1[1]);
            ops.attr_scalar("fr", desc.r1);
            ops.attr_scalar("cx", desc.p0[0]);
            ops.attr_scalar("cy", desc.p0[1]);
            ops.attr_scalar("r", desc.r0);
        }
        GradientKind::Radial => {
            ops.attr_scalar("cx", desc.p0[0]);
            ops.attr_scalar("cy", desc.p0[1]);
            ops.attr_scalar("r", desc.r0);
        }
    }

    if !desc.local_matrix.is_identity() {
        ops.attr_str(
            "gradientTransform",
            svg_transform(
                desc.local_matrix.type_mask,
                desc.local_matrix.sx,
                desc.local_matrix.ky,
                desc.local_matrix.kx,
                desc.local_matrix.sy,
                desc.local_matrix.tx,
                desc.local_matrix.ty,
            ),
        );
    }

    for stop in desc.stops {
        let color_str = svg_color(stop.color);
        ops.start_element("stop");
        ops.attr_scalar("offset", stop.offset);
        ops.attr_str("stop-color", color_str);
        if ((stop.color >> 24) & 0xff) != 0xff {
            ops.attr_scalar("stop-opacity", svg_opacity(stop.color));
        }
        ops.end_element();
    }

    ops.end_element();

    format_url_ref(&id)
}

/// Emits `<pattern>` + `<image>` matching `SkSVGDevice::AutoElement::addImageShaderResources`.
/// Returns `"url(#pattern_N)"`.
pub fn emit_image_pattern_ops(
    ops: &mut XmlOpList,
    bucket: &mut ResourceBucket,
    image_width: i32,
    image_height: i32,
    tile_x: u32,
    tile_y: u32,
    data_uri: &str,
) -> String {
    let pattern_id = bucket.add_pattern();
    ops.start_element("pattern");
    ops.attr_str("id", &pattern_id);
    ops.attr_str("patternUnits", "userSpaceOnUse");
    ops.attr_str("patternContentUnits", "userSpaceOnUse");

    if tile_x == TILE_MODE_REPEAT {
        ops.attr_scalar("width", image_width as f32);
    } else {
        ops.attr_str("width", "100%");
    }

    if tile_y == TILE_MODE_REPEAT {
        ops.attr_scalar("height", image_height as f32);
    } else {
        ops.attr_str("height", "100%");
    }

    ops.attr_s32("x", 0);
    ops.attr_s32("y", 0);

    let image_id = bucket.add_image();
    ops.start_element("image");
    ops.attr_str("id", &image_id);
    ops.attr_s32("x", 0);
    ops.attr_s32("y", 0);
    ops.attr_s32("width", image_width);
    ops.attr_s32("height", image_height);
    ops.attr_str("xlink:href", data_uri);
    ops.end_element();

    ops.end_element();

    format_url_ref(&pattern_id)
}

/// Emits `<defs><image .../></defs>` matching `SkSVGDevice::drawBitmapCommon`.
/// Returns `"#img_N"` for the subsequent `<use xlink:href="..."/>`.
pub fn emit_bitmap_def_ops(
    ops: &mut XmlOpList,
    bucket: &mut ResourceBucket,
    width: i32,
    height: i32,
    png_bytes: &[u8],
) -> String {
    let data_uri = encode_data_uri(png_bytes, false);
    let image_id = bucket.add_image();

    ops.start_element("defs");
    ops.start_element("image");
    ops.attr_str("id", &image_id);
    ops.attr_s32("width", width);
    ops.attr_s32("height", height);
    ops.attr_str("xlink:href", data_uri);
    ops.end_element();
    ops.end_element();

    format_hash_ref(&image_id)
}

/// Emits `<a xlink:href="..."><rect fill-opacity="0.0" .../></a>` matching
/// `SkSVGDevice::drawAnnotation`.
pub fn emit_annotation_ops(
    ops: &mut XmlOpList,
    url: &str,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    ops.start_element("a");
    ops.attr_str("xlink:href", url);
    ops.start_element("rect");
    ops.attr_str("fill-opacity", "0.0");
    emit_rect_attrs(ops, x, y, width, height);
    ops.end_element();
    ops.end_element();
}

const FONT_WEIGHTS: [&str; 10] = [
    "100", "200", "300", "normal", "400", "500", "600", "bold", "800", "900",
];

const FONT_STRETCHES: [&str; 9] = [
    "ultra-condensed",
    "extra-condensed",
    "condensed",
    "semi-condensed",
    "normal",
    "semi-expanded",
    "expanded",
    "extra-expanded",
    "ultra-expanded",
];

/// Emits `<text>` font attributes matching `SkSVGDevice::AutoElement::addTextAttributes`.
pub fn emit_text_font_attrs(
    ops: &mut XmlOpList,
    font_size: f32,
    weight: i32,
    width: i32,
    slant: u32,
    families: &[&str],
) {
    ops.attr_scalar("font-size", font_size);

    if slant == FONT_SLANT_ITALIC {
        ops.attr_str("font-style", "italic");
    } else if slant == FONT_SLANT_OBLIQUE {
        ops.attr_str("font-style", "oblique");
    }

    let weight_index = (weight.clamp(100, 900) - 50) / 100;
    if weight_index != 3 {
        if let Some(&w) = FONT_WEIGHTS.get(weight_index as usize) {
            ops.attr_str("font-weight", w);
        }
    }

    let stretch_index = width - 1;
    if stretch_index != 4 && stretch_index >= 0 {
        if let Some(&s) = FONT_STRETCHES.get(stretch_index as usize) {
            ops.attr_str("font-stretch", s);
        }
    }

    let mut seen: HashSet<&str> = HashSet::new();
    let mut family_name = String::new();
    for &fam in families {
        if seen.insert(fam) {
            if !family_name.is_empty() {
                family_name.push_str(", ");
            }
            family_name.push_str(fam);
        }
    }
    if !family_name.is_empty() {
        ops.attr_str("font-family", family_name);
    }
}
