//! C++/Rust FFI bindings for `skia-rs-fontmgr-linux` (`P6A.9`).
//!
//! Covers:
//! - `src/ports/SkFontMgr_custom.cpp`
//! - `src/ports/SkFontMgr_custom_directory.cpp`
//! - `src/ports/SkFontMgr_custom_embedded.cpp`
//! - `src/ports/SkFontMgr_custom_empty.cpp`
//! - `src/ports/SkFontMgr_android.cpp`
//! - `src/ports/SkFontMgr_android_parser.cpp` (invoking `libexpat` directly under `#[cfg(feature = "expat")]`)

use std::ffi::{c_char, c_void, CStr};
use std::path::Path;
use std::ptr;
use std::slice;

use skia_rs_fontmgr_linux::android::{
    format_fallback_name, resolve_android_face_style, resolve_android_variant,
    system_font_use_order, AndroidFaceMeta, AndroidFontIndex, AndroidSystemFontUse,
};
use skia_rs_fontmgr_linux::android_parser::{
    get_custom_font_families_with, get_system_font_families_with, FontFamily, FontFileInfo,
    FontFileStyle,
};
use skia_rs_fontmgr_linux::custom::{
    find_custom_family_index, pack_face_instance_index, pick_custom_default_family,
    scan_directory_fonts,
};
use skia_rs_fontmgr_linux::language::Language;
use skia_rs_fontmgr_linux::style::{match_style_css3, FontStyle};

// ============================================================================
// Shared #[repr(C)] types (all uniquely prefixed `FontMgrLinux*`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontMgrLinuxStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl From<FontMgrLinuxStyle> for FontStyle {
    #[inline]
    fn from(s: FontMgrLinuxStyle) -> Self {
        FontStyle::new(s.weight, s.width, s.slant)
    }
}

impl From<FontStyle> for FontMgrLinuxStyle {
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
pub struct FontMgrLinuxVariationCoord {
    pub axis: u32,
    pub value: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontMgrLinuxStrSlice {
    pub ptr: *const u8,
    pub len: usize,
}

impl FontMgrLinuxStrSlice {
    #[inline]
    fn empty() -> Self {
        Self {
            ptr: ptr::null(),
            len: 0,
        }
    }

    #[inline]
    fn from_str(s: &str) -> Self {
        Self {
            ptr: s.as_ptr(),
            len: s.len(),
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FontMgrLinuxSystemFontOrder {
    pub load_custom_before: bool,
    pub load_system: bool,
    pub load_custom_after: bool,
}

/// Callback used by `skia_rs_fontmgr_linux_android_index_match_character` to test whether
/// `face_id` maps `ch` to a non-zero glyph.
pub type FontMgrLinuxHasGlyphFn =
    unsafe extern "C" fn(ctx: *mut c_void, face_id: u32, ch: u32) -> bool;

/// Opaque list of UTF-8 strings returned from directory scanning.
pub struct FontMgrLinuxStringList {
    items: Vec<String>,
}

/// Opaque parsed Android font family list.
pub struct FontMgrLinuxParsedFamilies {
    families: Vec<FontFamily>,
}

/// Opaque Android font manager index.
pub struct FontMgrLinuxAndroidIndex {
    index: AndroidFontIndex,
}

#[inline]
unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        std::str::from_utf8(slice::from_raw_parts(ptr, len)).unwrap_or("")
    }
}

#[inline]
unsafe fn opt_cstr_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        None
    } else {
        CStr::from_ptr(ptr).to_str().ok()
    }
}

// ============================================================================
// Direct libexpat ABI for Android XML parsing (`SkFontMgr_android_parser.cpp`)
// ============================================================================

#[cfg(feature = "expat")]
mod expat_sys {
    use std::borrow::Cow;
    use std::ffi::{c_char, c_int, c_void, CStr};
    use std::fs::File;
    use std::io::Read;
    use std::ptr;
    use std::slice;

    use skia_rs_fontmgr_linux::android_parser::{AndroidXmlParserState, FontFamily};

    #[repr(C)]
    pub struct XmlParserStruct {
        _private: [u8; 0],
    }
    pub type XmlParser = *mut XmlParserStruct;
    pub type XmlBool = u8;
    pub const XML_FALSE: XmlBool = 0;
    pub const XML_STATUS_ERROR: c_int = 0;

