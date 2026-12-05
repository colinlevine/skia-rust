//! C++/Rust FFI bindings for `skia-rs-pdf-core` (`P5.8`: the 13 core/font/tag/
//! metadata/deflate files in `src/pdf/`).

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_pdf_core::{
    cid_widths::{self, CidWidthEntry},
    clusterator,
    deflate::DeflateBuffer,
    font,
    metadata::{self, DateTime, MetadataFields},
    resource_dict::{self, ResourceType},
    tag::{
        self, EmittedKid, EmittedOutlineEntry, EmittedStructElem, OutlineEmitter, OutlineMode,
        StructTree, StructTreeEmitter,
    },
    to_unicode,
    type1_font,
    types,
    utils::{self, BitmapKey, ContourBuffer, IRect, Point},
};

// ============================================================================
// Owned byte buffer helper
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsPdfBytes {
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
pub unsafe extern "C" fn skia_rs_pdf_bytes_free(bytes: SkiaRsPdfBytes) {
    if !bytes.ptr.is_null() && bytes.cap > 0 {
        drop(Vec::from_raw_parts(bytes.ptr, bytes.len, bytes.cap));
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
pub unsafe extern "C" fn skia_rs_pdf_clusterator_is_reversed(
    clusters: *const u32,
    count: u32,
) -> bool {
    if clusters.is_null() || count == 0 {
        return false;
    }
    let sl = slice::from_raw_parts(clusters, count as usize);
    clusterator::is_reversed(sl)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_clusterator_next(
    clusters: *const u32,
    has_utf8_text: bool,
    glyph_count: u32,
    text_byte_length: u32,
    current_glyph_index: *mut u32,
) -> SkiaRsPdfClusterInfo {
    if current_glyph_index.is_null() {
        return SkiaRsPdfClusterInfo {
            text_offset: 0,
            text_byte_len: 0,
            glyph_index: 0,
            glyph_count: 0,
            has_text: false,
            valid: false,
        };
    }
    let clusters_opt = if clusters.is_null() || glyph_count == 0 {
        None
    } else {
        Some(slice::from_raw_parts(clusters, glyph_count as usize))
    };
    let cur = &mut *current_glyph_index;
    match clusterator::next_cluster(
        clusters_opt,
        has_utf8_text,
        glyph_count,
        text_byte_length,
        cur,
    ) {
        Some(info) => SkiaRsPdfClusterInfo {
            text_offset: info.text_offset,
            text_byte_len: info.text_byte_len,
            glyph_index: info.glyph_index,
            glyph_count: info.glyph_count,
            has_text: info.has_text,
            valid: true,
        },
        None => SkiaRsPdfClusterInfo {
            text_offset: 0,
            text_byte_len: 0,
            glyph_index: 0,
            glyph_count: 0,
            has_text: false,
            valid: false,
        },
    }
}

// ============================================================================
// 2. SkDeflate
// ============================================================================

pub struct SkiaRsPdfDeflateBuffer(DeflateBuffer);

pub type SkiaRsPdfDeflateChunkCb = extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);

#[no_mangle]
pub extern "C" fn skia_rs_pdf_deflate_new(
    has_output: bool,
    compression_level: i32,
    gzip: bool,
) -> *mut SkiaRsPdfDeflateBuffer {
    Box::into_raw(Box::new(SkiaRsPdfDeflateBuffer(DeflateBuffer::new(
        has_output,
        compression_level,
        gzip,
    ))))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_window_bits(
    buf: *const SkiaRsPdfDeflateBuffer,
) -> i32 {
    if buf.is_null() {
        return 0x0F;
    }
    (*buf).0.window_bits()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_write(
    buf: *mut SkiaRsPdfDeflateBuffer,
    data: *const u8,
    len: usize,
    flush_cb: Option<SkiaRsPdfDeflateChunkCb>,
    ctx: *mut c_void,
) -> bool {
    if buf.is_null() {
        return false;
    }
    let slice = slice_from_raw(data, len);
    (*buf).0.write(slice, |chunk| {
        if let Some(cb) = flush_cb {
            cb(ctx, chunk.as_ptr(), chunk.len());
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_finalize(
    buf: *mut SkiaRsPdfDeflateBuffer,
    finish_cb: Option<SkiaRsPdfDeflateChunkCb>,
    ctx: *mut c_void,
) -> bool {
    if buf.is_null() {
        return false;
    }
    (*buf).0.finalize(|chunk| {
        if let Some(cb) = finish_cb {
            cb(ctx, chunk.as_ptr(), chunk.len());
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_bytes_written(
    buf: *const SkiaRsPdfDeflateBuffer,
) -> usize {
    if buf.is_null() {
        return 0;
    }
    (*buf).0.bytes_written()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_deflate_free(buf: *mut SkiaRsPdfDeflateBuffer) {
    if !buf.is_null() {
        drop(Box::from_raw(buf));
    }
}

// ============================================================================
// 3. SkKeyedImage
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsPdfIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<SkiaRsPdfIRect> for IRect {
    fn from(r: SkiaRsPdfIRect) -> Self {
        IRect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<IRect> for SkiaRsPdfIRect {
    fn from(r: IRect) -> Self {
        SkiaRsPdfIRect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsPdfBitmapKey {
    pub subset: SkiaRsPdfIRect,
    pub id: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_bitmap_key_from_image(
    has_image: bool,
    has_bitmap: bool,
    bounds: SkiaRsPdfIRect,
    origin_x: i32,
    origin_y: i32,
    gen_id: u32,
    unique_id: u32,
) -> SkiaRsPdfBitmapKey {
    let k = utils::bitmap_key_from_image(
        has_image,
        has_bitmap,
        bounds.into(),
        origin_x,
        origin_y,
        gen_id,
        unique_id,
    );
    SkiaRsPdfBitmapKey {
        subset: k.subset.into(),
        id: k.id,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_subset_bitmap_key(
    orig_key: SkiaRsPdfBitmapKey,
    img_bounds: SkiaRsPdfIRect,
    subset: SkiaRsPdfIRect,
    out_intersected: *mut SkiaRsPdfIRect,
    out_new_key: *mut SkiaRsPdfBitmapKey,
) -> bool {
    let orig = BitmapKey {
        subset: orig_key.subset.into(),
        id: orig_key.id,
    };
    match utils::subset_bitmap_key(orig, img_bounds.into(), subset.into()) {
        Some((inter, new_k)) => {
            if !out_intersected.is_null() {
                *out_intersected = inter.into();
            }
            if !out_new_key.is_null() {
                *out_new_key = SkiaRsPdfBitmapKey {
                    subset: new_k.subset.into(),
                    id: new_k.id,
                };
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// 4. SkPDFTypes
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_is_valid_name(name: *const u8, len: usize) -> bool {
    types::is_valid_name(slice_from_raw(name, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_write_name_escaped(
    name: *const u8,
    len: usize,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(len + 1);
    out.push(b'/');
    types::write_name_escaped(&mut out, slice_from_raw(name, len));
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_write_byte_string(
    data: *const u8,
    len: usize,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(len + 2);
    types::write_byte_string(&mut out, slice_from_raw(data, len));
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_write_text_string(
    data: *const u8,
    len: usize,
    out_valid_utf8: *mut bool,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(len + 2);
    let valid = types::write_text_string(&mut out, slice_from_raw(data, len));
    if !out_valid_utf8.is_null() {
        *out_valid_utf8 = valid;
    }
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_write_indirect_ref(obj_num: i32) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(16);
    types::write_indirect_ref(&mut out, obj_num);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_should_compress_stream(
    compression_level: i32,
    compress_enabled: bool,
    raw_len: usize,
) -> bool {
    types::should_compress_stream(compression_level, compress_enabled, raw_len)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_should_use_compressed(
    raw_len: usize,
    compressed_len: usize,
) -> bool {
    types::should_use_compressed(raw_len, compressed_len)
}

// ============================================================================
// 5. SkPDFUtils
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_pdf_blend_mode_name(mode: i32) -> *const c_char {
    let s: Option<&'static [u8]> = match utils::blend_mode_name(mode) {
        Some("Normal") => Some(b"Normal\0"),
        Some("Screen") => Some(b"Screen\0"),
        Some("Overlay") => Some(b"Overlay\0"),
        Some("Darken") => Some(b"Darken\0"),
        Some("Lighten") => Some(b"Lighten\0"),
        Some("ColorDodge") => Some(b"ColorDodge\0"),
        Some("ColorBurn") => Some(b"ColorBurn\0"),
        Some("HardLight") => Some(b"HardLight\0"),
        Some("SoftLight") => Some(b"SoftLight\0"),
        Some("Difference") => Some(b"Difference\0"),
        Some("Exclusion") => Some(b"Exclusion\0"),
        Some("Multiply") => Some(b"Multiply\0"),
        Some("Hue") => Some(b"Hue\0"),
        Some("Saturation") => Some(b"Saturation\0"),
        Some("Color") => Some(b"Color\0"),
        Some("Luminosity") => Some(b"Luminosity\0"),
        _ => None,
    };
    match s {
        Some(bytes) => bytes.as_ptr() as *const c_char,
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_color_to_decimal(value: u8, out_buf: *mut u8) -> usize {
    let (buf, len) = utils::color_to_decimal(value);
    if !out_buf.is_null() {
        ptr::copy_nonoverlapping(buf.as_ptr(), out_buf, len + 1);
    }
    len
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_color_to_decimal_f(value: f32, out_buf: *mut u8) -> usize {
    let (buf, len) = utils::color_to_decimal_f(value);
    if !out_buf.is_null() {
        ptr::copy_nonoverlapping(buf.as_ptr(), out_buf, len + 1);
    }
    len
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_move_to(x: f32, y: f32) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(32);
    utils::move_to(x, y, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_append_line(x: f32, y: f32) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(32);
    utils::append_line(x, y, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_append_rectangle(
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(64);
    utils::append_rectangle(left, top, right, bottom, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_close_path() -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(2);
    utils::close_path(&mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_paint_path(style: u32, fill_type: u32) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(4);
    utils::paint_path(style, fill_type, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_apply_graphic_state(object_index: i32) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(16);
    utils::apply_graphic_state(object_index, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_apply_pattern(object_index: i32) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(48);
    utils::apply_pattern(object_index, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_append_transform(affine: *const f32) -> SkiaRsPdfBytes {
    if affine.is_null() {
        return SkiaRsPdfBytes::empty();
    }
    let s = slice::from_raw_parts(affine, 6);
    let mut out = Vec::with_capacity(64);
    utils::append_transform([s[0], s[1], s[2], s[3], s[4], s[5]], &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

pub struct SkiaRsPdfContourBuffer(ContourBuffer);

#[no_mangle]
pub extern "C" fn skia_rs_pdf_contour_new(
    preserve_empty_verbs: bool,
    discard_empty_area: bool,
) -> *mut SkiaRsPdfContourBuffer {
    Box::into_raw(Box::new(SkiaRsPdfContourBuffer(ContourBuffer::new(
        preserve_empty_verbs,
        discard_empty_area,
    ))))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_contour_move(
    cb: *mut SkiaRsPdfContourBuffer,
    x0: f32,
    y0: f32,
) {
    if !cb.is_null() {
        (*cb).0.append_move(Point { x: x0, y: y0 });
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_contour_line(
    cb: *mut SkiaRsPdfContourBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) {
    if !cb.is_null() {
        (*cb)
            .0
            .append_line(Point { x: x0, y: y0 }, Point { x: x1, y: y1 });
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_contour_quad(
    cb: *mut SkiaRsPdfContourBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
) {
    if !cb.is_null() {
        (*cb).0.append_quad(
            Point { x: x0, y: y0 },
            Point { x: x1, y: y1 },
            Point { x: x2, y: y2 },
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_contour_conic_quad(
    cb: *mut SkiaRsPdfContourBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
) {
    if !cb.is_null() {
        (*cb).0.append_conic_quad(
            Point { x: x0, y: y0 },
            Point { x: x1, y: y1 },
            Point { x: x2, y: y2 },
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_contour_cubic(
    cb: *mut SkiaRsPdfContourBuffer,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    x3: f32,
    y3: f32,
) {
    if !cb.is_null() {
        (*cb).0.append_cubic(
            Point { x: x0, y: y0 },
            Point { x: x1, y: y1 },
            Point { x: x2, y: y2 },
            Point { x: x3, y: y3 },
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_contour_close(cb: *mut SkiaRsPdfContourBuffer) {
    if !cb.is_null() {
        (*cb).0.append_close();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_contour_finish(
    cb: *mut SkiaRsPdfContourBuffer,
    out_wrote_content: *mut bool,
) -> SkiaRsPdfBytes {
    if cb.is_null() {
        if !out_wrote_content.is_null() {
            *out_wrote_content = false;
        }
        return SkiaRsPdfBytes::empty();
    }
    let boxed = Box::from_raw(cb);
    let (bytes, wrote) = boxed.0.finish();
    if !out_wrote_content.is_null() {
        *out_wrote_content = wrote;
    }
    SkiaRsPdfBytes::from_vec(bytes)
}

// ============================================================================
// 6. SkPDFMetadata
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsPdfDateTime {
    pub time_zone_minutes: i16,
    pub year: u16,
    pub month: u8,
    pub day_of_week: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl From<SkiaRsPdfDateTime> for DateTime {
    fn from(dt: SkiaRsPdfDateTime) -> Self {
        DateTime {
            time_zone_minutes: dt.time_zone_minutes,
            year: dt.year,
            month: dt.month,
            day_of_week: dt.day_of_week,
            day: dt.day,
            hour: dt.hour,
            minute: dt.minute,
            second: dt.second,
        }
    }
}

#[repr(C)]
pub struct SkiaRsPdfMetadataFields {
    pub title_ptr: *const u8,
    pub title_len: usize,
    pub author_ptr: *const u8,
    pub author_len: usize,
    pub subject_ptr: *const u8,
    pub subject_len: usize,
    pub keywords_ptr: *const u8,
    pub keywords_len: usize,
    pub creator_ptr: *const u8,
    pub creator_len: usize,
    pub producer_ptr: *const u8,
    pub producer_len: usize,
    pub creation: SkiaRsPdfDateTime,
    pub modified: SkiaRsPdfDateTime,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_date_is_zero(dt: *const SkiaRsPdfDateTime) -> bool {
    if dt.is_null() {
        return true;
    }
    DateTime::from(*dt).is_zero()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_format_date(dt: *const SkiaRsPdfDateTime) -> SkiaRsPdfBytes {
    if dt.is_null() {
        return SkiaRsPdfBytes::empty();
    }
    SkiaRsPdfBytes::from_string(DateTime::from(*dt).to_pdf_date())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_escape_xml(
    input_ptr: *const u8,
    input_len: usize,
    before_ptr: *const u8,
    before_len: usize,
    after_ptr: *const u8,
    after_len: usize,
) -> SkiaRsPdfBytes {
    let input = str_from_raw(input_ptr, input_len);
    let before = if before_ptr.is_null() {
        None
    } else {
        Some(str_from_raw(before_ptr, before_len))
    };
    let after = if after_ptr.is_null() {
        None
    } else {
        Some(str_from_raw(after_ptr, after_len))
    };
    SkiaRsPdfBytes::from_string(metadata::escape_xml(input, before, after))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_create_uuid(
    meta: *const SkiaRsPdfMetadataFields,
    msec: f64,
    now: *const SkiaRsPdfDateTime,
    out_uuid: *mut u8,
) {
    if meta.is_null() || now.is_null() || out_uuid.is_null() {
        return;
    }
    let m = &*meta;
    let fields = MetadataFields {
        title: str_from_raw(m.title_ptr, m.title_len),
        author: str_from_raw(m.author_ptr, m.author_len),
        subject: str_from_raw(m.subject_ptr, m.subject_len),
        keywords: str_from_raw(m.keywords_ptr, m.keywords_len),
        creator: str_from_raw(m.creator_ptr, m.creator_len),
        producer: str_from_raw(m.producer_ptr, m.producer_len),
        creation: DateTime::from(m.creation),
        modified: DateTime::from(m.modified),
    };
    let uuid = metadata::create_uuid(&fields, msec, DateTime::from(*now));
    ptr::copy_nonoverlapping(uuid.as_ptr(), out_uuid, 16);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_make_xmp_xml(
    meta: *const SkiaRsPdfMetadataFields,
    doc_uuid: *const u8,
    instance_uuid: *const u8,
) -> SkiaRsPdfBytes {
    if meta.is_null() || doc_uuid.is_null() || instance_uuid.is_null() {
        return SkiaRsPdfBytes::empty();
    }
    let m = &*meta;
    let fields = MetadataFields {
        title: str_from_raw(m.title_ptr, m.title_len),
        author: str_from_raw(m.author_ptr, m.author_len),
        subject: str_from_raw(m.subject_ptr, m.subject_len),
        keywords: str_from_raw(m.keywords_ptr, m.keywords_len),
        creator: str_from_raw(m.creator_ptr, m.creator_len),
        producer: str_from_raw(m.producer_ptr, m.producer_len),
        creation: DateTime::from(m.creation),
        modified: DateTime::from(m.modified),
    };
    let mut doc_arr = [0u8; 16];
    let mut inst_arr = [0u8; 16];
    ptr::copy_nonoverlapping(doc_uuid, doc_arr.as_mut_ptr(), 16);
    ptr::copy_nonoverlapping(instance_uuid, inst_arr.as_mut_ptr(), 16);
    SkiaRsPdfBytes::from_string(metadata::make_xmp_xml(&fields, &doc_arr, &inst_arr))
}

// ============================================================================
// 7. SkPDFResourceDict
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_pdf_write_resource_name(res_type: u32, key: i32) -> SkiaRsPdfBytes {
    let Some(ty) = ResourceType::from_u32(res_type) else {
        return SkiaRsPdfBytes::empty();
    };
    let mut out = Vec::with_capacity(16);
    resource_dict::write_resource_name(&mut out, ty, key);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_format_resource_name(res_type: u32, key: i32) -> SkiaRsPdfBytes {
    let Some(ty) = ResourceType::from_u32(res_type) else {
        return SkiaRsPdfBytes::empty();
    };
    SkiaRsPdfBytes::from_string(resource_dict::format_resource_name(ty, key))
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_resource_type_dict_key(res_type: u32) -> *const c_char {
    match ResourceType::from_u32(res_type) {
        Some(ResourceType::ExtGState) => b"ExtGState\0".as_ptr() as *const c_char,
        Some(ResourceType::Pattern) => b"Pattern\0".as_ptr() as *const c_char,
        Some(ResourceType::XObject) => b"XObject\0".as_ptr() as *const c_char,
        Some(ResourceType::Font) => b"Font\0".as_ptr() as *const c_char,
        None => ptr::null(),
    }
}

// ============================================================================
// 8. SkPDFTag
// ============================================================================

pub struct SkiaRsPdfStructTree(StructTree);

#[no_mangle]
pub extern "C" fn skia_rs_pdf_tag_string_from_elem_id(elem_id: i32) -> SkiaRsPdfBytes {
    SkiaRsPdfBytes::from_string(tag::string_from_elem_id(elem_id))
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_tag_tree_new(outline_mode: i32) -> *mut SkiaRsPdfStructTree {
    Box::into_raw(Box::new(SkiaRsPdfStructTree(StructTree::new(
        OutlineMode::from_i32(outline_mode),
    ))))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_free(tree: *mut SkiaRsPdfStructTree) {
    if !tree.is_null() {
        drop(Box::from_raw(tree));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_add_elem(
    tree: *mut SkiaRsPdfStructTree,
    has_parent: bool,
    parent_idx: usize,
    elem_id: i32,
    type_ptr: *const u8,
    type_len: usize,
    alt_ptr: *const u8,
    alt_len: usize,
    lang_ptr: *const u8,
    lang_len: usize,
    attr_ids_ptr: *const i32,
    attr_ids_len: usize,
    parent_want_title: bool,
    out_want_title: *mut bool,
) -> usize {
    if tree.is_null() {
        return 0;
    }
    let type_str = str_from_raw(type_ptr, type_len);
    let alt = slice_from_raw(alt_ptr, alt_len);
    let lang = slice_from_raw(lang_ptr, lang_len);
    let attr_ids = if attr_ids_ptr.is_null() || attr_ids_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(attr_ids_ptr, attr_ids_len)
    };
    let (idx, wt) = (*tree).0.add_elem(
        if has_parent { Some(parent_idx) } else { None },
        elem_id,
        type_str,
        alt,
        lang,
        attr_ids,
        parent_want_title,
    );
    if !out_want_title.is_null() {
        *out_want_title = wt;
    }
    idx
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_create_mark(
    tree: *mut SkiaRsPdfStructTree,
    elem_id: i32,
    page_index: u32,
    struct_parents_key: *mut i32,
    out_elem_idx: *mut usize,
    out_mark_idx: *mut usize,
) -> bool {
    if tree.is_null() || struct_parents_key.is_null() {
        return false;
    }
    let key = &mut *struct_parents_key;
    match (*tree).0.create_mark_for_elem_id(elem_id, page_index, key) {
        Some((eidx, midx)) => {
            if !out_elem_idx.is_null() {
                *out_elem_idx = eidx;
            }
            if !out_mark_idx.is_null() {
                *out_mark_idx = midx;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_mcid(
    tree: *const SkiaRsPdfStructTree,
    elem_idx: usize,
    mark_idx: usize,
) -> i32 {
    if tree.is_null() {
        return -1;
    }
    (*tree).0.mark_mcid(elem_idx, mark_idx)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_elem_id(
    tree: *const SkiaRsPdfStructTree,
    elem_idx: usize,
) -> i32 {
    if tree.is_null() {
        return 0;
    }
    (*tree).0.mark_elem_id(elem_idx)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_struct_type(
    tree: *const SkiaRsPdfStructTree,
    elem_idx: usize,
) -> SkiaRsPdfBytes {
    if tree.is_null() {
        return SkiaRsPdfBytes::empty();
    }
    SkiaRsPdfBytes::from_vec((*tree).0.mark_struct_type(elem_idx).as_bytes().to_vec())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_mark_accumulate(
    tree: *mut SkiaRsPdfStructTree,
    elem_idx: usize,
    mark_idx: usize,
    x: f32,
    y: f32,
) {
    if !tree.is_null() {
        (*tree).0.mark_accumulate(elem_idx, mark_idx, x, y);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_set_content_stream_ref(
    tree: *mut SkiaRsPdfStructTree,
    key: i32,
    ref_num: i32,
) {
    if !tree.is_null() {
        (*tree).0.set_content_stream_ref(key, ref_num);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_get_content_stream_ref(
    tree: *const SkiaRsPdfStructTree,
    key: i32,
) -> i32 {
    if tree.is_null() {
        return -1;
    }
    (*tree).0.get_content_stream_ref(key)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_create_struct_parent_key(
    tree: *mut SkiaRsPdfStructTree,
    elem_id: i32,
    page_index: u32,
    content_item_ref: i32,
) -> i32 {
    if tree.is_null() {
        return -1;
    }
    (*tree)
        .0
        .create_struct_parent_key_for_elem_id(elem_id, page_index, content_item_ref)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_get_content_item_ref(
    tree: *const SkiaRsPdfStructTree,
    key: i32,
) -> i32 {
    if tree.is_null() {
        return -1;
    }
    (*tree).0.get_content_item_ref(key)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_add_title(
    tree: *mut SkiaRsPdfStructTree,
    elem_id: i32,
    title_ptr: *const u8,
    title_len: usize,
) {
    if !tree.is_null() {
        (*tree)
            .0
            .add_struct_elem_title(elem_id, slice_from_raw(title_ptr, title_len));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_root_language(
    tree: *const SkiaRsPdfStructTree,
) -> SkiaRsPdfBytes {
    if tree.is_null() {
        return SkiaRsPdfBytes::empty();
    }
    SkiaRsPdfBytes::from_vec((*tree).0.root_language().to_vec())
}

/// FFI representation of `EmittedKid`.
/// `kind`: 0 = ChildRef, 1 = Mcid, 2 = Mcr, 3 = Objr.
#[repr(C)]
pub struct SkiaRsPdfTagKid {
    pub kind: u8,
    pub has_page_index: bool,
    pub has_stm_ref: bool,
    pub val_a: i32,
    pub val_b: i32,
    pub page_index: u32,
}

#[repr(C)]
pub struct SkiaRsPdfTagEmitElem {
    pub elem_idx: usize,
    pub self_ref: i32,
    pub parent_ref: i32,
    pub struct_type_ptr: *const u8,
    pub struct_type_len: usize,
    pub alt_ptr: *const u8,
    pub alt_len: usize,
    pub lang_ptr: *const u8,
    pub lang_len: usize,
    pub has_pg_page: bool,
    pub pg_page_index: u32,
    pub kids_ptr: *const SkiaRsPdfTagKid,
    pub kids_len: usize,
    pub id_ptr: *const u8,
    pub id_len: usize,
}

#[repr(C)]
pub struct SkiaRsPdfParentTreePair {
    pub key: i32,
    pub ref_num: i32,
}

#[repr(C)]
pub struct SkiaRsPdfIdTreePair {
    pub id_ptr: *const u8,
    pub id_len: usize,
    pub ref_num: i32,
}

#[repr(C)]
pub struct SkiaRsPdfTagEmitCallbacks {
    pub reserve_ref: extern "C" fn(ctx: *mut c_void) -> i32,
    pub emit_struct_elem:
        extern "C" fn(ctx: *mut c_void, elem: *const SkiaRsPdfTagEmitElem) -> i32,
    pub emit_mcid_array: extern "C" fn(ctx: *mut c_void, refs: *const i32, len: usize) -> i32,
    pub emit_parent_tree:
        extern "C" fn(ctx: *mut c_void, pairs: *const SkiaRsPdfParentTreePair, len: usize) -> i32,
    pub emit_id_tree:
        extern "C" fn(ctx: *mut c_void, pairs: *const SkiaRsPdfIdTreePair, len: usize) -> i32,
    pub emit_root: extern "C" fn(
        ctx: *mut c_void,
        root_ref: i32,
        root_elem_ref: i32,
        parent_tree_next_key: i32,
        parent_tree_ref: i32,
        has_id_tree: bool,
        id_tree_ref: i32,
    ) -> i32,
}

struct FfiStructTreeEmitter<'a> {
    cbs: &'a SkiaRsPdfTagEmitCallbacks,
    ctx: *mut c_void,
}

impl<'a> StructTreeEmitter for FfiStructTreeEmitter<'a> {
    fn reserve_ref(&mut self) -> i32 {
        (self.cbs.reserve_ref)(self.ctx)
    }

    fn emit_struct_elem(&mut self, elem: &EmittedStructElem<'_>) -> i32 {
        let ffi_kids: Vec<SkiaRsPdfTagKid> = elem
            .kids
            .iter()
            .map(|&k| match k {
                EmittedKid::ChildRef(r) => SkiaRsPdfTagKid {
                    kind: 0,
                    has_page_index: false,
                    has_stm_ref: false,
                    val_a: r,
                    val_b: 0,
                    page_index: 0,
                },
                EmittedKid::Mcid(m) => SkiaRsPdfTagKid {
                    kind: 1,
                    has_page_index: false,
                    has_stm_ref: false,
                    val_a: m,
                    val_b: 0,
                    page_index: 0,
                },
                EmittedKid::Mcr {
                    page_index,
                    stm_ref,
                    mcid,
                } => SkiaRsPdfTagKid {
                    kind: 2,
                    has_page_index: page_index.is_some(),
                    has_stm_ref: stm_ref.is_some(),
                    val_a: mcid,
                    val_b: stm_ref.unwrap_or(-1),
                    page_index: page_index.unwrap_or(0),
                },
                EmittedKid::Objr {
                    obj_ref,
                    page_index,
                } => SkiaRsPdfTagKid {
                    kind: 3,
                    has_page_index: true,
                    has_stm_ref: false,
                    val_a: obj_ref,
                    val_b: 0,
                    page_index,
                },
            })
            .collect();

        let (id_ptr, id_len) = match &elem.id_string {
            Some(s) => (s.as_ptr(), s.len()),
            None => (ptr::null(), 0),
        };
        let ffi_elem = SkiaRsPdfTagEmitElem {
            elem_idx: elem.elem_idx,
            self_ref: elem.self_ref,
            parent_ref: elem.parent_ref,
            struct_type_ptr: elem.struct_type.as_ptr(),
            struct_type_len: elem.struct_type.len(),
            alt_ptr: elem.alt.as_ptr(),
            alt_len: elem.alt.len(),
            lang_ptr: elem.lang.as_ptr(),
            lang_len: elem.lang.len(),
            has_pg_page: elem.pg_page_index.is_some(),
            pg_page_index: elem.pg_page_index.unwrap_or(0),
            kids_ptr: ffi_kids.as_ptr(),
            kids_len: ffi_kids.len(),
            id_ptr,
            id_len,
        };
        (self.cbs.emit_struct_elem)(self.ctx, &ffi_elem)
    }

    fn emit_mcid_array(&mut self, elem_refs: &[i32]) -> i32 {
        (self.cbs.emit_mcid_array)(self.ctx, elem_refs.as_ptr(), elem_refs.len())
    }

    fn emit_parent_tree(&mut self, nums: &[(i32, i32)]) -> i32 {
        let pairs: Vec<SkiaRsPdfParentTreePair> = nums
            .iter()
            .map(|&(key, ref_num)| SkiaRsPdfParentTreePair { key, ref_num })
            .collect();
        (self.cbs.emit_parent_tree)(self.ctx, pairs.as_ptr(), pairs.len())
    }

    fn emit_id_tree(&mut self, sorted_entries: &[(String, i32)]) -> i32 {
        let pairs: Vec<SkiaRsPdfIdTreePair> = sorted_entries
            .iter()
            .map(|(s, r)| SkiaRsPdfIdTreePair {
                id_ptr: s.as_ptr(),
                id_len: s.len(),
                ref_num: *r,
            })
            .collect();
        (self.cbs.emit_id_tree)(self.ctx, pairs.as_ptr(), pairs.len())
    }

    fn emit_struct_tree_root(
        &mut self,
        root_ref: i32,
        root_elem_ref: i32,
        parent_tree_next_key: i32,
        parent_tree_ref: i32,
        id_tree_ref: Option<i32>,
    ) -> i32 {
        (self.cbs.emit_root)(
            self.ctx,
            root_ref,
            root_elem_ref,
            parent_tree_next_key,
            parent_tree_ref,
            id_tree_ref.is_some(),
            id_tree_ref.unwrap_or(-1),
        )
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_emit_root(
    tree: *mut SkiaRsPdfStructTree,
    callbacks: *const SkiaRsPdfTagEmitCallbacks,
    ctx: *mut c_void,
) -> i32 {
    if tree.is_null() || callbacks.is_null() {
        return -1;
    }
    let mut emitter = FfiStructTreeEmitter {
        cbs: &*callbacks,
        ctx,
    };
    (*tree).0.emit_struct_tree_root(&mut emitter)
}

#[repr(C)]
pub struct SkiaRsPdfOutlineEntry {
    pub self_ref: i32,
    pub title_ptr: *const u8,
    pub title_len: usize,
    pub has_dest: bool,
    pub dest_page_index: u32,
    pub dest_x: f32,
    pub dest_y: f32,
    pub parent_ref: i32,
    pub has_se: bool,
    pub se_ref: i32,
    pub has_prev: bool,
    pub prev_ref: i32,
    pub has_next: bool,
    pub next_ref: i32,
    pub has_children: bool,
    pub first_ref: i32,
    pub last_ref: i32,
    pub count: usize,
    pub se_before_parent: bool,
}

#[repr(C)]
pub struct SkiaRsPdfOutlineEmitCallbacks {
    pub reserve_ref: extern "C" fn(ctx: *mut c_void) -> i32,
    pub emit_entry: extern "C" fn(ctx: *mut c_void, entry: *const SkiaRsPdfOutlineEntry),
    pub emit_root: extern "C" fn(
        ctx: *mut c_void,
        outline_ref: i32,
        first_ref: i32,
        last_ref: i32,
        count: usize,
    ) -> i32,
}

struct FfiOutlineEmitter<'a> {
    cbs: &'a SkiaRsPdfOutlineEmitCallbacks,
    ctx: *mut c_void,
}

impl<'a> OutlineEmitter for FfiOutlineEmitter<'a> {
    fn reserve_ref(&mut self) -> i32 {
        (self.cbs.reserve_ref)(self.ctx)
    }

    fn emit_outline_entry(&mut self, entry: &EmittedOutlineEntry) {
        let ffi_entry = SkiaRsPdfOutlineEntry {
            self_ref: entry.self_ref,
            title_ptr: entry.title.as_ptr(),
            title_len: entry.title.len(),
            has_dest: entry.dest_page_index.is_some(),
            dest_page_index: entry.dest_page_index.unwrap_or(0),
            dest_x: entry.dest_x,
            dest_y: entry.dest_y,
            parent_ref: entry.parent_ref,
            has_se: entry.se_ref.is_some(),
            se_ref: entry.se_ref.unwrap_or(-1),
            has_prev: entry.prev_ref.is_some(),
            prev_ref: entry.prev_ref.unwrap_or(-1),
            has_next: entry.next_ref.is_some(),
            next_ref: entry.next_ref.unwrap_or(-1),
            has_children: entry.count.is_some(),
            first_ref: entry.first_ref.unwrap_or(-1),
            last_ref: entry.last_ref.unwrap_or(-1),
            count: entry.count.unwrap_or(0),
            se_before_parent: entry.se_before_parent,
        };
        (self.cbs.emit_entry)(self.ctx, &ffi_entry);
    }

    fn emit_outline_root(
        &mut self,
        outline_ref: i32,
        first_ref: i32,
        last_ref: i32,
        count: usize,
    ) -> i32 {
        (self.cbs.emit_root)(self.ctx, outline_ref, first_ref, last_ref, count)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_tag_tree_make_outline(
    tree: *const SkiaRsPdfStructTree,
    callbacks: *const SkiaRsPdfOutlineEmitCallbacks,
    ctx: *mut c_void,
) -> i32 {
    if tree.is_null() || callbacks.is_null() {
        return -1;
    }
    let mut emitter = FfiOutlineEmitter {
        cbs: &*callbacks,
        ctx,
    };
    (*tree).0.make_outline(&mut emitter)
}

// ============================================================================
// 9. SkPDFMakeCIDGlyphWidthsArray
// ============================================================================

pub type SkiaRsPdfCidRunCb =
    extern "C" fn(ctx: *mut c_void, first_gid: u16, last_gid: u16, advance: f32);
pub type SkiaRsPdfCidRangeCb =
    extern "C" fn(ctx: *mut c_void, first_gid: u16, widths: *const f32, count: usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_compute_cid_widths(
    glyph_ids: *const u16,
    raw_advances: *const f32,
    count: usize,
    em_size: u16,
    out_default_advance: *mut i32,
    run_cb: Option<SkiaRsPdfCidRunCb>,
    range_cb: Option<SkiaRsPdfCidRangeCb>,
    ctx: *mut c_void,
) {
    let gids = if glyph_ids.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(glyph_ids, count)
    };
    let advs = if raw_advances.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(raw_advances, count)
    };
    let result = cid_widths::compute_cid_glyph_widths(gids, advs, em_size);
    if !out_default_advance.is_null() {
        *out_default_advance = result.default_advance;
    }
    for entry in result.entries {
        match entry {
            CidWidthEntry::Run {
                first_gid,
                last_gid,
                advance,
            } => {
                if let Some(cb) = run_cb {
                    cb(ctx, first_gid, last_gid, advance);
                }
            }
            CidWidthEntry::Range { first_gid, widths } => {
                if let Some(cb) = range_cb {
                    cb(ctx, first_gid, widths.as_ptr(), widths.len());
                }
            }
        }
    }
}

// ============================================================================
// 10. SkPDFMakeToUnicodeCmap
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfUnicodeExEntry {
    pub glyph_id: u16,
    pub utf8_ptr: *const u8,
    pub utf8_len: usize,
}

pub type SkiaRsPdfSubsetHasCb = extern "C" fn(ctx: *mut c_void, gid: u16) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_append_cmap_sections(
    glyph_to_unicode: *const i32,
    glyph_to_unicode_len: usize,
    ex_entries: *const SkiaRsPdfUnicodeExEntry,
    ex_len: usize,
    subset_has_cb: Option<SkiaRsPdfSubsetHasCb>,
    subset_ctx: *mut c_void,
    multi_byte_glyphs: bool,
    first_glyph_id: u16,
    last_glyph_id: u16,
) -> SkiaRsPdfBytes {
    let g2u = if glyph_to_unicode.is_null() || glyph_to_unicode_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(glyph_to_unicode, glyph_to_unicode_len)
    };
    let mut ex_vec: Vec<(u16, &[u8])> = Vec::with_capacity(ex_len);
    if !ex_entries.is_null() && ex_len > 0 {
        let raw = slice::from_raw_parts(ex_entries, ex_len);
        for item in raw {
            ex_vec.push((item.glyph_id, slice_from_raw(item.utf8_ptr, item.utf8_len)));
        }
    }
    let mut out = Vec::new();
    match subset_has_cb {
        Some(cb) => {
            to_unicode::append_cmap_sections(
                g2u,
                &ex_vec,
                Some(|gid| cb(subset_ctx, gid)),
                multi_byte_glyphs,
                first_glyph_id,
                last_glyph_id,
                &mut out,
            );
        }
        None => {
            to_unicode::append_cmap_sections(
                g2u,
                &ex_vec,
                None::<fn(u16) -> bool>,
                multi_byte_glyphs,
                first_glyph_id,
                last_glyph_id,
                &mut out,
            );
        }
    }
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_make_tounicode_cmap(
    glyph_to_unicode: *const i32,
    glyph_to_unicode_len: usize,
    ex_entries: *const SkiaRsPdfUnicodeExEntry,
    ex_len: usize,
    subset_has_cb: Option<SkiaRsPdfSubsetHasCb>,
    subset_ctx: *mut c_void,
    multi_byte_glyphs: bool,
    first_glyph_id: u16,
    last_glyph_id: u16,
) -> SkiaRsPdfBytes {
    let g2u = if glyph_to_unicode.is_null() || glyph_to_unicode_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(glyph_to_unicode, glyph_to_unicode_len)
    };
    let mut ex_vec: Vec<(u16, &[u8])> = Vec::with_capacity(ex_len);
    if !ex_entries.is_null() && ex_len > 0 {
        let raw = slice::from_raw_parts(ex_entries, ex_len);
        for item in raw {
            ex_vec.push((item.glyph_id, slice_from_raw(item.utf8_ptr, item.utf8_len)));
        }
    }
    let out = match subset_has_cb {
        Some(cb) => to_unicode::make_tounicode_cmap(
            g2u,
            &ex_vec,
            Some(|gid| cb(subset_ctx, gid)),
            multi_byte_glyphs,
            first_glyph_id,
            last_glyph_id,
        ),
        None => to_unicode::make_tounicode_cmap(
            g2u,
            &ex_vec,
            None::<fn(u16) -> bool>,
            multi_byte_glyphs,
            first_glyph_id,
            last_glyph_id,
        ),
    };
    SkiaRsPdfBytes::from_vec(out)
}

// ============================================================================
// 11. SkPDFType1Font
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfType1Converted {
    pub data: SkiaRsPdfBytes,
    pub header_len: usize,
    pub data_len: usize,
    pub trailer_len: usize,
    pub ok: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_convert_type1_font_stream(
    src: *const u8,
    len: usize,
) -> SkiaRsPdfType1Converted {
    match type1_font::convert_type1_font_stream(slice_from_raw(src, len)) {
        Some(conv) => SkiaRsPdfType1Converted {
            data: SkiaRsPdfBytes::from_vec(conv.data),
            header_len: conv.header_len,
            data_len: conv.data_len,
            trailer_len: conv.trailer_len,
            ok: true,
        },
        None => SkiaRsPdfType1Converted {
            data: SkiaRsPdfBytes::empty(),
            header_len: 0,
            data_len: 0,
            trailer_len: 0,
            ok: false,
        },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_from_font_units(scaled: f32, em_size: u16) -> f32 {
    cid_widths::from_font_units(scaled, em_size)
}

// ============================================================================
// 12 & 13. SkPDFFont & SkPDFSubsetFont
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_pdf_font_can_embed(metrics_flags: u8) -> bool {
    font::can_embed(metrics_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_font_can_subset(metrics_flags: u8) -> bool {
    font::can_subset(metrics_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_font_resolve_type(
    metrics_flags: u8,
    metrics_font_type: u8,
    has_mask_filter: bool,
    can_subset_table_based: bool,
) -> u8 {
    font::resolve_font_type(
        metrics_flags,
        metrics_font_type,
        has_mask_filter,
        can_subset_table_based,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_font_compute_resource_range(
    base_font_type: u8,
    glyph_is_empty: bool,
    glyph_has_unmodified_path: bool,
    gid: u16,
    typeface_glyph_count: i32,
    out_effective_type: *mut u8,
    out_subset_code: *mut u16,
    out_first_nonzero: *mut u16,
    out_last_glyph: *mut u16,
) {
    let r = font::compute_font_resource_range(
        base_font_type,
        glyph_is_empty,
        glyph_has_unmodified_path,
        gid,
        typeface_glyph_count,
    );
    if !out_effective_type.is_null() {
        *out_effective_type = r.effective_type;
    }
    if !out_subset_code.is_null() {
        *out_subset_code = r.subset_code;
    }
    if !out_first_nonzero.is_null() {
        *out_first_nonzero = r.first_nonzero_glyph;
    }
    if !out_last_glyph.is_null() {
        *out_last_glyph = r.last_glyph;
    }
}

#[repr(C)]
pub struct SkiaRsPdfCommonFontDesc {
    pub flags: u32,
    pub ascent: f32,
    pub descent: f32,
    pub stem_v: f32,
    pub cap_height: f32,
    pub italic_angle: i16,
    pub bbox_left: f32,
    pub bbox_bottom: f32,
    pub bbox_right: f32,
    pub bbox_top: f32,
    pub has_missing_width: bool,
    pub missing_width: f32,
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_font_common_descriptor(
    style_flags: u32,
    ascent: i16,
    descent: i16,
    stem_v: i16,
    cap_height: i16,
    italic_angle: i16,
    bbox_left: i32,
    bbox_top: i32,
    bbox_right: i32,
    bbox_bottom: i32,
    em_size: u16,
    default_width: i16,
) -> SkiaRsPdfCommonFontDesc {
    let d = font::compute_common_font_descriptor(
        style_flags,
        ascent,
        descent,
        stem_v,
        cap_height,
        italic_angle,
        bbox_left,
        bbox_top,
        bbox_right,
        bbox_bottom,
        em_size,
        default_width,
    );
    SkiaRsPdfCommonFontDesc {
        flags: d.flags,
        ascent: d.ascent,
        descent: d.descent,
        stem_v: d.stem_v,
        cap_height: d.cap_height,
        italic_angle: d.italic_angle,
        bbox_left: d.bbox_left,
        bbox_bottom: d.bbox_bottom,
        bbox_right: d.bbox_right,
        bbox_top: d.bbox_top,
        has_missing_width: d.has_missing_width,
        missing_width: d.missing_width,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_type3_stretch_name(font_style_width: i32) -> *const c_char {
    match font::type3_stretch_name(font_style_width) {
        "UltraCondensed" => b"UltraCondensed\0".as_ptr() as *const c_char,
        "ExtraCondensed" => b"ExtraCondensed\0".as_ptr() as *const c_char,
        "Condensed" => b"Condensed\0".as_ptr() as *const c_char,
        "SemiCondensed" => b"SemiCondensed\0".as_ptr() as *const c_char,
        "Normal" => b"Normal\0".as_ptr() as *const c_char,
        "SemiExpanded" => b"SemiExpanded\0".as_ptr() as *const c_char,
        "Expanded" => b"Expanded\0".as_ptr() as *const c_char,
        "ExtraExpanded" => b"ExtraExpanded\0".as_ptr() as *const c_char,
        _ => b"UltraExpanded\0".as_ptr() as *const c_char,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_type3_font_weight(font_style_weight: i32) -> i32 {
    font::type3_font_weight(font_style_weight)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_type3_char_name(gid: u16) -> SkiaRsPdfBytes {
    SkiaRsPdfBytes::from_string(font::type3_char_name(gid))
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_format_glyph_width_and_bbox(
    width: f32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(64);
    font::format_glyph_width_and_bbox(width, left, top, right, bottom, &mut out);
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_format_type3_drawable_charproc(
    advance_x: f32,
    char_name_ptr: *const u8,
    char_name_len: usize,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(48);
    font::format_type3_drawable_charproc(
        advance_x,
        str_from_raw(char_name_ptr, char_name_len),
        &mut out,
    );
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_format_type3_color_bitmap_charproc(
    advance_x: f32,
    img_width: i32,
    img_height: i32,
    offset_x: i32,
    offset_y: i32,
    bitmap_scale: f32,
    char_name_ptr: *const u8,
    char_name_len: usize,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(96);
    font::format_type3_color_bitmap_charproc(
        advance_x,
        img_width,
        img_height,
        offset_x,
        offset_y,
        bitmap_scale,
        str_from_raw(char_name_ptr, char_name_len),
        &mut out,
    );
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_format_type3_gray_bitmap_charproc(
    advance_x: f32,
    box_left: i32,
    box_top: i32,
    box_right: i32,
    box_bottom: i32,
    bitmap_scale: f32,
    offset_x: i32,
    offset_y: i32,
    smask_gs_ref: i32,
    img_width: i32,
    img_height: i32,
) -> SkiaRsPdfBytes {
    let mut out = Vec::with_capacity(128);
    font::format_type3_gray_bitmap_charproc(
        advance_x,
        box_left,
        box_top,
        box_right,
        box_bottom,
        bitmap_scale,
        offset_x,
        offset_y,
        smask_gs_ref,
        img_width,
        img_height,
        &mut out,
    );
    SkiaRsPdfBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_expand_bw_mask_to_gray8(
    src: *const u8,
    width: usize,
    height: usize,
    src_row_bytes: usize,
    dst: *mut u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let src_len = height.saturating_mul(src_row_bytes);
    let src_slice = slice::from_raw_parts(src, src_len);
    let gray = font::expand_bw_mask_to_gray8(src_slice, width, height, src_row_bytes);
    ptr::copy_nonoverlapping(gray.as_ptr(), dst, gray.len());
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_can_subset_table_based_version(
    major: u32,
    minor: u32,
    micro: u32,
) -> bool {
    font::can_subset_table_based_version(major, minor, micro)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_harfbuzz_subset_flags(retain_zero_glyph: bool) -> u32 {
    font::harfbuzz_subset_flags(retain_zero_glyph)
}
