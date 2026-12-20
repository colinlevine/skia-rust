//! Safe Rust implementation of `SkXMLWriter` and `SkXMLStreamWriter` (`src/xml/SkXMLWriter.cpp`).
//!
//! Bit-for-bit compatible with Skia's XML writer, including `<`, `>`, `&` markup escaping,
//! `<?xml version="1.0" encoding="utf-8" ?>` header, tab indentation, self-closing tags,
//! scalar/hex/s32 attribute formatting, and `SkDOM` serialization.

use crate::dom::{NodeType, XmlDom};
use crate::{fmt_sk_scalar_stack, format_hex_u32, format_i32_stack, format_sk_scalar};

/// Matches `SkXMLWriter::getHeader()`.
pub const XML_HEADER: &str = "<?xml version=\"1.0\" encoding=\"utf-8\" ?>";

/// Matches `SkXMLStreamWriter::kNoPretty_Flag`.
pub const FLAG_NO_PRETTY: u32 = 0x01;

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
#[target_feature(enable = "avx2")]
fn push_escaped_markup_avx2(out: &mut Vec<u8>, mut src: &[u8]) {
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

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn escape_markup_from_avx2(src: &[u8], first: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() + 16);
    if first > 0 {
        out.extend_from_slice(&src[..first]);
    }
    push_escaped_markup_avx2(&mut out, &src[first..]);
    out
}

/// Safe AVX2 (`32 B/iter`) markup escaper into a caller stack slice.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn escape_markup_into_buf_avx2(src: &[u8], dst: &mut [u8]) -> Result<Option<usize>, Vec<u8>> {
    let Some(first) = find_first_markup_byte_avx2(src) else {
        return Ok(None);
    };

    let mut pos = 0usize;
    let mut rem = src;
    let mut next_hit = Some(first);
    while let Some(idx) = next_hit {
        let repl: &[u8] = match rem[idx] {
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            _ => b"&amp;",
        };
        let need = pos + idx + repl.len();
        if need > dst.len() {
            return Err(escape_markup_from_avx2(src, first));
        }
        if idx > 0 {
            dst[pos..pos + idx].copy_from_slice(&rem[..idx]);
            pos += idx;
        }
        dst[pos..pos + repl.len()].copy_from_slice(repl);
        pos += repl.len();
        rem = &rem[idx + 1..];
        next_hit = find_first_markup_byte_avx2(rem);
    }
    if !rem.is_empty() {
        if pos + rem.len() > dst.len() {
            return Err(escape_markup_from_avx2(src, first));
        }
        dst[pos..pos + rem.len()].copy_from_slice(rem);
        pos += rem.len();
    }
    Ok(Some(pos))
}

/// Safe AVX2 (`32 B/iter`) equivalent of [`escape_markup`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn escape_markup_avx2(src: &[u8]) -> Option<Vec<u8>> {
    let first = find_first_markup_byte_avx2(src)?;
    Some(escape_markup_from_avx2(src, first))
}

/// Appends escaped XML markup (`<`, `>`, `&`) directly into `out`, using AVX2 to skip clean spans.
#[inline]
fn push_escaped_markup(out: &mut Vec<u8>, mut src: &[u8]) {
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

/// Escapes XML markup into a fixed stack slice if escaping is needed and fits in `dst`.
///
/// Returns:
/// - `Ok(None)`: no markup bytes present (caller can use `src` directly; zero allocation).
/// - `Ok(Some(len))`: escaped into `dst[..len]` (zero allocation).
/// - `Err(vec)`: escaped output exceeded `dst.len()`, returned in a heap `Vec<u8>`.
pub fn escape_markup_into_buf(src: &[u8], dst: &mut [u8]) -> Result<Option<usize>, Vec<u8>> {
    let Some(first) = find_first_markup_byte(src) else {
        return Ok(None);
    };

    let mut pos = 0usize;
    let mut rem = src;
    let mut next_hit = Some(first);
    while let Some(idx) = next_hit {
        let repl: &[u8] = match rem[idx] {
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            _ => b"&amp;",
        };
        let need = pos + idx + repl.len();
        if need > dst.len() {
            return Err(escape_markup_from(src, first));
        }
        if idx > 0 {
            dst[pos..pos + idx].copy_from_slice(&rem[..idx]);
            pos += idx;
        }
        dst[pos..pos + repl.len()].copy_from_slice(repl);
        pos += repl.len();
        rem = &rem[idx + 1..];
        next_hit = find_first_markup_byte(rem);
    }
    if !rem.is_empty() {
        if pos + rem.len() > dst.len() {
            return Err(escape_markup_from(src, first));
        }
        dst[pos..pos + rem.len()].copy_from_slice(rem);
        pos += rem.len();
    }
    Ok(Some(pos))
}

fn escape_markup_from(src: &[u8], first: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() + 16);
    if first > 0 {
        out.extend_from_slice(&src[..first]);
    }
    push_escaped_markup(&mut out, &src[first..]);
    out
}

