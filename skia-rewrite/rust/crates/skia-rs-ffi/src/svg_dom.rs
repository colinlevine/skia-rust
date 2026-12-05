//! C++/Rust FFI bindings for `skia-rs-svg-dom` (`P5.14`: `modules/svg/src/` + `utils/SvgTool.cpp`).

use std::ffi::c_void;
use std::slice;

use skia_rs_svg_dom::{
    dom::{
        extract_data_uri_base64, format_opentype_color_id, format_opentype_glyph_id,
        lookup_legacy_attr, lookup_tag,
    },
    length::{
        compute_viewbox_matrix, resolve_image_dst_rect, resolve_obb_rect,
        resolve_svg_intrinsic_size, resolve_svg_viewport, LengthContext, ObbTransform,
    },
    paint::{
        decide_opacity_action, mask_needs_srgb_to_linear, resolve_dash_effect,
        resolve_gradient_local_matrix, resolve_linear_gradient_points, resolve_paint_alpha,
        resolve_pattern_tile, resolve_radial_gradient, resolve_stop_color4f, resolve_stop_offset,
        should_render_node, OpacityAction,
    },
    parser::{parse_style_attributes, AttributeParser},
    shapes::{
        image_should_prepare, resolve_circle, resolve_clip_matrix, resolve_ellipse, resolve_line,
        resolve_optional_radii, resolve_rect, resolve_use_obb, use_prepare_translation,
    },
    text::{
        apply_local_pos_attrs, compute_alignment_factor, compute_glyph_xform_linear,
        compute_glyph_xform_on_path, compute_text_path_glyph_offset, filter_xml_space_char,
        find_contour_at_offset, is_allowed_text_child_tag, resolve_font_slant, resolve_font_weight,
        resolve_text_path_start_offset, PosAttrs, PositionAdjustment,
    },
    tool::validate_svg_tool_args,
    types::{
        Colorspace, Display, FontStyle, FontWeight, Length, LengthType, LengthUnit, Matrix3,
        ObjectBoundingBoxUnits, Point, PreserveAspectRatio, PreserveAspectRatioAlign,
        PreserveAspectRatioScale, RSXform, Rect, Size, Tag, TextAnchor, Visibility, XmlSpace,
    },
};

