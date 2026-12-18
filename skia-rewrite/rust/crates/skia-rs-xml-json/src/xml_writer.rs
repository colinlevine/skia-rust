//! Safe Rust implementation of `SkXMLWriter` and `SkXMLStreamWriter` (`src/xml/SkXMLWriter.cpp`).
//!
//! Bit-for-bit compatible with Skia's XML writer, including `<`, `>`, `&` markup escaping,
//! `<?xml version="1.0" encoding="utf-8" ?>` header, tab indentation, self-closing tags,
//! scalar/hex/s32 attribute formatting, and `SkDOM` serialization.

use crate::dom::{NodeType, XmlDom};
use crate::{format_hex_u32, format_sk_scalar};

/// Matches `SkXMLWriter::getHeader()`.
pub const XML_HEADER: &str = "<?xml version=\"1.0\" encoding=\"utf-8\" ?>";

/// Matches `SkXMLStreamWriter::kNoPretty_Flag`.
pub const FLAG_NO_PRETTY: u32 = 0x01;

/// Fast scan for the first XML markup byte (`<`, `>`, or `&`).
///
/// Uses a branchless 16-byte chunk reduction so LLVM auto-vectorizes to SSE2/AVX2
/// `pcmpeqb` on long SVG attributes (`d="M..."`, base64 data URIs), while keeping
/// short attributes (< 16 bytes) free of overhead.
#[inline]
fn find_first_markup_byte(src: &[u8]) -> Option<usize> {
    let mut offset = 0usize;
    for chunk in src.chunks_exact(16) {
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
    for (i, &b) in src[offset..].iter().enumerate() {
        if b == b'<' || b == b'>' || b == b'&' {
            return Some(offset + i);
        }
    }
    None
}

/// Escapes XML markup characters matching `SkXMLWriter.cpp` (`escape_char` / `escape_markup`).
///
/// Only `<` (`&lt;`), `>` (`&gt;`), and `&` (`&amp;`) are escaped — quotes (`"` and `'`) are
/// intentionally left unescaped to match upstream Skia bit-for-bit.
///
/// Returns `None` when no escaping is needed (zero-allocation fast path).
pub fn escape_markup(src: &[u8]) -> Option<Vec<u8>> {
    let first = find_first_markup_byte(src)?;
    let mut extra = 0usize;
    for &b in &src[first..] {
        extra += match b {
            b'<' | b'>' => 3, // 4 - 1
            b'&' => 4,        // 5 - 1
            _ => 0,
        };
    }
    let mut out = Vec::with_capacity(src.len() + extra);
    let mut span_start = 0usize;
    let mut i = first;
    while i < src.len() {
        let repl: &[u8] = match src[i] {
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            b'&' => b"&amp;",
            _ => {
                i += 1;
                continue;
            }
        };
        if span_start < i {
            out.extend_from_slice(&src[span_start..i]);
        }
        out.extend_from_slice(repl);
        i += 1;
        span_start = i;
    }
    if span_start < src.len() {
        out.extend_from_slice(&src[span_start..]);
    }
    Some(out)
}

/// Formats an `i32` attribute value matching `SkXMLWriter::addS32Attribute`.
pub fn format_s32_attr(value: i32) -> Vec<u8> {
    value.to_string().into_bytes()
}

/// Formats a `u32` hex attribute value matching `SkXMLWriter::addHexAttribute` (`"0x..."`).
pub fn format_hex_attr(value: u32, min_digits: i32) -> Vec<u8> {
    let mut hex_buf = [0u8; 8];
    let hex_len = format_hex_u32(value, min_digits, &mut hex_buf);
    let mut out = Vec::with_capacity(2 + hex_len);
    out.extend_from_slice(b"0x");
    out.extend_from_slice(&hex_buf[..hex_len]);
    out
}

/// Formats an `f32` scalar attribute value matching `SkXMLWriter::addScalarAttribute`.
pub fn format_scalar_attr(value: f32) -> Vec<u8> {
    format_sk_scalar(value)
}

#[inline]
fn append_newline(out: &mut Vec<u8>, flags: u32) {
    if (flags & FLAG_NO_PRETTY) == 0 {
        out.push(b'\n');
    }
}

#[inline]
fn append_tabs(out: &mut Vec<u8>, level: usize, flags: u32) {
    if (flags & FLAG_NO_PRETTY) == 0 {
        for _ in 0..level {
            out.push(b'\t');
        }
    }
}

/// Formats the XML declaration header matching `SkXMLStreamWriter::writeHeader`.
pub fn format_header_bytes(flags: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(XML_HEADER.len() + 1);
    out.extend_from_slice(XML_HEADER.as_bytes());
    append_newline(&mut out, flags);
    out
}

/// Formats `SkXMLStreamWriter::onStartElementLen` output bytes.
pub fn format_start_element_bytes(
    name: &[u8],
    level: usize,
    is_first_child: bool,
    flags: u32,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() + level + 4);
    if is_first_child {
        out.push(b'>');
        append_newline(&mut out, flags);
    }
    append_tabs(&mut out, level, flags);
    out.push(b'<');
    out.extend_from_slice(name);
    out
}

