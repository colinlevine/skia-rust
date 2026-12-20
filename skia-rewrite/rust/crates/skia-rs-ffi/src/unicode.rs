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
    hardcoded, utf, BreakType, LineBreakType, TextDirection, CODE_UNIT_FLAG_GRAPHEME_START,
    CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE, CODE_UNIT_FLAG_NONE,
    CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE, CODE_UNIT_FLAG_TABULATION,
};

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

#[inline]
unsafe fn utf8_to_utf16_into_fast(src: &[u8], dst: &mut [u16]) -> Option<usize> {
    #[cfg(target_arch = "x86_64")]
    {
        if src.len() >= 16 && dst.len() >= 16 && std::is_x86_feature_detected!("avx2") {
            return utf::utf8_to_utf16_into_avx2(src, dst);
        }
    }
    utf::utf8_to_utf16_into(src, dst)
}

#[inline]
unsafe fn utf8_to_utf16_fast(src: &[u8]) -> Option<Vec<u16>> {
    #[cfg(target_arch = "x86_64")]
    {
        if src.len() >= 16 && std::is_x86_feature_detected!("avx2") {
            return utf::utf8_to_utf16_avx2(src);
        }
    }
    utf::utf8_to_utf16(src)
}

#[inline]
unsafe fn utf16_to_utf8_into_fast(src: &[u16], dst: &mut [u8]) -> Option<usize> {
    #[cfg(target_arch = "x86_64")]
    {
        if src.len() >= 16 && dst.len() >= 16 && std::is_x86_feature_detected!("avx2") {
            return utf::utf16_to_utf8_into_avx2(src, dst);
        }
    }
    utf::utf16_to_utf8_into(src, dst)
}

#[inline]
unsafe fn utf16_to_utf8_fast(src: &[u16]) -> Option<Vec<u8>> {
    #[cfg(target_arch = "x86_64")]
    {
        if src.len() >= 16 && std::is_x86_feature_detected!("avx2") {
            return utf::utf16_to_utf8_avx2(src);
        }
    }
    utf::utf16_to_utf8(src)
}

