//! Safe Rust implementation of Skia's `skjson` module (`modules/jsonreader/SkJSONReader.cpp`).
//!
//! Features:
//! - Iterative (non-recursive) JSON parser matching `SkJSONReader.cpp` token/number/string rules.
//! - Post-order flat DOM arena (`JsonDom`) so C++ materialization is a single linear pass with
//!   zero recursion.
//! - Full string unescaping (`\"`, `\\`, `\/`, `\b`, `\f`, `\n`, `\r`, `\t`, `\uXXXX` including
//!   UTF-16 surrogate pair combining and `SkUTF::ToUTF8`-compatible encoding).
//! - Exact Skia fast-path int32/float parsing (`POW10_TABLE`) + locale-independent IEEE-754 `f32`
//!   fallback for scientific notation and long decimals.
//! - Duplicate-preserving object members with reverse-order key resolution (last key wins).
//! - Bit-for-bit `SkJSONReader` serializer (`JsonWriter` / `JsonDom::to_json_bytes`).

use crate::{fmt_sk_scalar_stack, format_sk_scalar, sk_utf_to_utf8};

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

/// Scalar count of leading JSON whitespace bytes (`' '`, `\t`, `\n`, `\r`).
#[inline]
pub fn skip_ws_slice_scalar(src: &[u8]) -> usize {
    let mut i = 0usize;
    while i < src.len() && is_ws(src[i]) {
        i += 1;
    }
    i
}

/// Safe AVX2 (`32 B/iter`) leading JSON whitespace scanner.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn skip_ws_slice_avx2(src: &[u8]) -> usize {
    use core::arch::x86_64::*;

    let v_sp = _mm256_set1_epi8(b' ' as i8);
    let v_nl = _mm256_set1_epi8(b'\n' as i8);
    let v_cr = _mm256_set1_epi8(b'\r' as i8);
    let v_tab = _mm256_set1_epi8(b'\t' as i8);

    let (chunks, rem) = src.as_chunks::<32>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let v = load_m256i(chunk);
        let ws = _mm256_or_si256(
            _mm256_or_si256(_mm256_cmpeq_epi8(v, v_sp), _mm256_cmpeq_epi8(v, v_nl)),
            _mm256_or_si256(_mm256_cmpeq_epi8(v, v_cr), _mm256_cmpeq_epi8(v, v_tab)),
        );
        let non_ws_mask = !(_mm256_movemask_epi8(ws) as u32);
        if non_ws_mask != 0 {
            return idx * 32 + non_ws_mask.trailing_zeros() as usize;
        }
    }

    let mut base = chunks.len() * 32;
    let (chunks16, rem16) = rem.as_chunks::<16>();
    if let Some(chunk16) = chunks16.first() {
        let v16 = load_m128i(chunk16);
        let ws16 = _mm_or_si128(
            _mm_or_si128(
                _mm_cmpeq_epi8(v16, _mm_set1_epi8(b' ' as i8)),
                _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'\n' as i8)),
            ),
            _mm_or_si128(
                _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'\r' as i8)),
                _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'\t' as i8)),
            ),
        );
        let non_ws_mask = (!(_mm_movemask_epi8(ws16) as u32)) & 0xFFFF;
        if non_ws_mask != 0 {
            return base + non_ws_mask.trailing_zeros() as usize;
        }
        base += 16;
    }

    let mut i = 0usize;
    while i < rem16.len() && is_ws(rem16[i]) {
        i += 1;
    }
    base + i
}

/// Scalar scan for the first JSON string special byte (`< 0x20`, `'"'`, or `'\\'`).
#[inline]
pub fn find_first_string_special_scalar(src: &[u8]) -> Option<usize> {
    for (i, &b) in src.iter().enumerate() {
        if b < 0x20 || b == b'"' || b == b'\\' {
            return Some(i);
        }
    }
    None
}

/// Safe AVX2 (`32 B/iter`) scan for JSON string special bytes (`< 0x20`, `'"'`, or `'\\'`).
///
/// Uses saturating unsigned subtraction `_mm256_subs_epu8(v, 0x1F) == 0` to detect `0x00..=0x1F`
/// accurately across all 256 byte values (including UTF-8 high bytes `0x80..=0xFF`).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn find_first_string_special_avx2(src: &[u8]) -> Option<usize> {
    use core::arch::x86_64::*;

    let v_1f = _mm256_set1_epi8(0x1F);
    let v_zero = _mm256_setzero_si256();
    let v_quot = _mm256_set1_epi8(b'"' as i8);
    let v_bslash = _mm256_set1_epi8(b'\\' as i8);

    let (chunks, rem) = src.as_chunks::<32>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let v = load_m256i(chunk);
        let m_ctrl = _mm256_cmpeq_epi8(_mm256_subs_epu8(v, v_1f), v_zero);
        let m_quot = _mm256_cmpeq_epi8(v, v_quot);
        let m_bslash = _mm256_cmpeq_epi8(v, v_bslash);
        let m = _mm256_or_si256(_mm256_or_si256(m_ctrl, m_quot), m_bslash);
        let mask = _mm256_movemask_epi8(m) as u32;
        if mask != 0 {
            return Some(idx * 32 + mask.trailing_zeros() as usize);
        }
    }

    let mut base = chunks.len() * 32;
    let (chunks16, rem16) = rem.as_chunks::<16>();
    if let Some(chunk16) = chunks16.first() {
        let v16 = load_m128i(chunk16);
        let m_ctrl = _mm_cmpeq_epi8(_mm_subs_epu8(v16, _mm_set1_epi8(0x1F)), _mm_setzero_si128());
        let m_quot = _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'"' as i8));
        let m_bslash = _mm_cmpeq_epi8(v16, _mm_set1_epi8(b'\\' as i8));
        let m16 = _mm_or_si128(_mm_or_si128(m_ctrl, m_quot), m_bslash);
        let mask = _mm_movemask_epi8(m16) as u32;
        if mask != 0 {
            return Some(base + mask.trailing_zeros() as usize);
        }
        base += 16;
    }

    for (i, &b) in rem16.iter().enumerate() {
        if b < 0x20 || b == b'"' || b == b'\\' {
            return Some(base + i);
        }
    }
    None
}

#[inline]
fn find_first_string_special(src: &[u8]) -> Option<usize> {
    find_first_string_special_scalar(src)
}

/// Scalar scan for first backslash (`'\\'`).
#[inline]
pub fn find_first_backslash_scalar(src: &[u8]) -> Option<usize> {
    src.iter().position(|&b| b == b'\\')
}

/// Safe AVX2 (`32 B/iter`) scan for first backslash (`'\\'`).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn find_first_backslash_avx2(src: &[u8]) -> Option<usize> {
    use core::arch::x86_64::*;

    let v_bslash = _mm256_set1_epi8(b'\\' as i8);
    let (chunks, rem) = src.as_chunks::<32>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let v = load_m256i(chunk);
        let mask = _mm256_movemask_epi8(_mm256_cmpeq_epi8(v, v_bslash)) as u32;
        if mask != 0 {
            return Some(idx * 32 + mask.trailing_zeros() as usize);
        }
    }
    let base = chunks.len() * 32;
    for (i, &b) in rem.iter().enumerate() {
        if b == b'\\' {
            return Some(base + i);
        }
    }
    None
}

#[inline]
fn find_first_backslash(src: &[u8]) -> Option<usize> {
    find_first_backslash_scalar(src)
}

/// Token flag lookup table matching `g_token_flags` in `SkJSONReader.cpp`:
/// - bit 0 (`0x01`): plain ASCII string character
/// - bit 1 (`0x02`): whitespace (`\t`, `\n`, `\r`, `' '`)
/// - bit 2 (`0x04`): string terminator / special (`"`, `\`, control chars `0..31`, `}`, `]`)
/// - bit 3 (`0x08`): ASCII digit `'0'..='9'`
/// - bit 4 (`0x10`): numeric continuation (`'0'..='9'`, `'.'`, `'e'`, `'E'`)
/// - bit 5 (`0x20`): scope terminator (`'}'`, `']'`)
const TOKEN_FLAGS: [u8; 256] = [
    // 0     1     2     3     4     5     6     7       8     9     A     B     C     D     E     F
    0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,   0x04, 0x06, 0x06, 0x04, 0x04, 0x06, 0x04, 0x04, // 0
    0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04,   0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, // 1
    0x03, 0x01, 0x04, 0x01, 0x01, 0x01, 0x01, 0x01,   0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x11, 0x01, // 2
    0x19, 0x19, 0x19, 0x19, 0x19, 0x19, 0x19, 0x19,   0x19, 0x19, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, // 3
    0x01, 0x01, 0x01, 0x01, 0x01, 0x11, 0x01, 0x01,   0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, // 4
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,   0x01, 0x01, 0x01, 0x01, 0x04, 0x25, 0x01, 0x01, // 5
    0x01, 0x01, 0x01, 0x01, 0x01, 0x11, 0x01, 0x01,   0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, // 6
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,   0x01, 0x01, 0x01, 0x01, 0x01, 0x25, 0x01, 0x01, // 7
    // 128..255
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
];

#[inline]
fn is_ws(b: u8) -> bool {
    (TOKEN_FLAGS[b as usize] & 0x02) != 0
}

#[inline]
fn is_digit(b: u8) -> bool {
    (TOKEN_FLAGS[b as usize] & 0x08) != 0
}

