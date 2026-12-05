//! UTF-8 / UTF-16 decoding, encoding, conversion, and index-mapping utilities
//! matching Skia's `SkUTF` and `SkUnicode` conversion semantics.

/// Unicode replacement character (U+FFFD).
pub const REPLACEMENT_CHAR: i32 = 0xFFFD;

/// Maximum valid Unicode scalar value (U+10FFFF).
pub const MAX_UNICHAR: u32 = 0x10_FFFF;

/// Returns true iff `c` is a UTF-16 leading (high) surrogate (`0xD800..=0xDBFF`).
#[inline]
pub const fn is_leading_surrogate(c: u16) -> bool {
    (c & 0xFC00) == 0xD800
}

/// Returns true iff `c` is a UTF-16 trailing (low) surrogate (`0xDC00..=0xDFFF`).
#[inline]
pub const fn is_trailing_surrogate(c: u16) -> bool {
    (c & 0xFC00) == 0xDC00
}

/// Matches `SkUTF`'s `utf8_byte_type`:
/// - `-1`: invalid UTF-8 byte (`0xC0`, `0xC1`, `0xF5..=0xFF`)
/// - `0`: continuation byte (`0x80..=0xBF`)
/// - `1..=4`: leading byte length
#[inline]
fn utf8_byte_type(c: u8) -> i32 {
    if c < 0x80 {
        1
    } else if c < 0xC0 {
        0
    } else if c >= 0xF5 || (c & 0xFE) == 0xC0 {
        -1
    } else {
        (((0xe5u32 << 24) >> (((c as u32) >> 4) << 1)) & 3) as i32 + 1
    }
}

/// Decodes the next UTF-8 codepoint matching `SkUTF::NextUTF8`.
///
/// Returns `(codepoint, bytes_consumed)`. On invalid input, returns `(-1, bytes.len())`.
pub fn next_utf8(bytes: &[u8]) -> (i32, usize) {
    if bytes.is_empty() {
        return (-1, 0);
    }
    let first = bytes[0];
    if utf8_byte_type(first) <= 0 {
        return (-1, bytes.len());
    }
    let mut c = first as i32;
    let mut hic = c.wrapping_shl(24);
    let mut idx = 0usize;
    if hic < 0 {
        let mut mask: u32 = !0x3Fu32;
        hic = ((hic as u32) << 1) as i32;
        loop {
            idx += 1;
            if idx >= bytes.len() {
                return (-1, bytes.len());
            }
            let next_byte = bytes[idx];
            if utf8_byte_type(next_byte) != 0 {
                return (-1, bytes.len());
            }
            c = (c << 6) | ((next_byte & 0x3F) as i32);
            mask <<= 5;
            hic = ((hic as u32) << 1) as i32;
            if hic >= 0 {
                break;
            }
        }
        c &= !(mask as i32);
    }
    (c, idx + 1)
}

/// Decodes the next UTF-8 codepoint, replacing invalid sequences with `U+FFFD`
/// and advancing to the end of `bytes`, matching `SkUTF::NextUTF8WithReplacement`.
#[inline]
pub fn next_utf8_with_replacement(bytes: &[u8]) -> (i32, usize) {
    let (val, consumed) = next_utf8(bytes);
    (if val < 0 { REPLACEMENT_CHAR } else { val }, consumed)
}

/// Decodes the next UTF-16 codepoint matching `SkUTF::NextUTF16`.
///
/// Returns `(codepoint, units_consumed)`. On invalid/unpaired surrogate,
/// returns `(-1, units.len())`.
pub fn next_utf16(units: &[u16]) -> (i32, usize) {
    if units.is_empty() {
        return (-1, 0);
    }
    let c = units[0];
    if is_trailing_surrogate(c) {
        return (-1, units.len());
    }
    if is_leading_surrogate(c) {
        if units.len() < 2 {
            return (-1, units.len());
        }
        let low = units[1];
        if !is_trailing_surrogate(low) {
            return (-1, units.len());
        }
        let result = ((c as i32) << 10) + (low as i32) - ((0xD800 << 10) + 0xDC00 - 0x10000);
        return (result, 2);
    }
    (c as i32, 1)
}

/// Decodes the next UTF-16 codepoint, replacing unpaired surrogates with `U+FFFD`
/// and advancing to the end of `units`, matching `SkUnicode::forEachCodepoint`.
#[inline]
pub fn next_utf16_with_replacement(units: &[u16]) -> (i32, usize) {
    let (val, consumed) = next_utf16(units);
    (if val < 0 { REPLACEMENT_CHAR } else { val }, consumed)
}

/// Encodes a codepoint to UTF-8 matching `SkUTF::ToUTF8`.
/// Returns `([bytes; 4], len)`. Returns `([0; 4], 0)` if `(uni as u32) > 0x10FFFF`.
pub fn to_utf8(mut uni: i32) -> ([u8; 4], usize) {
    if (uni as u32) > MAX_UNICHAR {
        return ([0; 4], 0);
    }
    if uni <= 0x7F {
        return ([uni as u8, 0, 0, 0], 1);
    }
    let mut tmp = [0u8; 4];
    let mut p = 0usize;
    let mut count = 1usize;
    while uni > (0x7F >> count) {
        tmp[p] = (0x80 | (uni & 0x3F)) as u8;
        p += 1;
        uni >>= 6;
        count += 1;
    }
    let mut out = [0u8; 4];
    out[0] = (!(0xFFu32 >> count) as u8) | (uni as u8);
    for k in 0..(count - 1) {
        out[count - 1 - k] = tmp[k];
    }
    (out, count)
}