#[inline]
unsafe fn is_ascii_fast(src: &[u8]) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        if src.len() >= 16 && std::is_x86_feature_detected!("avx2") {
            return utf::is_ascii_avx2(src);
        }
    }
    utf::is_ascii(src)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_utf16_to_utf8_into(
    src: *const u16,
    len: usize,
    dst: *mut u8,
    dst_cap: usize,
    out_len: *mut usize,
) -> bool {
    if out_len.is_null() {
        return false;
    }
    match utf16_to_utf8_into_fast(slice_from_raw(src, len), slice_from_raw_mut(dst, dst_cap)) {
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_utf8_to_utf16_into(
    src: *const u8,
    len: usize,
    dst: *mut u16,
    dst_cap: usize,
    out_len: *mut usize,
) -> bool {
    if out_len.is_null() {
        return false;
    }
    match utf8_to_utf16_into_fast(slice_from_raw(src, len), slice_from_raw_mut(dst, dst_cap)) {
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
static ICU_ASCII_FLAGS_NO_IDEO: OnceLock<[u32; 128]> = OnceLock::new();
static ICU_ASCII_HARD_BREAK: OnceLock<u128> = OnceLock::new();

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

/// Helper that converts `text` (UTF-8) to UTF-16 into a 256-unit stack buffer when
/// `text.len() <= 256`, falling back to a `Vec<u16>` only for longer strings.
#[inline]
unsafe fn with_utf16_stack<R>(text: &[u8], f: impl FnOnce(&[u16]) -> R) -> Option<R> {
    if text.len() <= 256 {
        let mut stack = [0u16; 256];
        let n = utf8_to_utf16_into_fast(text, &mut stack)?;
        Some(f(&stack[..n]))
    } else {
        let v = utf8_to_utf16_fast(text)?;
        Some(f(&v))
    }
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
pub unsafe extern "C" fn skia_rs_unicode_extract_bidi_regions_cb(
    utf8: *const u8,
    utf8_len: usize,
    utf16_len: usize,
    is_mixed: bool,
    get_level_cb: extern "C" fn(*const c_void, usize) -> u8,
    ctx: *const c_void,
    emit_cb: extern "C" fn(*mut c_void, usize, usize, u8),
    emit_ctx: *mut c_void,
) {
    let text = slice_from_raw(utf8, utf8_len);
    bidi::extract_bidi_regions_cb(
        text,
        utf16_len,
        is_mixed,
        |pos16| get_level_cb(ctx, pos16),
        |r| emit_cb(emit_ctx, r.start, r.end, r.level),
    );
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
pub unsafe extern "C" fn skia_rs_unicode_icu_to_upper_cb(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    locale: *const c_char,
    emit_cb: extern "C" fn(*mut c_void, *const u8, usize),
    emit_ctx: *mut c_void,
) -> bool {
    if icu_lib.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let text = slice_from_raw(utf8, utf8_len);
    let Some(ok) = with_utf16_stack(text, |str16| {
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
        let ulen = upper_len as usize;
        if ulen <= 256 {
            let mut upper16 = [0u16; 256];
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
            let mut out8 = [0u8; 768];
            if let Some(n8) = utf16_to_utf8_into_fast(&upper16[..ulen], &mut out8) {
                emit_cb(emit_ctx, out8.as_ptr(), n8);
            }
        } else {
            let mut upper16 = vec![0u16; ulen];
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
            if let Some(bytes) = utf16_to_utf8_fast(&upper16) {
                emit_cb(emit_ctx, bytes.as_ptr(), bytes.len());
            }
        }
        true
    }) else {
        return false;
    };
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_extract_bidi_cb(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    dir: i32,
    emit_cb: extern "C" fn(*mut c_void, usize, usize, u8),
    emit_ctx: *mut c_void,
) -> bool {
    if icu_lib.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let text = slice_from_raw(utf8, utf8_len);
    let Some(ok) = with_utf16_stack(text, |utf16| {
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
        if end16 > 0 {
            let is_mixed = (icu.f_ubidi_get_direction)(bidi) == UBIDI_MIXED;
            bidi::extract_bidi_regions_cb(
                text,
                end16 as usize,
                is_mixed,
                |pos16| (icu.f_ubidi_get_level_at)(bidi, pos16 as i32),
                |r| emit_cb(emit_ctx, r.start, r.end, r.level),
            );
        }
        (icu.f_ubidi_close)(bidi);
        true
    }) else {
        return false;
    };
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_get_words_cb(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    locale: *const c_char,
    as_utf8: bool,
    emit_cb: extern "C" fn(*mut c_void, *const usize, usize),
    emit_ctx: *mut c_void,
) -> bool {
    if icu_lib.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let text = slice_from_raw(utf8, utf8_len);
    let all_ascii = as_utf8 && is_ascii_fast(text);
    let Some(ok) = with_utf16_stack(text, |utf16| {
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

        let mut chunk = [0usize; 64];
        let mut n = 0usize;
        let mut cursor = utf::Utf16ToUtf8Cursor::new(text);
        let text_len = text.len();
        let mut pos = (icu.f_ubrk_first)(iter);
        while pos != UBRK_DONE {
            let p16 = pos as usize;
            chunk[n] = if !as_utf8 {
                p16
            } else if all_ascii {
                p16.min(text_len)
            } else {
                cursor.map_next(p16)
            };
            n += 1;
            if n == chunk.len() {
                emit_cb(emit_ctx, chunk.as_ptr(), n);
                n = 0;
            }
            pos = (icu.f_ubrk_next)(iter);
        }
        if n > 0 {
            emit_cb(emit_ctx, chunk.as_ptr(), n);
        }

        (icu.f_ubrk_close)(iter);
        (icu.f_utext_close)(utext);
        true
    }) else {
        return false;
    };
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_unicode_icu_get_sentences_cb(
    icu_lib: *const c_void,
    utf8: *const u8,
    utf8_len: usize,
    emit_cb: extern "C" fn(*mut c_void, *const usize, usize),
    emit_ctx: *mut c_void,
) -> bool {
    if icu_lib.is_null() {
        return false;
    }
    let icu = &*(icu_lib as *const RawSkICULib);
    let utf8_slice = slice_from_raw(utf8, utf8_len);
    let mut status = U_ZERO_ERROR;
    let text_ptr = if utf8_slice.is_empty() {
        b"\0".as_ptr() as *const c_char
    } else {
        utf8_slice.as_ptr() as *const c_char
    };
    let utext = (icu.f_utext_open_utf8)(
        ptr::null_mut(),
        text_ptr,
        utf8_slice.len() as i64,
        &mut status,
    );
    if status > U_ZERO_ERROR || utext.is_null() {
        return false;
    }
    let iter = icu_make_break_iter(icu, BreakType::Sentences, ptr::null());
    if iter.is_null() {
        (icu.f_utext_close)(utext);
        return false;
    }
    (icu.f_ubrk_set_utext)(iter, utext, &mut status);
    let ok = if status > U_ZERO_ERROR {
        false
    } else {
        let mut chunk = [0usize; 64];
        let mut n = 0usize;
        let mut pos = (icu.f_ubrk_first)(iter);
        while pos != UBRK_DONE {
            if pos >= 0 {
                chunk[n] = pos as usize;
                n += 1;
                if n == chunk.len() {
                    emit_cb(emit_ctx, chunk.as_ptr(), n);
                    n = 0;
                }
            }
            pos = (icu.f_ubrk_next)(iter);
        }
        if n > 0 {
            emit_cb(emit_ctx, chunk.as_ptr(), n);
        }
        true
    };
    (icu.f_ubrk_close)(iter);
    (icu.f_utext_close)(utext);
    ok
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
    let expected_len = text.len() + 1;
    let out = slice_from_raw_mut(out_flags, out_flags_len);
    if out.len() < expected_len {
        return false;
    }
    out[..expected_len].fill(CODE_UNIT_FLAG_NONE);

    // Open UText ONCE and stream both Lines and Graphemes directly into `out` (zero heap allocs).
    let mut status = U_ZERO_ERROR;
    let text_ptr = if text.is_empty() {
        b"\0".as_ptr() as *const c_char
    } else {
        text.as_ptr() as *const c_char
    };
    let utext = (icu.f_utext_open_utf8)(ptr::null_mut(), text_ptr, text.len() as i64, &mut status);
    if status > U_ZERO_ERROR || utext.is_null() {
        return false;
    }

    let line_iter = icu_make_break_iter(icu, BreakType::Lines, ptr::null());
    if line_iter.is_null() {
        (icu.f_utext_close)(utext);
        return false;
    }
    (icu.f_ubrk_set_utext)(line_iter, utext, &mut status);
    if status > U_ZERO_ERROR {
        (icu.f_ubrk_close)(line_iter);
        (icu.f_utext_close)(utext);
        return false;
    }
    let mut pos = (icu.f_ubrk_first)(line_iter);
    while pos != UBRK_DONE {
        if pos >= 0 {
            let idx = pos as usize;
            if idx < expected_len {
                out[idx] |= CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE;
            }
        }
        pos = (icu.f_ubrk_next)(line_iter);
    }
    (icu.f_ubrk_close)(line_iter);

    let graph_iter = icu_make_break_iter(icu, BreakType::Graphemes, ptr::null());
    if graph_iter.is_null() {
        (icu.f_utext_close)(utext);
        return false;
    }
    status = U_ZERO_ERROR;
    (icu.f_ubrk_set_utext)(graph_iter, utext, &mut status);
    if status > U_ZERO_ERROR {
        (icu.f_ubrk_close)(graph_iter);
        (icu.f_utext_close)(utext);
        return false;
    }
    let mut gpos = (icu.f_ubrk_first)(graph_iter);
    while gpos != UBRK_DONE {
        if gpos >= 0 {
            let idx = gpos as usize;
            if idx < expected_len {
                out[idx] |= CODE_UNIT_FLAG_GRAPHEME_START;
            }
        }
        gpos = (icu.f_ubrk_next)(graph_iter);
    }
    (icu.f_ubrk_close)(graph_iter);
    (icu.f_utext_close)(utext);

    let ascii = ICU_ASCII_FLAGS.get_or_init(|| {
        let mut arr = [0u32; 128];
        for (i, slot) in arr.iter_mut().enumerate() {
            *slot = icu_cp_flags(icu, i as i32, true);
        }
        arr
    });
    let ascii_hard_mask = *ICU_ASCII_HARD_BREAK.get_or_init(|| {
        let mut mask = 0u128;
        for i in 0..128 {
            if icu_is_hard_break(icu, i as i32) {
                mask |= 1u128 << i;
            }
        }
        mask
    });

    breaks::compute_code_unit_flags_utf8_fused(
        text,
        replace_tabs,
        ascii,
        ascii_hard_mask,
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
    let expected_len = text.len() + 1;
    let out = slice_from_raw_mut(out_flags, out_flags_len);
    if out.len() < expected_len {
        return false;
    }
    out[..expected_len].fill(CODE_UNIT_FLAG_NONE);

    let ascii_no_ideo = ICU_ASCII_FLAGS_NO_IDEO.get_or_init(|| {
        let mut arr = [0u32; 128];
        for (i, slot) in arr.iter_mut().enumerate() {
            *slot = icu_cp_flags(icu, i as i32, false);
        }
        arr
    });

    // 1. Per-code-point property flags (defer tab mutation until after ICU break iterators run
    //    on the original unmodified UTF-16 buffer, matching original semantics bit-for-bit).
    let mut saw_tab = false;
    {
        let mut pos = 0usize;
        while pos < text.len() {
            let u = text[pos];
            if u < 0x80 {
                if replace_tabs && u == (b'\t' as u16) {
                    saw_tab = true;
                    out[pos] |= CODE_UNIT_FLAG_TABULATION | ascii_no_ideo[b' ' as usize];
                } else {
                    out[pos] |= ascii_no_ideo[u as usize];
                }
                pos += 1;
            } else {
                let start = pos;
                let (unichar, consumed) = utf::next_utf16_with_replacement(&text[pos..]);
                let end = start + consumed;
                pos = end;
                let flags = icu_cp_flags(icu, unichar, false);
                for slot in &mut out[start..end] {
                    *slot |= flags;
                }
            }
        }
    }

    // 2. Open UText ONCE and stream Graphemes then Lines directly into `out` (zero heap allocs).
    let empty_u16: [u16; 1] = [0];
    let u16_ptr = if text.is_empty() {
        empty_u16.as_ptr()
    } else {
        text.as_ptr()
    };
    let mut status = U_ZERO_ERROR;
    let utext =
        (icu.f_utext_open_uchars)(ptr::null_mut(), u16_ptr, text.len() as i64, &mut status);
    if status <= U_ZERO_ERROR && !utext.is_null() {
        let graph_iter = icu_make_break_iter(icu, BreakType::Graphemes, ptr::null());
        if !graph_iter.is_null() {
            let mut g_status = U_ZERO_ERROR;
            (icu.f_ubrk_set_utext)(graph_iter, utext, &mut g_status);
            if g_status <= U_ZERO_ERROR {
                let mut pos = (icu.f_ubrk_first)(graph_iter);
                loop {
                    if pos >= 0 {
                        let idx = pos as usize;
                        if idx < expected_len {
                            out[idx] |= CODE_UNIT_FLAG_GRAPHEME_START;
                        }
                    }
                    pos = (icu.f_ubrk_next)(graph_iter);
                    if pos == UBRK_DONE {
                        break;
                    }
                }
            }
            (icu.f_ubrk_close)(graph_iter);
        }

        let line_iter = icu_make_break_iter(icu, BreakType::Lines, ptr::null());
        if !line_iter.is_null() {
            let mut l_status = U_ZERO_ERROR;
            (icu.f_ubrk_set_utext)(line_iter, utext, &mut l_status);
            if l_status <= U_ZERO_ERROR {
                let mut pos = (icu.f_ubrk_first)(line_iter);
                loop {
                    if pos >= 0 {
                        let lpos = pos as usize;
                        let rule_status = (icu.f_ubrk_get_rule_status)(line_iter);
                        if breaks::classify_line_break_status(rule_status)
                            == LineBreakType::HardLineBreak
                        {
                            if lpos > 0 && (lpos - 1) < expected_len {
                                out[lpos - 1] = CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE;
                            }
                        } else if lpos < expected_len {
                            out[lpos] |= CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE;
                        }
                    }
                    pos = (icu.f_ubrk_next)(line_iter);
                    if pos == UBRK_DONE {
                        break;
                    }
                }
            }
            (icu.f_ubrk_close)(line_iter);
        }

        (icu.f_utext_close)(utext);
    }

    if saw_tab {
        for slot in text.iter_mut() {
            if *slot == (b'\t' as u16) {
                *slot = b' ' as u16;
            }
        }
    }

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

#[cfg(all(test, target_arch = "x86_64"))]
mod avx2_utf_tests {
    use super::*;

    #[test]
    fn runtime_avx2_utf_matches_scalar_for_all_lengths_0_to_67() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        unsafe {
            for len in 0..=67usize {
                let ascii: Vec<u8> = (0..len).map(|i| ((i * 53 + 7) % 128) as u8).collect();
                assert_eq!(utf::ascii_prefix_len_avx2(&ascii), utf::ascii_prefix_len_scalar(&ascii));
                assert_eq!(utf::is_ascii_avx2(&ascii), true);
                assert_eq!(utf::count_utf8_avx2(&ascii), len as i32);

                let mut u16_avx = vec![0u16; len + 4];
                let mut u16_scl = vec![0u16; len + 4];
                let na = utf::utf8_to_utf16_into_avx2(&ascii, &mut u16_avx).unwrap();
                let ns = utf::utf8_to_utf16_into_scalar(&ascii, &mut u16_scl).unwrap();
                assert_eq!(na, ns);
                assert_eq!(&u16_avx[..na], &u16_scl[..ns]);
                assert_eq!(utf::utf8_to_utf16_avx2(&ascii).unwrap(), &u16_scl[..ns]);

                let mut u8_avx = vec![0u8; len * 3 + 4];
                let mut u8_scl = vec![0u8; len * 3 + 4];
                let ma = utf::utf16_to_utf8_into_avx2(&u16_avx[..na], &mut u8_avx).unwrap();
                let ms = utf::utf16_to_utf8_into_scalar(&u16_avx[..na], &mut u8_scl).unwrap();
                assert_eq!(ma, ms);
                assert_eq!(&u8_avx[..ma], &u8_scl[..ms]);
                assert_eq!(utf::utf16_to_utf8_avx2(&u16_avx[..na]).unwrap(), ascii);

                for pos in 0..len {
                    let mut mixed = ascii.clone();
                    let rep: &[u8] = match pos % 3 {
                        0 => "é".as_bytes(),
                        1 => "中".as_bytes(),
                        _ => "😀".as_bytes(),
                    };
                    mixed.splice(pos..pos + 1, rep.iter().copied());
                    assert_eq!(utf::ascii_prefix_len_avx2(&mixed), pos);
                    assert_eq!(utf::is_ascii_avx2(&mixed), false);
                    assert_eq!(utf::count_utf8_avx2(&mixed), len as i32);

                    let mut d1 = vec![0u16; mixed.len() + 4];
                    let mut d2 = vec![0u16; mixed.len() + 4];
                    let r1 = utf::utf8_to_utf16_into_avx2(&mixed, &mut d1).unwrap();
                    let r2 = utf::utf8_to_utf16_into_scalar(&mixed, &mut d2).unwrap();
                    assert_eq!(r1, r2);
                    assert_eq!(&d1[..r1], &d2[..r2]);

                    let mut b1 = vec![0u8; r1 * 3 + 4];
                    let mut b2 = vec![0u8; r1 * 3 + 4];
                    let w1 = utf::utf16_to_utf8_into_avx2(&d1[..r1], &mut b1).unwrap();
                    let w2 = utf::utf16_to_utf8_into_scalar(&d1[..r1], &mut b2).unwrap();
                    assert_eq!(w1, w2);
                    assert_eq!(&b1[..w1], mixed.as_slice());
                    assert_eq!(utf::utf16_to_utf8_avx2(&d1[..r1]).unwrap(), mixed);

                    // Invalid byte at pos
                    let mut bad8 = ascii.clone();
                    bad8[pos] = 0xFE;
                    assert_eq!(utf::utf8_to_utf16_into_avx2(&bad8, &mut d1), None);
                    assert_eq!(utf::utf8_to_utf16_avx2(&bad8), None);
                    assert_eq!(utf::count_utf8_avx2(&bad8), -1);

                    // Unpaired surrogate at pos
                    let mut bad16 = u16_scl[..ns].to_vec();
                    bad16[pos] = if pos % 2 == 0 { 0xD800 } else { 0xDC00 };
                    assert_eq!(utf::utf16_to_utf8_into_avx2(&bad16, &mut b1), None);
                    assert_eq!(utf::utf16_to_utf8_avx2(&bad16), None);
                }
            }
        }
    }
}