#[inline]
fn is_numeric(b: u8) -> bool {
    (TOKEN_FLAGS[b as usize] & 0x10) != 0
}

#[inline]
fn is_eoscope(b: u8) -> bool {
    (TOKEN_FLAGS[b as usize] & 0x20) != 0
}

/// Exact power-of-10 table from `SkJSONReader.cpp` (`g_pow10_table`).
const POW10_TABLE: [f32; 63] = [
    1.0e-31, 1.0e-30, 1.0e-29, 1.0e-28, 1.0e-27, 1.0e-26, 1.0e-25, 1.0e-24,
    1.0e-23, 1.0e-22, 1.0e-21, 1.0e-20, 1.0e-19, 1.0e-18, 1.0e-17, 1.0e-16,
    1.0e-15, 1.0e-14, 1.0e-13, 1.0e-12, 1.0e-11, 1.0e-10, 1.0e-09, 1.0e-08,
    1.0e-07, 1.0e-06, 1.0e-05, 1.0e-04, 1.0e-03, 1.0e-02, 1.0e-01, 1.0e+00,
    1.0e+01, 1.0e+02, 1.0e+03, 1.0e+04, 1.0e+05, 1.0e+06, 1.0e+07, 1.0e+08,
    1.0e+09, 1.0e+10, 1.0e+11, 1.0e+12, 1.0e+13, 1.0e+14, 1.0e+15, 1.0e+16,
    1.0e+17, 1.0e+18, 1.0e+19, 1.0e+20, 1.0e+21, 1.0e+22, 1.0e+23, 1.0e+24,
    1.0e+25, 1.0e+26, 1.0e+27, 1.0e+28, 1.0e+29, 1.0e+30, 1.0e+31,
];

const POW10_OFFSET: i32 = (POW10_TABLE.len() / 2) as i32; // 31

#[inline]
fn pow10_neg(exp: i32) -> f32 {
    debug_assert!(exp <= 0);
    if exp >= -POW10_OFFSET {
        POW10_TABLE[(exp + POW10_OFFSET) as usize]
    } else {
        10.0f32.powi(exp)
    }
}

/// JSON value node stored in post-order inside [`JsonDom`].
/// Every child index in `Array` / `Object` is strictly less than its parent's index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JsonNode {
    Null,
    Bool(bool),
    Int(i32),
    Float(f32),
    /// Byte range `(offset, len)` inside `JsonDom::strings` (also NUL-terminated).
    String { offset: u32, len: u32 },
    /// Slice `(start, len)` inside `JsonDom::array_items`.
    Array { start: u32, len: u32 },
    /// Slice `(start, len)` inside `JsonDom::object_members`.
    Object { start: u32, len: u32 },
}

/// Key/value member inside a [`JsonNode::Object`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonMember {
    pub key_offset: u32,
    pub key_len: u32,
    pub value_idx: u32,
}

/// Parse error details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub offset: usize,
    pub message: &'static str,
}

/// Parsed JSON DOM stored in post-order arenas.
///
/// The root node is always `nodes.len() - 1` (guaranteed non-empty on successful parse).
#[derive(Debug, Clone)]
pub struct JsonDom {
    nodes: Vec<JsonNode>,
    array_items: Vec<u32>,
    object_members: Vec<JsonMember>,
    strings: Vec<u8>,
}

impl JsonDom {
    pub fn root_index(&self) -> u32 {
        (self.nodes.len() - 1) as u32
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn nodes(&self) -> &[JsonNode] {
        &self.nodes
    }

    pub fn node(&self, idx: u32) -> Option<JsonNode> {
        self.nodes.get(idx as usize).copied()
    }

    pub fn array_items(&self, start: u32, len: u32) -> &[u32] {
        let s = start as usize;
        &self.array_items[s..s + len as usize]
    }

    pub fn object_members(&self, start: u32, len: u32) -> &[JsonMember] {
        let s = start as usize;
        &self.object_members[s..s + len as usize]
    }

    pub fn strings(&self) -> &[u8] {
        &self.strings
    }

    pub fn string_bytes(&self, offset: u32, len: u32) -> &[u8] {
        let o = offset as usize;
        &self.strings[o..o + len as usize]
    }

    /// Reverse-order lookup matching `skjson::ObjectValue::find` (duplicate key policy: last wins).
    pub fn find_member(&self, obj_idx: u32, key: &[u8]) -> Option<u32> {
        let JsonNode::Object { start, len } = self.node(obj_idx)? else {
            return None;
        };
        let members = self.object_members(start, len);
        for m in members.iter().rev() {
            if self.string_bytes(m.key_offset, m.key_len) == key {
                return Some(m.value_idx);
            }
        }
        None
    }

    /// Serializes the root value matching `skjson::DOM::write` / `Value::toString`.
    pub fn to_json_bytes(&self) -> Vec<u8> {
        let mut w = JsonWriter::new();
        self.write_node(self.root_index(), &mut w);
        w.into_bytes()
    }

    pub fn write_node(&self, root_idx: u32, w: &mut JsonWriter) {
        enum Pending {
            Node(u32),
            Key(u32, u32),
            ArrayClose,
            ObjectClose,
            Comma,
            Colon,
        }

        let mut stack = vec![Pending::Node(root_idx)];
        while let Some(item) = stack.pop() {
            match item {
                Pending::ArrayClose => w.end_array(),
                Pending::ObjectClose => w.end_object(),
                Pending::Comma => w.comma(),
                Pending::Colon => w.colon(),
                Pending::Key(off, len) => w.write_string(self.string_bytes(off, len)),
                Pending::Node(idx) => match self.nodes[idx as usize] {
                    JsonNode::Null => w.write_null(),
                    JsonNode::Bool(b) => w.write_bool(b),
                    JsonNode::Int(i) => w.write_number(i as f64),
                    JsonNode::Float(f) => w.write_number(f as f64),
                    JsonNode::String { offset, len } => {
                        w.write_string(self.string_bytes(offset, len));
                    }
                    JsonNode::Array { start, len } => {
                        w.begin_array();
                        stack.push(Pending::ArrayClose);
                        let items = self.array_items(start, len);
                        for (i, &child) in items.iter().rev().enumerate() {
                            if i > 0 {
                                stack.push(Pending::Comma);
                            }
                            stack.push(Pending::Node(child));
                        }
                    }
                    JsonNode::Object { start, len } => {
                        w.begin_object();
                        stack.push(Pending::ObjectClose);
                        let members = self.object_members(start, len);
                        for (i, m) in members.iter().rev().enumerate() {
                            if i > 0 {
                                stack.push(Pending::Comma);
                            }
                            stack.push(Pending::Node(m.value_idx));
                            stack.push(Pending::Colon);
                            stack.push(Pending::Key(m.key_offset, m.key_len));
                        }
                    }
                },
            }
        }
    }
}

/// Incremental JSON writer matching `skjson::Write` in `SkJSONReader.cpp`.
///
/// Note: upstream Skia's `skjson::Write` writes string payloads directly between `"` quotes
/// without re-escaping, and formats numbers via `SkWStream::writeScalarAsText(static_cast<float>(v))`.
#[derive(Debug, Default, Clone)]
pub struct JsonWriter {
    buf: Vec<u8>,
}

impl JsonWriter {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn write_null(&mut self) {
        self.buf.extend_from_slice(b"null");
    }

    pub fn write_bool(&mut self, b: bool) {
        self.buf.extend_from_slice(if b { b"true" } else { b"false" });
    }

    pub fn write_number(&mut self, value: f64) {
        let mut num = [0u8; 64];
        let n = fmt_sk_scalar_stack(value as f32, &mut num);
        self.buf.extend_from_slice(&num[..n]);
    }

    pub fn write_string(&mut self, s: &[u8]) {
        self.buf.push(b'"');
        self.buf.extend_from_slice(s);
        self.buf.push(b'"');
    }

    pub fn begin_array(&mut self) {
        self.buf.push(b'[');
    }

    pub fn end_array(&mut self) {
        self.buf.push(b']');
    }

    pub fn begin_object(&mut self) {
        self.buf.push(b'{');
    }

    pub fn end_object(&mut self) {
        self.buf.push(b'}');
    }

    pub fn comma(&mut self) {
        self.buf.push(b',');
    }

