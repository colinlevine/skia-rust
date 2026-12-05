//! C++/Rust FFI bindings for `skia-rs-xml-json` (`P5.3`: `src/xml/` + `modules/jsonreader/`).

use std::ffi::{c_char, CStr};
use std::ptr;
use std::slice;

use skia_rs_xml_json::{
    dom::{XmlDom, XmlDomBuilder},
    json::{self, JsonDom, JsonNode, JsonWriter},
    xml_parser::{self, XmlErrorCode, XmlParserState},
    xml_writer,
};

// ============================================================================
// Owned byte buffer helper
// ============================================================================

#[repr(C)]
pub struct SkiaRsXmlJsonBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsXmlJsonBytes {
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
pub unsafe extern "C" fn skia_rs_xml_json_free_bytes(buf: SkiaRsXmlJsonBytes) {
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

#[inline]
unsafe fn cstr_bytes<'a>(ptr: *const c_char) -> Option<&'a [u8]> {
    if ptr.is_null() {
        None
    } else {
        Some(CStr::from_ptr(ptr).to_bytes())
    }
}

// ============================================================================
// SkXMLParser & SkXMLParserError (`src/xml/SkXMLParser.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_error_format(
    code: i32,
    noun: *const u8,
    noun_len: usize,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let formatted =
        xml_parser::format_error_string(XmlErrorCode::from_i32(code), slice_from_raw(noun, noun_len));
    *out = SkiaRsXmlJsonBytes::from_vec(formatted);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_hash_salt_16(time_bits: u64, out16: *mut u8) {
    if out16.is_null() {
        return;
    }
    let salt = xml_parser::generate_hash_salt_16(time_bits);
    slice::from_raw_parts_mut(out16, 16).copy_from_slice(&salt);
}

#[no_mangle]
pub extern "C" fn skia_rs_xml_hash_salt_u32(time_bits: u64) -> u32 {
    xml_parser::generate_hash_salt_u32(time_bits)
}

pub struct SkiaRsXmlParserState {
    inner: XmlParserState,
}

#[no_mangle]
pub extern "C" fn skia_rs_xml_parser_state_new() -> *mut SkiaRsXmlParserState {
    Box::into_raw(Box::new(SkiaRsXmlParserState {
        inner: XmlParserState::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parser_state_destroy(state: *mut SkiaRsXmlParserState) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parser_state_append_text(
    state: *mut SkiaRsXmlParserState,
    data: *const u8,
    len: usize,
) {
    if state.is_null() {
        return;
    }
    (*state).inner.append_text(slice_from_raw(data, len));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parser_state_has_text(
    state: *const SkiaRsXmlParserState,
) -> bool {
    !state.is_null() && (*state).inner.has_buffered_text()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parser_state_text_ptr(
    state: *const SkiaRsXmlParserState,
    out_len: *mut usize,
) -> *const u8 {
    if state.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let text = (*state).inner.buffered_text();
    if !out_len.is_null() {
        *out_len = text.len();
    }
    text.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parser_state_clear_text(state: *mut SkiaRsXmlParserState) {
    if !state.is_null() {
        (*state).inner.clear_text();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parser_state_on_entity_decl(
    state: *mut SkiaRsXmlParserState,
) -> bool {
    if state.is_null() {
        return true;
    }
    (*state).inner.on_entity_decl()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parser_state_record_error(
    state: *mut SkiaRsXmlParserState,
    native_code: i32,
    line: i32,
    column: i32,
) {
    if !state.is_null() {
        (*state).inner.record_native_error(native_code, line, column);
    }
}

// ============================================================================
// SkDOM (`src/xml/SkDOM.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsDomAttr {
    pub name: *const c_char,
    pub value: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsDomNode {
    pub dom: *const SkiaRsXmlDom,
    pub index: u32,
}

pub struct SkiaRsXmlDom {
    dom: XmlDom,
    c_attrs: Box<[SkiaRsDomAttr]>,
    c_nodes: Box<[SkiaRsDomNode]>,
}

pub struct SkiaRsXmlDomBuilder {
    inner: XmlDomBuilder,
}

#[no_mangle]
pub extern "C" fn skia_rs_xml_dom_builder_new() -> *mut SkiaRsXmlDomBuilder {
    Box::into_raw(Box::new(SkiaRsXmlDomBuilder {
        inner: XmlDomBuilder::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_builder_destroy(b: *mut SkiaRsXmlDomBuilder) {
    if !b.is_null() {
        drop(Box::from_raw(b));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_builder_start_element(
    b: *mut SkiaRsXmlDomBuilder,
    elem: *const u8,
    elem_len: usize,
    attr_names: *const *const u8,
    attr_name_lens: *const usize,
    attr_vals: *const *const u8,
    attr_val_lens: *const usize,
    attr_count: usize,
) {
    if b.is_null() {
        return;
    }
    let elem_bytes = slice_from_raw(elem, elem_len);
    let mut attrs: Vec<(&[u8], &[u8])> = Vec::with_capacity(attr_count);
    if attr_count > 0
        && !attr_names.is_null()
        && !attr_name_lens.is_null()
        && !attr_vals.is_null()
        && !attr_val_lens.is_null()
    {
        let names = slice::from_raw_parts(attr_names, attr_count);
        let name_lens = slice::from_raw_parts(attr_name_lens, attr_count);
        let vals = slice::from_raw_parts(attr_vals, attr_count);
        let val_lens = slice::from_raw_parts(attr_val_lens, attr_count);
        for i in 0..attr_count {
            attrs.push((
                slice_from_raw(names[i], name_lens[i]),
                slice_from_raw(vals[i], val_lens[i]),
            ));
        }
    }
    (*b).inner.start_element(elem_bytes, &attrs);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_builder_end_element(b: *mut SkiaRsXmlDomBuilder) {
    if !b.is_null() {
        (*b).inner.end_element();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_builder_on_text(
    b: *mut SkiaRsXmlDomBuilder,
    text: *const u8,
    text_len: usize,
) {
    if b.is_null() {
        return;
    }
    (*b).inner.on_text(slice_from_raw(text, text_len));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_builder_finish(
    b: *mut SkiaRsXmlDomBuilder,
) -> *mut SkiaRsXmlDom {
    if b.is_null() {
        return ptr::null_mut();
    }
    let builder = Box::from_raw(b);
    let dom = builder.inner.finish();

    let mut boxed = Box::new(SkiaRsXmlDom {
        dom,
        c_attrs: Box::new([]),
        c_nodes: Box::new([]),
    });

    let dom_ptr: *const SkiaRsXmlDom = &*boxed;
    let str_base = boxed.dom.strings().as_ptr();

    let mut c_attrs = Vec::with_capacity(boxed.dom.attrs().len());
    for a in boxed.dom.attrs() {
        c_attrs.push(SkiaRsDomAttr {
            name: str_base.add(a.name_offset) as *const c_char,
            value: str_base.add(a.value_offset) as *const c_char,
        });
    }

    let node_count = boxed.dom.node_count();
    let mut c_nodes = Vec::with_capacity(node_count);
    for i in 0..node_count {
        c_nodes.push(SkiaRsDomNode {
            dom: dom_ptr,
            index: i as u32,
        });
    }

    boxed.c_attrs = c_attrs.into_boxed_slice();
    boxed.c_nodes = c_nodes.into_boxed_slice();

    Box::into_raw(boxed)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_destroy(dom: *mut SkiaRsXmlDom) {
    if !dom.is_null() {
        drop(Box::from_raw(dom));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_get_root(dom: *const SkiaRsXmlDom) -> *const SkiaRsDomNode {
    if dom.is_null() {
        return ptr::null();
    }
    let d = &*dom;
    match d.dom.root() {
        Some(idx) => &d.c_nodes[idx as usize] as *const SkiaRsDomNode,
        None => ptr::null(),
    }
}

#[inline]
unsafe fn deref_node<'a>(node: *const SkiaRsDomNode) -> Option<(&'a SkiaRsXmlDom, u32)> {
    if node.is_null() {
        return None;
    }
    let n = &*node;
    if n.dom.is_null() {
        return None;
    }
    Some((&*n.dom, n.index))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_node_type(node: *const SkiaRsDomNode) -> u8 {
    let Some((d, idx)) = deref_node(node) else {
        return 0;
    };
    d.dom.get_type(idx).map(|t| t as u8).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_node_name(node: *const SkiaRsDomNode) -> *const c_char {
    let Some((d, idx)) = deref_node(node) else {
        return ptr::null();
    };
    match d.dom.get_name_offset(idx) {
        Some(off) => d.dom.strings().as_ptr().add(off) as *const c_char,
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_first_child(
    node: *const SkiaRsDomNode,
    elem: *const c_char,
) -> *const SkiaRsDomNode {
    let Some((d, idx)) = deref_node(node) else {
        return ptr::null();
    };
    match d.dom.get_first_child(idx, cstr_bytes(elem)) {
        Some(c) => &d.c_nodes[c as usize] as *const SkiaRsDomNode,
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_next_sibling(
    node: *const SkiaRsDomNode,
    elem: *const c_char,
) -> *const SkiaRsDomNode {
    let Some((d, idx)) = deref_node(node) else {
        return ptr::null();
    };
    match d.dom.get_next_sibling(idx, cstr_bytes(elem)) {
        Some(s) => &d.c_nodes[s as usize] as *const SkiaRsDomNode,
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_attr(
    node: *const SkiaRsDomNode,
    attr_name: *const c_char,
) -> *const c_char {
    let Some((d, idx)) = deref_node(node) else {
        return ptr::null();
    };
    let Some(name) = cstr_bytes(attr_name) else {
        return ptr::null();
    };
    match d.dom.find_attr_with_offset(idx, name) {
        Some((_, off)) => d.dom.strings().as_ptr().add(off) as *const c_char,
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_attr_range(
    node: *const SkiaRsDomNode,
    out_begin: *mut *const SkiaRsDomAttr,
    out_end: *mut *const SkiaRsDomAttr,
) {
    let (begin, end) = match deref_node(node) {
        Some((d, idx)) => match d.dom.node(idx) {
            Some(n) if n.attr_count > 0 => {
                let start = n.attr_start as usize;
                let count = n.attr_count as usize;
                let base = d.c_attrs.as_ptr().add(start);
                (base, base.add(count))
            }
            _ => (ptr::null(), ptr::null()),
        },
        None => (ptr::null(), ptr::null()),
    };
    if !out_begin.is_null() {
        *out_begin = begin;
    }
    if !out_end.is_null() {
        *out_end = end;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_first_attr(
    node: *const SkiaRsDomNode,
) -> *const SkiaRsDomAttr {
    let Some((d, idx)) = deref_node(node) else {
        return ptr::null();
    };
    match d.dom.node(idx) {
        Some(n) if n.attr_count > 0 => d.c_attrs.as_ptr().add(n.attr_start as usize),
        _ => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_next_attr(
    node: *const SkiaRsDomNode,
    attr: *const SkiaRsDomAttr,
) -> *const SkiaRsDomAttr {
    if attr.is_null() {
        return ptr::null();
    }
    let Some((d, idx)) = deref_node(node) else {
        return ptr::null();
    };
    let Some(n) = d.dom.node(idx) else {
        return ptr::null();
    };
    if n.attr_count == 0 {
        return ptr::null();
    }
    let base = d.c_attrs.as_ptr().add(n.attr_start as usize);
    let offset = attr.offset_from(base);
    if offset >= 0 && ((offset as usize) + 1) < (n.attr_count as usize) {
        attr.add(1)
    } else {
        ptr::null()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_count_children(
    node: *const SkiaRsDomNode,
    elem: *const c_char,
) -> i32 {
    let Some((d, idx)) = deref_node(node) else {
        return 0;
    };
    d.dom.count_children(idx, cstr_bytes(elem))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_s32(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    out: *mut i32,
) -> bool {
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    match d.dom.find_s32(idx, k) {
        Some(v) => {
            if !out.is_null() {
                *out = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_scalars(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    out: *mut f32,
    count: i32,
) -> bool {
    if count < 0 {
        return false;
    }
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    let n = count as usize;
    if n == 0 {
        return d.dom.find_attr(idx, k).is_some();
    }
    if out.is_null() {
        let mut tmp = vec![0.0f32; n];
        d.dom.find_scalars(idx, k, &mut tmp)
    } else {
        let dst = slice::from_raw_parts_mut(out, n);
        d.dom.find_scalars(idx, k, dst)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_hex(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    out: *mut u32,
) -> bool {
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    match d.dom.find_hex(idx, k) {
        Some(v) => {
            if !out.is_null() {
                *out = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_bool(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    out: *mut bool,
) -> bool {
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    match d.dom.find_bool(idx, k) {
        Some(v) => {
            if !out.is_null() {
                *out = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_list(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    list: *const c_char,
) -> i32 {
    let (Some((d, idx)), Some(k), Some(l)) = (deref_node(node), cstr_bytes(name), cstr_bytes(list))
    else {
        return -1;
    };
    d.dom.find_list(idx, k, l)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_attr(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    value: *const c_char,
) -> bool {
    let (Some((d, idx)), Some(k), Some(v)) = (deref_node(node), cstr_bytes(name), cstr_bytes(value))
    else {
        return false;
    };
    d.dom.has_attr(idx, k, v)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_s32(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    target: i32,
) -> bool {
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    d.dom.has_s32(idx, k, target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_scalar(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    target: f32,
) -> bool {
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    d.dom.has_scalar(idx, k, target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_hex(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    target: u32,
) -> bool {
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    d.dom.has_hex(idx, k, target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_bool(
    node: *const SkiaRsDomNode,
    name: *const c_char,
    target: bool,
) -> bool {
    let (Some((d, idx)), Some(k)) = (deref_node(node), cstr_bytes(name)) else {
        return false;
    };
    d.dom.has_bool(idx, k, target)
}

// ============================================================================
// SkXMLWriter & SkXMLStreamWriter (`src/xml/SkXMLWriter.cpp`)
// ============================================================================

static XML_HEADER_CSTR: &[u8] = b"<?xml version=\"1.0\" encoding=\"utf-8\" ?>\0";

#[no_mangle]
pub extern "C" fn skia_rs_xml_writer_header() -> *const c_char {
    XML_HEADER_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_escape_markup(
    src: *const u8,
    len: usize,
    out: *mut SkiaRsXmlJsonBytes,
) -> bool {
    if out.is_null() {
        return false;
    }
    match xml_writer::escape_markup(slice_from_raw(src, len)) {
        Some(v) => {
            *out = SkiaRsXmlJsonBytes::from_vec(v);
            true
        }
        None => {
            *out = SkiaRsXmlJsonBytes::empty();
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_s32(
    value: i32,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let mut v = xml_writer::format_s32_attr(value);
    v.push(0);
    *out = SkiaRsXmlJsonBytes::from_vec(v);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_hex(
    value: u32,
    min_digits: i32,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let mut v = xml_writer::format_hex_attr(value, min_digits);
    v.push(0);
    *out = SkiaRsXmlJsonBytes::from_vec(v);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_scalar(
    value: f32,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let mut v = xml_writer::format_scalar_attr(value);
    v.push(0);
    *out = SkiaRsXmlJsonBytes::from_vec(v);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_header(
    flags: u32,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    *out = SkiaRsXmlJsonBytes::from_vec(xml_writer::format_header_bytes(flags));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_start_elem(
    name: *const u8,
    name_len: usize,
    level: usize,
    is_first_child: bool,
    flags: u32,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let v = xml_writer::format_start_element_bytes(
        slice_from_raw(name, name_len),
        level,
        is_first_child,
        flags,
    );
    *out = SkiaRsXmlJsonBytes::from_vec(v);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_attr(
    name: *const u8,
    name_len: usize,
    val: *const u8,
    val_len: usize,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let v = xml_writer::format_attribute_bytes(
        slice_from_raw(name, name_len),
        slice_from_raw(val, val_len),
    );
    *out = SkiaRsXmlJsonBytes::from_vec(v);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_text(
    text: *const u8,
    text_len: usize,
    elem_depth: usize,
    needs_close_open_tag: bool,
    flags: u32,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let v = xml_writer::format_text_bytes(
        slice_from_raw(text, text_len),
        elem_depth,
        needs_close_open_tag,
        flags,
    );
    *out = SkiaRsXmlJsonBytes::from_vec(v);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_end_elem(
    name: *const u8,
    name_len: usize,
    remaining_depth: usize,
    has_children_or_text: bool,
    flags: u32,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    let v = xml_writer::format_end_element_bytes(
        slice_from_raw(name, name_len),
        remaining_depth,
        has_children_or_text,
        flags,
    );
    *out = SkiaRsXmlJsonBytes::from_vec(v);
}

// ============================================================================
// skjson (`modules/jsonreader/SkJSONReader.cpp`)
// ============================================================================

pub const SKIA_RS_JSON_NULL: u8 = 0;
pub const SKIA_RS_JSON_BOOL: u8 = 1;
pub const SKIA_RS_JSON_INT: u8 = 2;
pub const SKIA_RS_JSON_FLOAT: u8 = 3;
pub const SKIA_RS_JSON_STRING: u8 = 4;
pub const SKIA_RS_JSON_ARRAY: u8 = 5;
pub const SKIA_RS_JSON_OBJECT: u8 = 6;

#[repr(C)]
pub struct SkiaRsJsonNodeInfo {
    pub kind: u8,
    pub bool_val: bool,
    pub int_val: i32,
    pub float_val: f32,
    pub ptr: *const u8,
    pub start: u32,
    pub len: u32,
}

pub struct SkiaRsJsonDom {
    inner: JsonDom,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_parse(
    data: *const u8,
    len: usize,
) -> *mut SkiaRsJsonDom {
    if data.is_null() || len == 0 {
        return ptr::null_mut();
    }
    match json::parse_json(slice_from_raw(data, len)) {
        Ok(dom) => Box::into_raw(Box::new(SkiaRsJsonDom { inner: dom })),
        Err(_) => ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_dom_destroy(dom: *mut SkiaRsJsonDom) {
    if !dom.is_null() {
        drop(Box::from_raw(dom));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_dom_node_count(dom: *const SkiaRsJsonDom) -> usize {
    if dom.is_null() {
        return 0;
    }
    (*dom).inner.node_count()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_dom_get_node(
    dom: *const SkiaRsJsonDom,
    idx: usize,
    out: *mut SkiaRsJsonNodeInfo,
) -> bool {
    if dom.is_null() || out.is_null() {
        return false;
    }
    let d = &(*dom).inner;
    let Some(node) = d.node(idx as u32) else {
        return false;
    };
    let info = match node {
        JsonNode::Null => SkiaRsJsonNodeInfo {
            kind: SKIA_RS_JSON_NULL,
            bool_val: false,
            int_val: 0,
            float_val: 0.0,
            ptr: ptr::null(),
            start: 0,
            len: 0,
        },
        JsonNode::Bool(b) => SkiaRsJsonNodeInfo {
            kind: SKIA_RS_JSON_BOOL,
            bool_val: b,
            int_val: 0,
            float_val: 0.0,
            ptr: ptr::null(),
            start: 0,
            len: 0,
        },
        JsonNode::Int(i) => SkiaRsJsonNodeInfo {
            kind: SKIA_RS_JSON_INT,
            bool_val: false,
            int_val: i,
            float_val: 0.0,
            ptr: ptr::null(),
            start: 0,
            len: 0,
        },
        JsonNode::Float(f) => SkiaRsJsonNodeInfo {
            kind: SKIA_RS_JSON_FLOAT,
            bool_val: false,
            int_val: 0,
            float_val: f,
            ptr: ptr::null(),
            start: 0,
            len: 0,
        },
        JsonNode::String { offset, len } => SkiaRsJsonNodeInfo {
            kind: SKIA_RS_JSON_STRING,
            bool_val: false,
            int_val: 0,
            float_val: 0.0,
            ptr: d.strings().as_ptr().add(offset as usize),
            start: offset,
            len,
        },
        JsonNode::Array { start, len } => SkiaRsJsonNodeInfo {
            kind: SKIA_RS_JSON_ARRAY,
            bool_val: false,
            int_val: 0,
            float_val: 0.0,
            ptr: ptr::null(),
            start,
            len,
        },
        JsonNode::Object { start, len } => SkiaRsJsonNodeInfo {
            kind: SKIA_RS_JSON_OBJECT,
            bool_val: false,
            int_val: 0,
            float_val: 0.0,
            ptr: ptr::null(),
            start,
            len,
        },
    };
    *out = info;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_dom_array_items(
    dom: *const SkiaRsJsonDom,
    start: u32,
    len: u32,
) -> *const u32 {
    if dom.is_null() || len == 0 {
        return ptr::null();
    }
    (*dom).inner.array_items(start, len).as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_dom_object_member(
    dom: *const SkiaRsJsonDom,
    start: u32,
    len: u32,
    offset_in_obj: u32,
    out_key_ptr: *mut *const u8,
    out_key_len: *mut u32,
    out_val_idx: *mut u32,
) -> bool {
    if dom.is_null() || offset_in_obj >= len {
        return false;
    }
    let d = &(*dom).inner;
    let m = d.object_members(start, len)[offset_in_obj as usize];
    if !out_key_ptr.is_null() {
        *out_key_ptr = d.strings().as_ptr().add(m.key_offset as usize);
    }
    if !out_key_len.is_null() {
        *out_key_len = m.key_len;
    }
    if !out_val_idx.is_null() {
        *out_val_idx = m.value_idx;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_pack_short_string(
    src: *const u8,
    len: usize,
    out8: *mut u8,
) -> bool {
    if out8.is_null() {
        return false;
    }
    let bytes = slice_from_raw(src, len);
    match json::pack_short_string(bytes) {
        Some(packed) => {
            slice::from_raw_parts_mut(out8, 8).copy_from_slice(&packed);
            true
        }
        None => false,
    }
}

pub struct SkiaRsJsonWriter {
    inner: JsonWriter,
}

#[no_mangle]
pub extern "C" fn skia_rs_json_writer_new() -> *mut SkiaRsJsonWriter {
    Box::into_raw(Box::new(SkiaRsJsonWriter {
        inner: JsonWriter::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_destroy(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        drop(Box::from_raw(w));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_null(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        (*w).inner.write_null();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_bool(w: *mut SkiaRsJsonWriter, b: bool) {
    if !w.is_null() {
        (*w).inner.write_bool(b);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_number(w: *mut SkiaRsJsonWriter, v: f64) {
    if !w.is_null() {
        (*w).inner.write_number(v);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_string(
    w: *mut SkiaRsJsonWriter,
    s: *const u8,
    len: usize,
) {
    if !w.is_null() {
        (*w).inner.write_string(slice_from_raw(s, len));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_begin_array(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        (*w).inner.begin_array();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_end_array(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        (*w).inner.end_array();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_begin_object(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        (*w).inner.begin_object();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_end_object(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        (*w).inner.end_object();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_comma(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        (*w).inner.comma();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_colon(w: *mut SkiaRsJsonWriter) {
    if !w.is_null() {
        (*w).inner.colon();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_writer_data(
    w: *const SkiaRsJsonWriter,
    out_len: *mut usize,
) -> *const u8 {
    if w.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let bytes = (*w).inner.as_bytes();
    if !out_len.is_null() {
        *out_len = bytes.len();
    }
    bytes.as_ptr()
}
