//! C++/Rust FFI bindings for `skia-rs-unicode` (`P5.6`: `modules/skunicode/`).
//!
//! Invokes `third_party/icu` directly through the `SkICULib` C function-pointer
//! table passed from `skunicode_icu_rust.cpp`, eliminating C++ callback vtables
//! and per-codepoint roundtrips while keeping all UTF conversions/mapping,
//! hardcoded Unicode character property tables, bidi region extraction, break
//! iterator caching, and `computeCodeUnitFlags` logic in safe Rust
//! (`skia-rs-unicode`).

use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::slice;
use std::sync::{Mutex, OnceLock};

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
    match utf::utf16_to_utf8(slice_from_raw(src, len)) {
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
    match utf::utf8_to_utf16(slice_from_raw(src, len)) {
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
// Direct `SkICULib` C function-pointer invocation
// ============================================================================

const U_ZERO_ERROR: i32 = 0;
const U_BUFFER_OVERFLOW_ERROR: i32 = 15;
const UBIDI_MIXED: i32 = 2;
const UBRK_CHARACTER: i32 = 0;
const UBRK_WORD: i32 = 1;
const UBRK_LINE: i32 = 2;
const UBRK_SENTENCE: i32 = 3;
const UBRK_DONE: i32 = -1;
const UCHAR_DEFAULT_IGNORABLE_CODE_POINT: i32 = 5;
const UCHAR_IDEOGRAPHIC: i32 = 17;
const UCHAR_LINE_BREAK: i32 = 0x1008;
const U_LB_MANDATORY_BREAK: i32 = 6;
const U_LB_LINE_FEED: i32 = 17;
const ULOC_ACTUAL_LOCALE: i32 = 0;
const ULOC_FULLNAME_CAPACITY: usize = 157;

/// Exact binary layout of `struct SkICULib` in `modules/skunicode/src/SkUnicode_icupriv.h`.
#[repr(C)]
struct RawSkICULib {
    f_u_error_name: unsafe extern "C" fn(i32) -> *const c_char,
    f_u_has_binary_property: unsafe extern "C" fn(i32, i32) -> i8,
    f_u_get_int_property_value: unsafe extern "C" fn(i32, i32) -> i32,
    f_u_iscntrl: unsafe extern "C" fn(i32) -> i8,
    f_u_isspace: unsafe extern "C" fn(i32) -> i8,
    f_u_is_whitespace: unsafe extern "C" fn(i32) -> i8,
    f_u_str_to_upper:
        unsafe extern "C" fn(*mut u16, i32, *const u16, i32, *const c_char, *mut i32) -> i32,
    f_ubidi_close: unsafe extern "C" fn(*mut c_void),
    f_ubidi_get_direction: unsafe extern "C" fn(*const c_void) -> i32,
    f_ubidi_get_length: unsafe extern "C" fn(*const c_void) -> i32,
    f_ubidi_get_level_at: unsafe extern "C" fn(*const c_void, i32) -> u8,
    f_ubidi_open_sized: unsafe extern "C" fn(i32, i32, *mut i32) -> *mut c_void,
    f_ubidi_reorder_visual: unsafe extern "C" fn(*const u8, i32, *mut i32),
    f_ubidi_set_para:
        unsafe extern "C" fn(*mut c_void, *const u16, i32, u8, *mut u8, *mut i32),
    f_ubrk_close: unsafe extern "C" fn(*mut c_void),
    f_ubrk_current: unsafe extern "C" fn(*const c_void) -> i32,
    f_ubrk_first: unsafe extern "C" fn(*mut c_void) -> i32,
    f_ubrk_following: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    f_ubrk_get_rule_status: unsafe extern "C" fn(*mut c_void) -> i32,
    f_ubrk_next: unsafe extern "C" fn(*mut c_void) -> i32,
    f_ubrk_open:
        unsafe extern "C" fn(i32, *const c_char, *const u16, i32, *mut i32) -> *mut c_void,
    f_ubrk_preceding: unsafe extern "C" fn(*mut c_void, i32) -> i32,
    f_ubrk_set_text: unsafe extern "C" fn(*mut c_void, *const u16, i32, *mut i32),
    f_ubrk_set_utext: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut i32),
    f_uloc_for_language_tag:
        unsafe extern "C" fn(*const c_char, *mut c_char, i32, *mut i32, *mut i32) -> i32,
    f_uloc_get_default: unsafe extern "C" fn() -> *const c_char,
    f_uscript_get_script: unsafe extern "C" fn(i32, *mut i32) -> i32,
    f_utext_close: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    f_utext_open_uchars:
        unsafe extern "C" fn(*mut c_void, *const u16, i64, *mut i32) -> *mut c_void,
    f_utext_open_utf8:
        unsafe extern "C" fn(*mut c_void, *const c_char, i64, *mut i32) -> *mut c_void,
    f_ubrk_clone: Option<unsafe extern "C" fn(*const c_void, *mut i32) -> *mut c_void>,
    f_ubrk_safe_clone: Option<
        unsafe extern "C" fn(*const c_void, *mut c_void, *mut i32, *mut i32) -> *mut c_void,
    >,
    f_ubrk_get_locale_by_type:
        Option<unsafe extern "C" fn(*const c_void, i32, *mut i32) -> *const c_char>,
}

static ICU_BREAK_CACHE: OnceLock<Mutex<BreakIteratorCache>> = OnceLock::new();
static ICU_ASCII_FLAGS: OnceLock<[u32; 128]> = OnceLock::new();

#[inline]
fn icu_break_type(bt: BreakType) -> i32 {
    match bt {
        BreakType::Lines => UBRK_LINE,
        BreakType::Graphemes => UBRK_CHARACTER,
        BreakType::Words => UBRK_WORD,
        BreakType::Sentences => UBRK_SENTENCE,
    }
}

#[inline]
unsafe fn icu_clone_break_iter(icu: &RawSkICULib, bi: *const c_void) -> *mut c_void {
    if bi.is_null() {
        return ptr::null_mut();
    }
    let mut status = U_ZERO_ERROR;
    if let Some(clone_fn) = icu.f_ubrk_clone {
        clone_fn(bi, &mut status)
    } else if let Some(safe_clone_fn) = icu.f_ubrk_safe_clone {
        safe_clone_fn(bi, ptr::null_mut(), ptr::null_mut(), &mut status)
    } else {
        ptr::null_mut()
    }
}

unsafe fn icu_make_break_iter(
    icu: &RawSkICULib,
    bt: BreakType,
    bcp47: *const c_char,
) -> *mut c_void {
    let cache_mutex = ICU_BREAK_CACHE.get_or_init(|| Mutex::new(BreakIteratorCache::new()));
    let mut cache = cache_mutex.lock().unwrap_or_else(|e| e.into_inner());

    let mut locale_buf = [0 as c_char; ULOC_FULLNAME_CAPACITY];
    let mut locale_ptr: *const c_char = ptr::null();
    if !bcp47.is_null() {
        let mut status = U_ZERO_ERROR;
        (icu.f_uloc_for_language_tag)(
            bcp47,
            locale_buf.as_mut_ptr(),
            ULOC_FULLNAME_CAPACITY as i32,
            ptr::null_mut(),
            &mut status,
        );
        if status <= U_ZERO_ERROR && locale_buf[0] != 0 {
            locale_ptr = locale_buf.as_ptr();
        }
    }
    if locale_ptr.is_null() {
        locale_ptr = (icu.f_uloc_get_default)();
    }
    let empty_c = b"\0".as_ptr() as *const c_char;
    if locale_ptr.is_null() {
        locale_ptr = empty_c;
    }

    let locale_str = CStr::from_ptr(locale_ptr).to_string_lossy();
    let icu_ty = icu_break_type(bt);

    match cache.lookup(bt, &locale_str) {
        CacheLookup::Hit(h) => return icu_clone_break_iter(icu, h as *const c_void),
        CacheLookup::NeedsRecreate(entry_id) => {
            let mut status = U_ZERO_ERROR;
            let recreated =
                (icu.f_ubrk_open)(icu_ty, locale_ptr, ptr::null(), 0, &mut status);
            if status > U_ZERO_ERROR || recreated.is_null() {
                return ptr::null_mut();
            }
            cache.set_entry_handle(entry_id, recreated as usize);
            return icu_clone_break_iter(icu, recreated);
        }
        CacheLookup::Miss => {}
    }

    let mut status = U_ZERO_ERROR;
    let created = (icu.f_ubrk_open)(icu_ty, locale_ptr, ptr::null(), 0, &mut status);
    if status > U_ZERO_ERROR || created.is_null() {
        return ptr::null_mut();
    }

    let actual_locale_owned = if let Some(get_loc) = icu.f_ubrk_get_locale_by_type {
        let mut loc_status = U_ZERO_ERROR;
        let loc = get_loc(created, ULOC_ACTUAL_LOCALE, &mut loc_status);
        if loc_status <= U_ZERO_ERROR {
            if loc.is_null() {
                Some(String::new())
            } else {
                Some(CStr::from_ptr(loc).to_string_lossy().into_owned())
            }
        } else {
            None
        }
    } else {
        None
    };

    let inserted = cache.insert(
        bt,
        &locale_str,
        actual_locale_owned.as_deref(),
        created as usize,
    );
    for h in inserted.handles_to_close {
        if h != 0 {
            (icu.f_ubrk_close)(h as *mut c_void);
        }
    }
    icu_clone_break_iter(icu, inserted.handle_to_clone as *const c_void)
}

unsafe fn icu_extract_utf8_positions(
    icu: &RawSkICULib,
    utf8: &[u8],
    bt: BreakType,
    locale: *const c_char,
) -> Option<Vec<usize>> {
    let mut status = U_ZERO_ERROR;
    let text_ptr = if utf8.is_empty() {
        b"\0".as_ptr() as *const c_char
    } else {
        utf8.as_ptr() as *const c_char
    };
    let utext =
        (icu.f_utext_open_utf8)(ptr::null_mut(), text_ptr, utf8.len() as i64, &mut status);
    if status > U_ZERO_ERROR || utext.is_null() {
        return None;
    }

    let iter = icu_make_break_iter(icu, bt, locale);
    if iter.is_null() {
        (icu.f_utext_close)(utext);
        return None;
    }

    (icu.f_ubrk_set_utext)(iter, utext, &mut status);
    let result = if status > U_ZERO_ERROR {
        None
    } else {
        let mut positions = Vec::new();
        let mut pos = (icu.f_ubrk_first)(iter);
        while pos != UBRK_DONE {
            if pos >= 0 {
                positions.push(pos as usize);
            }
            pos = (icu.f_ubrk_next)(iter);
        }
        Some(positions)
    };

    (icu.f_ubrk_close)(iter);
    (icu.f_utext_close)(utext);
    result
}

#[inline]
unsafe fn icu_is_hard_break(icu: &RawSkICULib, ch: i32) -> bool {
    let prop = (icu.f_u_get_int_property_value)(ch, UCHAR_LINE_BREAK);
    breaks::is_hard_line_break_property(prop, U_LB_LINE_FEED, U_LB_MANDATORY_BREAK)
}

#[inline]
unsafe fn icu_cp_flags(icu: &RawSkICULib, ch: i32, include_ideographic: bool) -> u32 {
    breaks::code_point_flags(
        CodePointProps {
            is_space: (icu.f_u_isspace)(ch) != 0,
            is_whitespace: (icu.f_u_is_whitespace)(ch) != 0,
            is_control: (icu.f_u_iscntrl)(ch) != 0,
            is_ideographic: include_ideographic
                && (icu.f_u_has_binary_property)(ch, UCHAR_IDEOGRAPHIC) != 0,
            is_default_ignorable: (icu.f_u_has_binary_property)(
                ch,
                UCHAR_DEFAULT_IGNORABLE_CODE_POINT,
            ) != 0,
        },
        include_ideographic,
    )
}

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
pub unsafe extern "C" fn skia_rs_unicode_icu_make_break_iter(
    icu_lib: *const c_void,
    break_type: i32,
    bcp47: *const c_char,
) -> *mut c_void {
    if icu_lib.is_null() {
        return ptr::null_mut();
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    icu_make_break_iter(icu, BreakType::from_i32(break_type), bcp47)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_break_set_utf8(
    icu_lib: *const c_void,
    iter: *mut c_void,
    text: *const u8,
    len: i32,
) -> bool {
    if icu_lib.is_null() || iter.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let mut status = U_ZERO_ERROR;
    let ptr = if len > 0 && !text.is_null() {
        text as *const c_char
    } else {
        b"\0".as_ptr() as *const c_char
    };
    let utext = (icu.f_utext_open_utf8)(ptr::null_mut(), ptr, len as i64, &mut status);
    if status > U_ZERO_ERROR || utext.is_null() {
        return false;
    }
    (icu.f_ubrk_set_utext)(iter, utext, &mut status);
    (icu.f_utext_close)(utext);
    status <= U_ZERO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_break_set_utf16(
    icu_lib: *const c_void,
    iter: *mut c_void,
    text: *const u16,
    len: i32,
) -> bool {
    if icu_lib.is_null() || iter.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let mut status = U_ZERO_ERROR;
    let empty_u16: [u16; 1] = [0];
    let ptr = if len > 0 && !text.is_null() {
        text
    } else {
        empty_u16.as_ptr()
    };
    let utext = (icu.f_utext_open_uchars)(ptr::null_mut(), ptr, len as i64, &mut status);
    if status > U_ZERO_ERROR || utext.is_null() {
        return false;
    }
    (icu.f_ubrk_set_utext)(iter, utext, &mut status);
    (icu.f_utext_close)(utext);
    status <= U_ZERO_ERROR
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_to_upper(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    locale: *const c_char,
    out: *mut SkiaRsUnicodeBytes,
) -> bool {
    if out.is_null() {
        return false;
    }
    *out = SkiaRsUnicodeBytes::empty();
    if icu_lib.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let Some(str16) = utf::utf8_to_utf16(slice_from_raw(utf8, utf8_len)) else {
        return false;
    };
    let empty_u16: [u16; 1] = [0];
    let src_ptr = if str16.is_empty() {
        empty_u16.as_ptr()
    } else {
        str16.as_ptr()
    };

    let mut err = U_ZERO_ERROR;
    let upper_len = (icu.f_u_str_to_upper)(
        ptr::null_mut(),
        0,
        src_ptr,
        str16.len() as i32,
        locale as *const c_char,
        &mut err,
    );
    if err != U_BUFFER_OVERFLOW_ERROR || upper_len <= 0 {
        return true;
    }
    let mut upper16 = vec![0u16; upper_len as usize];
    err = U_ZERO_ERROR;
    (icu.f_u_str_to_upper)(
        upper16.as_mut_ptr(),
        upper_len,
        src_ptr,
        str16.len() as i32,
        locale as *const c_char,
        &mut err,
    );
    if err > U_ZERO_ERROR {
        return false;
    }
    if let Some(bytes) = utf::utf16_to_utf8(&upper16) {
        *out = SkiaRsUnicodeBytes::from_vec(bytes);
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_extract_bidi(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    dir: i32,
    out: *mut SkiaRsUnicodeBidiRegions,
) -> bool {
    if icu_lib.is_null() || out.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let text = slice_from_raw(utf8, utf8_len);
    let Some(utf16) = utf::utf8_to_utf16(text) else {
        return false;
    };
    let empty_u16: [u16; 1] = [0];
    let u16_ptr = if utf16.is_empty() {
        empty_u16.as_ptr()
    } else {
        utf16.as_ptr()
    };

    let mut status = U_ZERO_ERROR;
    let bidi = (icu.f_ubidi_open_sized)(utf16.len() as i32, 0, &mut status);
    if status > U_ZERO_ERROR || bidi.is_null() {
        return false;
    }

    let para_level = bidi::direction_to_para_level(TextDirection::from_i32(dir));
    (icu.f_ubidi_set_para)(
        bidi,
        u16_ptr,
        utf16.len() as i32,
        para_level,
        ptr::null_mut(),
        &mut status,
    );
    if status > U_ZERO_ERROR {
        (icu.f_ubidi_close)(bidi);
        return false;
    }

    let end16 = (icu.f_ubidi_get_length)(bidi);
    if end16 <= 0 {
        (icu.f_ubidi_close)(bidi);
        *out = SkiaRsUnicodeBidiRegions::from_vec(Vec::new());
        return true;
    }

    let is_mixed = (icu.f_ubidi_get_direction)(bidi) == UBIDI_MIXED;
    let regions = bidi::extract_bidi_regions(text, end16 as usize, is_mixed, |pos16| {
        (icu.f_ubidi_get_level_at)(bidi, pos16 as i32)
    });
    (icu.f_ubidi_close)(bidi);

    let ffi_regions: Vec<SkiaRsUnicodeBidiRegion> = regions
        .into_iter()
        .map(|r| SkiaRsUnicodeBidiRegion {
            start: r.start,
            end: r.end,
            level: r.level,
        })
        .collect();
    *out = SkiaRsUnicodeBidiRegions::from_vec(ffi_regions);
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_get_words(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    locale: *const c_char,
    as_utf8: bool,
    out: *mut SkiaRsUnicodePositions,
) -> bool {
    if icu_lib.is_null() || out.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let text = slice_from_raw(utf8, utf8_len);
    let Some(utf16) = utf::utf8_to_utf16(text) else {
        return false;
    };

    let iter = icu_make_break_iter(icu, BreakType::Words, locale as *const c_char);
    if iter.is_null() {
        return false;
    }
    let empty_u16: [u16; 1] = [0];
    let u16_ptr = if utf16.is_empty() {
        empty_u16.as_ptr()
    } else {
        utf16.as_ptr()
    };
    let mut status = U_ZERO_ERROR;
    let utext =
        (icu.f_utext_open_uchars)(ptr::null_mut(), u16_ptr, utf16.len() as i64, &mut status);
    if status > U_ZERO_ERROR || utext.is_null() {
        (icu.f_ubrk_close)(iter);
        return false;
    }
    (icu.f_ubrk_set_utext)(iter, utext, &mut status);
    if status > U_ZERO_ERROR {
        (icu.f_ubrk_close)(iter);
        (icu.f_utext_close)(utext);
        return false;
    }

    let mut positions = Vec::new();
    let mut pos = (icu.f_ubrk_first)(iter);
    while pos != UBRK_DONE {
        positions.push(pos as usize);
        pos = (icu.f_ubrk_next)(iter);
    }
    (icu.f_ubrk_close)(iter);
    (icu.f_utext_close)(utext);

    let final_pos = if as_utf8 {
        utf::map_utf16_positions_to_utf8(text, &positions)
    } else {
        positions
    };
    *out = SkiaRsUnicodePositions::from_vec(final_pos);
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_get_sentences(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    out: *mut SkiaRsUnicodePositions,
) -> bool {
    if icu_lib.is_null() || out.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let Some(positions) = icu_extract_utf8_positions(
        icu,
        slice_from_raw(utf8, utf8_len),
        BreakType::Sentences,
        ptr::null(),
    ) else {
        return false;
    };
    *out = SkiaRsUnicodePositions::from_vec(positions);
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_compute_flags_utf8(
    icu_lib: *const c_void,
    utf8: *mut u8,
    utf8_len: usize,
    replace_tabs: bool,
    out_flags: *mut u32,
    out_flags_len: usize,
) -> bool {
    if icu_lib.is_null() || out_flags.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let text = slice_from_raw_mut(utf8, utf8_len);
    let Some(line_breaks) = icu_extract_utf8_positions(icu, text, BreakType::Lines, ptr::null())
    else {
        return false;
    };
    let Some(graphemes) = icu_extract_utf8_positions(icu, text, BreakType::Graphemes, ptr::null())
    else {
        return false;
    };

    let ascii = ICU_ASCII_FLAGS.get_or_init(|| {
        let mut arr = [0u32; 128];
        for (i, slot) in arr.iter_mut().enumerate() {
            *slot = icu_cp_flags(icu, i as i32, true);
        }
        arr
    });

    let out = slice_from_raw_mut(out_flags, out_flags_len);
    breaks::compute_code_unit_flags_utf8(
        text,
        replace_tabs,
        &line_breaks,
        &graphemes,
        ascii,
        |ch| icu_is_hard_break(icu, ch),
        |ch| icu_cp_flags(icu, ch, true),
        out,
    );
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_compute_flags_utf16(
    icu_lib: *const c_void,
    utf16: *mut u16,
    utf16_len: usize,
    replace_tabs: bool,
    out_flags: *mut u32,
    out_flags_len: usize,
) -> bool {
    if icu_lib.is_null() || out_flags.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let text = slice_from_raw_mut(utf16, utf16_len);
    let empty_u16: [u16; 1] = [0];
    let u16_ptr = if text.is_empty() {
        empty_u16.as_ptr()
    } else {
        text.as_ptr()
    };

    let collect_u16_breaks = |bt: BreakType| -> Vec<(usize, i32)> {
        let iter = icu_make_break_iter(icu, bt, ptr::null());
        if iter.is_null() {
            return Vec::new();
        }
        let mut status = U_ZERO_ERROR;
        let utext =
            (icu.f_utext_open_uchars)(ptr::null_mut(), u16_ptr, text.len() as i64, &mut status);
        if status > U_ZERO_ERROR || utext.is_null() {
            (icu.f_ubrk_close)(iter);
            return Vec::new();
        }
        (icu.f_ubrk_set_utext)(iter, utext, &mut status);
        let mut out = Vec::new();
        if status <= U_ZERO_ERROR {
            let mut pos = (icu.f_ubrk_first)(iter);
            loop {
                if pos >= 0 {
                    out.push((pos as usize, (icu.f_ubrk_get_rule_status)(iter)));
                }
                pos = (icu.f_ubrk_next)(iter);
                if pos == UBRK_DONE {
                    break;
                }
            }
        }
        (icu.f_ubrk_close)(iter);
        (icu.f_utext_close)(utext);
        out
    };

    let graphemes: Vec<usize> = collect_u16_breaks(BreakType::Graphemes)
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    let lb_pairs = collect_u16_breaks(BreakType::Lines);
    let out = slice_from_raw_mut(out_flags, out_flags_len);

    breaks::compute_code_unit_flags_utf16(
        text,
        replace_tabs,
        &graphemes,
        &lb_pairs,
        |ch| icu_cp_flags(icu, ch, false),
        out,
    );
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_is_hard_break(
    icu_lib: *const c_void,
    ch: i32,
) -> bool {
    if icu_lib.is_null() {
        return false;
    }
    icu_is_hard_break(&*(icu_lib as *const RawSkICULib), ch)
}
