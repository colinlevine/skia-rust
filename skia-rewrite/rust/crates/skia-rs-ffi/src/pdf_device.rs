//! C++/Rust FFI bindings for `skia-rs-pdf-device` (`P5.5.4`: thinned PDF device
//! and document bridge with Rust-owned `PdfDocumentState` and `GraphicStackState`,
//! direct `zlib` bitmap compression, and full Rust gradient/page-tree/catalog/footer emission).

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_pdf_core::{metadata::DateTime, types::SliceSink};
use skia_rs_pdf_device::{
    bitmap::{self, StreamFormat},
    device::{self, CompositePlan, GlyphPositioner},
    document::{self, PageGeometry, PdfDocumentState},
    form_xobject,
    gradient::GradientType,
    shader::{self, FallbackShaderParams, ImageShaderLayout},
    stack_state::{self, ClipRectElement, GraphicStackState, Rect, StackEntry},
};

use crate::pdf_core::SkiaRsPdfStructTree;

#[inline]
fn has_avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

// ============================================================================
// Owned byte buffer, slice helper & callback types
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfDevBytes { pub ptr: *mut u8, pub len: usize, pub cap: usize }

impl SkiaRsPdfDevBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self { ptr: v.as_mut_ptr(), len: v.len(), cap: v.capacity() };
        std::mem::forget(v);
        out
    }
    fn from_string(s: String) -> Self { Self::from_vec(s.into_bytes()) }
    fn empty() -> Self { Self { ptr: ptr::null_mut(), len: 0, cap: 0 } }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bytes_free(bytes: SkiaRsPdfDevBytes) {
    if !bytes.ptr.is_null() && bytes.cap > 0 {
        drop(Vec::from_raw_parts(bytes.ptr, bytes.len, bytes.cap));
    }
}

#[inline]
unsafe fn raw_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 { &[] } else { slice::from_raw_parts(ptr, len) }
}

pub type SkiaRsPdfDevReserveRefCb = extern "C" fn(ctx: *mut c_void) -> i32;
pub type SkiaRsPdfDevEmitRawCb = extern "C" fn(ctx: *mut c_void, ref_num: i32, data: *const u8, len: usize);
pub type SkiaRsPdfDevEmitRawNewCb = extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize) -> i32;
pub type SkiaRsPdfDevEmitStreamCb = extern "C" fn(
    ctx: *mut c_void, dict_ptr: *const u8, dict_len: usize, data_ptr: *const u8, data_len: usize, compress: bool,
) -> i32;
pub type SkiaRsPdfDevWriteCb = extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);
pub type SkiaRsPdfDevStructParentKeyCb = extern "C" fn(ctx: *mut c_void, elem_id: i32, content_item_ref: i32) -> i32;

// ============================================================================
// 1. Rust-Owned Document State (OffsetMap, GS/Gradient Caches, Pages, Catalog)
// ============================================================================

pub struct SkiaRsPdfDocState(PdfDocumentState);

