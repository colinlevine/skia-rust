//! C++/Rust FFI bindings for `skia-rs-xml-json` (`P5.3`: `src/xml/` + `modules/jsonreader/`).

use std::ffi::{c_char, c_void, CStr};
use std::mem;
use std::ptr;
use std::slice;

use skia_rs_xml_json::{
    dom::{XmlDom, XmlDomBuilder},
    json::{self, JsonNode, JsonWriter},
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

const SKJSON_TAG_SHORT_STRING: u8 = 0;
const SKJSON_TAG_NULL: u8 = 1;
const SKJSON_TAG_BOOL: u8 = 2;
const SKJSON_TAG_INT: u8 = 3;
const SKJSON_TAG_FLOAT: u8 = 4;
const SKJSON_TAG_STRING: u8 = 5;
const SKJSON_TAG_ARRAY: u8 = 6;
const SKJSON_TAG_OBJECT: u8 = 7;
const SKJSON_TAG_MASK: u8 = 0x07;

#[inline]
fn encode_tagged_ptr(tag: u8, p: *mut u8) -> [u8; 8] {
    if mem::size_of::<usize>() == 8 {
        ((p as usize) | (tag as usize)).to_ne_bytes().try_into().unwrap()
    } else {
        let mut out = [0u8; 8];
        out[0] = tag;
        out[4..8].copy_from_slice(&(p as u32).to_ne_bytes());
        out
    }
}

#[inline]
fn decode_tagged_ptr(v: [u8; 8]) -> *const u8 {
    if mem::size_of::<usize>() == 8 {
        (usize::from_ne_bytes(v.try_into().unwrap()) & !(SKJSON_TAG_MASK as usize)) as *const u8
    } else {
        u32::from_ne_bytes([v[4], v[5], v[6], v[7]]) as *const u8
    }
}

unsafe fn materialize_json_string(
    bytes: &[u8],
    alloc_cb: extern "C" fn(*mut c_void, usize) -> *mut u8,
    alloc_ctx: *mut c_void,
) -> [u8; 8] {
    if let Some(packed) = json::pack_short_string(bytes) {
        return packed;
    }
    let hdr = mem::size_of::<usize>();
    let p = alloc_cb(alloc_ctx, hdr + bytes.len() + 1);
    *(p as *mut usize) = bytes.len();
    if !bytes.is_empty() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), p.add(hdr), bytes.len());
    }
    *p.add(hdr + bytes.len()) = 0;
    encode_tagged_ptr(SKJSON_TAG_STRING, p)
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
    match json::pack_short_string(slice_from_raw(src, len)) {
        Some(packed) => {
            slice::from_raw_parts_mut(out8, 8).copy_from_slice(&packed);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_parse_into_arena(
    data: *const u8,
    len: usize,
    alloc_cb: extern "C" fn(*mut c_void, usize) -> *mut u8,
    alloc_ctx: *mut c_void,
    out_root8: *mut u8,
) -> bool {
    if out_root8.is_null() {
        return false;
    }
    let null_val: [u8; 8] = [SKJSON_TAG_NULL, 0, 0, 0, 0, 0, 0, 0];
    if data.is_null() || len == 0 {
        ptr::copy_nonoverlapping(null_val.as_ptr(), out_root8, 8);
        return false;
    }
    let Ok(dom) = json::parse_json(slice_from_raw(data, len)) else {
        ptr::copy_nonoverlapping(null_val.as_ptr(), out_root8, 8);
        return false;
    };
    let count = dom.node_count();
    if count == 0 {
        ptr::copy_nonoverlapping(null_val.as_ptr(), out_root8, 8);
        return false;
    }
    let hdr_val = mem::size_of::<usize>().max(8);
    let strings = dom.strings();
    let mut values: Vec<[u8; 8]> = Vec::with_capacity(count);
    for i in 0..count {
        let val = match dom.node(i as u32).unwrap() {
            JsonNode::Null => null_val,
            JsonNode::Bool(b) => [SKJSON_TAG_BOOL, b as u8, 0, 0, 0, 0, 0, 0],
            JsonNode::Int(v) => {
                let mut b = [SKJSON_TAG_INT, 0, 0, 0, 0, 0, 0, 0];
                b[4..8].copy_from_slice(&v.to_ne_bytes());
                b
            }
            JsonNode::Float(f) => {
                let mut b = [SKJSON_TAG_FLOAT, 0, 0, 0, 0, 0, 0, 0];
                b[4..8].copy_from_slice(&f.to_ne_bytes());
                b
            }
            JsonNode::String { offset, len } => {
                let s = &strings[offset as usize..(offset + len) as usize];
                materialize_json_string(s, alloc_cb, alloc_ctx)
            }
            JsonNode::Array { start, len } => {
                let items = dom.array_items(start, len);
                let p = alloc_cb(alloc_ctx, hdr_val + items.len() * 8);
                *(p as *mut usize) = items.len();
                let dst = p.add(hdr_val) as *mut [u8; 8];
                for (k, &idx) in items.iter().enumerate() {
                    *dst.add(k) = values[idx as usize];
                }
                encode_tagged_ptr(SKJSON_TAG_ARRAY, p)
            }
            JsonNode::Object { start, len } => {
                let members = dom.object_members(start, len);
                let p = alloc_cb(alloc_ctx, hdr_val + members.len() * 16);
                *(p as *mut usize) = members.len();
                let dst = p.add(hdr_val) as *mut [[u8; 8]; 2];
                for (k, m) in members.iter().enumerate() {
                    let ks = &strings[m.key_offset as usize..(m.key_offset + m.key_len) as usize];
                    *dst.add(k) = [
                        materialize_json_string(ks, alloc_cb, alloc_ctx),
                        values[m.value_idx as usize],
                    ];
                }
                encode_tagged_ptr(SKJSON_TAG_OBJECT, p)
            }
        };
        values.push(val);
    }
    ptr::copy_nonoverlapping(values[count - 1].as_ptr(), out_root8, 8);
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_json_serialize_value(
    val8: *const u8,
    out: *mut SkiaRsXmlJsonBytes,
) {
    if out.is_null() {
        return;
    }
    if val8.is_null() {
        *out = SkiaRsXmlJsonBytes::empty();
        return;
    }
    enum StackItem {
        Val(*const [u8; 8]),
        EndArray,
        EndObject,
        Comma,
        Colon,
    }
    let hdr_str = mem::size_of::<usize>();
    let hdr_val = mem::size_of::<usize>().max(8);
    let mut w = JsonWriter::new();
    let mut stack = vec![StackItem::Val(val8 as *const [u8; 8])];
    while let Some(item) = stack.pop() {
        match item {
            StackItem::EndArray => w.end_array(),
            StackItem::EndObject => w.end_object(),
            StackItem::Comma => w.comma(),
            StackItem::Colon => w.colon(),
            StackItem::Val(vp) => {
                let b = *vp;
                match b[0] & SKJSON_TAG_MASK {
                    SKJSON_TAG_NULL => w.write_null(),
                    SKJSON_TAG_BOOL => w.write_bool(b[1] != 0),
                    SKJSON_TAG_INT => {
                        w.write_number(i32::from_ne_bytes([b[4], b[5], b[6], b[7]]) as f64);
                    }
                    SKJSON_TAG_FLOAT => {
                        w.write_number(f32::from_ne_bytes([b[4], b[5], b[6], b[7]]) as f64);
                    }
                    SKJSON_TAG_SHORT_STRING => {
                        let n = b[1..].iter().position(|&c| c == 0).unwrap_or(7);
                        w.write_string(&b[1..1 + n]);
                    }
                    SKJSON_TAG_STRING => {
                        let p = decode_tagged_ptr(b);
                        let len = *(p as *const usize);
                        w.write_string(slice_from_raw(p.add(hdr_str), len));
                    }
                    SKJSON_TAG_ARRAY => {
                        let p = decode_tagged_ptr(b);
                        let len = *(p as *const usize);
                        let items = p.add(hdr_val) as *const [u8; 8];
                        w.begin_array();
                        stack.push(StackItem::EndArray);
                        for i in (0..len).rev() {
                            if i + 1 < len {
                                stack.push(StackItem::Comma);
                            }
                            stack.push(StackItem::Val(items.add(i)));
                        }
                    }
                    SKJSON_TAG_OBJECT => {
                        let p = decode_tagged_ptr(b);
                        let len = *(p as *const usize);
                        let members = p.add(hdr_val) as *const [[u8; 8]; 2];
                        w.begin_object();
                        stack.push(StackItem::EndObject);
                        for i in (0..len).rev() {
                            if i + 1 < len {
                                stack.push(StackItem::Comma);
                            }
                            let mp = members.add(i) as *const [u8; 8];
                            stack.push(StackItem::Val(mp.add(1)));
                            stack.push(StackItem::Colon);
                            stack.push(StackItem::Val(mp));
                        }
                    }
                    _ => w.write_null(),
                }
            }
        }
    }
    *out = SkiaRsXmlJsonBytes::from_vec(w.into_bytes());
}
