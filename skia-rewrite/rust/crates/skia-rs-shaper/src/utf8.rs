//! UTF-8 / UTF-16 helpers matching Skia's `SkUTF` semantics.

/// Unicode replacement character (`U+FFFD`).
pub const REPLACEMENT_CHAR: i32 = 0xFFFD;

/// Maximum valid Unicode scalar value (`U+10FFFF`).
pub const MAX_UNICHAR: u32 = 0x10_FFFF;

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
/// Returns `(codepoint, bytes_consumed)`. On invalid UTF-8, returns `(-1, bytes.len())`.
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
/// and advancing to the end of `bytes` (matching SkShaper's `utf8_next`).
#[inline]
pub fn next_utf8_with_replacement(bytes: &[u8]) -> (i32, usize) {
    let (val, consumed) = next_utf8(bytes);
    (if val < 0 { REPLACEMENT_CHAR } else { val }, consumed)
}

/// Counts UTF-8 codepoints matching `SkUTF::CountUTF8`.
/// Returns `-1` if `bytes` contains invalid UTF-8.
pub fn count_utf8(bytes: &[u8]) -> i32 {
    let mut count = 0i32;
    let mut pos = 0usize;
    while pos < bytes.len() {
        let ty = utf8_byte_type(bytes[pos]);
        if ty <= 0 || pos + (ty as usize) > bytes.len() {
            return -1;
        }
        let mut rem = ty;
        while rem > 1 {
            pos += 1;
            if utf8_byte_type(bytes[pos]) != 0 {
                return -1;
            }
            rem -= 1;
        }
        pos += 1;
        count += 1;
    }
    count
}

/// Returns the number of UTF-16 code units needed to represent `uni` (1 or 2),
/// or `0` if `(uni as u32) > 0x10FFFF` (matching `SkUTF::ToUTF16(uni)`).
#[inline]
pub const fn to_utf16_len(uni: i32) -> usize {
    if (uni as u32) > MAX_UNICHAR {
        0
    } else if uni > 0xFFFF {
        2
    } else {
        1
    }
}

/// Encodes `uni` into 1 or 2 UTF-16 code units, matching `SkUTF::ToUTF16`.
#[inline]
pub const fn to_utf16(uni: i32) -> ([u16; 2], usize) {
    if (uni as u32) > MAX_UNICHAR {
        return ([0, 0], 0);
    }
    if uni > 0xFFFF {
        let high = ((0xD800 - 64) + (uni >> 10)) as u16;
        let low = (0xDC00 | (uni & 0x3FF)) as u16;
        ([high, low], 2)
    } else {
        ([uni as u16, 0], 1)
    }
}

/// Converts UTF-8 bytes to UTF-16 code units matching `SkUTF::UTF8ToUTF16`.
/// Returns `None` on invalid UTF-8.
pub fn utf8_to_utf16(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut pos = 0usize;
    while pos < bytes.len() {
        let (uni, consumed) = next_utf8(&bytes[pos..]);
        if uni < 0 {
            return None;
        }
        let (units, len) = to_utf16(uni);
        if len == 0 {
            return None;
        }
        out.extend_from_slice(&units[..len]);
        pos += consumed;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_and_multibyte_utf8() {
        let s = "Aé€😀".as_bytes();
        assert_eq!(count_utf8(s), 4);
        let mut pos = 0;
        let mut cps = Vec::new();
        while pos < s.len() {
            let (cp, len) = next_utf8(&s[pos..]);
            cps.push(cp);
            pos += len;
        }
        assert_eq!(cps, vec![0x41, 0xE9, 0x20AC, 0x1F600]);

        let u16s = utf8_to_utf16(s).unwrap();
        assert_eq!(u16s, vec![0x0041, 0x00E9, 0x20AC, 0xD83D, 0xDE00]);
        assert_eq!(to_utf16_len(0x41), 1);
        assert_eq!(to_utf16_len(0x1F600), 2);
        assert_eq!(to_utf16_len(-1), 0);
        assert_eq!(to_utf16_len(0x11_0000), 0);
    }

    #[test]
    fn invalid_utf8_handling() {
        let bad = [0xFFu8, b'a', b'b'];
        assert_eq!(count_utf8(&bad), -1);
        assert_eq!(next_utf8(&bad), (-1, 3));
        assert_eq!(next_utf8_with_replacement(&bad), (REPLACEMENT_CHAR, 3));
        assert_eq!(utf8_to_utf16(&bad), None);

        // Truncated 3-byte sequence
        let trunc = [0xE2u8, 0x82];
        assert_eq!(count_utf8(&trunc), -1);
        assert_eq!(next_utf8(&trunc), (-1, 2));
        assert_eq!(next_utf8_with_replacement(&trunc), (REPLACEMENT_CHAR, 2));
    }
}