    pub fn colon(&mut self) {
        self.buf.push(b':');
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

/// Formats a `skjson::NumberValue` (`f64` cast to `f32`) matching `SkWStream::writeScalarAsText`.
pub fn format_json_number(value: f64) -> Vec<u8> {
    format_sk_scalar(value as f32)
}

/// Packs an inline short string (`len <= 6`) into Skia's 8-byte `skjson::Value` layout
/// (`Tag::kShortString == 0` in byte 0, string bytes in `1..1+len`, NUL-padded to byte 7).
pub fn pack_short_string(src: &[u8]) -> Option<[u8; 8]> {
    if src.len() > 6 {
        return None;
    }
    let mut out = [0u8; 8];
    out[1..1 + src.len()].copy_from_slice(src);
    Some(out)
}

/// Reverse-search helper matching `skjson::ObjectValue::find` duplicate-key resolution.
pub fn reverse_find_key_index<'a, I>(keys: I, target: &[u8]) -> Option<usize>
where
    I: DoubleEndedIterator<Item = &'a [u8]> + ExactSizeIterator,
{
    for (idx, k) in keys.enumerate().rev() {
        if k == target {
            return Some(idx);
        }
    }
    None
}

// ============================================================================
// Streaming JSON sink & iterative parser matching `SkJSONReader.cpp`
// ============================================================================

/// Streaming sink for [`parse_json_with_sink`], allowing single-pass materialization directly
/// into a caller-managed arena (such as Skia's `SkArenaAlloc`) without building an intermediate
/// [`JsonDom`].
pub trait JsonSink {
    /// Fixed-size value handle stored on the parser's open-scope stack (for example, `[u8; 8]`
    /// for `skjson::Value`).
    type Value: Copy;

    fn null_value(&mut self) -> Self::Value;
    fn bool_value(&mut self, b: bool) -> Self::Value;
    fn int_value(&mut self, v: i32) -> Self::Value;
    fn float_value(&mut self, v: f32) -> Self::Value;
    fn string_value(&mut self, s: &[u8]) -> Self::Value;
    fn object_key(&mut self, s: &[u8]) -> Self::Value {
        self.string_value(s)
    }
    fn array_value(&mut self, items: &[Self::Value]) -> Self::Value;
    /// `kv_pairs` has even length (`2 * member_count`), laid out as `[key0, val0, key1, val1, ...]`.
    fn object_value(&mut self, kv_pairs: &[Self::Value]) -> Self::Value;
}

#[derive(Clone, Copy)]
struct Scope {
    start: usize,
    is_object: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseStep {
    ObjectStart,
    ObjectKey,
    ArrayStart,
    Value,
    PostValue,
    PopObject,
    PopArray,
    PopCommon,
}

#[derive(Clone, Copy)]
enum ParsedNumber {
    Int(i32),
    Float(f32),
}

#[inline]
fn hex_nibble(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

fn parse_hex4(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 4 {
        return None;
    }
    let h0 = hex_nibble(bytes[0])?;
    let h1 = hex_nibble(bytes[1])?;
    let h2 = hex_nibble(bytes[2])?;
    let h3 = hex_nibble(bytes[3])?;
    Some((h0 << 12) | (h1 << 8) | (h2 << 4) | h3)
}

struct StreamParser<'a, 's, S: JsonSink> {
    buf: &'a [u8],
    stop: usize, // index of last non-ws byte (guaranteed '}' or ']')
    sink: &'s mut S,
    /// Pending values for currently-open ancestor scopes only (never retains the full DOM).
    value_stack: Vec<S::Value>,
    scopes: Vec<Scope>,
    /// Lazily allocated scratch buffer for strings containing escape sequences.
    unescape_buf: Vec<u8>,
}

impl<'a, 's, S: JsonSink> StreamParser<'a, 's, S> {
    fn new(buf: &'a [u8], stop: usize, sink: &'s mut S) -> Self {
        let stack_cap = (buf.len() / 8).clamp(8, 256);
        let scope_cap = (buf.len() / 32).clamp(4, 32);
        Self {
            buf,
            stop,
            sink,
            value_stack: Vec::with_capacity(stack_cap),
            scopes: Vec::with_capacity(scope_cap),
            unescape_buf: Vec::new(),
        }
    }

    #[inline]
    fn skip_ws(&self, mut p: usize) -> usize {
        if p > self.stop || !is_ws(self.buf[p]) {
            return p;
        }
        p += 1;
        if p > self.stop {
            return p;
        }
        p + skip_ws_slice_scalar(&self.buf[p..=self.stop])
    }

    fn unescape_string(&mut self, start: usize, end: usize) -> bool {
        self.unescape_buf.clear();
        let bytes = &self.buf[start..end];
        let mut i = 0usize;
        while i < bytes.len() {
            let Some(rel_bs) = find_first_backslash(&bytes[i..]) else {
                self.unescape_buf.extend_from_slice(&bytes[i..]);
                return true;
            };
            if rel_bs > 0 {
                self.unescape_buf.extend_from_slice(&bytes[i..i + rel_bs]);
            }
            i += rel_bs + 1;
            if i >= bytes.len() {
                return false;
            }
            match bytes[i] {
                b'"' => {
                    self.unescape_buf.push(b'"');
                    i += 1;
                }
                b'\\' => {
                    self.unescape_buf.push(b'\\');
                    i += 1;
                }
                b'/' => {
                    self.unescape_buf.push(b'/');
                    i += 1;
                }
                b'b' => {
                    self.unescape_buf.push(0x08);
                    i += 1;
                }
                b'f' => {
                    self.unescape_buf.push(0x0C);
                    i += 1;
                }
                b'n' => {
                    self.unescape_buf.push(b'\n');
                    i += 1;
                }
                b'r' => {
                    self.unescape_buf.push(b'\r');
                    i += 1;
                }
                b't' => {
                    self.unescape_buf.push(b'\t');
                    i += 1;
                }
                b'u' => {
                    if i + 4 >= bytes.len() {
                        return false;
                    }
                    let Some(mut codepoint) = parse_hex4(&bytes[i + 1..i + 5]) else {
                        return false;
                    };
                    i += 5;

                    // Combine valid UTF-16 surrogate pairs (\uD800..=\uDBFF followed by \uDC00..=\uDFFF).
                    if (0xD800..=0xDBFF).contains(&codepoint)
                        && i + 6 <= bytes.len()
                        && bytes[i] == b'\\'
                        && bytes[i + 1] == b'u'
                    {
                        if let Some(low) = parse_hex4(&bytes[i + 2..i + 6]) {
                            if (0xDC00..=0xDFFF).contains(&low) {
                                codepoint =
                                    0x10000 + ((codepoint - 0xD800) << 10) + (low - 0xDC00);
                                i += 6;
                            }
                        }
                    }

                    let mut utf8 = [0u8; 4];
                    let n = sk_utf_to_utf8(codepoint, &mut utf8);
                    self.unescape_buf.extend_from_slice(&utf8[..n]);
                }
                _ => return false,
            }
        }
        true
    }

    fn match_string_into(&mut self, start_quote: usize, is_key: bool) -> Result<usize, JsonError> {
        debug_assert_eq!(self.buf[start_quote], b'"');
        let s_begin = start_quote + 1;
        let mut p = s_begin;
        let mut requires_unescape = false;

        while p <= self.stop {
            let Some(rel) = find_first_string_special(&self.buf[p..=self.stop]) else {
                break;
            };
            p += rel;
            let b = self.buf[p];
            if b == b'"' {
                let val = if !requires_unescape {
                    let bytes = &self.buf[s_begin..p];
                    if is_key {
                        self.sink.object_key(bytes)
                    } else {
                        self.sink.string_value(bytes)
                    }
                } else {
                    if !self.unescape_string(s_begin, p) {
                        return Err(JsonError {
                            offset: start_quote,
                            message: "invalid string",
                        });
                    }
                    if is_key {
                        self.sink.object_key(&self.unescape_buf)
                    } else {
                        self.sink.string_value(&self.unescape_buf)
                    }
                };
                self.value_stack.push(val);
                return Ok(p + 1);
            }
            if b == b'\\' {
                requires_unescape = true;
                if p >= self.stop {
                    break;
                }
                p += 1; // skip escaped char so \" doesn't terminate loop prematurely
                if p == self.stop {
                    // Escaped character is the very last byte of input (no closing quote).
                    break;
                }
                p += 1;
                continue;
            }
            // Control character (0x00..=0x1F) inside string -> invalid.
            break;
        }

        Err(JsonError {
            offset: start_quote,
            message: "invalid string",
        })
    }

    fn match_true(&mut self, p: usize) -> Result<usize, JsonError> {
        if p + 3 <= self.stop
            && self.buf[p + 1] == b'r'
            && self.buf[p + 2] == b'u'
            && self.buf[p + 3] == b'e'
        {
            let val = self.sink.bool_value(true);
            self.value_stack.push(val);
            Ok(p + 4)
        } else {
            Err(JsonError {
                offset: p,
                message: "invalid token",
            })
        }
    }

    fn match_false(&mut self, p: usize) -> Result<usize, JsonError> {
        if p + 4 <= self.stop
            && self.buf[p + 1] == b'a'
            && self.buf[p + 2] == b'l'
            && self.buf[p + 3] == b's'
            && self.buf[p + 4] == b'e'
        {
            let val = self.sink.bool_value(false);
            self.value_stack.push(val);
            Ok(p + 5)
        } else {
            Err(JsonError {
                offset: p,
                message: "invalid token",
            })
        }
    }

    fn match_null(&mut self, p: usize) -> Result<usize, JsonError> {
        if p + 3 <= self.stop
            && self.buf[p + 1] == b'u'
            && self.buf[p + 2] == b'l'
            && self.buf[p + 3] == b'l'
        {
            let val = self.sink.null_value();
            self.value_stack.push(val);
            Ok(p + 4)
        } else {
            Err(JsonError {
                offset: p,
                message: "invalid token",
            })
        }
    }

    fn match_fast_float_decimal_part(
        &self,
        mut p: usize,
        sign: i32,
        mut f: f32,
        mut exp: i32,
    ) -> Option<(ParsedNumber, usize)> {
        while p <= self.stop && is_digit(self.buf[p]) {
            f = f * 10.0 + (self.buf[p] - b'0') as f32;
            exp -= 1;
            p += 1;
        }
        let scale = pow10_neg(exp);
        if (p <= self.stop && is_numeric(self.buf[p])) || scale == 0.0 || !f.is_finite() {
            return None;
        }
        Some((ParsedNumber::Float((sign as f32) * f * scale), p))
    }

    fn match_fast_float_part(
        &self,
        mut p: usize,
        sign: i32,
        mut f: f32,
    ) -> Option<(ParsedNumber, usize)> {
        while p <= self.stop && is_digit(self.buf[p]) {
            f = f * 10.0 + (self.buf[p] - b'0') as f32;
            p += 1;
        }
        if p > self.stop || !is_numeric(self.buf[p]) {
            if !f.is_finite() {
                return None;
            }
            return Some((ParsedNumber::Float((sign as f32) * f), p));
        }
        if self.buf[p] == b'.' {
            self.match_fast_float_decimal_part(p + 1, sign, f, 0)
        } else {
            None
        }
    }

    fn match_fast_32_or_float(&self, mut p: usize) -> Option<(ParsedNumber, usize)> {
        const MAX_INT32: i32 = (i32::MAX - 9) / 10; // 214748363

        let mut sign = 1i32;
        if p <= self.stop && self.buf[p] == b'-' {
            sign = -1;
            p += 1;
        }

        let digits_start = p;
        let mut n32 = 0i32;
        if p <= self.stop && is_digit(self.buf[p]) {
            n32 = (self.buf[p] - b'0') as i32;
            p += 1;
            while p <= self.stop && is_digit(self.buf[p]) && n32 <= MAX_INT32 {
                n32 = n32 * 10 + (self.buf[p] - b'0') as i32;
                p += 1;
            }
        }

        if p > self.stop || !is_numeric(self.buf[p]) {
            if p > digits_start {
                return Some((ParsedNumber::Int(sign * n32), p));
            }
            return None;
        }

        if self.buf[p] == b'.' {
            p += 1;
            let decimals_start = p;
            let mut exp = 0i32;
            while p <= self.stop && is_digit(self.buf[p]) && n32 <= MAX_INT32 {
                n32 = n32 * 10 + (self.buf[p] - b'0') as i32;
                exp -= 1;
                p += 1;
            }

            if p > self.stop || !is_numeric(self.buf[p]) {
                if p > decimals_start {
                    let val = (sign as f32) * (n32 as f32) * pow10_neg(exp);
                    return Some((ParsedNumber::Float(val), p));
                }
                return None;
            }

            if n32 > MAX_INT32 {
                return self.match_fast_float_decimal_part(p, sign, n32 as f32, exp);
            }
        }

        self.match_fast_float_part(p, sign, n32 as f32)
    }

    fn match_slow_float(&self, start: usize) -> Option<(ParsedNumber, usize)> {
        let mut p = start;
        if p <= self.stop && self.buf[p] == b'-' {
            p += 1;
        }
        let mut has_digits = false;
        while p <= self.stop && is_digit(self.buf[p]) {
            has_digits = true;
            p += 1;
        }
        if p <= self.stop && self.buf[p] == b'.' {
            p += 1;
            while p <= self.stop && is_digit(self.buf[p]) {
                has_digits = true;
                p += 1;
            }
        }
        if !has_digits {
            return None;
        }
        let before_exp = p;
        if p <= self.stop && (self.buf[p] == b'e' || self.buf[p] == b'E') {
            p += 1;
            if p <= self.stop && (self.buf[p] == b'+' || self.buf[p] == b'-') {
                p += 1;
            }
            let exp_start = p;
            while p <= self.stop && is_digit(self.buf[p]) {
                p += 1;
            }
            if p == exp_start {
                p = before_exp;
            }
        }
        let s = std::str::from_utf8(&self.buf[start..p]).ok()?;
        let f: f32 = s.parse().ok()?;
        if !f.is_finite() {
            return None;
        }
        Some((ParsedNumber::Float(f), p))
    }

    fn match_number(&mut self, p: usize) -> Result<usize, JsonError> {
        let parsed = self
            .match_fast_32_or_float(p)
            .or_else(|| self.match_slow_float(p));
        match parsed {
            Some((ParsedNumber::Int(i), next)) => {
                let val = self.sink.int_value(i);
                self.value_stack.push(val);
                Ok(next)
            }
            Some((ParsedNumber::Float(f), next)) => {
                let val = self.sink.float_value(f);
                self.value_stack.push(val);
                Ok(next)
            }
            None => Err(JsonError {
                offset: p,
                message: "invalid numeric token",
            }),
        }
    }

    fn run(mut self, mut p: usize, initial_step: ParseStep) -> Result<S::Value, JsonError> {
        let mut step = initial_step;

        loop {
            match step {
                ParseStep::ObjectStart => {
                    debug_assert_eq!(self.buf[p], b'{');
                    p = self.skip_ws(p + 1);
                    self.scopes.push(Scope {
                        start: self.value_stack.len(),
                        is_object: true,
                    });
                    if p <= self.stop && self.buf[p] == b'}' {
                        step = ParseStep::PopObject;
                    } else {
                        step = ParseStep::ObjectKey;
                    }
                }
                ParseStep::ObjectKey => {
                    p = self.skip_ws(p);
                    if p > self.stop || self.buf[p] != b'"' {
                        return Err(JsonError {
                            offset: p,
                            message: "expected object key",
                        });
                    }
                    let next_p = self.match_string_into(p, true)?;
                    p = self.skip_ws(next_p);
                    if p > self.stop || self.buf[p] != b':' {
                        return Err(JsonError {
                            offset: p,
                            message: "expected ':' separator",
                        });
                    }
                    p += 1;
                    step = ParseStep::Value;
                }
                ParseStep::ArrayStart => {
                    debug_assert_eq!(self.buf[p], b'[');
                    p = self.skip_ws(p + 1);
                    self.scopes.push(Scope {
                        start: self.value_stack.len(),
                        is_object: false,
                    });
                    if p <= self.stop && self.buf[p] == b']' {
                        step = ParseStep::PopArray;
                    } else {
                        step = ParseStep::Value;
                    }
                }
                ParseStep::Value => {
                    p = self.skip_ws(p);
                    if p > self.stop {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected input end",
                        });
                    }
                    match self.buf[p] {
                        0 => {
                            return Err(JsonError {
                                offset: p,
                                message: "unexpected input end",
                            });
                        }
                        b'"' => {
                            p = self.match_string_into(p, false)?;
                            step = ParseStep::PostValue;
                        }
                        b'[' => {
                            step = ParseStep::ArrayStart;
                        }
                        b'{' => {
                            step = ParseStep::ObjectStart;
                        }
                        b'f' => {
                            p = self.match_false(p)?;
                            step = ParseStep::PostValue;
                        }
                        b'n' => {
                            p = self.match_null(p)?;
                            step = ParseStep::PostValue;
                        }
                        b't' => {
                            p = self.match_true(p)?;
                            step = ParseStep::PostValue;
                        }
                        _ => {
                            p = self.match_number(p)?;
                            step = ParseStep::PostValue;
                        }
                    }
                }
                ParseStep::PostValue => {
                    p = self.skip_ws(p);
                    if p > self.stop {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected end-of-input",
                        });
                    }
                    match self.buf[p] {
                        b',' => {
                            p += 1;
                            match self.scopes.last() {
                                Some(s) if s.is_object => step = ParseStep::ObjectKey,
                                Some(_) => step = ParseStep::Value,
                                None => {
                                    return Err(JsonError {
                                        offset: p,
                                        message: "unexpected ',' at top level",
                                    });
                                }
                            }
                        }
                        b']' => step = ParseStep::PopArray,
                        b'}' => step = ParseStep::PopObject,
                        _ => {
                            return Err(JsonError {
                                offset: p.saturating_sub(1),
                                message: "unexpected value-trailing token",
                            });
                        }
                    }
                }
                ParseStep::PopObject => match self.scopes.pop() {
                    Some(Scope {
                        start,
                        is_object: true,
                    }) => {
                        let val = self.sink.object_value(&self.value_stack[start..]);
                        self.value_stack.truncate(start);
                        self.value_stack.push(val);
                        step = ParseStep::PopCommon;
                    }
                    _ => {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected object terminator",
                        });
                    }
                },
                ParseStep::PopArray => match self.scopes.pop() {
                    Some(Scope {
                        start,
                        is_object: false,
                    }) => {
                        let val = self.sink.array_value(&self.value_stack[start..]);
                        self.value_stack.truncate(start);
                        self.value_stack.push(val);
                        step = ParseStep::PopCommon;
                    }
                    _ => {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected array terminator",
                        });
                    }
                },
                ParseStep::PopCommon => {
                    if self.scopes.is_empty() {
                        if p == self.stop {
                            debug_assert_eq!(self.value_stack.len(), 1);
                            return Ok(self.value_stack[0]);
                        }
                        return Err(JsonError {
                            offset: p + 1,
                            message: "trailing root garbage",
                        });
                    }
                    if p == self.stop {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected end-of-input",
                        });
                    }
                    p += 1;
                    step = ParseStep::PostValue;
                }
            }
        }
    }
}

