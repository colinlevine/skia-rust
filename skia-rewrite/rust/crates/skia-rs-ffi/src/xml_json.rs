//! C++/Rust FFI bindings for `skia-rs-xml-json` (`P5.3`: `src/xml/` + `modules/jsonreader/`).

use std::ffi::{c_char, c_void, CStr};
use std::mem;
use std::ptr;
use std::slice;

#[cfg(feature = "expat")]
use skia_rs_xml_json::{dom::XmlDomBuilder, xml_parser::XmlParserState};
use skia_rs_xml_json::{
    dom::XmlDom,
    json::{self, JsonSink, JsonWriter},
    xml_parser::{self, XmlErrorCode},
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
// SkXMLParser & SkXMLParserError (`src/xml/SkXMLParser.cpp`) + direct Expat ABI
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

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsXmlAttrSlice {
    pub name: *const u8,
    pub name_len: usize,
    pub value: *const u8,
    pub value_len: usize,
}

pub type SkiaRsXmlStreamReadFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    buf: *mut u8,
    max_len: usize,
    out_eof: *mut bool,
) -> usize;

#[repr(C)]
pub struct SkiaRsXmlParseCallbacks {
    pub ctx: *mut c_void,
    pub on_start: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            name: *const u8,
            name_len: usize,
            attrs: *const SkiaRsXmlAttrSlice,
            attr_count: usize,
        ),
    >,
    pub on_end: Option<unsafe extern "C" fn(ctx: *mut c_void, name: *const u8, name_len: usize)>,
    pub on_text: Option<unsafe extern "C" fn(ctx: *mut c_void, text: *const u8, text_len: usize)>,
}

#[cfg(feature = "expat")]
mod expat_ffi {
    use std::ffi::{c_char, c_int, c_ulong, c_void};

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
        pub fn XML_ParserCreate(encoding: *const c_char) -> XmlParser;
        pub fn XML_ParserFree(parser: XmlParser);
        pub fn XML_SetHashSalt(parser: XmlParser, hash_salt: c_ulong) -> c_int;
        pub fn XML_SetUserData(parser: XmlParser, user_data: *mut c_void);
        pub fn XML_SetElementHandler(
            parser: XmlParser,
            start: Option<XmlStartElementHandler>,
            end: Option<XmlEndElementHandler>,
        );
        pub fn XML_SetCharacterDataHandler(
            parser: XmlParser,
            handler: Option<XmlCharacterDataHandler>,
        );
        pub fn XML_SetEntityDeclHandler(
            parser: XmlParser,
            handler: Option<XmlEntityDeclHandler>,
        );
        pub fn XML_Parse(
            parser: XmlParser,
            s: *const c_char,
            len: c_int,
            is_final: c_int,
        ) -> c_int;
        pub fn XML_GetBuffer(parser: XmlParser, len: c_int) -> *mut c_void;
        pub fn XML_ParseBuffer(parser: XmlParser, len: c_int, is_final: c_int) -> c_int;
        pub fn XML_StopParser(parser: XmlParser, resumable: XmlBool) -> c_int;
        pub fn XML_GetErrorCode(parser: XmlParser) -> c_int;
        pub fn XML_GetCurrentLineNumber(parser: XmlParser) -> c_ulong;
        pub fn XML_GetCurrentColumnNumber(parser: XmlParser) -> c_ulong;
    }
}

