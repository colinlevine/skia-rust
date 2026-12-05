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

    unsafe fn write_string(out: *mut Self, s: String) {
        if !out.is_null() {
            *out = Self::from_string(s);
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

unsafe fn emit_with_sink<R, F: FnOnce(&mut XmlOpList) -> R>(
    sink: *const SkiaRsSvgXmlSink,
    f: F,
) -> R {
    let mut ops = XmlOpList::new();
    let res = f(&mut ops);
    if !sink.is_null() {
        let s = &*sink;
        for op in ops.ops() {
            match op {
                XmlOp::StartElement(name) => {
                    with_c_name(name, |c| (s.start_element)(s.ctx, c));
                }
                XmlOp::AttrStr { name, value } => {
                    let vb = value.as_bytes();
                    with_c_name(name, |c| (s.attr_str)(s.ctx, c, vb.as_ptr(), vb.len()));
                }
                XmlOp::AttrS32 { name, value } => {
                    with_c_name(name, |c| (s.attr_s32)(s.ctx, c, *value));
                }
                XmlOp::AttrScalar { name, value } => {
                    with_c_name(name, |c| (s.attr_scalar)(s.ctx, c, *value));
                }
                XmlOp::Text(bytes) => (s.text)(s.ctx, bytes.as_ptr(), bytes.len()),
                XmlOp::EndElement => (s.end_element)(s.ctx),
            }
        }
    }
    res
}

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
pub struct SkiaRsSvgGradientDesc {
    pub kind: u32,
    pub p0_x: f32,
    pub p0_y: f32,
    pub p1_x: f32,
    pub p1_y: f32,
    pub r0: f32,
    pub r1: f32,
    pub local_matrix: SkiaRsSvgMatrixDesc,
    pub stop_colors: *const u32,
    pub stop_offsets: *const f32,
    pub stop_count: usize,
}

#[repr(C)]
pub struct SkiaRsSvgClipElemDesc {
    pub gen_id: u32,
    pub kind: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rx: f32,
    pub ry: f32,
    pub path_d: *const u8,
    pub path_d_len: usize,
    pub is_even_odd: bool,
}

#[repr(C)]
pub struct SkiaRsSvgClipDiff {
    pub pop_count: usize,
    pub push_start_index: usize,
}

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
    SkiaRsSvgWriterBytes::write_string(out, format::encode_data_uri(slice_from_raw(data, len), is_jpeg));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_color(argb: u32, out: *mut SkiaRsSvgWriterBytes) {
    SkiaRsSvgWriterBytes::write_string(out, format::svg_color(argb));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_root_attrs(
    sink: *const SkiaRsSvgXmlSink,
    width: i32,
    height: i32,
) {
    emit_with_sink(sink, |ops| paint::emit_root_svg_attrs(ops, width, height));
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
    emit_with_sink(sink, |ops| {
        paint::emit_paint_and_transform_attrs(
            ops,
            &rust_paint,
            str_from_raw(paint_server, paint_server_len),
            str_from_raw(color_filter, color_filter_len),
            &m,
        );
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_rect_attrs(
    sink: *const SkiaRsSvgXmlSink,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    emit_with_sink(sink, |ops| paint::emit_rect_attrs(ops, x, y, width, height));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_viewport_reset_rect_attrs(
    sink: *const SkiaRsSvgXmlSink,
) {
    emit_with_sink(sink, paint::emit_viewport_reset_rect_attrs);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_oval_attrs(
    sink: *const SkiaRsSvgXmlSink,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
) {
    emit_with_sink(sink, |ops| paint::emit_oval_attrs(ops, cx, cy, rx, ry));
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
    emit_with_sink(sink, |ops| {
        paint::emit_annotation_ops(ops, str_from_raw(url, url_len), x, y, width, height);
    });
}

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
    let url = emit_with_sink(sink, |ops| {
        paint::emit_color_filter_ops(ops, &mut (*state).inner.resources, filter_color, blend_mode)
    });
    match url {
        Some(u) => {
            SkiaRsSvgWriterBytes::write_string(out_url, u);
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
    desc: *const SkiaRsSvgGradientDesc,
    out_url: *mut SkiaRsSvgWriterBytes,
) -> bool {
    if state.is_null() || desc.is_null() {
        return false;
    }
    let d = &*desc;
    if d.stop_colors.is_null() || d.stop_offsets.is_null() {
        return false;
    }
    let Some(gkind) = GradientKind::from_u32(d.kind) else {
        return false;
    };
    let colors = slice::from_raw_parts(d.stop_colors, d.stop_count);
    let offsets = slice::from_raw_parts(d.stop_offsets, d.stop_count);
    let stops: Vec<GradientStop> = (0..d.stop_count)
        .map(|i| GradientStop {
            color: colors[i],
            offset: offsets[i],
        })
        .collect();
    let rust_desc = GradientDesc {
        kind: gkind,
        p0: [d.p0_x, d.p0_y],
        p1: [d.p1_x, d.p1_y],
        r0: d.r0,
        r1: d.r1,
        local_matrix: d.local_matrix.to_rust(),
        stops: &stops,
    };
    let url = emit_with_sink(sink, |ops| {
        paint::emit_gradient_def_ops(ops, &mut (*state).inner.resources, &rust_desc)
    });
    SkiaRsSvgWriterBytes::write_string(out_url, url);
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
    let url = emit_with_sink(sink, |ops| {
        paint::emit_image_pattern_ops(
            ops,
            &mut (*state).inner.resources,
            image_width,
            image_height,
            tile_x,
            tile_y,
            str_from_raw(data_uri, data_uri_len),
        )
    });
    SkiaRsSvgWriterBytes::write_string(out_url, url);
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
    let href = emit_with_sink(sink, |ops| {
        paint::emit_bitmap_def_ops(
            ops,
            &mut (*state).inner.resources,
            width,
            height,
            slice_from_raw(png_data, png_len),
        )
    });
    SkiaRsSvgWriterBytes::write_string(out_href, href);
}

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
    elem: *const SkiaRsSvgClipElemDesc,
    out_url: *mut SkiaRsSvgWriterBytes,
) {
    if elem.is_null() {
        return;
    }
    let e = &*elem;
    let elem_kind = match e.kind {
        0 => ClipElementKind::Empty,
        1 => ClipElementKind::Rect {
            x: e.x,
            y: e.y,
            width: e.width,
            height: e.height,
        },
        2 => ClipElementKind::RRect {
            x: e.x,
            y: e.y,
            width: e.width,
            height: e.height,
            rx: e.rx,
            ry: e.ry,
        },
        3 => ClipElementKind::Path {
            d: str_from_raw(e.path_d, e.path_d_len),
            is_even_odd: e.is_even_odd,
        },
        _ => ClipElementKind::Shader,
    };
    let url = emit_with_sink(sink, |ops| clip::emit_clip_path_def_ops(ops, e.gen_id, elem_kind));
    SkiaRsSvgWriterBytes::write_string(out_url, url);
}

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
    emit_with_sink(sink, |ops| {
        paint::emit_text_font_attrs(ops, font_size, weight, width, slant, &families);
    });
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
    emit_with_sink(sink, |ops| {
        ops.attr_str("x", builder.pos_x());
        ops.attr_str("y", builder.pos_y());
        ops.text_bytes(builder.text_bytes().to_vec());
    });
}