/// Parses JSON input in a single streaming pass directly into `sink`, matching
/// `skjson::DOM::DOM(const char*, size_t)` without constructing an intermediate [`JsonDom`].
///
/// Only top-level objects (`{...}`) and arrays (`[...]`) are accepted, matching Skia's `skjson`.
pub fn parse_json_with_sink<S: JsonSink>(
    input: &[u8],
    sink: &mut S,
) -> Result<S::Value, JsonError> {
    if input.is_empty() {
        return Err(JsonError {
            offset: 0,
            message: "invalid empty input",
        });
    }

    let mut stop = input.len() - 1;
    while stop > 0 && is_ws(input[stop]) {
        stop -= 1;
    }

    if !is_eoscope(input[stop]) {
        return Err(JsonError {
            offset: stop,
            message: "invalid top-level value",
        });
    }

    let mut p = 0usize;
    while p <= stop && is_ws(input[p]) {
        p += 1;
    }
    if p > stop {
        return Err(JsonError {
            offset: p,
            message: "invalid top-level value",
        });
    }

    let initial = match input[p] {
        b'{' => ParseStep::ObjectStart,
        b'[' => ParseStep::ArrayStart,
        _ => {
            return Err(JsonError {
                offset: p,
                message: "invalid top-level value",
            });
        }
    };

    StreamParser::new(input, stop, sink).run(p, initial)
}

