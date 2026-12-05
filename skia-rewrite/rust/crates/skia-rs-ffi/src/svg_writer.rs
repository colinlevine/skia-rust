//! C++/Rust FFI bindings for `skia-rs-svg-writer` (`P5.5`: `src/svg/SkSVGCanvas.cpp` +
//! `src/svg/SkSVGDevice.cpp`).

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_svg_writer::{
    clip::{self, ClipElementKind},
    format,
    paint::{self, GradientDesc, GradientKind, GradientStop, MatrixDesc, PaintDesc},
    text::SvgTextBuilder,
    xml_ops::{XmlOp, XmlOpList},
    SvgWriterState,
};

// ============================================================================
// Owned byte buffer helper
// ============================================================================

#[repr(C)]
pub struct SkiaRsSvgWriterBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsSvgWriterBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn from_string(s: String) -> Self {
        Self::from_vec(s.into_bytes())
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
pub unsafe extern "C" fn skia_rs_svg_writer_free_bytes(buf: SkiaRsSvgWriterBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(slice_from_raw(ptr, len)).unwrap_or("")
}

// ============================================================================
// XML writer callback sink
// ============================================================================

#[repr(C)]
pub struct SkiaRsSvgXmlSink {
    pub ctx: *mut c_void,
    pub start_element: unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char),
    pub attr_str:
        unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char, val: *const u8, val_len: usize),
    pub attr_s32: unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char, val: i32),
    pub attr_scalar: unsafe extern "C" fn(ctx: *mut c_void, name: *const c_char, val: f32),
    pub text: unsafe extern "C" fn(ctx: *mut c_void, bytes: *const u8, len: usize),
    pub end_element: unsafe extern "C" fn(ctx: *mut c_void),
}

/// Writes a static ASCII SVG element/attribute name into a null-terminated stack buffer and
/// passes it to `f`. All SVG tag/attr names are < 32 bytes.
#[inline]
unsafe fn with_c_name<F: FnOnce(*const c_char)>(name: &str, f: F) {
    let bytes = name.as_bytes();
    if bytes.len() < 64 {
        let mut buf = [0u8; 64];
        buf[..bytes.len()].copy_from_slice(bytes);
        buf[bytes.len()] = 0;
        f(buf.as_ptr() as *const c_char);
    } else {
        let mut owned = Vec::with_capacity(bytes.len() + 1);
        owned.extend_from_slice(bytes);
        owned.push(0);
        f(owned.as_ptr() as *const c_char);
    }
}

unsafe fn replay_ops(ops: &XmlOpList, sink: *const SkiaRsSvgXmlSink) {
    if sink.is_null() {
        return;
    }
    let s = &*sink;
    for op in ops.ops() {
        match op {
            XmlOp::StartElement(name) => {
                with_c_name(name, |cname| (s.start_element)(s.ctx, cname));
            }
            XmlOp::AttrStr { name, value } => {
                let vb = value.as_bytes();
                with_c_name(name, |cname| {
                    (s.attr_str)(s.ctx, cname, vb.as_ptr(), vb.len());
                });
            }
            XmlOp::AttrS32 { name, value } => {
                with_c_name(name, |cname| (s.attr_s32)(s.ctx, cname, *value));
            }
            XmlOp::AttrScalar { name, value } => {
                with_c_name(name, |cname| (s.attr_scalar)(s.ctx, cname, *value));
            }
            XmlOp::Text(bytes) => {
                (s.text)(s.ctx, bytes.as_ptr(), bytes.len());
            }
            XmlOp::EndElement => {
                (s.end_element)(s.ctx);
            }
        }
    }
}

// ============================================================================
// Per-device mutable state (`ResourceBucket` + `ClipStackTracker`)
// ============================================================================

