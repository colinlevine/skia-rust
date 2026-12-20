//! Safe Rust port of `src/pdf/SkPDFTypes.cpp` (string/name escaping, UTF-8/UTF-16BE
//! encoding, PDF object serialization helpers, and stream compression heuristics).

use crate::utils;

pub const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
pub const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

/// Zero-allocation byte sink implemented by both `Vec<u8>` and stack-backed `SliceSink`.
pub trait ByteSink {
    fn push_byte(&mut self, b: u8);
    fn push_slice(&mut self, s: &[u8]);
}

impl ByteSink for Vec<u8> {
    #[inline(always)]
    fn push_byte(&mut self, b: u8) {
        self.push(b);
    }

    #[inline(always)]
    fn push_slice(&mut self, s: &[u8]) {
        self.extend_from_slice(s);
    }
}

/// Stack-backed `ByteSink` writing directly into a caller-provided `&mut [u8]`.
pub struct SliceSink<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> SliceSink<'a> {
    #[inline]
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

impl ByteSink for SliceSink<'_> {
    #[inline(always)]
    fn push_byte(&mut self, b: u8) {
        if self.len < self.buf.len() {
            self.buf[self.len] = b;
            self.len += 1;
        }
    }

    #[inline(always)]
    fn push_slice(&mut self, s: &[u8]) {
        let avail = self.buf.len() - self.len;
        let n = s.len().min(avail);
        self.buf[self.len..self.len + n].copy_from_slice(&s[..n]);
        self.len += n;
    }
}

/// Minimum stream savings required to bother applying `/Filter /FlateDecode`.
/// Matches `strlen("/Filter_/FlateDecode_")` = 21.
pub const MINIMUM_FLATE_SAVINGS: usize = 21;

/// Exact port of `SkUTF::utf8_byte_type`.
#[inline]
fn utf8_byte_type(c: u8) -> i32 {
    if c < 0x80 {
        1
    } else if c < 0xC0 {
        0
    } else if c >= 0xF5 || (c & 0xFE) == 0xC0 {
        -1
    } else {
        ((((0xe5u32 << 24) >> (((c as u32) >> 4) << 1)) & 3) + 1) as i32
    }
}

/// Exact port of `SkUTF::NextUTF8`.
/// Advances `*pos` and returns the decoded `SkUnichar` (`i32`), or `-1` on invalid UTF-8
/// (moving `*pos` to `bytes.len()`).
pub fn next_utf8(bytes: &[u8], pos: &mut usize) -> i32 {
    if *pos >= bytes.len() {
        *pos = bytes.len();
        return -1;
    }
    let mut p = *pos;
    let mut c: i32 = bytes[p] as i32;
    let mut hic: i32 = (c as u32).wrapping_shl(24) as i32;

    if utf8_byte_type(bytes[p]) <= 0 {
        *pos = bytes.len();
        return -1;
    }
    if hic < 0 {
        let mut mask: u32 = !0x3Fu32;
        hic = (hic as u32).wrapping_shl(1) as i32;
        loop {
            p += 1;
            if p >= bytes.len() {
                *pos = bytes.len();
                return -1;
            }
            let next_byte = bytes[p];
            if utf8_byte_type(next_byte) != 0 {
                *pos = bytes.len();
                return -1;
            }
            c = (c << 6) | ((next_byte & 0x3F) as i32);
            mask = mask.wrapping_shl(5);
            hic = (hic as u32).wrapping_shl(1) as i32;
            if hic >= 0 {
                break;
            }
        }
        c &= (!mask) as i32;
    }
    *pos = p + 1;
    c
}

/// Exact port of `SkPDFUtils::WriteUInt16BE`.
#[inline]
pub fn write_uint16_be_hex_into<S: ByteSink + ?Sized>(out: &mut S, value: u16) {
    let bytes = [
        HEX_UPPER[((value >> 12) & 0xF) as usize],
        HEX_UPPER[((value >> 8) & 0xF) as usize],
        HEX_UPPER[((value >> 4) & 0xF) as usize],
        HEX_UPPER[(value & 0xF) as usize],
    ];
    out.push_slice(&bytes);
}

