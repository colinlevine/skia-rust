//! Safe Rust helpers for `SkXMLParser` and `SkXMLParserError` (`src/xml/SkXMLParser.cpp`).
//!
//! Low-level XML tokenization is performed by `third_party/expat` across the FFI bridge;
//! this module owns error formatting, Expat hash-salt generation (Marsaglia MWC matching
//! `SkRandom`), character-data buffering, and entity-declaration rejection policy.

/// Matches `SkXMLParserError::ErrorCode`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XmlErrorCode {
    NoError = 0,
    EmptyFile = 1,
    UnknownElement = 2,
    UnknownAttributeName = 3,
    ErrorInAttributeValue = 4,
    DuplicateIds = 5,
    UnknownError = 6,
}

impl XmlErrorCode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::NoError,
            1 => Self::EmptyFile,
            2 => Self::UnknownElement,
            3 => Self::UnknownAttributeName,
            4 => Self::ErrorInAttributeValue,
            5 => Self::DuplicateIds,
            _ => Self::UnknownError,
        }
    }
}

/// Exact error prefix table from `SkXMLParser.cpp`.
const ERROR_STRINGS: [&str; 6] = [
    "empty or missing file ",
    "unknown element ",
    "unknown attribute name ",
    "error in attribute value ",
    "duplicate ID ",
    "unknown error ",
];

/// Formats the error string matching `SkXMLParserError::getErrorString`.
///
/// Preserves Skia's exact bounds check `(unsigned)code < ERROR_STRINGS.len()` before indexing
/// `ERROR_STRINGS[code - 1]` so behavior is 100% identical to upstream Skia.
pub fn format_error_string(code: XmlErrorCode, noun: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let c = code as u32;
    if c != XmlErrorCode::NoError as u32 {
        if (c as usize) < ERROR_STRINGS.len() {
            out.extend_from_slice(ERROR_STRINGS[(c - 1) as usize].as_bytes());
        }
        out.extend_from_slice(noun);
    }
    out
}

/// Rust representation of `SkXMLParserError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlParserError {
    pub code: XmlErrorCode,
    pub line_number: i32,
    pub native_code: i32,
    pub noun: Vec<u8>,
}

impl Default for XmlParserError {
    fn default() -> Self {
        Self::new()
    }
}

impl XmlParserError {
    pub fn new() -> Self {
        Self {
            code: XmlErrorCode::NoError,
            line_number: -1,
            native_code: -1,
            noun: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.code = XmlErrorCode::NoError;
        self.line_number = -1;
        self.native_code = -1;
    }

    pub fn has_error(&self) -> bool {
        self.code != XmlErrorCode::NoError || self.native_code != -1
    }

    pub fn has_noun(&self) -> bool {
        !self.noun.is_empty()
    }

    pub fn set_code(&mut self, code: XmlErrorCode) {
        self.code = code;
    }

    pub fn set_noun(&mut self, noun: &[u8]) {
        self.noun.clear();
        self.noun.extend_from_slice(noun);
    }

    pub fn get_error_string(&self) -> Vec<u8> {
        format_error_string(self.code, &self.noun)
    }
}

/// Marsaglia multiply-with-carry PRNG matching `SkRandom` in `src/core/SkRandom.h`.
struct SkRandomMwc {
    k: u32,
    j: u32,
}

impl SkRandomMwc {
    const MUL: u32 = 1_664_525;
    const ADD: u32 = 1_013_904_223;
    const K_MUL: u32 = 30_345;
    const J_MUL: u32 = 18_000;

    fn next_lcg(seed: u32) -> u32 {
        Self::MUL.wrapping_mul(seed).wrapping_add(Self::ADD)
    }

    fn new(seed: u32) -> Self {
        let mut k = Self::next_lcg(seed);
        if k == 0 {
            k = Self::next_lcg(k);
        }
        let mut j = Self::next_lcg(k);
        if j == 0 {
            j = Self::next_lcg(j);
        }
        Self { k, j }
    }

    fn next_u(&mut self) -> u32 {
        self.k = Self::K_MUL
            .wrapping_mul(self.k & 0xFFFF)
            .wrapping_add(self.k >> 16);
        self.j = Self::J_MUL
            .wrapping_mul(self.j & 0xFFFF)
            .wrapping_add(self.j >> 16);
        self.k.rotate_left(16).wrapping_add(self.j)
    }
}

/// Generates a 16-byte Expat hash salt (Expat >= 2.8.0 `XML_SetHashSalt16Bytes`)
/// from a 64-bit nanosecond clock bit pattern, matching `SkXMLParser.cpp`.
pub fn generate_hash_salt_16(time_bits: u64) -> [u8; 16] {
    let seed = (time_bits ^ (time_bits >> 32)) as u32;
    let mut rng = SkRandomMwc::new(seed);
    let mut salt = [0u8; 16];
    for chunk in salt.chunks_exact_mut(4) {
        let v = rng.next_u();
        chunk.copy_from_slice(&v.to_ne_bytes());
    }
    salt
}

/// Generates a non-zero 32-bit Expat hash salt (Expat < 2.8.0 `XML_SetHashSalt`)
/// from a 64-bit nanosecond clock bit pattern, matching `SkXMLParser.cpp`.
pub fn generate_hash_salt_u32(time_bits: u64) -> u32 {
    let seed = (time_bits ^ (time_bits >> 32)) as u32;
    let mut rng = SkRandomMwc::new(seed);
    loop {
        let salt = rng.next_u();
        if salt != 0 {
            return salt;
        }
    }
}

/// Safe Rust callback/buffering state for `SkXMLParser::ParsingContext`.
///
/// Expat may split character data across multiple `text_handler` invocations (e.g., around
/// entity references or stream chunk boundaries). This buffer coalesces consecutive text
/// chunks and flushes them right before `onStartElement` or `onEndElement`.
#[derive(Debug, Default)]
pub struct XmlParserState {
    buffered_text: Vec<u8>,
    entity_decl_seen: bool,
    last_native_error: i32,
    last_line: i32,
    last_column: i32,
}

impl XmlParserState {
    pub fn new() -> Self {
        Self {
            buffered_text: Vec::new(),
            entity_decl_seen: false,
            last_native_error: 0,
            last_line: -1,
            last_column: -1,
        }
    }

