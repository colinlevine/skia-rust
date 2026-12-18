//! C++/Rust FFI bindings for `skia-rs-fontconfig-linux-opt` (`P6B.1`).
//!
//! All `pub` types are uniquely prefixed with `FontconfigOpt*` to guarantee zero
//! global collisions in `tools/gen_ffi_headers`.

use std::ffi::{c_char, CStr};
use std::ptr;
use std::slice;

use skia_rs_fontconfig_linux_opt::audio_sfml::{SfmlAudioSession, SfmlAudioState};
use skia_rs_fontconfig_linux_opt::fci::{
    is_fallback_font_allowed, is_metric_compatible_replacement, is_sfnt_font_format,
    is_single_post_match_acceptable, FciRequestCache, FontIdentity,
};
use skia_rs_fontconfig_linux_opt::fontconfig_mgr::{
    any_string_matching_ignore_case, build_fallback_request_key, dedup_family_name_indices,
    remove_weak_plan, CoverageEngine, CoveragePageLookup, FallbackLruCache,
};
use skia_rs_fontconfig_linux_opt::fontconfig_style::{
    fc_compute_clone_style, fc_filter_rec_matrix, fc_from_skfontstyle, fc_is_fixed_pitch,
    fc_needs_global_lock, fc_resolve_sysroot_path, fc_should_mark_other_font,
    fc_validate_stream_length, skfontstyle_from_fc, FontStyle, FC_CHARSET_MAP_SIZE,
    MAX_FONT_FAMILY_LENGTH,
};
use skia_rs_fontconfig_linux_opt::fuchsia::{
    fuchsia_to_sk_slant, fuchsia_to_sk_width, get_generic_font_family_by_name, plan_fuchsia_query,
    sk_to_fuchsia_slant, sk_to_fuchsia_width, FuchsiaBufferRegistry, FuchsiaSlant, FuchsiaWidth,
};
use skia_rs_fontconfig_linux_opt::gl_opt::{
    epoxy_core_function_index, gl_none_has_native_interface, glx_can_assemble,
    glx_should_query_proc,
};
use skia_rs_fontconfig_linux_opt::mozalloc::{mozalloc_good_size, mozalloc_select_action};

// ============================================================================
// Shared #[repr(C)] types & helpers (`FontconfigOpt*`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontconfigOptFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl From<FontconfigOptFontStyle> for FontStyle {
    #[inline]
    fn from(s: FontconfigOptFontStyle) -> Self {
        FontStyle::new(s.weight, s.width, s.slant)
    }
}

