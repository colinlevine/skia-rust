//! C++/Rust FFI bindings for `skia-rs-pdf-core` (`P5.5.4`: thinned PDF core bridge
//! with direct `third_party/zlib` + `third_party/harfbuzz` C ABI calls and
//! Rust-owned PDF object serialization).

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_pdf_core::{
    clusterator,
    deflate::{DeflateBuffer, INPUT_BUFFER_SIZE, OUTPUT_BUFFER_SIZE},
    font,
    metadata::{self, DateTime, MetadataFields},
    pdf_obj, resource_dict,
    tag::{self, OutlineMode, StructTree},
    to_unicode, type1_font, types,
    utils::{self, BitmapKey, IRect},
};

// ============================================================================
// Owned byte buffer & raw slice helpers
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsPdfBytes {
    pub(crate) fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self { ptr: v.as_mut_ptr(), len: v.len(), cap: v.capacity() };
        std::mem::forget(v);
        out
    }
    fn from_string(s: String) -> Self { Self::from_vec(s.into_bytes()) }
    pub(crate) fn empty() -> Self { Self { ptr: ptr::null_mut(), len: 0, cap: 0 } }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_bytes_free(bytes: SkiaRsPdfBytes) {
    if !bytes.ptr.is_null() && bytes.cap > 0 {
        drop(Vec::from_raw_parts(bytes.ptr, bytes.len, bytes.cap));
    }
}

#[inline]
unsafe fn raw_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 { &[] } else { slice::from_raw_parts(ptr, len) }
}

#[inline]
unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(raw_slice(ptr, len)).unwrap_or("")
}

// ============================================================================
// Direct third_party/zlib C ABI (`Cr_z_*` Chromium-prefixed symbols)
// ============================================================================

#[cfg(feature = "zlib")]
mod zlib_ffi {
    use super::*;
    pub use std::ffi::c_int;
    use std::ffi::{c_uint, c_ulong};

    pub const Z_NO_FLUSH: c_int = 0;
    pub const Z_FINISH: c_int = 4;
    pub const Z_OK: c_int = 0;
    pub const Z_STREAM_END: c_int = 1;
    pub const Z_DEFLATED: c_int = 8;
    pub const Z_DEFAULT_STRATEGY: c_int = 0;
    pub const ZLIB_VERSION: *const c_char = c"1.3.0.1-motley".as_ptr();

    #[repr(C)]
    pub struct ZStream {
        pub next_in: *const u8,
        pub avail_in: c_uint,
        pub total_in: c_ulong,
        pub next_out: *mut u8,
        pub avail_out: c_uint,
        pub total_out: c_ulong,
        pub msg: *const c_char,
        pub state: *mut c_void,
        pub zalloc: Option<extern "C" fn(*mut c_void, c_uint, c_uint) -> *mut c_void>,
        pub zfree: Option<extern "C" fn(*mut c_void, *mut c_void)>,
        pub opaque: *mut c_void,
        pub data_type: c_int,
        pub adler: c_ulong,
        pub reserved: c_ulong,
    }

    impl ZStream {
        pub fn zeroed() -> Self {
            Self {
                next_in: ptr::null(), avail_in: 0, total_in: 0,
                next_out: ptr::null_mut(), avail_out: 0, total_out: 0,
                msg: ptr::null(), state: ptr::null_mut(),
                zalloc: None, zfree: None, opaque: ptr::null_mut(),
                data_type: 0, adler: 0, reserved: 0,
            }
        }
    }

    extern "C" {
        pub fn Cr_z_deflateInit2_(
            strm: *mut ZStream, level: c_int, method: c_int, window_bits: c_int,
            mem_level: c_int, strategy: c_int, version: *const c_char, stream_size: c_int,
        ) -> c_int;
        pub fn Cr_z_deflate(strm: *mut ZStream, flush: c_int) -> c_int;
        pub fn Cr_z_deflateEnd(strm: *mut ZStream) -> c_int;
    }

    pub unsafe fn init_deflate(strm: &mut ZStream, level: i32, window_bits: i32) -> bool {
        let rc = Cr_z_deflateInit2_(
            strm, level as c_int, Z_DEFLATED, window_bits as c_int, 8, Z_DEFAULT_STRATEGY,
            ZLIB_VERSION, std::mem::size_of::<ZStream>() as c_int,
        );
        debug_assert_eq!(rc, Z_OK);
        rc == Z_OK
    }

    pub unsafe fn do_deflate_chunk<F: FnMut(&[u8])>(
        strm: &mut ZStream,
        out_buf: &mut [u8; OUTPUT_BUFFER_SIZE],
        flush: c_int,
        input: &[u8],
        mut on_out: F,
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
                on_out(&out_buf[..produced]);
            }
            if (strm.avail_in == 0 && strm.avail_out != 0) || ret == Z_STREAM_END || ret < 0 {
                debug_assert!(if flush == Z_FINISH { ret == Z_STREAM_END } else { ret == Z_OK });
                break;
            }
        }
    }
}

/// Compresses a contiguous slice using the exact 4096-byte `DeflateBuffer` chunking and
/// `third_party/zlib` parameters matching `SkDeflateWStream` bit-for-bit, flushing every
/// compressed chunk directly to `on_out` (zero growing `Vec<u8>` capacity doubling).
#[cfg(feature = "zlib")]
pub(crate) fn zlib_deflate_slice(
    data: &[u8],
    level: i32,
    gzip: bool,
    mut on_out: impl FnMut(&[u8]),
) -> usize {
    let mut buf = DeflateBuffer::new(true, level, gzip);
    let mut strm = zlib_ffi::ZStream::zeroed();
    let mut out_buf = [0u8; OUTPUT_BUFFER_SIZE];
    let mut total_out = 0usize;
    unsafe {
        if zlib_ffi::init_deflate(&mut strm, level, buf.window_bits()) {
            buf.write(data, |c| {
                zlib_ffi::do_deflate_chunk(&mut strm, &mut out_buf, zlib_ffi::Z_NO_FLUSH, c, |o| {
                    total_out += o.len();
                    on_out(o);
                });
            });
            buf.finalize(|c| {
                zlib_ffi::do_deflate_chunk(&mut strm, &mut out_buf, zlib_ffi::Z_FINISH, c, |o| {
                    total_out += o.len();
                    on_out(o);
                });
            });
            let _ = zlib_ffi::Cr_z_deflateEnd(&mut strm);
        }
    }
    total_out
}

#[cfg(not(feature = "zlib"))]
pub(crate) fn zlib_deflate_slice(
    data: &[u8],
    _level: i32,
    _gzip: bool,
    mut on_out: impl FnMut(&[u8]),
) -> usize {
    let _ = OUTPUT_BUFFER_SIZE;
    if !data.is_empty() {
        on_out(data);
    }
    data.len()
}

