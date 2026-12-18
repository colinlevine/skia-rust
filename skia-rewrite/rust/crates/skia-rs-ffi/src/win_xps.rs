//! C++/Rust FFI bindings for `skia-rs-win-xps` (`P6B.4`):
//! - `src/xps/SkXPSDevice.cpp`
//! - `src/xps/SkXPSDocument.cpp`
//!
//! `unsafe` is strictly confined to this FFI boundary; all XPS math, URI generation,
//! brush/gradient/clamp planning, path/conic conversion, glyph centem layout, and
//! TTC/SFNT subset rewriting execute in `#![forbid(unsafe_code)]` Rust inside
//! `skia-rs-win-xps`.

use std::ptr;
use std::slice;

use skia_rs_win_xps::{
    brush, document,
    geometry::{self, XpsPathBuilder},
    glyphs,
    types::{
        self, SkIRectVal, SkLtrbRect, XpsColor, XpsDash, XpsMatrix, XpsPoint, XpsRect, XpsSize,
    },
    uri::{self, XpsGuid, XpsResourceDictionary},
};

// ============================================================================
// Owned buffer helpers
// ============================================================================

#[repr(C)]
pub struct WinXpsBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl WinXpsBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_free_bytes(buf: WinXpsBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct WinXpsU16Buf {
    pub ptr: *mut u16,
    pub len: usize,
    pub cap: usize,
}

impl WinXpsU16Buf {
    fn from_vec(mut v: Vec<u16>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_free_u16_buf(buf: WinXpsU16Buf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct WinXpsF32Buf {
    pub ptr: *mut f32,
    pub len: usize,
    pub cap: usize,
}

impl WinXpsF32Buf {
    fn from_vec(mut v: Vec<f32>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_free_f32_buf(buf: WinXpsF32Buf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

// ============================================================================
// Core C-ABI Value Types (all `WinXps*`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsPoint {
    pub x: f32,
    pub y: f32,
}

impl From<XpsPoint> for WinXpsPoint {
    fn from(p: XpsPoint) -> Self {
        Self { x: p.x, y: p.y }
    }
}

impl From<WinXpsPoint> for XpsPoint {
    fn from(p: WinXpsPoint) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsSize {
    pub width: f32,
    pub height: f32,
}

impl From<XpsSize> for WinXpsSize {
    fn from(s: XpsSize) -> Self {
        Self {
            width: s.width,
            height: s.height,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl From<XpsRect> for WinXpsRect {
    fn from(r: XpsRect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsLtrbRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<SkLtrbRect> for WinXpsLtrbRect {
    fn from(r: SkLtrbRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<WinXpsLtrbRect> for SkLtrbRect {
    fn from(r: WinXpsLtrbRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<SkIRectVal> for WinXpsIRect {
    fn from(r: SkIRectVal) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<WinXpsIRect> for SkIRectVal {
    fn from(r: WinXpsIRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsColor {
    pub alpha: f32,
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

impl From<XpsColor> for WinXpsColor {
    fn from(c: XpsColor) -> Self {
        Self {
            alpha: c.alpha,
            red: c.red,
            green: c.green,
            blue: c.blue,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsMatrix {
    pub m11: f32,
    pub m12: f32,
    pub m21: f32,
    pub m22: f32,
    pub m31: f32,
    pub m32: f32,
}

impl From<XpsMatrix> for WinXpsMatrix {
    fn from(m: XpsMatrix) -> Self {
        Self {
            m11: m.m11,
            m12: m.m12,
            m21: m.m21,
            m22: m.m22,
            m31: m.m31,
            m32: m.m32,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsDash {
    pub length: f32,
    pub gap: f32,
}

impl From<XpsDash> for WinXpsDash {
    fn from(d: XpsDash) -> Self {
        Self {
            length: d.length,
            gap: d.gap,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl From<XpsGuid> for WinXpsGuid {
    fn from(g: XpsGuid) -> Self {
        Self {
            data1: g.data1,
            data2: g.data2,
            data3: g.data3,
            data4: g.data4,
        }
    }
}

impl From<WinXpsGuid> for XpsGuid {
    fn from(g: WinXpsGuid) -> Self {
        Self {
            data1: g.data1,
            data2: g.data2,
            data3: g.data3,
            data4: g.data4,
        }
    }
}

#[inline]
unsafe fn read_matrix9(ptr: *const f32) -> [f32; 9] {
    if ptr.is_null() {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    }
    let s = slice::from_raw_parts(ptr, 9);
    [s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8]]
}

// ============================================================================
// 1. Document & Sheet Metrics / Scaling / Mask PPM / ImageRect
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsDocumentMetrics {
    pub units_per_meter_x: f32,
    pub units_per_meter_y: f32,
    pub pixels_per_meter_x: f32,
    pub pixels_per_meter_y: f32,
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_document_metrics(dpi: f32) -> WinXpsDocumentMetrics {
    let m = document::compute_document_metrics(dpi);
    WinXpsDocumentMetrics {
        units_per_meter_x: m.units_per_meter_x,
        units_per_meter_y: m.units_per_meter_y,
        pixels_per_meter_x: m.pixels_per_meter_x,
        pixels_per_meter_y: m.pixels_per_meter_y,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsSheetEndPlan {
    pub scale_x: f32,
    pub scale_y: f32,
    pub geom_to_phys: WinXpsMatrix,
    pub page_size: WinXpsSize,
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_plan_sheet_end(
    units_per_meter_x: f32,
    units_per_meter_y: f32,
    canvas_width: f32,
    canvas_height: f32,
) -> WinXpsSheetEndPlan {
    let p = document::compute_sheet_end_plan(
        units_per_meter_x,
        units_per_meter_y,
        canvas_width,
        canvas_height,
    );
    WinXpsSheetEndPlan {
        scale_x: p.scale_x,
        scale_y: p.scale_y,
        geom_to_phys: p.geom_to_phys.into(),
        page_size: p.page_size.into(),
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsPpmPlan {
    pub ppu_scale_x: f32,
    pub ppu_scale_y: f32,
    pub scaled_matrix: [f32; 9],
    pub clip_irect: WinXpsIRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_convert_to_ppm(
    pixels_per_meter_x: f32,
    pixels_per_meter_y: f32,
    units_per_meter_x: f32,
    units_per_meter_y: f32,
    matrix_9: *const f32,
    clip: WinXpsIRect,
) -> WinXpsPpmPlan {
    let m = read_matrix9(matrix_9);
    let p = document::convert_to_ppm(
        pixels_per_meter_x,
        pixels_per_meter_y,
        units_per_meter_x,
        units_per_meter_y,
        &m,
        clip.into(),
    );
    WinXpsPpmPlan {
        ppu_scale_x: p.ppu_scale_x,
        ppu_scale_y: p.ppu_scale_y,
        scaled_matrix: p.scaled_matrix,
        clip_irect: p.clip_irect.into(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_mask_brush_matrix(
    mask_left: i32,
    mask_top: i32,
    ppu_scale_x: f32,
    ppu_scale_y: f32,
    out_matrix_9: *mut f32,
) {
    if out_matrix_9.is_null() {
        return;
    }
    let m = document::compute_mask_brush_matrix(mask_left, mask_top, ppu_scale_x, ppu_scale_y);
    ptr::copy_nonoverlapping(m.as_ptr(), out_matrix_9, 9);
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsImageRectPlan {
    pub valid: bool,
    pub matrix: [f32; 9],
    pub actual_dst: WinXpsLtrbRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_plan_draw_image_rect(
    bitmap_width: i32,
    bitmap_height: i32,
    src_or_null: *const WinXpsLtrbRect,
    dst: WinXpsLtrbRect,
) -> WinXpsImageRectPlan {
    let src = if src_or_null.is_null() {
        None
    } else {
        Some((*src_or_null).into())
    };
    match document::plan_draw_image_rect(bitmap_width, bitmap_height, src, dst.into()) {
        Some(p) => WinXpsImageRectPlan {
            valid: true,
            matrix: p.matrix,
            actual_dst: p.actual_dst.into(),
        },
        None => WinXpsImageRectPlan::default(),
    }
}

// ============================================================================
// 2. GUID / OPC Part URIs / Resource Dictionary
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_make_deterministic_guid(next_id: u32) -> WinXpsGuid {
    XpsGuid::deterministic(next_id).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_format_guid_utf16(
    guid: WinXpsGuid,
    sep_utf16: u16,
    out_buf: *mut u16,
    out_cap: usize,
) -> i32 {
    if out_buf.is_null() || out_cap < uri::GUID_ID_LEN {
        return -1;
    }
    let sep = char::from_u32(sep_utf16 as u32).unwrap_or('-');
    let formatted = uri::format_guid_utf16(guid.into(), sep);
    if formatted.len() > out_cap {
        return -1;
    }
    ptr::copy_nonoverlapping(formatted.as_ptr(), out_buf, formatted.len());
    (formatted.len() - 1) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_fixed_doc_seq_uri() -> WinXpsU16Buf {
    WinXpsU16Buf::from_vec(uri::fixed_document_sequence_uri_utf16())
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_fixed_doc_uri() -> WinXpsU16Buf {
    WinXpsU16Buf::from_vec(uri::fixed_document_uri_utf16())
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_page_part_uri(page_num: u32) -> WinXpsU16Buf {
    WinXpsU16Buf::from_vec(uri::page_part_uri_utf16(page_num))
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_thumbnail_part_uri(
    page_num: u32,
    guid: WinXpsGuid,
) -> WinXpsU16Buf {
    WinXpsU16Buf::from_vec(uri::thumbnail_part_uri_utf16(page_num, guid.into()))
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_image_part_uri(guid: WinXpsGuid) -> WinXpsU16Buf {
    WinXpsU16Buf::from_vec(uri::image_part_uri_utf16(guid.into()))
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_font_part_uri(guid: WinXpsGuid) -> WinXpsU16Buf {
    WinXpsU16Buf::from_vec(uri::font_part_uri_utf16(guid.into()))
}

pub struct WinXpsResourceDict(XpsResourceDictionary);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_resource_dict_create(
    prefix_utf8: *const u8,
    prefix_len: usize,
) -> *mut WinXpsResourceDict {
    let prefix = if prefix_utf8.is_null() || prefix_len == 0 {
        "R"
    } else {
        std::str::from_utf8(slice::from_raw_parts(prefix_utf8, prefix_len)).unwrap_or("R")
    };
    Box::into_raw(Box::new(WinXpsResourceDict(XpsResourceDictionary::new(
        prefix,
    ))))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_resource_dict_destroy(dict: *mut WinXpsResourceDict) {
    if !dict.is_null() {
        drop(Box::from_raw(dict));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_resource_dict_intern(
    dict: *mut WinXpsResourceDict,
    sig_ptr: *const u8,
    sig_len: usize,
    out_newly_inserted: *mut bool,
    out_key_utf16: *mut WinXpsU16Buf,
) -> bool {
    if dict.is_null() || out_key_utf16.is_null() {
        return false;
    }
    let sig = if sig_ptr.is_null() || sig_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(sig_ptr, sig_len)
    };
    let entry = (*dict).0.intern(sig);
    if !out_newly_inserted.is_null() {
        *out_newly_inserted = entry.newly_inserted;
    }
    let u16s = skia_rs_win_ports::utf::utf8_to_utf16_nul(entry.key.as_bytes());
    *out_key_utf16 = WinXpsU16Buf::from_vec(u16s);
    true
}

// ============================================================================
// 3. Value Conversions, Affine Matrices, Shade/Fill Predicates
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_color_from_rgba(r: f32, g: f32, b: f32, a: f32) -> WinXpsColor {
    XpsColor::from_rgba(r, g, b, a).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_alpha_to_opacity(alpha: u8) -> f32 {
    types::alpha_to_opacity(alpha)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_spread_method(sk_tile_mode: u32) -> u32 {
    types::sk_tile_mode_to_spread_method(sk_tile_mode) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_tile_mode(sk_tmx: u32, sk_tmy: u32) -> u32 {
    types::sk_to_xps_tile_mode(sk_tmx, sk_tmy) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_matrix_as_affine(
    matrix_9: *const f32,
    out_matrix: *mut WinXpsMatrix,
) -> bool {
    if out_matrix.is_null() {
        return false;
    }
    let m = read_matrix9(matrix_9);
    match types::matrix_as_xps_affine(&m) {
        Some(aff) => {
            *out_matrix = aff.into();
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_should_skip_draw(
    clip_empty: bool,
    alpha: u8,
    is_src_over: bool,
) -> bool {
    types::should_skip_draw(clip_empty, alpha, is_src_over)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_rect_must_be_pathed(
    has_path_effect: bool,
    has_mask_filter: bool,
    style: u32,
    stroke_width: f32,
    stroke_join: u32,
    stroke_miter: f32,
    has_perspective: bool,
) -> bool {
    types::rect_must_be_pathed(
        has_path_effect,
        has_mask_filter,
        style,
        stroke_width,
        stroke_join,
        stroke_miter,
        has_perspective,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_text_must_be_pathed(
    style: u32,
    has_mask_filter: bool,
    has_perspective: bool,
) -> bool {
    types::text_must_be_pathed(style, has_mask_filter, has_perspective)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsShadePathPlan {
    pub has_fill: bool,
    pub has_stroke: bool,
    pub stroke_thickness: f32,
    pub is_hairline: bool,
    pub hairline_dash: WinXpsDash,
    pub hairline_dash_offset: f32,
    pub line_cap: u32,
    pub line_join: u32,
    pub dash_cap: u32,
    pub miter_limit: f32,
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_plan_shade_path(
    style: u32,
    stroke_width: f32,
    stroke_cap: u32,
    stroke_join: u32,
    stroke_miter: f32,
) -> WinXpsShadePathPlan {
    let p = types::plan_shade_path(style, stroke_width, stroke_cap, stroke_join, stroke_miter);
    WinXpsShadePathPlan {
        has_fill: p.has_fill,
        has_stroke: p.has_stroke,
        stroke_thickness: p.stroke_thickness,
        is_hairline: p.is_hairline,
        hairline_dash: p.hairline_dash.into(),
        hairline_dash_offset: p.hairline_dash_offset,
        line_cap: p.line_cap as u32,
        line_join: p.line_join as u32,
        dash_cap: p.dash_cap as u32,
        miter_limit: p.miter_limit,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsFillRulePlan {
    pub fill_rule: u32,
    pub needs_simplify: bool,
    pub needs_universe_flip: bool,
    pub xps_transforms_path: bool,
    pub valid: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_plan_fill_rule(sk_fill_type: u32) -> WinXpsFillRulePlan {
    let p = types::plan_fill_rule(sk_fill_type);
    WinXpsFillRulePlan {
        fill_rule: p.fill_rule as u32,
        needs_simplify: p.needs_simplify,
        needs_universe_flip: p.needs_universe_flip,
        xps_transforms_path: p.xps_transforms_path,
        valid: p.valid,
    }
}

// ============================================================================
// 4. Brushes: Linear Gradient, Radial Gradient, Image / Clamp Brush
// ============================================================================

#[repr(C)]
pub struct WinXpsLinearGradientPlan {
    pub start_point: WinXpsPoint,
    pub end_point: WinXpsPoint,
    pub offsets: WinXpsF32Buf,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_plan_linear_gradient(
    start: WinXpsPoint,
    end: WinXpsPoint,
    offsets_ptr: *const f32,
    offsets_len: usize,
    local_matrix_9: *const f32,
    has_xps_matrix: bool,
) -> WinXpsLinearGradientPlan {
    let m = read_matrix9(local_matrix_9);
    let offsets = if offsets_ptr.is_null() || offsets_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(offsets_ptr, offsets_len)
    };
    let p = brush::plan_linear_gradient(start.into(), end.into(), offsets, &m, has_xps_matrix);
    WinXpsLinearGradientPlan {
        start_point: p.start_point.into(),
        end_point: p.end_point.into(),
        offsets: if p.offsets.is_empty() {
            WinXpsF32Buf::empty()
        } else {
            WinXpsF32Buf::from_vec(p.offsets)
        },
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsRadialGradientPlan {
    pub center_point: WinXpsPoint,
    pub gradient_origin: WinXpsPoint,
    pub radii: WinXpsSize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_plan_radial_gradient(
    center: WinXpsPoint,
    radius: f32,
    local_matrix_9: *const f32,
    has_xps_matrix: bool,
) -> WinXpsRadialGradientPlan {
    let m = read_matrix9(local_matrix_9);
    let p = brush::plan_radial_gradient(center.into(), radius, &m, has_xps_matrix);
    WinXpsRadialGradientPlan {
        center_point: p.center_point.into(),
        gradient_origin: p.gradient_origin.into(),
        radii: p.radii.into(),
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsClampSide {
    pub area_to_fill: WinXpsLtrbRect,
    pub image_viewbox: WinXpsRect,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsClampCorner {
    pub area_to_fill: WinXpsLtrbRect,
    pub sample_x: i32,
    pub sample_y: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsImageBrushPlan {
    pub bitmap_rect: WinXpsRect,
    pub tile_mode: u32,
    pub needs_clamp_canvas: bool,
    pub central_rect: WinXpsLtrbRect,
    pub visual_bound: WinXpsRect,
    pub has_x_clamp: bool,
    pub left_side: WinXpsClampSide,
    pub right_side: WinXpsClampSide,
    pub has_y_clamp: bool,
    pub top_side: WinXpsClampSide,
    pub bottom_side: WinXpsClampSide,
    pub has_corners: bool,
    pub corners: [WinXpsClampCorner; 4],
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_plan_image_brush(
    width: i32,
    height: i32,
    tmx: u32,
    tmy: u32,
) -> WinXpsImageBrushPlan {
    let p = brush::plan_image_brush(width, height, tmx, tmy);
    let mut corners = [WinXpsClampCorner::default(); 4];
    for i in 0..4 {
        corners[i] = WinXpsClampCorner {
            area_to_fill: p.corners[i].area_to_fill.into(),
            sample_x: p.corners[i].sample_x,
            sample_y: p.corners[i].sample_y,
        };
    }
    WinXpsImageBrushPlan {
        bitmap_rect: p.bitmap_rect.into(),
        tile_mode: p.tile_mode as u32,
        needs_clamp_canvas: p.needs_clamp_canvas,
        central_rect: p.central_rect.into(),
        visual_bound: p.visual_bound.into(),
        has_x_clamp: p.has_x_clamp,
        left_side: WinXpsClampSide {
            area_to_fill: p.left_side.area_to_fill.into(),
            image_viewbox: p.left_side.image_viewbox.into(),
        },
        right_side: WinXpsClampSide {
            area_to_fill: p.right_side.area_to_fill.into(),
            image_viewbox: p.right_side.image_viewbox.into(),
        },
        has_y_clamp: p.has_y_clamp,
        top_side: WinXpsClampSide {
            area_to_fill: p.top_side.area_to_fill.into(),
            image_viewbox: p.top_side.image_viewbox.into(),
        },
        bottom_side: WinXpsClampSide {
            area_to_fill: p.bottom_side.area_to_fill.into(),
            image_viewbox: p.bottom_side.image_viewbox.into(),
        },
        has_corners: p.has_corners,
        corners,
    }
}

// ============================================================================
// 5. Geometry: Quad, Rect, InternalDrawRect, Path/Conic Figure Builder
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsQuadData {
    pub start_point: WinXpsPoint,
    pub segment_data: [f32; 6],
    pub is_closed: bool,
    pub is_filled: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_build_quad_data(
    points_4: *const WinXpsPoint,
    stroke: bool,
    fill: bool,
) -> WinXpsQuadData {
    if points_4.is_null() {
        return WinXpsQuadData::default();
    }
    let pts = slice::from_raw_parts(points_4, 4);
    let fig = geometry::build_quad_figure(
        [pts[0].into(), pts[1].into(), pts[2].into(), pts[3].into()],
        stroke,
        fill,
    );
    WinXpsQuadData {
        start_point: fig.start_point.into(),
        segment_data: [
            fig.segment_data[0],
            fig.segment_data[1],
            fig.segment_data[2],
            fig.segment_data[3],
            fig.segment_data[4],
            fig.segment_data[5],
        ],
        is_closed: fig.is_closed,
        is_filled: fig.is_filled,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_build_rect_data(
    rect: WinXpsLtrbRect,
    stroke: bool,
    fill: bool,
) -> WinXpsQuadData {
    let fig = geometry::build_rect_figure(rect.into(), stroke, fill);
    WinXpsQuadData {
        start_point: fig.start_point.into(),
        segment_data: [
            fig.segment_data[0],
            fig.segment_data[1],
            fig.segment_data[2],
            fig.segment_data[3],
            fig.segment_data[4],
            fig.segment_data[5],
        ],
        is_closed: fig.is_closed,
        is_filled: fig.is_filled,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_internal_draw_rect_points(
    rect: WinXpsLtrbRect,
    transform_rect: bool,
    xps_transforms_path: bool,
    matrix_9: *const f32,
    out_points_4: *mut WinXpsPoint,
) {
    if out_points_4.is_null() {
        return;
    }
    let m = read_matrix9(matrix_9);
    let pts = geometry::build_internal_draw_rect_points(
        rect.into(),
        transform_rect,
        xps_transforms_path,
        &m,
    );
    for i in 0..4 {
        *out_points_4.add(i) = pts[i].into();
    }
}

pub struct WinXpsPathBuilder {
    builder: XpsPathBuilder,
    finished: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct WinXpsFigureView {
    pub start_point: WinXpsPoint,
    pub segment_count: usize,
    pub segment_data_ptr: *const f32,
    pub segment_data_len: usize,
    pub is_closed: bool,
    pub is_filled: bool,
    pub has_segments: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_path_builder_create(
    stroke: bool,
    fill: bool,
) -> *mut WinXpsPathBuilder {
    Box::into_raw(Box::new(WinXpsPathBuilder {
        builder: XpsPathBuilder::new(stroke, fill),
        finished: false,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_destroy(b: *mut WinXpsPathBuilder) {
    if !b.is_null() {
        drop(Box::from_raw(b));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_move_to(
    b: *mut WinXpsPathBuilder,
    x: f32,
    y: f32,
) {
    if !b.is_null() {
        (*b).builder.move_to(XpsPoint::new(x, y));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_line_to(
    b: *mut WinXpsPathBuilder,
    x: f32,
    y: f32,
    is_close_line: bool,
) {
    if !b.is_null() {
        (*b).builder.line_to(XpsPoint::new(x, y), is_close_line);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_quad_to(
    b: *mut WinXpsPathBuilder,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
) {
    if !b.is_null() {
        (*b).builder
            .quad_to(XpsPoint::new(x1, y1), XpsPoint::new(x2, y2));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_cubic_to(
    b: *mut WinXpsPathBuilder,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    x3: f32,
    y3: f32,
) {
    if !b.is_null() {
        (*b).builder.cubic_to(
            XpsPoint::new(x1, y1),
            XpsPoint::new(x2, y2),
            XpsPoint::new(x3, y3),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_conic_to(
    b: *mut WinXpsPathBuilder,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    weight: f32,
) {
    if !b.is_null() {
        (*b).builder.conic_to(
            XpsPoint::new(x0, y0),
            XpsPoint::new(x1, y1),
            XpsPoint::new(x2, y2),
            weight,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_close(b: *mut WinXpsPathBuilder) {
    if !b.is_null() {
        (*b).builder.close();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_finish(b: *mut WinXpsPathBuilder) -> usize {
    if b.is_null() {
        return 0;
    }
    (*b).finished = true;
    (*b).builder.finish().len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_figure_view(
    b: *mut WinXpsPathBuilder,
    fig_idx: usize,
    out_view: *mut WinXpsFigureView,
) -> bool {
    if b.is_null() || out_view.is_null() {
        return false;
    }
    let figs = (*b).builder.finish();
    let Some(fig) = figs.get(fig_idx) else {
        return false;
    };
    *out_view = WinXpsFigureView {
        start_point: fig.start_point.into(),
        segment_count: fig.segment_types.len(),
        segment_data_ptr: if fig.segment_data.is_empty() {
            ptr::null()
        } else {
            fig.segment_data.as_ptr()
        },
        segment_data_len: fig.segment_data.len(),
        is_closed: fig.is_closed,
        is_filled: fig.is_filled,
        has_segments: fig.has_segments(),
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_segment_type(
    b: *mut WinXpsPathBuilder,
    fig_idx: usize,
    seg_idx: usize,
) -> u32 {
    if b.is_null() {
        return 0;
    }
    let figs = (*b).builder.finish();
    figs.get(fig_idx)
        .and_then(|f| f.segment_types.get(seg_idx))
        .map(|&t| t as u32)
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_path_builder_segment_stroke(
    b: *mut WinXpsPathBuilder,
    fig_idx: usize,
    seg_idx: usize,
) -> bool {
    if b.is_null() {
        return false;
    }
    let figs = (*b).builder.finish();
    figs.get(fig_idx)
        .and_then(|f| f.segment_strokes.get(seg_idx))
        .copied()
        .unwrap_or(false)
}

// ============================================================================
// 6. Glyphs, Text Transform Planning, TTC Detection & Font Subsetting
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsGlyphIndex {
    pub index: u16,
    pub advance_width: f32,
    pub horizontal_offset: f32,
    pub vertical_offset: f32,
}

#[repr(C)]
pub struct WinXpsGlyphBuf {
    pub ptr: *mut WinXpsGlyphIndex,
    pub len: usize,
    pub cap: usize,
}

impl WinXpsGlyphBuf {
    fn from_vec(mut v: Vec<WinXpsGlyphIndex>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_free_glyph_buf(buf: WinXpsGlyphBuf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_layout_glyph_run(
    glyph_ids: *const u16,
    positions_xy: *const f32,
    glyph_count: usize,
    num_font_glyphs: usize,
    font_size: f32,
) -> WinXpsGlyphBuf {
    if glyph_ids.is_null() || positions_xy.is_null() || glyph_count == 0 {
        return WinXpsGlyphBuf::empty();
    }
    let ids = slice::from_raw_parts(glyph_ids, glyph_count);
    let pos = slice::from_raw_parts(positions_xy, glyph_count * 2);
    let laid_out = glyphs::layout_glyph_run(ids, pos, num_font_glyphs, font_size);
    if laid_out.is_empty() {
        return WinXpsGlyphBuf::empty();
    }
    let converted: Vec<WinXpsGlyphIndex> = laid_out
        .into_iter()
        .map(|g| WinXpsGlyphIndex {
            index: g.index,
            advance_width: g.advance_width,
            horizontal_offset: g.horizontal_offset,
            vertical_offset: g.vertical_offset,
        })
        .collect();
    WinXpsGlyphBuf::from_vec(converted)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WinXpsAddGlyphsPlan {
    pub origin: WinXpsPoint,
    pub use_canvas_for_clip: bool,
    pub has_affine_transform: bool,
    pub affine_transform: WinXpsMatrix,
    pub pass_transform_to_brush: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_plan_add_glyphs(
    origin: WinXpsPoint,
    transform_9: *const f32,
) -> WinXpsAddGlyphsPlan {
    let m = read_matrix9(transform_9);
    let p = glyphs::plan_add_glyphs(origin.into(), &m);
    WinXpsAddGlyphsPlan {
        origin: p.origin.into(),
        use_canvas_for_clip: p.use_canvas_for_clip,
        has_affine_transform: p.has_affine_transform,
        affine_transform: p.affine_transform.into(),
        pass_transform_to_brush: p.pass_transform_to_brush,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_normalize_ttc_index(
    font_data: *const u8,
    font_len: usize,
    raw_ttc_index: i32,
) -> i32 {
    if font_data.is_null() || font_len == 0 {
        return -1;
    }
    let data = slice::from_raw_parts(font_data, font_len);
    glyphs::normalize_ttc_index(data, raw_ttc_index)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_xps_subset_needs_ttc_flag(ttc_index: i32) -> bool {
    glyphs::subset_needs_ttc_flag(ttc_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_xps_finalize_subset_font(
    subset_sfnt: *const u8,
    subset_len: usize,
    ttc_index: i32,
    out_bytes: *mut WinXpsBytes,
) -> bool {
    if out_bytes.is_null() {
        return false;
    }
    if subset_sfnt.is_null() || subset_len == 0 {
        *out_bytes = WinXpsBytes::empty();
        return false;
    }
    let data = slice::from_raw_parts(subset_sfnt, subset_len);
    match glyphs::finalize_subset_font_package(data, ttc_index) {
        Some(v) => {
            *out_bytes = WinXpsBytes::from_vec(v);
            true
        }
        None => {
            *out_bytes = WinXpsBytes::empty();
            false
        }
    }
}