/// Encodes a codepoint to UTF-16 matching `SkUTF::ToUTF16`.
/// Returns `([units; 2], len)`. Returns `([0; 2], 0)` if `(uni as u32) > 0x10FFFF`.
#[inline]
pub fn to_utf16(uni: i32) -> ([u16; 2], usize) {
    if (uni as u32) > MAX_UNICHAR {
        return ([0; 2], 0);
    }
    if uni > 0xFFFF {
        let high = ((0xD800 - 64) + (uni >> 10)) as u16;
        let low = (0xDC00 | (uni & 0x3FF)) as u16;
        ([high, low], 2)
    } else {
        ([uni as u16, 0], 1)
    }
}

/// Returns the number of UTF-16 code units needed for `uni`, or `0` if invalid.
#[inline]
pub const fn utf16_len_for_unichar(uni: i32) -> usize {
    if (uni as u32) > MAX_UNICHAR {
        0
    } else if uni > 0xFFFF {
        2
    } else {
        1
    }
}

/// Converts a UTF-8 byte slice to UTF-16 code units, matching
/// `SkUnicode::convertUtf8ToUtf16`.
///
/// Returns `None` if `src` contains invalid UTF-8 (matching `SkUTF::UTF8ToUTF16 < 0`).
pub fn utf8_to_utf16(src: &[u8]) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(src.len());
    let mut pos = 0usize;
    while pos < src.len() {
        let (uni, consumed) = next_utf8(&src[pos..]);
        pos += consumed;
        if uni < 0 {
            return None;
        }
        let (buf, count) = to_utf16(uni);
        if count == 0 {
            return None;
        }
        out.extend_from_slice(&buf[..count]);
    }
    Some(out)
}

/// Converts a UTF-16 code unit slice to UTF-8 bytes, matching
/// `SkUnicode::convertUtf16ToUtf8`.
///
/// Returns `None` if `src` contains invalid UTF-16 (matching `SkUTF::UTF16ToUTF8 < 0`).
pub fn utf16_to_utf8(src: &[u16]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(src.len());
    let mut pos = 0usize;
    while pos < src.len() {
        let (uni, consumed) = next_utf16(&src[pos..]);
        pos += consumed;
        if uni < 0 {
            return None;
        }
        let (buf, count) = to_utf8(uni);
        if count == 0 {
            return None;
        }
        out.extend_from_slice(&buf[..count]);
    }
    Some(out)
}

/// Bidirectional index conversion tables between UTF-8 byte offsets and UTF-16 code unit offsets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UtfConversionMapping {
    /// For each UTF-16 code unit index `0..=utf16_len`, the corresponding UTF-8 byte offset.
    pub utf8_index_for_utf16_index: Vec<usize>,
    /// For each UTF-8 byte offset `0..=utf8_len`, the corresponding UTF-16 code unit index.
    pub utf16_index_for_utf8_index: Vec<usize>,
}

/// Computes bidirectional UTF-8 <-> UTF-16 index conversion tables matching
/// `SkUnicode::extractUtfConversionMapping`.
pub fn extract_utf_conversion_mapping(utf8: &[u8]) -> UtfConversionMapping {
    let mut utf8_for_utf16 = Vec::with_capacity(utf8.len() + 1);
    let mut utf16_for_utf8 = Vec::with_capacity(utf8.len() + 1);

    let mut pos = 0usize;
    while pos < utf8.len() {
        let index = pos;
        let (u, consumed) = next_utf8(&utf8[pos..]);
        let next = pos + consumed;
        let current_utf16 = utf8_for_utf16.len();

        for _ in index..next {
            utf16_for_utf8.push(current_utf16);
        }

        let count = utf16_len_for_unichar(u);
        utf8_for_utf16.push(index);
        if count > 1 {
            utf8_for_utf16.push(index);
        }

        pos = next;
    }

    utf16_for_utf8.push(utf8_for_utf16.len());
    utf8_for_utf16.push(utf8.len());

    UtfConversionMapping {
        utf8_index_for_utf16_index: utf8_for_utf16,
        utf16_index_for_utf8_index: utf16_for_utf8,
    }
}