/// Formats `SkXMLStreamWriter::onAddAttributeLen` output bytes (value already escaped if enabled).
pub fn format_attribute_bytes(name: &[u8], value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() + value.len() + 4);
    out.push(b' ');
    out.extend_from_slice(name);
    out.extend_from_slice(b"=\"");
    out.extend_from_slice(value);
    out.push(b'"');
    out
}

/// Formats `SkXMLStreamWriter::onAddText` output bytes.
///
/// `elem_depth` is `fElems.size()` (number of open elements including the current element).
/// Upstream Skia indents text by `fElems.size() + 1` tabs.
pub fn format_text_bytes(
    text: &[u8],
    elem_depth: usize,
    needs_close_open_tag: bool,
    flags: u32,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + elem_depth + 4);
    if needs_close_open_tag {
        out.push(b'>');
        append_newline(&mut out, flags);
    }
    append_tabs(&mut out, elem_depth + 1, flags);
    out.extend_from_slice(text);
    append_newline(&mut out, flags);
    out
}

/// Formats `SkXMLStreamWriter::onEndElement` output bytes.
///
/// `remaining_depth` is `fElems.size()` AFTER popping the closing element.
pub fn format_end_element_bytes(
    name: &[u8],
    remaining_depth: usize,
    has_children_or_text: bool,
    flags: u32,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() + remaining_depth + 4);
    if has_children_or_text {
        append_tabs(&mut out, remaining_depth, flags);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    } else {
        out.extend_from_slice(b"/>");
    }
    append_newline(&mut out, flags);
    out
}

/// Element state on the `XmlStreamWriter` stack, matching `SkXMLWriter::Elem`.
#[derive(Debug, Clone)]
struct Elem {
    name: Vec<u8>,
    has_children: bool,
    has_text: bool,
}

/// Pure safe Rust `SkXMLStreamWriter` writing directly into an owned `Vec<u8>`.
#[derive(Debug, Clone)]
pub struct XmlStreamWriter {
    output: Vec<u8>,
    elems: Vec<Elem>,
    do_escape_markup: bool,
    flags: u32,
}

impl XmlStreamWriter {
    pub fn new(flags: u32) -> Self {
        Self::with_escape(flags, true)
    }

    pub fn with_escape(flags: u32, do_escape_markup: bool) -> Self {
        Self {
            output: Vec::new(),
            elems: Vec::new(),
            do_escape_markup,
            flags,
        }
    }

    pub fn write_header(&mut self) {
        self.output
            .extend_from_slice(&format_header_bytes(self.flags));
    }

    pub fn start_element(&mut self, name: &[u8]) {
        let level = self.elems.len();
        let first_child = if let Some(parent) = self.elems.last_mut() {
            if !parent.has_children {
                parent.has_children = true;
                true
            } else {
                false
            }
        } else {
            false
        };
        self.elems.push(Elem {
            name: name.to_vec(),
            has_children: false,
            has_text: false,
        });
        let chunk = format_start_element_bytes(name, level, first_child, self.flags);
        self.output.extend_from_slice(&chunk);
    }

