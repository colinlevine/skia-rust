//! C++/Rust FFI bindings for `skia-rs-shaper` (`P5.7`: `modules/skshaper/`).
//!
//! Invokes HarfBuzz C ABI (`hb_buffer_*`, `hb_shape`, `hb_font_*`, `hb_face_*`,
//! `hb_blob_*`, `hb_ot_font_set_funcs`, `hb_unicode_script`) directly from
//! `skia-rs-ffi` under `#[cfg(feature = "harfbuzz")]`, keeping all Skia shaping
//! logic in `#![forbid(unsafe_code)]` Rust (`skia-rs-shaper`).

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_shaper::blob_handler::BlobRunHandlerState;
use skia_rs_shaper::harfbuzz::{self, EmitSubRun, HbWrapHost, ShapedRun};
use skia_rs_shaper::iterators::{
    FontFallbackLookup, FontMgrRunState, HbScriptRunState, RunIteratorQueue, UnicodeBidiRunState,
};
use skia_rs_shaper::primitive::{self, PrimitiveLine};
use skia_rs_shaper::utf8;
use skia_rs_shaper::{Feature, FontMetrics, Options, Point, Utf8Range};

// ============================================================================
// Zero-copy UTF-8 -> UTF-16 helper (runtime AVX2 dispatch)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_utf8_to_utf16_into(
    utf8_ptr: *const u8,
    utf8_len: usize,
    dst_ptr: *mut u16,
    dst_cap: usize,
    out_len: *mut usize,
) -> bool {
    if out_len.is_null() {
        return false;
    }
    let bytes = if utf8_len == 0 {
        &[][..]
    } else if utf8_ptr.is_null() {
        *out_len = 0;
        return false;
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    let dst = if dst_cap == 0 || dst_ptr.is_null() {
        &mut [][..]
    } else {
        slice::from_raw_parts_mut(dst_ptr, dst_cap)
    };
    #[cfg(target_arch = "x86_64")]
    let res = if bytes.len() >= 16 && dst.len() >= 16 && std::is_x86_feature_detected!("avx2") {
        utf8::utf8_to_utf16_into_avx2(bytes, dst)
    } else {
        utf8::utf8_to_utf16_into(bytes, dst)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let res = utf8::utf8_to_utf16_into(bytes, dst);

    match res {
        Some(n) => {
            *out_len = n;
            true
        }
        None => {
            *out_len = 0;
            false
        }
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
    pub has_fallback_mgr: bool,
    pub primary_has_glyph: extern "C" fn(*mut c_void, i32) -> bool,
    pub fallback_has_glyph: extern "C" fn(*mut c_void, i32) -> bool,
    pub install_fallback_for_char: extern "C" fn(*mut c_void, i32) -> bool,
    pub probe_fallback_for_char: extern "C" fn(*mut c_void, i32) -> bool,
    pub current_is_primary_typeface: extern "C" fn(*mut c_void, bool) -> bool,
    pub current_has_glyph: extern "C" fn(*mut c_void, bool, i32) -> bool,
    pub ascii_glyph_mask: extern "C" fn(*mut c_void, bool, *mut u64, *mut u64) -> bool,
    pub batch_has_glyphs: extern "C" fn(*mut c_void, bool, *const i32, usize, *mut bool),
}

struct FfiFontFallbackLookup<'a> {
    cbs: &'a SkiaRsFontFallbackCallbacks,
}

impl FontFallbackLookup for FfiFontFallbackLookup<'_> {
    #[inline]
    fn has_fallback_mgr(&self) -> bool {
        self.cbs.has_fallback_mgr
    }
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
    fn ascii_glyph_mask(&mut self, use_fallback: bool) -> Option<u128> {
        let mut lo = 0u64;
        let mut hi = 0u64;
        if (self.cbs.ascii_glyph_mask)(self.cbs.ctx, use_fallback, &mut lo, &mut hi) {
            Some((lo as u128) | ((hi as u128) << 64))
        } else {
            None
        }
    }
    fn batch_has_glyphs(
        &mut self,
        use_fallback: bool,
        unicodes: &[i32],
        out_has: &mut [bool],
    ) -> bool {
        let n = unicodes.len().min(out_has.len());
        if n > 0 {
            (self.cbs.batch_has_glyphs)(
                self.cbs.ctx,
                use_fallback,
                unicodes.as_ptr(),
                n,
                out_has.as_mut_ptr(),
            );
        }
        true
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
    let out_positions_xy = slice::from_raw_parts_mut(out_positions_xy_ptr, l.num_glyphs * 2);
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

    primitive::fill_primitive_line_buffer_xy(
        bytes,
        &rust_line,
        all_glyphs,
        all_advances,
        Point::new(point_x, point_y),
        out_glyphs,
        out_positions_xy,
        out_clusters.as_deref_mut(),
    );
}

// ============================================================================
// Direct HarfBuzz C ABI bindings & Rust-owned face cache / shaping engine
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsFeature {
    pub tag: u32,
    pub value: u32,
    pub start: usize,
    pub end: usize,
}

pub type SkiaRsShaperDestroyFn = Option<extern "C" fn(*mut c_void)>;

/// Thin C++ SkFont / SkTypeface callbacks invoked by Rust's HarfBuzz font funcs.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsShaperFontOps {
    pub clone_font: extern "C" fn(*const c_void) -> *mut c_void,
    pub destroy_font: extern "C" fn(*mut c_void),
    pub font_info: extern "C" fn(*const c_void, *mut f32, *mut f32, *mut bool, *mut u32) -> bool,
    pub unichar_to_glyph: extern "C" fn(*const c_void, i32) -> u16,
    pub text_to_glyphs_utf32: extern "C" fn(*const c_void, *const u32, u32, *mut u16),
    pub get_widths: extern "C" fn(*const c_void, *const u16, u32, *mut f32),
    pub get_bounds: extern "C" fn(*const c_void, *const u16, u32, bool, *mut f32),
    pub typeface_open_stream: extern "C" fn(
        *const c_void,
        *mut *const u8,
        *mut usize,
        *mut *mut c_void,
        *mut SkiaRsShaperDestroyFn,
        *mut i32,
        *mut u32,
        *mut *mut c_void,
        *mut SkiaRsShaperDestroyFn,
    ),
    pub typeface_get_variations:
        extern "C" fn(*const c_void, *mut u32, *mut f32, usize) -> usize,
    pub typeface_copy_table: extern "C" fn(
        *mut c_void,
        u32,
        *mut *const u8,
        *mut usize,
        *mut *mut c_void,
        *mut SkiaRsShaperDestroyFn,
    ) -> bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsHbWrapCallbacks {
    pub ctx: *mut c_void,
    pub font_ops: *const SkiaRsShaperFontOps,
    pub iter_state: extern "C" fn(*mut c_void, usize, *mut usize, *mut bool),
    pub iter_consume: extern "C" fn(*mut c_void, usize, *mut usize, *mut bool),
    pub current_language: extern "C" fn(*mut c_void, *mut *const u8, *mut usize, *mut usize),
    pub current_segment_meta: extern "C" fn(
        *mut c_void,
        *mut usize,
        *mut *const c_void,
        *mut u8,
        *mut u32,
        *mut *const c_char,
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

#[cfg(feature = "harfbuzz")]
mod hb_impl {
    use super::*;
    use skia_rs_shaper::harfbuzz::{
        HbFaceLruCache, ShapedGlyph, HB_GLYPH_FLAG_UNSAFE_TO_BREAK, HB_POS_INV_SCALE,
    };
    use std::sync::{Mutex, OnceLock};

    pub const HB_SCRIPT_UNKNOWN: u32 = 0x5A7A7A7A; // HB_TAG('Z','z','z','z')
    const HB_MEMORY_MODE_READONLY: i32 = 1;
    const HB_BUFFER_CONTENT_TYPE_UNICODE: i32 = 1;
    const HB_BUFFER_CLUSTER_LEVEL_MONOTONE_CHARACTERS: i32 = 1;
    const HB_DIRECTION_LTR: i32 = 4;
    const HB_DIRECTION_RTL: i32 = 5;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HbGlyphInfo {
        pub codepoint: u32,
        pub mask: u32,
        pub cluster: u32,
        pub var1: u32,
        pub var2: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HbGlyphPosition {
        pub x_advance: i32,
        pub y_advance: i32,
        pub x_offset: i32,
        pub y_offset: i32,
        pub var: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HbGlyphExtents {
        pub x_bearing: i32,
        pub y_bearing: i32,
        pub width: i32,
        pub height: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HbFeatureC {
        pub tag: u32,
        pub value: u32,
        pub start: u32,
        pub end: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HbVariationC {
        pub tag: u32,
        pub value: f32,
    }

    type HbDestroyFn = Option<extern "C" fn(*mut c_void)>;
    type HbRefTableFn = unsafe extern "C" fn(*mut c_void, u32, *mut c_void) -> *mut c_void;

    extern "C" {
        fn hb_unicode_funcs_get_default() -> *mut c_void;
        fn hb_unicode_script(ufuncs: *mut c_void, unicode: u32) -> u32;
        pub fn hb_script_from_iso15924_tag(tag: u32) -> u32;

        pub fn hb_language_from_string(s: *const c_char, len: i32) -> *const c_void;

        pub fn hb_buffer_create() -> *mut c_void;
        pub fn hb_buffer_destroy(buffer: *mut c_void);
        fn hb_buffer_clear_contents(buffer: *mut c_void);
        fn hb_buffer_set_content_type(buffer: *mut c_void, content_type: i32);
        fn hb_buffer_set_cluster_level(buffer: *mut c_void, cluster_level: i32);
        fn hb_buffer_add_utf8(
            buffer: *mut c_void,
            text: *const c_char,
            text_length: i32,
            item_offset: u32,
            item_length: i32,
        );
        fn hb_buffer_add(buffer: *mut c_void, codepoint: u32, cluster: u32);
        fn hb_buffer_set_direction(buffer: *mut c_void, direction: i32);
        fn hb_buffer_set_script(buffer: *mut c_void, script: u32);
        fn hb_buffer_set_language(buffer: *mut c_void, language: *const c_void);
        fn hb_buffer_guess_segment_properties(buffer: *mut c_void);
        fn hb_buffer_get_length(buffer: *const c_void) -> u32;
        fn hb_buffer_reverse(buffer: *mut c_void);
        fn hb_buffer_get_glyph_infos(
            buffer: *mut c_void,
            length: *mut u32,
        ) -> *const HbGlyphInfo;
        fn hb_buffer_get_glyph_positions(
            buffer: *mut c_void,
            length: *mut u32,
        ) -> *const HbGlyphPosition;

        fn hb_shape(
            font: *mut c_void,
            buffer: *mut c_void,
            features: *const HbFeatureC,
            num_features: u32,
        );

        fn hb_blob_create(
            data: *const c_char,
            length: u32,
            mode: i32,
            user_data: *mut c_void,
            destroy: HbDestroyFn,
        ) -> *mut c_void;
        fn hb_blob_make_immutable(blob: *mut c_void);
        fn hb_blob_destroy(blob: *mut c_void);

        fn hb_face_count(blob: *mut c_void) -> u32;
        fn hb_face_create(blob: *mut c_void, index: u32) -> *mut c_void;
        fn hb_face_get_glyph_count(face: *const c_void) -> u32;
        fn hb_face_create_for_tables(
            func: HbRefTableFn,
            user_data: *mut c_void,
            destroy: HbDestroyFn,
        ) -> *mut c_void;
        fn hb_face_set_index(face: *mut c_void, index: u32);
        fn hb_face_set_upem(face: *mut c_void, upem: u32);
        fn hb_face_destroy(face: *mut c_void);

        fn hb_font_create(face: *mut c_void) -> *mut c_void;
        fn hb_font_create_sub_font(parent: *mut c_void) -> *mut c_void;
        fn hb_font_destroy(font: *mut c_void);
        fn hb_font_set_funcs(
            font: *mut c_void,
            klass: *mut c_void,
            font_data: *mut c_void,
            destroy: HbDestroyFn,
        );
        fn hb_font_set_scale(font: *mut c_void, x_scale: i32, y_scale: i32);
        fn hb_font_set_variations(
            font: *mut c_void,
            variations: *const HbVariationC,
            variations_length: u32,
        );
        fn hb_ot_font_set_funcs(font: *mut c_void);

        fn hb_font_funcs_create() -> *mut c_void;
        fn hb_font_funcs_make_immutable(ffuncs: *mut c_void);
        fn hb_font_funcs_set_nominal_glyph_func(
            ffuncs: *mut c_void,
            func: unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut u32, *mut c_void) -> i32,
            user_data: *mut c_void,
            destroy: HbDestroyFn,
        );
        fn hb_font_funcs_set_nominal_glyphs_func(
            ffuncs: *mut c_void,
            func: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                u32,
                *const u32,
                u32,
                *mut u32,
                u32,
                *mut c_void,
            ) -> u32,
            user_data: *mut c_void,
            destroy: HbDestroyFn,
        );
        fn hb_font_funcs_set_glyph_h_advance_func(
            ffuncs: *mut c_void,
            func: unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut c_void) -> i32,
            user_data: *mut c_void,
            destroy: HbDestroyFn,
        );
        fn hb_font_funcs_set_glyph_h_advances_func(
            ffuncs: *mut c_void,
            func: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                u32,
                *const u32,
                u32,
                *mut i32,
                u32,
                *mut c_void,
            ),
            user_data: *mut c_void,
            destroy: HbDestroyFn,
        );
        fn hb_font_funcs_set_glyph_extents_func(
            ffuncs: *mut c_void,
            func: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                u32,
                *mut HbGlyphExtents,
                *mut c_void,
            ) -> i32,
            user_data: *mut c_void,
            destroy: HbDestroyFn,
        );
    }

    static HB_ASCII_SCRIPT: OnceLock<[u32; 128]> = OnceLock::new();

    #[inline]
    pub unsafe fn unicode_script(u: i32) -> u32 {
        if (u as u32) < 128 {
            let table = HB_ASCII_SCRIPT.get_or_init(|| {
                let ufuncs = hb_unicode_funcs_get_default();
                let mut arr = [0u32; 128];
                for (i, slot) in arr.iter_mut().enumerate() {
                    *slot = hb_unicode_script(ufuncs, i as u32);
                }
                arr
            });
            return table[u as usize];
        }
        hb_unicode_script(hb_unicode_funcs_get_default(), u as u32)
    }

    struct SubFontData {
        sk_font: *const c_void,
        ops: SkiaRsShaperFontOps,
        is_subpixel: bool,
    }

    struct TableUserData {
        typeface: *mut c_void,
        unref_typeface: Option<extern "C" fn(*mut c_void)>,
        copy_table: extern "C" fn(
            *mut c_void,
            u32,
            *mut *const u8,
            *mut usize,
            *mut *mut c_void,
            *mut Option<extern "C" fn(*mut c_void)>,
        ) -> bool,
    }

    extern "C" fn destroy_table_user_data(p: *mut c_void) {
        if !p.is_null() {
            let boxed = unsafe { Box::from_raw(p as *mut TableUserData) };
            if let Some(unref) = boxed.unref_typeface {
                unref(boxed.typeface);
            }
        }
    }

    unsafe extern "C" fn rs_hb_get_table(
        _face: *mut c_void,
        tag: u32,
        user_data: *mut c_void,
    ) -> *mut c_void {
        if user_data.is_null() {
            return ptr::null_mut();
        }
        let ud = &*(user_data as *const TableUserData);
        let mut data_ptr: *const u8 = ptr::null();
        let mut data_len: usize = 0;
        let mut owner: *mut c_void = ptr::null_mut();
        let mut destroy: Option<extern "C" fn(*mut c_void)> = None;
        if !(ud.copy_table)(
            ud.typeface,
            tag,
            &mut data_ptr,
            &mut data_len,
            &mut owner,
            &mut destroy,
        ) {
            return ptr::null_mut();
        }
        hb_blob_create(
            data_ptr as *const c_char,
            data_len as u32,
            HB_MEMORY_MODE_READONLY,
            owner,
            destroy,
        )
    }

    unsafe extern "C" fn rs_hb_nominal_glyph(
        _font: *mut c_void,
        font_data: *mut c_void,
        unicode: u32,
        glyph: *mut u32,
        _user_data: *mut c_void,
    ) -> i32 {
        let fd = &*(font_data as *const SubFontData);
        let g = (fd.ops.unichar_to_glyph)(fd.sk_font, unicode as i32) as u32;
        *glyph = g;
        i32::from(g != 0)
    }

    unsafe extern "C" fn rs_hb_nominal_glyphs(
        _font: *mut c_void,
        font_data: *mut c_void,
        count: u32,
        mut unicodes: *const u32,
        unicode_stride: u32,
        mut glyphs: *mut u32,
        glyph_stride: u32,
        _user_data: *mut c_void,
    ) -> u32 {
        const CHUNK: usize = 128;
        let fd = &*(font_data as *const SubFontData);
        let total = count as usize;
        let mut u_buf = [0u32; CHUNK];
        let mut g_buf = [0u16; CHUNK];
        let mut done = 0u32;
        let mut rem = total;

        while rem > 0 {
            let n = rem.min(CHUNK);
            let u_ptr = if unicode_stride == 4 {
                let p = unicodes;
                unicodes = unicodes.add(n);
                p
            } else {
                for slot in &mut u_buf[..n] {
                    *slot = *unicodes;
                    unicodes = (unicodes as *const u8).add(unicode_stride as usize) as *const u32;
                }
                u_buf.as_ptr()
            };
            (fd.ops.text_to_glyphs_utf32)(fd.sk_font, u_ptr, n as u32, g_buf.as_mut_ptr());
            for &g in &g_buf[..n] {
                if g == 0 {
                    return done;
                }
                *glyphs = g as u32;
                glyphs = (glyphs as *mut u8).add(glyph_stride as usize) as *mut u32;
                done += 1;
            }
            rem -= n;
        }
        done
    }

    unsafe extern "C" fn rs_hb_glyph_h_advance(
        _font: *mut c_void,
        font_data: *mut c_void,
        hb_glyph: u32,
        _user_data: *mut c_void,
    ) -> i32 {
        let fd = &*(font_data as *const SubFontData);
        let g = hb_glyph as u16;
        let mut adv = 0.0f32;
        (fd.ops.get_widths)(fd.sk_font, &g, 1, &mut adv);
        harfbuzz::skhb_advance_to_hb(adv, fd.is_subpixel)
    }

    unsafe extern "C" fn rs_hb_glyph_h_advances(
        _font: *mut c_void,
        font_data: *mut c_void,
        count: u32,
        mut glyphs: *const u32,
        glyph_stride: u32,
        mut advances: *mut i32,
        advance_stride: u32,
        _user_data: *mut c_void,
    ) {
        const CHUNK: usize = 128;
        let fd = &*(font_data as *const SubFontData);
        let mut g_buf = [0u16; CHUNK];
        let mut adv_f = [0.0f32; CHUNK];
        let mut rem = count as usize;

        while rem > 0 {
            let n = rem.min(CHUNK);
            for slot in &mut g_buf[..n] {
                *slot = *glyphs as u16;
                glyphs = (glyphs as *const u8).add(glyph_stride as usize) as *const u32;
            }
            (fd.ops.get_widths)(fd.sk_font, g_buf.as_ptr(), n as u32, adv_f.as_mut_ptr());
            for &a in &adv_f[..n] {
                *advances = harfbuzz::skhb_advance_to_hb(a, fd.is_subpixel);
                advances = (advances as *mut u8).add(advance_stride as usize) as *mut i32;
            }
            rem -= n;
        }
    }

    unsafe extern "C" fn rs_hb_glyph_extents(
        _font: *mut c_void,
        font_data: *mut c_void,
        hb_glyph: u32,
        extents: *mut HbGlyphExtents,
        _user_data: *mut c_void,
    ) -> i32 {
        let fd = &*(font_data as *const SubFontData);
        let g = hb_glyph as u16;
        let mut ltrb = [0.0f32; 4];
        (fd.ops.get_bounds)(fd.sk_font, &g, 1, false, ltrb.as_mut_ptr());
        let ext = harfbuzz::skhb_bounds_to_extents(
            ltrb[0],
            ltrb[1],
            ltrb[2],
            ltrb[3],
            fd.is_subpixel,
        );
        if !extents.is_null() {
            (*extents).x_bearing = ext.x_bearing;
            (*extents).y_bearing = ext.y_bearing;
            (*extents).width = ext.width;
            (*extents).height = ext.height;
        }
        1
    }

    static HB_FONT_FUNCS: OnceLock<usize> = OnceLock::new();
    static HB_FACE_CACHE: OnceLock<Mutex<HbFaceLruCache>> = OnceLock::new();

    unsafe fn get_font_funcs() -> *mut c_void {
        *HB_FONT_FUNCS.get_or_init(|| {
            let f = hb_font_funcs_create();
            hb_font_funcs_set_nominal_glyph_func(f, rs_hb_nominal_glyph, ptr::null_mut(), None);
            hb_font_funcs_set_nominal_glyphs_func(f, rs_hb_nominal_glyphs, ptr::null_mut(), None);
            hb_font_funcs_set_glyph_h_advance_func(
                f,
                rs_hb_glyph_h_advance,
                ptr::null_mut(),
                None,
            );
            hb_font_funcs_set_glyph_h_advances_func(
                f,
                rs_hb_glyph_h_advances,
                ptr::null_mut(),
                None,
            );
            hb_font_funcs_set_glyph_extents_func(f, rs_hb_glyph_extents, ptr::null_mut(), None);
            hb_font_funcs_make_immutable(f);
            f as usize
        }) as *mut c_void
    }

    unsafe fn create_typeface_hb_font(
        sk_font: *const c_void,
        ops: &SkiaRsShaperFontOps,
    ) -> *mut c_void {
        let mut stream_data: *const u8 = ptr::null();
        let mut stream_len: usize = 0;
        let mut stream_owner: *mut c_void = ptr::null_mut();
        let mut stream_destroy: Option<extern "C" fn(*mut c_void)> = None;
        let mut ttc_index: i32 = 0;
        let mut upem: u32 = 0;
        let mut refed_tf: *mut c_void = ptr::null_mut();
        let mut unref_tf: Option<extern "C" fn(*mut c_void)> = None;

        (ops.typeface_open_stream)(
            sk_font,
            &mut stream_data,
            &mut stream_len,
            &mut stream_owner,
            &mut stream_destroy,
            &mut ttc_index,
            &mut upem,
            &mut refed_tf,
            &mut unref_tf,
        );

        let mut face: *mut c_void = ptr::null_mut();
        if !stream_data.is_null() {
            let blob = hb_blob_create(
                stream_data as *const c_char,
                stream_len as u32,
                HB_MEMORY_MODE_READONLY,
                stream_owner,
                stream_destroy,
            );
            if !blob.is_null() {
                hb_blob_make_immutable(blob);
                let num_faces = hb_face_count(blob);
                if num_faces > 0 && (ttc_index as u32) < num_faces {
                    face = hb_face_create(blob, ttc_index as u32);
                    if !face.is_null() && hb_face_get_glyph_count(face) == 0 {
                        hb_face_destroy(face);
                        face = ptr::null_mut();
                    }
                }
                hb_blob_destroy(blob);
            }
        }
        if face.is_null() {
            let ud = Box::into_raw(Box::new(TableUserData {
                typeface: refed_tf,
                unref_typeface: unref_tf,
                copy_table: ops.typeface_copy_table,
            })) as *mut c_void;
            face = hb_face_create_for_tables(
                rs_hb_get_table,
                ud,
                Some(destroy_table_user_data),
            );
            if !face.is_null() {
                hb_face_set_index(face, ttc_index as u32);
            }
        } else if let Some(unref) = unref_tf {
            unref(refed_tf);
        }

        if face.is_null() {
            return ptr::null_mut();
        }
        hb_face_set_upem(face, upem);

        let ot_font = hb_font_create(face);
        hb_face_destroy(face);
        if ot_font.is_null() {
            return ptr::null_mut();
        }
        hb_ot_font_set_funcs(ot_font);

        let mut axes = [0u32; 8];
        let mut vals = [0.0f32; 8];
        let count = (ops.typeface_get_variations)(sk_font, axes.as_mut_ptr(), vals.as_mut_ptr(), 8);
        if count > 0 {
            if count <= 8 {
                let mut vars = [HbVariationC { tag: 0, value: 0.0 }; 8];
                for i in 0..count {
                    vars[i] = HbVariationC {
                        tag: axes[i],
                        value: vals[i],
                    };
                }
                hb_font_set_variations(ot_font, vars.as_ptr(), count as u32);
            } else {
                let mut dyn_axes = vec![0u32; count];
                let mut dyn_vals = vec![0.0f32; count];
                let got = (ops.typeface_get_variations)(
                    sk_font,
                    dyn_axes.as_mut_ptr(),
                    dyn_vals.as_mut_ptr(),
                    count,
                );
                if got == count {
                    let vars: Vec<HbVariationC> = dyn_axes
                        .iter()
                        .zip(dyn_vals.iter())
                        .map(|(&tag, &value)| HbVariationC { tag, value })
                        .collect();
                    hb_font_set_variations(ot_font, vars.as_ptr(), vars.len() as u32);
                }
            }
        }

        ot_font
    }

    unsafe fn create_sub_font_locked(
        sk_font: *const c_void,
        ops: &SkiaRsShaperFontOps,
        typeface_id: u32,
    ) -> *mut c_void {
        let mutex = HB_FACE_CACHE.get_or_init(|| Mutex::new(HbFaceLruCache::new(100)));
        let mut cache = mutex.lock().unwrap_or_else(|e| e.into_inner());
        let parent_font = match cache.find(typeface_id) {
            Some(h) => h as *mut c_void,
            None => {
                let created = create_typeface_hb_font(sk_font, ops);
                if let Some(evicted) = cache.insert(typeface_id, created as usize) {
                    if evicted != 0 {
                        hb_font_destroy(evicted as *mut c_void);
                    }
                }
                created
            }
        };
        if parent_font.is_null() {
            return ptr::null_mut();
        }
        // Increment parent refcount via hb_font_create_sub_font while holding HB_FACE_CACHE.
        hb_font_create_sub_font(parent_font)
    }

    pub unsafe fn purge_caches() {
        if let Some(mutex) = HB_FACE_CACHE.get() {
            let mut cache = mutex.lock().unwrap_or_else(|e| e.into_inner());
            for h in cache.reset() {
                if h != 0 {
                    hb_font_destroy(h as *mut c_void);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn shape_segment_direct(
        buffer: *mut c_void,
        undef_lang: *const c_void,
        utf8: &[u8],
        utf8_start: usize,
        utf8_end: usize,
        sk_font: *const c_void,
        ops: &SkiaRsShaperFontOps,
        cur_level: u8,
        cur_script: u32,
        cur_lang: *const c_char,
        features: &[Feature],
        text_tracking: f32,
    ) -> (Vec<ShapedGlyph>, Point) {
        let mut font_size = 0.0f32;
        let mut font_scale_x = 1.0f32;
        let mut is_subpixel = false;
        let mut typeface_id = 0u32;
        if !(ops.font_info)(
            sk_font,
            &mut font_size,
            &mut font_scale_x,
            &mut is_subpixel,
            &mut typeface_id,
        ) {
            return (Vec::new(), Point::ZERO);
        }

        hb_buffer_clear_contents(buffer);
        hb_buffer_set_content_type(buffer, HB_BUFFER_CONTENT_TYPE_UNICODE);
        hb_buffer_set_cluster_level(buffer, HB_BUFFER_CLUSTER_LEVEL_MONOTONE_CHARACTERS);

        // Precontext
        hb_buffer_add_utf8(
            buffer,
            utf8.as_ptr() as *const c_char,
            utf8_start as i32,
            utf8_start as u32,
            0,
        );

        // Stream codepoints + cluster indices directly without allocating a temporary Vec.
        let end = utf8_end.min(utf8.len());
        let mut pos = utf8_start.min(end);
        while pos < end {
            let b = utf8[pos];
            if b < 0x80 {
                hb_buffer_add(buffer, b as u32, pos as u32);
                pos += 1;
            } else {
                let cluster = pos as u32;
                let (u, consumed) = utf8::next_utf8_with_replacement(&utf8[pos..end]);
                hb_buffer_add(buffer, u as u32, cluster);
                pos += consumed;
            }
        }

        // Postcontext
        if utf8_end <= utf8.len() {
            hb_buffer_add_utf8(
                buffer,
                utf8.as_ptr().add(utf8_end) as *const c_char,
                (utf8.len() - utf8_end) as i32,
                0,
                0,
            );
        }

        let direction = if (cur_level & 1) == 0 {
            HB_DIRECTION_LTR
        } else {
            HB_DIRECTION_RTL
        };
        hb_buffer_set_direction(buffer, direction);
        hb_buffer_set_script(buffer, hb_script_from_iso15924_tag(cur_script));

        let mut hb_lang = if cur_lang.is_null() {
            ptr::null()
        } else {
            hb_language_from_string(cur_lang, -1)
        };
        if hb_lang.is_null() {
            hb_lang = undef_lang;
        }
        hb_buffer_set_language(buffer, hb_lang);
        hb_buffer_guess_segment_properties(buffer);

        let hb_font = create_sub_font_locked(sk_font, ops, typeface_id);
        if hb_font.is_null() {
            hb_buffer_clear_contents(buffer);
            return (Vec::new(), Point::ZERO);
        }
        // Stack-local SubFontData: hb_font is destroyed immediately after hb_shape returns,
        // eliminating per-segment `new SkFont` + `Box::new(SubFontData)` + atomic ref/unref.
        let mut sub_font_data = SubFontData {
            sk_font,
            ops: *ops,
            is_subpixel,
        };
        hb_font_set_funcs(
            hb_font,
            get_font_funcs(),
            (&mut sub_font_data as *mut SubFontData) as *mut c_void,
            None,
        );
        let scale = harfbuzz::skhb_position(font_size);
        hb_font_set_scale(hb_font, scale, scale);

        if features.is_empty() {
            hb_shape(hb_font, buffer, ptr::null(), 0);
        } else if features.len() <= 16 {
            let mut stack_feats = [HbFeatureC {
                tag: 0,
                value: 0,
                start: 0,
                end: 0,
            }; 16];
            let mut nf = 0usize;
            for f in features {
                if f.end < utf8_start || utf8_end <= f.start {
                    continue;
                }
                let (st, en) = if f.start <= utf8_start && utf8_end <= f.end {
                    (
                        harfbuzz::HB_FEATURE_GLOBAL_START,
                        harfbuzz::HB_FEATURE_GLOBAL_END,
                    )
                } else {
                    (f.start as u32, f.end as u32)
                };
                stack_feats[nf] = HbFeatureC {
                    tag: f.tag,
                    value: f.value,
                    start: st,
                    end: en,
                };
                nf += 1;
            }
            hb_shape(
                hb_font,
                buffer,
                if nf == 0 {
                    ptr::null()
                } else {
                    stack_feats.as_ptr()
                },
                nf as u32,
            );
        } else {
            let hb_feats: Vec<HbFeatureC> =
                harfbuzz::filter_features_for_run(features, utf8_start, utf8_end)
                    .into_iter()
                    .map(|f| HbFeatureC {
                        tag: f.tag,
                        value: f.value,
                        start: f.start,
                        end: f.end,
                    })
                    .collect();
            hb_shape(
                hb_font,
                buffer,
                if hb_feats.is_empty() {
                    ptr::null()
                } else {
                    hb_feats.as_ptr()
                },
                hb_feats.len() as u32,
            );
        }
        hb_font_destroy(hb_font);

        let len = hb_buffer_get_length(buffer) as usize;
        if len == 0 {
            hb_buffer_clear_contents(buffer);
            return (Vec::new(), Point::ZERO);
        }

        if direction == HB_DIRECTION_RTL {
            hb_buffer_reverse(buffer);
        }

        let infos = slice::from_raw_parts(hb_buffer_get_glyph_infos(buffer, ptr::null_mut()), len);
        let poss =
            slice::from_raw_parts(hb_buffer_get_glyph_positions(buffer, ptr::null_mut()), len);

        // Chunked stack bounds query + direct ShapedGlyph construction (0 intermediate Vecs).
        const BCHUNK: usize = 64;
        let mut g_ids = [0u16; BCHUNK];
        let mut bounds_ltrb = [0.0f32; BCHUNK * 4];
        let scale_x = HB_POS_INV_SCALE * (font_scale_x as f64);
        let scale_y = -HB_POS_INV_SCALE;
        let tracking_advance = text_tracking * font_size * font_scale_x;

        let mut glyphs = Vec::with_capacity(len);
        let mut run_advance = Point::ZERO;
        let mut base = 0usize;
        while base < len {
            let n = (len - base).min(BCHUNK);
            for i in 0..n {
                g_ids[i] = infos[base + i].codepoint as u16;
            }
            (ops.get_bounds)(
                sk_font,
                g_ids.as_ptr(),
                n as u32,
                true,
                bounds_ltrb.as_mut_ptr(),
            );
            for i in 0..n {
                let info = infos[base + i];
                let pos_hb = poss[base + i];
                let l = bounds_ltrb[i * 4];
                let t = bounds_ltrb[i * 4 + 1];
                let r = bounds_ltrb[i * 4 + 2];
                let b = bounds_ltrb[i * 4 + 3];
                let has_visual = l < r && t < b;
                let offset = Point::new(
                    ((pos_hb.x_offset as f64) * scale_x) as f32,
                    ((pos_hb.y_offset as f64) * scale_y) as f32,
                );
                let advance = Point::new(
                    ((pos_hb.x_advance as f64) * scale_x + (tracking_advance as f64)) as f32,
                    ((pos_hb.y_advance as f64) * scale_y) as f32,
                );
                run_advance.add_assign(advance);
                glyphs.push(ShapedGlyph {
                    id: info.codepoint as u16,
                    cluster: info.cluster,
                    offset,
                    advance,
                    may_line_break_before: false,
                    must_line_break_before: false,
                    has_visual,
                    grapheme_break_before: false,
                    unsafe_to_break: (info.mask & HB_GLYPH_FLAG_UNSAFE_TO_BREAK) != 0,
                });
            }
            base += n;
        }

        hb_buffer_clear_contents(buffer);
        (glyphs, run_advance)
    }
}

#[cfg(not(feature = "harfbuzz"))]
mod hb_impl {
    use super::*;

    pub const HB_SCRIPT_UNKNOWN: u32 = 0x5A7A7A7A;

    pub unsafe fn hb_script_from_iso15924_tag(tag: u32) -> u32 {
        tag
    }
    pub unsafe fn hb_language_from_string(_s: *const c_char, _len: i32) -> *const c_void {
        ptr::null()
    }
    pub unsafe fn hb_buffer_create() -> *mut c_void {
        ptr::null_mut()
    }
    pub unsafe fn hb_buffer_destroy(_buffer: *mut c_void) {}
    pub unsafe fn unicode_script(_u: i32) -> u32 {
        HB_SCRIPT_UNKNOWN
    }
    pub unsafe fn purge_caches() {}

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn shape_segment_direct(
        _buffer: *mut c_void,
        _undef_lang: *const c_void,
        _utf8: &[u8],
        _utf8_start: usize,
        _utf8_end: usize,
        _sk_font: *const c_void,
        _ops: &SkiaRsShaperFontOps,
        _cur_level: u8,
        _cur_script: u32,
        _cur_lang: *const c_char,
        _features: &[Feature],
        _text_tracking: f32,
    ) -> (Vec<skia_rs_shaper::harfbuzz::ShapedGlyph>, Point) {
        (Vec::new(), Point::ZERO)
    }
}

// ============================================================================
// HarfBuzz ScriptRunIterator FFI (direct `hb_unicode_script`, zero callbacks)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_create_hb(
    utf8_len: usize,
    use_unknown: bool,
    script_tag: u32,
) -> *mut c_void {
    let default_script = if use_unknown {
        hb_impl::HB_SCRIPT_UNKNOWN
    } else {
        hb_impl::hb_script_from_iso15924_tag(script_tag)
    };
    Box::into_raw(Box::new(HbScriptRunState::new(utf8_len, default_script))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_destroy(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle as *mut HbScriptRunState));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_script_consume_hb(
    handle: *mut c_void,
    utf8_ptr: *const u8,
    utf8_len: usize,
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
    state.consume(bytes, |u| hb_impl::unicode_script(u));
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
// HarfBuzz buffer lifecycle & cache purge FFI
// ============================================================================

pub struct SkiaRsHbBuffer {
    raw: *mut c_void,
    undef_lang: *const c_void,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_buffer_create() -> *mut SkiaRsHbBuffer {
    let raw = hb_impl::hb_buffer_create();
    if raw.is_null() {
        return ptr::null_mut();
    }
    let undef_lang = hb_impl::hb_language_from_string(b"und\0".as_ptr() as *const c_char, -1);
    Box::into_raw(Box::new(SkiaRsHbBuffer { raw, undef_lang }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_buffer_destroy(buf: *mut SkiaRsHbBuffer) {
    if !buf.is_null() {
        let b = Box::from_raw(buf);
        if !b.raw.is_null() {
            hb_impl::hb_buffer_destroy(b.raw);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_purge_caches() {
    hb_impl::purge_caches();
}

// ============================================================================
// HarfBuzz wrapping driver FFI (ShaperDrivenWrapper / ShapeThenWrap / DontWrap)
// ============================================================================

struct FfiHbWrapHost<'a> {
    buf: &'a SkiaRsHbBuffer,
    utf8: &'a [u8],
    features: Vec<Feature>,
    cbs: &'a SkiaRsHbWrapCallbacks,
    font_ops: &'a SkiaRsShaperFontOps,
    queue: RunIteratorQueue,
    text_tracking: f32,
    lang_buf: String,
    lang_end: usize,
}

impl<'a> FfiHbWrapHost<'a> {
    fn new(
        buf: &'a SkiaRsHbBuffer,
        utf8: &'a [u8],
        features: Vec<Feature>,
        cbs: &'a SkiaRsHbWrapCallbacks,
        font_ops: &'a SkiaRsShaperFontOps,
        text_tracking: f32,
    ) -> Self {
        let mut queue = RunIteratorQueue::new();
        for &(id, prio) in &[(3usize, 3i32), (2, 2), (1, 1), (0, 0)] {
            let mut end = 0usize;
            let mut at_end = true;
            (cbs.iter_state)(cbs.ctx, id, &mut end, &mut at_end);
            queue.insert(id, prio, end, at_end);
        }
        Self {
            buf,
            utf8,
            features,
            cbs,
            font_ops,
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
        let mut sk_font: *const c_void = ptr::null();
        let mut level = 0u8;
        let mut script = 0u32;
        let mut lang: *const c_char = ptr::null();

        (self.cbs.current_segment_meta)(
            self.cbs.ctx,
            &mut meta_id,
            &mut sk_font,
            &mut level,
            &mut script,
            &mut lang,
        );

        let (glyphs, advance) = if sk_font.is_null() {
            (Vec::new(), Point::ZERO)
        } else {
            unsafe {
                hb_impl::shape_segment_direct(
                    self.buf.raw,
                    self.buf.undef_lang,
                    self.utf8,
                    utf8_start,
                    utf8_end,
                    sk_font,
                    self.font_ops,
                    level,
                    script,
                    lang,
                    &self.features,
                    self.text_tracking,
                )
            }
        };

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
                let out_positions_xy =
                    unsafe { slice::from_raw_parts_mut(positions_ptr, glyph_count * 2) };
                let mut out_offsets_xy = if offsets_ptr.is_null() {
                    None
                } else {
                    Some(unsafe { slice::from_raw_parts_mut(offsets_ptr, glyph_count * 2) })
                };
                let mut out_clusters = if clusters_ptr.is_null() {
                    None
                } else {
                    Some(unsafe { slice::from_raw_parts_mut(clusters_ptr, glyph_count) })
                };

                harfbuzz::fill_hb_run_buffer_xy(
                    &run.glyphs,
                    run.level,
                    sub.start_glyph,
                    sub.end_glyph,
                    Point::new(point_x, point_y),
                    out_glyphs,
                    out_positions_xy,
                    out_offsets_xy.as_deref_mut(),
                    out_clusters.as_deref_mut(),
                );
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

/// Runs one of the three HarfBuzz wrapping engines in safe Rust with direct
/// HarfBuzz C ABI shaping:
/// - `mode == 0`: `ShaperDrivenWrapper`
/// - `mode == 1`: `ShapeThenWrap`
/// - `mode == 2`: `ShapeDontWrapOrReorder`
#[no_mangle]
pub unsafe extern "C" fn skia_rs_shaper_hb_wrap(
    buf: *mut SkiaRsHbBuffer,
    mode: u32,
    utf8_ptr: *const u8,
    utf8_len: usize,
    features_ptr: *const SkiaRsFeature,
    features_len: usize,
    width: f32,
    text_tracking: f32,
    cbs: *const SkiaRsHbWrapCallbacks,
) {
    if buf.is_null() || cbs.is_null() {
        return;
    }
    let cbs_ref = &*cbs;
    if cbs_ref.font_ops.is_null() {
        return;
    }
    let utf8 = if utf8_len == 0 || utf8_ptr.is_null() {
        &[][..]
    } else {
        slice::from_raw_parts(utf8_ptr, utf8_len)
    };
    let features = if features_len == 0 || features_ptr.is_null() {
        Vec::new()
    } else {
        slice::from_raw_parts(features_ptr, features_len)
            .iter()
            .map(|f| Feature {
                tag: f.tag,
                value: f.value,
                start: f.start,
                end: f.end,
            })
            .collect()
    };
    let mut host = FfiHbWrapHost::new(
        &*buf,
        utf8,
        features,
        cbs_ref,
        &*cbs_ref.font_ops,
        text_tracking,
    );
    match mode {
        0 => harfbuzz::wrap_shaper_driven(width, &mut host),
        1 => harfbuzz::wrap_shape_then_wrap(width, &mut host),
        2 => harfbuzz::wrap_dont_wrap_or_reorder(&mut host),
        _ => {}
    }
}

#[cfg(test)]
mod shaper_ffi_tests {
    use super::*;

    #[test]
    fn shaper_utf8_to_utf16_into_matches_scalar_lengths_0_to_67() {
        for len in 0..=67usize {
            let ascii: Vec<u8> = (0..len).map(|i| ((i * 29 + 3) % 128) as u8).collect();
            let mut dst = vec![0u16; len + 4];
            let mut out_len = 0usize;
            unsafe {
                assert!(skia_rs_shaper_utf8_to_utf16_into(
                    ascii.as_ptr(),
                    ascii.len(),
                    dst.as_mut_ptr(),
                    dst.len(),
                    &mut out_len,
                ));
            }
            assert_eq!(out_len, len);
            let expected = utf8::utf8_to_utf16(&ascii).unwrap();
            assert_eq!(&dst[..out_len], expected.as_slice());

            if len > 0 {
                let mut mixed = ascii.clone();
                mixed.splice(len / 2..len / 2 + 1, "中😀".bytes());
                let mut dst2 = vec![0u16; mixed.len() + 4];
                let mut out_len2 = 0usize;
                unsafe {
                    assert!(skia_rs_shaper_utf8_to_utf16_into(
                        mixed.as_ptr(),
                        mixed.len(),
                        dst2.as_mut_ptr(),
                        dst2.len(),
                        &mut out_len2,
                    ));
                }
                assert_eq!(&dst2[..out_len2], utf8::utf8_to_utf16(&mixed).unwrap().as_slice());
            }
        }
    }
}
