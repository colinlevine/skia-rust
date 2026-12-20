//! SVG paint, color filter, gradient, image pattern, font, rect/oval, bitmap, and annotation
//! XML emitters matching `src/svg/SkSVGDevice.cpp` byte-for-byte.

use std::collections::HashSet;

use crate::format::{
    format_svg_color, format_svg_transform, svg_cap, svg_join, svg_opacity, MATRIX_IDENTITY_MASK,
    TILE_MODE_REPEAT,
};
use crate::resource_bucket::{format_hash_ref_buf, format_url_ref_buf, ResourceBucket};
use crate::xml_ops::{XmlEmitter, XmlOpList};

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

#[inline]
fn bytes_as_str(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("")
}

/// Zero-alloc root `<svg>` attributes matching `SkSVGDevice::SkSVGDevice`.
pub fn emit_root_svg_attrs_to<E: XmlEmitter>(out: &mut E, width: i32, height: i32) {
    out.attr_str_safe("xmlns", "http://www.w3.org/2000/svg");
    out.attr_str_safe("xmlns:xlink", "http://www.w3.org/1999/xlink");
    out.attr_s32("width", width);
    out.attr_s32("height", height);
}

/// Emits root `<svg>` attributes matching `SkSVGDevice::SkSVGDevice`.
pub fn emit_root_svg_attrs(ops: &mut XmlOpList, width: i32, height: i32) {
    emit_root_svg_attrs_to(ops, width, height);
}

/// Zero-alloc paint + transform emitter matching `SkSVGDevice::AutoElement::addPaint`.
pub fn emit_paint_and_transform_attrs_to<E: XmlEmitter>(
    out: &mut E,
    paint: &PaintDesc,
    paint_server: &str,
    color_filter: &str,
    matrix: &MatrixDesc,
) {
    emit_paint_attrs_to(out, paint, paint_server, color_filter);
    emit_transform_attr_to(out, matrix);
}

/// Emits paint attributes matching `SkSVGDevice::AutoElement::addPaint` and optional `transform`.
pub fn emit_paint_and_transform_attrs(
    ops: &mut XmlOpList,
    paint: &PaintDesc,
    paint_server: &str,
    color_filter: &str,
    matrix: &MatrixDesc,
) {
    emit_paint_and_transform_attrs_to(ops, paint, paint_server, color_filter, matrix);
}

/// Zero-alloc SVG fill/filter/stroke emitter matching `SkSVGDevice::AutoElement::addPaint`.
pub fn emit_paint_attrs_to<E: XmlEmitter>(
    out: &mut E,
    paint: &PaintDesc,
    paint_server: &str,
    color_filter: &str,
) {
    let alpha = ((paint.color >> 24) & 0xff) as u8;

    if paint.style == PAINT_STYLE_FILL || paint.style == PAINT_STYLE_STROKE_AND_FILL {
        if paint_server != "black" {
            out.attr_str_safe("fill", paint_server);
        }
        if alpha != 0xff {
            out.attr_scalar("fill-opacity", svg_opacity(paint.color));
        }
    } else {
        out.attr_str_safe("fill", "none");
    }

    if !color_filter.is_empty() {
        out.attr_str_safe("filter", color_filter);
    }

    if paint.style == PAINT_STYLE_STROKE || paint.style == PAINT_STYLE_STROKE_AND_FILL {
        out.attr_str_safe("stroke", paint_server);

        let mut stroke_width = paint.stroke_width;
        if stroke_width == 0.0 {
            stroke_width = 1.0;
            out.attr_str_safe("vector-effect", "non-scaling-stroke");
        }
        out.attr_scalar("stroke-width", stroke_width);

        if let Some(cap) = svg_cap(paint.stroke_cap) {
            out.attr_str_safe("stroke-linecap", cap);
        }
        if let Some(join) = svg_join(paint.stroke_join) {
            out.attr_str_safe("stroke-linejoin", join);
        }
        if paint.stroke_join == PAINT_JOIN_MITER {
            out.attr_scalar("stroke-miterlimit", paint.stroke_miter);
        }
        if alpha != 0xff {
            out.attr_scalar("stroke-opacity", svg_opacity(paint.color));
        }
    }
}