impl From<FontStyle> for FontconfigOptFontStyle {
    #[inline]
    fn from(s: FontStyle) -> Self {
        Self {
            weight: s.weight,
            width: s.width,
            slant: s.slant,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontconfigOptFcStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontconfigOptStrSlice {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
pub struct FontconfigOptBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl FontconfigOptBytes {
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

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontconfigOptIdentityHeader {
    pub id: u32,
    pub ttc_index: i32,
    pub style: FontconfigOptFontStyle,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontconfigOptRemoveWeakPlan {
    pub start_index: usize,
    pub remove_count: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontconfigOptCoverageLookup {
    /// 0 = Empty (class 0), 1 = Hit (value = class_id), 2 = Miss (value = page)
    pub status: u8,
    pub value: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontconfigOptFuchsiaQueryPlan {
    pub slant: u8,
    pub weight: u16,
    pub has_width: bool,
    pub width: u8,
    pub family_mode: u8,
    pub generic_family: u8,
    pub exact_family: bool,
    pub exact_style: bool,
    pub has_codepoint: bool,
    pub codepoint: u32,
}

pub type FontconfigOptReleaseHandleFn = Option<unsafe extern "C" fn(handle: usize)>;

/// Opaque Rust-owned FCI request LRU cache (`SkFontRequestCache`).
pub struct FontconfigOptFciRequestCache {
    inner: FciRequestCache,
}

/// Opaque Rust-owned FontConfig character coverage partitioner (`SkFontMgr_fontconfig::Coverage`).
pub struct FontconfigOptCoverageEngine {
    inner: CoverageEngine,
}

/// Opaque Rust-owned 64-entry LRU cache for `FallbackSet*` handles.
pub struct FontconfigOptFallbackLru {
    inner: FallbackLruCache,
}

/// Opaque Rust-owned buffer registry for `SkFuchsiaFontDataCache`.
pub struct FontconfigOptFuchsiaBufferRegistry {
    inner: FuchsiaBufferRegistry,
}

/// Opaque Rust-owned playback state machine for `SFMLAudioPlayer`.
pub struct FontconfigOptSfmlSession {
    inner: SfmlAudioSession,
}

#[inline]
unsafe fn opt_cstr_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        None
    } else {
        CStr::from_ptr(ptr).to_str().ok()
    }
}

#[inline]
unsafe fn opt_cstr_to_bytes<'a>(ptr: *const c_char) -> Option<&'a [u8]> {
    if ptr.is_null() {
        None
    } else {
        Some(CStr::from_ptr(ptr).to_bytes())
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_free_bytes(buf: FontconfigOptBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

// ============================================================================
// 1. FontConfig style mapping & common helpers
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_style_from_fc(
    fc_weight: i32,
    fc_width: i32,
    fc_slant: i32,
) -> FontconfigOptFontStyle {
    skfontstyle_from_fc(fc_weight, fc_width, fc_slant).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fc_from_style(
    style: FontconfigOptFontStyle,
) -> FontconfigOptFcStyle {
    let fc = fc_from_skfontstyle(style.into());
    FontconfigOptFcStyle {
        weight: fc.weight,
        width: fc.width,
        slant: fc.slant,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_needs_global_lock(fc_version: i32) -> bool {
    fc_needs_global_lock(fc_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_is_fixed_pitch(fc_spacing: i32) -> bool {
    fc_is_fixed_pitch(fc_spacing)
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_compute_clone_style(
    orig_proxy: FontconfigOptFontStyle,
    orig_real: FontconfigOptFontStyle,
    new_real: FontconfigOptFontStyle,
) -> FontconfigOptFontStyle {
    fc_compute_clone_style(orig_proxy.into(), orig_real.into(), new_real.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_filter_rec_matrix(
    post2x2: *mut f32,
    fc_matrix: *const f64,
    is_outline: bool,
) {
    if post2x2.is_null() || fc_matrix.is_null() {
        return;
    }
    let cur = [*post2x2, *post2x2.add(1), *post2x2.add(2), *post2x2.add(3)];
    let mat = [
        *fc_matrix,
        *fc_matrix.add(1),
        *fc_matrix.add(2),
        *fc_matrix.add(3),
    ];
    let out = fc_filter_rec_matrix(cur, mat, is_outline);
    *post2x2 = out[0];
    *post2x2.add(1) = out[1];
    *post2x2.add(2) = out[2];
    *post2x2.add(3) = out[3];
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_should_mark_other_font(
    has_matrix: bool,
    embolden: bool,
) -> bool {
    fc_should_mark_other_font(has_matrix, embolden)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_resolve_sysroot_path(
    sysroot: *const c_char,
    filename: *const c_char,
) -> FontconfigOptBytes {
    let fname = opt_cstr_to_str(filename).unwrap_or("");
    let resolved = fc_resolve_sysroot_path(opt_cstr_to_str(sysroot), fname);
    FontconfigOptBytes::from_vec(resolved.into_bytes())
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_validate_stream_length(
    len: usize,
    allow_equal_1gb: bool,
) -> bool {
    fc_validate_stream_length(len, allow_equal_1gb)
}

// ============================================================================
// 2. FontConfigInterface & SkFontMgr_FontConfigInterface
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fci_identity_serialized_size(path_len: usize) -> usize {
    (FontIdentity::HEADER_BYTES.saturating_add(path_len).saturating_add(3)) & !3
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_identity_write(
    header: FontconfigOptIdentityHeader,
    path: *const u8,
    path_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let path_str = if path.is_null() || path_len == 0 {
        String::new()
    } else {
        String::from_utf8_lossy(slice::from_raw_parts(path, path_len)).into_owned()
    };
    let identity = FontIdentity {
        id: header.id,
        ttc_index: header.ttc_index,
        style: header.style.into(),
        path: path_str,
    };
    let needed = identity.serialized_size();
    if out_buf.is_null() {
        return needed;
    }
    let out_slice = slice::from_raw_parts_mut(out_buf, out_cap);
    identity.write_to_slice(out_slice).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_identity_read(
    buf: *const u8,
    buf_len: usize,
    out_header: *mut FontconfigOptIdentityHeader,
    out_path: *mut FontconfigOptBytes,
) -> usize {
    if buf.is_null() || buf_len == 0 {
        if !out_path.is_null() {
            *out_path = FontconfigOptBytes::empty();
        }
        return 0;
    }
    let data = slice::from_raw_parts(buf, buf_len);
    match FontIdentity::read_from_slice(data) {
        Some((identity, consumed)) => {
            if !out_header.is_null() {
                *out_header = FontconfigOptIdentityHeader {
                    id: identity.id,
                    ttc_index: identity.ttc_index,
                    style: identity.style.into(),
                };
            }
            if !out_path.is_null() {
                *out_path = FontconfigOptBytes::from_vec(identity.path.into_bytes());
            }
            consumed
        }
        None => {
            if !out_path.is_null() {
                *out_path = FontconfigOptBytes::empty();
            }
            0
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fci_is_family_too_long(family_len: usize) -> bool {
    family_len > MAX_FONT_FAMILY_LENGTH
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_is_sfnt_format(
    font_format: *const c_char,
) -> bool {
    is_sfnt_font_format(opt_cstr_to_str(font_format))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_is_fallback_allowed(
    family: *const c_char,
) -> bool {
    is_fallback_font_allowed(opt_cstr_to_str(family).unwrap_or(""))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_is_single_post_match_acceptable(
    requested_family: *const c_char,
    post_config_family: *const c_char,
    post_match_family: *const c_char,
) -> bool {
    let req = opt_cstr_to_str(requested_family).unwrap_or("");
    let post_cfg = opt_cstr_to_str(post_config_family).unwrap_or("");
    let post_match = match opt_cstr_to_str(post_match_family) {
        Some(s) => s,
        None => return false,
    };
    is_single_post_match_acceptable(req, post_cfg, post_match)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_is_metric_compatible(
    font_a: *const c_char,
    font_b: *const c_char,
) -> bool {
    let a = opt_cstr_to_str(font_a).unwrap_or("");
    let b = opt_cstr_to_str(font_b).unwrap_or("");
    is_metric_compatible_replacement(a, b)
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fci_cache_create(
    max_bytes: usize,
) -> *mut FontconfigOptFciRequestCache {
    Box::into_raw(Box::new(FontconfigOptFciRequestCache {
        inner: FciRequestCache::new(max_bytes),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_cache_destroy(
    cache: *mut FontconfigOptFciRequestCache,
    release_cb: FontconfigOptReleaseHandleFn,
) {
    if cache.is_null() {
        return;
    }
    let mut boxed = Box::from_raw(cache);
    let handles = boxed.inner.clear();
    if let Some(cb) = release_cb {
        for h in handles {
            cb(h);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_cache_find(
    cache: *mut FontconfigOptFciRequestCache,
    name: *const c_char,
    style: FontconfigOptFontStyle,
    out_handle: *mut usize,
) -> bool {
    if cache.is_null() || out_handle.is_null() {
        return false;
    }
    let key_name = opt_cstr_to_str(name).unwrap_or("");
    if let Some(h) = (*cache).inner.find(key_name, style.into()) {
        *out_handle = h;
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fci_cache_insert(
    cache: *mut FontconfigOptFciRequestCache,
    name: *const c_char,
    style: FontconfigOptFontStyle,
    handle: usize,
    release_cb: FontconfigOptReleaseHandleFn,
) {
    if cache.is_null() {
        return;
    }
    let key_name = opt_cstr_to_str(name).unwrap_or("");
    let evicted = (*cache).inner.insert(key_name, style.into(), handle);
    if let Some(cb) = release_cb {
        for h in evicted {
            cb(h);
        }
    }
}

// ============================================================================
// 3. SkFontMgr_fontconfig
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_remove_weak_plan(
    bindings_are_weak: *const bool,
    count: usize,
) -> FontconfigOptRemoveWeakPlan {
    let slice = if bindings_are_weak.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(bindings_are_weak, count)
    };
    let (start_index, remove_count) = remove_weak_plan(slice);
    FontconfigOptRemoveWeakPlan {
        start_index,
        remove_count,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_any_string_matching(
    font_strs: *const FontconfigOptStrSlice,
    font_count: usize,
    pattern_strs: *const FontconfigOptStrSlice,
    pattern_count: usize,
) -> bool {
    if font_strs.is_null() || pattern_strs.is_null() || font_count == 0 || pattern_count == 0 {
        return false;
    }
    let fs_raw = slice::from_raw_parts(font_strs, font_count);
    let ps_raw = slice::from_raw_parts(pattern_strs, pattern_count);
    let fs: Vec<&[u8]> = fs_raw
        .iter()
        .map(|s| {
            if s.ptr.is_null() || s.len == 0 {
                &[][..]
            } else {
                slice::from_raw_parts(s.ptr, s.len)
            }
        })
        .collect();
    let ps: Vec<&[u8]> = ps_raw
        .iter()
        .map(|s| {
            if s.ptr.is_null() || s.len == 0 {
                &[][..]
            } else {
                slice::from_raw_parts(s.ptr, s.len)
            }
        })
        .collect();
    any_string_matching_ignore_case(&fs, &ps)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_dedup_family_names(
    names: *const FontconfigOptStrSlice,
    count: usize,
    out_indices: *mut usize,
    out_cap: usize,
) -> usize {
    if names.is_null() || count == 0 {
        return 0;
    }
    let raw = slice::from_raw_parts(names, count);
    let slices: Vec<&[u8]> = raw
        .iter()
        .map(|s| {
            if s.ptr.is_null() || s.len == 0 {
                &[][..]
            } else {
                slice::from_raw_parts(s.ptr, s.len)
            }
        })
        .collect();
    let unique = dedup_family_name_indices(&slices);
    if !out_indices.is_null() && out_cap > 0 {
        let to_copy = unique.len().min(out_cap);
        ptr::copy_nonoverlapping(unique.as_ptr(), out_indices, to_copy);
    }
    unique.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_build_fallback_key(
    family_name: *const c_char,
    style: FontconfigOptFontStyle,
    bcp47: *const *const c_char,
    bcp47_count: usize,
) -> FontconfigOptBytes {
    let fam = opt_cstr_to_bytes(family_name);
    let mut langs = Vec::with_capacity(bcp47_count);
    if !bcp47.is_null() && bcp47_count > 0 {
        for i in 0..bcp47_count {
            let p = *bcp47.add(i);
            langs.push(opt_cstr_to_bytes(p).unwrap_or(&[]));
        }
    }
    let key = build_fallback_request_key(fam, style.into(), &langs);
    FontconfigOptBytes::from_vec(key)
}

const FC_RANKED_OBJECTS_CSTR: [&[u8]; 9] = [
    b"hash\0",
    b"file\0",
    b"fontwrapper\0",
    b"fontformat\0",
    b"variable\0",
    b"namedinstance\0",
    b"scalable\0",
    b"color\0",
    b"foundry\0",
];

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_ranked_object_count() -> usize {
    FC_RANKED_OBJECTS_CSTR.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_ranked_object_name(index: usize) -> *const c_char {
    match FC_RANKED_OBJECTS_CSTR.get(index) {
        Some(bytes) => bytes.as_ptr() as *const c_char,
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_coverage_create() -> *mut FontconfigOptCoverageEngine {
    Box::into_raw(Box::new(FontconfigOptCoverageEngine {
        inner: CoverageEngine::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_destroy(
    eng: *mut FontconfigOptCoverageEngine,
) {
    if !eng.is_null() {
        drop(Box::from_raw(eng));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_is_initialized(
    eng: *const FontconfigOptCoverageEngine,
) -> bool {
    !eng.is_null() && (*eng).inner.is_initialized()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_mark_initialized(
    eng: *mut FontconfigOptCoverageEngine,
) {
    if !eng.is_null() {
        (*eng).inner.mark_initialized();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_lookup_char(
    eng: *const FontconfigOptCoverageEngine,
    character: i32,
) -> FontconfigOptCoverageLookup {
    if eng.is_null() {
        return FontconfigOptCoverageLookup {
            status: 0,
            value: 0,
        };
    }
    match (*eng).inner.lookup_char(character) {
        CoveragePageLookup::Empty => FontconfigOptCoverageLookup {
            status: 0,
            value: 0,
        },
        CoveragePageLookup::Hit(class_id) => FontconfigOptCoverageLookup {
            status: 1,
            value: class_id,
        },
        CoveragePageLookup::Miss(page) => FontconfigOptCoverageLookup {
            status: 2,
            value: page,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_mark_page_empty(
    eng: *mut FontconfigOptCoverageEngine,
    page: u32,
) {
    if !eng.is_null() {
        (*eng).inner.mark_page_empty(page);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_insert_page(
    eng: *mut FontconfigOptCoverageEngine,
    page: u32,
    font_maps_flat: *const u32,
    font_count: usize,
    low_byte: u8,
) -> u32 {
    if eng.is_null() {
        return 0;
    }
    if font_maps_flat.is_null() || font_count == 0 {
        (*eng).inner.mark_page_empty(page);
        return 0;
    }
    let flat = slice::from_raw_parts(font_maps_flat, font_count * FC_CHARSET_MAP_SIZE);
    let mut maps = Vec::with_capacity(font_count);
    for chunk in flat.chunks_exact(FC_CHARSET_MAP_SIZE) {
        let mut arr = [0u32; FC_CHARSET_MAP_SIZE];
        arr.copy_from_slice(chunk);
        maps.push(arr);
    }
    (*eng).inner.insert_page(page, &maps, low_byte)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_class_fonts(
    eng: *const FontconfigOptCoverageEngine,
    class_id: u32,
    out_len: *mut usize,
) -> *const u32 {
    if eng.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let slice = (*eng).inner.class_fonts(class_id);
    if !out_len.is_null() {
        *out_len = slice.len();
    }
    slice.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_get_best_ranked(
    eng: *const FontconfigOptCoverageEngine,
    ranked_key: *const c_char,
    out_handle: *mut usize,
) -> bool {
    if eng.is_null() || out_handle.is_null() {
        return false;
    }
    let key = opt_cstr_to_str(ranked_key).unwrap_or("");
    if let Some(opt_handle) = (*eng).inner.get_best_ranked(key) {
        *out_handle = opt_handle.unwrap_or(0);
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_coverage_set_best_ranked(
    eng: *mut FontconfigOptCoverageEngine,
    ranked_key: *const c_char,
    handle: usize,
) {
    if eng.is_null() {
        return;
    }
    let key = opt_cstr_to_str(ranked_key).unwrap_or("").to_string();
    (*eng)
        .inner
        .set_best_ranked(key, (handle != 0).then_some(handle));
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fallback_lru_create(
    capacity: usize,
) -> *mut FontconfigOptFallbackLru {
    Box::into_raw(Box::new(FontconfigOptFallbackLru {
        inner: FallbackLruCache::new(capacity),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fallback_lru_destroy(
    lru: *mut FontconfigOptFallbackLru,
    release_cb: FontconfigOptReleaseHandleFn,
) {
    if lru.is_null() {
        return;
    }
    let mut boxed = Box::from_raw(lru);
    let handles = boxed.inner.drain_all();
    if let Some(cb) = release_cb {
        for h in handles {
            if h != 0 {
                cb(h);
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fallback_lru_find(
    lru: *mut FontconfigOptFallbackLru,
    key_ptr: *const u8,
    key_len: usize,
) -> usize {
    if lru.is_null() {
        return 0;
    }
    let key = if key_ptr.is_null() || key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key_ptr, key_len)
    };
    (*lru).inner.find(key).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fallback_lru_insert(
    lru: *mut FontconfigOptFallbackLru,
    key_ptr: *const u8,
    key_len: usize,
    handle: usize,
) -> usize {
    if lru.is_null() {
        return 0;
    }
    let key = if key_ptr.is_null() || key_len == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(key_ptr, key_len).to_vec()
    };
    (*lru).inner.insert(key, handle).unwrap_or(0)
}

// ============================================================================
// 4. Fuchsia FontMgr
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fuchsia_sk_to_slant(sk_slant: u8) -> u8 {
    sk_to_fuchsia_slant(sk_slant) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fuchsia_slant_to_sk(fu_slant: u8) -> u8 {
    let slant = match fu_slant {
        1 => FuchsiaSlant::Italic,
        2 => FuchsiaSlant::Oblique,
        _ => FuchsiaSlant::Upright,
    };
    fuchsia_to_sk_slant(slant)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_sk_to_width(
    sk_width: i32,
    out_width: *mut u8,
) -> bool {
    match sk_to_fuchsia_width(sk_width) {
        Some(w) => {
            if !out_width.is_null() {
                *out_width = w as u8;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fuchsia_width_to_sk(fu_width: u8) -> i32 {
    let w = match fu_width {
        1 => FuchsiaWidth::UltraCondensed,
        2 => FuchsiaWidth::ExtraCondensed,
        3 => FuchsiaWidth::Condensed,
        4 => FuchsiaWidth::SemiCondensed,
        6 => FuchsiaWidth::SemiExpanded,
        7 => FuchsiaWidth::Expanded,
        8 => FuchsiaWidth::ExtraExpanded,
        9 => FuchsiaWidth::UltraExpanded,
        _ => FuchsiaWidth::Normal,
    };
    fuchsia_to_sk_width(w)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_generic_family(
    name: *const c_char,
    out_family: *mut u8,
) -> bool {
    match get_generic_font_family_by_name(opt_cstr_to_str(name)) {
        Some(fam) => {
            if !out_family.is_null() {
                *out_family = fam as u8;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_plan_query(
    family_name: *const c_char,
    style: FontconfigOptFontStyle,
    character: i32,
    allow_fallback: bool,
    exact_style_match: bool,
) -> FontconfigOptFuchsiaQueryPlan {
    let plan = plan_fuchsia_query(
        opt_cstr_to_str(family_name),
        style.into(),
        character,
        allow_fallback,
        exact_style_match,
    );
    FontconfigOptFuchsiaQueryPlan {
        slant: plan.slant as u8,
        weight: plan.weight,
        has_width: plan.has_width,
        width: plan.width as u8,
        family_mode: plan.family_mode as u8,
        generic_family: plan.generic_family as u8,
        exact_family: plan.exact_family,
        exact_style: plan.exact_style,
        has_codepoint: plan.has_codepoint,
        codepoint: plan.codepoint,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_fuchsia_bufreg_create(
) -> *mut FontconfigOptFuchsiaBufferRegistry {
    Box::into_raw(Box::new(FontconfigOptFuchsiaBufferRegistry {
        inner: FuchsiaBufferRegistry::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_bufreg_destroy(
    reg: *mut FontconfigOptFuchsiaBufferRegistry,
) {
    if !reg.is_null() {
        drop(Box::from_raw(reg));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_bufreg_get(
    reg: *const FontconfigOptFuchsiaBufferRegistry,
    buffer_id: i32,
) -> usize {
    if reg.is_null() {
        return 0;
    }
    (*reg).inner.get(buffer_id).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_bufreg_insert(
    reg: *mut FontconfigOptFuchsiaBufferRegistry,
    buffer_id: i32,
    handle: usize,
) {
    if !reg.is_null() {
        (*reg).inner.insert(buffer_id, handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_bufreg_remove(
    reg: *mut FontconfigOptFuchsiaBufferRegistry,
    buffer_id: i32,
) -> usize {
    if reg.is_null() {
        return 0;
    }
    (*reg).inner.remove(buffer_id).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_fuchsia_bufreg_is_empty(
    reg: *const FontconfigOptFuchsiaBufferRegistry,
) -> bool {
    reg.is_null() || (*reg).inner.is_empty()
}

// ============================================================================
// 5. Optional Ganesh GL (GLX, Epoxy EGL, None)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_glx_should_query_proc(
    name: *const c_char,
) -> bool {
    opt_cstr_to_str(name).is_some_and(glx_should_query_proc)
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_glx_can_assemble(has_current_context: bool) -> bool {
    glx_can_assemble(has_current_context)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_epoxy_core_function_index(
    name: *const c_char,
) -> i32 {
    match opt_cstr_to_str(name).and_then(epoxy_core_function_index) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_gl_none_has_native_interface() -> bool {
    gl_none_has_native_interface()
}

// ============================================================================
// 6. Mozalloc memory policy
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_mozalloc_select_action(flags: u32) -> u32 {
    mozalloc_select_action(flags) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_mozalloc_good_size(
    requested: usize,
    reported_good_size: usize,
) -> usize {
    mozalloc_good_size(requested, reported_good_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_mozalloc_abort_message() -> *const c_char {
    b"Abort from sk_abort\0".as_ptr() as *const c_char
}

// ============================================================================
// 7. SFML AudioPlayer state machine
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_sfml_session_create() -> *mut FontconfigOptSfmlSession {
    Box::into_raw(Box::new(FontconfigOptSfmlSession {
        inner: SfmlAudioSession::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_sfml_session_destroy(
    sess: *mut FontconfigOptSfmlSession,
) {
    if !sess.is_null() {
        drop(Box::from_raw(sess));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontconfig_opt_sfml_is_valid_duration(duration_secs: f64) -> bool {
    SfmlAudioSession::is_valid_duration(duration_secs)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_sfml_set_state(
    sess: *mut FontconfigOptSfmlSession,
    state: u8,
) -> u8 {
    let st = SfmlAudioState::from_u8(state);
    if sess.is_null() {
        return st as u8;
    }
    (*sess).inner.set_state(st) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_sfml_prepare_set_time(
    sess: *mut FontconfigOptSfmlSession,
    seconds: f64,
) -> f32 {
    if sess.is_null() {
        return seconds as f32;
    }
    (*sess).inner.prepare_set_time(seconds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_sfml_set_rate(
    sess: *mut FontconfigOptSfmlSession,
    rate: f32,
) -> f32 {
    if sess.is_null() {
        return rate;
    }
    (*sess).inner.set_rate(rate)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontconfig_opt_sfml_set_volume(
    sess: *mut FontconfigOptSfmlSession,
    volume: f32,
) -> f32 {
    if sess.is_null() {
        return volume * 100.0;
    }
    (*sess).inner.set_volume(volume)
}