    pub fn append_text(&mut self, bytes: &[u8]) {
        self.buffered_text.extend_from_slice(bytes);
    }

    pub fn has_buffered_text(&self) -> bool {
        !self.buffered_text.is_empty()
    }

    pub fn buffered_text(&self) -> &[u8] {
        &self.buffered_text
    }

    pub fn clear_text(&mut self) {
        self.buffered_text.clear();
    }

    pub fn take_text(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.buffered_text)
    }

    /// Policy callback when Expat encounters `<!ENTITY ...>` (CVE-2013-0340 protection).
    /// Always returns `true` indicating Expat must stop parsing (`XML_StopParser(..., XML_FALSE)`).
    pub fn on_entity_decl(&mut self) -> bool {
        self.entity_decl_seen = true;
        true
    }

    pub fn entity_decl_seen(&self) -> bool {
        self.entity_decl_seen
    }

    pub fn record_native_error(&mut self, native_error: i32, line: i32, column: i32) {
        self.last_native_error = native_error;
        self.last_line = line;
        self.last_column = column;
    }

    pub fn last_error(&self) -> (i32, i32, i32) {
        (self.last_native_error, self.last_line, self.last_column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_formatting_matches_skia() {
        let mut err = XmlParserError::new();
        assert!(!err.has_error());
        assert!(!err.has_noun());
        assert_eq!(err.line_number, -1);
        assert_eq!(err.native_code, -1);
        assert!(err.get_error_string().is_empty());

        err.set_code(XmlErrorCode::EmptyFile);
        err.set_noun(b"test.xml");
        assert!(err.has_error());
        assert!(err.has_noun());
        assert_eq!(err.get_error_string(), b"empty or missing file test.xml");

        err.set_code(XmlErrorCode::UnknownElement);
        err.set_noun(b"foo");
        assert_eq!(err.get_error_string(), b"unknown element foo");

        err.set_code(XmlErrorCode::UnknownAttributeName);
        err.set_noun(b"bar");
        assert_eq!(err.get_error_string(), b"unknown attribute name bar");

        err.set_code(XmlErrorCode::ErrorInAttributeValue);
        err.set_noun(b"baz");
        assert_eq!(err.get_error_string(), b"error in attribute value baz");

        err.set_code(XmlErrorCode::DuplicateIds);
        err.set_noun(b"id1");
        assert_eq!(err.get_error_string(), b"duplicate ID id1");

        // Upstream Skia quirk: (unsigned)kUnknownError (6) < 6 is false, so only noun is emitted.
        err.set_code(XmlErrorCode::UnknownError);
        err.set_noun(b"oops");
        assert_eq!(err.get_error_string(), b"oops");

        err.reset();
        assert!(!err.has_error());
        assert!(err.has_noun()); // reset() in Skia preserves fNoun
    }

    #[test]
    fn text_buffering_coalesces_and_flushes() {
        let mut state = XmlParserState::new();
        assert!(!state.has_buffered_text());
        state.append_text(b"Hello ");
        state.append_text(b"&");
        state.append_text(b" world");
        assert!(state.has_buffered_text());
        assert_eq!(state.buffered_text(), b"Hello & world");
        let flushed = state.take_text();
        assert_eq!(flushed, b"Hello & world");
        assert!(!state.has_buffered_text());
    }

    #[test]
    fn entity_decl_stops_parser() {
        let mut state = XmlParserState::new();
        assert!(!state.entity_decl_seen());
        assert!(state.on_entity_decl());
        assert!(state.entity_decl_seen());
    }

    #[test]
    fn hash_salt_generation_is_deterministic_and_nonzero() {
        let s16_a = generate_hash_salt_16(0x1234_5678_9ABC_DEF0);
        let s16_b = generate_hash_salt_16(0x1234_5678_9ABC_DEF0);
        let s16_c = generate_hash_salt_16(0x0F0E_0D0C_0B0A_0908);
        assert_eq!(s16_a, s16_b);
        assert_ne!(s16_a, s16_c);

        for seed in [0u64, 1, 42, u64::MAX] {
            assert_ne!(generate_hash_salt_u32(seed), 0);
        }
    }
}