    pub type XmlStartElementHandler =
        unsafe extern "C" fn(user_data: *mut c_void, name: *const c_char, atts: *const *const c_char);
    pub type XmlEndElementHandler =
        unsafe extern "C" fn(user_data: *mut c_void, name: *const c_char);
    pub type XmlCharacterDataHandler =
        unsafe extern "C" fn(user_data: *mut c_void, s: *const c_char, len: c_int);
    pub type XmlEntityDeclHandler = unsafe extern "C" fn(
        user_data: *mut c_void,
        entity_name: *const c_char,
        is_parameter_entity: c_int,
        value: *const c_char,
        value_length: c_int,
        base: *const c_char,
        system_id: *const c_char,
        public_id: *const c_char,
        notation_name: *const c_char,
    );

    extern "C" {
        fn XML_ParserCreate(encoding: *const c_char) -> XmlParser;
        fn XML_ParserFree(parser: XmlParser);
        fn XML_SetUserData(parser: XmlParser, user_data: *mut c_void);
        fn XML_SetElementHandler(
            parser: XmlParser,
            start: Option<XmlStartElementHandler>,
            end: Option<XmlEndElementHandler>,
        );
        fn XML_SetCharacterDataHandler(
            parser: XmlParser,
            handler: Option<XmlCharacterDataHandler>,
        );
        fn XML_SetEntityDeclHandler(parser: XmlParser, handler: Option<XmlEntityDeclHandler>);
        fn XML_GetBuffer(parser: XmlParser, len: c_int) -> *mut c_void;
        fn XML_ParseBuffer(parser: XmlParser, len: c_int, is_final: c_int) -> c_int;
        fn XML_StopParser(parser: XmlParser, resumable: XmlBool) -> c_int;
    }