/// Maps a slice of UTF-16 code unit positions to their corresponding UTF-8 byte positions
/// using `extract_utf_conversion_mapping` (used by `SkUnicode_icu::getUtf8Words`).
pub fn map_utf16_positions_to_utf8(utf8: &[u8], utf16_positions: &[usize]) -> Vec<usize> {
    let mapping = extract_utf_conversion_mapping(utf8);
    let table = &mapping.utf8_index_for_utf16_index;
    let fallback = utf8.len();
    utf16_positions
        .iter()
        .map(|&i16| table.get(i16).copied().unwrap_or(fallback))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_ascii_multibyte_and_surrogates() {
        let text = "Hello, Мир! 日本語 😀😃😄 \u{2028}\u{10FFFF}";
        let utf16 = utf8_to_utf16(text.as_bytes()).expect("valid utf8");
        let expected_utf16: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(utf16, expected_utf16);

        let back = utf16_to_utf8(&utf16).expect("valid utf16");
        assert_eq!(back, text.as_bytes());
    }

    #[test]
    fn empty_conversions() {
        assert_eq!(utf8_to_utf16(b""), Some(Vec::new()));
        assert_eq!(utf16_to_utf8(&[]), Some(Vec::new()));
        let map = extract_utf_conversion_mapping(b"");
        assert_eq!(map.utf8_index_for_utf16_index, vec![0]);
        assert_eq!(map.utf16_index_for_utf8_index, vec![0]);
    }

    #[test]
    fn invalid_utf8_returns_none() {
        assert_eq!(utf8_to_utf16(&[0x80]), None);
        assert_eq!(utf8_to_utf16(&[0xC0, 0x80]), None);
        assert_eq!(utf8_to_utf16(&[0xC1, 0xBF]), None);
        assert_eq!(utf8_to_utf16(&[0xF5, 0x80, 0x80, 0x80]), None);
        assert_eq!(utf8_to_utf16(&[0xE4, 0xB8]), None); // truncated 3-byte
        assert_eq!(utf8_to_utf16(&[0xF0, 0x9F, 0x98]), None); // truncated 4-byte
        assert_eq!(utf8_to_utf16(&[0xFE]), None);
        assert_eq!(utf8_to_utf16(&[0xFF]), None);
        assert_eq!(utf8_to_utf16(b"abc\x80def"), None);
    }

    #[test]
    fn invalid_utf16_returns_none() {
        // Lone low surrogate
        assert_eq!(utf16_to_utf8(&[0xDC00]), None);
        // Lone high surrogate at end
        assert_eq!(utf16_to_utf8(&[0xD83D]), None);
        // High surrogate followed by non-low surrogate
        assert_eq!(utf16_to_utf8(&[0xD83D, b'a' as u16]), None);
        // High surrogate followed by another high surrogate
        assert_eq!(utf16_to_utf8(&[0xD83D, 0xD83D]), None);
    }

    #[test]
    fn surrogate_pair_index_mapping() {
        // 'a' (1B, 1 u16), 'Ж' U+0416 (2B, 1 u16), '中' U+4E2D (3B, 1 u16), '😀' U+1F600 (4B, 2 u16)
        let s = "aЖ中😀";
        assert_eq!(s.len(), 1 + 2 + 3 + 4);
        let map = extract_utf_conversion_mapping(s.as_bytes());

        // UTF-16 units: [0:'a', 1:'Ж', 2:'中', 3:hi, 4:lo, 5:end]
        assert_eq!(map.utf8_index_for_utf16_index, vec![0, 1, 3, 6, 6, 10]);
        // UTF-8 bytes: [0:'a', 1..3:'Ж', 3..6:'中', 6..10:'😀', 10:end]
        assert_eq!(
            map.utf16_index_for_utf8_index,
            vec![0, 1, 1, 2, 2, 2, 3, 3, 3, 3, 5]
        );

        let mapped = map_utf16_positions_to_utf8(s.as_bytes(), &[0, 1, 2, 3, 5]);
        assert_eq!(mapped, vec![0, 1, 3, 6, 10]);
    }

    #[test]
    fn next_with_replacement_semantics() {
        let bad_utf8 = b"\xE4\x41\xB8";
        let (u, consumed) = next_utf8_with_replacement(bad_utf8);
        assert_eq!(u, REPLACEMENT_CHAR);
        assert_eq!(consumed, bad_utf8.len());

        let bad_utf16 = [0xD83Du16, b'x' as u16];
        let (u16_cp, consumed16) = next_utf16_with_replacement(&bad_utf16);
        assert_eq!(u16_cp, REPLACEMENT_CHAR);
        assert_eq!(consumed16, bad_utf16.len());
    }

    #[test]
    fn boundary_codepoints_to_utf8_and_utf16() {
        for &cp in &[0x0000, 0x007F, 0x0080, 0x07FF, 0x0800, 0xFFFF, 0x10000, 0x10FFFF] {
            let (b, blen) = to_utf8(cp);
            let (decoded, consumed) = next_utf8(&b[..blen]);
            assert_eq!(decoded, cp);
            assert_eq!(consumed, blen);

            let (u, ulen) = to_utf16(cp);
            let (decoded16, consumed16) = next_utf16(&u[..ulen]);
            assert_eq!(decoded16, cp);
            assert_eq!(consumed16, ulen);
        }
        assert_eq!(to_utf8(-1).1, 0);
        assert_eq!(to_utf8(0x11_0000).1, 0);
        assert_eq!(to_utf16(-1).1, 0);
        assert_eq!(to_utf16(0x11_0000).1, 0);
    }
}
