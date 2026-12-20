//! Structured XML operation stream, zero-alloc `XmlEmitter` trait, safe AVX2 markup scanning,
//! and buffered `DirectXmlWriter` matching `SkXMLStreamWriter` byte-for-byte.

use crate::format::{
    encode_data_uri_into, fmt_scalar_stack, format_s32_stack, XML_WRITER_NO_PRETTY_FLAG,
};

/// Matches `SkXMLWriter::getHeader()`.
pub const XML_HEADER: &[u8] = b"<?xml version=\"1.0\" encoding=\"utf-8\" ?>";

const TABS_32: [u8; 32] = [b'\t'; 32];

/// Scalar scan for the first XML markup byte (`<`, `>`, or `&`).
#[inline]
pub fn find_first_markup_byte_scalar(src: &[u8]) -> Option<usize> {
    for (i, &b) in src.iter().enumerate() {
        if b == b'<' || b == b'>' || b == b'&' {
            return Some(i);
        }
    }
    None
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn load_m256i(b: &[u8; 32]) -> core::arch::x86_64::__m256i {
    use core::arch::x86_64::*;
    let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    let q2 = i64::from_ne_bytes([b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23]]);
    let q3 = i64::from_ne_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]);
    _mm256_setr_epi64x(q0, q1, q2, q3)
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn load_m128i(b: &[u8; 16]) -> core::arch::x86_64::__m128i {
    use core::arch::x86_64::*;
    let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    _mm_set_epi64x(q1, q0)
}

/// Safe AVX2 (`32 B/iter`) scan for `<`, `>`, or `&`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn find_first_markup_byte_avx2(src: &[u8]) -> Option<usize> {
    use core::arch::x86_64::*;

    let v_lt = _mm256_set1_epi8(b'<' as i8);
    let v_gt = _mm256_set1_epi8(b'>' as i8);
    let v_amp = _mm256_set1_epi8(b'&' as i8);

    let (chunks, rem) = src.as_chunks::<32>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let v = load_m256i(chunk);
        let m = _mm256_or_si256(
            _mm256_or_si256(_mm256_cmpeq_epi8(v, v_lt), _mm256_cmpeq_epi8(v, v_gt)),
            _mm256_cmpeq_epi8(v, v_amp),
        );
        let mask = _mm256_movemask_epi8(m) as u32;
        if mask != 0 {
            return Some(idx * 32 + mask.trailing_zeros() as usize);
        }
    }

    let mut base = chunks.len() * 32;
    let (chunks16, rem16) = rem.as_chunks::<16>();
    if let Some(chunk16) = chunks16.first() {
        let v16 = load_m128i(chunk16);
        let m16 = _mm_or_si128(
            _mm_or_si128(
                _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'<' as i8)),
                _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'>' as i8)),
            ),
            _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'&' as i8)),
        );
        let mask = _mm_movemask_epi8(m16) as u32;
        if mask != 0 {
            return Some(base + mask.trailing_zeros() as usize);
        }
        base += 16;
    }

    for (i, &b) in rem16.iter().enumerate() {
        if b == b'<' || b == b'>' || b == b'&' {
            return Some(base + i);
        }
    }
    None
}