/// Escapes XML markup characters matching `SkXMLWriter.cpp` (`escape_char` / `escape_markup`).
///
/// Only `<` (`&lt;`), `>` (`&gt;`), and `&` (`&amp;`) are escaped — quotes (`"` and `'`) are
/// intentionally left unescaped to match upstream Skia bit-for-bit.
///
/// Returns `None` when no escaping is needed (zero-allocation fast path).
pub fn escape_markup(src: &[u8]) -> Option<Vec<u8>> {
    let first = find_first_markup_byte(src)?;
    Some(escape_markup_from(src, first))
}

/// Zero-alloc `i32` attribute formatter into `out`, returning bytes written.
#[inline]
pub fn format_s32_attr_buf(value: i32, out: &mut [u8; 16]) -> usize {
    format_i32_stack(value, out)
}

/// Formats an `i32` attribute value matching `SkXMLWriter::addS32Attribute`.
pub fn format_s32_attr(value: i32) -> Vec<u8> {
    let mut buf = [0u8; 16];
    let n = format_s32_attr_buf(value, &mut buf);
    buf[..n].to_vec()
}

/// Zero-alloc `u32` hex attribute formatter (`"0x..."`) into `out`, returning bytes written.
#[inline]
pub fn format_hex_attr_buf(value: u32, min_digits: i32, out: &mut [u8; 12]) -> usize {
    let mut hex_buf = [0u8; 8];
    let hex_len = format_hex_u32(value, min_digits, &mut hex_buf);
    out[0] = b'0';
    out[1] = b'x';
    out[2..2 + hex_len].copy_from_slice(&hex_buf[..hex_len]);
    2 + hex_len
}

/// Formats a `u32` hex attribute value matching `SkXMLWriter::addHexAttribute` (`"0x..."`).
pub fn format_hex_attr(value: u32, min_digits: i32) -> Vec<u8> {
    let mut buf = [0u8; 12];
    let n = format_hex_attr_buf(value, min_digits, &mut buf);
    buf[..n].to_vec()
}