#[no_mangle] pub extern "C" fn skia_rs_pdf_doc_state_new() -> *mut SkiaRsPdfDocState {
    Box::into_raw(Box::new(SkiaRsPdfDocState(PdfDocumentState::new())))
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_state_free(doc: *mut SkiaRsPdfDocState) {
    if !doc.is_null() { drop(Box::from_raw(doc)); }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_mark_start_of_document(doc: *mut SkiaRsPdfDocState, bytes: usize) {
    if !doc.is_null() { (*doc).0.offset_map.mark_start_of_document(bytes); }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_mark_start_of_object(doc: *mut SkiaRsPdfDocState, r: i32, bytes: usize) {
    if !doc.is_null() { (*doc).0.offset_map.mark_start_of_object(r, bytes); }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_next_font_subset_tag(doc: *mut SkiaRsPdfDocState, out_tag7: *mut u8) {
    if !doc.is_null() && !out_tag7.is_null() {
        slice::from_raw_parts_mut(out_tag7, 7).copy_from_slice(&(*doc).0.next_subset_tag());
    }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_push_page_ref(doc: *mut SkiaRsPdfDocState, page_ref: i32) {
    if !doc.is_null() { (*doc).0.page_refs.push(page_ref); }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_get_page_ref(doc: *const SkiaRsPdfDocState, i: usize) -> i32 {
    if doc.is_null() { return -1; }
    (&*doc).0.page_refs.get(i).copied().unwrap_or(-1)
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_current_page_index(doc: *const SkiaRsPdfDocState) -> usize {
    if doc.is_null() { 0 } else { (*doc).0.pages.len() }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_page_count(doc: *const SkiaRsPdfDocState) -> usize {
    if doc.is_null() { 0 } else { (*doc).0.page_refs.len() }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_has_pages(doc: *const SkiaRsPdfDocState) -> bool {
    !doc.is_null() && !(*doc).0.pages.is_empty()
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_add_named_dest(
    doc: *mut SkiaRsPdfDocState, name: *const u8, len: usize, x: f32, y: f32, page_ref: i32,
) {
    if !doc.is_null() { (*doc).0.add_named_destination(raw_slice(name, len), x, y, page_ref); }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_doc_add_page_link(
    doc: *mut SkiaRsPdfDocState, kind: i32, data: *const u8, len: usize,
    l: f32, t: f32, r: f32, b: f32, elem_id: i32,
) {
    if !doc.is_null() { (*doc).0.add_page_link(kind, raw_slice(data, len), [l, t, r, b], elem_id); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_doc_get_graphic_state(
    doc: *mut SkiaRsPdfDocState, style: i32, alpha: f32, stroke_w: f32, stroke_miter: f32,
    cap: u8, join: u8, blend: i32, emit_new: Option<SkiaRsPdfDevEmitRawNewCb>, ctx: *mut c_void,
) -> i32 {
    let Some(emit) = emit_new else { return -1; };
    if doc.is_null() { return -1; }
    (*doc).0.get_graphic_state_for_paint(style, alpha, stroke_w, stroke_miter, cap, join, blend,
        &mut |b| emit(ctx, b.as_ptr(), b.len()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_doc_get_smask_gs(
    doc: *mut SkiaRsPdfDocState, smask_ref: i32, invert: bool, mode: i32,
    emit_new: Option<SkiaRsPdfDevEmitRawNewCb>, emit_stream: Option<SkiaRsPdfDevEmitStreamCb>, ctx: *mut c_void,
) -> i32 {
    let (Some(en), Some(es)) = (emit_new, emit_stream) else { return -1; };
    if doc.is_null() { return -1; }
    (*doc).0.get_smask_graphic_state(smask_ref, invert, mode,
        &mut |b| en(ctx, b.as_ptr(), b.len()),
        &mut |d, p, c| es(ctx, d.as_ptr(), d.len(), p.as_ptr(), p.len(), c))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_doc_get_no_smask_gs(
    doc: *mut SkiaRsPdfDocState, emit_new: Option<SkiaRsPdfDevEmitRawNewCb>, ctx: *mut c_void,
) -> i32 {
    let Some(en) = emit_new else { return -1; };
    if doc.is_null() { return -1; }
    (*doc).0.get_no_smask_graphic_state(&mut |b| en(ctx, b.as_ptr(), b.len()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_doc_make_gradient_shader(
    doc: *mut SkiaRsPdfDocState, grad_type: i32, colors_rgba4: *const f32, offsets: *const f32,
    color_count: usize, pts4: *const f32, radii2: *const f32, tile_mode: i32, premul: bool,
    canvas_mat9: *const f32, shader_mat9: *const f32, bbox4: *const i32,
    is_opaque: bool, rasterize_alpha: bool,
    emit_new: Option<SkiaRsPdfDevEmitRawNewCb>, emit_stream: Option<SkiaRsPdfDevEmitStreamCb>, ctx: *mut c_void,
) -> i32 {
    let (Some(en), Some(es)) = (emit_new, emit_stream) else { return -1; };
    if doc.is_null() || colors_rgba4.is_null() || offsets.is_null() || color_count == 0
        || pts4.is_null() || radii2.is_null() || canvas_mat9.is_null() || shader_mat9.is_null() || bbox4.is_null() {
        return -1;
    }
    let colors = slice::from_raw_parts(colors_rgba4 as *const [f32; 4], color_count);
    let stops = slice::from_raw_parts(offsets, color_count);
    let (p, r, bb) = (slice::from_raw_parts(pts4, 4), slice::from_raw_parts(radii2, 2), slice::from_raw_parts(bbox4, 4));
    let (mut cm, mut sm) = ([0.0f32; 9], [0.0f32; 9]);
    cm.copy_from_slice(slice::from_raw_parts(canvas_mat9, 9));
    sm.copy_from_slice(slice::from_raw_parts(shader_mat9, 9));
    (*doc).0.make_gradient_shader(
        GradientType::from_i32(grad_type), colors, stops, [[p[0], p[1]], [p[2], p[3]]], [r[0], r[1]],
        tile_mode, premul, cm, sm, [bb[0], bb[1], bb[2], bb[3]], is_opaque, rasterize_alpha,
        &mut |b| en(ctx, b.as_ptr(), b.len()),
        &mut |d, pl, c| es(ctx, d.as_ptr(), d.len(), pl.as_ptr(), pl.len(), c),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_doc_end_page(
    doc: *mut SkiaRsPdfDocState, media_w: f32, media_h: f32,
    res_ptr: *const u8, res_len: usize, content_ptr: *const u8, content_len: usize, struct_parents_key: i32,
    spk_cb: Option<SkiaRsPdfDevStructParentKeyCb>, reserve_cb: Option<SkiaRsPdfDevReserveRefCb>,
    emit_raw_cb: Option<SkiaRsPdfDevEmitRawCb>, emit_stream_cb: Option<SkiaRsPdfDevEmitStreamCb>, ctx: *mut c_void,
) {
    let (Some(reserve), Some(emit_raw), Some(emit_stream)) = (reserve_cb, emit_raw_cb, emit_stream_cb) else { return; };
    if doc.is_null() { return; }
    (*doc).0.end_page(
        media_w, media_h, raw_slice(res_ptr, res_len).to_vec(), raw_slice(content_ptr, content_len), struct_parents_key,
        &mut |e, r| spk_cb.map(|cb| cb(ctx, e, r)).unwrap_or(-1),
        &mut || reserve(ctx),
        &mut |r, b| emit_raw(ctx, r, b.as_ptr(), b.len()),
        &mut |d, pl, c| emit_stream(ctx, d.as_ptr(), d.len(), pl.as_ptr(), pl.len(), c),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_doc_close_emit_catalog(
    doc: *mut SkiaRsPdfDocState, struct_tree: *mut SkiaRsPdfStructTree,
    is_pdfa: bool, xmp_ref: i32, has_title: bool, lang_ptr: *const u8, lang_len: usize,
    reserve_cb: Option<SkiaRsPdfDevReserveRefCb>, emit_raw_cb: Option<SkiaRsPdfDevEmitRawCb>,
    emit_stream_cb: Option<SkiaRsPdfDevEmitStreamCb>, ctx: *mut c_void,
) -> i32 {
    let (Some(reserve), Some(emit_raw), Some(emit_stream)) = (reserve_cb, emit_raw_cb, emit_stream_cb) else { return -1; };
    if doc.is_null() { return -1; }
    (*doc).0.close_emit_catalog(
        is_pdfa, xmp_ref, has_title, raw_slice(lang_ptr, lang_len),
        &mut |page_refs| {
            if struct_tree.is_null() { return (-1, -1, Vec::new()); }
            let st = &mut (*struct_tree).0;
            let root = st.emit_struct_tree_root_raw(page_refs, &mut || reserve(ctx), &mut |r, b| emit_raw(ctx, r, b.as_ptr(), b.len()));
            let outline = if root >= 0 {
                st.make_outline_raw(page_refs, &mut || reserve(ctx), &mut |r, b| emit_raw(ctx, r, b.as_ptr(), b.len()))
            } else { -1 };
            (root, outline, st.root_language().to_vec())
        },
        &mut || reserve(ctx),
        &mut |r, b| emit_raw(ctx, r, b.as_ptr(), b.len()),
        &mut |d, pl, c| emit_stream(ctx, d.as_ptr(), d.len(), pl.as_ptr(), pl.len(), c),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_doc_format_footer(
    doc: *const SkiaRsPdfDocState, cur_bytes: usize, info_ref: i32, catalog_ref: i32,
    has_uuid: bool, uuid16: *const u8,
) -> SkiaRsPdfDevBytes {
    if doc.is_null() { return SkiaRsPdfDevBytes::empty(); }
    let uuid = (has_uuid && !uuid16.is_null()).then(|| {
        let mut u = [0u8; 16]; ptr::copy_nonoverlapping(uuid16, u.as_mut_ptr(), 16); u
    });
    SkiaRsPdfDevBytes::from_vec((*doc).0.format_footer(cur_bytes, info_ref, catalog_ref, uuid))
}

// ============================================================================
// 2. Rust-Owned SkPDFGraphicStackState (Zero-Alloc Stack Buffer Streaming)
// ============================================================================

pub struct SkiaRsPdfDevStack(GraphicStackState);

#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_stack_new() -> *mut SkiaRsPdfDevStack {
    Box::into_raw(Box::new(SkiaRsPdfDevStack(GraphicStackState::new())))
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_stack_free(s: *mut SkiaRsPdfDevStack) {
    if !s.is_null() { drop(Box::from_raw(s)); }
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_stack_reset(s: *mut SkiaRsPdfDevStack) {
    if !s.is_null() { (*s).0.reset(); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_drain_buf(
    s: *mut SkiaRsPdfDevStack,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if s.is_null() || out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    (*s).0.drain_stack_into(&mut sink);
    sink.len()
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_update(
    s: *mut SkiaRsPdfDevStack,
    gen_id: u32,
    mat9: *const f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    text_scale_x: f32,
    shader_idx: i32,
    gs_idx: i32,
    out_buf: *mut u8,
    out_cap: usize,
    out_needs_clip: *mut bool,
) -> usize {
    if s.is_null() || mat9.is_null() || out_buf.is_null() || out_cap == 0 {
        if !out_needs_clip.is_null() { *out_needs_clip = false; }
        return 0;
    }
    let mut matrix = [0.0f32; 9];
    matrix.copy_from_slice(slice::from_raw_parts(mat9, 9));
    let entry = StackEntry {
        matrix,
        clip_stack_gen_id: gen_id,
        color: [r, g, b, a],
        text_scale_x,
        shader_index: shader_idx,
        graphic_state_index: gs_idx,
    };
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    let needs = (*s).0.update_fused_into(gen_id, &matrix, &entry, &mut sink);
    if !out_needs_clip.is_null() { *out_needs_clip = needs; }
    sink.len()
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_update_matrix_and_state_buf(
    s: *mut SkiaRsPdfDevStack,
    mat9: *const f32,
    gen_id: u32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    text_scale_x: f32,
    shader_idx: i32,
    gs_idx: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if s.is_null() || mat9.is_null() || out_buf.is_null() || out_cap == 0 { return 0; }
    let mut matrix = [0.0f32; 9];
    matrix.copy_from_slice(slice::from_raw_parts(mat9, 9));
    let entry = StackEntry {
        matrix,
        clip_stack_gen_id: gen_id,
        color: [r, g, b, a],
        text_scale_x,
        shader_index: shader_idx,
        graphic_state_index: gs_idx,
    };
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    (*s).0.update_matrix_and_drawing_state_into(&matrix, &entry, &mut sink);
    sink.len()
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SkiaRsPdfDevClipRectElement {
    pub elem_type: i32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub is_replace_op: bool,
    pub is_intersect_op: bool,
}

const _: () = {
    assert!(core::mem::size_of::<SkiaRsPdfDevClipRectElement>() == core::mem::size_of::<ClipRectElement>());
    assert!(core::mem::align_of::<SkiaRsPdfDevClipRectElement>() == core::mem::align_of::<ClipRectElement>());
};

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_is_simple_rect_clip(
    elems: *const SkiaRsPdfDevClipRectElement,
    count: usize,
    bounds: Rect,
    out_rect: *mut Rect,
) -> bool {
    let slice = raw_slice(elems as *const ClipRectElement, count);
    match stack_state::is_simple_rect_clip(slice, bounds) {
        Some(r) => { if !out_rect.is_null() { *out_rect = r; } true }
        None => false,
    }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_append_rect_clip_buf(
    rect: Rect,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    stack_state::append_rect_clip_into(rect, &mut sink);
    sink.len()
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_append_clip_op_for_fill_type_buf(
    fill: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    stack_state::append_clip_op_for_fill_type_into(fill, &mut sink);
    sink.len()
}

// ============================================================================
// 3. SkPDFFormXObject & 4. SkPDFBitmap (direct zlib compression)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_form_xobject_dict(
    inv_mat9: *const f32, box_ptr: *const u8, box_len: usize,
    res_ptr: *const u8, res_len: usize, struct_parents_key: i32, color_space: *const c_char,
) -> SkiaRsPdfDevBytes {
    let mut m = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    if !inv_mat9.is_null() { m.copy_from_slice(slice::from_raw_parts(inv_mat9, 9)); }
    let cs = (!color_space.is_null()).then(|| std::ffi::CStr::from_ptr(color_space).to_str().ok()).flatten();
    SkiaRsPdfDevBytes::from_vec(form_xobject::serialize_form_xobject_dict(
        &m, raw_slice(box_ptr, box_len).to_vec(), raw_slice(res_ptr, res_len).to_vec(), struct_parents_key, cs,
    ))
}

#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_bitmap_icc_mismatch(icc_ch: i32, exp_ch: i32) -> bool {
    bitmap::icc_channel_mismatch(icc_ch, exp_ch)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_classify_jpeg(
    jw: i32, jh: i32, ew: i32, eh: i32, enc_color: i32, top_left: bool, out_ch: *mut i32,
) -> *const c_char {
    match bitmap::classify_jpeg_passthrough(jw, jh, ew, eh, enc_color, top_left) {
        Some((ch, cs)) => {
            if !out_ch.is_null() { *out_ch = ch; }
            if cs == "DeviceRGB" { c"DeviceRGB".as_ptr() } else { c"DeviceGray".as_ptr() }
        }
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_jpeg_dict(
    w: i32, h: i32, is_rgb: bool, icc_ref: i32, len: usize,
) -> SkiaRsPdfDevBytes {
    SkiaRsPdfDevBytes::from_vec(bitmap::serialize_image_stream_dict(
        w, h, if is_rgb { "DeviceRGB" } else { "DeviceGray" }, icc_ref, -1, len, StreamFormat::Dct,
    ))
}

#[cfg(feature = "zlib")]
mod zlib_stream {
    use skia_rs_pdf_core::deflate::{DeflateBuffer, OUTPUT_BUFFER_SIZE};
    use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
    use std::ptr;

    const Z_NO_FLUSH: c_int = 0;
    const Z_FINISH: c_int = 4;
    const Z_OK: c_int = 0;
    const Z_STREAM_END: c_int = 1;
    const Z_DEFLATED: c_int = 8;
    const Z_DEFAULT_STRATEGY: c_int = 0;
    const ZLIB_VERSION: *const c_char = c"1.3.0.1-motley".as_ptr();

    #[repr(C)]
    struct ZStream {
        next_in: *const u8,
        avail_in: c_uint,
        total_in: c_ulong,
        next_out: *mut u8,
        avail_out: c_uint,
        total_out: c_ulong,
        msg: *const c_char,
        state: *mut c_void,
        zalloc: Option<extern "C" fn(*mut c_void, c_uint, c_uint) -> *mut c_void>,
        zfree: Option<extern "C" fn(*mut c_void, *mut c_void)>,
        opaque: *mut c_void,
        data_type: c_int,
        adler: c_ulong,
        reserved: c_ulong,
    }

    impl ZStream {
        fn zeroed() -> Self {
            Self {
                next_in: ptr::null(),
                avail_in: 0,
                total_in: 0,
                next_out: ptr::null_mut(),
                avail_out: 0,
                total_out: 0,
                msg: ptr::null(),
                state: ptr::null_mut(),
                zalloc: None,
                zfree: None,
                opaque: ptr::null_mut(),
                data_type: 0,
                adler: 0,
                reserved: 0,
            }
        }
    }

    extern "C" {
        fn Cr_z_deflateInit2_(
            strm: *mut ZStream,
            level: c_int,
            method: c_int,
            window_bits: c_int,
            mem_level: c_int,
            strategy: c_int,
            version: *const c_char,
            stream_size: c_int,
        ) -> c_int;
        fn Cr_z_deflate(strm: *mut ZStream, flush: c_int) -> c_int;
        fn Cr_z_deflateEnd(strm: *mut ZStream) -> c_int;
    }

    unsafe fn do_deflate_chunk(
        strm: &mut ZStream,
        out_buf: &mut [u8; OUTPUT_BUFFER_SIZE],
        flush: c_int,
        input: &[u8],
        total_out: &mut usize,
        on_out: &mut impl FnMut(&[u8]),
    ) {
        strm.next_in = input.as_ptr();
        strm.avail_in = input.len() as c_uint;
        loop {
            strm.next_out = out_buf.as_mut_ptr();
            strm.avail_out = out_buf.len() as c_uint;
            let ret = Cr_z_deflate(strm, flush);
            debug_assert!(strm.msg.is_null());
            let produced = out_buf.len() - (strm.avail_out as usize);
            if produced > 0 {
                *total_out += produced;
                on_out(&out_buf[..produced]);
            }
            if (strm.avail_in == 0 && strm.avail_out != 0) || ret == Z_STREAM_END || ret < 0 {
                debug_assert!(if flush == Z_FINISH { ret == Z_STREAM_END } else { ret == Z_OK });
                break;
            }
        }
    }

    /// Zero-allocation streaming zlib deflater matching `SkDeflateWStream` bit-for-bit:
    /// flushes compressed chunks directly to caller sink without growing a `Vec<u8>`.
    pub struct ZlibDeflater {
        buf: DeflateBuffer,
        strm: Box<ZStream>,
        out_buf: [u8; OUTPUT_BUFFER_SIZE],
        total_out: usize,
        z_initialized: bool,
    }

    impl ZlibDeflater {
        pub fn new(level: i32) -> Self {
            let buf = DeflateBuffer::new(true, level, false);
            let mut strm = Box::new(ZStream::zeroed());
            let rc = unsafe {
                Cr_z_deflateInit2_(
                    &mut *strm,
                    level as c_int,
                    Z_DEFLATED,
                    buf.window_bits() as c_int,
                    8,
                    Z_DEFAULT_STRATEGY,
                    ZLIB_VERSION,
                    std::mem::size_of::<ZStream>() as c_int,
                )
            };
            debug_assert_eq!(rc, Z_OK);
            Self {
                buf,
                strm,
                out_buf: [0u8; OUTPUT_BUFFER_SIZE],
                total_out: 0,
                z_initialized: rc == Z_OK,
            }
        }

        pub fn write(&mut self, data: &[u8], mut on_out: impl FnMut(&[u8])) {
            if !self.z_initialized || data.is_empty() {
                return;
            }
            let strm = &mut *self.strm;
            let out_buf = &mut self.out_buf;
            let total_out = &mut self.total_out;
            self.buf.write(data, |chunk| unsafe {
                do_deflate_chunk(strm, out_buf, Z_NO_FLUSH, chunk, total_out, &mut on_out);
            });
        }

        pub fn finish(mut self, mut on_out: impl FnMut(&[u8])) -> usize {
            if self.z_initialized {
                let strm = &mut *self.strm;
                let out_buf = &mut self.out_buf;
                let total_out = &mut self.total_out;
                self.buf.finalize(|chunk| unsafe {
                    do_deflate_chunk(strm, out_buf, Z_FINISH, chunk, total_out, &mut on_out);
                });
                unsafe {
                    let _ = Cr_z_deflateEnd(&mut *self.strm);
                }
                self.z_initialized = false;
            }
            self.total_out
        }
    }

    impl Drop for ZlibDeflater {
        fn drop(&mut self) {
            if self.z_initialized {
                unsafe {
                    let _ = Cr_z_deflateEnd(&mut *self.strm);
                }
                self.z_initialized = false;
            }
        }
    }
}

#[cfg(not(feature = "zlib"))]
mod zlib_stream {
    pub struct ZlibDeflater {
        total_out: usize,
    }

    impl ZlibDeflater {
        pub fn new(_level: i32) -> Self {
            Self { total_out: 0 }
        }

        pub fn write(&mut self, data: &[u8], mut on_out: impl FnMut(&[u8])) {
            if !data.is_empty() {
                on_out(data);
                self.total_out += data.len();
            }
        }

        pub fn finish(self, _on_out: impl FnMut(&[u8])) -> usize {
            self.total_out
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_is_all_opaque_u32(
    pixels: *const u8,
    pixel_count: usize,
) -> bool {
    if pixels.is_null() || pixel_count == 0 {
        return true;
    }
    let px = slice::from_raw_parts(pixels as *const u32, pixel_count);
    #[cfg(target_arch = "x86_64")]
    if has_avx2() {
        return bitmap::is_all_opaque_u32_avx2(px);
    }
    bitmap::is_all_opaque_u32(px)
}

#[inline]
unsafe fn dispatch_extract_rgb(
    color_kind: i32,
    px: &[u32],
    w: usize,
    h: usize,
    is_opaque: bool,
    mut on_chunk: impl FnMut(&[u8]),
) {
    let is_rgba = color_kind == 3;
    #[cfg(target_arch = "x86_64")]
    if has_avx2() {
        match (is_rgba, is_opaque) {
            (false, true) => bitmap::extract_bgra_rgb_chunks_opaque_avx2(px, on_chunk),
            (true, true) => bitmap::extract_rgba_rgb_chunks_opaque_avx2(px, on_chunk),
            (false, false) => bitmap::extract_bgra_rgb_chunks_avx2(px, w, h, on_chunk),
            (true, false) => bitmap::extract_rgba_rgb_chunks_avx2(px, w, h, on_chunk),
        }
        return;
    }
    match (is_rgba, is_opaque) {
        (false, true) => bitmap::extract_bgra_rgb_chunks_opaque(px, &mut on_chunk),
        (true, true) => bitmap::extract_rgba_rgb_chunks_opaque(px, &mut on_chunk),
        (false, false) => bitmap::extract_bgra_rgb_chunks(px, w, h, &mut on_chunk),
        (true, false) => bitmap::extract_rgba_rgb_chunks(px, w, h, &mut on_chunk),
    }
}

#[inline]
unsafe fn dispatch_extract_alpha(px: &[u32], mut on_chunk: impl FnMut(&[u8])) {
    #[cfg(target_arch = "x86_64")]
    if has_avx2() {
        bitmap::extract_bgra_alpha_chunks_avx2(px, on_chunk);
        return;
    }
    bitmap::extract_bgra_alpha_chunks(px, &mut on_chunk);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_encode_main_stream(
    color_kind: i32,
    pixels: *const u8,
    w: i32,
    h: i32,
    is_opaque: bool,
    comp_level: i32,
    icc_ref: i32,
    smask_ref: i32,
    write_cb: Option<SkiaRsPdfDevWriteCb>,
    write_ctx: *mut c_void,
    out_dict: *mut SkiaRsPdfDevBytes,
) -> usize {
    let (wu, hu) = (w.max(0) as usize, h.max(0) as usize);
    let n_px = wu.saturating_mul(hu);
    let fmt = StreamFormat::from_compression_level(comp_level);
    let mut emit_out = |chunk: &[u8]| {
        if let Some(cb) = write_cb {
            if !chunk.is_empty() {
                cb(write_ctx, chunk.as_ptr(), chunk.len());
            }
        }
    };

    let (cs, main_len): (&'static str, usize) = if fmt == StreamFormat::Flate {
        let mut deflater = zlib_stream::ZlibDeflater::new(comp_level);
        let cs = match color_kind {
            0 => {
                bitmap::emit_zero_chunks(n_px, |c| deflater.write(c, &mut emit_out));
                "DeviceGray"
            }
            1 => {
                deflater.write(raw_slice(pixels, n_px), &mut emit_out);
                "DeviceGray"
            }
            _ => {
                if !pixels.is_null() && n_px > 0 {
                    let px = slice::from_raw_parts(pixels as *const u32, n_px);
                    dispatch_extract_rgb(color_kind, px, wu, hu, is_opaque, |c| {
                        deflater.write(c, &mut emit_out)
                    });
                }
                "DeviceRGB"
            }
        };
        let len = deflater.finish(&mut emit_out);
        (cs, len)
    } else {
        match color_kind {
            0 => {
                if write_cb.is_some() {
                    bitmap::emit_zero_chunks(n_px, &mut emit_out);
                }
                ("DeviceGray", n_px)
            }
            1 => {
                let s = raw_slice(pixels, n_px);
                emit_out(s);
                ("DeviceGray", s.len())
            }
            _ => {
                let len = if !pixels.is_null() && n_px > 0 {
                    if write_cb.is_some() {
                        let px = slice::from_raw_parts(pixels as *const u32, n_px);
                        dispatch_extract_rgb(color_kind, px, wu, hu, is_opaque, &mut emit_out);
                    }
                    n_px * 3
                } else {
                    0
                };
                ("DeviceRGB", len)
            }
        }
    };

    if !out_dict.is_null() {
        let dict =
            bitmap::serialize_image_stream_dict(w, h, cs, icc_ref, smask_ref, main_len, fmt);
        *out_dict = SkiaRsPdfDevBytes::from_vec(dict);
    }
    main_len
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_encode_alpha_stream(
    color_kind: i32,
    pixels: *const u8,
    w: i32,
    h: i32,
    comp_level: i32,
    write_cb: Option<SkiaRsPdfDevWriteCb>,
    write_ctx: *mut c_void,
    out_dict: *mut SkiaRsPdfDevBytes,
) -> usize {
    let (wu, hu) = (w.max(0) as usize, h.max(0) as usize);
    let n_px = wu.saturating_mul(hu);
    let fmt = StreamFormat::from_compression_level(comp_level);
    let mut emit_out = |chunk: &[u8]| {
        if let Some(cb) = write_cb {
            if !chunk.is_empty() {
                cb(write_ctx, chunk.as_ptr(), chunk.len());
            }
        }
    };

    let alpha_len: usize = if fmt == StreamFormat::Flate {
        let mut deflater = zlib_stream::ZlibDeflater::new(comp_level);
        if color_kind == 0 {
            deflater.write(raw_slice(pixels, n_px), &mut emit_out);
        } else if !pixels.is_null() && n_px > 0 {
            let px = slice::from_raw_parts(pixels as *const u32, n_px);
            dispatch_extract_alpha(px, |c| deflater.write(c, &mut emit_out));
        }
        deflater.finish(&mut emit_out)
    } else if color_kind == 0 {
        let s = raw_slice(pixels, n_px);
        emit_out(s);
        s.len()
    } else if !pixels.is_null() && n_px > 0 {
        if write_cb.is_some() {
            let px = slice::from_raw_parts(pixels as *const u32, n_px);
            dispatch_extract_alpha(px, &mut emit_out);
        }
        n_px
    } else {
        0
    };

    if !out_dict.is_null() {
        let dict =
            bitmap::serialize_image_stream_dict(w, h, "DeviceGray", -1, -1, alpha_len, fmt);
        *out_dict = SkiaRsPdfDevBytes::from_vec(dict);
    }
    alpha_len
}

// ============================================================================
// 5. SkPDFShader, 6. SkPDFDevice & 7. SkPDFDocument static helpers
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_shader_adjust_color(alpha_only: bool, in4: *const f32, out4: *mut f32) {
    if in4.is_null() || out4.is_null() { return; }
    let mut c = [0.0f32; 4]; c.copy_from_slice(slice::from_raw_parts(in4, 4));
    slice::from_raw_parts_mut(out4, 4).copy_from_slice(&shader::adjust_color(alpha_only, c));
}
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_shader_image_layout(db: Rect, w: i32, h: i32, tmx: i32, tmy: i32) -> ImageShaderLayout {
    shader::compute_image_shader_layout(db, w, h, tmx, tmy)
}
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_shader_fallback_params(w: i32, h: i32, r: Rect) -> FallbackShaderParams {
    shader::compute_fallback_shader_params(w, h, r)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_tiling_pattern_dict(
    bbox: Rect, tile_x: bool, tile_y: bool, res_ptr: *const u8, res_len: usize, mat9: *const f32,
) -> SkiaRsPdfDevBytes {
    let mut m = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    if !mat9.is_null() { m.copy_from_slice(slice::from_raw_parts(mat9, 9)); }
    SkiaRsPdfDevBytes::from_vec(shader::serialize_tiling_pattern_dict(
        bbox, tile_x, tile_y, raw_slice(res_ptr, res_len).to_vec(), &m,
    ))
}

#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_emit_struct_mark_begin(st: *const u8, len: usize, mcid: i32) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(len + 32); device::emit_struct_mark_begin(raw_slice(st, len), mcid, &mut out); SkiaRsPdfDevBytes::from_vec(out)
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_emit_artifact_mark_begin(elem_id: i32, out_emitted: *mut bool) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(64);
    let ok = device::emit_artifact_mark_begin(elem_id, &mut out);
    if !out_emitted.is_null() { *out_emitted = ok; }
    SkiaRsPdfDevBytes::from_vec(out)
}
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_emit_mark_end() -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(4); device::emit_mark_end(&mut out); SkiaRsPdfDevBytes::from_vec(out)
}

pub struct SkiaRsPdfDevGlyphPositioner {
    gp: GlyphPositioner,
    buf: [u8; 1024],
    len: usize,
    write_cb: Option<SkiaRsPdfDevWriteCb>,
    write_ctx: *mut c_void,
}

impl SkiaRsPdfDevGlyphPositioner {
    #[inline]
    fn flush_buf(&mut self) {
        if self.len > 0 {
            if let Some(cb) = self.write_cb {
                cb(self.write_ctx, self.buf.as_ptr(), self.len);
            }
            self.len = 0;
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_glyph_positioner_new(
    skew_x: f32,
    ox: f32,
    oy: f32,
    write_cb: Option<SkiaRsPdfDevWriteCb>,
    write_ctx: *mut c_void,
) -> *mut SkiaRsPdfDevGlyphPositioner {
    Box::into_raw(Box::new(SkiaRsPdfDevGlyphPositioner {
        gp: GlyphPositioner::new(skew_x, ox, oy),
        buf: [0u8; 1024],
        len: 0,
        write_cb,
        write_ctx,
    }))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_set_font(
    gp: *mut SkiaRsPdfDevGlyphPositioner,
    mb: bool,
    t3: bool,
    upem: i32,
) {
    if gp.is_null() { return; }
    let s = &mut *gp;
    if s.len + 16 > s.buf.len() {
        s.flush_buf();
    }
    let mut sink = SliceSink::new(&mut s.buf[s.len..]);
    s.gp.set_font_into(mb, t3, upem, &mut sink);
    s.len += sink.len();
    s.flush_buf();
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_write_glyph(
    gp: *mut SkiaRsPdfDevGlyphPositioner,
    g: u16,
    adv: f32,
    x: f32,
    y: f32,
) {
    if gp.is_null() { return; }
    let s = &mut *gp;
    // Max single glyph emission is < 280 bytes; flushing at >= 700 keeps >= 324 bytes free.
    if s.len >= 700 {
        s.flush_buf();
    }
    let mut sink = SliceSink::new(&mut s.buf[s.len..]);
    s.gp.write_glyph_into(g, adv, x, y, &mut sink);
    s.len += sink.len();
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_flush(
    gp: *mut SkiaRsPdfDevGlyphPositioner,
) {
    if gp.is_null() { return; }
    let s = &mut *gp;
    if s.len + 16 > s.buf.len() {
        s.flush_buf();
    }
    let mut sink = SliceSink::new(&mut s.buf[s.len..]);
    s.gp.flush_into(&mut sink);
    s.len += sink.len();
    s.flush_buf();
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_free(gp: *mut SkiaRsPdfDevGlyphPositioner) {
    if !gp.is_null() { drop(Box::from_raw(gp)); }
}

#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_needs_new_font(
    hf: bool, fhg: bool, init_o: bool, empty: bool, up: bool, fo: bool,
) -> bool { device::needs_new_font(hf, fhg, init_o, empty, up, fo) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_treat_as_regular_blend_mode(m: i32) -> bool { device::treat_as_regular_pdf_blend_mode(m) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_scoped_need_shape(m: i32) -> bool { device::scoped_entry_need_shape(m) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_scoped_need_source(m: i32) -> bool { device::scoped_entry_need_source(m) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_path_tolerance(s: f32) -> f32 { device::path_tolerance(s) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_is_integral_rect(l: f32, t: f32, r: f32, b: f32) -> bool { device::is_integral_rect(l, t, r, b) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_rect_contains_point(l: f32, t: f32, r: f32, b: f32, x: f32, y: f32) -> bool { device::rect_contains_point(l, t, r, b, x, y) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_plan_finish_entry(m: i32, e: bool, s: bool) -> CompositePlan { device::plan_finish_content_entry(m, e, s) }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_emit_font_select_buf(
    idx: i32,
    sz: f32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    device::emit_font_select_into(idx, sz, &mut sink);
    sink.len()
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_emit_draw_xobject_buf(
    idx: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    device::emit_draw_xobject_into(idx, &mut sink);
    sink.len()
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_emit_points(
    mode: i32, xy: *const f32, count: usize, write_cb: Option<SkiaRsPdfDevWriteCb>, write_ctx: *mut c_void,
) {
    if xy.is_null() || count == 0 { return; }
    let Some(cb) = write_cb else { return; };
    device::emit_points_content_streaming(mode, slice::from_raw_parts(xy as *const [f32; 2], count), |chunk| {
        cb(write_ctx, chunk.as_ptr(), chunk.len());
    });
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_emit_actual_text_begin(utf8: *const u8, len: usize) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(len + 32); device::emit_actual_text_begin(raw_slice(utf8, len), &mut out); SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_elem_id_key() -> *const c_char { c"PDF_Node_Key".as_ptr() }
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_header(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() { *out_len = document::PDF_HEADER.len(); } document::PDF_HEADER.as_ptr()
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_end_indirect_object(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() { *out_len = document::END_INDIRECT_OBJECT.len(); } document::END_INDIRECT_OBJECT.as_ptr()
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_format_begin_obj_buf(
    ref_num: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    document::format_begin_indirect_object_into(ref_num, &mut sink);
    sink.len()
}
#[no_mangle] pub unsafe extern "C" fn skia_rs_pdf_dev_normalize_metadata(dpi: *mut f32, q: *mut i32) {
    if !dpi.is_null() && !q.is_null() { let (d, eq) = document::normalize_metadata_params(*dpi, *q); *dpi = d; *q = eq; }
}
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_page_geometry(w: f32, h: f32, rs: f32, irs: f32) -> PageGeometry {
    document::compute_page_geometry(w, h, rs, irs)
}
#[no_mangle] pub extern "C" fn skia_rs_pdf_dev_format_iso8601(
    tz: i16, y: u16, mo: u8, dow: u8, d: u8, h: u8, mi: u8, s: u8,
) -> SkiaRsPdfDevBytes {
    SkiaRsPdfDevBytes::from_string(document::format_iso8601(DateTime {
        time_zone_minutes: tz, year: y, month: mo, day_of_week: dow, day: d, hour: h, minute: mi, second: s,
    }))
}

#[cfg(all(test, not(feature = "zlib")))]
mod tests {
    use super::*;
    use crate::pdf_core::zlib_deflate_bytes;

    #[test]
    fn test_zlib_deflater_streaming_matches_single_shot() {
        for len in [0usize, 17, 3072, 4096, 25_000] {
            let data: Vec<u8> = (0..len)
                .map(|i| ((i.wrapping_mul(31) ^ (i >> 3)) & 0xFF) as u8)
                .collect();
            for level in [-1i32, 1, 6] {
                let single_shot = zlib_deflate_bytes(&data, level, false);

                let mut streamed = Vec::new();
                let mut deflater = zlib_stream::ZlibDeflater::new(level);
                for chunk in data.chunks(3072) {
                    deflater.write(chunk, |o| streamed.extend_from_slice(o));
                }
                let streamed_len = deflater.finish(|o| streamed.extend_from_slice(o));
                assert_eq!(streamed_len, single_shot.len());
                assert_eq!(streamed, single_shot);

                // Count-only mode must return exact same length with zero collected bytes.
                let mut counter = zlib_stream::ZlibDeflater::new(level);
                for chunk in data.chunks(3072) {
                    counter.write(chunk, |_| {});
                }
                let counted_len = counter.finish(|_| {});
                assert_eq!(counted_len, single_shot.len());
            }
        }
    }

    #[test]
    fn test_bitmap_encode_streaming_and_size_query() {
        extern "C" fn write_cb(ctx: *mut c_void, data: *const u8, len: usize) {
            let out = unsafe { &mut *(ctx as *mut Vec<u8>) };
            out.extend_from_slice(unsafe { raw_slice(data, len) });
        }

        // 40 x 35 = 1400 BGRA pixels (spans > 1 RGB 3072-byte chunk)
        let (w, h) = (40i32, 35i32);
        let mut pixels: Vec<u32> = (0..(w * h) as u32)
            .map(|i| 0xFF00_0000 | ((i * 13 & 0xFF) << 16) | ((i * 29 & 0xFF) << 8) | (i * 7 & 0xFF))
            .collect();

        // 1. Opaque BGRA (Flate)
        let mut main_out = Vec::new();
        let mut main_dict = SkiaRsPdfDevBytes::empty();
        let main_len = unsafe {
            skia_rs_pdf_dev_bitmap_encode_main_stream(
                2,
                pixels.as_ptr() as *const u8,
                w,
                h,
                true,
                -1,
                -1,
                -1,
                Some(write_cb),
                &mut main_out as *mut Vec<u8> as *mut c_void,
                &mut main_dict,
            )
        };
        unsafe { skia_rs_pdf_dev_bytes_free(main_dict) };
        let expected_rgb = zlib_deflate_bytes(
            &bitmap::extract_bgra_rgb_vec(&pixels, w as usize, h as usize),
            -1,
            false,
        );
        assert_eq!(main_out, expected_rgb);
        assert_eq!(main_len, expected_rgb.len());

        // Size-only query (write_cb = None) must match exact length
        let size_only = unsafe {
            skia_rs_pdf_dev_bitmap_encode_main_stream(
                2,
                pixels.as_ptr() as *const u8,
                w,
                h,
                true,
                -1,
                -1,
                -1,
                None,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        assert_eq!(size_only, main_len);

        // 2. Non-opaque BGRA (main + SMask)
        pixels[0] = 0x0000_0000;
        pixels[500] = 0x8011_2233;
        let mut main2 = Vec::new();
        let mut dict2 = SkiaRsPdfDevBytes::empty();
        let len_main2 = unsafe {
            skia_rs_pdf_dev_bitmap_encode_main_stream(
                2,
                pixels.as_ptr() as *const u8,
                w,
                h,
                false,
                -1,
                -1,
                20,
                Some(write_cb),
                &mut main2 as *mut Vec<u8> as *mut c_void,
                &mut dict2,
            )
        };
        unsafe { skia_rs_pdf_dev_bytes_free(dict2) };
        let mut alpha2 = Vec::new();
        let mut adict2 = SkiaRsPdfDevBytes::empty();
        let len_alpha2 = unsafe {
            skia_rs_pdf_dev_bitmap_encode_alpha_stream(
                2,
                pixels.as_ptr() as *const u8,
                w,
                h,
                -1,
                Some(write_cb),
                &mut alpha2 as *mut Vec<u8> as *mut c_void,
                &mut adict2,
            )
        };
        unsafe { skia_rs_pdf_dev_bytes_free(adict2) };
        let exp_rgb2 = zlib_deflate_bytes(
            &bitmap::extract_bgra_rgb_vec(&pixels, w as usize, h as usize),
            -1,
            false,
        );
        let exp_alpha2 = zlib_deflate_bytes(&bitmap::extract_bgra_alpha_vec(&pixels), -1, false);
        assert_eq!(main2, exp_rgb2);
        assert_eq!(len_main2, exp_rgb2.len());
        assert_eq!(alpha2, exp_alpha2);
        assert_eq!(len_alpha2, exp_alpha2.len());

        // 3. Uncompressed mode (comp_level = 0)
        let mut raw_main = Vec::new();
        let raw_len = unsafe {
            skia_rs_pdf_dev_bitmap_encode_main_stream(
                2,
                pixels.as_ptr() as *const u8,
                w,
                h,
                false,
                0,
                -1,
                -1,
                Some(write_cb),
                &mut raw_main as *mut Vec<u8> as *mut c_void,
                ptr::null_mut(),
            )
        };
        assert_eq!(raw_len, (w * h * 3) as usize);
        assert_eq!(raw_main, bitmap::extract_bgra_rgb_vec(&pixels, w as usize, h as usize));

        // 4. RGBA_8888 (color_kind = 3) must produce byte-identical Flate & Alpha streams to BGRA_8888
        let rgba_pixels: Vec<u32> = pixels
            .iter()
            .map(|&p| (p & 0xFF00_0000) | ((p & 0xFF) << 16) | (p & 0x0000_FF00) | ((p >> 16) & 0xFF))
            .collect();
        let mut rgba_main = Vec::new();
        let rgba_len = unsafe {
            skia_rs_pdf_dev_bitmap_encode_main_stream(
                3,
                rgba_pixels.as_ptr() as *const u8,
                w,
                h,
                false,
                -1,
                -1,
                20,
                Some(write_cb),
                &mut rgba_main as *mut Vec<u8> as *mut c_void,
                ptr::null_mut(),
            )
        };
        assert_eq!(rgba_len, len_main2);
        assert_eq!(rgba_main, main2);

        let mut rgba_alpha = Vec::new();
        let rgba_alpha_len = unsafe {
            skia_rs_pdf_dev_bitmap_encode_alpha_stream(
                3,
                rgba_pixels.as_ptr() as *const u8,
                w,
                h,
                -1,
                Some(write_cb),
                &mut rgba_alpha as *mut Vec<u8> as *mut c_void,
                ptr::null_mut(),
            )
        };
        assert_eq!(rgba_alpha_len, len_alpha2);
        assert_eq!(rgba_alpha, alpha2);

        // 5. Opaque detection FFI
        assert!(!unsafe {
            skia_rs_pdf_dev_bitmap_is_all_opaque_u32(
                pixels.as_ptr() as *const u8,
                pixels.len(),
            )
        });
        let all_opaque: Vec<u32> = pixels.iter().map(|&p| p | 0xFF00_0000).collect();
        assert!(unsafe {
            skia_rs_pdf_dev_bitmap_is_all_opaque_u32(
                all_opaque.as_ptr() as *const u8,
                all_opaque.len(),
            )
        });
    }

    #[test]
    fn test_zero_alloc_stack_and_glyph_positioner_ffi() {
        extern "C" fn write_cb(ctx: *mut c_void, data: *const u8, len: usize) {
            let out = unsafe { &mut *(ctx as *mut Vec<u8>) };
            out.extend_from_slice(unsafe { raw_slice(data, len) });
        }

        // GraphicStackState fused zero-alloc FFI
        unsafe {
            let stack = skia_rs_pdf_dev_stack_new();
            let mut stream = Vec::new();
            let mut buf = [0u8; 512];
            let mut needs_clip = false;
            let m1 = [1.0f32, 0.0, 10.0, 0.0, 1.0, 20.0, 0.0, 0.0, 1.0];

            // Clip gen 5 -> needs_clip = true
            let n = skia_rs_pdf_dev_stack_update(
                stack, 5, m1.as_ptr(), 1.0, 0.5, 0.0, 1.0, 1.0, -1, 4,
                buf.as_mut_ptr(), buf.len(), &mut needs_clip,
            );
            assert!(needs_clip);
            stream.extend_from_slice(&buf[..n]);

            let clip_rect = Rect { left: 0.0, top: 0.0, right: 100.0, bottom: 50.0 };
            let cn = skia_rs_pdf_dev_append_rect_clip_buf(clip_rect, buf.as_mut_ptr(), buf.len());
            stream.extend_from_slice(&buf[..cn]);

            let n2 = skia_rs_pdf_dev_stack_update_matrix_and_state_buf(
                stack, m1.as_ptr(), 5, 1.0, 0.5, 0.0, 1.0, 1.0, -1, 4,
                buf.as_mut_ptr(), buf.len(),
            );
            stream.extend_from_slice(&buf[..n2]);

            // Same state again -> fused returns 0 bytes, needs_clip = false
            let n3 = skia_rs_pdf_dev_stack_update(
                stack, 5, m1.as_ptr(), 1.0, 0.5, 0.0, 1.0, 1.0, -1, 4,
                buf.as_mut_ptr(), buf.len(), &mut needs_clip,
            );
            assert!(!needs_clip);
            assert_eq!(n3, 0);

            let dn = skia_rs_pdf_dev_stack_drain_buf(stack, buf.as_mut_ptr(), buf.len());
            stream.extend_from_slice(&buf[..dn]);
            skia_rs_pdf_dev_stack_free(stack);

            assert_eq!(
                std::str::from_utf8(&stream).unwrap(),
                "q\n0 0 100 50 re\nW* n\nq\n1 0 0 1 10 20 cm\n1 .5 0 RG 1 .5 0 rg\n/G4 gs\nQ\nQ\n"
            );
        }

        // Buffered GlyphPositioner FFI (> 1024 bytes triggers automatic mid-run flush)
        unsafe {
            let mut ffi_out = Vec::new();
            let mut ref_gp = GlyphPositioner::new(0.0, 5.0, 10.0);
            let mut ref_out = Vec::new();

            let gp = skia_rs_pdf_dev_glyph_positioner_new(
                0.0, 5.0, 10.0, Some(write_cb), &mut ffi_out as *mut Vec<u8> as *mut c_void,
            );
            skia_rs_pdf_dev_glyph_positioner_set_font(gp, true, false, 1000);
            ref_gp.set_font(true, false, 1000, &mut ref_out);
            for i in 0..400u16 {
                let x = (i as f32) * 8.0;
                let y = if i % 50 == 0 { (i / 50) as f32 * 12.0 } else { 0.0 };
                skia_rs_pdf_dev_glyph_positioner_write_glyph(gp, i + 1, 8.0, x, y);
                ref_gp.write_glyph(i + 1, 8.0, x, y, &mut ref_out);
            }
            skia_rs_pdf_dev_glyph_positioner_flush(gp);
            ref_gp.flush(&mut ref_out);
            skia_rs_pdf_dev_glyph_positioner_free(gp);

            assert_eq!(ffi_out, ref_out);
            assert!(ffi_out.len() > 1500);
        }
    }
}
