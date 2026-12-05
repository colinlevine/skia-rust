//! C++/Rust FFI bindings for `skia-rs-shaper` (`P5.7`: `modules/skshaper/`).
//!
//! All HarfBuzz C API calls (`hb_blob_*`, `hb_face_*`, `hb_font_*`, `hb_buffer_*`,
//! `hb_shape`, `hb_ot_*`, `hb_unicode_script`) remain in `third_party/harfbuzz` behind
//! the thin C++ bridge (`skshaper_rust.cpp`), while all Skia shaping logic lives in
//! `#![forbid(unsafe_code)]` Rust (`skia-rs-shaper`).

use std::ffi::c_void;
use std::ptr;
use std::slice;

use skia_rs_shaper::blob_handler::BlobRunHandlerState;
use skia_rs_shaper::harfbuzz::{
    self, EmitSubRun, HbFaceLruCache, HbFeature, HbWrapHost, RawHbGlyph, ShapedRun,
};
use skia_rs_shaper::iterators::{
    FontFallbackLookup, FontMgrRunState, HbScriptRunState, RunIteratorQueue, UnicodeBidiRunState,
};
use skia_rs_shaper::primitive::{self, PrimitiveLine};
use skia_rs_shaper::utf8;
use skia_rs_shaper::{Feature, FontMetrics, Options, Point, Utf8Range};

// ============================================================================
// Owned UTF-16 buffer helper
// ============================================================================

