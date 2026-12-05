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
// C-ABI structs
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgLength {
    pub value: f32,
    pub unit: u8,
}

impl From<Length> for SkiaRsSvgLength {
    #[inline]
    fn from(l: Length) -> Self {
        Self {
            value: l.value,
            unit: l.unit as u8,
        }
    }
}

impl From<SkiaRsSvgLength> for Length {
    #[inline]
    fn from(l: SkiaRsSvgLength) -> Self {
        Self::new(l.value, LengthUnit::from_u8(l.unit))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgPoint {
    pub x: f32,
    pub y: f32,
}

impl From<Point> for SkiaRsSvgPoint {
    #[inline]
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}

impl From<SkiaRsSvgPoint> for Point {
    #[inline]
    fn from(p: SkiaRsSvgPoint) -> Self {
        Self::new(p.x, p.y)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgSize {
    pub width: f32,
    pub height: f32,
}

impl From<Size> for SkiaRsSvgSize {
    #[inline]
    fn from(s: Size) -> Self {
        Self {
            width: s.width,
            height: s.height,
        }
    }
}

impl From<SkiaRsSvgSize> for Size {
    #[inline]
    fn from(s: SkiaRsSvgSize) -> Self {
        Self::new(s.width, s.height)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<Rect> for SkiaRsSvgRect {
    #[inline]
    fn from(r: Rect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<SkiaRsSvgRect> for Rect {
    #[inline]
    fn from(r: SkiaRsSvgRect) -> Self {
        Self::from_ltrb(r.left, r.top, r.right, r.bottom)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSvgMatrix3 {
    pub m: [f32; 9],
}

impl From<Matrix3> for SkiaRsSvgMatrix3 {
    #[inline]
    fn from(m: Matrix3) -> Self {
        Self { m: m.m }
    }
}

impl From<SkiaRsSvgMatrix3> for Matrix3 {
    #[inline]
    fn from(m: SkiaRsSvgMatrix3) -> Self {
        Self { m: m.m }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgRSXform {
    pub scos: f32,
    pub ssin: f32,
    pub tx: f32,
    pub ty: f32,
}

impl From<RSXform> for SkiaRsSvgRSXform {
    #[inline]
    fn from(x: RSXform) -> Self {
        Self {
            scos: x.scos,
            ssin: x.ssin,
            tx: x.tx,
            ty: x.ty,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSvgPreserveAspectRatio {
    pub align: u8,
    pub scale: u8,
}

impl From<PreserveAspectRatio> for SkiaRsSvgPreserveAspectRatio {
    #[inline]
    fn from(p: PreserveAspectRatio) -> Self {
        Self {
            align: p.align as u8,
            scale: p.scale as u8,
        }
    }
}

impl From<SkiaRsSvgPreserveAspectRatio> for PreserveAspectRatio {
    #[inline]
    fn from(p: SkiaRsSvgPreserveAspectRatio) -> Self {
        Self {
            align: PreserveAspectRatioAlign::from_u8(p.align),
            scale: PreserveAspectRatioScale::from_u8(p.scale),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgObbTransform {
    pub offset_x: f32,
    pub offset_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

impl From<ObbTransform> for SkiaRsSvgObbTransform {
    #[inline]
    fn from(o: ObbTransform) -> Self {
        Self {
            offset_x: o.offset_x,
            offset_y: o.offset_y,
            scale_x: o.scale_x,
            scale_y: o.scale_y,
        }
    }
}

impl From<SkiaRsSvgObbTransform> for ObbTransform {
    #[inline]
    fn from(o: SkiaRsSvgObbTransform) -> Self {
        Self {
            offset_x: o.offset_x,
            offset_y: o.offset_y,
            scale_x: o.scale_x,
            scale_y: o.scale_y,
        }
    }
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

impl From<PosAttrs> for SkiaRsSvgPosAttrs {
    #[inline]
    fn from(a: PosAttrs) -> Self {
        Self {
            x: a.x,
            y: a.y,
            dx: a.dx,
            dy: a.dy,
            rotate: a.rotate,
            implicit_rotate: u8::from(a.implicit_rotate),
        }
    }
}

impl From<SkiaRsSvgPosAttrs> for PosAttrs {
    #[inline]
    fn from(a: SkiaRsSvgPosAttrs) -> Self {
        Self {
            x: a.x,
            y: a.y,
            dx: a.dx,
            dy: a.dy,
            rotate: a.rotate,
            implicit_rotate: a.implicit_rotate != 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgPosAdjust {
    pub offset_x: f32,
    pub offset_y: f32,
    pub rotation_rad: f32,
}

impl From<SkiaRsSvgPosAdjust> for PositionAdjustment {
    #[inline]
    fn from(a: SkiaRsSvgPosAdjust) -> Self {
        Self {
            offset_x: a.offset_x,
            offset_y: a.offset_y,
            rotation_rad: a.rotation_rad,
        }
    }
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

#[inline]
unsafe fn raw_slice<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn write_pos(out_consumed: *mut usize, pos: usize) {
    if !out_consumed.is_null() {
        *out_consumed = pos;
    }
}

// ============================================================================
// AttributeParser low-level tokenizers (`SkSVGAttributeParser.cpp`)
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
        write_pos(out_consumed, pos);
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
    if let Some(pos) = p.match_hex_token() {
        write_pos(out_consumed, pos);
        true
    } else {
        write_pos(out_consumed, 0);
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_ws_token(
    input: *const u8,
    len: usize,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let ok = p.parse_ws_token();
    write_pos(out_consumed, p.pos());
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_sep_token(
    input: *const u8,
    len: usize,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let ok = p.parse_sep_token();
    write_pos(out_consumed, p.pos());
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_comma_wsp_token(
    input: *const u8,
    len: usize,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    let ok = p.parse_comma_wsp_token();
    write_pos(out_consumed, p.pos());
    ok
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
    write_pos(out_consumed, p.pos());
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_scalar_token(
    input: *const u8,
    len: usize,
    out_val: *mut f32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_scalar_token() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_int32_token(
    input: *const u8,
    len: usize,
    out_val: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_int32_token() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_escape(
    input: *const u8,
    len: usize,
    out_cp: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(cp) = p.parse_escape() {
        if !out_cp.is_null() {
            *out_cp = cp as i32;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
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
    if let Some(ident) = p.parse_ident_token() {
        if let Some(f) = cb {
            f(cb_ctx, ident.as_ptr(), ident.len());
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_length_unit_token(
    input: *const u8,
    len: usize,
    out_unit: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(u) = p.parse_length_unit_token() {
        if !out_unit.is_null() {
            *out_unit = u as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_named_color_token(
    input: *const u8,
    len: usize,
    out_color: *mut u32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_named_color_token() {
        if !out_color.is_null() {
            *out_color = c;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_hex_color_token(
    input: *const u8,
    len: usize,
    out_color: *mut u32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_hex_color_token() {
        if !out_color.is_null() {
            *out_color = c;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_color_component_integral_token(
    input: *const u8,
    len: usize,
    out_val: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_color_component_integral_token() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_color_component_fractional_token(
    input: *const u8,
    len: usize,
    out_val: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_color_component_fractional_token() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_color_component_scalar_token(
    input: *const u8,
    len: usize,
    out_val: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_color_component_scalar_token() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_color_component_token(
    input: *const u8,
    len: usize,
    out_val: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_color_component_token() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_rgb_color_token(
    input: *const u8,
    len: usize,
    out_color: *mut u32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_rgb_color_token() {
        if !out_color.is_null() {
            *out_color = c;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_rgba_color_token(
    input: *const u8,
    len: usize,
    out_color: *mut u32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_rgba_color_token() {
        if !out_color.is_null() {
            *out_color = c;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_color_token(
    input: *const u8,
    len: usize,
    out_color: *mut u32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_color_token() {
        if !out_color.is_null() {
            *out_color = c;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

// ============================================================================
// AttributeParser high-level parsers
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_color_type(
    input: *const u8,
    len: usize,
    out_color: *mut u32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_color_type() {
        if !out_color.is_null() {
            *out_color = c;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_svg_color_inner(
    input: *const u8,
    len: usize,
    out_kind: *mut u8,
    out_color: *mut u32,
    var_cb: Option<SkiaRsSvgBytesCb>,
    var_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_svg_color_inner(Vec::new()) {
        if !out_kind.is_null() {
            *out_kind = c.kind as u8;
        }
        if !out_color.is_null() {
            *out_color = c.color;
        }
        if let Some(f) = var_cb {
            for v in &c.vars {
                f(var_ctx, v.as_ptr(), v.len());
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_svg_color(
    input: *const u8,
    len: usize,
    out_kind: *mut u8,
    out_color: *mut u32,
    var_cb: Option<SkiaRsSvgBytesCb>,
    var_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(c) = p.parse_svg_color() {
        if !out_kind.is_null() {
            *out_kind = c.kind as u8;
        }
        if !out_color.is_null() {
            *out_color = c.color;
        }
        if let Some(f) = var_cb {
            for v in &c.vars {
                f(var_ctx, v.as_ptr(), v.len());
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(iri) = p.parse_iri() {
        if !out_kind.is_null() {
            *out_kind = iri.kind as u8;
        }
        if let Some(f) = str_cb {
            f(str_ctx, iri.iri.as_ptr(), iri.iri.len());
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_func_iri_token(
    input: *const u8,
    len: usize,
    out_iri_kind: *mut u8,
    str_cb: Option<SkiaRsSvgBytesCb>,
    str_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(firi) = p.parse_func_iri_token() {
        if let Some(iri) = firi.iri {
            if !out_iri_kind.is_null() {
                *out_iri_kind = iri.kind as u8;
            }
            if let Some(f) = str_cb {
                f(str_ctx, iri.iri.as_ptr(), iri.iri.len());
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_func_iri(
    input: *const u8,
    len: usize,
    out_func_kind: *mut u8,
    out_iri_kind: *mut u8,
    str_cb: Option<SkiaRsSvgBytesCb>,
    str_ctx: *mut c_void,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(firi) = p.parse_func_iri() {
        if !out_func_kind.is_null() {
            *out_func_kind = firi.kind as u8;
        }
        if let Some(iri) = firi.iri {
            if !out_iri_kind.is_null() {
                *out_iri_kind = iri.kind as u8;
            }
            if let Some(f) = str_cb {
                f(str_ctx, iri.iri.as_ptr(), iri.iri.len());
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_number(
    input: *const u8,
    len: usize,
    out_val: *mut f32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_number() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_integer(
    input: *const u8,
    len: usize,
    out_val: *mut i32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_integer() {
        if !out_val.is_null() {
            *out_val = v;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(l) = p.parse_length() {
        if !out_len.is_null() {
            *out_len = l.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_view_box(
    input: *const u8,
    len: usize,
    out_rect: *mut SkiaRsSvgRect,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(r) = p.parse_view_box() {
        if !out_rect.is_null() {
            *out_rect = r.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_matrix_token(
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(m) = p.parse_matrix_token() {
        if !out_mat.is_null() {
            *out_mat = m.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_translate_token(
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(m) = p.parse_translate_token() {
        if !out_mat.is_null() {
            *out_mat = m.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_scale_token(
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(m) = p.parse_scale_token() {
        if !out_mat.is_null() {
            *out_mat = m.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_rotate_token(
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(m) = p.parse_rotate_token() {
        if !out_mat.is_null() {
            *out_mat = m.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_skew_x_token(
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(m) = p.parse_skew_x_token() {
        if !out_mat.is_null() {
            *out_mat = m.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_skew_y_token(
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(m) = p.parse_skew_y_token() {
        if !out_mat.is_null() {
            *out_mat = m.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_transform(
    input: *const u8,
    len: usize,
    out_mat: *mut SkiaRsSvgMatrix3,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(m) = p.parse_transform() {
        if !out_mat.is_null() {
            *out_mat = m.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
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
    if let Some(paint) = p.parse_paint() {
        if !out_paint_kind.is_null() {
            *out_paint_kind = paint.kind as u8;
        }
        if !out_color_kind.is_null() {
            *out_color_kind = paint.color.kind as u8;
        }
        if !out_color.is_null() {
            *out_color = paint.color.color;
        }
        if let Some(iri) = paint.iri {
            if !out_iri_kind.is_null() {
                *out_iri_kind = iri.kind as u8;
            }
            if let Some(f) = iri_cb {
                f(iri_ctx, iri.iri.as_ptr(), iri.iri.len());
            }
        }
        if let Some(f) = var_cb {
            for v in &paint.color.vars {
                f(var_ctx, v.as_ptr(), v.len());
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_line_cap(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_line_cap() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_line_join(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_line_join() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_obb_units(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_obb_units() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(pts) = p.parse_points() {
        if let Some(f) = cb {
            for pt in &pts {
                f(cb_ctx, pt.x, pt.y);
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_fill_rule(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_fill_rule() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_visibility(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_visibility() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(da) = p.parse_dash_array() {
        if !out_kind.is_null() {
            *out_kind = da.kind as u8;
        }
        if let Some(f) = cb {
            for d in &da.dashes {
                f(cb_ctx, d.value, d.unit as u8);
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(ff) = p.parse_font_family() {
        if !out_kind.is_null() {
            *out_kind = ff.kind as u8;
        }
        if let Some(f) = cb {
            f(cb_ctx, ff.family.as_ptr(), ff.family.len());
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(fs) = p.parse_font_size() {
        if !out_kind.is_null() {
            *out_kind = fs.kind as u8;
        }
        if !out_len.is_null() {
            *out_len = fs.size.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_font_style(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_font_style() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_font_weight(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_font_weight() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_text_anchor(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_text_anchor() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(par) = p.parse_preserve_aspect_ratio(initial) {
        if !in_out_par.is_null() {
            *in_out_par = par.into();
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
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
    if let Some(vals) = p.parse_length_list() {
        if let Some(f) = cb {
            for v in &vals {
                f(cb_ctx, v.value, v.unit as u8);
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    if let Some(vals) = p.parse_number_list() {
        if let Some(f) = cb {
            for &v in &vals {
                f(cb_ctx, v);
            }
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_colorspace(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_colorspace() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_display(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_display() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_spread_method(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_spread_method() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_parse_xml_space(
    input: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = AttributeParser::new(raw_slice(input, len));
    if let Some(v) = p.parse_xml_space() {
        if !out_val.is_null() {
            *out_val = v as u8;
        }
        write_pos(out_consumed, p.pos());
        true
    } else {
        write_pos(out_consumed, p.pos());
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
    let Some(f) = cb else { return };
    for (k, v) in parse_style_attributes(raw_slice(input, len)) {
        f(cb_ctx, k.as_ptr(), k.len(), v.as_ptr(), v.len());
    }
}

// ============================================================================
// LengthContext, OBB, ViewBox, `<svg>`, `<image>`
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_length(
    viewport: SkiaRsSvgSize,
    dpi: f32,
    length: SkiaRsSvgLength,
    length_type: u8,
) -> f32 {
    let lctx = LengthContext::new(viewport.into(), dpi);
    lctx.resolve(length.into(), LengthType::from_u8(length_type))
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
    let lctx = LengthContext::new(viewport.into(), dpi);
    lctx.resolve_rect(x.into(), y.into(), w.into(), h.into()).into()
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
    let lctx = LengthContext::new(viewport.into(), dpi);
    resolve_obb_rect(
        x.into(),
        y.into(),
        w.into(),
        h.into(),
        ObjectBoundingBoxUnits::from_u8(units),
        lctx,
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
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_svg_viewport(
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
    out_matrix: *mut SkiaRsSvgMatrix3,
    out_viewport: *mut SkiaRsSvgSize,
) -> bool {
    let lctx = LengthContext::new(viewport.into(), dpi);
    let vb = if has_view_box { Some(view_box.into()) } else { None };
    let res = resolve_svg_viewport(is_inner, x.into(), y.into(), w.into(), h.into(), vb, par.into(), lctx);
    if !out_matrix.is_null() {
        *out_matrix = res.content_matrix.into();
    }
    if !out_viewport.is_null() {
        *out_viewport = res.new_viewport.into();
    }
    res.should_render
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_svg_intrinsic_size(
    w: SkiaRsSvgLength,
    h: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgSize {
    let lctx = LengthContext::new(viewport.into(), dpi);
    resolve_svg_intrinsic_size(w.into(), h.into(), lctx).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_image_dst_rect(
    image_bounds: SkiaRsSvgRect,
    view_port: SkiaRsSvgRect,
    par: SkiaRsSvgPreserveAspectRatio,
) -> SkiaRsSvgRect {
    resolve_image_dst_rect(image_bounds.into(), view_port.into(), par.into()).into()
}

// ============================================================================
// Shapes (`<rect>`, `<circle>`, `<ellipse>`, `<line>`, `<clipPath>`, `<use>`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_optional_radii(
    has_rx: bool,
    rx: SkiaRsSvgLength,
    has_ry: bool,
    ry: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
    out_rx: *mut f32,
    out_ry: *mut f32,
) {
    let lctx = LengthContext::new(viewport.into(), dpi);
    let (rx_v, ry_v) = resolve_optional_radii(
        if has_rx { Some(rx.into()) } else { None },
        if has_ry { Some(ry.into()) } else { None },
        lctx,
    );
    if !out_rx.is_null() {
        *out_rx = rx_v;
    }
    if !out_ry.is_null() {
        *out_ry = ry_v;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_svg_rect(
    x: SkiaRsSvgLength,
    y: SkiaRsSvgLength,
    w: SkiaRsSvgLength,
    h: SkiaRsSvgLength,
    has_rx: bool,
    rx: SkiaRsSvgLength,
    has_ry: bool,
    ry: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
    out_rect: *mut SkiaRsSvgRect,
    out_rx: *mut f32,
    out_ry: *mut f32,
) {
    let lctx = LengthContext::new(viewport.into(), dpi);
    let res = resolve_rect(
        x.into(),
        y.into(),
        w.into(),
        h.into(),
        if has_rx { Some(rx.into()) } else { None },
        if has_ry { Some(ry.into()) } else { None },
        lctx,
    );
    if !out_rect.is_null() {
        *out_rect = res.rect.into();
    }
    if !out_rx.is_null() {
        *out_rx = res.rx;
    }
    if !out_ry.is_null() {
        *out_ry = res.ry;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_circle(
    cx: SkiaRsSvgLength,
    cy: SkiaRsSvgLength,
    r: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
    out_cx: *mut f32,
    out_cy: *mut f32,
    out_r: *mut f32,
) {
    let lctx = LengthContext::new(viewport.into(), dpi);
    let c = resolve_circle(cx.into(), cy.into(), r.into(), lctx);
    if !out_cx.is_null() {
        *out_cx = c.cx;
    }
    if !out_cy.is_null() {
        *out_cy = c.cy;
    }
    if !out_r.is_null() {
        *out_r = c.r;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_ellipse(
    cx: SkiaRsSvgLength,
    cy: SkiaRsSvgLength,
    has_rx: bool,
    rx: SkiaRsSvgLength,
    has_ry: bool,
    ry: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgRect {
    let lctx = LengthContext::new(viewport.into(), dpi);
    resolve_ellipse(
        cx.into(),
        cy.into(),
        if has_rx { Some(rx.into()) } else { None },
        if has_ry { Some(ry.into()) } else { None },
        lctx,
    )
    .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_line(
    x1: SkiaRsSvgLength,
    y1: SkiaRsSvgLength,
    x2: SkiaRsSvgLength,
    y2: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
    out_p0: *mut SkiaRsSvgPoint,
    out_p1: *mut SkiaRsSvgPoint,
) {
    let lctx = LengthContext::new(viewport.into(), dpi);
    let (p0, p1) = resolve_line(x1.into(), y1.into(), x2.into(), y2.into(), lctx);
    if !out_p0.is_null() {
        *out_p0 = p0.into();
    }
    if !out_p1.is_null() {
        *out_p1 = p1.into();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_clip_matrix(
    obbt: SkiaRsSvgObbTransform,
) -> SkiaRsSvgMatrix3 {
    resolve_clip_matrix(obbt.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_image_should_prepare(
    href_non_empty: bool,
    width_val: f32,
    height_val: f32,
) -> bool {
    image_should_prepare(href_non_empty, width_val, height_val)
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
    let lctx = LengthContext::new(viewport.into(), dpi);
    resolve_use_obb(ref_bounds.into(), x.into(), y.into(), lctx).into()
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

/// Returns: `0` = None, `1` = Defer, `2` = SaveLayer; writes alpha/factor to `out_val`.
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
        OpacityAction::Defer(v) => {
            if !out_val.is_null() {
                *out_val = v;
            }
            1
        }
        OpacityAction::SaveLayer(v) => {
            if !out_val.is_null() {
                *out_val = v;
            }
            2
        }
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
    let lctx = LengthContext::new(viewport.into(), dpi);
    let len_vec: Vec<Length> = if dashes.is_null() || dash_count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(dashes, dash_count)
            .iter()
            .copied()
            .map(Length::from)
            .collect()
    };
    let (intervals, phase) = resolve_dash_effect(&len_vec, dash_offset.into(), lctx);
    if let Some(f) = cb {
        for &v in &intervals {
            f(cb_ctx, v);
        }
    }
    if !out_phase.is_null() {
        *out_phase = phase;
    }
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
        let c = resolve_stop_color4f(argb, stop_opacity);
        slice::from_raw_parts_mut(out_rgba, 4).copy_from_slice(&c);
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
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_linear_gradient(
    x1: SkiaRsSvgLength,
    y1: SkiaRsSvgLength,
    x2: SkiaRsSvgLength,
    y2: SkiaRsSvgLength,
    units: u8,
    viewport: SkiaRsSvgSize,
    dpi: f32,
    out_p0: *mut SkiaRsSvgPoint,
    out_p1: *mut SkiaRsSvgPoint,
) {
    let lctx = LengthContext::new(viewport.into(), dpi);
    let (p0, p1) = resolve_linear_gradient_points(
        x1.into(),
        y1.into(),
        x2.into(),
        y2.into(),
        ObjectBoundingBoxUnits::from_u8(units),
        lctx,
    );
    if !out_p0.is_null() {
        *out_p0 = p0.into();
    }
    if !out_p1.is_null() {
        *out_p1 = p1.into();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_resolve_radial_gradient(
    cx: SkiaRsSvgLength,
    cy: SkiaRsSvgLength,
    r: SkiaRsSvgLength,
    has_fx: bool,
    fx: SkiaRsSvgLength,
    has_fy: bool,
    fy: SkiaRsSvgLength,
    units: u8,
    viewport: SkiaRsSvgSize,
    dpi: f32,
    out_center: *mut SkiaRsSvgPoint,
    out_focal: *mut SkiaRsSvgPoint,
    out_radius: *mut f32,
    out_use_solid: *mut bool,
    out_use_conical: *mut bool,
) {
    let lctx = LengthContext::new(viewport.into(), dpi);
    let res = resolve_radial_gradient(
        cx.into(),
        cy.into(),
        r.into(),
        if has_fx { Some(fx.into()) } else { None },
        if has_fy { Some(fy.into()) } else { None },
        ObjectBoundingBoxUnits::from_u8(units),
        lctx,
    );
    if !out_center.is_null() {
        *out_center = res.center.into();
    }
    if !out_focal.is_null() {
        *out_focal = res.focal.into();
    }
    if !out_radius.is_null() {
        *out_radius = res.radius;
    }
    if !out_use_solid.is_null() {
        *out_use_solid = res.use_solid_last_color;
    }
    if !out_use_conical.is_null() {
        *out_use_conical = res.use_conical;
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
    has_x: bool,
    x: SkiaRsSvgLength,
    has_y: bool,
    y: SkiaRsSvgLength,
    has_w: bool,
    w: SkiaRsSvgLength,
    has_h: bool,
    h: SkiaRsSvgLength,
    viewport: SkiaRsSvgSize,
    dpi: f32,
) -> SkiaRsSvgRect {
    let lctx = LengthContext::new(viewport.into(), dpi);
    resolve_pattern_tile(
        if has_x { Some(x.into()) } else { None },
        if has_y { Some(y.into()) } else { None },
        if has_w { Some(w.into()) } else { None },
        if has_h { Some(h.into()) } else { None },
        lctx,
    )
    .into()
}

// ============================================================================
// DOM Tag / Legacy Attr Lookup & OpenType-SVG Helpers
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_lookup_tag(
    name: *const u8,
    len: usize,
    out_tag: *mut u8,
) -> bool {
    let Ok(s) = core::str::from_utf8(raw_slice(name, len)) else {
        return false;
    };
    if let Some(tag) = lookup_tag(s) {
        if !out_tag.is_null() {
            *out_tag = tag as u8;
        }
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
    let Ok(s) = core::str::from_utf8(raw_slice(name, len)) else {
        return false;
    };
    if let Some((id, kind)) = lookup_legacy_attr(s) {
        if !out_attr_id.is_null() {
            *out_attr_id = id as u8;
        }
        if !out_kind.is_null() {
            *out_kind = kind as u8;
        }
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
    let prefix_slice = raw_slice(prefix, prefix_len);
    if let Some(payload) = extract_data_uri_base64(prefix_slice, uri_slice) {
        let offset = uri_slice.len() - payload.len();
        if !out_offset.is_null() {
            *out_offset = offset;
        }
        if !out_len.is_null() {
            *out_len = payload.len();
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_format_opentype_color_id(
    index: u32,
    cb: Option<SkiaRsSvgBytesCb>,
    cb_ctx: *mut c_void,
) {
    if let Some(f) = cb {
        let s = format_opentype_color_id(index);
        f(cb_ctx, s.as_ptr(), s.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_format_opentype_glyph_id(
    glyph_id: u32,
    cb: Option<SkiaRsSvgBytesCb>,
    cb_ctx: *mut c_void,
) {
    if let Some(f) = cb {
        let s = format_opentype_glyph_id(glyph_id);
        f(cb_ctx, s.as_ptr(), s.len());
    }
}

// ============================================================================
// SVG Text Layout (`SkSVGText.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_font_weight(weight: u8) -> i32 {
    let w = match weight {
        0 => FontWeight::W100,
        1 => FontWeight::W200,
        2 => FontWeight::W300,
        3 => FontWeight::W400,
        4 => FontWeight::W500,
        5 => FontWeight::W600,
        6 => FontWeight::W700,
        7 => FontWeight::W800,
        8 => FontWeight::W900,
        9 => FontWeight::Normal,
        10 => FontWeight::Bold,
        11 => FontWeight::Bolder,
        12 => FontWeight::Lighter,
        _ => FontWeight::Inherit,
    };
    resolve_font_weight(w)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_resolve_font_slant(style: u8) -> i32 {
    let s = match style {
        0 => FontStyle::Normal,
        1 => FontStyle::Italic,
        2 => FontStyle::Oblique,
        _ => FontStyle::Inherit,
    };
    resolve_font_slant(s)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_compute_alignment_factor(anchor: u8) -> f32 {
    let a = match anchor {
        0 => TextAnchor::Start,
        1 => TextAnchor::Middle,
        2 => TextAnchor::End,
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
    let xs = if xml_space == 1 {
        XmlSpace::Preserve
    } else {
        XmlSpace::Default
    };
    filter_xml_space_char(ch, xs, prev_char_space).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_apply_local_pos_attrs(
    base: SkiaRsSvgPosAttrs,
    local_char_index: usize,
    xs: *const f32,
    xs_len: usize,
    ys: *const f32,
    ys_len: usize,
    dxs: *const f32,
    dxs_len: usize,
    dys: *const f32,
    dys_len: usize,
    rotates: *const f32,
    rotates_len: usize,
) -> SkiaRsSvgPosAttrs {
    let s = |ptr: *const f32, len: usize| -> &[f32] {
        if ptr.is_null() || len == 0 {
            &[]
        } else {
            slice::from_raw_parts(ptr, len)
        }
    };
    apply_local_pos_attrs(
        base.into(),
        local_char_index,
        s(xs, xs_len),
        s(ys, ys_len),
        s(dxs, dxs_len),
        s(dys, dys_len),
        s(rotates, rotates_len),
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
    let lctx = LengthContext::new(viewport.into(), dpi);
    resolve_text_path_start_offset(offset.into(), path_length, lctx)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_dom_find_contour_at_offset(
    contour_lengths: *const f32,
    contour_count: usize,
    offset: f32,
    out_idx: *mut usize,
    out_local_offset: *mut f32,
) -> bool {
    let lens = if contour_lengths.is_null() || contour_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(contour_lengths, contour_count)
    };
    if let Some((idx, local)) = find_contour_at_offset(lens, offset) {
        if !out_idx.is_null() {
            *out_idx = idx;
        }
        if !out_local_offset.is_null() {
            *out_local_offset = local;
        }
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
        chunk_pos.into(),
        glyph_pos.into(),
        pos_adjust.into(),
        chunk_advance.into(),
        alignment_factor,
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
        chunk_pos.into(),
        glyph_pos.into(),
        pos_adjust.into(),
        chunk_advance.into(),
        alignment_factor,
        glyph_width,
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
        41 => Tag::TextLiteral,
        42 => Tag::TextPath,
        43 => Tag::TSpan,
        _ => Tag::Rect,
    };
    is_allowed_text_child_tag(t)
}

// ============================================================================
// SvgTool validation (`utils/SvgTool.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_dom_validate_tool_args(
    has_input: bool,
    has_output: bool,
    width: i32,
    height: i32,
) -> u8 {
    validate_svg_tool_args(has_input, has_output, width, height) as u8
}