// ============================================================================
// C-ABI structs & callbacks
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgLength {
    pub value: f32,
    pub unit: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgOptLength {
    pub has: bool,
    pub value: f32,
    pub unit: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgPoint {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgSize {
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSvgMatrix3 {
    pub m: [f32; 9],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgRSXform {
    pub scos: f32,
    pub ssin: f32,
    pub tx: f32,
    pub ty: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSvgPreserveAspectRatio {
    pub align: u8,
    pub scale: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgObbTransform {
    pub offset_x: f32,
    pub offset_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgPosAttrs {
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub rotate: f32,
    pub implicit_rotate: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgPosAdjust {
    pub offset_x: f32,
    pub offset_y: f32,
    pub rotation_rad: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSvgViewportResult {
    pub should_render: bool,
    pub content_matrix: SkiaRsSvgMatrix3,
    pub new_viewport: SkiaRsSvgSize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgRectResult {
    pub rect: SkiaRsSvgRect,
    pub rx: f32,
    pub ry: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgCircleResult {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgLineResult {
    pub p0: SkiaRsSvgPoint,
    pub p1: SkiaRsSvgPoint,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgRadialResult {
    pub center: SkiaRsSvgPoint,
    pub focal: SkiaRsSvgPoint,
    pub radius: f32,
    pub use_solid: bool,
    pub use_conical: bool,
}

pub type SkiaRsSvgBytesCb = unsafe extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);
pub type SkiaRsSvgStylePairCb = unsafe extern "C" fn(
    ctx: *mut c_void,
    name: *const u8,
    name_len: usize,
    val: *const u8,
    val_len: usize,
);
pub type SkiaRsSvgPointCb = unsafe extern "C" fn(ctx: *mut c_void, x: f32, y: f32);
pub type SkiaRsSvgLengthCb = unsafe extern "C" fn(ctx: *mut c_void, value: f32, unit: u8);
pub type SkiaRsSvgFloatCb = unsafe extern "C" fn(ctx: *mut c_void, value: f32);

impl From<Length> for SkiaRsSvgLength {
    fn from(l: Length) -> Self { Self { value: l.value, unit: l.unit as u8 } }
}
impl From<SkiaRsSvgLength> for Length {
    fn from(l: SkiaRsSvgLength) -> Self { Self::new(l.value, LengthUnit::from_u8(l.unit)) }
}
impl SkiaRsSvgOptLength {
    fn into_opt(self) -> Option<Length> {
        self.has.then(|| Length::new(self.value, LengthUnit::from_u8(self.unit)))
    }
}
impl From<Point> for SkiaRsSvgPoint {
    fn from(p: Point) -> Self { Self { x: p.x, y: p.y } }
}
impl From<SkiaRsSvgPoint> for Point {
    fn from(p: SkiaRsSvgPoint) -> Self { Self::new(p.x, p.y) }
}
impl From<Size> for SkiaRsSvgSize {
    fn from(s: Size) -> Self { Self { width: s.width, height: s.height } }
}
impl From<SkiaRsSvgSize> for Size {
    fn from(s: SkiaRsSvgSize) -> Self { Self::new(s.width, s.height) }
}
impl From<Rect> for SkiaRsSvgRect {
    fn from(r: Rect) -> Self {
        Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}
impl From<SkiaRsSvgRect> for Rect {
    fn from(r: SkiaRsSvgRect) -> Self { Self::from_ltrb(r.left, r.top, r.right, r.bottom) }
}
impl From<Matrix3> for SkiaRsSvgMatrix3 {
    fn from(m: Matrix3) -> Self { Self { m: m.m } }
}
impl From<SkiaRsSvgMatrix3> for Matrix3 {
    fn from(m: SkiaRsSvgMatrix3) -> Self { Self { m: m.m } }
}
impl From<RSXform> for SkiaRsSvgRSXform {
    fn from(x: RSXform) -> Self { Self { scos: x.scos, ssin: x.ssin, tx: x.tx, ty: x.ty } }
}
impl From<PreserveAspectRatio> for SkiaRsSvgPreserveAspectRatio {
    fn from(p: PreserveAspectRatio) -> Self { Self { align: p.align as u8, scale: p.scale as u8 } }
}
impl From<SkiaRsSvgPreserveAspectRatio> for PreserveAspectRatio {
    fn from(p: SkiaRsSvgPreserveAspectRatio) -> Self {
        Self {
            align: PreserveAspectRatioAlign::from_u8(p.align),
            scale: PreserveAspectRatioScale::from_u8(p.scale),
        }
    }
}
impl From<SkiaRsSvgObbTransform> for ObbTransform {
    fn from(o: SkiaRsSvgObbTransform) -> Self {
        Self { offset_x: o.offset_x, offset_y: o.offset_y, scale_x: o.scale_x, scale_y: o.scale_y }
    }
}
impl From<PosAttrs> for SkiaRsSvgPosAttrs {
    fn from(a: PosAttrs) -> Self {
        Self {
            x: a.x, y: a.y, dx: a.dx, dy: a.dy, rotate: a.rotate,
            implicit_rotate: u8::from(a.implicit_rotate),
        }
    }
}
impl From<SkiaRsSvgPosAttrs> for PosAttrs {
    fn from(a: SkiaRsSvgPosAttrs) -> Self {
        Self {
            x: a.x, y: a.y, dx: a.dx, dy: a.dy, rotate: a.rotate,
            implicit_rotate: a.implicit_rotate != 0,
        }
    }
}
impl From<SkiaRsSvgPosAdjust> for PositionAdjustment {
    fn from(a: SkiaRsSvgPosAdjust) -> Self {
        Self { offset_x: a.offset_x, offset_y: a.offset_y, rotation_rad: a.rotation_rad }
    }
}

#[inline]
unsafe fn raw_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 { &[] } else { slice::from_raw_parts(ptr, len) }
}

#[inline]
unsafe fn write_out<T>(dst: *mut T, val: T) {
    if !dst.is_null() {
        *dst = val;
    }
}

#[inline]
unsafe fn finish_parse<T>(
    p: &AttributeParser<'_>,
    res: Option<T>,
    out_val: *mut T,
    out_consumed: *mut usize,
) -> bool {
    write_out(out_consumed, p.pos());
    if let Some(v) = res {
        write_out(out_val, v);
        true
    } else {
        false
    }
}

// ============================================================================
// AttributeParser unified FFI (`SkSVGAttributeParser.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_match_string_token(
    input: *const u8,
    len: usize,
    token: *const u8,
    token_len: usize,
    out_consumed: *mut usize,
) -> bool {
    let p = AttributeParser::new(raw_slice(input, len));
    if let Some(pos) = p.match_string_token(raw_slice(token, token_len)) {
        write_out(out_consumed, pos);
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_match_hex_token(
    input: *const u8,
    len: usize,
    out_consumed: *mut usize,
) -> bool {
    let p = AttributeParser::new(raw_slice(input, len));
    match p.match_hex_token() {
        Some(pos) => {
            write_out(out_consumed, pos);
            true
        }
        None => {
            write_out(out_consumed, 0);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_expected_string_token(
    input: *const u8,
    len: usize,
    expected: *const u8,
    expected_len: usize,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let ok = p.parse_expected_string_token(raw_slice(expected, expected_len));
    write_out(out_consumed, p.pos());
    ok
}

/// `kind`: 0=ws, 1=sep, 2=comma_wsp.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_token_bool(
    kind: u8,
    input: *const u8,
    len: usize,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let ok = match kind {
        0 => p.parse_ws_token(),
        1 => p.parse_sep_token(),
        2 => p.parse_comma_wsp_token(),
        _ => false,
    };
    write_out(out_consumed, p.pos());
    ok
}

/// `kind`: 0=scalar_token, 1=number.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_f32(
    kind: u8,
    input: *const u8,
    len: usize,
    out_val: *mut f32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = match kind {
        0 => p.parse_scalar_token(),
        1 => p.parse_number(),
        _ => None,
    };
    finish_parse(&p, res, out_val, out_consumed)
}

/// `kind`: 0=int32_token, 1=escape, 2=color_comp_integral, 3=color_comp_fractional,
/// 4=color_comp_scalar, 5=color_comp, 6=integer.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_i32(
    kind: u8,
    input: *const u8,
    len: usize,
    out_val: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = match kind {
        0 => p.parse_int32_token(),
        1 => p.parse_escape().map(|c| c as i32),
        2 => p.parse_color_component_integral_token(),
        3 => p.parse_color_component_fractional_token(),
        4 => p.parse_color_component_scalar_token(),
        5 => p.parse_color_component_token(),
        6 => p.parse_integer(),
        _ => None,
    };
    finish_parse(&p, res, out_val, out_consumed)
}

/// `kind`: 0=named_color, 1=hex_color, 2=rgb_color, 3=rgba_color, 4=color_token, 5=color_type.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_color_u32(
    kind: u8,
    input: *const u8,
    len: usize,
    out_color: *mut u32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = match kind {
        0 => p.parse_named_color_token(),
        1 => p.parse_hex_color_token(),
        2 => p.parse_rgb_color_token(),
        3 => p.parse_rgba_color_token(),
        4 => p.parse_color_token(),
        5 => p.parse_color_type(),
        _ => None,
    };
    finish_parse(&p, res, out_color, out_consumed)
}

/// `kind`: 0=length_unit, 1=line_cap, 2=line_join, 3=obb_units, 4=fill_rule, 5=visibility,
/// 6=font_style, 7=font_weight, 8=text_anchor, 9=colorspace, 10=display, 11=spread_method,
/// 12=xml_space.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_enum(
    kind: u8,
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = match kind {
        0 => p.parse_length_unit_token().map(|v| v as u8),
        1 => p.parse_line_cap().map(|v| v as u8),
        2 => p.parse_line_join().map(|v| v as u8),
        3 => p.parse_obb_units().map(|v| v as u8),
        4 => p.parse_fill_rule().map(|v| v as u8),
        5 => p.parse_visibility().map(|v| v as u8),
        6 => p.parse_font_style().map(|v| v as u8),
        7 => p.parse_font_weight().map(|v| v as u8),
        8 => p.parse_text_anchor().map(|v| v as u8),
        9 => p.parse_colorspace().map(|v| v as u8),
        10 => p.parse_display().map(|v| v as u8),
        11 => p.parse_spread_method().map(|v| v as u8),
        12 => p.parse_xml_space().map(|v| v as u8),
        _ => None,
    };
    finish_parse(&p, res, out_val, out_consumed)
}

/// `kind`: 0=matrix, 1=translate, 2=scale, 3=rotate, 4=skewX, 5=skewY, 6=transform.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_matrix(
    kind: u8,
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = match kind {
        0 => p.parse_matrix_token(),
        1 => p.parse_translate_token(),
        2 => p.parse_scale_token(),
        3 => p.parse_rotate_token(),
        4 => p.parse_skew_x_token(),
        5 => p.parse_skew_y_token(),
        6 => p.parse_transform(),
        _ => None,
    }
    .map(SkiaRsSvgMatrix3::from);
    finish_parse(&p, res, out_mat, out_consumed)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_ident_token(
    input: *const u8,
    len: usize,
    cb: Option<SkiaRsSvgBytesCb>,
    cb_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_ident_token();
    write_out(out_consumed, p.pos());
    if let Some(ident) = res {
        if let Some(f) = cb {
            f(cb_ctx, ident.as_ptr(), ident.len());
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_svg_color(
    inner: bool,
    input: *const u8,
    len: usize,
    out_kind: *mut u8,
    out_color: *mut u32,
    var_cb: Option<SkiaRsSvgBytesCb>,
    var_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = if inner { p.parse_svg_color_inner(Vec::new()) } else { p.parse_svg_color() };
    write_out(out_consumed, p.pos());
    if let Some(c) = res {
        write_out(out_kind, c.kind as u8);
        write_out(out_color, c.color);
        if let Some(f) = var_cb {
            for v in &c.vars {
                f(var_ctx, v.as_ptr(), v.len());
            }
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_iri(
    input: *const u8,
    len: usize,
    out_kind: *mut u8,
    str_cb: Option<SkiaRsSvgBytesCb>,
    str_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_iri();
    write_out(out_consumed, p.pos());
    if let Some(iri) = res {
        write_out(out_kind, iri.kind as u8);
        if let Some(f) = str_cb {
            f(str_ctx, iri.iri.as_ptr(), iri.iri.len());
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_func_iri(
    token_only: bool,
    input: *const u8,
    len: usize,
    out_func_kind: *mut u8,
    out_iri_kind: *mut u8,
    str_cb: Option<SkiaRsSvgBytesCb>,
    str_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = if token_only { p.parse_func_iri_token() } else { p.parse_func_iri() };
    write_out(out_consumed, p.pos());
    if let Some(firi) = res {
        write_out(out_func_kind, firi.kind as u8);
        if let Some(iri) = firi.iri {
            write_out(out_iri_kind, iri.kind as u8);
            if let Some(f) = str_cb {
                f(str_ctx, iri.iri.as_ptr(), iri.iri.len());
            }
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_length(
    input: *const u8,
    len: usize,
    out_len: *mut SkiaRsSvgLength,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_length().map(SkiaRsSvgLength::from);
    finish_parse(&p, res, out_len, out_consumed)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_view_box(
    input: *const u8,
    len: usize,
    out_rect: *mut SkiaRsSvgRect,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_view_box().map(SkiaRsSvgRect::from);
    finish_parse(&p, res, out_rect, out_consumed)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_paint(
    input: *const u8,
    len: usize,
    out_paint_kind: *mut u8,
    out_color_kind: *mut u8,
    out_color: *mut u32,
    out_iri_kind: *mut u8,
    iri_cb: Option<SkiaRsSvgBytesCb>,
    iri_ctx: *mut c_void,
    var_cb: Option<SkiaRsSvgBytesCb>,
    var_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_paint();
    write_out(out_consumed, p.pos());
    if let Some(paint) = res {
        write_out(out_paint_kind, paint.kind as u8);
        write_out(out_color_kind, paint.color.kind as u8);
        write_out(out_color, paint.color.color);
        if let Some(iri) = paint.iri {
            write_out(out_iri_kind, iri.kind as u8);
            if let Some(f) = iri_cb {
                f(iri_ctx, iri.iri.as_ptr(), iri.iri.len());
            }
        }
        if let Some(f) = var_cb {
            for v in &paint.color.vars {
                f(var_ctx, v.as_ptr(), v.len());
            }
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_points(
    input: *const u8,
    len: usize,
    cb: Option<SkiaRsSvgPointCb>,
    cb_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_points();
    write_out(out_consumed, p.pos());
    if let Some(pts) = res {
        if let Some(f) = cb {
            for pt in &pts {
                f(cb_ctx, pt.x, pt.y);
            }
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_dash_array(
    input: *const u8,
    len: usize,
    out_kind: *mut u8,
    cb: Option<SkiaRsSvgLengthCb>,
    cb_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_dash_array();
    write_out(out_consumed, p.pos());
    if let Some(da) = res {
        write_out(out_kind, da.kind as u8);
        if let Some(f) = cb {
            for d in &da.dashes {
                f(cb_ctx, d.value, d.unit as u8);
            }
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_font_family(
    input: *const u8,
    len: usize,
    out_kind: *mut u8,
    cb: Option<SkiaRsSvgBytesCb>,
    cb_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_font_family();
    write_out(out_consumed, p.pos());
    if let Some(ff) = res {
        write_out(out_kind, ff.kind as u8);
        if let Some(f) = cb {
            f(cb_ctx, ff.family.as_ptr(), ff.family.len());
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_font_size(
    input: *const u8,
    len: usize,
    out_kind: *mut u8,
    out_len: *mut SkiaRsSvgLength,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_font_size();
    write_out(out_consumed, p.pos());
    if let Some(fs) = res {
        write_out(out_kind, fs.kind as u8);
        write_out(out_len, fs.size.into());
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_preserve_aspect_ratio(
    input: *const u8,
    len: usize,
    in_out_par: *mut SkiaRsSvgPreserveAspectRatio,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let initial = if in_out_par.is_null() {
        PreserveAspectRatio::default()
    } else {
        (*in_out_par).into()
    };
    let res = p.parse_preserve_aspect_ratio(initial).map(SkiaRsSvgPreserveAspectRatio::from);
    finish_parse(&p, res, in_out_par, out_consumed)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_length_list(
    input: *const u8,
    len: usize,
    cb: Option<SkiaRsSvgLengthCb>,
    cb_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_length_list();
    write_out(out_consumed, p.pos());
    if let Some(vals) = res {
        if let Some(f) = cb {
            for v in &vals {
                f(cb_ctx, v.value, v.unit as u8);
            }
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_number_list(
    input: *const u8,
    len: usize,
    cb: Option<SkiaRsSvgFloatCb>,
    cb_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let res = p.parse_number_list();
    write_out(out_consumed, p.pos());
    if let Some(vals) = res {
        if let Some(f) = cb {
            for &v in &vals {
                f(cb_ctx, v);
            }
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_style(
    input: *const u8,
    len: usize,
    cb: Option<SkiaRsSvgStylePairCb>,
    cb_ctx: *mut c_void,
) {
    if let Some(f) = cb {
        for (k, v) in parse_style_attributes(raw_slice(input, len)) {
            f(cb_ctx, k.as_ptr(), k.len(), v.as_ptr(), v.len());
        }
    }
}

// ============================================================================
// LengthContext, OBB, ViewBox, `<svg>`, `<image>`, Shapes
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_length(
    viewport: SkiaRsSvgSize,
    dpi: f32,
    length: SkiaRsSvgLength,
    length_type: u8,
) -> f32 {
    LengthContext::new(viewport.into(), dpi).resolve(length.into(), LengthType::from_u8(length_type))
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_rect(
    viewport: SkiaRsSvgSize,
    dpi: f32,
    x: SkiaRsSvgLength,
    y: SkiaRsSvgLength,
    w: SkiaRsSvgLength,
    h: SkiaRsSvgLength,
) -> SkiaRsSvgRect {
    LengthContext::new(viewport.into(), dpi)
        .resolve_rect(x.into(), y.into(), w.into(), h.into())
        .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_obb_rect(
    viewport: SkiaRsSvgSize,
    dpi: f32,
    x: SkiaRsSvgLength,
    y: SkiaRsSvgLength,
    w: SkiaRsSvgLength,
    h: SkiaRsSvgLength,
    units: u8,
    obbt: SkiaRsSvgObbTransform,
) -> SkiaRsSvgRect {
    resolve_obb_rect(
        x.into(), y.into(), w.into(), h.into(),
        ObjectBoundingBoxUnits::from_u8(units),
        LengthContext::new(viewport.into(), dpi),
        obbt.into(),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_compute_viewbox_matrix(
    view_box: SkiaRsSvgRect,
    view_port: SkiaRsSvgRect,
    par: SkiaRsSvgPreserveAspectRatio,
) -> SkiaRsSvgMatrix3 {
    compute_viewbox_matrix(view_box.into(), view_port.into(), par.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_svg_viewport(
    is_inner: bool,
    x: SkiaRsSvgLength,
    y: SkiaRsSvgLength,
    w: SkiaRsSvgLength,
    h: SkiaRsSvgLength,
    has_view_box: bool,
    view_box: SkiaRsSvgRect,
    par: SkiaRsSvgPreserveAspectRatio,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgViewportResult {
    let res = resolve_svg_viewport(
        is_inner, x.into(), y.into(), w.into(), h.into(),
        has_view_box.then(|| view_box.into()), par.into(),
        LengthContext::new(viewport.into(), dpi),
    );
    SkiaRsSvgViewportResult {
        should_render: res.should_render,
        content_matrix: res.content_matrix.into(),
        new_viewport: res.new_viewport.into(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_svg_intrinsic_size(
    w: SkiaRsSvgLength,
    h: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgSize {
    resolve_svg_intrinsic_size(w.into(), h.into(), LengthContext::new(viewport.into(), dpi)).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_image_dst_rect(
    image_bounds: SkiaRsSvgRect,
    view_port: SkiaRsSvgRect,
    par: SkiaRsSvgPreserveAspectRatio,
) -> SkiaRsSvgRect {
    resolve_image_dst_rect(image_bounds.into(), view_port.into(), par.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_optional_radii(
    rx: SkiaRsSvgOptLength,
    ry: SkiaRsSvgOptLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgPoint {
    let (x, y) = resolve_optional_radii(rx.into_opt(), ry.into_opt(), LengthContext::new(viewport.into(), dpi));
    SkiaRsSvgPoint { x, y }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_svg_rect(
    x: SkiaRsSvgLength,
    y: SkiaRsSvgLength,
    w: SkiaRsSvgLength,
    h: SkiaRsSvgLength,
    rx: SkiaRsSvgOptLength,
    ry: SkiaRsSvgOptLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgRectResult {
    let r = resolve_rect(
        x.into(), y.into(), w.into(), h.into(), rx.into_opt(), ry.into_opt(),
        LengthContext::new(viewport.into(), dpi),
    );
    SkiaRsSvgRectResult { rect: r.rect.into(), rx: r.rx, ry: r.ry }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_circle(
    cx: SkiaRsSvgLength,
    cy: SkiaRsSvgLength,
    r: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgCircleResult {
    let c = resolve_circle(cx.into(), cy.into(), r.into(), LengthContext::new(viewport.into(), dpi));
    SkiaRsSvgCircleResult { cx: c.cx, cy: c.cy, r: c.r }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_ellipse(
    cx: SkiaRsSvgLength,
    cy: SkiaRsSvgLength,
    rx: SkiaRsSvgOptLength,
    ry: SkiaRsSvgOptLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgRect {
    resolve_ellipse(cx.into(), cy.into(), rx.into_opt(), ry.into_opt(), LengthContext::new(viewport.into(), dpi)).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_line(
    x1: SkiaRsSvgLength,
    y1: SkiaRsSvgLength,
    x2: SkiaRsSvgLength,
    y2: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgLineResult {
    let (p0, p1) = resolve_line(x1.into(), y1.into(), x2.into(), y2.into(), LengthContext::new(viewport.into(), dpi));
    SkiaRsSvgLineResult { p0: p0.into(), p1: p1.into() }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_clip_matrix(obbt: SkiaRsSvgObbTransform) -> SkiaRsSvgMatrix3 {
    resolve_clip_matrix(obbt.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_image_should_prepare(href_non_empty: bool, w: f32, h: f32) -> bool {
    image_should_prepare(href_non_empty, w, h)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_use_needs_translate(x_val: f32, y_val: f32) -> bool {
    use_prepare_translation(x_val, y_val).is_some()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_use_obb(
    ref_bounds: SkiaRsSvgRect,
    x: SkiaRsSvgLength,
    y: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgRect {
    resolve_use_obb(ref_bounds.into(), x.into(), y.into(), LengthContext::new(viewport.into(), dpi)).into()
}

// ============================================================================
// Paint, Opacity, Dash, Gradients, Mask, Pattern
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_should_render_node(
    visibility: u8,
    has_display: bool,
    display: u8,
) -> bool {
    let vis = match visibility {
        0 => Visibility::Visible,
        1 => Visibility::Hidden,
        2 => Visibility::Collapse,
        _ => Visibility::Inherit,
    };
    let disp = if display == 1 { Display::None } else { Display::Inline };
    should_render_node(vis, has_display, disp)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_decide_opacity_action(
    opacity: f32,
    is_leaf: bool,
    has_fill: bool,
    has_stroke: bool,
    has_filter: bool,
    out_val: *mut f32,
) -> u8 {
    match decide_opacity_action(opacity, is_leaf, has_fill, has_stroke, has_filter) {
        OpacityAction::None => 0,
        OpacityAction::Defer(v) => { write_out(out_val, v); 1 }
        OpacityAction::SaveLayer(v) => { write_out(out_val, v); 2 }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_paint_alpha(
    initial_alpha: f32,
    paint_opacity: f32,
    deferred_paint_opacity: f32,
) -> f32 {
    resolve_paint_alpha(initial_alpha, paint_opacity, deferred_paint_opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_dash_effect(
    dashes: *const SkiaRsSvgLength,
    dash_count: usize,
    dash_offset: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
    cb: Option<SkiaRsSvgFloatCb>,
    cb_ctx: *mut c_void,
    out_phase: *mut f32,
) {
    let len_vec: Vec<Length> = raw_slice(dashes, dash_count).iter().copied().map(Length::from).collect();
    let (intervals, phase) = resolve_dash_effect(&len_vec, dash_offset.into(), LengthContext::new(viewport.into(), dpi));
    if let Some(f) = cb {
        for &v in &intervals {
            f(cb_ctx, v);
        }
    }
    write_out(out_phase, phase);
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_stop_offset(offset: SkiaRsSvgLength) -> f32 {
    resolve_stop_offset(offset.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_stop_color4f(
    argb: u32,
    stop_opacity: f32,
    out_rgba: *mut f32,
) {
    if !out_rgba.is_null() {
        slice::from_raw_parts_mut(out_rgba, 4).copy_from_slice(&resolve_stop_color4f(argb, stop_opacity));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_gradient_local_matrix(
    obbt: SkiaRsSvgObbTransform,
    grad_transform: SkiaRsSvgMatrix3,
) -> SkiaRsSvgMatrix3 {
    resolve_gradient_local_matrix(obbt.into(), grad_transform.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_linear_gradient(
    x1: SkiaRsSvgLength,
    y1: SkiaRsSvgLength,
    x2: SkiaRsSvgLength,
    y2: SkiaRsSvgLength,
    units: u8,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgLineResult {
    let (p0, p1) = resolve_linear_gradient_points(
        x1.into(), y1.into(), x2.into(), y2.into(),
        ObjectBoundingBoxUnits::from_u8(units),
        LengthContext::new(viewport.into(), dpi),
    );
    SkiaRsSvgLineResult { p0: p0.into(), p1: p1.into() }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_radial_gradient(
    cx: SkiaRsSvgLength,
    cy: SkiaRsSvgLength,
    r: SkiaRsSvgLength,
    fx: SkiaRsSvgOptLength,
    fy: SkiaRsSvgOptLength,
    units: u8,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgRadialResult {
    let res = resolve_radial_gradient(
        cx.into(), cy.into(), r.into(), fx.into_opt(), fy.into_opt(),
        ObjectBoundingBoxUnits::from_u8(units),
        LengthContext::new(viewport.into(), dpi),
    );
    SkiaRsSvgRadialResult {
        center: res.center.into(),
        focal: res.focal.into(),
        radius: res.radius,
        use_solid: res.use_solid_last_color,
        use_conical: res.use_conical,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_mask_needs_srgb_to_linear(color_interpolation: u8) -> bool {
    let cs = match color_interpolation {
        1 => Colorspace::SRgb,
        2 => Colorspace::LinearRgb,
        _ => Colorspace::Auto,
    };
    mask_needs_srgb_to_linear(cs)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_pattern_tile(
    x: SkiaRsSvgOptLength,
    y: SkiaRsSvgOptLength,
    w: SkiaRsSvgOptLength,
    h: SkiaRsSvgOptLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgRect {
    resolve_pattern_tile(
        x.into_opt(), y.into_opt(), w.into_opt(), h.into_opt(),
        LengthContext::new(viewport.into(), dpi),
    )
    .into()
}

// ============================================================================
// DOM Tag / Legacy Attr Lookup, OpenType-SVG, Text Layout & SvgTool
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_lookup_tag(
    name: *const u8,
    len: usize,
    out_tag: *mut u8,
) -> bool {
    let Ok(s) = core::str::from_utf8(raw_slice(name, len)) else { return false };
    if let Some(tag) = lookup_tag(s) {
        write_out(out_tag, tag as u8);
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_lookup_legacy_attr(
    name: *const u8,
    len: usize,
    out_attr_id: *mut u8,
    out_kind: *mut u8,
) -> bool {
    let Ok(s) = core::str::from_utf8(raw_slice(name, len)) else { return false };
    if let Some((id, kind)) = lookup_legacy_attr(s) {
        write_out(out_attr_id, id as u8);
        write_out(out_kind, kind as u8);
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_extract_data_uri_base64(
    prefix: *const u8,
    prefix_len: usize,
    uri: *const u8,
    uri_len: usize,
    out_offset: *mut usize,
    out_len: *mut usize,
) -> bool {
    let uri_slice = raw_slice(uri, uri_len);
    if let Some(payload) = extract_data_uri_base64(raw_slice(prefix, prefix_len), uri_slice) {
        write_out(out_offset, uri_slice.len() - payload.len());
        write_out(out_len, payload.len());
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_format_opentype_id(
    is_glyph: bool,
    index: u32,
    cb: Option<SkiaRsSvgBytesCb>,
    cb_ctx: *mut c_void,
) {
    if let Some(f) = cb {
        let s = if is_glyph { format_opentype_glyph_id(index) } else { format_opentype_color_id(index) };
        f(cb_ctx, s.as_ptr(), s.len());
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_font_weight(weight: u8) -> i32 {
    let w = match weight {
        0 => FontWeight::W100, 1 => FontWeight::W200, 2 => FontWeight::W300,
        3 => FontWeight::W400, 4 => FontWeight::W500, 5 => FontWeight::W600,
        6 => FontWeight::W700, 7 => FontWeight::W800, 8 => FontWeight::W900,
        9 => FontWeight::Normal, 10 => FontWeight::Bold,
        11 => FontWeight::Bolder, 12 => FontWeight::Lighter,
        _ => FontWeight::Inherit,
    };
    resolve_font_weight(w)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_font_slant(style: u8) -> i32 {
    let s = match style {
        0 => FontStyle::Normal, 1 => FontStyle::Italic, 2 => FontStyle::Oblique,
        _ => FontStyle::Inherit,
    };
    resolve_font_slant(s)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_compute_alignment_factor(anchor: u8) -> f32 {
    let a = match anchor {
        0 => TextAnchor::Start, 1 => TextAnchor::Middle, 2 => TextAnchor::End,
        _ => TextAnchor::Inherit,
    };
    compute_alignment_factor(a)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_filter_xml_space_char(
    ch: i32,
    xml_space: u8,
    prev_char_space: bool,
) -> i32 {
    let xs = if xml_space == 1 { XmlSpace::Preserve } else { XmlSpace::Default };
    filter_xml_space_char(ch, xs, prev_char_space).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_apply_local_pos_attrs(
    base: SkiaRsSvgPosAttrs,
    local_char_index: usize,
    xs: *const f32, xs_len: usize,
    ys: *const f32, ys_len: usize,
    dxs: *const f32, dxs_len: usize,
    dys: *const f32, dys_len: usize,
    rotates: *const f32, rotates_len: usize,
) -> SkiaRsSvgPosAttrs {
    apply_local_pos_attrs(
        base.into(),
        local_char_index,
        raw_slice(xs, xs_len),
        raw_slice(ys, ys_len),
        raw_slice(dxs, dxs_len),
        raw_slice(dys, dys_len),
        raw_slice(rotates, rotates_len),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_text_path_start_offset(
    offset: SkiaRsSvgLength,
    path_length: f32,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> f32 {
    resolve_text_path_start_offset(offset.into(), path_length, LengthContext::new(viewport.into(), dpi))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_find_contour_at_offset(
    contour_lengths: *const f32,
    contour_count: usize,
    offset: f32,
    out_idx: *mut usize,
    out_local_offset: *mut f32,
) -> bool {
    if let Some((idx, local)) = find_contour_at_offset(raw_slice(contour_lengths, contour_count), offset) {
        write_out(out_idx, idx);
        write_out(out_local_offset, local);
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_compute_glyph_xform_linear(
    chunk_pos: SkiaRsSvgPoint,
    glyph_pos: SkiaRsSvgPoint,
    pos_adjust: SkiaRsSvgPosAdjust,
    chunk_advance: SkiaRsSvgPoint,
    alignment_factor: f32,
) -> SkiaRsSvgRSXform {
    compute_glyph_xform_linear(
        chunk_pos.into(), glyph_pos.into(), pos_adjust.into(), chunk_advance.into(), alignment_factor,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_compute_text_path_glyph_offset(
    chunk_pos: SkiaRsSvgPoint,
    glyph_pos: SkiaRsSvgPoint,
    pos_adjust: SkiaRsSvgPosAdjust,
    chunk_advance: SkiaRsSvgPoint,
    alignment_factor: f32,
    glyph_width: f32,
) -> f32 {
    compute_text_path_glyph_offset(
        chunk_pos.into(), glyph_pos.into(), pos_adjust.into(), chunk_advance.into(),
        alignment_factor, glyph_width,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_compute_glyph_xform_on_path(
    path_matrix: SkiaRsSvgMatrix3,
    glyph_width: f32,
    pos_adjust: SkiaRsSvgPosAdjust,
) -> SkiaRsSvgRSXform {
    compute_glyph_xform_on_path(path_matrix.into(), glyph_width, pos_adjust.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_is_allowed_text_child_tag(tag: u8) -> bool {
    let t = match tag {
        41 => Tag::TextLiteral, 42 => Tag::TextPath, 43 => Tag::TSpan,
        _ => Tag::Rect,
    };
    is_allowed_text_child_tag(t)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_validate_tool_args(
    has_input: bool,
    has_output: bool,
    width: i32,
    height: i32,
) -> u8 {
    validate_svg_tool_args(has_input, has_output, width, height) as u8
}