#[cfg(feature = "expat")]
mod expat_runner {
    use super::expat_ffi::*;
    use super::{
        xml_parser, SkiaRsXmlAttrSlice, SkiaRsXmlParseCallbacks, SkiaRsXmlStreamReadFn,
        XmlDomBuilder, XmlParserState,
    };
    use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};
    use std::ptr;
    use std::slice;
    use std::sync::OnceLock;
    use std::time::{SystemTime, UNIX_EPOCH};

    pub trait ExpatSink {
        unsafe fn on_start(&mut self, tag: &[u8], atts: *const *const c_char);
        unsafe fn on_end(&mut self, tag: &[u8]);
        unsafe fn on_text(&mut self, text: &[u8]);
    }

    pub struct CallbackSink {
        pub callbacks: *const SkiaRsXmlParseCallbacks,
        pub attrs: Vec<SkiaRsXmlAttrSlice>,
    }

    impl ExpatSink for CallbackSink {
        unsafe fn on_start(&mut self, tag: &[u8], atts: *const *const c_char) {
            if self.callbacks.is_null() {
                return;
            }
            let cb = &*self.callbacks;
            if let Some(f) = cb.on_start {
                self.attrs.clear();
                if !atts.is_null() {
                    let mut i = 0usize;
                    while !(*atts.add(i)).is_null() {
                        let k = CStr::from_ptr(*atts.add(i)).to_bytes();
                        let v_ptr = *atts.add(i + 1);
                        let v = if v_ptr.is_null() {
                            &[]
                        } else {
                            CStr::from_ptr(v_ptr).to_bytes()
                        };
                        self.attrs.push(SkiaRsXmlAttrSlice {
                            name: k.as_ptr(),
                            name_len: k.len(),
                            value: v.as_ptr(),
                            value_len: v.len(),
                        });
                        i += 2;
                    }
                }
                f(cb.ctx, tag.as_ptr(), tag.len(), self.attrs.as_ptr(), self.attrs.len());
            }
        }

        unsafe fn on_end(&mut self, tag: &[u8]) {
            if !self.callbacks.is_null() {
                let cb = &*self.callbacks;
                if let Some(f) = cb.on_end {
                    f(cb.ctx, tag.as_ptr(), tag.len());
                }
            }
        }

        unsafe fn on_text(&mut self, text: &[u8]) {
            if !self.callbacks.is_null() {
                let cb = &*self.callbacks;
                if let Some(f) = cb.on_text {
                    f(cb.ctx, text.as_ptr(), text.len());
                }
            }
        }
    }

    pub struct DomSink {
        pub builder: XmlDomBuilder,
    }

    impl ExpatSink for DomSink {
        unsafe fn on_start(&mut self, tag: &[u8], atts: *const *const c_char) {
            let mut stack_pairs: [(&[u8], &[u8]); 16] = [(&[], &[]); 16];
            let mut count = 0usize;
            let mut heap_pairs: Vec<(&[u8], &[u8])> = Vec::new();
            if !atts.is_null() {
                let mut i = 0usize;
                while !(*atts.add(i)).is_null() {
                    let k = CStr::from_ptr(*atts.add(i)).to_bytes();
                    let v_ptr = *atts.add(i + 1);
                    let v = if v_ptr.is_null() {
                        &[]
                    } else {
                        CStr::from_ptr(v_ptr).to_bytes()
                    };
                    if heap_pairs.is_empty() && count < 16 {
                        stack_pairs[count] = (k, v);
                        count += 1;
                    } else {
                        if heap_pairs.is_empty() {
                            heap_pairs.reserve(32);
                            heap_pairs.extend_from_slice(&stack_pairs[..count]);
                        }
                        heap_pairs.push((k, v));
                    }
                    i += 2;
                }
            }
            if heap_pairs.is_empty() {
                self.builder.start_element(tag, &stack_pairs[..count]);
            } else {
                self.builder.start_element(tag, &heap_pairs);
            }
        }

        unsafe fn on_end(&mut self, _tag: &[u8]) {
            self.builder.end_element();
        }

        unsafe fn on_text(&mut self, text: &[u8]) {
            self.builder.on_text(text);
        }
    }

    struct ParseCtx<S: ExpatSink> {
        parser: XmlParser,
        state: XmlParserState,
        sink: S,
    }

    impl<S: ExpatSink> ParseCtx<S> {
        unsafe fn flush_text(&mut self) {
            if self.state.has_buffered_text() {
                let text = self.state.take_text();
                self.sink.on_text(&text);
            }
        }
    }

    struct ParserGuard(XmlParser);
    impl Drop for ParserGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { XML_ParserFree(self.0) };
            }
        }
    }

    fn process_hash_salt() -> u32 {
        static SALT: OnceLock<u32> = OnceLock::new();
        *SALT.get_or_init(|| {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9E37_79B9_7F4A_7C15);
            xml_parser::generate_hash_salt_u32(nanos)
        })
    }

    unsafe extern "C" fn start_handler<S: ExpatSink>(
        data: *mut c_void,
        tag: *const c_char,
        atts: *const *const c_char,
    ) {
        let ctx = &mut *(data as *mut ParseCtx<S>);
        ctx.flush_text();
        let name = if tag.is_null() {
            &[]
        } else {
            CStr::from_ptr(tag).to_bytes()
        };
        ctx.sink.on_start(name, atts);
    }

    unsafe extern "C" fn end_handler<S: ExpatSink>(data: *mut c_void, tag: *const c_char) {
        let ctx = &mut *(data as *mut ParseCtx<S>);
        ctx.flush_text();
        let name = if tag.is_null() {
            &[]
        } else {
            CStr::from_ptr(tag).to_bytes()
        };
        ctx.sink.on_end(name);
    }

    unsafe extern "C" fn char_data_handler<S: ExpatSink>(
        data: *mut c_void,
        txt: *const c_char,
        len: c_int,
    ) {
        if txt.is_null() || len <= 0 {
            return;
        }
        let ctx = &mut *(data as *mut ParseCtx<S>);
        ctx.state
            .append_text(slice::from_raw_parts(txt as *const u8, len as usize));
    }

    unsafe extern "C" fn entity_decl_handler<S: ExpatSink>(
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
        let ctx = &mut *(data as *mut ParseCtx<S>);
        if ctx.state.on_entity_decl() {
            XML_StopParser(ctx.parser, XML_FALSE);
        }
    }

    pub unsafe fn run_expat<S: ExpatSink>(
        mem_data: *const u8,
        mem_len: usize,
        read_cb: Option<SkiaRsXmlStreamReadFn>,
        read_ctx: *mut c_void,
        sink: S,
    ) -> (bool, S) {
        let parser = XML_ParserCreate(ptr::null());
        if parser.is_null() {
            return (false, sink);
        }
        let _guard = ParserGuard(parser);

        XML_SetHashSalt(parser, process_hash_salt() as c_ulong);

        let mut ctx = ParseCtx {
            parser,
            state: XmlParserState::new(),
            sink,
        };

        XML_SetUserData(parser, (&mut ctx as *mut ParseCtx<S>) as *mut c_void);
        XML_SetElementHandler(parser, Some(start_handler::<S>), Some(end_handler::<S>));
        XML_SetCharacterDataHandler(parser, Some(char_data_handler::<S>));
        // Disable entity processing to inhibit internal entity expansion (CVE-2013-0340).
        XML_SetEntityDeclHandler(parser, Some(entity_decl_handler::<S>));

        let status = if !mem_data.is_null() {
            let max_chunk = c_int::MAX as usize;
            if mem_len <= max_chunk {
                XML_Parse(parser, mem_data as *const c_char, mem_len as c_int, 1)
            } else {
                let mut offset = 0usize;
                let mut st = 1;
                while offset < mem_len {
                    let chunk = (mem_len - offset).min(max_chunk);
                    let is_final = i32::from(offset + chunk == mem_len);
                    st = XML_Parse(
                        parser,
                        mem_data.add(offset) as *const c_char,
                        chunk as c_int,
                        is_final,
                    );
                    if st == XML_STATUS_ERROR {
                        break;
                    }
                    offset += chunk;
                }
                st
            }
        } else if let Some(read) = read_cb {
            const BUF_SIZE: usize = 4096;
            let mut st;
            loop {
                let buf = XML_GetBuffer(parser, BUF_SIZE as c_int);
                if buf.is_null() {
                    return (false, ctx.sink);
                }
                let mut done = false;
                let len = read(read_ctx, buf as *mut u8, BUF_SIZE, &mut done);
                st = XML_ParseBuffer(parser, len as c_int, i32::from(done));
                if st == XML_STATUS_ERROR || done {
                    break;
                }
            }
            st
        } else {
            XML_Parse(parser, b"".as_ptr() as *const c_char, 0, 1)
        };

        if status == XML_STATUS_ERROR {
            let err = XML_GetErrorCode(parser);
            let line = XML_GetCurrentLineNumber(parser) as i32;
            let col = XML_GetCurrentColumnNumber(parser) as i32;
            ctx.state.record_native_error(err, line, col);
            return (false, ctx.sink);
        }

        (true, ctx.sink)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_parse(
    mem_data: *const u8,
    mem_len: usize,
    read_cb: Option<SkiaRsXmlStreamReadFn>,
    read_ctx: *mut c_void,
    callbacks: *const SkiaRsXmlParseCallbacks,
) -> bool {
    #[cfg(feature = "expat")]
    {
        let sink = expat_runner::CallbackSink {
            callbacks,
            attrs: Vec::with_capacity(16),
        };
        expat_runner::run_expat(mem_data, mem_len, read_cb, read_ctx, sink).0
    }
    #[cfg(not(feature = "expat"))]
    {
        let _ = (mem_data, mem_len, read_cb, read_ctx, callbacks);
        false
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

#[cfg(feature = "expat")]
unsafe fn finish_dom_boxed(dom: XmlDom) -> *mut SkiaRsXmlDom {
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
pub unsafe extern "C" fn skia_rs_xml_dom_build(
    mem_data: *const u8,
    mem_len: usize,
    read_cb: Option<SkiaRsXmlStreamReadFn>,
    read_ctx: *mut c_void,
) -> *mut SkiaRsXmlDom {
    #[cfg(feature = "expat")]
    {
        let sink = expat_runner::DomSink {
            builder: XmlDomBuilder::new(),
        };
        let (ok, sink) = expat_runner::run_expat(mem_data, mem_len, read_cb, read_ctx, sink);
        if !ok {
            return ptr::null_mut();
        }
        finish_dom_boxed(sink.builder.finish())
    }
    #[cfg(not(feature = "expat"))]
    {
        let _ = (mem_data, mem_len, read_cb, read_ctx);
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_destroy(dom: *mut SkiaRsXmlDom) {
    if !dom.is_null() { drop(Box::from_raw(dom)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_get_root(dom: *const SkiaRsXmlDom) -> *const SkiaRsDomNode {
    if dom.is_null() { return ptr::null(); }
    let d = &*dom;
    d.dom.root().map_or(ptr::null(), |i| &d.c_nodes[i as usize] as *const SkiaRsDomNode)
}

#[inline]
unsafe fn deref_node<'a>(node: *const SkiaRsDomNode) -> Option<(&'a SkiaRsXmlDom, u32)> {
    let n = node.as_ref()?;
    Some((n.dom.as_ref()?, n.index))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_node_type(node: *const SkiaRsDomNode) -> u8 {
    deref_node(node).and_then(|(d, i)| d.dom.get_type(i)).map_or(0, |t| t as u8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_node_name(node: *const SkiaRsDomNode) -> *const c_char {
    deref_node(node)
        .and_then(|(d, i)| d.dom.get_name_offset(i).map(|o| d.dom.strings().as_ptr().add(o) as *const c_char))
        .unwrap_or(ptr::null())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_first_child(node: *const SkiaRsDomNode, elem: *const c_char) -> *const SkiaRsDomNode {
    deref_node(node)
        .and_then(|(d, i)| d.dom.get_first_child(i, cstr_bytes(elem)).map(|c| &d.c_nodes[c as usize] as *const SkiaRsDomNode))
        .unwrap_or(ptr::null())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_next_sibling(node: *const SkiaRsDomNode, elem: *const c_char) -> *const SkiaRsDomNode {
    deref_node(node)
        .and_then(|(d, i)| d.dom.get_next_sibling(i, cstr_bytes(elem)).map(|s| &d.c_nodes[s as usize] as *const SkiaRsDomNode))
        .unwrap_or(ptr::null())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_attr(node: *const SkiaRsDomNode, attr_name: *const c_char) -> *const c_char {
    let (Some((d, i)), Some(name)) = (deref_node(node), cstr_bytes(attr_name)) else { return ptr::null(); };
    d.dom.find_attr_with_offset(i, name)
        .map_or(ptr::null(), |(_, o)| d.dom.strings().as_ptr().add(o) as *const c_char)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_attr_range(
    node: *const SkiaRsDomNode,
    out_begin: *mut *const SkiaRsDomAttr,
    out_end: *mut *const SkiaRsDomAttr,
) {
    let (begin, end) = deref_node(node)
        .and_then(|(d, i)| d.dom.node(i).filter(|n| n.attr_count > 0).map(|n| {
            let base = d.c_attrs.as_ptr().add(n.attr_start as usize);
            (base, base.add(n.attr_count as usize))
        }))
        .unwrap_or((ptr::null(), ptr::null()));
    if !out_begin.is_null() { *out_begin = begin; }
    if !out_end.is_null() { *out_end = end; }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_first_attr(node: *const SkiaRsDomNode) -> *const SkiaRsDomAttr {
    deref_node(node)
        .and_then(|(d, i)| d.dom.node(i).filter(|n| n.attr_count > 0).map(|n| d.c_attrs.as_ptr().add(n.attr_start as usize)))
        .unwrap_or(ptr::null())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_next_attr(node: *const SkiaRsDomNode, attr: *const SkiaRsDomAttr) -> *const SkiaRsDomAttr {
    if attr.is_null() { return ptr::null(); }
    let Some((d, i)) = deref_node(node) else { return ptr::null(); };
    let Some(n) = d.dom.node(i).filter(|n| n.attr_count > 0) else { return ptr::null(); };
    let off = attr.offset_from(d.c_attrs.as_ptr().add(n.attr_start as usize));
    if off >= 0 && (off as usize + 1) < (n.attr_count as usize) { attr.add(1) } else { ptr::null() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_count_children(node: *const SkiaRsDomNode, elem: *const c_char) -> i32 {
    deref_node(node).map_or(0, |(d, i)| d.dom.count_children(i, cstr_bytes(elem)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_s32(node: *const SkiaRsDomNode, name: *const c_char, out: *mut i32) -> bool {
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    d.dom.find_s32(i, k).map_or(false, |v| { if !out.is_null() { *out = v; } true })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_scalars(node: *const SkiaRsDomNode, name: *const c_char, out: *mut f32, count: i32) -> bool {
    if count < 0 { return false; }
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    let n = count as usize;
    if n == 0 { return d.dom.find_attr(i, k).is_some(); }
    if out.is_null() {
        let mut tmp = vec![0.0f32; n];
        d.dom.find_scalars(i, k, &mut tmp)
    } else {
        d.dom.find_scalars(i, k, slice::from_raw_parts_mut(out, n))
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_hex(node: *const SkiaRsDomNode, name: *const c_char, out: *mut u32) -> bool {
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    d.dom.find_hex(i, k).map_or(false, |v| { if !out.is_null() { *out = v; } true })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_bool(node: *const SkiaRsDomNode, name: *const c_char, out: *mut bool) -> bool {
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    d.dom.find_bool(i, k).map_or(false, |v| { if !out.is_null() { *out = v; } true })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_find_list(node: *const SkiaRsDomNode, name: *const c_char, list: *const c_char) -> i32 {
    let (Some((d, i)), Some(k), Some(l)) = (deref_node(node), cstr_bytes(name), cstr_bytes(list)) else { return -1; };
    d.dom.find_list(i, k, l)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_attr(node: *const SkiaRsDomNode, name: *const c_char, value: *const c_char) -> bool {
    let (Some((d, i)), Some(k), Some(v)) = (deref_node(node), cstr_bytes(name), cstr_bytes(value)) else { return false; };
    d.dom.has_attr(i, k, v)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_s32(node: *const SkiaRsDomNode, name: *const c_char, target: i32) -> bool {
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    d.dom.has_s32(i, k, target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_scalar(node: *const SkiaRsDomNode, name: *const c_char, target: f32) -> bool {
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    d.dom.has_scalar(i, k, target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_hex(node: *const SkiaRsDomNode, name: *const c_char, target: u32) -> bool {
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    d.dom.has_hex(i, k, target)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_dom_has_bool(node: *const SkiaRsDomNode, name: *const c_char, target: bool) -> bool {
    let (Some((d, i)), Some(k)) = (deref_node(node), cstr_bytes(name)) else { return false; };
    d.dom.has_bool(i, k, target)
}

// ============================================================================
// SkXMLWriter & SkXMLStreamWriter (`src/xml/SkXMLWriter.cpp`)
// ============================================================================

static XML_HEADER_CSTR: &[u8] = b"<?xml version=\"1.0\" encoding=\"utf-8\" ?>\0";

#[inline]
unsafe fn write_bytes(out: *mut SkiaRsXmlJsonBytes, v: Vec<u8>) {
    if !out.is_null() { *out = SkiaRsXmlJsonBytes::from_vec(v); }
}

#[inline]
unsafe fn write_cstr_bytes(out: *mut SkiaRsXmlJsonBytes, mut v: Vec<u8>) {
    if !out.is_null() { v.push(0); *out = SkiaRsXmlJsonBytes::from_vec(v); }
}

#[no_mangle]
pub extern "C" fn skia_rs_xml_writer_header() -> *const c_char {
    XML_HEADER_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_escape_markup(src: *const u8, len: usize, out: *mut SkiaRsXmlJsonBytes) -> bool {
    if out.is_null() { return false; }
    let input = slice_from_raw(src, len);
    let res = {
        #[cfg(target_arch = "x86_64")]
        {
            if input.len() >= 32 && std::is_x86_feature_detected!("avx2") {
                xml_writer::escape_markup_avx2(input)
            } else {
                xml_writer::escape_markup(input)
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            xml_writer::escape_markup(input)
        }
    };
    match res {
        Some(v) => { *out = SkiaRsXmlJsonBytes::from_vec(v); true }
        None => { *out = SkiaRsXmlJsonBytes::empty(); false }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_s32(value: i32, out: *mut SkiaRsXmlJsonBytes) {
    write_cstr_bytes(out, xml_writer::format_s32_attr(value));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_hex(value: u32, min_digits: i32, out: *mut SkiaRsXmlJsonBytes) {
    write_cstr_bytes(out, xml_writer::format_hex_attr(value, min_digits));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_scalar(value: f32, out: *mut SkiaRsXmlJsonBytes) {
    write_cstr_bytes(out, xml_writer::format_scalar_attr(value));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_header(flags: u32, out: *mut SkiaRsXmlJsonBytes) {
    write_bytes(out, xml_writer::format_header_bytes(flags));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_start_elem(
    name: *const u8, name_len: usize, level: usize, is_first_child: bool, flags: u32, out: *mut SkiaRsXmlJsonBytes,
) {
    write_bytes(out, xml_writer::format_start_element_bytes(slice_from_raw(name, name_len), level, is_first_child, flags));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_attr(
    name: *const u8, name_len: usize, val: *const u8, val_len: usize, out: *mut SkiaRsXmlJsonBytes,
) {
    write_bytes(out, xml_writer::format_attribute_bytes(slice_from_raw(name, name_len), slice_from_raw(val, val_len)));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_text(
    text: *const u8, text_len: usize, elem_depth: usize, needs_close_open_tag: bool, flags: u32, out: *mut SkiaRsXmlJsonBytes,
) {
    write_bytes(out, xml_writer::format_text_bytes(slice_from_raw(text, text_len), elem_depth, needs_close_open_tag, flags));
}

#[inline]
unsafe fn copy_to_buf(src: &[u8], out: *mut u8, cap: usize) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let n = src.len().min(cap);
    ptr::copy_nonoverlapping(src.as_ptr(), out, n);
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_escape_markup_buf(
    src: *const u8,
    len: usize,
    stack_out: *mut u8,
    stack_cap: usize,
    out_len: *mut usize,
    heap_out: *mut SkiaRsXmlJsonBytes,
) -> bool {
    if !heap_out.is_null() {
        *heap_out = SkiaRsXmlJsonBytes::empty();
    }
    if !out_len.is_null() {
        *out_len = 0;
    }
    let input = slice_from_raw(src, len);
    let dst = if stack_out.is_null() || stack_cap == 0 {
        &mut [][..]
    } else {
        slice::from_raw_parts_mut(stack_out, stack_cap)
    };
    let res = {
        #[cfg(target_arch = "x86_64")]
        {
            if input.len() >= 32 && std::is_x86_feature_detected!("avx2") {
                xml_writer::escape_markup_into_buf_avx2(input, dst)
            } else {
                xml_writer::escape_markup_into_buf(input, dst)
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            xml_writer::escape_markup_into_buf(input, dst)
        }
    };
    match res {
        Ok(None) => false,
        Ok(Some(n)) => {
            if !out_len.is_null() {
                *out_len = n;
            }
            true
        }
        Err(v) => {
            if !heap_out.is_null() {
                *heap_out = SkiaRsXmlJsonBytes::from_vec(v);
            }
            true
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_s32_buf(
    value: i32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    let mut buf = [0u8; 16];
    let n = xml_writer::format_s32_attr_buf(value, &mut buf);
    copy_to_buf(&buf[..n], out, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_hex_buf(
    value: u32,
    min_digits: i32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    let mut buf = [0u8; 12];
    let n = xml_writer::format_hex_attr_buf(value, min_digits, &mut buf);
    copy_to_buf(&buf[..n], out, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_scalar_buf(
    value: f32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    let mut buf = [0u8; 64];
    let n = xml_writer::format_scalar_attr_buf(value, &mut buf);
    copy_to_buf(&buf[..n], out, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_header_buf(
    flags: u32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap == 0 {
        return 0;
    }
    xml_writer::format_header_buf(flags, slice::from_raw_parts_mut(out, out_cap))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_start_elem_buf(
    name: *const u8,
    name_len: usize,
    level: usize,
    is_first_child: bool,
    flags: u32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap == 0 {
        return 0;
    }
    xml_writer::format_start_element_buf(
        slice_from_raw(name, name_len),
        level,
        is_first_child,
        flags,
        slice::from_raw_parts_mut(out, out_cap),
    )
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_attr_buf(
    name: *const u8,
    name_len: usize,
    val: *const u8,
    val_len: usize,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap == 0 {
        return 0;
    }
    xml_writer::format_attribute_buf(
        slice_from_raw(name, name_len),
        slice_from_raw(val, val_len),
        slice::from_raw_parts_mut(out, out_cap),
    )
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_text_buf(
    text: *const u8,
    text_len: usize,
    elem_depth: usize,
    needs_close_open_tag: bool,
    flags: u32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap == 0 {
        return 0;
    }
    xml_writer::format_text_buf(
        slice_from_raw(text, text_len),
        elem_depth,
        needs_close_open_tag,
        flags,
        slice::from_raw_parts_mut(out, out_cap),
    )
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_end_elem_buf(
    name: *const u8,
    name_len: usize,
    remaining_depth: usize,
    has_children_or_text: bool,
    flags: u32,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if out.is_null() || out_cap == 0 {
        return 0;
    }
    xml_writer::format_end_element_buf(
        slice_from_raw(name, name_len),
        remaining_depth,
        has_children_or_text,
        flags,
        slice::from_raw_parts_mut(out, out_cap),
    )
    .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_xml_writer_format_end_elem(
    name: *const u8, name_len: usize, remaining_depth: usize, has_children_or_text: bool, flags: u32, out: *mut SkiaRsXmlJsonBytes,
) {
    write_bytes(out, xml_writer::format_end_element_bytes(slice_from_raw(name, name_len), remaining_depth, has_children_or_text, flags));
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
    #[cfg(target_pointer_width = "64")]
    {
        ((p as usize) | (tag as usize)).to_ne_bytes()
    }
    #[cfg(not(target_pointer_width = "64"))]
    {
        let mut out = [0u8; 8];
        out[0] = tag;
        out[4..8].copy_from_slice(&(p as u32).to_ne_bytes());
        out
    }
}

#[inline]
fn decode_tagged_ptr(v: [u8; 8]) -> *const u8 {
    #[cfg(target_pointer_width = "64")]
    {
        (usize::from_ne_bytes(v) & !(SKJSON_TAG_MASK as usize)) as *const u8
    }
    #[cfg(not(target_pointer_width = "64"))]
    {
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

struct ArenaJsonSink {
    alloc_cb: extern "C" fn(*mut c_void, usize) -> *mut u8,
    alloc_ctx: *mut c_void,
}

impl JsonSink for ArenaJsonSink {
    type Value = [u8; 8];

    #[inline]
    fn null_value(&mut self) -> [u8; 8] {
        [SKJSON_TAG_NULL, 0, 0, 0, 0, 0, 0, 0]
    }

    #[inline]
    fn bool_value(&mut self, b: bool) -> [u8; 8] {
        [SKJSON_TAG_BOOL, b as u8, 0, 0, 0, 0, 0, 0]
    }

    #[inline]
    fn int_value(&mut self, v: i32) -> [u8; 8] {
        let mut b = [SKJSON_TAG_INT, 0, 0, 0, 0, 0, 0, 0];
        b[4..8].copy_from_slice(&v.to_ne_bytes());
        b
    }

    #[inline]
    fn float_value(&mut self, f: f32) -> [u8; 8] {
        let mut b = [SKJSON_TAG_FLOAT, 0, 0, 0, 0, 0, 0, 0];
        b[4..8].copy_from_slice(&f.to_ne_bytes());
        b
    }

    #[inline]
    fn string_value(&mut self, s: &[u8]) -> [u8; 8] {
        unsafe { materialize_json_string(s, self.alloc_cb, self.alloc_ctx) }
    }

    #[inline]
    fn array_value(&mut self, items: &[[u8; 8]]) -> [u8; 8] {
        let hdr_val = mem::size_of::<usize>().max(8);
        unsafe {
            let p = (self.alloc_cb)(self.alloc_ctx, hdr_val + items.len() * 8);
            *(p as *mut usize) = items.len();
            if !items.is_empty() {
                ptr::copy_nonoverlapping(
                    items.as_ptr() as *const u8,
                    p.add(hdr_val),
                    items.len() * 8,
                );
            }
            encode_tagged_ptr(SKJSON_TAG_ARRAY, p)
        }
    }

    #[inline]
    fn object_value(&mut self, kv_pairs: &[[u8; 8]]) -> [u8; 8] {
        debug_assert_eq!(kv_pairs.len() % 2, 0);
        let hdr_val = mem::size_of::<usize>().max(8);
        let member_count = kv_pairs.len() / 2;
        unsafe {
            let p = (self.alloc_cb)(self.alloc_ctx, hdr_val + member_count * 16);
            *(p as *mut usize) = member_count;
            if !kv_pairs.is_empty() {
                ptr::copy_nonoverlapping(
                    kv_pairs.as_ptr() as *const u8,
                    p.add(hdr_val),
                    kv_pairs.len() * 8,
                );
            }
            encode_tagged_ptr(SKJSON_TAG_OBJECT, p)
        }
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
    let mut sink = ArenaJsonSink {
        alloc_cb,
        alloc_ctx,
    };
    let input = slice_from_raw(data, len);
    let parsed = {
        #[cfg(target_arch = "x86_64")]
        {
            if input.len() >= 32 && std::is_x86_feature_detected!("avx2") {
                json::parse_json_with_sink_avx2(input, &mut sink)
            } else {
                json::parse_json_with_sink(input, &mut sink)
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            json::parse_json_with_sink(input, &mut sink)
        }
    };
    match parsed {
        Ok(root) => {
            ptr::copy_nonoverlapping(root.as_ptr(), out_root8, 8);
            true
        }
        Err(_) => {
            ptr::copy_nonoverlapping(null_val.as_ptr(), out_root8, 8);
            false
        }
    }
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

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "x86_64")]
    use super::*;

    #[test]
    fn xml_and_json_avx2_scanners_match_scalar_lengths_0_to_99() {
        #[cfg(target_arch = "x86_64")]
        {
            if !std::is_x86_feature_detected!("avx2") {
                return;
            }
            unsafe {
                // Verify all 256 byte values individually across all AVX2 scanners.
                for b in 0u8..=255 {
                    let mut buf = [b'x'; 64];
                    buf[37] = b;
                    assert_eq!(
                        xml_writer::find_first_markup_byte_avx2(&buf),
                        xml_writer::find_first_markup_byte_scalar(&buf),
                        "markup byte={b:#x}"
                    );
                    assert_eq!(
                        json::find_first_string_special_avx2(&buf),
                        json::find_first_string_special_scalar(&buf),
                        "json special byte={b:#x}"
                    );
                    assert_eq!(
                        json::find_first_backslash_avx2(&buf),
                        json::find_first_backslash_scalar(&buf),
                        "json backslash byte={b:#x}"
                    );

                    let mut ws_buf = [b' '; 64];
                    ws_buf[37] = b;
                    assert_eq!(
                        json::skip_ws_slice_avx2(&ws_buf),
                        json::skip_ws_slice_scalar(&ws_buf),
                        "json ws byte={b:#x}"
                    );
                }

                // Exhaustive lengths 0..=99 at every offset.
                for len in 0..=99 {
                    let clean = vec![b'Z'; len];
                    assert_eq!(xml_writer::find_first_markup_byte_avx2(&clean), None);
                    assert_eq!(json::find_first_string_special_avx2(&clean), None);
                    assert_eq!(json::find_first_backslash_avx2(&clean), None);

                    let all_ws: Vec<u8> = (0..len)
                        .map(|i| match i % 4 {
                            0 => b' ',
                            1 => b'\t',
                            2 => b'\n',
                            _ => b'\r',
                        })
                        .collect();
                    assert_eq!(json::skip_ws_slice_avx2(&all_ws), len);

                    for pos in 0..len {
                        for &ch in &[b'<', b'>', b'&'] {
                            let mut buf = clean.clone();
                            buf[pos] = ch;
                            assert_eq!(xml_writer::find_first_markup_byte_avx2(&buf), Some(pos));
                        }
                        for &sp in &[0x00u8, 0x0A, 0x1F, b'"', b'\\'] {
                            let mut buf = clean.clone();
                            buf[pos] = sp;
                            assert_eq!(json::find_first_string_special_avx2(&buf), Some(pos));
                        }
                        let mut bs = clean.clone();
                        bs[pos] = b'\\';
                        assert_eq!(json::find_first_backslash_avx2(&bs), Some(pos));

                        let mut ws = all_ws.clone();
                        ws[pos] = b'[';
                        assert_eq!(json::skip_ws_slice_avx2(&ws), pos);
                    }
                }

                // Verify full AVX2 JSON parser matches scalar parser on complex input.
                let ws = " \t\r\n".repeat(20);
                let sample = format!(
                    "{ws}{{{ws}\"long_key_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"{ws}:{ws}[\"hello\\nworld\\uD83D\\uDE00\",123,45.5,true,false,null,{{\"nested\":\"{}\"}}]{ws}}}{ws}",
                    "Q".repeat(80)
                );
                let scalar_dom = json::parse_json(sample.as_bytes()).unwrap();
                struct VecArena(Vec<u8>);
                extern "C" fn alloc_fn(ctx: *mut c_void, size: usize) -> *mut u8 {
                    unsafe {
                        let a = &mut *(ctx as *mut VecArena);
                        let aligned = (a.0.len() + 7) & !7;
                        let need = aligned + size;
                        assert!(need <= a.0.capacity(), "test arena overflow");
                        a.0.resize(need, 0);
                        a.0.as_mut_ptr().add(aligned)
                    }
                }
                let mut arena = VecArena(Vec::with_capacity(65536));
                let mut root8 = [0u8; 8];
                assert!(skia_rs_json_parse_into_arena(
                    sample.as_ptr(),
                    sample.len(),
                    alloc_fn,
                    (&mut arena as *mut VecArena) as *mut c_void,
                    root8.as_mut_ptr(),
                ));
                let mut out_bytes = SkiaRsXmlJsonBytes::empty();
                skia_rs_json_serialize_value(root8.as_ptr(), &mut out_bytes);
                let got = slice::from_raw_parts(out_bytes.ptr, out_bytes.len).to_vec();
                skia_rs_xml_json_free_bytes(out_bytes);
                assert_eq!(got, scalar_dom.to_json_bytes());
            }
        }
    }
}