    pub fn add_attribute(&mut self, name: &[u8], value: &[u8]) {
        if self.do_escape_markup {
            if let Some(escaped) = escape_markup(value) {
                let chunk = format_attribute_bytes(name, &escaped);
                self.output.extend_from_slice(&chunk);
                return;
            }
        }
        let chunk = format_attribute_bytes(name, value);
        self.output.extend_from_slice(&chunk);
    }

    pub fn add_s32_attribute(&mut self, name: &[u8], value: i32) {
        let v = format_s32_attr(value);
        self.add_attribute(name, &v);
    }

    pub fn add_hex_attribute(&mut self, name: &[u8], value: u32, min_digits: i32) {
        let v = format_hex_attr(value, min_digits);
        self.add_attribute(name, &v);
    }

    pub fn add_scalar_attribute(&mut self, name: &[u8], value: f32) {
        let v = format_scalar_attr(value);
        self.add_attribute(name, &v);
    }

    pub fn add_text(&mut self, text: &[u8]) {
        let depth = self.elems.len();
        let Some(elem) = self.elems.last_mut() else {
            return;
        };
        let needs_close = !elem.has_children && !elem.has_text;
        let chunk = format_text_bytes(text, depth, needs_close, self.flags);
        self.output.extend_from_slice(&chunk);
        elem.has_text = true;
    }

    pub fn end_element(&mut self) {
        let Some(elem) = self.elems.pop() else {
            return;
        };
        let chunk = format_end_element_bytes(
            &elem.name,
            self.elems.len(),
            elem.has_children || elem.has_text,
            self.flags,
        );
        self.output.extend_from_slice(&chunk);
    }

    pub fn flush(&mut self) {
        while !self.elems.is_empty() {
            self.end_element();
        }
    }