    struct ParserGuard(XmlParser);
    impl Drop for ParserGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { XML_ParserFree(self.0) };
            }
        }
    }

    struct ExpatParseCtx<'a> {
        parser: XmlParser,
        state: AndroidXmlParserState<'a>,
    }

    unsafe extern "C" fn start_element_cb(
        data: *mut c_void,
        tag: *const c_char,
        atts: *const *const c_char,
    ) {
        if data.is_null() || tag.is_null() {
            return;
        }
        let ctx = &mut *(data as *mut ExpatParseCtx<'_>);
        let tag_cow = CStr::from_ptr(tag).to_string_lossy();

        let mut owned_attrs: Vec<(Cow<'_, str>, Cow<'_, str>)> = Vec::new();
        if !atts.is_null() {
            let mut i = 0usize;
            while !(*atts.add(i)).is_null() && !(*atts.add(i + 1)).is_null() {
                let k = CStr::from_ptr(*atts.add(i)).to_string_lossy();
                let v = CStr::from_ptr(*atts.add(i + 1)).to_string_lossy();
                owned_attrs.push((k, v));
                i += 2;
            }
        }
        let attr_refs: Vec<(&str, &str)> = owned_attrs
            .iter()
            .map(|(k, v)| (k.as_ref(), v.as_ref()))
            .collect();
        ctx.state.start_element(tag_cow.as_ref(), &attr_refs);
    }

    unsafe extern "C" fn end_element_cb(data: *mut c_void, tag: *const c_char) {
        if data.is_null() {
            return;
        }
        let ctx = &mut *(data as *mut ExpatParseCtx<'_>);
        let tag_cow = if tag.is_null() {
            Cow::Borrowed("")
        } else {
            CStr::from_ptr(tag).to_string_lossy()
        };
        ctx.state.end_element(tag_cow.as_ref());
    }

    unsafe extern "C" fn char_data_cb(data: *mut c_void, s: *const c_char, len: c_int) {
        if data.is_null() || s.is_null() || len <= 0 {
            return;
        }
        let ctx = &mut *(data as *mut ExpatParseCtx<'_>);
        let bytes = slice::from_raw_parts(s as *const u8, len as usize);
        let text = String::from_utf8_lossy(bytes);
        ctx.state.characters(text.as_ref());
    }

    unsafe extern "C" fn entity_decl_cb(
        data: *mut c_void,
        _entity_name: *const c_char,
        _is_parameter_entity: c_int,
        _value: *const c_char,
        _value_length: c_int,
        _base: *const c_char,
        _system_id: *const c_char,
        _public_id: *const c_char,
        _notation_name: *const c_char,
    ) {
        if data.is_null() {
            return;
        }
        let ctx = &mut *(data as *mut ExpatParseCtx<'_>);
        // Inhibit internal entity expansion (CVE-2013-0340).
        XML_StopParser(ctx.parser, XML_FALSE);
    }

    pub fn parse_config_file(
        filename: &str,
        base_path: &str,
        is_fallback: bool,
        families: &mut Vec<FontFamily>,
    ) -> i32 {
        let Ok(mut file) = File::open(filename) else {
            return -1;
        };

        unsafe {
            let parser = XML_ParserCreate(ptr::null());
            if parser.is_null() {
                return -1;
            }
            let _guard = ParserGuard(parser);

            let mut ctx = ExpatParseCtx {
                parser,
                state: AndroidXmlParserState::new(families, base_path, is_fallback),
            };
            XML_SetUserData(parser, (&mut ctx as *mut ExpatParseCtx<'_>) as *mut c_void);
            XML_SetEntityDeclHandler(parser, Some(entity_decl_cb));
            XML_SetElementHandler(parser, Some(start_element_cb), Some(end_element_cb));
            XML_SetCharacterDataHandler(parser, Some(char_data_cb));

            const BUF_SIZE: usize = 512;
            loop {
                let buf = XML_GetBuffer(parser, BUF_SIZE as c_int);
                if buf.is_null() {
                    return -1;
                }
                let dst = slice::from_raw_parts_mut(buf as *mut u8, BUF_SIZE);
                let Ok(read_len) = file.read(dst) else {
                    return -1;
                };
                let done = read_len == 0;
                let status = XML_ParseBuffer(parser, read_len as c_int, i32::from(done));
                if status == XML_STATUS_ERROR {
                    return -1;
                }
                if done {
                    break;
                }
            }
            ctx.state.version()
        }
    }
}

fn parse_config_file_impl(
    filename: &str,
    base_path: &str,
    is_fallback: bool,
    families: &mut Vec<FontFamily>,
) -> i32 {
    #[cfg(feature = "expat")]
    {
        expat_sys::parse_config_file(filename, base_path, is_fallback, families)
    }
    #[cfg(not(feature = "expat"))]
    {
        let _ = (filename, base_path, is_fallback, families);
        -1
    }
}

// ============================================================================
// CSS3 Style Matching & Custom FontMgr FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_match_style_css3(
    pattern: FontMgrLinuxStyle,
    candidates: *const FontMgrLinuxStyle,
    count: usize,
) -> i32 {
    if candidates.is_null() || count == 0 {
        return -1;
    }
    let slice = slice::from_raw_parts(candidates, count);
    let pat = FontStyle::from(pattern);
    if count <= 16 {
        let mut stack_styles = [FontStyle::normal(); 16];
        for (dst, &src) in stack_styles[..count].iter_mut().zip(slice.iter()) {
            *dst = FontStyle::from(src);
        }
        match_style_css3(pat, &stack_styles[..count]).map_or(-1, |idx| idx as i32)
    } else {
        let styles: Vec<FontStyle> = slice.iter().copied().map(FontStyle::from).collect();
        match_style_css3(pat, &styles).map_or(-1, |idx| idx as i32)
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontmgr_linux_pack_face_instance(
    face_index: i32,
    instance_index: i32,
) -> i32 {
    pack_face_instance_index(face_index, instance_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_scan_directory(
    dir_path: *const c_char,
) -> *mut FontMgrLinuxStringList {
    let Some(dir) = opt_cstr_to_str(dir_path) else {
        return Box::into_raw(Box::new(FontMgrLinuxStringList { items: Vec::new() }));
    };
    let items: Vec<String> = scan_directory_fonts(Path::new(dir))
        .into_iter()
        .filter_map(|p| p.into_os_string().into_string().ok())
        .collect();
    Box::into_raw(Box::new(FontMgrLinuxStringList { items }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_string_list_count(
    list: *const FontMgrLinuxStringList,
) -> usize {
    if list.is_null() {
        0
    } else {
        (&*list).items.len()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_string_list_get(
    list: *const FontMgrLinuxStringList,
    index: usize,
) -> FontMgrLinuxStrSlice {
    if list.is_null() {
        return FontMgrLinuxStrSlice::empty();
    }
    (&*list)
        .items
        .get(index)
        .map_or_else(FontMgrLinuxStrSlice::empty, |s| FontMgrLinuxStrSlice::from_str(s))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_string_list_destroy(
    list: *mut FontMgrLinuxStringList,
) {
    if !list.is_null() {
        drop(Box::from_raw(list));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_find_custom_family(
    names: *const FontMgrLinuxStrSlice,
    count: usize,
    query: *const c_char,
) -> i32 {
    if names.is_null() || count == 0 {
        return -1;
    }
    let raw = slice::from_raw_parts(names, count);
    let q = if query.is_null() {
        None
    } else {
        Some(CStr::from_ptr(query).to_str().unwrap_or(""))
    };
    if count <= 32 {
        let mut stack_strs = [""; 32];
        for (dst, s) in stack_strs[..count].iter_mut().zip(raw.iter()) {
            *dst = str_from_raw(s.ptr, s.len);
        }
        find_custom_family_index(&stack_strs[..count], q).map_or(-1, |idx| idx as i32)
    } else {
        let strs: Vec<&str> = raw.iter().map(|s| str_from_raw(s.ptr, s.len)).collect();
        find_custom_family_index(&strs, q).map_or(-1, |idx| idx as i32)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_pick_custom_default_family(
    names: *const FontMgrLinuxStrSlice,
    style_counts: *const usize,
    count: usize,
) -> i32 {
    if names.is_null() || style_counts.is_null() || count == 0 {
        return -1;
    }
    let raw_names = slice::from_raw_parts(names, count);
    let counts = slice::from_raw_parts(style_counts, count);
    let strs: Vec<&str> = raw_names
        .iter()
        .map(|s| str_from_raw(s.ptr, s.len))
        .collect();
    pick_custom_default_family(&strs, counts).map_or(-1, |idx| idx as i32)
}

// ============================================================================
// BCP-47 Language FFI (`SkLanguage::getParent`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_language_parent_len(
    tag: *const u8,
    len: usize,
) -> usize {
    let s = str_from_raw(tag, len);
    Language::parent_tag(s).len()
}

// ============================================================================
// Android XML Parser FFI (`SkFontMgr_Android_Parser`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_parse_system(
) -> *mut FontMgrLinuxParsedFamilies {
    let android_root = std::env::var("ANDROID_ROOT").ok();
    let mut families = Vec::new();
    get_system_font_families_with(
        &mut families,
        android_root.as_deref(),
        &mut parse_config_file_impl,
    );
    Box::into_raw(Box::new(FontMgrLinuxParsedFamilies { families }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_parse_custom(
    base_path: *const u8,
    base_path_len: usize,
    fonts_xml: *const c_char,
    fallback_fonts_xml: *const c_char,
    lang_fallback_dir: *const c_char,
) -> *mut FontMgrLinuxParsedFamilies {
    let base = str_from_raw(base_path, base_path_len);
    let mut families = Vec::new();
    get_custom_font_families_with(
        &mut families,
        base,
        opt_cstr_to_str(fonts_xml),
        opt_cstr_to_str(fallback_fonts_xml),
        opt_cstr_to_str(lang_fallback_dir),
        &mut parse_config_file_impl,
    );
    Box::into_raw(Box::new(FontMgrLinuxParsedFamilies { families }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_families_destroy(
    parsed: *mut FontMgrLinuxParsedFamilies,
) {
    if !parsed.is_null() {
        drop(Box::from_raw(parsed));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_families_count(
    parsed: *const FontMgrLinuxParsedFamilies,
) -> usize {
    if parsed.is_null() {
        0
    } else {
        (&*parsed).families.len()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_base_path(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> FontMgrLinuxStrSlice {
    if parsed.is_null() {
        return FontMgrLinuxStrSlice::empty();
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .map_or_else(FontMgrLinuxStrSlice::empty, |f| {
            FontMgrLinuxStrSlice::from_str(&f.base_path)
        })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_is_fallback(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> bool {
    if parsed.is_null() {
        return false;
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .is_some_and(|f| f.is_fallback_font)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_variant(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> u32 {
    if parsed.is_null() {
        return 0;
    }
    (&*parsed).families.get(fam_idx).map_or(0, |f| f.variant)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_order(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> i32 {
    if parsed.is_null() {
        return -1;
    }
    (&*parsed).families.get(fam_idx).map_or(-1, |f| f.order)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_fallback_for(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> FontMgrLinuxStrSlice {
    if parsed.is_null() {
        return FontMgrLinuxStrSlice::empty();
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .map_or_else(FontMgrLinuxStrSlice::empty, |f| {
            FontMgrLinuxStrSlice::from_str(&f.fallback_for)
        })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_name_count(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> usize {
    if parsed.is_null() {
        return 0;
    }
    (&*parsed).families.get(fam_idx).map_or(0, |f| f.names.len())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_name(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    name_idx: usize,
) -> FontMgrLinuxStrSlice {
    if parsed.is_null() {
        return FontMgrLinuxStrSlice::empty();
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.names.get(name_idx))
        .map_or_else(FontMgrLinuxStrSlice::empty, |s| {
            FontMgrLinuxStrSlice::from_str(s)
        })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_lang_count(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> usize {
    if parsed.is_null() {
        return 0;
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .map_or(0, |f| f.languages.len())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_lang(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    lang_idx: usize,
) -> FontMgrLinuxStrSlice {
    if parsed.is_null() {
        return FontMgrLinuxStrSlice::empty();
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.languages.get(lang_idx))
        .map_or_else(FontMgrLinuxStrSlice::empty, |l| {
            FontMgrLinuxStrSlice::from_str(l.tag())
        })
}

unsafe fn write_font_info(
    info: &FontFileInfo,
    out_file_name: *mut FontMgrLinuxStrSlice,
    out_index: *mut i32,
    out_weight: *mut i32,
    out_style: *mut u8,
    out_var_count: *mut usize,
) {
    if !out_file_name.is_null() {
        *out_file_name = FontMgrLinuxStrSlice::from_str(&info.file_name);
    }
    if !out_index.is_null() {
        *out_index = info.index;
    }
    if !out_weight.is_null() {
        *out_weight = info.weight;
    }
    if !out_style.is_null() {
        *out_style = info.style as u8;
    }
    if !out_var_count.is_null() {
        *out_var_count = info.variation_design_position.len();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_font_count(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> usize {
    if parsed.is_null() {
        return 0;
    }
    (&*parsed).families.get(fam_idx).map_or(0, |f| f.fonts.len())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_font_info(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    font_idx: usize,
    out_file_name: *mut FontMgrLinuxStrSlice,
    out_index: *mut i32,
    out_weight: *mut i32,
    out_style: *mut u8,
    out_var_count: *mut usize,
) -> bool {
    if parsed.is_null() {
        return false;
    }
    let Some(info) = (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.fonts.get(font_idx))
    else {
        return false;
    };
    write_font_info(
        info,
        out_file_name,
        out_index,
        out_weight,
        out_style,
        out_var_count,
    );
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_font_var(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    font_idx: usize,
    var_idx: usize,
    out_coord: *mut FontMgrLinuxVariationCoord,
) -> bool {
    if parsed.is_null() || out_coord.is_null() {
        return false;
    }
    let Some(coord) = (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.fonts.get(font_idx))
        .and_then(|fi| fi.variation_design_position.get(var_idx))
    else {
        return false;
    };
    *out_coord = FontMgrLinuxVariationCoord {
        axis: coord.axis,
        value: coord.value,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_sub_fallback_count(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
) -> usize {
    if parsed.is_null() {
        return 0;
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .map_or(0, |f| f.fallback_families.len())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_sub_fallback_key(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    sub_idx: usize,
) -> FontMgrLinuxStrSlice {
    if parsed.is_null() {
        return FontMgrLinuxStrSlice::empty();
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.fallback_families.get(sub_idx))
        .map_or_else(FontMgrLinuxStrSlice::empty, |(k, _)| {
            FontMgrLinuxStrSlice::from_str(k)
        })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_sub_fallback_font_count(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    sub_idx: usize,
) -> usize {
    if parsed.is_null() {
        return 0;
    }
    (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.fallback_families.get(sub_idx))
        .map_or(0, |(_, fb)| fb.fonts.len())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_sub_fallback_font_info(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    sub_idx: usize,
    font_idx: usize,
    out_file_name: *mut FontMgrLinuxStrSlice,
    out_index: *mut i32,
    out_weight: *mut i32,
    out_style: *mut u8,
    out_var_count: *mut usize,
) -> bool {
    if parsed.is_null() {
        return false;
    }
    let Some(info) = (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.fallback_families.get(sub_idx))
        .and_then(|(_, fb)| fb.fonts.get(font_idx))
    else {
        return false;
    };
    write_font_info(
        info,
        out_file_name,
        out_index,
        out_weight,
        out_style,
        out_var_count,
    );
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_parsed_family_sub_fallback_font_var(
    parsed: *const FontMgrLinuxParsedFamilies,
    fam_idx: usize,
    sub_idx: usize,
    font_idx: usize,
    var_idx: usize,
    out_coord: *mut FontMgrLinuxVariationCoord,
) -> bool {
    if parsed.is_null() || out_coord.is_null() {
        return false;
    }
    let Some(coord) = (&*parsed)
        .families
        .get(fam_idx)
        .and_then(|f| f.fallback_families.get(sub_idx))
        .and_then(|(_, fb)| fb.fonts.get(font_idx))
        .and_then(|fi| fi.variation_design_position.get(var_idx))
    else {
        return false;
    };
    *out_coord = FontMgrLinuxVariationCoord {
        axis: coord.axis,
        value: coord.value,
    };
    true
}

// ============================================================================
// Android FontMgr Index & 5-tier Fallback Character Matcher FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_fontmgr_linux_android_system_font_use_order(
    has_custom: bool,
    system_font_use: i32,
) -> FontMgrLinuxSystemFontOrder {
    let opt = if has_custom {
        AndroidSystemFontUse::from_i32(system_font_use)
    } else {
        None
    };
    let (load_custom_before, load_system, load_custom_after) = system_font_use_order(opt);
    FontMgrLinuxSystemFontOrder {
        load_custom_before,
        load_system,
        load_custom_after,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_fontmgr_linux_android_resolve_style(
    proxy_style: FontMgrLinuxStyle,
    file_weight: i32,
    file_style: u8,
) -> FontMgrLinuxStyle {
    resolve_android_face_style(
        FontStyle::from(proxy_style),
        file_weight,
        FontFileStyle::from_u8(file_style),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_fontmgr_linux_android_resolve_variant(variant: u32) -> u32 {
    resolve_android_variant(variant)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_format_fallback_name(
    family_index: i32,
    out_buf: *mut u8,
    buf_cap: usize,
) -> usize {
    let s = format_fallback_name(family_index);
    let bytes = s.as_bytes();
    if !out_buf.is_null() && buf_cap > 0 {
        let n = bytes.len().min(buf_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
        return n;
    }
    bytes.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_fontmgr_linux_android_index_create() -> *mut FontMgrLinuxAndroidIndex {
    Box::into_raw(Box::new(FontMgrLinuxAndroidIndex {
        index: AndroidFontIndex::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_destroy(
    idx: *mut FontMgrLinuxAndroidIndex,
) {
    if !idx.is_null() {
        drop(Box::from_raw(idx));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_begin_style_set(
    idx: *mut FontMgrLinuxAndroidIndex,
    fallback_for: *const u8,
    fallback_for_len: usize,
) -> usize {
    if idx.is_null() {
        return 0;
    }
    let fb = str_from_raw(fallback_for, fallback_for_len);
    (&mut *idx).index.begin_style_set(fb)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_add_face(
    idx: *mut FontMgrLinuxAndroidIndex,
    style_set_idx: usize,
    face_id: u32,
    style: FontMgrLinuxStyle,
    variant: u32,
    langs: *const FontMgrLinuxStrSlice,
    lang_count: usize,
) {
    if idx.is_null() {
        return;
    }
    let mut languages = Vec::with_capacity(lang_count);
    if !langs.is_null() && lang_count > 0 {
        let raw = slice::from_raw_parts(langs, lang_count);
        for s in raw {
            languages.push(Language::new(str_from_raw(s.ptr, s.len)));
        }
    }
    (&mut *idx).index.add_face(
        style_set_idx,
        AndroidFaceMeta {
            face_id,
            style: FontStyle::from(style),
            languages,
            variant,
        },
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_register_family(
    idx: *mut FontMgrLinuxAndroidIndex,
    style_set_idx: usize,
    names: *const FontMgrLinuxStrSlice,
    name_count: usize,
    is_fallback: bool,
    family_index: i32,
) {
    if idx.is_null() {
        return;
    }
    let mut name_vec = Vec::with_capacity(name_count);
    if !names.is_null() && name_count > 0 {
        let raw = slice::from_raw_parts(names, name_count);
        for s in raw {
            name_vec.push(str_from_raw(s.ptr, s.len).to_string());
        }
    }
    (&mut *idx)
        .index
        .register_family(style_set_idx, &name_vec, is_fallback, family_index);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_finalize_default(
    idx: *mut FontMgrLinuxAndroidIndex,
) {
    if !idx.is_null() {
        (&mut *idx).index.finalize_default_style_set();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_count_families(
    idx: *const FontMgrLinuxAndroidIndex,
) -> usize {
    if idx.is_null() {
        0
    } else {
        (&*idx).index.count_families()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_family_name(
    idx: *const FontMgrLinuxAndroidIndex,
    index: usize,
) -> FontMgrLinuxStrSlice {
    if idx.is_null() {
        return FontMgrLinuxStrSlice::empty();
    }
    (&*idx)
        .index
        .family_name(index)
        .map_or_else(FontMgrLinuxStrSlice::empty, FontMgrLinuxStrSlice::from_str)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_create_style_set(
    idx: *const FontMgrLinuxAndroidIndex,
    index: usize,
) -> i32 {
    if idx.is_null() {
        return -1;
    }
    (&*idx)
        .index
        .style_set_index(index)
        .map_or(-1, |s| s as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_match_family(
    idx: *const FontMgrLinuxAndroidIndex,
    family_name: *const c_char,
) -> i32 {
    if idx.is_null() {
        return -1;
    }
    let Some(name) = opt_cstr_to_str(family_name) else {
        return -1;
    };
    (&*idx).index.match_family(name).map_or(-1, |s| s as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_match_style(
    idx: *const FontMgrLinuxAndroidIndex,
    style_set_idx: usize,
    pattern: FontMgrLinuxStyle,
) -> i32 {
    if idx.is_null() {
        return -1;
    }
    (&*idx)
        .index
        .match_style(style_set_idx, FontStyle::from(pattern))
        .map_or(-1, |id| id as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_default_style_set(
    idx: *const FontMgrLinuxAndroidIndex,
) -> i32 {
    if idx.is_null() {
        return -1;
    }
    (&*idx)
        .index
        .default_style_set()
        .map_or(-1, |s| s as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_fontmgr_linux_android_index_match_character(
    idx: *const FontMgrLinuxAndroidIndex,
    family_name: *const c_char,
    style: FontMgrLinuxStyle,
    bcp47: *const *const c_char,
    bcp47_count: i32,
    character: u32,
    has_glyph: Option<FontMgrLinuxHasGlyphFn>,
    has_glyph_ctx: *mut c_void,
) -> i32 {
    if idx.is_null() {
        return -1;
    }
    let Some(cb) = has_glyph else {
        return -1;
    };
    let fam_opt = opt_cstr_to_str(family_name);
    let mut tags: Vec<&str> = Vec::new();
    if !bcp47.is_null() && bcp47_count > 0 {
        let raw = slice::from_raw_parts(bcp47, bcp47_count as usize);
        tags.reserve(raw.len());
        for &p in raw {
            tags.push(opt_cstr_to_str(p).unwrap_or(""));
        }
    }
    (&*idx)
        .index
        .match_family_style_character(
            fam_opt,
            FontStyle::from(style),
            &tags,
            character,
            |face_id, ch| cb(has_glyph_ctx, face_id, ch),
        )
        .map_or(-1, |id| id as i32)
}