/// Streams input in 4096-byte (`INPUT_BUFFER_SIZE`) chunks from `read_fn` through
/// `DeflateBuffer` + `third_party/zlib`, flushing every compressed chunk directly to
/// `on_out` without materializing uncompressed or compressed `Vec<u8>` buffers.
#[cfg(feature = "zlib")]
pub(crate) fn zlib_deflate_chunked(
    level: i32,
    gzip: bool,
    mut read_fn: impl FnMut(&mut [u8]) -> usize,
    mut on_out: impl FnMut(&[u8]),
) -> usize {
    let mut buf = DeflateBuffer::new(true, level, gzip);
    let mut strm = zlib_ffi::ZStream::zeroed();
    let mut out_buf = [0u8; OUTPUT_BUFFER_SIZE];
    let mut in_chunk = [0u8; INPUT_BUFFER_SIZE];
    let mut total_out = 0usize;
    unsafe {
        if zlib_ffi::init_deflate(&mut strm, level, buf.window_bits()) {
            loop {
                let n = read_fn(&mut in_chunk).min(in_chunk.len());
                if n == 0 {
                    break;
                }
                buf.write(&in_chunk[..n], |c| {
                    zlib_ffi::do_deflate_chunk(
                        &mut strm,
                        &mut out_buf,
                        zlib_ffi::Z_NO_FLUSH,
                        c,
                        |o| {
                            total_out += o.len();
                            on_out(o);
                        },
                    );
                });
            }
            buf.finalize(|c| {
                zlib_ffi::do_deflate_chunk(&mut strm, &mut out_buf, zlib_ffi::Z_FINISH, c, |o| {
                    total_out += o.len();
                    on_out(o);
                });
            });
            let _ = zlib_ffi::Cr_z_deflateEnd(&mut strm);
        }
    }
    total_out
}

#[cfg(not(feature = "zlib"))]
pub(crate) fn zlib_deflate_chunked(
    _level: i32,
    _gzip: bool,
    mut read_fn: impl FnMut(&mut [u8]) -> usize,
    mut on_out: impl FnMut(&[u8]),
) -> usize {
    let mut in_chunk = [0u8; INPUT_BUFFER_SIZE];
    let mut total_out = 0usize;
    loop {
        let n = read_fn(&mut in_chunk).min(in_chunk.len());
        if n == 0 {
            break;
        }
        total_out += n;
        on_out(&in_chunk[..n]);
    }
    total_out
}

#[cfg(all(test, not(feature = "zlib")))]
pub(crate) fn zlib_deflate_bytes(data: &[u8], level: i32, gzip: bool) -> Vec<u8> {
    let mut out = Vec::new();
    zlib_deflate_slice(data, level, gzip, |o| out.extend_from_slice(o));
    out
}

// ============================================================================
// Direct third_party/harfbuzz subset C ABI
// ============================================================================

#[cfg(feature = "harfbuzz")]
mod hb_ffi {
    use super::*;

    pub const HB_MEMORY_MODE_READONLY: i32 = 1;
    pub type HbDestroyFuncT = Option<extern "C" fn(*mut c_void)>;
    pub type HbReferenceTableFuncT = unsafe extern "C" fn(*mut c_void, u32, *mut c_void) -> *mut c_void;
    pub type HbGetTableTagsFuncT = unsafe extern "C" fn(*const c_void, u32, *mut u32, *mut u32, *mut c_void) -> u32;

    extern "C" {
        pub fn hb_version(major: *mut u32, minor: *mut u32, micro: *mut u32);
        pub fn hb_blob_create(data: *const c_char, length: u32, mode: i32, user_data: *mut c_void, destroy: HbDestroyFuncT) -> *mut c_void;
        pub fn hb_blob_make_immutable(blob: *mut c_void);
        pub fn hb_blob_get_data(blob: *mut c_void, length: *mut u32) -> *const c_char;
        pub fn hb_blob_destroy(blob: *mut c_void);
        pub fn hb_face_count(blob: *mut c_void) -> u32;
        pub fn hb_face_create(blob: *mut c_void, index: u32) -> *mut c_void;
        pub fn hb_face_create_for_tables(func: HbReferenceTableFuncT, user_data: *mut c_void, destroy: HbDestroyFuncT) -> *mut c_void;
        pub fn hb_face_set_index(face: *mut c_void, index: u32);
        pub fn hb_face_set_get_table_tags_func(face: *mut c_void, func: HbGetTableTagsFuncT, user_data: *mut c_void, destroy: HbDestroyFuncT);
        pub fn hb_face_get_glyph_count(face: *const c_void) -> u32;
        pub fn hb_face_reference_blob(face: *mut c_void) -> *mut c_void;
        pub fn hb_face_destroy(face: *mut c_void);
        pub fn hb_subset_input_create_or_fail() -> *mut c_void;
        pub fn hb_subset_input_destroy(input: *mut c_void);
        pub fn hb_subset_input_glyph_set(input: *mut c_void) -> *mut c_void;
        pub fn hb_subset_input_set_flags(input: *mut c_void, value: u32);
        pub fn hb_subset_or_fail(source: *mut c_void, input: *const c_void) -> *mut c_void;
        pub fn hb_set_add(set: *mut c_void, codepoint: u32);
    }

    pub unsafe fn subset_face_to_bytes(face: *mut c_void, gids: &[u16], retain_zero: bool) -> SkiaRsPdfBytes {
        if face.is_null() || hb_face_get_glyph_count(face) == 0 { return SkiaRsPdfBytes::empty(); }
        let input = hb_subset_input_create_or_fail();
        if input.is_null() { return SkiaRsPdfBytes::empty(); }
        let glyphs = hb_subset_input_glyph_set(input);
        for &gid in gids { hb_set_add(glyphs, gid as u32); }
        hb_subset_input_set_flags(input, font::harfbuzz_subset_flags(retain_zero));
        let subset = hb_subset_or_fail(face, input);
        hb_subset_input_destroy(input);
        if subset.is_null() { return SkiaRsPdfBytes::empty(); }
        let blob = hb_face_reference_blob(subset);
        hb_face_destroy(subset);
        if blob.is_null() { return SkiaRsPdfBytes::empty(); }
        let mut len: u32 = 0;
        let ptr = hb_blob_get_data(blob, &mut len);
        let out = if !ptr.is_null() && len > 0 {
            SkiaRsPdfBytes::from_vec(slice::from_raw_parts(ptr as *const u8, len as usize).to_vec())
        } else {
            SkiaRsPdfBytes::empty()
        };
        hb_blob_destroy(blob);
        out
    }
}