/// Exact port of `SkPDFUtils::WriteUInt16BE`.
#[inline]
pub fn write_uint16_be_hex(out: &mut Vec<u8>, value: u16) {
    write_uint16_be_hex_into(out, value);
}

/// Exact port of `SkPDFUtils::WriteUInt8`.
#[inline]
pub fn write_uint8_hex_into<S: ByteSink + ?Sized>(out: &mut S, value: u8) {
    let bytes = [
        HEX_UPPER[(value >> 4) as usize],
        HEX_UPPER[(value & 0xF) as usize],
    ];
    out.push_slice(&bytes);
}

/// Exact port of `SkPDFUtils::WriteUInt8`.
#[inline]
pub fn write_uint8_hex(out: &mut Vec<u8>, value: u8) {
    write_uint8_hex_into(out, value);
}

/// Exact port of `SkPDFUtils::WriteUTF16beHex` + `SkUTF::ToUTF16`.
#[inline]
pub fn write_utf16be_hex(out: &mut Vec<u8>, unichar: i32) {
    let u = unichar as u32;
    if u > 0x10FFFF {
        // Matches SkUTF::ToUTF16 returning 0 (leaves utf16[0] = 0 -> "0000")
        write_uint16_be_hex(out, 0);
        return;
    }
    if u > 0xFFFF {
        let hi = ((0xD800u32 - 64) + (u >> 10)) as u16;
        let lo = (0xDC00u32 | (u & 0x3FF)) as u16;
        write_uint16_be_hex(out, hi);
        write_uint16_be_hex(out, lo);
    } else {
        write_uint16_be_hex(out, u as u16);
    }
}

#[inline]
const fn is_name_control_char(b: u8) -> bool {
    matches!(b, b'/' | b'%' | b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}')
}

/// Checks if `name` is a valid unescaped PDF Name (matches `is_valid_name` in `SkPDFTypes.cpp`).
pub fn is_valid_name(name: &[u8]) -> bool {
    for &b in name {
        if b == 0 {
            break;
        }
        if b < b'!' || b > b'~' || is_name_control_char(b) {
            return false;
        }
    }
    true
}

/// Writes an arbitrary string as a valid PDF Name (without leading `/`), stopping at
/// the first NUL byte (`0x00`) to match Skia's `c_str()` iteration (crbug.com/494913).
pub fn write_name_escaped(out: &mut Vec<u8>, name: &[u8]) {
    for &v in name {
        if v == 0 {
            break;
        }
        if v < b'!' || v > b'~' || v == b'#' || is_name_control_char(v) {
            out.push(b'#');
            out.push(HEX_UPPER[(v >> 4) as usize]);
            out.push(HEX_UPPER[(v & 0xF) as usize]);
        } else {
            out.push(v);
        }
    }
}

fn write_literal_byte_string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.push(b'(');
    for &c in bytes {
        if c < b' ' || c > b'~' {
            out.push(b'\\');
            out.push(b'0' | (c >> 6));
            out.push(b'0' | ((c >> 3) & 0x07));
            out.push(b'0' | (c & 0x07));
        } else {
            if c == b'\\' || c == b'(' || c == b')' {
                out.push(b'\\');
            }
            out.push(c);
        }
    }
    out.push(b')');
}

fn write_hex_byte_string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.push(b'<');
    for &c in bytes {
        write_uint8_hex(out, c);
    }
    out.push(b'>');
}

fn write_optimized_byte_string(out: &mut Vec<u8>, bytes: &[u8], literal_extras: usize) {
    let hex_length = 2 + 2 * bytes.len();
    let literal_length = 2 + bytes.len() + literal_extras;
    if literal_length <= hex_length {
        write_literal_byte_string(out, bytes);
    } else {
        write_hex_byte_string(out, bytes);
    }
}

/// Exact port of `SkPDFWriteByteString`.
pub fn write_byte_string(out: &mut Vec<u8>, bytes: &[u8]) {
    let mut literal_extras = 0usize;
    for &c in bytes {
        if c < b' ' || c > b'~' {
            literal_extras += 3;
        } else if c == b'\\' || c == b'(' || c == b')' {
            literal_extras += 1;
        }
    }
    write_optimized_byte_string(out, bytes, literal_extras);
}

