//! C++/Rust FFI bindings for `skia-rs-svg-writer` (`P5.5` + `P7C.8a` zero-alloc direct streaming).

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_svg_writer::{
    clip::{self, ClipElementKind},
    format,
    paint::{self, GradientDesc, GradientKind, GradientStop, MatrixDesc, PaintDesc},
    text::SvgTextBuilder,
    xml_ops::{DirectXmlWriter, XmlEmitter},
    SvgWriterState,
};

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

#[inline]
unsafe fn copy_to_out(src: &[u8], out: *mut u8, cap: usize) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let n = src.len().min(cap);
    ptr::copy_nonoverlapping(src.as_ptr(), out, n);
    n
}

pub type SkiaRsSvgStreamWriteFn =
    unsafe extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);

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

/// Zero-`XmlOpList` emitter forwarding directly to custom C++ `SkXMLWriter` callbacks.
struct FfiSinkEmitter<'a> {
    sink: &'a SkiaRsSvgXmlSink,
}

impl XmlEmitter for FfiSinkEmitter<'_> {
    #[inline]
    fn start_element(&mut self, name: &'static str) {
        unsafe { with_c_name(name, |c| (self.sink.start_element)(self.sink.ctx, c)) };
    }

    #[inline]
    fn attr_str(&mut self, name: &'static str, value: &str) {
        let vb = value.as_bytes();
        unsafe {
            with_c_name(name, |c| {
                (self.sink.attr_str)(self.sink.ctx, c, vb.as_ptr(), vb.len())
            })
        };
    }

    #[inline]
    fn attr_s32(&mut self, name: &'static str, value: i32) {
        unsafe { with_c_name(name, |c| (self.sink.attr_s32)(self.sink.ctx, c, value)) };
    }

    #[inline]
    fn attr_scalar(&mut self, name: &'static str, value: f32) {
        unsafe { with_c_name(name, |c| (self.sink.attr_scalar)(self.sink.ctx, c, value)) };
    }

    #[inline]
    fn text_bytes(&mut self, bytes: &[u8]) {
        unsafe { (self.sink.text)(self.sink.ctx, bytes.as_ptr(), bytes.len()) };
    }

    #[inline]
    fn end_element(&mut self) {
        unsafe { (self.sink.end_element)(self.sink.ctx) };
    }
}

struct DirectStream {
    writer: DirectXmlWriter,
    write_cb: SkiaRsSvgStreamWriteFn,
    write_ctx: *mut c_void,
}

impl DirectStream {
    const FLUSH_THRESHOLD: usize = 16384;

    #[inline]
    unsafe fn maybe_flush(&mut self) {
        if self.writer.buf_len() >= Self::FLUSH_THRESHOLD {
            self.flush_buf();
        }
    }

    #[inline]
    unsafe fn flush_buf(&mut self) {
        let data = self.writer.as_bytes();
        if !data.is_empty() {
            (self.write_cb)(self.write_ctx, data.as_ptr(), data.len());
            self.writer.clear_buf();
        }
    }

    unsafe fn flush_all(&mut self) {
        self.writer.flush_elements();
        self.flush_buf();
    }
}

pub struct SkiaRsSvgWriterState {
    inner: SvgWriterState,
    text_builder: SvgTextBuilder,
    direct: Option<DirectStream>,
}

/// Dispatches an XML emission closure directly into the buffered Rust `DirectXmlWriter` when
/// attached, or falls back to `FfiSinkEmitter` for custom `SkXMLWriter` subclasses.
#[inline]
unsafe fn emit_with_target<R, F: FnOnce(&mut dyn XmlEmitter) -> R>(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    f: F,
) -> R {
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            let res = f(&mut ds.writer);
            ds.maybe_flush();
            return res;
        }
    }
    if !sink.is_null() {
        let mut emitter = FfiSinkEmitter { sink: &*sink };
        return f(&mut emitter);
    }
    let mut dummy = DirectXmlWriter::new(0);
    f(&mut dummy)
}

