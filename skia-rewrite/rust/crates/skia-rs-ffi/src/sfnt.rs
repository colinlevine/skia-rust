//! C++/Rust FFI bindings for `skia-rs-sfnt` (`P6A.5`:
//! `SkOTTable_name`, `SkOTUtils`, `SkCharToGlyphCache`, `SkCustomTypeface`,
//! `SkOrderedFontMgr`, `SkTypeface_proxy`).

use std::ffi::c_void;
use std::ptr;
use std::slice;

use skia_rs_sfnt::{
    char_to_glyph::{self, CharToGlyphCache},
    custom_typeface::{
        self, CustomGlyphRec, CustomStreamReader, CustomTypeface, DeserializedCustomTypeface,
        FontMetrics, IRect, Matrix3x3, Rect, SparseGlyphInput,
    },
    name_table::NameTableIterator,
    ordered_font_mgr,
    ot_utils::{self, RenameFontStream},
};

// ============================================================================
// Owned byte buffer helper
// ============================================================================

#[repr(C)]
pub struct SfntBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SfntBytes {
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
pub unsafe extern "C" fn skia_rs_sfnt_free_bytes(buf: SfntBytes) {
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

// ============================================================================
// 1. OpenType 'name' table (`src/sfnt/SkOTTable_name.cpp`)
// ============================================================================

#[repr(C)]
pub struct SfntNameRecordOut {
    pub name: SfntBytes,
    pub language: SfntBytes,
    pub type_raw_be: u16,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_name_iter_next(
    table_data: *const u8,
    table_size: usize,
    io_index: *mut usize,
    filter_type_raw: i32,
    out_record: *mut SfntNameRecordOut,
) -> bool {
    if io_index.is_null() || out_record.is_null() {
        return false;
    }
    let data = slice_from_raw(table_data, table_size);
    let filter_type = if filter_type_raw < 0 {
        None
    } else {
        Some(u16::from_be(filter_type_raw as u16))
    };

    let mut iter = NameTableIterator::with_state(data, *io_index, filter_type);
    let next_rec = iter.next_record();
    *io_index = iter.index();

    match next_rec {
        Some(rec) => {
            *out_record = SfntNameRecordOut {
                name: SfntBytes::from_vec(rec.name.into_bytes()),
                language: SfntBytes::from_vec(rec.language.into_bytes()),
                type_raw_be: rec.name_id.to_be(),
            };
            true
        }
        None => {
            *out_record = SfntNameRecordOut {
                name: SfntBytes::empty(),
                language: SfntBytes::empty(),
                type_raw_be: 0,
            };
            false
        }
    }
}

// ============================================================================
// 2. OpenType SFNT utilities (`src/sfnt/SkOTUtils.cpp`)
// ============================================================================

pub type SfntStreamReadFn =
    Option<unsafe extern "C" fn(ctx: *mut c_void, buf: *mut u8, size: usize) -> usize>;
pub type SfntStreamSkipFn = Option<unsafe extern "C" fn(ctx: *mut c_void, size: usize) -> usize>;
pub type SfntStreamRewindFn = Option<unsafe extern "C" fn(ctx: *mut c_void) -> bool>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_calc_table_checksum(
    data: *const u8,
    length: usize,
) -> u32 {
    if data.is_null() || length == 0 {
        return 0;
    }
    let padded_len = length.checked_add(3).map(|n| n & !3).unwrap_or(length & !3);
    let bytes = slice::from_raw_parts(data, padded_len);
    ot_utils::calc_table_checksum(bytes)
}

struct FfiRenameStream {
    ctx: *mut c_void,
    length: usize,
    read_cb: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> usize,
    skip_cb: unsafe extern "C" fn(*mut c_void, usize) -> usize,
    rewind_cb: unsafe extern "C" fn(*mut c_void) -> bool,
}

impl RenameFontStream for FfiRenameStream {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        if buf.is_empty() {
            return 0;
        }
        unsafe { (self.read_cb)(self.ctx, buf.as_mut_ptr(), buf.len()) }
    }

    fn skip(&mut self, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        unsafe { (self.skip_cb)(self.ctx, len) }
    }

    fn rewind(&mut self) -> bool {
        unsafe { (self.rewind_cb)(self.ctx) }
    }

    fn get_length(&self) -> usize {
        self.length
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_rename_font(
    stream_ctx: *mut c_void,
    stream_len: usize,
    read_cb: SfntStreamReadFn,
    skip_cb: SfntStreamSkipFn,
    rewind_cb: SfntStreamRewindFn,
    font_name: *const u8,
    font_name_len: i32,
    out_bytes: *mut SfntBytes,
) -> bool {
    if out_bytes.is_null() {
        return false;
    }
    *out_bytes = SfntBytes::empty();

    if font_name.is_null() || font_name_len < 0 {
        return false;
    }
    let (Some(read_fn), Some(skip_fn), Some(rewind_fn)) = (read_cb, skip_cb, rewind_cb) else {
        return false;
    };

    let name_bytes = slice_from_raw(font_name, font_name_len as usize);
    let mut stream = FfiRenameStream {
        ctx: stream_ctx,
        length: stream_len,
        read_cb: read_fn,
        skip_cb: skip_fn,
        rewind_cb: rewind_fn,
    };

    match ot_utils::rename_font(&mut stream, name_bytes) {
        Some(buf) => {
            *out_bytes = SfntBytes::from_vec(buf);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_advanced_typeface_flags(fs_type_raw_be: u16) -> u8 {
    ot_utils::advanced_typeface_flags_from_fs_type(fs_type_raw_be)
}

// ============================================================================
// 3. Char-to-glyph cache (`src/utils/SkCharToGlyphCache.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_sentinels(
    out_min_key: *mut i32,
    out_max_key: *mut i32,
    out_denom: *mut f64,
) {
    if !out_min_key.is_null() {
        *out_min_key = char_to_glyph::SENTINEL_MIN;
    }
    if !out_max_key.is_null() {
        *out_max_key = char_to_glyph::SENTINEL_MAX;
    }
    if !out_denom.is_null() {
        *out_denom = 0.0;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_find(
    keys: *const i32,
    glyphs: *const u16,
    count: usize,
    denom: f64,
    unichar: i32,
) -> i32 {
    if keys.is_null() || glyphs.is_null() || count == 0 {
        return !0;
    }
    let key_slice = slice::from_raw_parts(keys, count);
    let glyph_slice = slice::from_raw_parts(glyphs, count);
    char_to_glyph::find_glyph_index_in_slices(key_slice, glyph_slice, denom, unichar)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_recompute_denom(
    keys: *const i32,
    count: usize,
    inserted_index: usize,
    current_denom: f64,
) -> f64 {
    if keys.is_null() || count == 0 {
        return current_denom;
    }
    let key_slice = slice::from_raw_parts(keys, count);
    char_to_glyph::recompute_denom(key_slice, inserted_index, current_denom)
}

pub struct SfntCharToGlyphCache {
    inner: CharToGlyphCache,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_cache_create() -> *mut SfntCharToGlyphCache {
    Box::into_raw(Box::new(SfntCharToGlyphCache {
        inner: CharToGlyphCache::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_cache_destroy(
    cache: *mut SfntCharToGlyphCache,
) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_cache_reset(cache: *mut SfntCharToGlyphCache) {
    if let Some(c) = cache.as_mut() {
        c.inner.reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_cache_count(
    cache: *const SfntCharToGlyphCache,
) -> i32 {
    cache.as_ref().map(|c| c.inner.count() as i32).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_cache_find(
    cache: *const SfntCharToGlyphCache,
    unichar: i32,
) -> i32 {
    cache
        .as_ref()
        .map(|c| c.inner.find_glyph_index(unichar))
        .unwrap_or(!0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_char_to_glyph_cache_insert(
    cache: *mut SfntCharToGlyphCache,
    index: i32,
    unichar: i32,
    glyph: u16,
) {
    if let Some(c) = cache.as_mut() {
        if index >= 0 && (index as usize) < c.inner.count() {
            c.inner.insert_char_and_glyph(index as usize, unichar, glyph);
        }
    }
}

// ============================================================================
// 4. Custom typeface (`src/utils/SkCustomTypeface.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<SfntRect> for Rect {
    fn from(r: SfntRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<Rect> for SfntRect {
    fn from(r: Rect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<IRect> for SfntIRect {
    fn from(r: IRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntFontMetrics {
    pub flags: u32,
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
    pub avg_char_width: f32,
    pub max_char_width: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub underline_thickness: f32,
    pub underline_position: f32,
    pub strikeout_thickness: f32,
    pub strikeout_position: f32,
}

impl From<SfntFontMetrics> for FontMetrics {
    fn from(m: SfntFontMetrics) -> Self {
        Self {
            flags: m.flags,
            top: m.top,
            ascent: m.ascent,
            descent: m.descent,
            bottom: m.bottom,
            leading: m.leading,
            avg_char_width: m.avg_char_width,
            max_char_width: m.max_char_width,
            x_min: m.x_min,
            x_max: m.x_max,
            x_height: m.x_height,
            cap_height: m.cap_height,
            underline_thickness: m.underline_thickness,
            underline_position: m.underline_position,
            strikeout_thickness: m.strikeout_thickness,
            strikeout_position: m.strikeout_position,
        }
    }
}

impl From<FontMetrics> for SfntFontMetrics {
    fn from(m: FontMetrics) -> Self {
        Self {
            flags: m.flags,
            top: m.top,
            ascent: m.ascent,
            descent: m.descent,
            bottom: m.bottom,
            leading: m.leading,
            avg_char_width: m.avg_char_width,
            max_char_width: m.max_char_width,
            x_min: m.x_min,
            x_max: m.x_max,
            x_height: m.x_height,
            cap_height: m.cap_height,
            underline_thickness: m.underline_thickness,
            underline_position: m.underline_position,
            strikeout_thickness: m.strikeout_thickness,
            strikeout_position: m.strikeout_position,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntGlyphInput {
    pub advance: f32,
    pub stored_bounds: SfntRect,
    pub union_bounds: SfntRect,
    pub is_drawable: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntSparseGlyphInput {
    pub advance: f32,
    pub stored_bounds: SfntRect,
    pub union_bounds: SfntRect,
    pub glyph_id: u16,
    pub is_drawable: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntGlyphMetricsOut {
    pub advance_x: f32,
    pub advance_y: f32,
    pub bounds: SfntIRect,
    pub mask_format: u8,
    pub never_request_path: bool,
    pub compute_from_path: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntByteSlice {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntDeserializedGlyph {
    pub advance: f32,
    pub bounds: SfntRect,
    pub path_data: SfntByteSlice,
}

pub struct SfntCustomTypeface {
    inner: CustomTypeface,
}

pub struct SfntDeserializedCustomTypeface {
    inner: DeserializedCustomTypeface,
}

pub type SfntStreamRemainingBelowFn =
    Option<unsafe extern "C" fn(ctx: *mut c_void, len: usize) -> bool>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_scale_font_metrics(
    src: *const SfntFontMetrics,
    sx: f32,
    sy: f32,
    out: *mut SfntFontMetrics,
) {
    if src.is_null() || out.is_null() {
        return;
    }
    let scaled = custom_typeface::scale_font_metrics((*src).into(), sx, sy);
    *out = scaled.into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_create(
    style_value: i32,
    base_metrics: *const SfntFontMetrics,
    glyphs: *const SfntGlyphInput,
    glyph_count: usize,
    out_final_metrics: *mut SfntFontMetrics,
) -> *mut SfntCustomTypeface {
    if base_metrics.is_null() || glyphs.is_null() || glyph_count == 0 {
        return ptr::null_mut();
    }
    let input_slice = slice::from_raw_parts(glyphs, glyph_count);
    let mut entries = Vec::new();
    for (gid, g) in input_slice.iter().enumerate() {
        let rec = CustomGlyphRec {
            advance: g.advance,
            bounds: g.stored_bounds.into(),
            is_drawable: g.is_drawable,
        };
        let union_bounds: Rect = g.union_bounds.into();
        if !rec.is_default_empty() || !union_bounds.is_empty() {
            if let Ok(gid_u16) = u16::try_from(gid) {
                entries.push(SparseGlyphInput {
                    gid: gid_u16,
                    rec,
                    union_bounds,
                });
            }
        }
    }
    let Some(tf) = CustomTypeface::from_sparse_parts(
        style_value,
        (*base_metrics).into(),
        glyph_count,
        entries,
    ) else {
        return ptr::null_mut();
    };
    if !out_final_metrics.is_null() {
        *out_final_metrics = tf.metrics().into();
    }
    Box::into_raw(Box::new(SfntCustomTypeface { inner: tf }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_create_sparse(
    style_value: i32,
    base_metrics: *const SfntFontMetrics,
    glyph_count: usize,
    sparse_glyphs: *const SfntSparseGlyphInput,
    sparse_count: usize,
    out_final_metrics: *mut SfntFontMetrics,
) -> *mut SfntCustomTypeface {
    if base_metrics.is_null() || glyph_count == 0 {
        return ptr::null_mut();
    }
    if sparse_count > 0 && sparse_glyphs.is_null() {
        return ptr::null_mut();
    }
    let input_slice = if sparse_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(sparse_glyphs, sparse_count)
    };
    let entries: Vec<SparseGlyphInput> = input_slice
        .iter()
        .map(|g| SparseGlyphInput {
            gid: g.glyph_id,
            rec: CustomGlyphRec {
                advance: g.advance,
                bounds: g.stored_bounds.into(),
                is_drawable: g.is_drawable,
            },
            union_bounds: g.union_bounds.into(),
        })
        .collect();
    let Some(tf) = CustomTypeface::from_sparse_parts(
        style_value,
        (*base_metrics).into(),
        glyph_count,
        entries,
    ) else {
        return ptr::null_mut();
    };
    if !out_final_metrics.is_null() {
        *out_final_metrics = tf.metrics().into();
    }
    Box::into_raw(Box::new(SfntCustomTypeface { inner: tf }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_destroy(tf: *mut SfntCustomTypeface) {
    if !tf.is_null() {
        drop(Box::from_raw(tf));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_glyph_count(
    tf: *const SfntCustomTypeface,
) -> i32 {
    tf.as_ref().map(|t| t.inner.glyph_count() as i32).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_upem(tf: *const SfntCustomTypeface) -> i32 {
    tf.as_ref()
        .map(|t| t.inner.upem())
        .unwrap_or(custom_typeface::CUSTOM_TYPEFACE_UPEM)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_compute_bounds(
    tf: *const SfntCustomTypeface,
    out_bounds: *mut SfntRect,
) -> bool {
    let (Some(t), false) = (tf.as_ref(), out_bounds.is_null()) else {
        return false;
    };
    *out_bounds = t.inner.compute_bounds().into();
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_glyph_to_unicode(
    tf: *const SfntCustomTypeface,
    out_unicodes: *mut i32,
    count: usize,
) {
    if let Some(t) = tf.as_ref() {
        if !out_unicodes.is_null() && count > 0 {
            let dst = slice::from_raw_parts_mut(out_unicodes, count);
            t.inner.glyph_to_unicode_map(dst);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_chars_to_glyphs(
    tf: *const SfntCustomTypeface,
    chars: *const i32,
    out_glyphs: *mut u16,
    count: usize,
) {
    if let Some(t) = tf.as_ref() {
        if !chars.is_null() && !out_glyphs.is_null() && count > 0 {
            let src = slice::from_raw_parts(chars, count);
            let dst = slice::from_raw_parts_mut(out_glyphs, count);
            t.inner.chars_to_glyphs(src, dst);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_generate_glyph_metrics(
    tf: *const SfntCustomTypeface,
    gid: u16,
    matrix9: *const f32,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    default_mask_format: u8,
    out_metrics: *mut SfntGlyphMetricsOut,
) {
    if out_metrics.is_null() {
        return;
    }
    let (Some(t), false) = (tf.as_ref(), matrix9.is_null()) else {
        *out_metrics = SfntGlyphMetricsOut {
            advance_x: 0.0,
            advance_y: 0.0,
            bounds: IRect::default().into(),
            mask_format: default_mask_format,
            never_request_path: true,
            compute_from_path: false,
        };
        return;
    };
    let mut m = [0.0f32; 9];
    m.copy_from_slice(slice::from_raw_parts(matrix9, 9));
    let gm = t.inner.generate_glyph_metrics(
        gid,
        &Matrix3x3(m),
        sub_x_fixed,
        sub_y_fixed,
        default_mask_format,
    );
    *out_metrics = SfntGlyphMetricsOut {
        advance_x: gm.advance_x,
        advance_y: gm.advance_y,
        bounds: gm.bounds.into(),
        mask_format: gm.mask_format,
        never_request_path: gm.never_request_path,
        compute_from_path: gm.compute_from_path,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_generate_font_metrics(
    tf: *const SfntCustomTypeface,
    matrix9: *const f32,
    out_metrics: *mut SfntFontMetrics,
) {
    let (Some(t), false, false) = (tf.as_ref(), matrix9.is_null(), out_metrics.is_null()) else {
        return;
    };
    let mut m = [0.0f32; 9];
    m.copy_from_slice(slice::from_raw_parts(matrix9, 9));
    *out_metrics = t.inner.generate_font_metrics(&Matrix3x3(m)).into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_serialize(
    tf: *const SfntCustomTypeface,
    path_blobs: *const SfntByteSlice,
    blob_count: usize,
    out_bytes: *mut SfntBytes,
) -> bool {
    if out_bytes.is_null() {
        return false;
    }
    *out_bytes = SfntBytes::empty();

    let Some(t) = tf.as_ref() else {
        return false;
    };
    let raw_blobs = if path_blobs.is_null() || blob_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(path_blobs, blob_count)
    };
    let slices: Vec<&[u8]> = raw_blobs
        .iter()
        .map(|b| slice_from_raw(b.ptr, b.len))
        .collect();
    match t.inner.serialize_with_paths(&slices) {
        Some(buf) => {
            *out_bytes = SfntBytes::from_vec(buf);
            true
        }
        None => false,
    }
}

struct FfiCustomStreamReader {
    ctx: *mut c_void,
    read_cb: unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> usize,
    remaining_below_cb: unsafe extern "C" fn(*mut c_void, usize) -> bool,
}

impl CustomStreamReader for FfiCustomStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        if buf.is_empty() {
            return 0;
        }
        unsafe { (self.read_cb)(self.ctx, buf.as_mut_ptr(), buf.len()) }
    }

    fn remaining_length_is_below(&self, len: usize) -> bool {
        unsafe { (self.remaining_below_cb)(self.ctx, len) }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_deserialize(
    stream_ctx: *mut c_void,
    read_cb: SfntStreamReadFn,
    remaining_below_cb: SfntStreamRemainingBelowFn,
) -> *mut SfntDeserializedCustomTypeface {
    let (Some(read_fn), Some(rem_fn)) = (read_cb, remaining_below_cb) else {
        return ptr::null_mut();
    };
    let mut reader = FfiCustomStreamReader {
        ctx: stream_ctx,
        read_cb: read_fn,
        remaining_below_cb: rem_fn,
    };
    match custom_typeface::deserialize_custom_typeface(&mut reader) {
        Some(parsed) => Box::into_raw(Box::new(SfntDeserializedCustomTypeface { inner: parsed })),
        None => ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_deserialized_destroy(
    parsed: *mut SfntDeserializedCustomTypeface,
) {
    if !parsed.is_null() {
        drop(Box::from_raw(parsed));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_deserialized_header(
    parsed: *const SfntDeserializedCustomTypeface,
    out_metrics: *mut SfntFontMetrics,
    out_style_value: *mut i32,
    out_glyph_count: *mut usize,
) -> bool {
    let Some(p) = parsed.as_ref() else {
        return false;
    };
    if !out_metrics.is_null() {
        *out_metrics = p.inner.metrics.into();
    }
    if !out_style_value.is_null() {
        *out_style_value = p.inner.style_value;
    }
    if !out_glyph_count.is_null() {
        *out_glyph_count = p.inner.glyphs.len();
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_custom_typeface_deserialized_glyph(
    parsed: *const SfntDeserializedCustomTypeface,
    index: usize,
    out_glyph: *mut SfntDeserializedGlyph,
) -> bool {
    let (Some(p), false) = (parsed.as_ref(), out_glyph.is_null()) else {
        return false;
    };
    let Some(g) = p.inner.glyphs.get(index) else {
        return false;
    };
    *out_glyph = SfntDeserializedGlyph {
        advance: g.advance,
        bounds: g.bounds.into(),
        path_data: SfntByteSlice {
            ptr: g.path_data.as_ptr(),
            len: g.path_data.len(),
        },
    };
    true
}

// ============================================================================
// 5. Ordered font manager (`src/utils/SkOrderedFontMgr.cpp`)
// ============================================================================

pub type SfntOrderedCountFn =
    Option<unsafe extern "C" fn(ctx: *mut c_void, index: usize) -> i32>;
pub type SfntOrderedMatchFn =
    Option<unsafe extern "C" fn(ctx: *mut c_void, index: usize) -> bool>;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SfntOrderedFamilyResolveOut {
    pub found: bool,
    pub fm_index: usize,
    pub local_index: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_ordered_fm_count_families(
    mgr_count: usize,
    ctx: *mut c_void,
    count_cb: SfntOrderedCountFn,
) -> i32 {
    let Some(cb) = count_cb else {
        return 0;
    };
    ordered_font_mgr::count_total_families(mgr_count, |i| cb(ctx, i))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_ordered_fm_resolve_family_index(
    mgr_count: usize,
    global_index: i32,
    ctx: *mut c_void,
    count_cb: SfntOrderedCountFn,
) -> SfntOrderedFamilyResolveOut {
    let Some(cb) = count_cb else {
        return SfntOrderedFamilyResolveOut {
            found: false,
            fm_index: 0,
            local_index: 0,
        };
    };
    match ordered_font_mgr::resolve_family_index(mgr_count, global_index, |i| cb(ctx, i)) {
        Some(res) => SfntOrderedFamilyResolveOut {
            found: true,
            fm_index: res.fm_index,
            local_index: res.local_index,
        },
        None => SfntOrderedFamilyResolveOut {
            found: false,
            fm_index: 0,
            local_index: 0,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_ordered_fm_find_first(
    mgr_count: usize,
    ctx: *mut c_void,
    match_cb: SfntOrderedMatchFn,
    out_index: *mut usize,
) -> bool {
    let Some(cb) = match_cb else {
        return false;
    };
    match ordered_font_mgr::find_first_matching_manager(mgr_count, |i| cb(ctx, i)) {
        Some(idx) => {
            if !out_index.is_null() {
                *out_index = idx;
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// 6. Proxy typeface (`src/ports/SkTypeface_proxy.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sfnt_proxy_validate_target(target: *const c_void) -> bool {
    !target.is_null()
}