/// Zero-alloc `f32` scalar attribute formatter into `out`, returning bytes written.
#[inline]
pub fn format_scalar_attr_buf(value: f32, out: &mut [u8; 64]) -> usize {
    fmt_sk_scalar_stack(value, out)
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
fn append_tabs(out: &mut Vec<u8>, mut level: usize, flags: u32) {
    if (flags & FLAG_NO_PRETTY) == 0 {
        while level > 32 {
            out.extend_from_slice(&TABS_32);
            level -= 32;
        }
        if level > 0 {
            out.extend_from_slice(&TABS_32[..level]);
        }
    }
}

/// Formats the XML header into a caller-provided stack buffer; returns bytes written.
#[inline]
pub fn format_header_buf(flags: u32, out: &mut [u8]) -> usize {
    let h = XML_HEADER.as_bytes();
    let nl = usize::from((flags & FLAG_NO_PRETTY) == 0);
    let total = h.len() + nl;
    if total > out.len() {
        return 0;
    }
    out[..h.len()].copy_from_slice(h);
    if nl != 0 {
        out[h.len()] = b'\n';
    }
    total
}

/// Formats the XML declaration header matching `SkXMLStreamWriter::writeHeader`.
pub fn format_header_bytes(flags: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(XML_HEADER.len() + 1);
    out.extend_from_slice(XML_HEADER.as_bytes());
    append_newline(&mut out, flags);
    out
}

/// Formats `onStartElementLen` into a caller-provided stack buffer if it fits, returning `Some(len)`.
#[inline]
pub fn format_start_element_buf(
    name: &[u8],
    level: usize,
    is_first_child: bool,
    flags: u32,
    out: &mut [u8],
) -> Option<usize> {
    let pretty = (flags & FLAG_NO_PRETTY) == 0;
    let prefix_len = if is_first_child { 1 + usize::from(pretty) } else { 0 };
    let tabs = if pretty { level } else { 0 };
    let total = prefix_len + tabs + 1 + name.len();
    if total > out.len() {
        return None;
    }
    let mut p = 0usize;
    if is_first_child {
        out[p] = b'>';
        p += 1;
        if pretty {
            out[p] = b'\n';
            p += 1;
        }
    }
    if tabs > 0 {
        out[p..p + tabs].fill(b'\t');
        p += tabs;
    }
    out[p] = b'<';
    p += 1;
    out[p..p + name.len()].copy_from_slice(name);
    Some(p + name.len())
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

/// Formats `onAddAttributeLen` into a caller-provided stack buffer if it fits, returning `Some(len)`.
#[inline]
pub fn format_attribute_buf(name: &[u8], value: &[u8], out: &mut [u8]) -> Option<usize> {
    let total = name.len() + value.len() + 4;
    if total > out.len() {
        return None;
    }
    let mut p = 0usize;
    out[p] = b' ';
    p += 1;
    out[p..p + name.len()].copy_from_slice(name);
    p += name.len();
    out[p] = b'=';
    out[p + 1] = b'"';
    p += 2;
    out[p..p + value.len()].copy_from_slice(value);
    p += value.len();
    out[p] = b'"';
    Some(p + 1)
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

/// Formats `onAddText` into a caller-provided stack buffer if it fits, returning `Some(len)`.
#[inline]
pub fn format_text_buf(
    text: &[u8],
    elem_depth: usize,
    needs_close_open_tag: bool,
    flags: u32,
    out: &mut [u8],
) -> Option<usize> {
    let pretty = (flags & FLAG_NO_PRETTY) == 0;
    let close_len = if needs_close_open_tag {
        1 + usize::from(pretty)
    } else {
        0
    };
    let tabs = if pretty { elem_depth + 1 } else { 0 };
    let trail_nl = usize::from(pretty);
    let total = close_len + tabs + text.len() + trail_nl;
    if total > out.len() {
        return None;
    }
    let mut p = 0usize;
    if needs_close_open_tag {
        out[p] = b'>';
        p += 1;
        if pretty {
            out[p] = b'\n';
            p += 1;
        }
    }
    if tabs > 0 {
        out[p..p + tabs].fill(b'\t');
        p += tabs;
    }
    out[p..p + text.len()].copy_from_slice(text);
    p += text.len();
    if pretty {
        out[p] = b'\n';
        p += 1;
    }
    Some(p)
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

/// Formats `onEndElement` into a caller-provided stack buffer if it fits, returning `Some(len)`.
#[inline]
pub fn format_end_element_buf(
    name: &[u8],
    remaining_depth: usize,
    has_children_or_text: bool,
    flags: u32,
    out: &mut [u8],
) -> Option<usize> {
    let pretty = (flags & FLAG_NO_PRETTY) == 0;
    let trail_nl = usize::from(pretty);
    let total = if has_children_or_text {
        let tabs = if pretty { remaining_depth } else { 0 };
        tabs + 2 + name.len() + 1 + trail_nl
    } else {
        2 + trail_nl
    };
    if total > out.len() {
        return None;
    }
    let mut p = 0usize;
    if has_children_or_text {
        if pretty && remaining_depth > 0 {
            out[p..p + remaining_depth].fill(b'\t');
            p += remaining_depth;
        }
        out[p] = b'<';
        out[p + 1] = b'/';
        p += 2;
        out[p..p + name.len()].copy_from_slice(name);
        p += name.len();
        out[p] = b'>';
        p += 1;
    } else {
        out[p] = b'/';
        out[p + 1] = b'>';
        p += 2;
    }
    if pretty {
        out[p] = b'\n';
        p += 1;
    }
    Some(p)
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
        self.output.extend_from_slice(XML_HEADER.as_bytes());
        append_newline(&mut self.output, self.flags);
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
        if first_child {
            self.output.push(b'>');
            append_newline(&mut self.output, self.flags);
        }
        append_tabs(&mut self.output, level, self.flags);
        self.output.push(b'<');
        self.output.extend_from_slice(name);
        self.elems.push(Elem {
            name: name.to_vec(),
            has_children: false,
            has_text: false,
        });
    }

    pub fn add_attribute(&mut self, name: &[u8], value: &[u8]) {
        self.output.reserve(name.len() + value.len() + 4);
        self.output.push(b' ');
        self.output.extend_from_slice(name);
        self.output.extend_from_slice(b"=\"");
        if self.do_escape_markup {
            push_escaped_markup(&mut self.output, value);
        } else {
            self.output.extend_from_slice(value);
        }
        self.output.push(b'"');
    }

    #[inline]
    fn add_attribute_raw(&mut self, name: &[u8], value: &[u8]) {
        self.output.reserve(name.len() + value.len() + 4);
        self.output.push(b' ');
        self.output.extend_from_slice(name);
        self.output.extend_from_slice(b"=\"");
        self.output.extend_from_slice(value);
        self.output.push(b'"');
    }

    pub fn add_s32_attribute(&mut self, name: &[u8], value: i32) {
        let mut buf = [0u8; 16];
        let n = format_s32_attr_buf(value, &mut buf);
        self.add_attribute_raw(name, &buf[..n]);
    }

    pub fn add_hex_attribute(&mut self, name: &[u8], value: u32, min_digits: i32) {
        let mut buf = [0u8; 12];
        let n = format_hex_attr_buf(value, min_digits, &mut buf);
        self.add_attribute_raw(name, &buf[..n]);
    }

    pub fn add_scalar_attribute(&mut self, name: &[u8], value: f32) {
        let mut buf = [0u8; 64];
        let n = format_scalar_attr_buf(value, &mut buf);
        self.add_attribute_raw(name, &buf[..n]);
    }

    pub fn add_text(&mut self, text: &[u8]) {
        let depth = self.elems.len();
        let Some(elem) = self.elems.last_mut() else {
            return;
        };
        let needs_close = !elem.has_children && !elem.has_text;
        elem.has_text = true;
        if needs_close {
            self.output.push(b'>');
            append_newline(&mut self.output, self.flags);
        }
        append_tabs(&mut self.output, depth + 1, self.flags);
        self.output.extend_from_slice(text);
        append_newline(&mut self.output, self.flags);
    }

    pub fn end_element(&mut self) {
        let Some(elem) = self.elems.pop() else {
            return;
        };
        if elem.has_children || elem.has_text {
            append_tabs(&mut self.output, self.elems.len(), self.flags);
            self.output.extend_from_slice(b"</");
            self.output.extend_from_slice(&elem.name);
            self.output.push(b'>');
        } else {
            self.output.extend_from_slice(b"/>");
        }
        append_newline(&mut self.output, self.flags);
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

    #[test]
    fn sse2_vs_scalar_markup_scan_lengths_0_to_99() {
        // Verify all 256 byte values individually: only '<', '>', '&' match.
        for b in 0u8..=255 {
            let expected = matches!(b, b'<' | b'>' | b'&');
            let mut buf = [b'x'; 64];
            buf[37] = b;
            let got = find_first_markup_byte(&buf);
            assert_eq!(got, if expected { Some(37) } else { None }, "byte={b:#x}");
            assert_eq!(got, find_first_markup_byte_scalar(&buf), "byte={b:#x}");
        }

        // Exhaustive lengths 0..=99 at every offset for all three markup bytes.
        for len in 0..=99 {
            let clean = vec![b'Z'; len];
            assert_eq!(find_first_markup_byte(&clean), None);
            assert_eq!(find_first_markup_byte_scalar(&clean), None);
            for &ch in &[b'<', b'>', b'&'] {
                for pos in 0..len {
                    let mut buf = clean.clone();
                    buf[pos] = ch;
                    assert_eq!(find_first_markup_byte(&buf), Some(pos));
                    assert_eq!(find_first_markup_byte_scalar(&buf), Some(pos));
                }
            }
        }
    }

    #[test]
    fn stack_buf_formatters_match_vec_formatters() {
        for &flags in &[0u32, FLAG_NO_PRETTY] {
            let mut hbuf = [0u8; 64];
            let hn = format_header_buf(flags, &mut hbuf);
            assert_eq!(&hbuf[..hn], format_header_bytes(flags).as_slice());

            for &first in &[false, true] {
                for level in 0..=5 {
                    let mut buf = [0u8; 256];
                    let n = format_start_element_buf(b"rect", level, first, flags, &mut buf)
                        .unwrap();
                    assert_eq!(
                        &buf[..n],
                        format_start_element_bytes(b"rect", level, first, flags).as_slice()
                    );

                    let tn = format_text_buf(b"hello world", level, first, flags, &mut buf)
                        .unwrap();
                    assert_eq!(
                        &buf[..tn],
                        format_text_bytes(b"hello world", level, first, flags).as_slice()
                    );

                    let en = format_end_element_buf(b"rect", level, first, flags, &mut buf)
                        .unwrap();
                    assert_eq!(
                        &buf[..en],
                        format_end_element_bytes(b"rect", level, first, flags).as_slice()
                    );
                }
            }
        }

        let mut abuf = [0u8; 64];
        let an = format_attribute_buf(b"fill", b"#123456", &mut abuf).unwrap();
        assert_eq!(&abuf[..an], format_attribute_bytes(b"fill", b"#123456").as_slice());

        // Test escape_markup_into_buf clean, stack-fit, and heap-overflow paths.
        let mut ebuf = [0u8; 16];
        assert!(matches!(escape_markup_into_buf(b"clean_string_no_markup", &mut ebuf), Ok(None)));
        let Ok(Some(n)) = escape_markup_into_buf(b"a<b>&c", &mut ebuf) else {
            panic!("expected stack fit");
        };
        assert_eq!(&ebuf[..n], b"a&lt;b&gt;&amp;c");
        let Err(overflowed) = escape_markup_into_buf(b"a<b>&c<d>&e<f>", &mut ebuf) else {
            panic!("expected heap overflow");
        };
        assert_eq!(overflowed, escape_markup(b"a<b>&c<d>&e<f>").unwrap());
    }
}