/// Safe AVX2-accelerated (`32 B/iter`) streaming JSON parser, bit-exact with
/// [`parse_json_with_sink`]. Dispatched from `skia-rs-ffi` when AVX2 is detected at runtime.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn parse_json_with_sink_avx2<S: JsonSink>(
    input: &[u8],
    sink: &mut S,
) -> Result<S::Value, JsonError> {
    if input.is_empty() {
        return Err(JsonError {
            offset: 0,
            message: "invalid empty input",
        });
    }

    let mut stop = input.len() - 1;
    while stop > 0 && is_ws(input[stop]) {
        stop -= 1;
    }

    if !is_eoscope(input[stop]) {
        return Err(JsonError {
            offset: stop,
            message: "invalid top-level value",
        });
    }

    let p = skip_ws_slice_avx2(&input[..=stop]);
    if p > stop {
        return Err(JsonError {
            offset: p,
            message: "invalid top-level value",
        });
    }

    let initial = match input[p] {
        b'{' => ParseStep::ObjectStart,
        b'[' => ParseStep::ArrayStart,
        _ => {
            return Err(JsonError {
                offset: p,
                message: "invalid top-level value",
            });
        }
    };

    StreamParser::new(input, stop, sink).run_avx2(p, initial)
}

#[cfg(target_arch = "x86_64")]
impl<'a, 's, S: JsonSink> StreamParser<'a, 's, S> {
    #[inline]
    #[target_feature(enable = "avx2")]
    fn skip_ws_avx2(&self, mut p: usize) -> usize {
        if p > self.stop || !is_ws(self.buf[p]) {
            return p;
        }
        p += 1;
        if p > self.stop || !is_ws(self.buf[p]) {
            return p;
        }
        p += 1;
        if p > self.stop {
            return p;
        }
        p + skip_ws_slice_avx2(&self.buf[p..=self.stop])
    }

    #[target_feature(enable = "avx2")]
    fn unescape_string_avx2(&mut self, start: usize, end: usize) -> bool {
        self.unescape_buf.clear();
        let bytes = &self.buf[start..end];
        let mut i = 0usize;
        while i < bytes.len() {
            let Some(rel_bs) = find_first_backslash_avx2(&bytes[i..]) else {
                self.unescape_buf.extend_from_slice(&bytes[i..]);
                return true;
            };
            if rel_bs > 0 {
                self.unescape_buf.extend_from_slice(&bytes[i..i + rel_bs]);
            }
            i += rel_bs + 1;
            if i >= bytes.len() {
                return false;
            }
            match bytes[i] {
                b'"' => {
                    self.unescape_buf.push(b'"');
                    i += 1;
                }
                b'\\' => {
                    self.unescape_buf.push(b'\\');
                    i += 1;
                }
                b'/' => {
                    self.unescape_buf.push(b'/');
                    i += 1;
                }
                b'b' => {
                    self.unescape_buf.push(0x08);
                    i += 1;
                }
                b'f' => {
                    self.unescape_buf.push(0x0C);
                    i += 1;
                }
                b'n' => {
                    self.unescape_buf.push(b'\n');
                    i += 1;
                }
                b'r' => {
                    self.unescape_buf.push(b'\r');
                    i += 1;
                }
                b't' => {
                    self.unescape_buf.push(b'\t');
                    i += 1;
                }
                b'u' => {
                    if i + 4 >= bytes.len() {
                        return false;
                    }
                    let Some(mut codepoint) = parse_hex4(&bytes[i + 1..i + 5]) else {
                        return false;
                    };
                    i += 5;
                    if (0xD800..=0xDBFF).contains(&codepoint)
                        && i + 6 <= bytes.len()
                        && bytes[i] == b'\\'
                        && bytes[i + 1] == b'u'
                    {
                        if let Some(low) = parse_hex4(&bytes[i + 2..i + 6]) {
                            if (0xDC00..=0xDFFF).contains(&low) {
                                codepoint =
                                    0x10000 + ((codepoint - 0xD800) << 10) + (low - 0xDC00);
                                i += 6;
                            }
                        }
                    }
                    let mut utf8 = [0u8; 4];
                    let n = sk_utf_to_utf8(codepoint, &mut utf8);
                    self.unescape_buf.extend_from_slice(&utf8[..n]);
                }
                _ => return false,
            }
        }
        true
    }

    #[target_feature(enable = "avx2")]
    fn match_string_into_avx2(
        &mut self,
        start_quote: usize,
        is_key: bool,
    ) -> Result<usize, JsonError> {
        debug_assert_eq!(self.buf[start_quote], b'"');
        let s_begin = start_quote + 1;
        let mut p = s_begin;
        let mut requires_unescape = false;

        while p <= self.stop {
            let Some(rel) = find_first_string_special_avx2(&self.buf[p..=self.stop]) else {
                break;
            };
            p += rel;
            let b = self.buf[p];
            if b == b'"' {
                let val = if !requires_unescape {
                    let bytes = &self.buf[s_begin..p];
                    if is_key {
                        self.sink.object_key(bytes)
                    } else {
                        self.sink.string_value(bytes)
                    }
                } else {
                    if !self.unescape_string_avx2(s_begin, p) {
                        return Err(JsonError {
                            offset: start_quote,
                            message: "invalid string",
                        });
                    }
                    if is_key {
                        self.sink.object_key(&self.unescape_buf)
                    } else {
                        self.sink.string_value(&self.unescape_buf)
                    }
                };
                self.value_stack.push(val);
                return Ok(p + 1);
            }
            if b == b'\\' {
                requires_unescape = true;
                if p >= self.stop {
                    break;
                }
                p += 1;
                if p == self.stop {
                    break;
                }
                p += 1;
                continue;
            }
            break;
        }

        Err(JsonError {
            offset: start_quote,
            message: "invalid string",
        })
    }