/// Emits SVG fill/filter/stroke attributes matching `SkSVGDevice::AutoElement::addPaint`.
pub fn emit_paint_attrs(
    ops: &mut XmlOpList,
    paint: &PaintDesc,
    paint_server: &str,
    color_filter: &str,
) {
    emit_paint_attrs_to(ops, paint, paint_server, color_filter);
}

/// Zero-alloc `transform` attribute emitter if `matrix` is non-identity.
pub fn emit_transform_attr_to<E: XmlEmitter>(out: &mut E, matrix: &MatrixDesc) {
    if !matrix.is_identity() {
        let mut tbuf = [0u8; 192];
        let tlen = format_svg_transform(
            matrix.type_mask,
            matrix.sx,
            matrix.ky,
            matrix.kx,
            matrix.sy,
            matrix.tx,
            matrix.ty,
            &mut tbuf,
        );
        out.attr_str_safe("transform", bytes_as_str(&tbuf[..tlen]));
    }
}

/// Emits `transform` attribute if `matrix` is non-identity.
pub fn emit_transform_attr(ops: &mut XmlOpList, matrix: &MatrixDesc) {
    emit_transform_attr_to(ops, matrix);
}

/// Zero-alloc rect geometry attributes matching `SkSVGDevice::AutoElement::addRectAttributes`.
pub fn emit_rect_attrs_to<E: XmlEmitter>(out: &mut E, x: f32, y: f32, width: f32, height: f32) {
    if x != 0.0 {
        out.attr_scalar("x", x);
    }
    if y != 0.0 {
        out.attr_scalar("y", y);
    }
    out.attr_scalar("width", width);
    out.attr_scalar("height", height);
}

/// Emits rect geometry attributes matching `SkSVGDevice::AutoElement::addRectAttributes`.
pub fn emit_rect_attrs(ops: &mut XmlOpList, x: f32, y: f32, width: f32, height: f32) {
    emit_rect_attrs_to(ops, x, y, width, height);
}

/// Zero-alloc viewport-reset inner `<rect>` attributes (`x="0" y="0" width="100%" height="100%"`).
pub fn emit_viewport_reset_rect_attrs_to<E: XmlEmitter>(out: &mut E) {
    out.attr_s32("x", 0);
    out.attr_s32("y", 0);
    out.attr_str_safe("width", "100%");
    out.attr_str_safe("height", "100%");
}

/// Emits viewport-reset inner `<rect>` attributes (`x="0" y="0" width="100%" height="100%"`).
pub fn emit_viewport_reset_rect_attrs(ops: &mut XmlOpList) {
    emit_viewport_reset_rect_attrs_to(ops);
}

/// Zero-alloc `<ellipse>` attributes matching `SkSVGDevice::drawOval`.
pub fn emit_oval_attrs_to<E: XmlEmitter>(out: &mut E, cx: f32, cy: f32, rx: f32, ry: f32) {
    out.attr_scalar("cx", cx);
    out.attr_scalar("cy", cy);
    out.attr_scalar("rx", rx);
    out.attr_scalar("ry", ry);
}

/// Emits `<ellipse>` attributes matching `SkSVGDevice::drawOval`.
pub fn emit_oval_attrs(ops: &mut XmlOpList, cx: f32, cy: f32, rx: f32, ry: f32) {
    emit_oval_attrs_to(ops, cx, cy, rx, ry);
}

/// Fused single-call emitter for leaf `<rect>` with solid paint (no shader/colorFilter).
pub fn emit_leaf_rect_to<E: XmlEmitter>(
    out: &mut E,
    paint: &PaintDesc,
    matrix: &MatrixDesc,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let mut color_buf = [0u8; 32];
    let clen = format_svg_color(paint.color, &mut color_buf);
    out.start_element("rect");
    emit_paint_and_transform_attrs_to(out, paint, bytes_as_str(&color_buf[..clen]), "", matrix);
    emit_rect_attrs_to(out, x, y, width, height);
    out.end_element();
}

/// Fused single-call emitter for leaf `<ellipse>` with solid paint (no shader/colorFilter).
pub fn emit_leaf_oval_to<E: XmlEmitter>(
    out: &mut E,
    paint: &PaintDesc,
    matrix: &MatrixDesc,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
) {
    let mut color_buf = [0u8; 32];
    let clen = format_svg_color(paint.color, &mut color_buf);
    out.start_element("ellipse");
    emit_paint_and_transform_attrs_to(out, paint, bytes_as_str(&color_buf[..clen]), "", matrix);
    emit_oval_attrs_to(out, cx, cy, rx, ry);
    out.end_element();
}