/// Exact port of `SkPDFWriteTextString`.
/// Returns `true` if the input was valid UTF-8, `false` if invalid (in which case `<>` is written).
pub fn write_text_string(out: &mut Vec<u8>, bytes: &[u8]) -> bool {
    let mut input_is_valid_utf8 = true;
    let mut input_is_pdf_doc_encoding = true;
    let mut literal_extras = 0usize;

    {
        let mut pos = 0usize;
        while pos < bytes.len() {
            let unichar = next_utf8(bytes, &mut pos);
            if unichar < 0 {
                input_is_valid_utf8 = false;
                break;
            }
            if (0x15 < unichar && unichar < 0x20) || 0x7E < unichar {
                input_is_pdf_doc_encoding = false;
                break;
            }
            if unichar < (b' ' as i32) || (b'~' as i32) < unichar {
                literal_extras += 3;
            } else if unichar == (b'\\' as i32)
                || unichar == (b'(' as i32)
                || unichar == (b')' as i32)
            {
                literal_extras += 1;
            }
        }
    }

    if !input_is_valid_utf8 {
        out.extend_from_slice(b"<>");
        return false;
    }

    if input_is_pdf_doc_encoding {
        write_optimized_byte_string(out, bytes, literal_extras);
        return true;
    }

    out.extend_from_slice(b"<FEFF");
    let mut pos = 0usize;
    while pos < bytes.len() {
        let unichar = next_utf8(bytes, &mut pos);
        write_utf16be_hex(out, unichar);
    }
    out.push(b'>');
    true
}

/// Formats a PDF indirect object reference (`"<num> 0 R"`) into any `ByteSink` (zero heap alloc).
#[inline]
pub fn write_indirect_ref_into<S: ByteSink + ?Sized>(out: &mut S, obj_num: i32) {
    write_int_into(out, obj_num);
    out.push_slice(b" 0 R");
}

/// Formats a PDF indirect object reference (`"<num> 0 R"`).
#[inline]
pub fn write_indirect_ref(out: &mut Vec<u8>, obj_num: i32) {
    write_indirect_ref_into(out, obj_num);
}