/// Fast baseline scan for the first XML markup byte (`<`, `>`, or `&`).
/// Uses a branchless 16-byte chunk reduction (auto-vectorized by LLVM to SSE2 `pcmpeqb`);
/// `skia-rs-ffi` dispatches to `find_first_markup_byte_avx2` (`32 B/iter`) on AVX2 CPUs.
#[inline]
pub fn find_first_markup_byte(src: &[u8]) -> Option<usize> {
    let mut offset = 0usize;
    let (chunks, rem) = src.as_chunks::<16>();
    for chunk in chunks {
        let mut hit = false;
        for &b in chunk {
            hit |= (b == b'<') | (b == b'>') | (b == b'&');
        }
        if hit {
            for (i, &b) in chunk.iter().enumerate() {
                if b == b'<' || b == b'>' || b == b'&' {
                    return Some(offset + i);
                }
            }
        }
        offset += 16;
    }
    for (i, &b) in rem.iter().enumerate() {
        if b == b'<' || b == b'>' || b == b'&' {
            return Some(offset + i);
        }
    }
    None
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn push_escaped_bytes_avx2(out: &mut Vec<u8>, mut src: &[u8]) {
    while let Some(pos) = find_first_markup_byte_avx2(src) {
        if pos > 0 {
            out.extend_from_slice(&src[..pos]);
        }
        let repl: &[u8] = match src[pos] {
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            _ => b"&amp;",
        };
        out.extend_from_slice(repl);
        src = &src[pos + 1..];
    }
    if !src.is_empty() {
        out.extend_from_slice(src);
    }
}

/// Appends `src` to `out`, escaping `<`, `>`, `&` (matching `SkXMLWriter::addAttributeLen`).
#[inline]
fn push_escaped_bytes(out: &mut Vec<u8>, mut src: &[u8]) {
    while let Some(pos) = find_first_markup_byte(src) {
        if pos > 0 {
            out.extend_from_slice(&src[..pos]);
        }
        let repl: &[u8] = match src[pos] {
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            _ => b"&amp;",
        };
        out.extend_from_slice(repl);
        src = &src[pos + 1..];
    }
    if !src.is_empty() {
        out.extend_from_slice(src);
    }
}

/// Zero-allocation XML emission sink implemented by both `DirectXmlWriter` (buffered direct
/// streaming to `SkWStream`), `XmlOpList` (unit tests), and FFI `SkXMLWriter` callbacks.
pub trait XmlEmitter {
    fn start_element(&mut self, name: &'static str);
    fn attr_str(&mut self, name: &'static str, value: &str);
    /// Emits an attribute whose value is guaranteed free of `<`, `>`, `&` (skips markup scan).
    #[inline]
    fn attr_str_safe(&mut self, name: &'static str, value: &str) {
        self.attr_str(name, value);
    }
    fn attr_s32(&mut self, name: &'static str, value: i32);
    fn attr_scalar(&mut self, name: &'static str, value: f32);
    /// Emits `name="data:image/{png,jpeg};base64,..."` directly from raw image bytes.
    fn attr_data_uri(&mut self, name: &'static str, bytes: &[u8], is_jpeg: bool) {
        let mut uri = Vec::new();
        encode_data_uri_into(bytes, is_jpeg, &mut uri);
        if let Ok(s) = core::str::from_utf8(&uri) {
            self.attr_str_safe(name, s);
        }
    }
    fn text_bytes(&mut self, bytes: &[u8]);
    fn end_element(&mut self);
}

#[derive(Debug, Clone)]
struct DirectElem {
    inline_name: [u8; 24],
    name_len: u8,
    overflow_name: Option<Box<[u8]>>,
    has_children: bool,
    has_text: bool,
}

impl DirectElem {
    #[inline]
    fn new(name: &[u8]) -> Self {
        if name.len() <= 24 {
            let mut inline_name = [0u8; 24];
            inline_name[..name.len()].copy_from_slice(name);
            Self {
                inline_name,
                name_len: name.len() as u8,
                overflow_name: None,
                has_children: false,
                has_text: false,
            }
        } else {
            Self {
                inline_name: [0u8; 24],
                name_len: 0,
                overflow_name: Some(name.into()),
                has_children: false,
                has_text: false,
            }
        }
    }

    #[inline]
    fn name_bytes(&self) -> &[u8] {
        if let Some(ref ov) = self.overflow_name {
            ov
        } else {
            &self.inline_name[..self.name_len as usize]
        }
    }
}

/// Zero-allocation buffered XML stream writer matching `SkXMLStreamWriter` byte-for-byte.
#[derive(Debug, Clone)]
pub struct DirectXmlWriter {
    buf: Vec<u8>,
    elems: Vec<DirectElem>,
    flags: u32,
}

impl DirectXmlWriter {
    pub fn new(flags: u32) -> Self {
        Self {
            buf: Vec::with_capacity(16384),
            elems: Vec::with_capacity(16),
            flags,
        }
    }

    #[inline]
    fn pretty(&self) -> bool {
        (self.flags & XML_WRITER_NO_PRETTY_FLAG) == 0
    }

    #[inline]
    fn push_newline(&mut self) {
        if self.pretty() {
            self.buf.push(b'\n');
        }
    }

    #[inline]
    fn push_tabs(&mut self, mut level: usize) {
        if self.pretty() {
            while level > 32 {
                self.buf.extend_from_slice(&TABS_32);
                level -= 32;
            }
            if level > 0 {
                self.buf.extend_from_slice(&TABS_32[..level]);
            }
        }
    }

    #[inline]
    pub fn buf_len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    #[inline]
    pub fn clear_buf(&mut self) {
        self.buf.clear();
    }

    pub fn write_header(&mut self) {
        self.buf.extend_from_slice(XML_HEADER);
        self.push_newline();
    }

    #[inline]
    pub fn start_element_bytes(&mut self, name: &[u8]) {
        let level = self.elems.len();
        let is_first_child = if let Some(parent) = self.elems.last_mut() {
            if !parent.has_children {
                parent.has_children = true;
                true
            } else {
                false
            }
        } else {
            false
        };
        if is_first_child {
            self.buf.push(b'>');
            self.push_newline();
        }
        self.push_tabs(level);
        self.buf.push(b'<');
        self.buf.extend_from_slice(name);
        self.elems.push(DirectElem::new(name));
    }

    #[inline]
    pub fn attr_bytes(&mut self, name: &[u8], value: &[u8], escape: bool) {
        self.buf.reserve(name.len() + value.len() + 4);
        self.buf.push(b' ');
        self.buf.extend_from_slice(name);
        self.buf.extend_from_slice(b"=\"");
        if escape {
            push_escaped_bytes(&mut self.buf, value);
        } else {
            self.buf.extend_from_slice(value);
        }
        self.buf.push(b'"');
    }

    /// Safe AVX2 (`32 B/iter`) escaped attribute write for long attributes (`d`, URLs, etc.).
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    pub fn attr_bytes_avx2(&mut self, name: &[u8], value: &[u8]) {
        self.buf.reserve(name.len() + value.len() + 4);
        self.buf.push(b' ');
        self.buf.extend_from_slice(name);
        self.buf.extend_from_slice(b"=\"");
        push_escaped_bytes_avx2(&mut self.buf, value);
        self.buf.push(b'"');
    }

    #[inline]
    pub fn attr_s32_bytes(&mut self, name: &[u8], value: i32) {
        let mut num = [0u8; 16];
        let n = format_s32_stack(value, &mut num);
        self.attr_bytes(name, &num[..n], false);
    }

    #[inline]
    pub fn attr_scalar_bytes(&mut self, name: &[u8], value: f32) {
        let mut num = [0u8; 64];
        let n = fmt_scalar_stack(value, &mut num);
        self.attr_bytes(name, &num[..n], false);
    }

    #[inline]
    pub fn attr_data_uri_bytes(&mut self, name: &[u8], bytes: &[u8], is_jpeg: bool) {
        self.buf.push(b' ');
        self.buf.extend_from_slice(name);
        self.buf.extend_from_slice(b"=\"");
        encode_data_uri_into(bytes, is_jpeg, &mut self.buf);
        self.buf.push(b'"');
    }

    #[inline]
    pub fn write_text_bytes(&mut self, bytes: &[u8]) {
        let depth = self.elems.len();
        let Some(elem) = self.elems.last_mut() else {
            return;
        };
        let needs_close = !elem.has_children && !elem.has_text;
        elem.has_text = true;
        if needs_close {
            self.buf.push(b'>');
            self.push_newline();
        }
        self.push_tabs(depth + 1);
        self.buf.extend_from_slice(bytes);
        self.push_newline();
    }

    #[inline]
    pub fn end_element_bytes(&mut self) {
        let Some(elem) = self.elems.pop() else {
            return;
        };
        let remaining_depth = self.elems.len();
        if elem.has_children || elem.has_text {
            self.push_tabs(remaining_depth);
            self.buf.extend_from_slice(b"</");
            self.buf.extend_from_slice(elem.name_bytes());
            self.buf.push(b'>');
        } else {
            self.buf.extend_from_slice(b"/>");
        }
        self.push_newline();
    }

    pub fn flush_elements(&mut self) {
        while !self.elems.is_empty() {
            self.end_element_bytes();
        }
    }
}

impl XmlEmitter for DirectXmlWriter {
    #[inline]
    fn start_element(&mut self, name: &'static str) {
        self.start_element_bytes(name.as_bytes());
    }

    #[inline]
    fn attr_str(&mut self, name: &'static str, value: &str) {
        self.attr_bytes(name.as_bytes(), value.as_bytes(), true);
    }

    #[inline]
    fn attr_str_safe(&mut self, name: &'static str, value: &str) {
        self.attr_bytes(name.as_bytes(), value.as_bytes(), false);
    }

    #[inline]
    fn attr_s32(&mut self, name: &'static str, value: i32) {
        self.attr_s32_bytes(name.as_bytes(), value);
    }

    #[inline]
    fn attr_scalar(&mut self, name: &'static str, value: f32) {
        self.attr_scalar_bytes(name.as_bytes(), value);
    }

    #[inline]
    fn attr_data_uri(&mut self, name: &'static str, bytes: &[u8], is_jpeg: bool) {
        self.attr_data_uri_bytes(name.as_bytes(), bytes, is_jpeg);
    }

    #[inline]
    fn text_bytes(&mut self, bytes: &[u8]) {
        self.write_text_bytes(bytes);
    }

    #[inline]
    fn end_element(&mut self) {
        self.end_element_bytes();
    }
}

/// A single XML writer operation matching `SkXMLWriter` methods.
#[derive(Debug, Clone, PartialEq)]
pub enum XmlOp {
    StartElement(&'static str),
    AttrStr {
        name: &'static str,
        value: String,
    },
    AttrS32 {
        name: &'static str,
        value: i32,
    },
    AttrScalar {
        name: &'static str,
        value: f32,
    },
    Text(Vec<u8>),
    EndElement,
}

/// Ordered buffer of XML operations produced by Rust SVG emitters.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct XmlOpList {
    ops: Vec<XmlOp>,
}

impl XmlOpList {
    pub const fn new() -> Self {
        Self { ops: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.ops.clear();
    }

    pub fn ops(&self) -> &[XmlOp] {
        &self.ops
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn start_element(&mut self, name: &'static str) {
        self.ops.push(XmlOp::StartElement(name));
    }

    pub fn attr_str(&mut self, name: &'static str, value: impl Into<String>) {
        self.ops.push(XmlOp::AttrStr {
            name,
            value: value.into(),
        });
    }

    pub fn attr_s32(&mut self, name: &'static str, value: i32) {
        self.ops.push(XmlOp::AttrS32 { name, value });
    }

    pub fn attr_scalar(&mut self, name: &'static str, value: f32) {
        self.ops.push(XmlOp::AttrScalar { name, value });
    }

    pub fn text_bytes(&mut self, bytes: Vec<u8>) {
        self.ops.push(XmlOp::Text(bytes));
    }

    pub fn end_element(&mut self) {
        self.ops.push(XmlOp::EndElement);
    }

    /// Pure-Rust XML serializer mirroring `SkXMLStreamWriter` (with `kNoPretty_Flag` when
    /// `pretty == false`) used for end-to-end Rust unit tests.
    pub fn render_xml(&self, pretty: bool) -> String {
        let flags = if pretty { 0 } else { XML_WRITER_NO_PRETTY_FLAG };
        let mut w = DirectXmlWriter::new(flags);
        for op in &self.ops {
            match op {
                XmlOp::StartElement(name) => w.start_element(name),
                XmlOp::AttrStr { name, value } => w.attr_str(name, value),
                XmlOp::AttrS32 { name, value } => w.attr_s32(name, *value),
                XmlOp::AttrScalar { name, value } => w.attr_scalar(name, *value),
                XmlOp::Text(bytes) => w.text_bytes(bytes),
                XmlOp::EndElement => w.end_element(),
            }
        }
        String::from_utf8_lossy(w.as_bytes()).into_owned()
    }
}

impl XmlEmitter for XmlOpList {
    #[inline]
    fn start_element(&mut self, name: &'static str) {
        XmlOpList::start_element(self, name);
    }

    #[inline]
    fn attr_str(&mut self, name: &'static str, value: &str) {
        XmlOpList::attr_str(self, name, value);
    }

    #[inline]
    fn attr_s32(&mut self, name: &'static str, value: i32) {
        XmlOpList::attr_s32(self, name, value);
    }

    #[inline]
    fn attr_scalar(&mut self, name: &'static str, value: f32) {
        XmlOpList::attr_scalar(self, name, value);
    }

    #[inline]
    fn text_bytes(&mut self, bytes: &[u8]) {
        XmlOpList::text_bytes(self, bytes.to_vec());
    }

    #[inline]
    fn end_element(&mut self) {
        XmlOpList::end_element(self);
    }
}