/// Fused single-call emitter for leaf `<path>` with solid paint (no shader/colorFilter).
pub fn emit_leaf_path_to<E: XmlEmitter>(
    out: &mut E,
    paint: &PaintDesc,
    matrix: &MatrixDesc,
    d: &str,
    is_even_odd: bool,
) {
    let mut color_buf = [0u8; 32];
    let clen = format_svg_color(paint.color, &mut color_buf);
    out.start_element("path");
    emit_paint_and_transform_attrs_to(out, paint, bytes_as_str(&color_buf[..clen]), "", matrix);
    out.attr_str("d", d);
    if is_even_odd {
        out.attr_str_safe("fill-rule", "evenodd");
    }
    out.end_element();
}

/// Safe AVX2 (`32 B/iter`) fused leaf `<path>` emitter directly into `DirectXmlWriter`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn emit_leaf_path_direct_avx2(
    out: &mut crate::xml_ops::DirectXmlWriter,
    paint: &PaintDesc,
    matrix: &MatrixDesc,
    d: &str,
    is_even_odd: bool,
) {
    let mut color_buf = [0u8; 32];
    let clen = format_svg_color(paint.color, &mut color_buf);
    out.start_element("path");
    emit_paint_and_transform_attrs_to(out, paint, bytes_as_str(&color_buf[..clen]), "", matrix);
    out.attr_bytes_avx2(b"d", d.as_bytes());
    if is_even_odd {
        out.attr_str_safe("fill-rule", "evenodd");
    }
    out.end_element();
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

/// Zero-alloc `<filter>` emitter matching `SkSVGDevice::AutoElement::addColorFilterResources`.
/// Writes `"url(#cfilter_N)"` into `out_url` and returns `Some(len)`, or `None` if unsupported.
pub fn emit_color_filter_to<E: XmlEmitter>(
    out: &mut E,
    bucket: &mut ResourceBucket,
    filter_color: u32,
    blend_mode: u32,
    out_url: &mut [u8; 40],
) -> Option<usize> {
    let spec = lookup_color_filter_blend_mode(blend_mode)?;
    let mut id_buf = [0u8; 32];
    let id_len = bucket.next_color_filter_id(&mut id_buf);
    let filter_id = bytes_as_str(&id_buf[..id_len]);

    out.start_element("filter");
    out.attr_str_safe("id", filter_id);
    out.attr_str_safe("x", "0%");
    out.attr_str_safe("y", "0%");
    out.attr_str_safe("width", "100%");
    out.attr_str_safe("height", "100%");

    // 1. feFlood
    let mut color_buf = [0u8; 32];
    let clen = format_svg_color(filter_color, &mut color_buf);
    out.start_element("feFlood");
    out.attr_str_safe("flood-color", bytes_as_str(&color_buf[..clen]));
    out.attr_scalar("flood-opacity", svg_opacity(filter_color));
    out.attr_str_safe("result", "flood");
    out.end_element();

    // 2. optional compositing stage
    match spec.kind {
        FilterCompositeKind::Composite {
            op,
            swap_inputs,
            coeffs,
        } => {
            out.start_element("feComposite");
            out.attr_str_safe("operator", op);
            if let Some([k1, k2, k3, k4]) = coeffs {
                out.attr_scalar("k1", k1);
                out.attr_scalar("k2", k2);
                out.attr_scalar("k3", k3);
                out.attr_scalar("k4", k4);
            }
            out.attr_str_safe("in", if swap_inputs { "SourceGraphic" } else { "flood" });
            out.attr_str_safe("in2", if swap_inputs { "flood" } else { "SourceGraphic" });
            out.end_element();
        }
        FilterCompositeKind::Blend { mode } => {
            out.start_element("feBlend");
            out.attr_str_safe("mode", mode);
            out.attr_str_safe("in", "flood");
            out.attr_str_safe("in2", "SourceGraphic");
            out.end_element();
        }
        FilterCompositeKind::None => {}
    }

    // 3. optional SourceAlpha mask stage
    if spec.needs_alpha_mask {
        out.start_element("feComposite");
        out.attr_str_safe("in2", "SourceAlpha");
        out.attr_str_safe("operator", "in");
        out.end_element();
    }

    out.end_element();

    Some(format_url_ref_buf(&id_buf[..id_len], out_url))
}

/// Emits `<filter>` elements matching `SkSVGDevice::AutoElement::addColorFilterResources`.
/// Returns `Some("url(#cfilter_N)")` on success or `None` if `blend_mode` is unsupported.
pub fn emit_color_filter_ops(
    ops: &mut XmlOpList,
    bucket: &mut ResourceBucket,
    filter_color: u32,
    blend_mode: u32,
) -> Option<String> {
    let mut url_buf = [0u8; 40];
    let n = emit_color_filter_to(ops, bucket, filter_color, blend_mode, &mut url_buf)?;
    Some(String::from_utf8(url_buf[..n].to_vec()).unwrap_or_default())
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

/// Zero-alloc `<linearGradient>` / `<radialGradient>` emitter matching `addGradientDef`.
/// Writes `"url(#gradient_N)"` into `out_url` and returns its byte length.
pub fn emit_gradient_def_to<E: XmlEmitter>(
    out: &mut E,
    bucket: &mut ResourceBucket,
    desc: &GradientDesc<'_>,
    out_url: &mut [u8; 40],
) -> usize {
    let mut id_buf = [0u8; 32];
    let id_len = bucket.next_gradient_id(&mut id_buf);
    let elem_name = match desc.kind {
        GradientKind::Linear => "linearGradient",
        GradientKind::Radial | GradientKind::Conical => "radialGradient",
    };

    out.start_element(elem_name);
    out.attr_str_safe("id", bytes_as_str(&id_buf[..id_len]));
    out.attr_str_safe("gradientUnits", "userSpaceOnUse");

    match desc.kind {
        GradientKind::Linear => {
            out.attr_scalar("x1", desc.p0[0]);
            out.attr_scalar("y1", desc.p0[1]);
            out.attr_scalar("x2", desc.p1[0]);
            out.attr_scalar("y2", desc.p1[1]);
        }
        GradientKind::Conical => {
            out.attr_scalar("fx", desc.p1[0]);
            out.attr_scalar("fy", desc.p1[1]);
            out.attr_scalar("fr", desc.r1);
            out.attr_scalar("cx", desc.p0[0]);
            out.attr_scalar("cy", desc.p0[1]);
            out.attr_scalar("r", desc.r0);
        }
        GradientKind::Radial => {
            out.attr_scalar("cx", desc.p0[0]);
            out.attr_scalar("cy", desc.p0[1]);
            out.attr_scalar("r", desc.r0);
        }
    }

    if !desc.local_matrix.is_identity() {
        let mut tbuf = [0u8; 192];
        let tlen = format_svg_transform(
            desc.local_matrix.type_mask,
            desc.local_matrix.sx,
            desc.local_matrix.ky,
            desc.local_matrix.kx,
            desc.local_matrix.sy,
            desc.local_matrix.tx,
            desc.local_matrix.ty,
            &mut tbuf,
        );
        out.attr_str_safe("gradientTransform", bytes_as_str(&tbuf[..tlen]));
    }

    let mut color_buf = [0u8; 32];
    for stop in desc.stops {
        let clen = format_svg_color(stop.color, &mut color_buf);
        out.start_element("stop");
        out.attr_scalar("offset", stop.offset);
        out.attr_str_safe("stop-color", bytes_as_str(&color_buf[..clen]));
        if ((stop.color >> 24) & 0xff) != 0xff {
            out.attr_scalar("stop-opacity", svg_opacity(stop.color));
        }
        out.end_element();
    }

    out.end_element();

    format_url_ref_buf(&id_buf[..id_len], out_url)
}

/// Emits `<linearGradient>` / `<radialGradient>` matching `SkSVGDevice::AutoElement::addGradientDef`.
/// Returns `"url(#gradient_N)"`.
pub fn emit_gradient_def_ops(
    ops: &mut XmlOpList,
    bucket: &mut ResourceBucket,
    desc: &GradientDesc<'_>,
) -> String {
    let mut url_buf = [0u8; 40];
    let n = emit_gradient_def_to(ops, bucket, desc, &mut url_buf);
    String::from_utf8(url_buf[..n].to_vec()).unwrap_or_default()
}

/// Zero-alloc `<pattern>` + `<image>` emitter streaming raw PNG/JPEG bytes directly as Base64.
/// Writes `"url(#pattern_N)"` into `out_url` and returns its byte length.
pub fn emit_image_pattern_raw_to<E: XmlEmitter>(
    out: &mut E,
    bucket: &mut ResourceBucket,
    image_width: i32,
    image_height: i32,
    tile_x: u32,
    tile_y: u32,
    img_bytes: &[u8],
    is_jpeg: bool,
    out_url: &mut [u8; 40],
) -> usize {
    let mut pat_buf = [0u8; 32];
    let pat_len = bucket.next_pattern_id(&mut pat_buf);
    out.start_element("pattern");
    out.attr_str_safe("id", bytes_as_str(&pat_buf[..pat_len]));
    out.attr_str_safe("patternUnits", "userSpaceOnUse");
    out.attr_str_safe("patternContentUnits", "userSpaceOnUse");

    if tile_x == TILE_MODE_REPEAT {
        out.attr_scalar("width", image_width as f32);
    } else {
        out.attr_str_safe("width", "100%");
    }

    if tile_y == TILE_MODE_REPEAT {
        out.attr_scalar("height", image_height as f32);
    } else {
        out.attr_str_safe("height", "100%");
    }

    out.attr_s32("x", 0);
    out.attr_s32("y", 0);

    let mut img_buf = [0u8; 32];
    let img_len = bucket.next_image_id(&mut img_buf);
    out.start_element("image");
    out.attr_str_safe("id", bytes_as_str(&img_buf[..img_len]));
    out.attr_s32("x", 0);
    out.attr_s32("y", 0);
    out.attr_s32("width", image_width);
    out.attr_s32("height", image_height);
    out.attr_data_uri("xlink:href", img_bytes, is_jpeg);
    out.end_element();

    out.end_element();

    format_url_ref_buf(&pat_buf[..pat_len], out_url)
}

/// Zero-alloc `<pattern>` + `<image>` emitter taking a pre-encoded `data_uri`.
pub fn emit_image_pattern_to<E: XmlEmitter>(
    out: &mut E,
    bucket: &mut ResourceBucket,
    image_width: i32,
    image_height: i32,
    tile_x: u32,
    tile_y: u32,
    data_uri: &str,
    out_url: &mut [u8; 40],
) -> usize {
    let mut pat_buf = [0u8; 32];
    let pat_len = bucket.next_pattern_id(&mut pat_buf);
    out.start_element("pattern");
    out.attr_str_safe("id", bytes_as_str(&pat_buf[..pat_len]));
    out.attr_str_safe("patternUnits", "userSpaceOnUse");
    out.attr_str_safe("patternContentUnits", "userSpaceOnUse");

    if tile_x == TILE_MODE_REPEAT {
        out.attr_scalar("width", image_width as f32);
    } else {
        out.attr_str_safe("width", "100%");
    }

    if tile_y == TILE_MODE_REPEAT {
        out.attr_scalar("height", image_height as f32);
    } else {
        out.attr_str_safe("height", "100%");
    }

    out.attr_s32("x", 0);
    out.attr_s32("y", 0);

    let mut img_buf = [0u8; 32];
    let img_len = bucket.next_image_id(&mut img_buf);
    out.start_element("image");
    out.attr_str_safe("id", bytes_as_str(&img_buf[..img_len]));
    out.attr_s32("x", 0);
    out.attr_s32("y", 0);
    out.attr_s32("width", image_width);
    out.attr_s32("height", image_height);
    out.attr_str("xlink:href", data_uri);
    out.end_element();

    out.end_element();

    format_url_ref_buf(&pat_buf[..pat_len], out_url)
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
    let mut url_buf = [0u8; 40];
    let n = emit_image_pattern_to(
        ops,
        bucket,
        image_width,
        image_height,
        tile_x,
        tile_y,
        data_uri,
        &mut url_buf,
    );
    String::from_utf8(url_buf[..n].to_vec()).unwrap_or_default()
}

/// Zero-alloc `<defs><image .../></defs>` emitter streaming Base64 directly into `out`.
/// Writes `"#img_N"` into `out_href` and returns its byte length.
pub fn emit_bitmap_def_to<E: XmlEmitter>(
    out: &mut E,
    bucket: &mut ResourceBucket,
    width: i32,
    height: i32,
    png_bytes: &[u8],
    out_href: &mut [u8; 40],
) -> usize {
    let mut img_buf = [0u8; 32];
    let img_len = bucket.next_image_id(&mut img_buf);

    out.start_element("defs");
    out.start_element("image");
    out.attr_str_safe("id", bytes_as_str(&img_buf[..img_len]));
    out.attr_s32("width", width);
    out.attr_s32("height", height);
    out.attr_data_uri("xlink:href", png_bytes, false);
    out.end_element();
    out.end_element();

    format_hash_ref_buf(&img_buf[..img_len], out_href)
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
    let mut href_buf = [0u8; 40];
    let n = emit_bitmap_def_to(ops, bucket, width, height, png_bytes, &mut href_buf);
    String::from_utf8(href_buf[..n].to_vec()).unwrap_or_default()
}

/// Zero-alloc `<a xlink:href="..."><rect fill-opacity="0.0" .../></a>` emitter.
pub fn emit_annotation_to<E: XmlEmitter>(
    out: &mut E,
    url: &str,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    out.start_element("a");
    out.attr_str("xlink:href", url);
    out.start_element("rect");
    out.attr_str_safe("fill-opacity", "0.0");
    emit_rect_attrs_to(out, x, y, width, height);
    out.end_element();
    out.end_element();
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
    emit_annotation_to(ops, url, x, y, width, height);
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

/// Zero-alloc `<text>` font attributes matching `SkSVGDevice::AutoElement::addTextAttributes`.
pub fn emit_text_font_attrs_to<E: XmlEmitter>(
    out: &mut E,
    font_size: f32,
    weight: i32,
    width: i32,
    slant: u32,
    families: &[&str],
) {
    out.attr_scalar("font-size", font_size);

    if slant == FONT_SLANT_ITALIC {
        out.attr_str_safe("font-style", "italic");
    } else if slant == FONT_SLANT_OBLIQUE {
        out.attr_str_safe("font-style", "oblique");
    }

    let weight_index = (weight.clamp(100, 900) - 50) / 100;
    if weight_index != 3 {
        if let Some(&w) = FONT_WEIGHTS.get(weight_index as usize) {
            out.attr_str_safe("font-weight", w);
        }
    }

    let stretch_index = width - 1;
    if stretch_index != 4 && stretch_index >= 0 {
        if let Some(&s) = FONT_STRETCHES.get(stretch_index as usize) {
            out.attr_str_safe("font-stretch", s);
        }
    }

    if families.is_empty() {
        return;
    }
    if families.len() == 1 {
        if !families[0].is_empty() {
            out.attr_str("font-family", families[0]);
        }
        return;
    }

    // Fast stack path for small family lists (avoids HashSet + String heap allocations).
    if families.len() <= 16 {
        let mut stack_buf = [0u8; 256];
        let mut len = 0usize;
        let mut overflow = false;
        for (i, &fam) in families.iter().enumerate() {
            if families[..i].contains(&fam) {
                continue;
            }
            let sep_len = if len > 0 { 2 } else { 0 };
            let fb = fam.as_bytes();
            if len + sep_len + fb.len() > stack_buf.len() {
                overflow = true;
                break;
            }
            if sep_len > 0 {
                stack_buf[len] = b',';
                stack_buf[len + 1] = b' ';
                len += 2;
            }
            stack_buf[len..len + fb.len()].copy_from_slice(fb);
            len += fb.len();
        }
        if !overflow {
            if len > 0 {
                out.attr_str("font-family", bytes_as_str(&stack_buf[..len]));
            }
            return;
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
        out.attr_str("font-family", &family_name);
    }
}

/// Emits `<text>` font attributes matching `SkSVGDevice::AutoElement::addTextAttributes`.
pub fn emit_text_font_attrs(
    ops: &mut XmlOpList,
    font_size: f32,
    weight: i32,
    width: i32,
    slant: u32,
    families: &[&str],
) {
    emit_text_font_attrs_to(ops, font_size, weight, width, slant, families);
}