    #[target_feature(enable = "avx2")]
    fn run_avx2(mut self, mut p: usize, initial_step: ParseStep) -> Result<S::Value, JsonError> {
        let mut step = initial_step;

        loop {
            match step {
                ParseStep::ObjectStart => {
                    debug_assert_eq!(self.buf[p], b'{');
                    p = self.skip_ws_avx2(p + 1);
                    self.scopes.push(Scope {
                        start: self.value_stack.len(),
                        is_object: true,
                    });
                    if p <= self.stop && self.buf[p] == b'}' {
                        step = ParseStep::PopObject;
                    } else {
                        step = ParseStep::ObjectKey;
                    }
                }
                ParseStep::ObjectKey => {
                    p = self.skip_ws_avx2(p);
                    if p > self.stop || self.buf[p] != b'"' {
                        return Err(JsonError {
                            offset: p,
                            message: "expected object key",
                        });
                    }
                    let next_p = self.match_string_into_avx2(p, true)?;
                    p = self.skip_ws_avx2(next_p);
                    if p > self.stop || self.buf[p] != b':' {
                        return Err(JsonError {
                            offset: p,
                            message: "expected ':' separator",
                        });
                    }
                    p += 1;
                    step = ParseStep::Value;
                }
                ParseStep::ArrayStart => {
                    debug_assert_eq!(self.buf[p], b'[');
                    p = self.skip_ws_avx2(p + 1);
                    self.scopes.push(Scope {
                        start: self.value_stack.len(),
                        is_object: false,
                    });
                    if p <= self.stop && self.buf[p] == b']' {
                        step = ParseStep::PopArray;
                    } else {
                        step = ParseStep::Value;
                    }
                }
                ParseStep::Value => {
                    p = self.skip_ws_avx2(p);
                    if p > self.stop {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected input end",
                        });
                    }
                    match self.buf[p] {
                        0 => {
                            return Err(JsonError {
                                offset: p,
                                message: "unexpected input end",
                            });
                        }
                        b'"' => {
                            p = self.match_string_into_avx2(p, false)?;
                            step = ParseStep::PostValue;
                        }
                        b'[' => step = ParseStep::ArrayStart,
                        b'{' => step = ParseStep::ObjectStart,
                        b'f' => {
                            p = self.match_false(p)?;
                            step = ParseStep::PostValue;
                        }
                        b'n' => {
                            p = self.match_null(p)?;
                            step = ParseStep::PostValue;
                        }
                        b't' => {
                            p = self.match_true(p)?;
                            step = ParseStep::PostValue;
                        }
                        _ => {
                            p = self.match_number(p)?;
                            step = ParseStep::PostValue;
                        }
                    }
                }
                ParseStep::PostValue => {
                    p = self.skip_ws_avx2(p);
                    if p > self.stop {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected end-of-input",
                        });
                    }
                    match self.buf[p] {
                        b',' => {
                            p += 1;
                            match self.scopes.last() {
                                Some(s) if s.is_object => step = ParseStep::ObjectKey,
                                Some(_) => step = ParseStep::Value,
                                None => {
                                    return Err(JsonError {
                                        offset: p,
                                        message: "unexpected ',' at top level",
                                    });
                                }
                            }
                        }
                        b']' => step = ParseStep::PopArray,
                        b'}' => step = ParseStep::PopObject,
                        _ => {
                            return Err(JsonError {
                                offset: p.saturating_sub(1),
                                message: "unexpected value-trailing token",
                            });
                        }
                    }
                }
                ParseStep::PopObject => match self.scopes.pop() {
                    Some(Scope {
                        start,
                        is_object: true,
                    }) => {
                        let val = self.sink.object_value(&self.value_stack[start..]);
                        self.value_stack.truncate(start);
                        self.value_stack.push(val);
                        step = ParseStep::PopCommon;
                    }
                    _ => {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected object terminator",
                        });
                    }
                },
                ParseStep::PopArray => match self.scopes.pop() {
                    Some(Scope {
                        start,
                        is_object: false,
                    }) => {
                        let val = self.sink.array_value(&self.value_stack[start..]);
                        self.value_stack.truncate(start);
                        self.value_stack.push(val);
                        step = ParseStep::PopCommon;
                    }
                    _ => {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected array terminator",
                        });
                    }
                },
                ParseStep::PopCommon => {
                    if self.scopes.is_empty() {
                        if p == self.stop {
                            debug_assert_eq!(self.value_stack.len(), 1);
                            return Ok(self.value_stack[0]);
                        }
                        return Err(JsonError {
                            offset: p + 1,
                            message: "trailing root garbage",
                        });
                    }
                    if p == self.stop {
                        return Err(JsonError {
                            offset: p,
                            message: "unexpected end-of-input",
                        });
                    }
                    p += 1;
                    step = ParseStep::PostValue;
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum DomSlot {
    Node(u32),
    Key(u32, u32),
}

struct DomSink {
    nodes: Vec<JsonNode>,
    array_items: Vec<u32>,
    object_members: Vec<JsonMember>,
    strings: Vec<u8>,
}

impl DomSink {
    fn intern_string(&mut self, bytes: &[u8]) -> (u32, u32) {
        let offset = self.strings.len() as u32;
        let len = bytes.len() as u32;
        self.strings.extend_from_slice(bytes);
        self.strings.push(0);
        (offset, len)
    }

    fn push_node(&mut self, node: JsonNode) -> DomSlot {
        let idx = self.nodes.len() as u32;
        self.nodes.push(node);
        DomSlot::Node(idx)
    }
}

impl JsonSink for DomSink {
    type Value = DomSlot;

    fn null_value(&mut self) -> DomSlot {
        self.push_node(JsonNode::Null)
    }

    fn bool_value(&mut self, b: bool) -> DomSlot {
        self.push_node(JsonNode::Bool(b))
    }

    fn int_value(&mut self, v: i32) -> DomSlot {
        self.push_node(JsonNode::Int(v))
    }

    fn float_value(&mut self, v: f32) -> DomSlot {
        self.push_node(JsonNode::Float(v))
    }

    fn string_value(&mut self, s: &[u8]) -> DomSlot {
        let (offset, len) = self.intern_string(s);
        self.push_node(JsonNode::String { offset, len })
    }

    fn object_key(&mut self, s: &[u8]) -> DomSlot {
        let (offset, len) = self.intern_string(s);
        DomSlot::Key(offset, len)
    }

    fn array_value(&mut self, items: &[DomSlot]) -> DomSlot {
        let start = self.array_items.len() as u32;
        for &slot in items {
            if let DomSlot::Node(idx) = slot {
                self.array_items.push(idx);
            }
        }
        let len = self.array_items.len() as u32 - start;
        self.push_node(JsonNode::Array { start, len })
    }

    fn object_value(&mut self, kv_pairs: &[DomSlot]) -> DomSlot {
        let start = self.object_members.len() as u32;
        let mut iter = kv_pairs.chunks_exact(2);
        for pair in &mut iter {
            if let (DomSlot::Key(key_offset, key_len), DomSlot::Node(value_idx)) =
                (pair[0], pair[1])
            {
                self.object_members.push(JsonMember {
                    key_offset,
                    key_len,
                    value_idx,
                });
            }
        }
        debug_assert!(iter.remainder().is_empty());
        let len = self.object_members.len() as u32 - start;
        self.push_node(JsonNode::Object { start, len })
    }
}

/// Parses JSON input matching `skjson::DOM::DOM(const char*, size_t)`.
///
/// Only top-level objects (`{...}`) and arrays (`[...]`) are accepted, matching Skia's `skjson`.
pub fn parse_json(input: &[u8]) -> Result<JsonDom, JsonError> {
    let mut sink = DomSink {
        nodes: Vec::with_capacity(64),
        array_items: Vec::with_capacity(64),
        object_members: Vec::with_capacity(64),
        strings: Vec::with_capacity(256),
    };
    let root = parse_json_with_sink(input, &mut sink)?;
    debug_assert!(matches!(root, DomSlot::Node(i) if i as usize + 1 == sink.nodes.len()));
    Ok(JsonDom {
        nodes: sink.nodes,
        array_items: sink.array_items,
        object_members: sink.object_members,
        strings: sink.strings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_parse_invalid_cases_from_skia_test() {
        let invalid: &[&[u8]] = &[
            b"",
            b"[",
            b"]",
            b"[[]",
            b"[]]",
            b"[]f",
            b"{",
            b"}",
            b"{{}",
            b"{}}",
            b"{}f",
            b"{]",
            b"[}",
            b"{\"}" ,
            b"[\"]",
            b"1",
            b"true",
            b"false",
            b"null",
            b"[nulll]",
            b"[false2]",
            b"[true:]",
            b"[1 2]",
            b"[1,,2]",
            b"[1,2,]",
            b"[,1,2]",
            b"[ \"foo",
            b"[ \"fo\0o\" ]",
            b"{\"\":{}",
            b"{ null }",
            b"{ \"k\" : }",
            b"{ : null }",
            b"{ \"k\" : : null }",
            b"{ \"k\" : null , }",
            b"{ \"k\" : null \"k\" : 1 }",
            br#"[\"#,
            br#"[\]"#,
            br#"[\"]"#,
            br#"["\z"]"#,
            br#"["\u"]"#,
            br#"["\u0"]"#,
            br#"["\u00"]"#,
            br#"["\u000"]"#,
        ];

        for &case in invalid {
            assert!(
                parse_json(case).is_err(),
                "expected error for {:?}",
                String::from_utf8_lossy(case)
            );
        }
    }

    #[test]
    fn json_parse_valid_roundtrip_from_skia_test() {
        let valid: &[(&[u8], &[u8])] = &[
            (b"[]", b"[]"),
            (b" \n\r\t [ \n\r\t ] \n\r\t ", b"[]"),
            (b"[[]]", b"[[]]"),
            (b"[ null ]", b"[null]"),
            (b"[ true ]", b"[true]"),
            (b"[ false ]", b"[false]"),
            (b"[ 0 ]", b"[0]"),
            (b"[ 1 ]", b"[1]"),
            (b"[ 1.248 ]", b"[1.248]"),
            (b"[ \"\" ]", b"[\"\"]"),
            (b"[ \"foo{bar}baz\" ]", b"[\"foo{bar}baz\"]"),
            (b"[ \" f o o \" ]", b"[\" f o o \"]"),
            (b"[ \"123456\" ]", b"[\"123456\"]"),
            (b"[ \"1234567\" ]", b"[\"1234567\"]"),
            (b"[ \"12345678\" ]", b"[\"12345678\"]"),
            (b"[ \"123456789\" ]", b"[\"123456789\"]"),
            (b"[ null , true, false,0,12.8 ]", b"[null,true,false,0,12.8]"),
            (b"{}", b"{}"),
            (b" \n\r\t { \n\r\t } \n\r\t ", b"{}"),
            (b"{ \"k\" : null }", b"{\"k\":null}"),
            (b"{ \"foo{\" : \"bar}baz\" }", b"{\"foo{\":\"bar}baz\"}"),
            (b"{ \"k1\" : null, \"k2 \":0 }", b"{\"k1\":null,\"k2 \":0}"),
            (b"{ \"k1\" : null, \"k1\":0 }", b"{\"k1\":null,\"k1\":0}"),
            (br#"["\""]"#, b"[\"\"\"]"),
            (br#"["\\"]"#, b"[\"\\\"]"),
            (br#"["\/"]"#, b"[\"/\"]"),
            (br#"["\b"]"#, b"[\"\x08\"]"),
            (br#"["\f"]"#, b"[\"\x0C\"]"),
            (br#"["\n"]"#, b"[\"\n\"]"),
            (br#"["\r"]"#, b"[\"\r\"]"),
            (br#"["\t"]"#, b"[\"\t\"]"),
            (br#"["\u1234"]"#, "[\"\u{1234}\"]".as_bytes()),
            (br#"["foo\"bar"]"#, b"[\"foo\"bar\"]"),
            (br#"["foo\\bar"]"#, b"[\"foo\\bar\"]"),
            (br#"["foo\/bar"]"#, b"[\"foo/bar\"]"),
            (br#"["foo\u1234bar"]"#, "[\"foo\u{1234}bar\"]".as_bytes()),
        ];

        for &(input, expected) in valid {
            let dom = parse_json(input)
                .unwrap_or_else(|e| panic!("failed on {:?}: {:?}", String::from_utf8_lossy(input), e));
            assert_eq!(
                dom.to_json_bytes(),
                expected,
                "mismatch for {:?}",
                String::from_utf8_lossy(input)
            );
        }
    }

    #[test]
    fn json_numbers_scientific_and_long_decimals() {
        let cases: &[(&str, f32, f32)] = &[
            ("0", 0.0, 0.0),
            ("1", 1.0, 0.0),
            ("00000000", 0.0, 0.0),
            ("00000001", 1.0, 0.0),
            (".75", 0.75, 0.0),
            ("0.001", 0.001, 0.0),
            ("1.001", 1.001, 0.0),
            ("0.000001", 0.000001, 0.0),
            ("1.000001", 1.000001, 0.0),
            ("1000.000001", 1000.000001, 0.0),
            ("0.0000000001", 0.0000000001, 0.0),
            ("1.0000000001", 1.0000000001, 0.0),
            ("1000.0000000001", 1000.0000000001, 0.0),
            (
                "20.001111814444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444444473",
                20.001,
                0.001,
            ),
            ("1e0", 1.0, 0.0),
            ("1e1", 10.0, 0.0),
            ("1e+1", 10.0, 0.0),
            ("1e-1", 0.1, 0.0),
            ("-1e1", -10.0, 0.0),
            ("-1e-1", -0.1, 0.0),
            ("3.14e2", 314.0, 0.0),
            ("3.14e-2", 0.0314, 0.0),
            ("1.23E4", 12300.0, 0.0),
            ("1.23E-4", 0.000123, 0.0),
            ("0e0", 0.0, 0.0),
            ("5E+0", 5.0, 0.0),
            ("1.0e+2", 100.0, 0.0),
            ("2.5e-3", 0.0025, 0.0),
            ("9.99e10", 9.99e10, 0.0),
            ("-7.5E-5", -7.5e-5, 0.0),
        ];

        for &(num_str, expected, tol) in cases {
            let input = format!("{{ \"key\": {} }}", num_str);
            let dom = parse_json(input.as_bytes()).expect(num_str);
            let val_idx = dom.find_member(dom.root_index(), b"key").unwrap();
            let got = match dom.node(val_idx).unwrap() {
                JsonNode::Int(i) => i as f32,
                JsonNode::Float(f) => f,
                other => panic!("expected number for {}, got {:?}", num_str, other),
            };
            assert!(
                (got - expected).abs() <= tol,
                "for {}: got {}, expected {} (tol {})",
                num_str,
                got,
                expected,
                tol
            );
        }
    }

    #[test]
    fn json_unicode_surrogate_pairs_and_duplicates() {
        // UTF-16 surrogate pair for U+1F600 (😀)
        let dom = parse_json(br#"{"emoji":"\uD83D\uDE00","dup":1,"dup":"last"}"#).unwrap();
        let root = dom.root_index();
        let emoji_idx = dom.find_member(root, b"emoji").unwrap();
        match dom.node(emoji_idx).unwrap() {
            JsonNode::String { offset, len } => {
                assert_eq!(dom.string_bytes(offset, len), "😀".as_bytes());
            }
            _ => panic!("expected string"),
        }
        // Reverse duplicate key lookup: last value wins
        let dup_idx = dom.find_member(root, b"dup").unwrap();
        match dom.node(dup_idx).unwrap() {
            JsonNode::String { offset, len } => {
                assert_eq!(dom.string_bytes(offset, len), b"last");
            }
            _ => panic!("expected string"),
        }
    }

    #[test]
    fn json_deep_nesting_does_not_overflow_stack() {
        let depth = 500;
        let mut s = String::with_capacity(depth * 2 + 2);
        for _ in 0..depth {
            s.push('[');
        }
        s.push('1');
        for _ in 0..depth {
            s.push(']');
        }
        let dom = parse_json(s.as_bytes()).unwrap();
        assert_eq!(dom.to_json_bytes(), s.as_bytes());
    }

    #[test]
    fn pack_short_string_layout() {
        assert_eq!(pack_short_string(b""), Some([0, 0, 0, 0, 0, 0, 0, 0]));
        assert_eq!(
            pack_short_string(b"123456"),
            Some([0, b'1', b'2', b'3', b'4', b'5', b'6', 0])
        );
        assert_eq!(pack_short_string(b"1234567"), None);
    }

    #[test]
    fn json_nested_structure_and_int_boundaries() {
        let nested = br#"{ "k1" : null,
             "k2" : 0,
             "k3" : [
                        true,
                        { "kk1" : "foo" ,
                          "kk2" : "bar" ,
                          "kk3" : 1.28 ,
                          "kk4" : [ 42 ]
                        } ,
                        "boo" ,
                        null
                      ]
           }"#;
        let dom = parse_json(nested).unwrap();
        assert_eq!(
            dom.to_json_bytes(),
            br#"{"k1":null,"k2":0,"k3":[true,{"kk1":"foo","kk2":"bar","kk3":1.28,"kk4":[42]},"boo",null]}"#
        );

        // Int32 fast path vs float promotion and UTF-8 / unpaired surrogate handling
        let dom2 = parse_json(
            "{\"max_fast\":2147483639,\"big\":2147483648,\"neg_min\":-2147483648,\"utf8\":\"héllo\",\"lone\":\"\\uD800\"}"
                .as_bytes(),
        )
        .unwrap();
        let r = dom2.root_index();
        assert_eq!(
            dom2.node(dom2.find_member(r, b"max_fast").unwrap()),
            Some(JsonNode::Int(2_147_483_639))
        );
        assert!(matches!(
            dom2.node(dom2.find_member(r, b"big").unwrap()),
            Some(JsonNode::Float(_))
        ));
        assert!(matches!(
            dom2.node(dom2.find_member(r, b"neg_min").unwrap()),
            Some(JsonNode::Float(f)) if f == -2147483648.0f32
        ));
        match dom2.node(dom2.find_member(r, b"utf8").unwrap()).unwrap() {
            JsonNode::String { offset, len } => {
                assert_eq!(dom2.string_bytes(offset, len), "héllo".as_bytes());
            }
            _ => panic!("expected utf8 string"),
        }
        match dom2.node(dom2.find_member(r, b"lone").unwrap()).unwrap() {
            JsonNode::String { offset, len } => {
                // SkUTF::ToUTF8 encodes 0xD800 as 3 bytes [0xED, 0xA0, 0x80]
                assert_eq!(dom2.string_bytes(offset, len), &[0xED, 0xA0, 0x80]);
            }
            _ => panic!("expected lone surrogate string"),
        }

        let keys: [&[u8]; 3] = [b"a", b"b", b"a"];
        assert_eq!(reverse_find_key_index(keys.into_iter(), b"a"), Some(2));
        assert_eq!(reverse_find_key_index(keys.into_iter(), b"b"), Some(1));
        assert_eq!(reverse_find_key_index(keys.into_iter(), b"c"), None);
    }

    #[test]
    fn streaming_sink_direct_arena_matches_dom_and_avoids_short_string_allocs() {
        // Safe mock of SkArenaAlloc + skjson::Value tagged 8-byte layout using byte offsets.
        const TAG_SHORT_STR: u8 = 0;
        const TAG_NULL: u8 = 1;
        const TAG_BOOL: u8 = 2;
        const TAG_INT: u8 = 3;
        const TAG_FLOAT: u8 = 4;
        const TAG_STRING: u8 = 5;
        const TAG_ARRAY: u8 = 6;
        const TAG_OBJECT: u8 = 7;

        struct MockArenaSink {
            arena: Vec<u8>,
            short_string_hits: usize,
            long_string_allocs: usize,
        }

        impl MockArenaSink {
            fn alloc(&mut self, bytes: usize) -> usize {
                let aligned = (self.arena.len() + 7) & !7;
                self.arena.resize(aligned + bytes, 0);
                aligned
            }

            fn encode_off(tag: u8, off: usize) -> [u8; 8] {
                let mut out = [0u8; 8];
                out[0] = tag;
                out[4..8].copy_from_slice(&(off as u32).to_ne_bytes());
                out
            }

            fn decode_off(v: [u8; 8]) -> usize {
                u32::from_ne_bytes([v[4], v[5], v[6], v[7]]) as usize
            }

            fn serialize(&self, root: [u8; 8]) -> Vec<u8> {
                let mut w = JsonWriter::new();
                self.write_val(root, &mut w);
                w.into_bytes()
            }

            fn write_val(&self, v: [u8; 8], w: &mut JsonWriter) {
                match v[0] & 0x07 {
                    TAG_NULL => w.write_null(),
                    TAG_BOOL => w.write_bool(v[1] != 0),
                    TAG_INT => w.write_number(i32::from_ne_bytes([v[4], v[5], v[6], v[7]]) as f64),
                    TAG_FLOAT => {
                        w.write_number(f32::from_ne_bytes([v[4], v[5], v[6], v[7]]) as f64)
                    }
                    TAG_SHORT_STR => {
                        let n = v[1..].iter().position(|&c| c == 0).unwrap_or(7);
                        w.write_string(&v[1..1 + n]);
                    }
                    TAG_STRING => {
                        let off = Self::decode_off(v);
                        let len = usize::from_ne_bytes(self.arena[off..off + 8].try_into().unwrap());
                        w.write_string(&self.arena[off + 8..off + 8 + len]);
                    }
                    TAG_ARRAY => {
                        let off = Self::decode_off(v);
                        let len = usize::from_ne_bytes(self.arena[off..off + 8].try_into().unwrap());
                        w.begin_array();
                        for i in 0..len {
                            if i > 0 {
                                w.comma();
                            }
                            let item: [u8; 8] = self.arena[off + 8 + i * 8..off + 16 + i * 8]
                                .try_into()
                                .unwrap();
                            self.write_val(item, w);
                        }
                        w.end_array();
                    }
                    TAG_OBJECT => {
                        let off = Self::decode_off(v);
                        let len = usize::from_ne_bytes(self.arena[off..off + 8].try_into().unwrap());
                        w.begin_object();
                        for i in 0..len {
                            if i > 0 {
                                w.comma();
                            }
                            let base = off + 8 + i * 16;
                            let k: [u8; 8] = self.arena[base..base + 8].try_into().unwrap();
                            let val: [u8; 8] = self.arena[base + 8..base + 16].try_into().unwrap();
                            self.write_val(k, w);
                            w.colon();
                            self.write_val(val, w);
                        }
                        w.end_object();
                    }
                    _ => w.write_null(),
                }
            }
        }

        impl JsonSink for MockArenaSink {
            type Value = [u8; 8];

            fn null_value(&mut self) -> [u8; 8] {
                [TAG_NULL, 0, 0, 0, 0, 0, 0, 0]
            }

            fn bool_value(&mut self, b: bool) -> [u8; 8] {
                [TAG_BOOL, b as u8, 0, 0, 0, 0, 0, 0]
            }

            fn int_value(&mut self, v: i32) -> [u8; 8] {
                let mut out = [TAG_INT, 0, 0, 0, 0, 0, 0, 0];
                out[4..8].copy_from_slice(&v.to_ne_bytes());
                out
            }

            fn float_value(&mut self, v: f32) -> [u8; 8] {
                let mut out = [TAG_FLOAT, 0, 0, 0, 0, 0, 0, 0];
                out[4..8].copy_from_slice(&v.to_ne_bytes());
                out
            }

            fn string_value(&mut self, s: &[u8]) -> [u8; 8] {
                if let Some(packed) = pack_short_string(s) {
                    self.short_string_hits += 1;
                    return packed;
                }
                self.long_string_allocs += 1;
                let off = self.alloc(8 + s.len() + 1);
                self.arena[off..off + 8].copy_from_slice(&s.len().to_ne_bytes());
                self.arena[off + 8..off + 8 + s.len()].copy_from_slice(s);
                self.arena[off + 8 + s.len()] = 0;
                Self::encode_off(TAG_STRING, off)
            }

            fn array_value(&mut self, items: &[[u8; 8]]) -> [u8; 8] {
                let off = self.alloc(8 + items.len() * 8);
                self.arena[off..off + 8].copy_from_slice(&items.len().to_ne_bytes());
                for (i, item) in items.iter().enumerate() {
                    self.arena[off + 8 + i * 8..off + 16 + i * 8].copy_from_slice(item);
                }
                Self::encode_off(TAG_ARRAY, off)
            }

            fn object_value(&mut self, kv_pairs: &[[u8; 8]]) -> [u8; 8] {
                assert_eq!(kv_pairs.len() % 2, 0);
                let members = kv_pairs.len() / 2;
                let off = self.alloc(8 + members * 16);
                self.arena[off..off + 8].copy_from_slice(&members.to_ne_bytes());
                for (i, v) in kv_pairs.iter().enumerate() {
                    self.arena[off + 8 + i * 8..off + 16 + i * 8].copy_from_slice(v);
                }
                Self::encode_off(TAG_OBJECT, off)
            }
        }

        let sample = br#"{"v":"5.7.1","fr":60,"w":512,"h":512,"layers":[{"ty":4,"nm":"FractalNoiseSphere","ef":[{"mn":"ADBE Fractal Noise","ef":[]},{"mn":"CC Sphere","ef":[{"v":{"k":[1,2.5,true,false,null,"ok","long_value_string"]}}]}]}],"esc":"a\nb\uD83D\uDE00"}"#;
        let dom = parse_json(sample).unwrap();

        let mut sink = MockArenaSink {
            arena: Vec::new(),
            short_string_hits: 0,
            long_string_allocs: 0,
        };
        let root = parse_json_with_sink(sample, &mut sink).unwrap();
        assert_eq!(sink.serialize(root), dom.to_json_bytes());
        assert!(sink.short_string_hits >= 15);
        assert_eq!(sink.long_string_allocs, 5);
    }

    #[test]
    fn sse2_vs_scalar_json_scanners_lengths_0_to_99() {
        // Verify all 256 byte values for string-special and whitespace classification.
        for b in 0u8..=255 {
            let mut buf = [b'a'; 64];
            buf[35] = b;
            let expected_special = b < 0x20 || b == b'"' || b == b'\\';
            assert_eq!(
                find_first_string_special(&buf),
                if expected_special { Some(35) } else { None },
                "special byte={b:#x}"
            );
            assert_eq!(
                find_first_string_special(&buf),
                find_first_string_special_scalar(&buf),
                "special sse2 byte={b:#x}"
            );

            let mut ws_buf = [b' '; 64];
            ws_buf[35] = b;
            let expected_ws = matches!(b, b' ' | b'\t' | b'\n' | b'\r');
            assert_eq!(
                skip_ws_slice_scalar(&ws_buf),
                if expected_ws { 64 } else { 35 },
                "ws byte={b:#x}"
            );
        }

        // Exhaustive lengths 0..=99 at every position.
        for len in 0..=99 {
            let clean = vec![b'x'; len];
            let all_ws: Vec<u8> = (0..len)
                .map(|i| match i % 4 {
                    0 => b' ',
                    1 => b'\t',
                    2 => b'\n',
                    _ => b'\r',
                })
                .collect();

            assert_eq!(find_first_string_special(&clean), None);
            assert_eq!(find_first_backslash(&clean), None);
            assert_eq!(skip_ws_slice_scalar(&all_ws), len);

            for pos in 0..len {
                for &sp in &[0x00u8, 0x0A, 0x1F, b'"', b'\\'] {
                    let mut buf = clean.clone();
                    buf[pos] = sp;
                    assert_eq!(find_first_string_special(&buf), Some(pos));
                    assert_eq!(find_first_string_special_scalar(&buf), Some(pos));
                }
                let mut bs = clean.clone();
                bs[pos] = b'\\';
                assert_eq!(find_first_backslash(&bs), Some(pos));
                assert_eq!(find_first_backslash_scalar(&bs), Some(pos));

                let mut ws = all_ws.clone();
                ws[pos] = b'{';
                assert_eq!(skip_ws_slice_scalar(&ws), pos);
            }
        }
    }

    #[test]
    fn json_long_strings_utf8_escapes_and_whitespace_avx2_roundtrip() {
        let ws = " \t\r\n".repeat(25); // 100 bytes of whitespace
        let long_clean = "abcdefghij0123456789_héllo_world_🚀_".repeat(4);
        let long_esc_in = format!(
            "{}\\n{}\\t{}\\\"end",
            "A".repeat(40),
            "B".repeat(45),
            "C".repeat(33)
        );
        let long_esc_out = format!(
            "{}\n{}\t{}\"end",
            "A".repeat(40),
            "B".repeat(45),
            "C".repeat(33)
        );
        let input = format!(
            "{ws}{{{ws}\"clean\"{ws}:{ws}\"{long_clean}\"{ws},{ws}\"esc\"{ws}:{ws}\"{long_esc_in}\"{ws},{ws}\"braces\"{ws}:{ws}\"{}[]{{}}{}\"{ws}}}{ws}",
            "x".repeat(40),
            "y".repeat(40),
        );
        let dom = parse_json(input.as_bytes()).unwrap();
        let root = dom.root_index();
        match dom.node(dom.find_member(root, b"clean").unwrap()).unwrap() {
            JsonNode::String { offset, len } => {
                assert_eq!(dom.string_bytes(offset, len), long_clean.as_bytes());
            }
            _ => panic!("expected clean string"),
        }
        match dom.node(dom.find_member(root, b"esc").unwrap()).unwrap() {
            JsonNode::String { offset, len } => {
                assert_eq!(dom.string_bytes(offset, len), long_esc_out.as_bytes());
            }
            _ => panic!("expected escaped string"),
        }
        // Control char deep inside a long string (> 64 bytes) must fail.
        let bad = format!("[\"{}\x01{}\"]", "a".repeat(50), "b".repeat(50));
        assert!(parse_json(bad.as_bytes()).is_err());
    }
}