/// Formats a PDF signed 32-bit integer as ASCII decimal into any `ByteSink` (zero heap alloc).
#[inline]
pub fn write_int_into<S: ByteSink + ?Sized>(out: &mut S, value: i32) {
    let mut buf = [0u8; 12];
    let mut n = value.unsigned_abs();
    let mut pos = buf.len();
    loop {
        pos -= 1;
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if value < 0 {
        pos -= 1;
        buf[pos] = b'-';
    }
    out.push_slice(&buf[pos..]);
}

/// Formats a PDF integer as ASCII decimal.
#[inline]
pub fn write_int(out: &mut Vec<u8>, value: i32) {
    write_int_into(out, value);
}

/// Formats an unsigned `usize` as ASCII decimal into any `ByteSink` (zero heap alloc).
#[inline]
pub fn write_usize_into<S: ByteSink + ?Sized>(out: &mut S, mut value: usize) {
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    loop {
        pos -= 1;
        buf[pos] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.push_slice(&buf[pos..]);
}

/// Formats an unsigned `usize` as ASCII decimal.
#[inline]
pub fn write_usize(out: &mut Vec<u8>, value: usize) {
    write_usize_into(out, value);
}

/// Formats a PDF boolean (`"true"` or `"false"`).
pub fn write_bool(out: &mut Vec<u8>, value: bool) {
    out.extend_from_slice(if value { b"true" } else { b"false" });
}

/// Formats a PDF scalar via `utils::append_scalar`.
pub fn write_scalar(out: &mut Vec<u8>, value: f32) {
    utils::append_scalar(value, out);
}

/// Formats a PDF `uint8_t` color component via `utils::color_to_decimal`.
pub fn write_color_component(out: &mut Vec<u8>, value: u8) {
    let (buf, len) = utils::color_to_decimal(value);
    out.extend_from_slice(&buf[..len]);
}

/// Formats a PDF `float` color component via `utils::color_to_decimal_f`.
pub fn write_color_component_f(out: &mut Vec<u8>, value: f32) {
    let (buf, len) = utils::color_to_decimal_f(value);
    out.extend_from_slice(&buf[..len]);
}

/// Returns whether a PDF stream should be deflated before emission.
#[inline]
pub fn should_compress_stream(
    compression_level: i32,
    compress_enabled: bool,
    raw_len: usize,
) -> bool {
    compression_level != 0 && compress_enabled && raw_len > MINIMUM_FLATE_SAVINGS
}

/// Returns whether the deflated stream is strictly smaller than raw after accounting
/// for the `/Filter /FlateDecode` dictionary entry overhead.
#[inline]
pub fn should_use_compressed(raw_len: usize, compressed_len: usize) -> bool {
    raw_len > compressed_len.saturating_add(MINIMUM_FLATE_SAVINGS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_write_name_escaped() {
        let mut out = Vec::new();
        out.push(b'/');
        write_name_escaped(&mut out, b"Test name\twith#tab");
        assert_eq!(out, b"/Test#20name#09with#23tab");

        out.clear();
        out.push(b'/');
        write_name_escaped(&mut out, b"A#/%()<>[]{}B");
        assert_eq!(out, b"/A#23#2F#25#28#29#3C#3E#5B#5D#7B#7DB");

        out.clear();
        out.push(b'/');
        write_name_escaped(&mut out, b"\xDE\xADbe\xEF");
        assert_eq!(out, b"/#DE#ADbe#EF");

        // Trailing NUL stops name escaping (crbug.com/494913)
        out.clear();
        out.push(b'/');
        write_name_escaped(&mut out, b"Test name with nil\0extra");
        assert_eq!(out, b"/Test#20name#20with#20nil");
    }

    #[test]
    fn test_write_text_and_byte_strings() {
        let mut out = Vec::new();
        assert!(write_text_string(&mut out, b"test ) string ( foo"));
        assert_eq!(out, b"(test \\) string \\( foo)");

        out.clear();
        assert!(write_text_string(&mut out, b"\ttest ) string ( foo"));
        assert_eq!(out, b"(\\011test \\) string \\( foo)");

        out.clear();
        let bin: Vec<u8> = (1u8..=16u8).collect();
        write_byte_string(&mut out, &bin);
        assert_eq!(out, b"<0102030405060708090A0B0C0D0E0F10>");

        // Non-ASCII UTF-8 -> UTF-16BE with BOM
        out.clear();
        assert!(write_text_string(&mut out, "A\u{00E9}\u{1F600}".as_bytes()));
        assert_eq!(out, b"<FEFF004100E9D83DDE00>");

        // Invalid UTF-8 -> "<>"
        out.clear();
        assert!(!write_text_string(&mut out, &[0xFF, 0xFE]));
        assert_eq!(out, b"<>");
    }

    #[test]
    fn test_stream_compression_heuristics() {
        assert!(!should_compress_stream(0, true, 1000));
        assert!(!should_compress_stream(-1, false, 1000));
        assert!(!should_compress_stream(-1, true, 21));
        assert!(should_compress_stream(-1, true, 22));
        assert!(!should_use_compressed(100, 79));
        assert!(should_use_compressed(100, 78));
    }

    #[test]
    fn test_zero_alloc_int_and_ref_formatting() {
        for v in [i32::MIN, i32::MIN + 1, -100_000, -1, 0, 1, 42, 999_999, i32::MAX] {
            let mut vec_out = Vec::new();
            write_int(&mut vec_out, v);
            assert_eq!(vec_out, format!("{v}").as_bytes());

            let mut stack = [0u8; 24];
            let mut sink = SliceSink::new(&mut stack);
            write_indirect_ref_into(&mut sink, v);
            assert_eq!(sink.as_slice(), format!("{v} 0 R").as_bytes());
        }
        for u in [0usize, 1, 9, 10, 99, 100, 123_456_789, usize::MAX] {
            let mut vec_out = Vec::new();
            write_usize(&mut vec_out, u);
            assert_eq!(vec_out, format!("{u}").as_bytes());
        }
    }
}