#[repr(C)]
pub struct SkiaRsShaperU16s {
    pub ptr: *mut u16,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsShaperU16s {
    fn from_vec(mut v: Vec<u16>) -> Self {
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
pub unsafe extern "C" fn skia_rs_shaper_utf8_to_utf16(
    utf8_ptr: *const u8,
    utf8_len: usize,
    out_buf: *mut SkiaRsShaperU16s,
) -> bool {
    if out_buf.is_null() {
        return false;
    }
    let bytes = if utf8_len == 0 {
        &[][..]
    } else if utf8_ptr.is_null() {
        return false;
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    match utf8::utf8_to_utf16(bytes) {
        Some(v) => {
            *out_buf = SkiaRsShaperU16s::from_vec(v);
            true
        }
        None => {
            *out_buf = SkiaRsShaperU16s::empty();
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_free_u16s(buf: SkiaRsShaperU16s) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

// ============================================================================
// SkTextBlobBuilderRunHandler state FFI
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsBlobHandlerState {
    pub cluster_offset: i32,
    pub glyph_count: i32,
    pub max_run_ascent: f32,
    pub max_run_descent: f32,
    pub max_run_leading: f32,
    pub current_x: f32,
    pub current_y: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl From<SkiaRsBlobHandlerState> for BlobRunHandlerState {
    fn from(s: SkiaRsBlobHandlerState) -> Self {
        Self {
            cluster_offset: s.cluster_offset,
            glyph_count: s.glyph_count,
            max_run_ascent: s.max_run_ascent,
            max_run_descent: s.max_run_descent,
            max_run_leading: s.max_run_leading,
            current_position: Point::new(s.current_x, s.current_y),
            offset: Point::new(s.offset_x, s.offset_y),
        }
    }
}

impl From<BlobRunHandlerState> for SkiaRsBlobHandlerState {
    fn from(s: BlobRunHandlerState) -> Self {
        Self {
            cluster_offset: s.cluster_offset,
            glyph_count: s.glyph_count,
            max_run_ascent: s.max_run_ascent,
            max_run_descent: s.max_run_descent,
            max_run_leading: s.max_run_leading,
            current_x: s.current_position.x,
            current_y: s.current_position.y,
            offset_x: s.offset.x,
            offset_y: s.offset.y,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_blob_begin_line(state: *mut SkiaRsBlobHandlerState) {
    if state.is_null() {
        return;
    }
    let mut s = BlobRunHandlerState::from(*state);
    s.begin_line();
    *state = SkiaRsBlobHandlerState::from(s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_blob_run_info(
    state: *mut SkiaRsBlobHandlerState,
    ascent: f32,
    descent: f32,
    leading: f32,
) {
    if state.is_null() {
        return;
    }
    let mut s = BlobRunHandlerState::from(*state);
    s.run_info(FontMetrics {
        ascent,
        descent,
        leading,
    });
    *state = SkiaRsBlobHandlerState::from(s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_blob_commit_run_info(state: *mut SkiaRsBlobHandlerState) {
    if state.is_null() {
        return;
    }
    let mut s = BlobRunHandlerState::from(*state);
    s.commit_run_info();
    *state = SkiaRsBlobHandlerState::from(s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_blob_prepare_run_buffer(
    state: *mut SkiaRsBlobHandlerState,
    glyph_count: usize,
    utf8_begin: usize,
    utf8_size: usize,
    out_glyph_count: *mut i32,
    out_utf8_size: *mut i32,
    out_pos_x: *mut f32,
    out_pos_y: *mut f32,
) {
    if state.is_null() {
        return;
    }
    let mut s = BlobRunHandlerState::from(*state);
    let alloc = s.prepare_run_buffer(glyph_count, utf8_begin, utf8_size);
    *state = SkiaRsBlobHandlerState::from(s);
    if !out_glyph_count.is_null() {
        *out_glyph_count = alloc.glyph_count;
    }
    if !out_utf8_size.is_null() {
        *out_utf8_size = alloc.utf8_range_size;
    }
    if !out_pos_x.is_null() {
        *out_pos_x = alloc.position.x;
    }
    if !out_pos_y.is_null() {
        *out_pos_y = alloc.position.y;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_blob_commit_run_buffer(
    state: *mut SkiaRsBlobHandlerState,
    clusters: *mut u32,
    advance_x: f32,
    advance_y: f32,
) {
    if state.is_null() {
        return;
    }
    let mut s = BlobRunHandlerState::from(*state);
    let count = s.glyph_count.max(0) as usize;
    let slice_clusters = if count == 0 || clusters.is_null() {
        &mut [][..]
    } else {
        slice::from_raw_parts_mut(clusters, count)
    };
    s.commit_run_buffer(slice_clusters, Point::new(advance_x, advance_y));
    *state = SkiaRsBlobHandlerState::from(s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_blob_commit_line(state: *mut SkiaRsBlobHandlerState) {
    if state.is_null() {
        return;
    }
    let mut s = BlobRunHandlerState::from(*state);
    s.commit_line();
    *state = SkiaRsBlobHandlerState::from(s);
}

// ============================================================================
// FontMgrRunIterator FFI
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsFontFallbackCallbacks {
    pub ctx: *mut c_void,
    pub primary_has_glyph: extern "C" fn(*mut c_void, i32) -> bool,
    pub fallback_has_glyph: extern "C" fn(*mut c_void, i32) -> bool,
    pub install_fallback_for_char: extern "C" fn(*mut c_void, i32) -> bool,
    pub probe_fallback_for_char: extern "C" fn(*mut c_void, i32) -> bool,
    pub current_is_primary_typeface: extern "C" fn(*mut c_void, bool) -> bool,
    pub current_has_glyph: extern "C" fn(*mut c_void, bool, i32) -> bool,
}

struct FfiFontFallbackLookup<'a> {
    cbs: &'a SkiaRsFontFallbackCallbacks,
}

impl FontFallbackLookup for FfiFontFallbackLookup<'_> {
    fn primary_has_glyph(&mut self, unichar: i32) -> bool {
        (self.cbs.primary_has_glyph)(self.cbs.ctx, unichar)
    }
    fn fallback_has_glyph(&mut self, unichar: i32) -> bool {
        (self.cbs.fallback_has_glyph)(self.cbs.ctx, unichar)
    }
    fn install_fallback_for_char(&mut self, unichar: i32) -> bool {
        (self.cbs.install_fallback_for_char)(self.cbs.ctx, unichar)
    }
    fn probe_fallback_for_char(&mut self, unichar: i32) -> bool {
        (self.cbs.probe_fallback_for_char)(self.cbs.ctx, unichar)
    }
    fn current_is_primary_typeface(&self, using_fallback: bool) -> bool {
        (self.cbs.current_is_primary_typeface)(self.cbs.ctx, using_fallback)
    }
    fn current_has_glyph(&mut self, using_fallback: bool, unichar: i32) -> bool {
        (self.cbs.current_has_glyph)(self.cbs.ctx, using_fallback, unichar)
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_shaper_font_mgr_create(utf8_len: usize) -> *mut c_void {
    Box::into_raw(Box::new(FontMgrRunState::new(utf8_len))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_font_mgr_destroy(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle as *mut FontMgrRunState));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_font_mgr_consume(
    handle: *mut c_void,
    utf8_ptr: *const u8,
    utf8_len: usize,
    cbs: *const SkiaRsFontFallbackCallbacks,
) {
    if handle.is_null() || cbs.is_null() {
        return;
    }
    let state = &mut *(handle as *mut FontMgrRunState);
    let bytes = if utf8_len == 0 || utf8_ptr.is_null() {
        &[][..]
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    let mut lookup = FfiFontFallbackLookup { cbs: &*cbs };
    state.consume(bytes, &mut lookup);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_font_mgr_end_of_current_run(handle: *const c_void) -> usize {
    if handle.is_null() {
        return 0;
    }
    (*(handle as *const FontMgrRunState)).end_of_current_run()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_font_mgr_at_end(handle: *const c_void) -> bool {
    if handle.is_null() {
        return true;
    }
    (*(handle as *const FontMgrRunState)).at_end()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_font_mgr_using_fallback(handle: *const c_void) -> bool {
    if handle.is_null() {
        return false;
    }
    (*(handle as *const FontMgrRunState)).using_fallback()
}

// ============================================================================
// SkUnicodeBidiRunIterator FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_shaper_bidi_create(utf16_len: i32) -> *mut c_void {
    Box::into_raw(Box::new(UnicodeBidiRunState::new(utf16_len))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_bidi_destroy(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle as *mut UnicodeBidiRunState));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_bidi_consume(
    handle: *mut c_void,
    utf8_ptr: *const u8,
    utf8_len: usize,
    ctx: *mut c_void,
    level_at_fn: extern "C" fn(*mut c_void, i32) -> u8,
) {
    if handle.is_null() {
        return;
    }
    let state = &mut *(handle as *mut UnicodeBidiRunState);
    let bytes = if utf8_len == 0 || utf8_ptr.is_null() {
        &[][..]
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    state.consume(bytes, |pos| level_at_fn(ctx, pos));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_bidi_end_of_current_run(handle: *const c_void) -> usize {
    if handle.is_null() {
        return 0;
    }
    (*(handle as *const UnicodeBidiRunState)).end_of_current_run()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_bidi_at_end(handle: *const c_void) -> bool {
    if handle.is_null() {
        return true;
    }
    (*(handle as *const UnicodeBidiRunState)).at_end()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_bidi_current_level(handle: *const c_void) -> u8 {
    if handle.is_null() {
        return 0;
    }
    (*(handle as *const UnicodeBidiRunState)).current_level()
}

// ============================================================================
// SkUnicodeHbScriptRunIterator FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_shaper_script_create(utf8_len: usize, default_script: u32) -> *mut c_void {
    Box::into_raw(Box::new(HbScriptRunState::new(utf8_len, default_script))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_destroy(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle as *mut HbScriptRunState));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_consume(
    handle: *mut c_void,
    utf8_ptr: *const u8,
    utf8_len: usize,
    ctx: *mut c_void,
    script_for_unichar_fn: extern "C" fn(*mut c_void, i32) -> u32,
) {
    if handle.is_null() {
        return;
    }
    let state = &mut *(handle as *mut HbScriptRunState);
    let bytes = if utf8_len == 0 || utf8_ptr.is_null() {
        &[][..]
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    state.consume(bytes, |u| script_for_unichar_fn(ctx, u));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_end_of_current_run(handle: *const c_void) -> usize {
    if handle.is_null() {
        return 0;
    }
    (*(handle as *const HbScriptRunState)).end_of_current_run()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_at_end(handle: *const c_void) -> bool {
    if handle.is_null() {
        return true;
    }
    (*(handle as *const HbScriptRunState)).at_end()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_current_script(handle: *const c_void) -> u32 {
    if handle.is_null() {
        return 0;
    }
    (*(handle as *const HbScriptRunState)).current_script()
}

// ============================================================================
// Primitive Shaper FFI
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsPrimitiveLine {
    pub utf8_begin: usize,
    pub utf8_size: usize,
    pub glyph_offset: usize,
    pub num_glyphs: usize,
    pub advance_x: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_primitive_shape(
    utf8_ptr: *const u8,
    utf8_len: usize,
    advances_ptr: *mut f32,
    glyph_count: usize,
    font_size: f32,
    font_scale_x: f32,
    width: f32,
    tracking: f32,
    ctx: *mut c_void,
    measure_fn: extern "C" fn(*mut c_void, usize, usize) -> f32,
    emit_line_fn: extern "C" fn(*mut c_void, *const SkiaRsPrimitiveLine),
) {
    let bytes = if utf8_len == 0 || utf8_ptr.is_null() {
        &[][..]
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    let advances = if glyph_count == 0 || advances_ptr.is_null() {
        &mut [][..]
    } else {
        slice::from_raw_parts_mut(advances_ptr, glyph_count)
    };

    let lines = primitive::shape_primitive_lines(
        bytes,
        advances,
        font_size,
        font_scale_x,
        Options { width, tracking },
        |off, len| measure_fn(ctx, off, len),
    );

    for line in &lines {
        let c_line = SkiaRsPrimitiveLine {
            utf8_begin: line.utf8_range.begin,
            utf8_size: line.utf8_range.size,
            glyph_offset: line.glyph_offset,
            num_glyphs: line.num_glyphs,
            advance_x: line.advance_x,
        };
        emit_line_fn(ctx, &c_line);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_primitive_fill_buffer(
    utf8_ptr: *const u8,
    utf8_len: usize,
    line: *const SkiaRsPrimitiveLine,
    all_glyphs_ptr: *const u16,
    all_advances_ptr: *const f32,
    glyph_total: usize,
    point_x: f32,
    point_y: f32,
    out_glyphs_ptr: *mut u16,
    out_positions_xy_ptr: *mut f32,
    out_clusters_ptr: *mut u32,
) {
    if line.is_null() {
        return;
    }
    let l = &*line;
    if l.num_glyphs == 0 {
        return;
    }
    let bytes = if utf8_len == 0 || utf8_ptr.is_null() {
        &[][..]
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    let all_glyphs = slice::from_raw_parts(all_glyphs_ptr, glyph_total);
    let all_advances = slice::from_raw_parts(all_advances_ptr, glyph_total);
    let out_glyphs = slice::from_raw_parts_mut(out_glyphs_ptr, l.num_glyphs);
    let mut positions = vec![Point::ZERO; l.num_glyphs];
    let mut out_clusters = if out_clusters_ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts_mut(out_clusters_ptr, l.num_glyphs))
    };

    let rust_line = PrimitiveLine {
        utf8_range: Utf8Range::new(l.utf8_begin, l.utf8_size),
        glyph_offset: l.glyph_offset,
        num_glyphs: l.num_glyphs,
        advance_x: l.advance_x,
    };

    primitive::fill_primitive_line_buffer(
        bytes,
        &rust_line,
        all_glyphs,
        all_advances,
        Point::new(point_x, point_y),
        out_glyphs,
        &mut positions,
        out_clusters.as_deref_mut(),
    );

    let pos_floats = slice::from_raw_parts_mut(out_positions_xy_ptr, l.num_glyphs * 2);
    for (i, p) in positions.iter().enumerate() {
        pos_floats[i * 2] = p.x;
        pos_floats[i * 2 + 1] = p.y;
    }
}

// ============================================================================
// HarfBuzz fixed-point, extents, features, clusters, and LRU cache FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_shaper_hb_position(value: f32) -> i32 {
    harfbuzz::skhb_position(value)
}

#[no_mangle]
pub extern "C" fn skia_rs_shaper_hb_advance(advance: f32, is_subpixel: bool) -> i32 {
    harfbuzz::skhb_advance_to_hb(advance, is_subpixel)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_advances(
    advances: *const f32,
    count: usize,
    is_subpixel: bool,
    out: *mut i32,
) {
    if count == 0 || advances.is_null() || out.is_null() {
        return;
    }
    harfbuzz::skhb_advances_to_hb(
        slice::from_raw_parts(advances, count),
        is_subpixel,
        slice::from_raw_parts_mut(out, count),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_bounds_to_extents(
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    is_subpixel: bool,
    out_x_bearing: *mut i32,
    out_y_bearing: *mut i32,
    out_width: *mut i32,
    out_height: *mut i32,
) {
    let ext = harfbuzz::skhb_bounds_to_extents(left, top, right, bottom, is_subpixel);
    if !out_x_bearing.is_null() {
        *out_x_bearing = ext.x_bearing;
    }
    if !out_y_bearing.is_null() {
        *out_y_bearing = ext.y_bearing;
    }
    if !out_width.is_null() {
        *out_width = ext.width;
    }
    if !out_height.is_null() {
        *out_height = ext.height;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsFeature {
    pub tag: u32,
    pub value: u32,
    pub start: usize,
    pub end: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsHbFeature {
    pub tag: u32,
    pub value: u32,
    pub start: u32,
    pub end: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_filter_features(
    features_ptr: *const SkiaRsFeature,
    features_len: usize,
    run_start: usize,
    run_end: usize,
    ctx: *mut c_void,
    push_fn: extern "C" fn(*mut c_void, SkiaRsHbFeature),
) {
    if features_len == 0 || features_ptr.is_null() {
        return;
    }
    let raw = slice::from_raw_parts(features_ptr, features_len);
    let rust_features: Vec<Feature> = raw
        .iter()
        .map(|f| Feature {
            tag: f.tag,
            value: f.value,
            start: f.start,
            end: f.end,
        })
        .collect();
    let filtered: Vec<HbFeature> =
        harfbuzz::filter_features_for_run(&rust_features, run_start, run_end);
    for f in filtered {
        push_fn(
            ctx,
            SkiaRsHbFeature {
                tag: f.tag,
                value: f.value,
                start: f.start,
                end: f.end,
            },
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_decode_clusters(
    utf8_ptr: *const u8,
    utf8_len: usize,
    run_start: usize,
    run_end: usize,
    ctx: *mut c_void,
    add_fn: extern "C" fn(*mut c_void, u32, u32),
) {
    if utf8_len == 0 || utf8_ptr.is_null() {
        return;
    }
    let bytes = slice::from_raw_parts(utf8_ptr, utf8_len);
    for (cp, cluster) in harfbuzz::decode_utf8_clusters(bytes, run_start, run_end) {
        add_fn(ctx, cp, cluster);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_shaper_hb_cache_create(capacity: usize) -> *mut c_void {
    Box::into_raw(Box::new(HbFaceLruCache::new(capacity))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_cache_find(
    cache: *mut c_void,
    key: u32,
    out_handle: *mut usize,
) -> bool {
    if cache.is_null() {
        return false;
    }
    let c = &mut *(cache as *mut HbFaceLruCache);
    match c.find(key) {
        Some(h) => {
            if !out_handle.is_null() {
                *out_handle = h;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_cache_insert(
    cache: *mut c_void,
    key: u32,
    handle: usize,
    out_evicted: *mut usize,
) -> bool {
    if cache.is_null() {
        return false;
    }
    let c = &mut *(cache as *mut HbFaceLruCache);
    match c.insert(key, handle) {
        Some(evicted) => {
            if !out_evicted.is_null() {
                *out_evicted = evicted;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_cache_reset(
    cache: *mut c_void,
    ctx: *mut c_void,
    destroy_fn: extern "C" fn(*mut c_void, usize),
) {
    if cache.is_null() {
        return;
    }
    let c = &mut *(cache as *mut HbFaceLruCache);
    for handle in c.reset() {
        destroy_fn(ctx, handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_cache_destroy(cache: *mut c_void) {
    if !cache.is_null() {
        drop(Box::from_raw(cache as *mut HbFaceLruCache));
    }
}

// ============================================================================
// HarfBuzz wrapping driver FFI (ShaperDrivenWrapper / ShapeThenWrap / DontWrap)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsRawHbGlyph {
    pub codepoint: u32,
    pub cluster: u32,
    pub mask: u32,
    pub x_offset: i32,
    pub y_offset: i32,
    pub x_advance: i32,
    pub y_advance: i32,
    pub has_visual: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsHbWrapCallbacks {
    pub ctx: *mut c_void,
    pub iter_state: extern "C" fn(*mut c_void, usize, *mut usize, *mut bool),
    pub iter_consume: extern "C" fn(*mut c_void, usize, *mut usize, *mut bool),
    pub current_language: extern "C" fn(*mut c_void, *mut *const u8, *mut usize, *mut usize),
    pub shape_segment: extern "C" fn(
        *mut c_void,
        usize,
        usize,
        *mut usize,
        *mut u8,
        *mut u32,
        *mut f32,
        *mut f32,
        *mut *const SkiaRsRawHbGlyph,
        *mut usize,
    ),
    pub fetch_line_breaks:
        extern "C" fn(*mut c_void, *const u8, usize, usize, usize, *mut *const i32, *mut usize) -> bool,
    pub fetch_line_and_grapheme_breaks: extern "C" fn(
        *mut c_void,
        *const u8,
        usize,
        usize,
        usize,
        *mut *const i32,
        *mut usize,
        *mut *const i32,
        *mut usize,
    ) -> bool,
    pub reorder_visual: extern "C" fn(*mut c_void, *const u8, usize, *mut i32),
    pub begin_line: extern "C" fn(*mut c_void),
    pub run_info: extern "C" fn(*mut c_void, usize, u8, u32, f32, f32, usize, usize, usize),
    pub commit_run_info: extern "C" fn(*mut c_void),
    pub run_buffer: extern "C" fn(
        *mut c_void,
        usize,
        u8,
        u32,
        f32,
        f32,
        usize,
        usize,
        usize,
        *mut *mut u16,
        *mut *mut f32,
        *mut *mut f32,
        *mut *mut u32,
        *mut f32,
        *mut f32,
    ),
    pub commit_run_buffer:
        extern "C" fn(*mut c_void, usize, u8, u32, f32, f32, usize, usize, usize),
    pub commit_line: extern "C" fn(*mut c_void),
}

struct FfiHbWrapHost<'a> {
    cbs: &'a SkiaRsHbWrapCallbacks,
    queue: RunIteratorQueue,
    text_tracking: f32,
    lang_buf: String,
    lang_end: usize,
}

impl<'a> FfiHbWrapHost<'a> {
    fn new(cbs: &'a SkiaRsHbWrapCallbacks, text_tracking: f32) -> Self {
        let mut queue = RunIteratorQueue::new();
        // Priority order matching SkShaper_harfbuzz.cpp lines 900-903:
        // font=3 (last on tie), bidi=2, script=1, language=0 (first on tie)
        for &(id, prio) in &[(3usize, 3i32), (2, 2), (1, 1), (0, 0)] {
            let mut end = 0usize;
            let mut at_end = true;
            (cbs.iter_state)(cbs.ctx, id, &mut end, &mut at_end);
            queue.insert(id, prio, end, at_end);
        }
        Self {
            cbs,
            queue,
            text_tracking,
            lang_buf: String::new(),
            lang_end: 0,
        }
    }

    fn refresh_language(&mut self) {
        let mut ptr: *const u8 = ptr::null();
        let mut len = 0usize;
        let mut end = 0usize;
        (self.cbs.current_language)(self.cbs.ctx, &mut ptr, &mut len, &mut end);
        self.lang_buf.clear();
        if !ptr.is_null() && len > 0 {
            let bytes = unsafe { slice::from_raw_parts(ptr, len) };
            self.lang_buf.push_str(&String::from_utf8_lossy(bytes));
        }
        self.lang_end = end;
    }
}

impl HbWrapHost for FfiHbWrapHost<'_> {
    fn advance_segment(&mut self) -> Option<usize> {
        let cbs = self.cbs;
        let advanced = self.queue.advance_runs(|id| {
            let mut end = 0usize;
            let mut at_end = true;
            (cbs.iter_consume)(cbs.ctx, id, &mut end, &mut at_end);
            (end, at_end)
        });
        if advanced {
            self.refresh_language();
            Some(self.queue.end_of_current_run())
        } else {
            None
        }
    }

    fn current_language(&self) -> (&str, usize) {
        (&self.lang_buf, self.lang_end)
    }

    fn shape_segment(&mut self, utf8_start: usize, utf8_end: usize) -> ShapedRun {
        let mut meta_id = 0usize;
        let mut level = 0u8;
        let mut script = 0u32;
        let mut font_size = 0.0f32;
        let mut font_scale_x = 1.0f32;
        let mut raw_ptr: *const SkiaRsRawHbGlyph = ptr::null();
        let mut raw_len = 0usize;

        (self.cbs.shape_segment)(
            self.cbs.ctx,
            utf8_start,
            utf8_end,
            &mut meta_id,
            &mut level,
            &mut script,
            &mut font_size,
            &mut font_scale_x,
            &mut raw_ptr,
            &mut raw_len,
        );

        let raw_slice: Vec<RawHbGlyph> = if raw_len == 0 || raw_ptr.is_null() {
            Vec::new()
        } else {
            let src = unsafe { slice::from_raw_parts(raw_ptr, raw_len) };
            src.iter()
                .map(|g| RawHbGlyph {
                    codepoint: g.codepoint,
                    cluster: g.cluster,
                    mask: g.mask,
                    x_offset: g.x_offset,
                    y_offset: g.y_offset,
                    x_advance: g.x_advance,
                    y_advance: g.y_advance,
                    has_visual: g.has_visual,
                })
                .collect()
        };

        let (glyphs, advance) = harfbuzz::hb_glyphs_to_shaped(
            &raw_slice,
            font_size,
            font_scale_x,
            self.text_tracking,
        );

        ShapedRun {
            utf8_range: Utf8Range::new(utf8_start, utf8_end.saturating_sub(utf8_start)),
            meta_id,
            level,
            script,
            glyphs,
            advance,
        }
    }

    fn fetch_line_breaks(&mut self, language: &str, utf8_offset: usize, len: usize) -> Option<Vec<i32>> {
        let mut ptr: *const i32 = ptr::null();
        let mut count = 0usize;
        let ok = (self.cbs.fetch_line_breaks)(
            self.cbs.ctx,
            language.as_ptr(),
            language.len(),
            utf8_offset,
            len,
            &mut ptr,
            &mut count,
        );
        if !ok {
            return None;
        }
        if count == 0 || ptr.is_null() {
            Some(Vec::new())
        } else {
            Some(unsafe { slice::from_raw_parts(ptr, count) }.to_vec())
        }
    }

    fn fetch_line_and_grapheme_breaks(
        &mut self,
        language: &str,
        utf8_offset: usize,
        len: usize,
    ) -> Option<(Vec<i32>, Vec<i32>)> {
        let mut lb_ptr: *const i32 = ptr::null();
        let mut lb_count = 0usize;
        let mut gb_ptr: *const i32 = ptr::null();
        let mut gb_count = 0usize;
        let ok = (self.cbs.fetch_line_and_grapheme_breaks)(
            self.cbs.ctx,
            language.as_ptr(),
            language.len(),
            utf8_offset,
            len,
            &mut lb_ptr,
            &mut lb_count,
            &mut gb_ptr,
            &mut gb_count,
        );
        if !ok {
            return None;
        }
        let lb = if lb_count == 0 || lb_ptr.is_null() {
            Vec::new()
        } else {
            unsafe { slice::from_raw_parts(lb_ptr, lb_count) }.to_vec()
        };
        let gb = if gb_count == 0 || gb_ptr.is_null() {
            Vec::new()
        } else {
            unsafe { slice::from_raw_parts(gb_ptr, gb_count) }.to_vec()
        };
        Some((lb, gb))
    }

    fn reorder_visual(&mut self, levels: &[u8]) -> Vec<i32> {
        let mut out = vec![0i32; levels.len()];
        if !levels.is_empty() {
            (self.cbs.reorder_visual)(
                self.cbs.ctx,
                levels.as_ptr(),
                levels.len(),
                out.as_mut_ptr(),
            );
        }
        out
    }

    fn emit_line(&mut self, runs: &[ShapedRun], sub_runs: &[EmitSubRun]) {
        (self.cbs.begin_line)(self.cbs.ctx);

        for sub in sub_runs {
            let run = &runs[sub.run_index];
            let glyph_count = sub.end_glyph - sub.start_glyph;
            (self.cbs.run_info)(
                self.cbs.ctx,
                run.meta_id,
                run.level,
                run.script,
                sub.advance.x,
                sub.advance.y,
                glyph_count,
                sub.utf8_range.begin,
                sub.utf8_range.size,
            );
        }

        (self.cbs.commit_run_info)(self.cbs.ctx);

        for sub in sub_runs {
            let run = &runs[sub.run_index];
            let glyph_count = sub.end_glyph - sub.start_glyph;
            let mut glyphs_ptr: *mut u16 = ptr::null_mut();
            let mut positions_ptr: *mut f32 = ptr::null_mut();
            let mut offsets_ptr: *mut f32 = ptr::null_mut();
            let mut clusters_ptr: *mut u32 = ptr::null_mut();
            let mut point_x = 0.0f32;
            let mut point_y = 0.0f32;

            (self.cbs.run_buffer)(
                self.cbs.ctx,
                run.meta_id,
                run.level,
                run.script,
                sub.advance.x,
                sub.advance.y,
                glyph_count,
                sub.utf8_range.begin,
                sub.utf8_range.size,
                &mut glyphs_ptr,
                &mut positions_ptr,
                &mut offsets_ptr,
                &mut clusters_ptr,
                &mut point_x,
                &mut point_y,
            );

            if glyph_count > 0 && !glyphs_ptr.is_null() && !positions_ptr.is_null() {
                let out_glyphs = unsafe { slice::from_raw_parts_mut(glyphs_ptr, glyph_count) };
                let mut pos_vec = vec![Point::ZERO; glyph_count];
                let mut off_vec = if offsets_ptr.is_null() {
                    None
                } else {
                    Some(vec![Point::ZERO; glyph_count])
                };
                let mut out_clusters = if clusters_ptr.is_null() {
                    None
                } else {
                    Some(unsafe { slice::from_raw_parts_mut(clusters_ptr, glyph_count) })
                };

                harfbuzz::fill_hb_run_buffer(
                    &run.glyphs,
                    run.level,
                    sub.start_glyph,
                    sub.end_glyph,
                    Point::new(point_x, point_y),
                    out_glyphs,
                    &mut pos_vec,
                    off_vec.as_deref_mut(),
                    out_clusters.as_deref_mut(),
                );

                let pos_floats = unsafe { slice::from_raw_parts_mut(positions_ptr, glyph_count * 2) };
                for (i, p) in pos_vec.iter().enumerate() {
                    pos_floats[i * 2] = p.x;
                    pos_floats[i * 2 + 1] = p.y;
                }
                if let Some(offs) = off_vec {
                    let off_floats =
                        unsafe { slice::from_raw_parts_mut(offsets_ptr, glyph_count * 2) };
                    for (i, o) in offs.iter().enumerate() {
                        off_floats[i * 2] = o.x;
                        off_floats[i * 2 + 1] = o.y;
                    }
                }
            }

            (self.cbs.commit_run_buffer)(
                self.cbs.ctx,
                run.meta_id,
                run.level,
                run.script,
                sub.advance.x,
                sub.advance.y,
                glyph_count,
                sub.utf8_range.begin,
                sub.utf8_range.size,
            );
        }

        (self.cbs.commit_line)(self.cbs.ctx);
    }
}

/// Runs one of the three HarfBuzz wrapping engines in safe Rust:
/// - `mode == 0`: `ShaperDrivenWrapper`
/// - `mode == 1`: `ShapeThenWrap`
/// - `mode == 2`: `ShapeDontWrapOrReorder`
#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_wrap(
    mode: u32,
    width: f32,
    text_tracking: f32,
    cbs: *const SkiaRsHbWrapCallbacks,
) {
    if cbs.is_null() {
        return;
    }
    let mut host = FfiHbWrapHost::new(&*cbs, text_tracking);
    match mode {
        0 => harfbuzz::wrap_shaper_driven(width, &mut host),
        1 => harfbuzz::wrap_shape_then_wrap(width, &mut host),
        2 => harfbuzz::wrap_dont_wrap_or_reorder(&mut host),
        _ => {}
    }
}