pub struct SkiaRsSvgWriterState {
    inner: SvgWriterState,
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_writer_state_new() -> *mut SkiaRsSvgWriterState {
    Box::into_raw(Box::new(SkiaRsSvgWriterState {
        inner: SvgWriterState::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_state_destroy(state: *mut SkiaRsSvgWriterState) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

// ============================================================================
// POD descriptors
// ============================================================================

#[repr(C)]
pub struct SkiaRsSvgPaintDesc {
    pub style: u32,
    pub color: u32,
    pub stroke_width: f32,
    pub stroke_cap: u32,
    pub stroke_join: u32,
    pub stroke_miter: f32,
}

#[repr(C)]
pub struct SkiaRsSvgMatrixDesc {
    pub type_mask: u32,
    pub sx: f32,
    pub ky: f32,
    pub kx: f32,
    pub sy: f32,
    pub tx: f32,
    pub ty: f32,
}

impl SkiaRsSvgMatrixDesc {
    fn to_rust(&self) -> MatrixDesc {
        MatrixDesc {
            type_mask: self.type_mask,
            sx: self.sx,
            ky: self.ky,
            kx: self.kx,
            sy: self.sy,
            tx: self.tx,
            ty: self.ty,
        }
    }
}

#[repr(C)]
pub struct SkiaRsSvgClipDiff {
    pub pop_count: usize,
    pub push_start_index: usize,
}

// ============================================================================
// Flag, color, signature, and data URI helpers
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_writer_xml_flags(canvas_flags: u32) -> u32 {
    format::xml_stream_flags(canvas_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_writer_is_relative_path_encoding(canvas_flags: u32) -> bool {
    format::is_relative_path_encoding(canvas_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_writer_should_convert_text_to_paths(
    canvas_flags: u32,
    has_path_effect: bool,
) -> bool {
    format::should_convert_text_to_paths(canvas_flags, has_path_effect)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_writer_requires_viewport_reset(tile_x: u32, tile_y: u32) -> bool {
    format::requires_viewport_reset(tile_x, tile_y)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_detect_image_signature(
    data: *const u8,
    len: usize,
) -> u32 {
    format::detect_image_signature(slice_from_raw(data, len)) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_encode_data_uri(
    data: *const u8,
    len: usize,
    is_jpeg: bool,
    out: *mut SkiaRsSvgWriterBytes,
) {
    if out.is_null() {
        return;
    }
    let uri = format::encode_data_uri(slice_from_raw(data, len), is_jpeg);
    *out = SkiaRsSvgWriterBytes::from_string(uri);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_color(argb: u32, out: *mut SkiaRsSvgWriterBytes) {
    if out.is_null() {
        return;
    }
    *out = SkiaRsSvgWriterBytes::from_string(format::svg_color(argb));
}

// ============================================================================
// Root, paint, geometry, and annotation emitters
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_root_attrs(
    sink: *const SkiaRsSvgXmlSink,
    width: i32,
    height: i32,
) {
    let mut ops = XmlOpList::new();
    paint::emit_root_svg_attrs(&mut ops, width, height);
    replay_ops(&ops, sink);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_paint_and_transform(
    sink: *const SkiaRsSvgXmlSink,
    paint_desc: *const SkiaRsSvgPaintDesc,
    paint_server: *const u8,
    paint_server_len: usize,
    color_filter: *const u8,
    color_filter_len: usize,
    matrix_desc: *const SkiaRsSvgMatrixDesc,
) {
    if paint_desc.is_null() || matrix_desc.is_null() {
        return;
    }
    let p = &*paint_desc;
    let m = (&*matrix_desc).to_rust();
    let rust_paint = PaintDesc {
        style: p.style,
        color: p.color,
        stroke_width: p.stroke_width,
        stroke_cap: p.stroke_cap,
        stroke_join: p.stroke_join,
        stroke_miter: p.stroke_miter,
    };
    let ps = str_from_raw(paint_server, paint_server_len);
    let cf = str_from_raw(color_filter, color_filter_len);

    let mut ops = XmlOpList::new();
    paint::emit_paint_and_transform_attrs(&mut ops, &rust_paint, ps, cf, &m);
    replay_ops(&ops, sink);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_rect_attrs(
    sink: *const SkiaRsSvgXmlSink,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let mut ops = XmlOpList::new();
    paint::emit_rect_attrs(&mut ops, x, y, width, height);
    replay_ops(&ops, sink);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_viewport_reset_rect_attrs(
    sink: *const SkiaRsSvgXmlSink,
) {
    let mut ops = XmlOpList::new();
    paint::emit_viewport_reset_rect_attrs(&mut ops);
    replay_ops(&ops, sink);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_oval_attrs(
    sink: *const SkiaRsSvgXmlSink,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
) {
    let mut ops = XmlOpList::new();
    paint::emit_oval_attrs(&mut ops, cx, cy, rx, ry);
    replay_ops(&ops, sink);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_annotation(
    sink: *const SkiaRsSvgXmlSink,
    url: *const u8,
    url_len: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let mut ops = XmlOpList::new();
    paint::emit_annotation_ops(&mut ops, str_from_raw(url, url_len), x, y, width, height);
    replay_ops(&ops, sink);
}

// ============================================================================
// Resource emitters (color filters, gradients, image patterns, bitmap defs)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_color_filter(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    filter_color: u32,
    blend_mode: u32,
    out_url: *mut SkiaRsSvgWriterBytes,
) -> bool {
    if state.is_null() {
        return false;
    }
    let mut ops = XmlOpList::new();
    match paint::emit_color_filter_ops(
        &mut ops,
        &mut (*state).inner.resources,
        filter_color,
        blend_mode,
    ) {
        Some(url) => {
            replay_ops(&ops, sink);
            if !out_url.is_null() {
                *out_url = SkiaRsSvgWriterBytes::from_string(url);
            }
            true
        }
        None => {
            if !out_url.is_null() {
                *out_url = SkiaRsSvgWriterBytes::empty();
            }
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_gradient_def(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    kind: u32,
    p0_x: f32,
    p0_y: f32,
    p1_x: f32,
    p1_y: f32,
    r0: f32,
    r1: f32,
    local_matrix: *const SkiaRsSvgMatrixDesc,
    stop_colors: *const u32,
    stop_offsets: *const f32,
    stop_count: usize,
    out_url: *mut SkiaRsSvgWriterBytes,
) -> bool {
    if state.is_null() || local_matrix.is_null() || stop_colors.is_null() || stop_offsets.is_null()
    {
        return false;
    }
    let Some(gkind) = GradientKind::from_u32(kind) else {
        return false;
    };

    let colors = slice::from_raw_parts(stop_colors, stop_count);
    let offsets = slice::from_raw_parts(stop_offsets, stop_count);
    let mut stops = Vec::with_capacity(stop_count);
    for i in 0..stop_count {
        stops.push(GradientStop {
            color: colors[i],
            offset: offsets[i],
        });
    }

    let desc = GradientDesc {
        kind: gkind,
        p0: [p0_x, p0_y],
        p1: [p1_x, p1_y],
        r0,
        r1,
        local_matrix: (&*local_matrix).to_rust(),
        stops: &stops,
    };

    let mut ops = XmlOpList::new();
    let url = paint::emit_gradient_def_ops(&mut ops, &mut (*state).inner.resources, &desc);
    replay_ops(&ops, sink);
    if !out_url.is_null() {
        *out_url = SkiaRsSvgWriterBytes::from_string(url);
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_image_pattern(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    image_width: i32,
    image_height: i32,
    tile_x: u32,
    tile_y: u32,
    data_uri: *const u8,
    data_uri_len: usize,
    out_url: *mut SkiaRsSvgWriterBytes,
) {
    if state.is_null() {
        return;
    }
    let mut ops = XmlOpList::new();
    let url = paint::emit_image_pattern_ops(
        &mut ops,
        &mut (*state).inner.resources,
        image_width,
        image_height,
        tile_x,
        tile_y,
        str_from_raw(data_uri, data_uri_len),
    );
    replay_ops(&ops, sink);
    if !out_url.is_null() {
        *out_url = SkiaRsSvgWriterBytes::from_string(url);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_bitmap_def(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    width: i32,
    height: i32,
    png_data: *const u8,
    png_len: usize,
    out_href: *mut SkiaRsSvgWriterBytes,
) {
    if state.is_null() {
        return;
    }
    let mut ops = XmlOpList::new();
    let href = paint::emit_bitmap_def_ops(
        &mut ops,
        &mut (*state).inner.resources,
        width,
        height,
        slice_from_raw(png_data, png_len),
    );
    replay_ops(&ops, sink);
    if !out_href.is_null() {
        *out_href = SkiaRsSvgWriterBytes::from_string(href);
    }
}

// ============================================================================
// Clip stack diffing and `<clipPath>` emission
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_sync_clip_stack(
    state: *mut SkiaRsSvgWriterState,
    gen_ids: *const u32,
    count: usize,
    out_diff: *mut SkiaRsSvgClipDiff,
) {
    if state.is_null() || out_diff.is_null() {
        return;
    }
    let ids = if gen_ids.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(gen_ids, count)
    };
    let diff = (*state).inner.sync_clip_stack(ids);
    *out_diff = SkiaRsSvgClipDiff {
        pop_count: diff.pop_count,
        push_start_index: diff.push_start_index,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_clip_path_def(
    sink: *const SkiaRsSvgXmlSink,
    gen_id: u32,
    kind: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    rx: f32,
    ry: f32,
    path_d: *const u8,
    path_d_len: usize,
    is_even_odd: bool,
    out_url: *mut SkiaRsSvgWriterBytes,
) {
    let elem_kind = match kind {
        0 => ClipElementKind::Empty,
        1 => ClipElementKind::Rect {
            x,
            y,
            width,
            height,
        },
        2 => ClipElementKind::RRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        },
        3 => ClipElementKind::Path {
            d: str_from_raw(path_d, path_d_len),
            is_even_odd,
        },
        _ => ClipElementKind::Shader,
    };

    let mut ops = XmlOpList::new();
    let url = clip::emit_clip_path_def_ops(&mut ops, gen_id, elem_kind);
    replay_ops(&ops, sink);
    if !out_url.is_null() {
        *out_url = SkiaRsSvgWriterBytes::from_string(url);
    }
}

// ============================================================================
// Text font attributes & glyph-run builder
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_text_font_attrs(
    sink: *const SkiaRsSvgXmlSink,
    font_size: f32,
    weight: i32,
    width: i32,
    slant: u32,
    family_ptrs: *const *const u8,
    family_lens: *const usize,
    family_count: usize,
) {
    let mut families: Vec<&str> = Vec::with_capacity(family_count);
    if !family_ptrs.is_null() && !family_lens.is_null() && family_count > 0 {
        let ptrs = slice::from_raw_parts(family_ptrs, family_count);
        let lens = slice::from_raw_parts(family_lens, family_count);
        for i in 0..family_count {
            families.push(str_from_raw(ptrs[i], lens[i]));
        }
    }

    let mut ops = XmlOpList::new();
    paint::emit_text_font_attrs(&mut ops, font_size, weight, width, slant, &families);
    replay_ops(&ops, sink);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_text_run(
    sink: *const SkiaRsSvgXmlSink,
    origin_x: f32,
    origin_y: f32,
    unichars: *const i32,
    positions_xy: *const f32,
    count: usize,
) {
    let mut builder = SvgTextBuilder::new(origin_x, origin_y);
    if !unichars.is_null() && !positions_xy.is_null() && count > 0 {
        let chars = slice::from_raw_parts(unichars, count);
        let coords = slice::from_raw_parts(positions_xy, count * 2);
        for i in 0..count {
            builder.append_unichar(chars[i], coords[2 * i], coords[2 * i + 1]);
        }
    }

    let mut ops = XmlOpList::new();
    ops.attr_str("x", builder.pos_x());
    ops.attr_str("y", builder.pos_y());
    ops.text_bytes(builder.text_bytes().to_vec());
    replay_ops(&ops, sink);
}