    pub fn write_dom(&mut self, dom: &XmlDom, node_idx: u32, skip_root: bool) {
        let Some(node_type) = dom.get_type(node_idx) else {
            return;
        };
        if !skip_root {
            let name = dom.get_name(node_idx).unwrap_or(&[]);
            if node_type == NodeType::Text {
                self.add_text(name);
                return;
            }
            self.start_element(name);
            for attr in dom.node_attrs(node_idx) {
                self.add_attribute(dom.attr_name(attr), dom.attr_value(attr));
            }
        }
        let mut child = dom.get_first_child(node_idx, None);
        while let Some(c) = child {
            self.write_dom(dom, c, false);
            child = dom.get_next_sibling(c, None);
        }
        if !skip_root {
            self.end_element();
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.output
    }

    pub fn into_bytes(mut self) -> Vec<u8> {
        self.flush();
        self.output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::XmlDomBuilder;

    #[test]
    fn escape_markup_matches_skia() {
        assert_eq!(escape_markup(b""), None);
        assert_eq!(escape_markup(b"plain text \"quotes\" 'apos'"), None);
        assert_eq!(
            escape_markup(b"a < b & c > d"),
            Some(b"a &lt; b &amp; c &gt; d".to_vec())
        );
        assert_eq!(escape_markup(b"<<<"), Some(b"&lt;&lt;&lt;".to_vec()));

        // Exercise 16-byte chunk boundaries (clean and escaped at every boundary position).
        let long_clean = b"M0 0 L100 200 C10 20 30 40 50 60 Z data:image/png;base64,iVBORw0KGgo=";
        assert_eq!(escape_markup(long_clean), None);
        for len in 1..=40 {
            let clean = vec![b'x'; len];
            assert_eq!(escape_markup(&clean), None);
            for pos in [0, len / 2, len - 1] {
                let mut with_lt = clean.clone();
                with_lt[pos] = b'<';
                let mut expected = Vec::with_capacity(len + 3);
                expected.extend_from_slice(&clean[..pos]);
                expected.extend_from_slice(b"&lt;");
                expected.extend_from_slice(&clean[pos + 1..]);
                assert_eq!(escape_markup(&with_lt), Some(expected));
            }
        }
    }

    #[test]
    fn writer_pretty_and_compact() {
        let mut w = XmlStreamWriter::new(0);
        w.write_header();
        w.start_element(b"svg");
        w.add_s32_attribute(b"width", 100);
        w.add_scalar_attribute(b"opacity", 0.5);
        w.add_hex_attribute(b"fill", 0x00FF, 6);
        w.start_element(b"rect");
        w.add_attribute(b"id", b"a&b<c>");
        w.end_element();
        w.start_element(b"text");
        w.add_text(b"Hello");
        w.end_element();
        w.flush();

        let expected = concat!(
            "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n",
            "<svg width=\"100\" opacity=\"0.5\" fill=\"0x0000FF\">\n",
            "\t<rect id=\"a&amp;b&lt;c&gt;\"/>\n",
            "\t<text>\n",
            "\t\t\tHello\n",
            "\t</text>\n",
            "</svg>\n"
        );
        assert_eq!(std::str::from_utf8(w.as_bytes()).unwrap(), expected);

        let mut compact = XmlStreamWriter::new(FLAG_NO_PRETTY);
        compact.write_header();
        compact.start_element(b"root");
        compact.start_element(b"empty");
        compact.end_element();
        compact.end_element();
        assert_eq!(
            std::str::from_utf8(compact.as_bytes()).unwrap(),
            "<?xml version=\"1.0\" encoding=\"utf-8\" ?><root><empty/></root>"
        );
    }

    #[test]
    fn writer_no_escape_mode() {
        let mut w = XmlStreamWriter::with_escape(FLAG_NO_PRETTY, false);
        w.start_element(b"a");
        w.add_attribute(b"k", b"<&>");
        w.end_element();
        assert_eq!(w.as_bytes(), b"<a k=\"<&>\"/>");
    }

    #[test]
    fn writer_write_dom_and_skip_root() {
        let mut b = XmlDomBuilder::new();
        b.start_element(b"root", &[(b"x", b"1")]);
        b.start_element(b"child", &[(b"y", b"a&b")]);
        b.on_text(b"hi");
        b.end_element();
        b.end_element();
        let dom = b.finish();
        let root = dom.root().unwrap();

        let mut w = XmlStreamWriter::new(FLAG_NO_PRETTY);
        w.write_dom(&dom, root, false);
        assert_eq!(w.as_bytes(), b"<root x=\"1\"><child y=\"a&amp;b\">hi</child></root>");

        let mut w2 = XmlStreamWriter::new(FLAG_NO_PRETTY);
        w2.write_dom(&dom, root, true);
        assert_eq!(w2.as_bytes(), b"<child y=\"a&amp;b\">hi</child>");
    }

    #[test]
    fn format_hex_and_scalar_edge_cases() {
        assert_eq!(format_hex_attr(0, 0), b"0x0");
        assert_eq!(format_hex_attr(0x1A, 4), b"0x001A");
        assert_eq!(format_hex_attr(0xDEAD_BEEF, 0), b"0xDEADBEEF");
        assert_eq!(format_scalar_attr(0.0), b"0");
        assert_eq!(format_scalar_attr(42.75), b"42.75");
        assert_eq!(format_scalar_attr(-1.25), b"-1.25");
        assert_eq!(format_scalar_attr(f32::INFINITY), b"inf");
        assert_eq!(format_scalar_attr(f32::NEG_INFINITY), b"-inf");
        assert_eq!(format_scalar_attr(f32::NAN), b"nan");
        assert_eq!(format_s32_attr(i32::MIN), b"-2147483648");
        assert_eq!(format_s32_attr(i32::MAX), b"2147483647");
    }

    #[test]
    fn writer_text_on_empty_stack_and_multiple_text() {
        let mut w = XmlStreamWriter::new(0);
        w.add_text(b"ignored");
        assert!(w.as_bytes().is_empty());

        w.start_element(b"p");
        w.add_text(b"line1");
        w.add_text(b"line2");
        w.end_element();
        assert_eq!(
            std::str::from_utf8(w.as_bytes()).unwrap(),
            "<p>\n\t\tline1\n\t\tline2\n</p>\n"
        );
    }
}
