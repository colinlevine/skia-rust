//! C++/Rust FFI bindings for `skia-rs-unicode` (`P5.6`: `modules/skunicode/`).
//!
//! All ICU C API calls (`ubidi_*`, `ubrk_*`, `u_*`, `uloc_*`, `utext_*`) remain in
//! `third_party/icu` behind the thin C++ bridge (`skunicode_icu_rust.cpp`), while
//! UTF conversions/mapping, hardcoded Unicode character property tables, bidi region
//! extraction & visual reordering, break iterator cache management, and
//! `computeCodeUnitFlags` logic live in safe Rust (`skia-rs-unicode`).

use std::ffi::c_void;
use std::ptr;
use std::slice;

use skia_rs_unicode::{
    bidi,
    breaks::{self, BreakIteratorCache, CacheLookup, CodePointProps},
    hardcoded, utf, BreakType, TextDirection,
};

// ============================================================================
// Owned FFI buffer helpers
// ============================================================================

#[repr(C)]
pub struct SkiaRsUnicodeBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsUnicodeBytes {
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
pub unsafe extern "C" fn skia_rs_unicode_free_bytes(buf: SkiaRsUnicodeBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct SkiaRsUnicodeU16s {
    pub ptr: *mut u16,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsUnicodeU16s {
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
pub unsafe extern "C" fn skia_rs_unicode_free_u16s(buf: SkiaRsUnicodeU16s) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct SkiaRsUnicodePositions {
    pub ptr: *mut usize,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsUnicodePositions {
    fn from_vec(mut v: Vec<usize>) -> Self {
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
pub unsafe extern "C" fn skia_rs_unicode_free_positions(buf: SkiaRsUnicodePositions) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsUnicodeBidiRegion {
    pub start: usize,
    pub end: usize,
    pub level: u8,
}

#[repr(C)]
pub struct SkiaRsUnicodeBidiRegions {
    pub ptr: *mut SkiaRsUnicodeBidiRegion,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsUnicodeBidiRegions {
    fn from_vec(mut v: Vec<SkiaRsUnicodeBidiRegion>) -> Self {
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
pub unsafe extern "C" fn skia_rs_unicode_free_bidi_regions(buf: SkiaRsUnicodeBidiRegions) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct SkiaRsUnicodeHandles {
    pub ptr: *mut usize,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsUnicodeHandles {
    fn from_vec(mut v: Vec<usize>) -> Self {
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
pub unsafe extern "C" fn skia_rs_unicode_free_handles(buf: SkiaRsUnicodeHandles) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

// ============================================================================
// SkUnicode core (`SkUnicode.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_unicode_has_tabulation_flag(flags: u32) -> bool {
    skia_rs_unicode::has_tabulation_flag(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_has_hard_line_break_flag(flags: u32) -> bool {
    skia_rs_unicode::has_hard_line_break_flag(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_has_soft_line_break_flag(flags: u32) -> bool {
    skia_rs_unicode::has_soft_line_break_flag(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_has_grapheme_start_flag(flags: u32) -> bool {
    skia_rs_unicode::has_grapheme_start_flag(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_has_control_flag(flags: u32) -> bool {
    skia_rs_unicode::has_control_flag(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_has_part_of_white_space_break_flag(flags: u32) -> bool {
    skia_rs_unicode::has_part_of_white_space_break_flag(flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_utf16_to_utf8(
    src: *const u16,
    len: usize,
    out: *mut SkiaRsUnicodeBytes,
) -> bool {
    if out.is_null() {
        return false;
    }
    let input = slice_from_raw(src, len);
    match utf::utf16_to_utf8(input) {
        Some(bytes) => {
            *out = SkiaRsUnicodeBytes::from_vec(bytes);
            true
        }
        None => {
            *out = SkiaRsUnicodeBytes::empty();
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_utf8_to_utf16(
    src: *const u8,
    len: usize,
    out: *mut SkiaRsUnicodeU16s,
) -> bool {
    if out.is_null() {
        return false;
    }
    let input = slice_from_raw(src, len);
    match utf::utf8_to_utf16(input) {
        Some(units) => {
            *out = SkiaRsUnicodeU16s::from_vec(units);
            true
        }
        None => {
            *out = SkiaRsUnicodeU16s::empty();
            false
        }
    }
}

// ============================================================================
// SkUnicodeHardCodedCharProperties (`SkUnicode_hardcoded.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_control(ch: i32) -> bool {
    hardcoded::is_control(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_whitespace(ch: i32) -> bool {
    hardcoded::is_whitespace(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_space(ch: i32) -> bool {
    hardcoded::is_space(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_tabulation(ch: i32) -> bool {
    hardcoded::is_tabulation(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_hard_break(ch: i32) -> bool {
    hardcoded::is_hard_break(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_default_ignorable(ch: i32) -> bool {
    hardcoded::is_default_ignorable(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_emoji(ch: i32) -> bool {
    hardcoded::is_emoji(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_emoji_component(ch: i32) -> bool {
    hardcoded::is_emoji_component(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_emoji_modifier(ch: i32) -> bool {
    hardcoded::is_emoji_modifier(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_emoji_modifier_base(ch: i32) -> bool {
    hardcoded::is_emoji_modifier_base(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_regional_indicator(ch: i32) -> bool {
    hardcoded::is_regional_indicator(ch)
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_ideographic(ch: i32) -> bool {
    hardcoded::is_ideographic(ch)
}

// ============================================================================
// UTF-16 -> UTF-8 word position mapping (`SkUnicode_icu::getUtf8Words`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_map_utf16_positions_to_utf8(
    utf8: *const u8,
    utf8_len: usize,
    utf16_positions: *const usize,
    utf16_pos_len: usize,
    out: *mut SkiaRsUnicodePositions,
) {
    if out.is_null() {
        return;
    }
    let text = slice_from_raw(utf8, utf8_len);
    let pos16 = slice_from_raw(utf16_positions, utf16_pos_len);
    let mapped = utf::map_utf16_positions_to_utf8(text, pos16);
    *out = SkiaRsUnicodePositions::from_vec(mapped);
}

// ============================================================================
// Bidi region extraction & visual reordering (`SkUnicode_icu_bidi.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_unicode_direction_to_para_level(dir: i32) -> u8 {
    bidi::direction_to_para_level(TextDirection::from_i32(dir))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_extract_bidi_regions(
    utf8: *const u8,
    utf8_len: usize,
    utf16_len: usize,
    is_mixed: bool,
    get_level_cb: extern "C" fn(*const c_void, usize) -> u8,
    ctx: *const c_void,
    out: *mut SkiaRsUnicodeBidiRegions,
) {
    if out.is_null() {
        return;
    }
    let text = slice_from_raw(utf8, utf8_len);
    let regions = bidi::extract_bidi_regions(text, utf16_len, is_mixed, |pos16| {
        get_level_cb(ctx, pos16)
    });
    let ffi_regions: Vec<SkiaRsUnicodeBidiRegion> = regions
        .into_iter()
        .map(|r| SkiaRsUnicodeBidiRegion {
            start: r.start,
            end: r.end,
            level: r.level,
        })
        .collect();
    *out = SkiaRsUnicodeBidiRegions::from_vec(ffi_regions);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_reorder_visual(
    run_levels: *const u8,
    levels_count: usize,
    logical_from_visual: *mut i32,
) {
    if run_levels.is_null() || logical_from_visual.is_null() || levels_count == 0 {
        return;
    }
    let levels = slice::from_raw_parts(run_levels, levels_count);
    let out = slice::from_raw_parts_mut(logical_from_visual, levels_count);
    bidi::reorder_visual(levels, out);
}

// ============================================================================
// Break classification & CodeUnitFlags computation (`SkUnicode_icu.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_unicode_code_point_flags(
    is_space: bool,
    is_whitespace: bool,
    is_control: bool,
    is_ideographic: bool,
    is_default_ignorable: bool,
    include_ideographic: bool,
) -> u32 {
    breaks::code_point_flags(
        CodePointProps {
            is_space,
            is_whitespace,
            is_control,
            is_ideographic,
            is_default_ignorable,
        },
        include_ideographic,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_is_hard_line_break_property(
    lb_prop: i32,
    lb_line_feed: i32,
    lb_mandatory_break: i32,
) -> bool {
    breaks::is_hard_line_break_property(lb_prop, lb_line_feed, lb_mandatory_break)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_scan_utf8_hard_line_breaks(
    utf8: *const u8,
    utf8_len: usize,
    is_hard_break_cb: extern "C" fn(*const c_void, i32) -> bool,
    ctx: *const c_void,
    out: *mut SkiaRsUnicodePositions,
) {
    if out.is_null() {
        return;
    }
    let text = slice_from_raw(utf8, utf8_len);
    let positions = breaks::scan_utf8_hard_line_breaks(text, |ch| is_hard_break_cb(ctx, ch));
    *out = SkiaRsUnicodePositions::from_vec(positions);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_compute_flags_utf8(
    utf8: *mut u8,
    utf8_len: usize,
    replace_tabs: bool,
    line_breaks: *const usize,
    line_breaks_len: usize,
    graphemes: *const usize,
    graphemes_len: usize,
    ascii_flags: *const u32,
    is_hard_break_cb: extern "C" fn(*const c_void, i32) -> bool,
    query_cp_flags_cb: extern "C" fn(*const c_void, i32) -> u32,
    ctx: *const c_void,
    out_flags: *mut u32,
    out_flags_len: usize,
) {
    if ascii_flags.is_null() || out_flags.is_null() {
        return;
    }
    let text = slice_from_raw_mut(utf8, utf8_len);
    let lb = slice_from_raw(line_breaks, line_breaks_len);
    let gr = slice_from_raw(graphemes, graphemes_len);
    let ascii_slice = slice::from_raw_parts(ascii_flags, 128);
    let mut ascii_arr = [0u32; 128];
    ascii_arr.copy_from_slice(ascii_slice);
    let out = slice_from_raw_mut(out_flags, out_flags_len);

    breaks::compute_code_unit_flags_utf8(
        text,
        replace_tabs,
        lb,
        gr,
        &ascii_arr,
        |ch| is_hard_break_cb(ctx, ch),
        |ch| query_cp_flags_cb(ctx, ch),
        out,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_compute_flags_utf16(
    utf16: *mut u16,
    utf16_len: usize,
    replace_tabs: bool,
    graphemes: *const usize,
    graphemes_len: usize,
    line_break_positions: *const usize,
    line_break_statuses: *const i32,
    line_breaks_len: usize,
    query_cp_flags_cb: extern "C" fn(*const c_void, i32) -> u32,
    ctx: *const c_void,
    out_flags: *mut u32,
    out_flags_len: usize,
) {
    if out_flags.is_null() {
        return;
    }
    let text = slice_from_raw_mut(utf16, utf16_len);
    let gr = slice_from_raw(graphemes, graphemes_len);
    let lb_pos = slice_from_raw(line_break_positions, line_breaks_len);
    let lb_st = slice_from_raw(line_break_statuses, line_breaks_len);
    let lb_pairs: Vec<(usize, i32)> = lb_pos.iter().copied().zip(lb_st.iter().copied()).collect();
    let out = slice_from_raw_mut(out_flags, out_flags_len);

    breaks::compute_code_unit_flags_utf16(
        text,
        replace_tabs,
        gr,
        &lb_pairs,
        |ch| query_cp_flags_cb(ctx, ch),
        out,
    );
}

// ============================================================================
// BreakIteratorCache (`SkIcuBreakIteratorCache`)
// ============================================================================

pub struct SkiaRsBreakIteratorCache {
    inner: BreakIteratorCache,
}

#[no_mangle]
pub extern "C" fn skia_rs_unicode_break_cache_new() -> *mut SkiaRsBreakIteratorCache {
    Box::into_raw(Box::new(SkiaRsBreakIteratorCache {
        inner: BreakIteratorCache::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_break_cache_destroy(
    cache: *mut SkiaRsBreakIteratorCache,
    out_to_close: *mut SkiaRsUnicodeHandles,
) {
    if cache.is_null() {
        return;
    }
    let mut boxed = Box::from_raw(cache);
    let handles = boxed.inner.clear();
    if !out_to_close.is_null() {
        *out_to_close = SkiaRsUnicodeHandles::from_vec(handles);
    }
}

/// Returns:
/// - `0`: CacheLookup::Miss
/// - `1`: CacheLookup::Hit (`*out_handle` set)
/// - `2`: CacheLookup::NeedsRecreate (`*out_entry_id` set)
#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_break_cache_lookup(
    cache: *const SkiaRsBreakIteratorCache,
    break_type: i32,
    locale: *const u8,
    locale_len: usize,
    out_handle: *mut usize,
    out_entry_id: *mut u64,
) -> i32 {
    if cache.is_null() {
        return 0;
    }
    let loc_bytes = slice_from_raw(locale, locale_len);
    let loc_str = String::from_utf8_lossy(loc_bytes);
    match (*cache)
        .inner
        .lookup(BreakType::from_i32(break_type), &loc_str)
    {
        CacheLookup::Miss => 0,
        CacheLookup::Hit(h) => {
            if !out_handle.is_null() {
                *out_handle = h;
            }
            1
        }
        CacheLookup::NeedsRecreate(id) => {
            if !out_entry_id.is_null() {
                *out_entry_id = id;
            }
            2
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_break_cache_set_handle(
    cache: *mut SkiaRsBreakIteratorCache,
    entry_id: u64,
    handle: usize,
) {
    if cache.is_null() {
        return;
    }
    (*cache).inner.set_entry_handle(entry_id, handle);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_break_cache_insert(
    cache: *mut SkiaRsBreakIteratorCache,
    break_type: i32,
    req_locale: *const u8,
    req_locale_len: usize,
    has_actual_locale: bool,
    actual_locale: *const u8,
    actual_locale_len: usize,
    new_handle: usize,
    out_to_close: *mut SkiaRsUnicodeHandles,
) -> usize {
    if cache.is_null() {
        return new_handle;
    }
    let req_str = String::from_utf8_lossy(slice_from_raw(req_locale, req_locale_len));
    let actual_owned = if has_actual_locale {
        Some(String::from_utf8_lossy(slice_from_raw(
            actual_locale,
            actual_locale_len,
        )))
    } else {
        None
    };
    let result = (*cache).inner.insert(
        BreakType::from_i32(break_type),
        &req_str,
        actual_owned.as_deref(),
        new_handle,
    );
    if !out_to_close.is_null() {
        *out_to_close = SkiaRsUnicodeHandles::from_vec(result.handles_to_close);
    }
    result.handle_to_clone
}