/// Same as `emit_with_target`, also providing `&mut SvgWriterState` to `f` without aliasing.
#[inline]
unsafe fn emit_with_state_and_target<R, F: FnOnce(&mut SvgWriterState, &mut dyn XmlEmitter) -> R>(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    f: F,
) -> R {
    let st = &mut *state;
    if let Some(ref mut ds) = st.direct {
        let res = f(&mut st.inner, &mut ds.writer);
        ds.maybe_flush();
        return res;
    }
    if !sink.is_null() {
        let mut emitter = FfiSinkEmitter { sink: &*sink };
        return f(&mut st.inner, &mut emitter);
    }
    let mut dummy = DirectXmlWriter::new(0);
    f(&mut st.inner, &mut dummy)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_writer_state_new() -> *mut SkiaRsSvgWriterState {
    Box::into_raw(Box::new(SkiaRsSvgWriterState {
        inner: SvgWriterState::new(),
        text_builder: SvgTextBuilder::new(0.0, 0.0),
        direct: None,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_state_attach_stream(
    state: *mut SkiaRsSvgWriterState,
    write_cb: Option<SkiaRsSvgStreamWriteFn>,
    write_ctx: *mut c_void,
    xml_flags: u32,
) {
    if state.is_null() {
        return;
    }
    if let Some(cb) = write_cb {
        (*state).direct = Some(DirectStream {
            writer: DirectXmlWriter::new(xml_flags),
            write_cb: cb,
            write_ctx,
        });
    } else {
        (*state).direct = None;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_flush(state: *mut SkiaRsSvgWriterState) {
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            ds.flush_all();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_state_destroy(state: *mut SkiaRsSvgWriterState) {
    if !state.is_null() {
        let mut boxed = Box::from_raw(state);
        if let Some(ref mut ds) = boxed.direct {
            ds.flush_all();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_write_header(state: *mut SkiaRsSvgWriterState) {
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            ds.writer.write_header();
            ds.maybe_flush();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_start_element(
    state: *mut SkiaRsSvgWriterState,
    name: *const u8,
    name_len: usize,
) {
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            ds.writer.start_element_bytes(slice_from_raw(name, name_len));
            ds.maybe_flush();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_attr(
    state: *mut SkiaRsSvgWriterState,
    name: *const u8,
    name_len: usize,
    val: *const u8,
    val_len: usize,
) {
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            let name_s = slice_from_raw(name, name_len);
            let val_s = slice_from_raw(val, val_len);
            #[cfg(target_arch = "x86_64")]
            if val_s.len() >= 32 && std::is_x86_feature_detected!("avx2") {
                ds.writer.attr_bytes_avx2(name_s, val_s);
                ds.maybe_flush();
                return;
            }
            ds.writer.attr_bytes(name_s, val_s, true);
            ds.maybe_flush();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_text(
    state: *mut SkiaRsSvgWriterState,
    text: *const u8,
    text_len: usize,
) {
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            ds.writer.write_text_bytes(slice_from_raw(text, text_len));
            ds.maybe_flush();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_end_element(state: *mut SkiaRsSvgWriterState) {
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            ds.writer.end_element_bytes();
            ds.maybe_flush();
        }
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

impl SkiaRsSvgPaintDesc {
    #[inline]
    fn to_rust(&self) -> PaintDesc {
        PaintDesc {
            style: self.style,
            color: self.color,
            stroke_width: self.stroke_width,
            stroke_cap: self.stroke_cap,
            stroke_join: self.stroke_join,
            stroke_miter: self.stroke_miter,
        }
    }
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
    #[inline]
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
pub unsafe extern "C" fn skia_rs_svg_writer_direct_draw_rect(
    state: *mut SkiaRsSvgWriterState,
    paint_desc: *const SkiaRsSvgPaintDesc,
    matrix_desc: *const SkiaRsSvgMatrixDesc,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    if state.is_null() || paint_desc.is_null() || matrix_desc.is_null() {
        return;
    }
    if let Some(ref mut ds) = (*state).direct {
        let p = (&*paint_desc).to_rust();
        let m = (&*matrix_desc).to_rust();
        paint::emit_leaf_rect_to(&mut ds.writer, &p, &m, x, y, width, height);
        ds.maybe_flush();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_draw_oval(
    state: *mut SkiaRsSvgWriterState,
    paint_desc: *const SkiaRsSvgPaintDesc,
    matrix_desc: *const SkiaRsSvgMatrixDesc,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
) {
    if state.is_null() || paint_desc.is_null() || matrix_desc.is_null() {
        return;
    }
    if let Some(ref mut ds) = (*state).direct {
        let p = (&*paint_desc).to_rust();
        let m = (&*matrix_desc).to_rust();
        paint::emit_leaf_oval_to(&mut ds.writer, &p, &m, cx, cy, rx, ry);
        ds.maybe_flush();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_direct_draw_path(
    state: *mut SkiaRsSvgWriterState,
    paint_desc: *const SkiaRsSvgPaintDesc,
    matrix_desc: *const SkiaRsSvgMatrixDesc,
    d: *const u8,
    d_len: usize,
    is_even_odd: bool,
) {
    if state.is_null() || paint_desc.is_null() || matrix_desc.is_null() {
        return;
    }
    if let Some(ref mut ds) = (*state).direct {
        let p = (&*paint_desc).to_rust();
        let m = (&*matrix_desc).to_rust();
        let d_str = str_from_raw(d, d_len);
        #[cfg(target_arch = "x86_64")]
        if d_str.len() >= 32 && std::is_x86_feature_detected!("avx2") {
            paint::emit_leaf_path_direct_avx2(&mut ds.writer, &p, &m, d_str, is_even_odd);
            ds.maybe_flush();
            return;
        }
        paint::emit_leaf_path_to(&mut ds.writer, &p, &m, d_str, is_even_odd);
        ds.maybe_flush();
    }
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
pub unsafe extern "C" fn skia_rs_svg_writer_color_buf(
    argb: u32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    let mut buf = [0u8; 32];
    let n = format::format_svg_color(argb, &mut buf);
    copy_to_out(&buf[..n], out, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_root_attrs(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    width: i32,
    height: i32,
) {
    emit_with_target(state, sink, |em| {
        paint::emit_root_svg_attrs_to(&mut DynEmitter(em), width, height);
    });
}

/// Thin wrapper allowing `dyn XmlEmitter` to satisfy `E: XmlEmitter`.
struct DynEmitter<'a>(&'a mut dyn XmlEmitter);

impl XmlEmitter for DynEmitter<'_> {
    #[inline]
    fn start_element(&mut self, name: &'static str) {
        self.0.start_element(name);
    }
    #[inline]
    fn attr_str(&mut self, name: &'static str, value: &str) {
        self.0.attr_str(name, value);
    }
    #[inline]
    fn attr_str_safe(&mut self, name: &'static str, value: &str) {
        self.0.attr_str_safe(name, value);
    }
    #[inline]
    fn attr_s32(&mut self, name: &'static str, value: i32) {
        self.0.attr_s32(name, value);
    }
    #[inline]
    fn attr_scalar(&mut self, name: &'static str, value: f32) {
        self.0.attr_scalar(name, value);
    }
    #[inline]
    fn attr_data_uri(&mut self, name: &'static str, bytes: &[u8], is_jpeg: bool) {
        self.0.attr_data_uri(name, bytes, is_jpeg);
    }
    #[inline]
    fn text_bytes(&mut self, bytes: &[u8]) {
        self.0.text_bytes(bytes);
    }
    #[inline]
    fn end_element(&mut self) {
        self.0.end_element();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_paint_and_transform(
    state: *mut SkiaRsSvgWriterState,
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
    let rust_paint = (&*paint_desc).to_rust();
    let m = (&*matrix_desc).to_rust();
    emit_with_target(state, sink, |em| {
        paint::emit_paint_and_transform_attrs_to(
            &mut DynEmitter(em),
            &rust_paint,
            str_from_raw(paint_server, paint_server_len),
            str_from_raw(color_filter, color_filter_len),
            &m,
        );
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_rect_attrs(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    emit_with_target(state, sink, |em| {
        paint::emit_rect_attrs_to(&mut DynEmitter(em), x, y, width, height);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_viewport_reset_rect_attrs(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
) {
    emit_with_target(state, sink, |em| {
        paint::emit_viewport_reset_rect_attrs_to(&mut DynEmitter(em));
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_oval_attrs(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
) {
    emit_with_target(state, sink, |em| {
        paint::emit_oval_attrs_to(&mut DynEmitter(em), cx, cy, rx, ry);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_annotation(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    url: *const u8,
    url_len: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    emit_with_target(state, sink, |em| {
        paint::emit_annotation_to(
            &mut DynEmitter(em),
            str_from_raw(url, url_len),
            x,
            y,
            width,
            height,
        );
    });
    if !state.is_null() {
        if let Some(ref mut ds) = (*state).direct {
            ds.flush_buf();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_color_filter_buf(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    filter_color: u32,
    blend_mode: u32,
    out_url: *mut u8,
    out_cap: usize,
) -> usize {
    if state.is_null() {
        return 0;
    }
    let mut url_buf = [0u8; 40];
    let len_opt = emit_with_state_and_target(state, sink, |st, em| {
        paint::emit_color_filter_to(
            &mut DynEmitter(em),
            &mut st.resources,
            filter_color,
            blend_mode,
            &mut url_buf,
        )
    });
    match len_opt {
        Some(n) => copy_to_out(&url_buf[..n], out_url, out_cap),
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_gradient_def_buf(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    desc: *const SkiaRsSvgGradientDesc,
    out_url: *mut u8,
    out_cap: usize,
) -> usize {
    if state.is_null() || desc.is_null() {
        return 0;
    }
    let d = &*desc;
    if d.stop_colors.is_null() || d.stop_offsets.is_null() {
        return 0;
    }
    let Some(gkind) = GradientKind::from_u32(d.kind) else {
        return 0;
    };
    let colors = slice::from_raw_parts(d.stop_colors, d.stop_count);
    let offsets = slice::from_raw_parts(d.stop_offsets, d.stop_count);

    let mut stack_stops = [GradientStop {
        color: 0,
        offset: 0.0,
    }; 16];
    let mut heap_stops: Vec<GradientStop> = Vec::new();
    let stops: &[GradientStop] = if d.stop_count <= 16 {
        for i in 0..d.stop_count {
            stack_stops[i] = GradientStop {
                color: colors[i],
                offset: offsets[i],
            };
        }
        &stack_stops[..d.stop_count]
    } else {
        heap_stops.reserve(d.stop_count);
        for i in 0..d.stop_count {
            heap_stops.push(GradientStop {
                color: colors[i],
                offset: offsets[i],
            });
        }
        &heap_stops
    };

    let rust_desc = GradientDesc {
        kind: gkind,
        p0: [d.p0_x, d.p0_y],
        p1: [d.p1_x, d.p1_y],
        r0: d.r0,
        r1: d.r1,
        local_matrix: d.local_matrix.to_rust(),
        stops,
    };
    let mut url_buf = [0u8; 40];
    let n = emit_with_state_and_target(state, sink, |st, em| {
        paint::emit_gradient_def_to(&mut DynEmitter(em), &mut st.resources, &rust_desc, &mut url_buf)
    });
    copy_to_out(&url_buf[..n], out_url, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_image_pattern_raw_buf(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    image_width: i32,
    image_height: i32,
    tile_x: u32,
    tile_y: u32,
    img_data: *const u8,
    img_len: usize,
    is_jpeg: bool,
    out_url: *mut u8,
    out_cap: usize,
) -> usize {
    if state.is_null() {
        return 0;
    }
    let mut url_buf = [0u8; 40];
    let n = emit_with_state_and_target(state, sink, |st, em| {
        paint::emit_image_pattern_raw_to(
            &mut DynEmitter(em),
            &mut st.resources,
            image_width,
            image_height,
            tile_x,
            tile_y,
            slice_from_raw(img_data, img_len),
            is_jpeg,
            &mut url_buf,
        )
    });
    copy_to_out(&url_buf[..n], out_url, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_bitmap_def_buf(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    width: i32,
    height: i32,
    png_data: *const u8,
    png_len: usize,
    out_href: *mut u8,
    out_cap: usize,
) -> usize {
    if state.is_null() {
        return 0;
    }
    let mut href_buf = [0u8; 40];
    let n = emit_with_state_and_target(state, sink, |st, em| {
        paint::emit_bitmap_def_to(
            &mut DynEmitter(em),
            &mut st.resources,
            width,
            height,
            slice_from_raw(png_data, png_len),
            &mut href_buf,
        )
    });
    copy_to_out(&href_buf[..n], out_href, out_cap)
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
pub unsafe extern "C" fn skia_rs_svg_writer_emit_clip_path_def_buf(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    elem: *const SkiaRsSvgClipElemDesc,
    out_url: *mut u8,
    out_cap: usize,
) -> usize {
    if elem.is_null() {
        return 0;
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
    let mut url_buf = [0u8; 40];
    let n = emit_with_target(state, sink, |em| {
        clip::emit_clip_path_def_to(&mut DynEmitter(em), e.gen_id, elem_kind, &mut url_buf)
    });
    copy_to_out(&url_buf[..n], out_url, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_text_font_attrs(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    font_size: f32,
    weight: i32,
    width: i32,
    slant: u32,
    family_ptrs: *const *const u8,
    family_lens: *const usize,
    family_count: usize,
) {
    let mut stack_fams = [""; 8];
    let mut heap_fams: Vec<&str> = Vec::new();
    let families: &[&str] = if family_ptrs.is_null() || family_lens.is_null() || family_count == 0 {
        &[]
    } else if family_count <= 8 {
        let ptrs = slice::from_raw_parts(family_ptrs, family_count);
        let lens = slice::from_raw_parts(family_lens, family_count);
        for i in 0..family_count {
            stack_fams[i] = str_from_raw(ptrs[i], lens[i]);
        }
        &stack_fams[..family_count]
    } else {
        let ptrs = slice::from_raw_parts(family_ptrs, family_count);
        let lens = slice::from_raw_parts(family_lens, family_count);
        heap_fams.reserve(family_count);
        for i in 0..family_count {
            heap_fams.push(str_from_raw(ptrs[i], lens[i]));
        }
        &heap_fams
    };
    emit_with_target(state, sink, |em| {
        paint::emit_text_font_attrs_to(
            &mut DynEmitter(em),
            font_size,
            weight,
            width,
            slant,
            families,
        );
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_writer_emit_text_run(
    state: *mut SkiaRsSvgWriterState,
    sink: *const SkiaRsSvgXmlSink,
    origin_x: f32,
    origin_y: f32,
    unichars: *const i32,
    positions_xy: *const f32,
    count: usize,
) {
    let mut local_builder;
    let builder: &mut SvgTextBuilder = if !state.is_null() {
        let tb = &mut (*state).text_builder;
        tb.reset(origin_x, origin_y);
        tb
    } else {
        local_builder = SvgTextBuilder::new(origin_x, origin_y);
        &mut local_builder
    };

    if !unichars.is_null() && !positions_xy.is_null() && count > 0 {
        let chars = slice::from_raw_parts(unichars, count);
        let coords = slice::from_raw_parts(positions_xy, count * 2);
        for i in 0..count {
            builder.append_unichar(chars[i], coords[2 * i], coords[2 * i + 1]);
        }
    }

    if !state.is_null() {
        let st = &mut *state;
        if let Some(ref mut ds) = st.direct {
            ds.writer.attr_str_safe("x", st.text_builder.pos_x());
            ds.writer.attr_str_safe("y", st.text_builder.pos_y());
            ds.writer.write_text_bytes(st.text_builder.text_bytes());
            ds.maybe_flush();
            return;
        }
        if !sink.is_null() {
            let mut em = FfiSinkEmitter { sink: &*sink };
            em.attr_str("x", st.text_builder.pos_x());
            em.attr_str("y", st.text_builder.pos_y());
            em.text_bytes(st.text_builder.text_bytes());
        }
        return;
    }

    if !sink.is_null() {
        let mut em = FfiSinkEmitter { sink: &*sink };
        em.attr_str("x", builder.pos_x());
        em.attr_str("y", builder.pos_y());
        em.text_bytes(builder.text_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "x86_64")]
    use skia_rs_svg_writer::xml_ops;

    #[test]
    fn svg_writer_markup_scan_avx2_vs_scalar_lengths_0_to_99() {
        #[cfg(target_arch = "x86_64")]
        {
            if !std::is_x86_feature_detected!("avx2") {
                return;
            }
            unsafe {
                for len in 0..=99 {
                    let clean = vec![b'M'; len];
                    assert_eq!(xml_ops::find_first_markup_byte_avx2(&clean), None);
                    for &ch in &[b'<', b'>', b'&'] {
                        for pos in 0..len {
                            let mut buf = clean.clone();
                            buf[pos] = ch;
                            assert_eq!(
                                xml_ops::find_first_markup_byte_avx2(&buf),
                                xml_ops::find_first_markup_byte_scalar(&buf),
                                "len={len} pos={pos} ch={ch}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn svg_writer_direct_stream_end_to_end_ffi() {
        unsafe extern "C" fn collect_cb(ctx: *mut c_void, data: *const u8, len: usize) {
            let out = &mut *(ctx as *mut Vec<u8>);
            out.extend_from_slice(slice::from_raw_parts(data, len));
        }

        let mut output: Vec<u8> = Vec::new();
        unsafe {
            let state = skia_rs_svg_writer_state_new();
            skia_rs_svg_writer_state_attach_stream(
                state,
                Some(collect_cb),
                (&mut output as *mut Vec<u8>) as *mut c_void,
                1, // no pretty
            );
            skia_rs_svg_writer_direct_write_header(state);
            skia_rs_svg_writer_direct_start_element(state, b"svg".as_ptr(), 3);
            skia_rs_svg_writer_emit_root_attrs(state, ptr::null(), 100, 200);
            let paint = SkiaRsSvgPaintDesc {
                style: 0,
                color: 0xFFFF_0000,
                stroke_width: 0.0,
                stroke_cap: 0,
                stroke_join: 0,
                stroke_miter: 4.0,
            };
            let mx = SkiaRsSvgMatrixDesc {
                type_mask: 0,
                sx: 1.0,
                ky: 0.0,
                kx: 0.0,
                sy: 1.0,
                tx: 0.0,
                ty: 0.0,
            };
            skia_rs_svg_writer_direct_draw_rect(state, &paint, &mx, 10.0, 20.0, 30.0, 40.0);
            let d = b"M0 0 L10 20 L30 40 L50 60 L70 80 L90 100 Z";
            skia_rs_svg_writer_direct_draw_path(state, &paint, &mx, d.as_ptr(), d.len(), true);
            skia_rs_svg_writer_direct_end_element(state);
            skia_rs_svg_writer_state_destroy(state);
        }
        assert_eq!(
            std::str::from_utf8(&output).unwrap(),
            concat!(
                "<?xml version=\"1.0\" encoding=\"utf-8\" ?>",
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"100\" height=\"200\">",
                "<rect fill=\"red\" x=\"10\" y=\"20\" width=\"30\" height=\"40\"/>",
                "<path fill=\"red\" d=\"M0 0 L10 20 L30 40 L50 60 L70 80 L90 100 Z\" fill-rule=\"evenodd\"/>",
                "</svg>"
            )
        );
    }
}