// ============================================================================
// 1. SkClusterator
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfClusterInfo {
    pub text_offset: u32,
    pub text_byte_len: u32,
    pub glyph_index: u32,
    pub glyph_count: u32,
    pub has_text: bool,
    pub valid: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_clusterator_is_reversed(clusters: *const u32, count: u32) -> bool {
    !clusters.is_null() && count > 0 && clusterator::is_reversed(raw_slice(clusters, count as usize))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_clusterator_next(
    clusters: *const u32, has_utf8_text: bool, glyph_count: u32,
    text_byte_length: u32, current_glyph_index: *mut u32,
) -> SkiaRsPdfClusterInfo {
    let invalid = SkiaRsPdfClusterInfo {
        text_offset: 0, text_byte_len: 0, glyph_index: 0, glyph_count: 0, has_text: false, valid: false,
    };
    if current_glyph_index.is_null() { return invalid; }
    let c_opt = if clusters.is_null() || glyph_count == 0 { None } else { Some(raw_slice(clusters, glyph_count as usize)) };
    match clusterator::next_cluster(c_opt, has_utf8_text, glyph_count, text_byte_length, &mut *current_glyph_index) {
        Some(i) => SkiaRsPdfClusterInfo {
            text_offset: i.text_offset, text_byte_len: i.text_byte_len,
            glyph_index: i.glyph_index, glyph_count: i.glyph_count, has_text: i.has_text, valid: true,
        },
        None => invalid,
    }
}

// ============================================================================
// 2. SkDeflate (direct third_party/zlib)
// ============================================================================

pub type SkiaRsPdfWriteCb = extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);
pub type SkiaRsPdfReadCb = extern "C" fn(ctx: *mut c_void, buf: *mut u8, len: usize) -> usize;

pub struct SkiaRsPdfDeflateStream {
    buf: DeflateBuffer,
    #[cfg(feature = "zlib")] z_stream: zlib_ffi::ZStream,
    #[cfg(feature = "zlib")] out_buf: [u8; OUTPUT_BUFFER_SIZE],
    #[cfg(feature = "zlib")] z_initialized: bool,
    write_cb: Option<SkiaRsPdfWriteCb>,
    ctx: *mut c_void,
}

impl Drop for SkiaRsPdfDeflateStream {
    fn drop(&mut self) {
        #[cfg(feature = "zlib")]
        if self.z_initialized {
            unsafe { let _ = zlib_ffi::Cr_z_deflateEnd(&mut self.z_stream); }
            self.z_initialized = false;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_stream_new(
    compression_level: i32, gzip: bool, write_cb: Option<SkiaRsPdfWriteCb>, ctx: *mut c_void,
) -> *mut SkiaRsPdfDeflateStream {
    let has_out = write_cb.is_some();
    let buf = DeflateBuffer::new(has_out, compression_level, gzip);
    #[cfg(feature = "zlib")] let window_bits = buf.window_bits();
    #[cfg_attr(not(feature = "zlib"), allow(unused_mut))]
    let mut boxed = Box::new(SkiaRsPdfDeflateStream {
        buf,
        #[cfg(feature = "zlib")] z_stream: zlib_ffi::ZStream::zeroed(),
        #[cfg(feature = "zlib")] out_buf: [0u8; OUTPUT_BUFFER_SIZE],
        #[cfg(feature = "zlib")] z_initialized: false,
        write_cb, ctx,
    });
    // Initialize z_stream in-place on the heap so zlib's internal back-pointer
    // (`state->strm`) never dangles after moving into Box.
    #[cfg(feature = "zlib")]
    if has_out {
        boxed.z_initialized = zlib_ffi::init_deflate(&mut boxed.z_stream, compression_level, window_bits);
    }
    Box::into_raw(boxed)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_stream_write(
    stream: *mut SkiaRsPdfDeflateStream, data: *const u8, len: usize,
) -> bool {
    if stream.is_null() { return false; }
    let s = &mut *stream;
    let (cb, ctx, slice) = (s.write_cb, s.ctx, raw_slice(data, len));
    #[cfg(feature = "zlib")]
    {
        let (z, ob, zi) = (&mut s.z_stream, &mut s.out_buf, s.z_initialized);
        s.buf.write(slice, |chunk| if zi { if let Some(f) = cb {
            zlib_ffi::do_deflate_chunk(z, ob, zlib_ffi::Z_NO_FLUSH, chunk, |o| f(ctx, o.as_ptr(), o.len()));
        }})
    }
    #[cfg(not(feature = "zlib"))]
    { s.buf.write(slice, |chunk| if let Some(f) = cb { f(ctx, chunk.as_ptr(), chunk.len()); }) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_stream_finalize(stream: *mut SkiaRsPdfDeflateStream) {
    if stream.is_null() { return; }
    let s = &mut *stream;
    let (cb, ctx) = (s.write_cb, s.ctx);
    #[cfg(feature = "zlib")]
    {
        let (z, ob, zi) = (&mut s.z_stream, &mut s.out_buf, s.z_initialized);
        if s.buf.finalize(|chunk| if zi { if let Some(f) = cb {
            zlib_ffi::do_deflate_chunk(z, ob, zlib_ffi::Z_FINISH, chunk, |o| f(ctx, o.as_ptr(), o.len()));
        }}) && s.z_initialized {
            let _ = zlib_ffi::Cr_z_deflateEnd(&mut s.z_stream);
            s.z_initialized = false;
        }
    }
    #[cfg(not(feature = "zlib"))]
    { let _ = s.buf.finalize(|chunk| if let Some(f) = cb { f(ctx, chunk.as_ptr(), chunk.len()); }); }
    s.write_cb = None;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_stream_bytes_written(stream: *const SkiaRsPdfDeflateStream) -> usize {
    if stream.is_null() { 0 } else { (*stream).buf.bytes_written() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_stream_free(stream: *mut SkiaRsPdfDeflateStream) {
    if !stream.is_null() { drop(Box::from_raw(stream)); }
}

// ============================================================================
// 3. SkKeyedImage
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsPdfIRect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
impl From<SkiaRsPdfIRect> for IRect { fn from(r: SkiaRsPdfIRect) -> Self { Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom } } }
impl From<IRect> for SkiaRsPdfIRect { fn from(r: IRect) -> Self { Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom } } }

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsPdfBitmapKey { pub subset: SkiaRsPdfIRect, pub id: u32 }

#[no_mangle]
pub extern "C" fn skia_rs_pdf_bitmap_key_from_image(
    has_image: bool, has_bitmap: bool, bounds: SkiaRsPdfIRect,
    origin_x: i32, origin_y: i32, gen_id: u32, unique_id: u32,
) -> SkiaRsPdfBitmapKey {
    let k = utils::bitmap_key_from_image(has_image, has_bitmap, bounds.into(), origin_x, origin_y, gen_id, unique_id);
    SkiaRsPdfBitmapKey { subset: k.subset.into(), id: k.id }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_subset_bitmap_key(
    orig_key: SkiaRsPdfBitmapKey, img_bounds: SkiaRsPdfIRect, subset: SkiaRsPdfIRect,
    out_intersected: *mut SkiaRsPdfIRect, out_new_key: *mut SkiaRsPdfBitmapKey,
) -> bool {
    let orig = BitmapKey { subset: orig_key.subset.into(), id: orig_key.id };
    match utils::subset_bitmap_key(orig, img_bounds.into(), subset.into()) {
        Some((inter, new_k)) => {
            if !out_intersected.is_null() { *out_intersected = inter.into(); }
            if !out_new_key.is_null() { *out_new_key = SkiaRsPdfBitmapKey { subset: new_k.subset.into(), id: new_k.id }; }
            true
        }
        None => false,
    }
}

// ============================================================================
// 4. SkPDFTypes & Stream Compression
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_is_valid_name(name: *const u8, len: usize) -> bool {
    types::is_valid_name(raw_slice(name, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_write_name_escaped(name: *const u8, len: usize) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(len + 1);
    out.push(b'/');
    types::write_name_escaped(&mut out, raw_slice(name, len));
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_write_byte_string(data: *const u8, len: usize) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(len + 2);
    types::write_byte_string(&mut out, raw_slice(data, len));
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_write_text_string(
    data: *const u8, len: usize, out_valid_utf8: *mut bool,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(len + 2);
    let valid = types::write_text_string(&mut out, raw_slice(data, len));
    if !out_valid_utf8.is_null() { *out_valid_utf8 = valid; }
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_write_indirect_ref_buf(
    obj_num: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = types::SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    types::write_indirect_ref_into(&mut sink, obj_num);
    sink.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_prepare_stream_slice(
    compression_level: i32,
    compress_enabled: bool,
    dict_ptr: *const u8,
    dict_len: usize,
    data_ptr: *const u8,
    data_len: usize,
    write_cb: Option<SkiaRsPdfWriteCb>,
    write_ctx: *mut c_void,
    out_dict_bytes: *mut SkiaRsPdfBytes,
) -> bool {
    let (dict, data) = (raw_slice(dict_ptr, dict_len), raw_slice(data_ptr, data_len));
    let mut used = false;
    let mut final_len = data_len;
    if types::should_compress_stream(compression_level, compress_enabled, data_len) {
        if let Some(write_fn) = write_cb {
            let compressed_len = zlib_deflate_slice(data, compression_level, false, |o| {
                write_fn(write_ctx, o.as_ptr(), o.len());
            });
            if types::should_use_compressed(data_len, compressed_len) {
                used = true;
                final_len = compressed_len;
            }
        }
    }
    let final_dict = pdf_obj::append_stream_dict_entries(dict, used, final_len);
    if !out_dict_bytes.is_null() {
        *out_dict_bytes = SkiaRsPdfBytes::from_vec(final_dict);
    }
    used
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_prepare_stream_chunked(
    compression_level: i32,
    compress_enabled: bool,
    dict_ptr: *const u8,
    dict_len: usize,
    raw_len: usize,
    read_cb: Option<SkiaRsPdfReadCb>,
    read_ctx: *mut c_void,
    write_cb: Option<SkiaRsPdfWriteCb>,
    write_ctx: *mut c_void,
    out_dict_bytes: *mut SkiaRsPdfBytes,
) -> bool {
    let dict = raw_slice(dict_ptr, dict_len);
    let mut used = false;
    let mut final_len = raw_len;
    if types::should_compress_stream(compression_level, compress_enabled, raw_len) {
        if let (Some(read_fn), Some(write_fn)) = (read_cb, write_cb) {
            let compressed_len = zlib_deflate_chunked(
                compression_level,
                false,
                |buf| read_fn(read_ctx, buf.as_mut_ptr(), buf.len()),
                |o| write_fn(write_ctx, o.as_ptr(), o.len()),
            );
            if types::should_use_compressed(raw_len, compressed_len) {
                used = true;
                final_len = compressed_len;
            }
        }
    }
    let final_dict = pdf_obj::append_stream_dict_entries(dict, used, final_len);
    if !out_dict_bytes.is_null() {
        *out_dict_bytes = SkiaRsPdfBytes::from_vec(final_dict);
    }
    used
}

// ============================================================================
// 5. SkPDFUtils
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_color_to_decimal(value: u8, out_buf: *mut u8) -> usize {
    let (buf, len) = utils::color_to_decimal(value);
    if !out_buf.is_null() { ptr::copy_nonoverlapping(buf.as_ptr(), out_buf, len + 1); }
    len
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_color_to_decimal_f(value: f32, out_buf: *mut u8) -> usize {
    let (buf, len) = utils::color_to_decimal_f(value);
    if !out_buf.is_null() { ptr::copy_nonoverlapping(buf.as_ptr(), out_buf, len + 1); }
    len
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_append_rectangle_buf(
    l: f32,
    t: f32,
    r: f32,
    b: f32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = types::SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    utils::append_rectangle_into(l, t, r, b, &mut sink);
    sink.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_paint_path_buf(
    style: u32,
    fill_type: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = types::SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    utils::paint_path_into(style, fill_type, &mut sink);
    sink.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_apply_graphic_state_buf(
    object_index: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if out_buf.is_null() || out_cap == 0 { return 0; }
    let mut sink = types::SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    utils::apply_graphic_state_into(object_index, &mut sink);
    sink.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_append_transform_buf(
    affine: *const f32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if affine.is_null() || out_buf.is_null() || out_cap == 0 { return 0; }
    let s = slice::from_raw_parts(affine, 6);
    let mut sink = types::SliceSink::new(slice::from_raw_parts_mut(out_buf, out_cap));
    utils::append_transform_into([s[0], s[1], s[2], s[3], s[4], s[5]], &mut sink);
    sink.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_emit_path_verbs(
    verbs: *const u8,
    verb_count: usize,
    pts: *const f32,
    pt_count: usize,
    preserve_empty_verbs: bool,
    discard_empty_area: bool,
    write_cb: Option<SkiaRsPdfWriteCb>,
    write_ctx: *mut c_void,
) -> bool {
    utils::emit_path_verbs_streaming(
        raw_slice(verbs, verb_count),
        raw_slice(pts, pt_count),
        preserve_empty_verbs,
        discard_empty_area,
        |chunk| {
            if let Some(f) = write_cb {
                f(write_ctx, chunk.as_ptr(), chunk.len());
            }
        },
    )
}

// ============================================================================
// 6. SkPDFMetadata & 7. SkPDFResourceDict
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsPdfDateTime {
    pub time_zone_minutes: i16, pub year: u16, pub month: u8, pub day_of_week: u8,
    pub day: u8, pub hour: u8, pub minute: u8, pub second: u8,
}

impl From<SkiaRsPdfDateTime> for DateTime {
    fn from(dt: SkiaRsPdfDateTime) -> Self {
        Self {
            time_zone_minutes: dt.time_zone_minutes, year: dt.year, month: dt.month,
            day_of_week: dt.day_of_week, day: dt.day, hour: dt.hour, minute: dt.minute, second: dt.second,
        }
    }
}

#[repr(C)]
pub struct SkiaRsPdfMetadataFields {
    pub title_ptr: *const u8, pub title_len: usize,
    pub author_ptr: *const u8, pub author_len: usize,
    pub subject_ptr: *const u8, pub subject_len: usize,
    pub keywords_ptr: *const u8, pub keywords_len: usize,
    pub creator_ptr: *const u8, pub creator_len: usize,
    pub producer_ptr: *const u8, pub producer_len: usize,
    pub creation: SkiaRsPdfDateTime, pub modified: SkiaRsPdfDateTime,
}

unsafe fn to_metadata_fields<'a>(m: &'a SkiaRsPdfMetadataFields) -> MetadataFields<'a> {
    MetadataFields {
        title: str_from_raw(m.title_ptr, m.title_len), author: str_from_raw(m.author_ptr, m.author_len),
        subject: str_from_raw(m.subject_ptr, m.subject_len), keywords: str_from_raw(m.keywords_ptr, m.keywords_len),
        creator: str_from_raw(m.creator_ptr, m.creator_len), producer: str_from_raw(m.producer_ptr, m.producer_len),
        creation: DateTime::from(m.creation), modified: DateTime::from(m.modified),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_make_doc_info_dict(meta: *const SkiaRsPdfMetadataFields) -> SkiaRsPdfBytes {
    if meta.is_null() { return SkiaRsPdfBytes::from_vec(b"<<>>".to_vec()); }
    SkiaRsPdfBytes::from_vec(metadata::make_document_information_dict_bytes(&to_metadata_fields(&*meta)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_create_uuid(
    meta: *const SkiaRsPdfMetadataFields, msec: f64, now: *const SkiaRsPdfDateTime, out_uuid: *mut u8,
) {
    if meta.is_null() || now.is_null() || out_uuid.is_null() { return; }
    let uuid = metadata::create_uuid(&to_metadata_fields(&*meta), msec, DateTime::from(*now));
    ptr::copy_nonoverlapping(uuid.as_ptr(), out_uuid, 16);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_make_xmp_xml(
    meta: *const SkiaRsPdfMetadataFields, doc_uuid: *const u8, instance_uuid: *const u8,
) -> SkiaRsPdfBytes {
    if meta.is_null() || doc_uuid.is_null() || instance_uuid.is_null() { return SkiaRsPdfBytes::empty(); }
    let (mut d, mut i) = ([0u8; 16], [0u8; 16]);
    ptr::copy_nonoverlapping(doc_uuid, d.as_mut_ptr(), 16);
    ptr::copy_nonoverlapping(instance_uuid, i.as_mut_ptr(), 16);
    SkiaRsPdfBytes::from_string(metadata::make_xmp_xml(&to_metadata_fields(&*meta), &d, &i))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_make_resource_dict(
    gs: *const i32, gs_len: usize, sh: *const i32, sh_len: usize,
    xo: *const i32, xo_len: usize, fn_: *const i32, fn_len: usize,
) -> SkiaRsPdfBytes {
    SkiaRsPdfBytes::from_vec(resource_dict::make_resource_dict_bytes(
        raw_slice(gs, gs_len), raw_slice(sh, sh_len), raw_slice(xo, xo_len), raw_slice(fn_, fn_len),
    ))
}

// ============================================================================
// 8. SkPDFTag (Rust-owned StructTree)
// ============================================================================

pub struct SkiaRsPdfStructTree(pub(crate) StructTree);

#[no_mangle]
pub extern "C" fn skia_rs_pdf_tag_string_from_elem_id(elem_id: i32) -> SkiaRsPdfBytes {
    SkiaRsPdfBytes::from_string(tag::string_from_elem_id(elem_id))
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_tag_tree_new(outline_mode: i32) -> *mut SkiaRsPdfStructTree {
    Box::into_raw(Box::new(SkiaRsPdfStructTree(StructTree::new(OutlineMode::from_i32(outline_mode)))))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_free(tree: *mut SkiaRsPdfStructTree) {
    if !tree.is_null() { drop(Box::from_raw(tree)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_add_elem(
    tree: *mut SkiaRsPdfStructTree, has_parent: bool, parent_idx: usize, elem_id: i32,
    type_ptr: *const u8, type_len: usize, alt_ptr: *const u8, alt_len: usize,
    lang_ptr: *const u8, lang_len: usize, attr_ids_ptr: *const i32, attr_ids_len: usize,
    attrs_raw_ptr: *const u8, attrs_raw_len: usize, parent_want_title: bool, out_want_title: *mut bool,
) -> usize {
    if tree.is_null() { return 0; }
    let attrs_raw = if attrs_raw_ptr.is_null() || attrs_raw_len == 0 {
        None
    } else {
        Some(raw_slice(attrs_raw_ptr, attrs_raw_len).to_vec())
    };
    let (idx, wt) = (*tree).0.add_elem_with_attrs(
        has_parent.then_some(parent_idx), elem_id, str_from_raw(type_ptr, type_len),
        raw_slice(alt_ptr, alt_len), raw_slice(lang_ptr, lang_len),
        raw_slice(attr_ids_ptr, attr_ids_len), attrs_raw, parent_want_title,
    );
    if !out_want_title.is_null() { *out_want_title = wt; }
    idx
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_create_mark(
    tree: *mut SkiaRsPdfStructTree, elem_id: i32, page_index: u32,
    struct_parents_key: *mut i32, out_elem_idx: *mut usize, out_mark_idx: *mut usize,
) -> bool {
    if tree.is_null() || struct_parents_key.is_null() { return false; }
    match (*tree).0.create_mark_for_elem_id(elem_id, page_index, &mut *struct_parents_key) {
        Some((e, m)) => {
            if !out_elem_idx.is_null() { *out_elem_idx = e; }
            if !out_mark_idx.is_null() { *out_mark_idx = m; }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_mcid(t: *const SkiaRsPdfStructTree, e: usize, m: usize) -> i32 {
    if t.is_null() { -1 } else { (*t).0.mark_mcid(e, m) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_elem_id(t: *const SkiaRsPdfStructTree, e: usize) -> i32 {
    if t.is_null() { 0 } else { (*t).0.mark_elem_id(e) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_struct_type(t: *const SkiaRsPdfStructTree, e: usize) -> SkiaRsPdfBytes {
    if t.is_null() { SkiaRsPdfBytes::empty() } else { SkiaRsPdfBytes::from_vec((*t).0.mark_struct_type(e).as_bytes().to_vec()) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_accumulate(t: *mut SkiaRsPdfStructTree, e: usize, m: usize, x: f32, y: f32) {
    if !t.is_null() { (*t).0.mark_accumulate(e, m, x, y); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_set_content_stream_ref(t: *mut SkiaRsPdfStructTree, k: i32, r: i32) {
    if !t.is_null() { (*t).0.set_content_stream_ref(k, r); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_create_struct_parent_key(
    t: *mut SkiaRsPdfStructTree, elem_id: i32, page_index: u32, content_item_ref: i32,
) -> i32 {
    if t.is_null() { -1 } else { (*t).0.create_struct_parent_key_for_elem_id(elem_id, page_index, content_item_ref) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_add_title(t: *mut SkiaRsPdfStructTree, elem_id: i32, ptr: *const u8, len: usize) {
    if !t.is_null() { (*t).0.add_struct_elem_title(elem_id, raw_slice(ptr, len)); }
}

// ============================================================================
// 9. SkPDFMakeToUnicodeCmap
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfUnicodeExEntry { pub glyph_id: u16, pub utf8_ptr: *const u8, pub utf8_len: usize }
pub type SkiaRsPdfSubsetHasCb = extern "C" fn(ctx: *mut c_void, gid: u16) -> bool;

unsafe fn collect_ex<'a>(ex: *const SkiaRsPdfUnicodeExEntry, n: usize) -> Vec<(u16, &'a [u8])> {
    raw_slice(ex, n).iter().map(|i| (i.glyph_id, raw_slice(i.utf8_ptr, i.utf8_len))).collect()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_make_tounicode_cmap(
    g2u: *const i32, g2u_len: usize, ex: *const SkiaRsPdfUnicodeExEntry, ex_len: usize,
    subset_cb: Option<SkiaRsPdfSubsetHasCb>, subset_ctx: *mut c_void,
    multi_byte: bool, first_gid: u16, last_gid: u16, sections_only: bool,
) -> SkiaRsPdfBytes {
    let (g2u_s, ex_v) = (raw_slice(g2u, g2u_len), collect_ex(ex, ex_len));
    let mut out = Vec::new();
    match (sections_only, subset_cb) {
        (true, Some(cb)) => to_unicode::append_cmap_sections(g2u_s, &ex_v, Some(|g| cb(subset_ctx, g)), multi_byte, first_gid, last_gid, &mut out),
        (true, None) => to_unicode::append_cmap_sections(g2u_s, &ex_v, None::<fn(u16) -> bool>, multi_byte, first_gid, last_gid, &mut out),
        (false, Some(cb)) => out = to_unicode::make_tounicode_cmap(g2u_s, &ex_v, Some(|g| cb(subset_ctx, g)), multi_byte, first_gid, last_gid),
        (false, None) => out = to_unicode::make_tounicode_cmap(g2u_s, &ex_v, None::<fn(u16) -> bool>, multi_byte, first_gid, last_gid),
    }
    SkiaRsPdfBytes::from_vec(out)
}

// ============================================================================
// 10. SkPDFSubsetFont (direct third_party/harfbuzz)
// ============================================================================

pub type SkiaRsPdfDestroyCb = extern "C" fn(ctx: *mut c_void);
pub type SkiaRsPdfGetTableCb = unsafe extern "C" fn(
    user_data: *mut c_void, tag: u32, out_len: *mut u32,
    out_destroy_ctx: *mut *mut c_void, out_destroy_cb: *mut Option<SkiaRsPdfDestroyCb>,
) -> *const c_char;
pub type SkiaRsPdfGetTableTagsCb = unsafe extern "C" fn(
    user_data: *mut c_void, start_offset: u32, table_count: *mut u32, table_tags: *mut u32,
) -> u32;

#[no_mangle]
pub extern "C" fn skia_rs_pdf_can_subset_table_based() -> bool {
    #[cfg(feature = "harfbuzz")]
    unsafe {
        let (mut ma, mut mi, mut mc) = (0u32, 0u32, 0u32);
        hb_ffi::hb_version(&mut ma, &mut mi, &mut mc);
        font::can_subset_table_based_version(ma, mi, mc)
    }
    #[cfg(not(feature = "harfbuzz"))] { false }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_subset_font_bytes(
    data: *const u8, len: usize, index: u32, gids: *const u16, gid_count: usize, retain_zero: bool,
) -> SkiaRsPdfBytes {
    #[cfg(feature = "harfbuzz")]
    {
        if data.is_null() || len == 0 { return SkiaRsPdfBytes::empty(); }
        let blob = hb_ffi::hb_blob_create(
            data as *const c_char, len as u32, hb_ffi::HB_MEMORY_MODE_READONLY, ptr::null_mut(), None,
        );
        if blob.is_null() { return SkiaRsPdfBytes::empty(); }
        hb_ffi::hb_blob_make_immutable(blob);
        let num = hb_ffi::hb_face_count(blob);
        let out = if num > 0 && index < num {
            let face = hb_ffi::hb_face_create(blob, index);
            let res = hb_ffi::subset_face_to_bytes(face, raw_slice(gids, gid_count), retain_zero);
            if !face.is_null() { hb_ffi::hb_face_destroy(face); }
            res
        } else { SkiaRsPdfBytes::empty() };
        hb_ffi::hb_blob_destroy(blob);
        out
    }
    #[cfg(not(feature = "harfbuzz"))]
    { let _ = (data, len, index, gids, gid_count, retain_zero); SkiaRsPdfBytes::empty() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_subset_font_tables(
    user_data: *mut c_void, get_table_cb: Option<SkiaRsPdfGetTableCb>,
    get_table_tags_cb: Option<SkiaRsPdfGetTableTagsCb>, index: u32,
    gids: *const u16, gid_count: usize, retain_zero: bool,
) -> SkiaRsPdfBytes {
    #[cfg(feature = "harfbuzz")]
    {
        let Some(get_table) = get_table_cb else { return SkiaRsPdfBytes::empty(); };
        struct TableCtx { user_data: *mut c_void, get_table: SkiaRsPdfGetTableCb, get_tags: Option<SkiaRsPdfGetTableTagsCb> }
        unsafe extern "C" fn hb_ref_table(_f: *mut c_void, tag: u32, raw: *mut c_void) -> *mut c_void {
            let ctx = &*(raw as *const TableCtx);
            let (mut len, mut dctx, mut dcb) = (0u32, ptr::null_mut(), None);
            let ptr = (ctx.get_table)(ctx.user_data, tag, &mut len, &mut dctx, &mut dcb);
            if ptr.is_null() { ptr::null_mut() } else {
                hb_ffi::hb_blob_create(ptr, len, hb_ffi::HB_MEMORY_MODE_READONLY, dctx, dcb)
            }
        }
        unsafe extern "C" fn hb_get_tags(
            _f: *const c_void, start: u32, cnt: *mut u32, tags: *mut u32, raw: *mut c_void,
        ) -> u32 {
            let ctx = &*(raw as *const TableCtx);
            ctx.get_tags.map(|f| f(ctx.user_data, start, cnt, tags)).unwrap_or(0)
        }
        let mut ctx = TableCtx { user_data, get_table, get_tags: get_table_tags_cb };
        let ctx_ptr = (&mut ctx as *mut TableCtx) as *mut c_void;
        let face = hb_ffi::hb_face_create_for_tables(hb_ref_table, ctx_ptr, None);
        if face.is_null() { return SkiaRsPdfBytes::empty(); }
        hb_ffi::hb_face_set_index(face, index);
        if get_table_tags_cb.is_some() { hb_ffi::hb_face_set_get_table_tags_func(face, hb_get_tags, ctx_ptr, None); }
        let out = hb_ffi::subset_face_to_bytes(face, raw_slice(gids, gid_count), retain_zero);
        hb_ffi::hb_face_destroy(face);
        out
    }
    #[cfg(not(feature = "harfbuzz"))]
    { let _ = (user_data, get_table_cb, get_table_tags_cb, index, gids, gid_count, retain_zero); SkiaRsPdfBytes::empty() }
}

// ============================================================================
// 11. SkPDFType1Font & SkPDFFont
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfType1Converted {
    pub data: SkiaRsPdfBytes, pub header_len: usize, pub data_len: usize, pub trailer_len: usize, pub ok: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_convert_type1_font_stream(src: *const u8, len: usize) -> SkiaRsPdfType1Converted {
    match type1_font::convert_type1_font_stream(raw_slice(src, len)) {
        Some(c) => SkiaRsPdfType1Converted {
            data: SkiaRsPdfBytes::from_vec(c.data), header_len: c.header_len,
            data_len: c.data_len, trailer_len: c.trailer_len, ok: true,
        },
        None => SkiaRsPdfType1Converted {
            data: SkiaRsPdfBytes::empty(), header_len: 0, data_len: 0, trailer_len: 0, ok: false,
        },
    }
}

#[no_mangle] pub extern "C" fn skia_rs_pdf_font_can_embed(flags: u8) -> bool { font::can_embed(flags) }
#[no_mangle] pub extern "C" fn skia_rs_pdf_font_can_subset(flags: u8) -> bool { font::can_subset(flags) }
#[no_mangle]
pub extern "C" fn skia_rs_pdf_font_resolve_type(flags: u8, ty: u8, mask: bool, tbl: bool) -> u8 {
    font::resolve_font_type(flags, ty, mask, tbl)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_compute_resource_range(
    base_ty: u8, empty: bool, unmodified_path: bool, gid: u16, tf_count: i32,
    out_ty: *mut u8, out_code: *mut u16, out_first: *mut u16, out_last: *mut u16,
) {
    let r = font::compute_font_resource_range(base_ty, empty, unmodified_path, gid, tf_count);
    if !out_ty.is_null() { *out_ty = r.effective_type; }
    if !out_code.is_null() { *out_code = r.subset_code; }
    if !out_first.is_null() { *out_first = r.first_nonzero_glyph; }
    if !out_last.is_null() { *out_last = r.last_glyph; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_serialize_descriptor(
    has_info: bool, ps_ptr: *const u8, ps_len: usize, style: u32,
    ascent: i16, descent: i16, stem_v: i16, cap_height: i16, italic_angle: i16,
    bl: i32, bt: i32, br: i32, bb: i32, em_size: u16, default_w: i16, file_kind: u8, file_ref: i32,
) -> SkiaRsPdfBytes {
    let d = font::compute_common_font_descriptor(style, ascent, descent, stem_v, cap_height, italic_angle, bl, bt, br, bb, em_size, default_w);
    let key = match file_kind { 1 => Some("FontFile"), 2 => Some("FontFile2"), 3 => Some("FontFile3"), _ => None };
    SkiaRsPdfBytes::from_vec(font::serialize_font_descriptor_dict(has_info, raw_slice(ps_ptr, ps_len), &d, key, file_ref))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_serialize_type0_cid(
    font_type: u8, desc_ref: i32, ps_ptr: *const u8, ps_len: usize,
    gids: *const u16, advs: *const f32, count: usize, em_size: u16,
) -> SkiaRsPdfBytes {
    SkiaRsPdfBytes::from_vec(font::serialize_type0_cid_font_dict(
        font_type, desc_ref, raw_slice(ps_ptr, ps_len), raw_slice(gids, count), raw_slice(advs, count), em_size,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_serialize_type0(
    ps_ptr: *const u8, ps_len: usize, cid_ref: i32, to_unicode_ref: i32,
) -> SkiaRsPdfBytes {
    SkiaRsPdfBytes::from_vec(font::serialize_type0_font_dict(raw_slice(ps_ptr, ps_len), cid_ref, to_unicode_ref))
}

#[repr(C)]
pub struct SkiaRsPdfByteSlice { pub ptr: *const u8, pub len: usize }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_serialize_type1(
    desc_ref: i32, has_ps: bool, ps_ptr: *const u8, ps_len: usize, em_size: u16,
    advs: *const f32, adv_count: usize, names: *const SkiaRsPdfByteSlice, name_count: usize,
) -> SkiaRsPdfBytes {
    let name_v: Vec<&[u8]> = raw_slice(names, name_count).iter().map(|s| raw_slice(s.ptr, s.len)).collect();
    let ps = has_ps.then(|| raw_slice(ps_ptr, ps_len));
    SkiaRsPdfBytes::from_vec(font::serialize_type1_font_dict(desc_ref, ps, em_size, raw_slice(advs, adv_count), &name_v))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_serialize_type3_descriptor(
    fam_ptr: *const u8, fam_len: usize, width: i32, weight: i32, has_metrics: bool,
    ps_ptr: *const u8, ps_len: usize, italic: i16, style: u32, cap_h: i16, stem_v: i16, x_h: f32,
) -> SkiaRsPdfBytes {
    SkiaRsPdfBytes::from_vec(font::serialize_type3_descriptor_dict(
        raw_slice(fam_ptr, fam_len), width, weight, has_metrics, raw_slice(ps_ptr, ps_len), italic, style, cap_h, stem_v, x_h,
    ))
}

#[repr(C)]
pub struct SkiaRsPdfGidRef { pub gid: u16, pub ref_num: i32 }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_serialize_type3(
    em_size: f32, xobjs: *const SkiaRsPdfGidRef, xo_cnt: usize, gs: *const i32, gs_cnt: usize,
    enc: *const i32, enc_cnt: usize, widths: *const f32, w_cnt: usize,
    bl: i32, bt: i32, br: i32, bb: i32, last_char: i32, to_uni_ref: i32, desc_ref: i32,
    char_procs: *const SkiaRsPdfGidRef, cp_cnt: usize,
) -> SkiaRsPdfBytes {
    let xos: Vec<(u16, i32)> = raw_slice(xobjs, xo_cnt).iter().map(|x| (x.gid, x.ref_num)).collect();
    let diffs: Vec<Option<u16>> = raw_slice(enc, enc_cnt).iter().map(|&v| (v >= 0).then_some(v as u16)).collect();
    let cps: Vec<(u16, i32)> = raw_slice(char_procs, cp_cnt).iter().map(|c| (c.gid, c.ref_num)).collect();
    SkiaRsPdfBytes::from_vec(font::serialize_type3_font_dict(
        em_size, &xos, raw_slice(gs, gs_cnt), &diffs, raw_slice(widths, w_cnt),
        [bl, bt, br, bb], last_char, to_uni_ref, desc_ref, &cps,
    ))
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_format_glyph_width_and_bbox(w: f32, l: i32, t: i32, r: i32, b: i32) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(64);
    font::format_glyph_width_and_bbox(w, l, t, r, b, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_format_type3_drawable_charproc(adv_x: f32, gid: u16) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(48);
    font::format_type3_drawable_charproc(adv_x, &font::type3_char_name(gid), &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_format_type3_color_bitmap_charproc(
    adv_x: f32, img_w: i32, img_h: i32, off_x: i32, off_y: i32, scale: f32, gid: u16,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(96);
    font::format_type3_color_bitmap_charproc(adv_x, img_w, img_h, off_x, off_y, scale, &font::type3_char_name(gid), &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_format_type3_gray_bitmap_charproc(
    adv_x: f32, bl: i32, bt: i32, br: i32, bb: i32, scale: f32,
    off_x: i32, off_y: i32, smask_gs_ref: i32, img_w: i32, img_h: i32,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(128);
    font::format_type3_gray_bitmap_charproc(adv_x, bl, bt, br, bb, scale, off_x, off_y, smask_gs_ref, img_w, img_h, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_expand_bw_mask_to_gray8(
    src: *const u8, w: usize, h: usize, src_rb: usize, dst: *mut u8,
) {
    if src.is_null() || dst.is_null() || w == 0 || h == 0 { return; }
    let gray = font::expand_bw_mask_to_gray8(slice::from_raw_parts(src, h.saturating_mul(src_rb)), w, h, src_rb);
    ptr::copy_nonoverlapping(gray.as_ptr(), dst, gray.len());
}

#[cfg(all(test, not(feature = "zlib")))]
mod tests {
    use super::*;

    #[test]
    fn test_prepare_stream_chunked_matches_slice_bit_exact() {
        struct Reader<'a> {
            data: &'a [u8],
            pos: usize,
            step: usize,
        }
        extern "C" fn read_cb(ctx: *mut c_void, buf: *mut u8, len: usize) -> usize {
            let r = unsafe { &mut *(ctx as *mut Reader<'_>) };
            let rem = r.data.len().saturating_sub(r.pos);
            let n = rem.min(len).min(r.step);
            if n > 0 {
                unsafe { ptr::copy_nonoverlapping(r.data.as_ptr().add(r.pos), buf, n) };
                r.pos += n;
            }
            n
        }
        extern "C" fn write_cb(ctx: *mut c_void, data: *const u8, len: usize) {
            let out = unsafe { &mut *(ctx as *mut Vec<u8>) };
            out.extend_from_slice(unsafe { raw_slice(data, len) });
        }

        let dict = b"<</Type /XObject>>";
        for data_len in [0usize, 15, 22, 4096, 12_345] {
            let data: Vec<u8> = (0..data_len).map(|i| ((i / 17) & 0xFF) as u8).collect();
            let mut slice_out = Vec::new();
            let mut slice_dict = SkiaRsPdfBytes::empty();
            let slice_used = unsafe {
                skia_rs_pdf_prepare_stream_slice(
                    -1,
                    true,
                    dict.as_ptr(),
                    dict.len(),
                    data.as_ptr(),
                    data.len(),
                    Some(write_cb),
                    &mut slice_out as *mut Vec<u8> as *mut c_void,
                    &mut slice_dict,
                )
            };
            let slice_dict_bytes = unsafe { raw_slice(slice_dict.ptr, slice_dict.len).to_vec() };
            unsafe { skia_rs_pdf_bytes_free(slice_dict) };

            for step in [512usize, 4096] {
                let mut reader = Reader { data: &data, pos: 0, step };
                let mut chunk_out = Vec::new();
                let mut chunk_dict = SkiaRsPdfBytes::empty();
                let chunk_used = unsafe {
                    skia_rs_pdf_prepare_stream_chunked(
                        -1,
                        true,
                        dict.as_ptr(),
                        dict.len(),
                        data.len(),
                        Some(read_cb),
                        &mut reader as *mut Reader<'_> as *mut c_void,
                        Some(write_cb),
                        &mut chunk_out as *mut Vec<u8> as *mut c_void,
                        &mut chunk_dict,
                    )
                };
                let chunk_dict_bytes =
                    unsafe { raw_slice(chunk_dict.ptr, chunk_dict.len).to_vec() };
                unsafe { skia_rs_pdf_bytes_free(chunk_dict) };

                assert_eq!(chunk_used, slice_used);
                assert_eq!(chunk_dict_bytes, slice_dict_bytes);
                if slice_used {
                    assert_eq!(chunk_out, slice_out);
                }
            }
        }
    }
}
