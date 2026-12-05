//! UTF-8 validation, codepoint stepping, and line-splitting helpers matching Skia's `SkUTF`
//! and `editor.cpp` behavior byte-for-byte.

/// Classifies a UTF-8 byte identically to Skia's `utf8_byte_type`:
/// - `-1`: invalid UTF-8 leading/octet byte (`0xC0`, `0xC1`, `0xF5..=0xFF`)
/// - `0`: UTF-8 continuation byte (`0x80..=0xBF`)
/// - `1`: ASCII byte (`0x00..=0x7F`)
/// - `2`, `3`, `4`: leading byte of 2-, 3-, or 4-byte UTF-8 sequence.
#[inline]
pub fn utf8_byte_type(c: u8) -> i32 {
    if c < 0x80 {
        1
    } else if c < 0xC0 {
        0
    } else if c >= 0xF5 || (c & 0xFE) == 0xC0 {
        -1
    } else {
        let shift = ((c as u32) >> 4) << 1;
        ((((0xe5_u32 << 24) >> shift) & 3) + 1) as i32
    }
}

/// Returns true iff `b` is a UTF-8 continuation byte (`0b10xxxxxx`).
/// Matches `is_utf8_continuation` in `editor.cpp`.
#[inline]
pub const fn is_utf8_continuation(b: u8) -> bool {
    (b & 0b1100_0000) == 0b1000_0000
}

/// Counts UTF-8 codepoints in `bytes`, returning `-1` if `bytes` is invalid UTF-8.
/// Matches `SkUTF::CountUTF8(const char*, size_t)`.
pub fn count_utf8(bytes: &[u8]) -> i32 {
    let mut i = 0usize;
    let len = bytes.len();
    let mut count = 0i32;
    while i < len {
        let ty = utf8_byte_type(bytes[i]);
        if ty <= 0 || i + (ty as usize) > len {
            return -1;
        }
        let seq_len = ty as usize;
        let mut k = 1usize;
        while k < seq_len {
            if utf8_byte_type(bytes[i + k]) != 0 {
                return -1;
            }
            k += 1;
        }
        i += seq_len;
        count += 1;
    }
    count
}

/// Returns true iff `bytes` is valid UTF-8 per `SkUTF::CountUTF8(...) >= 0`.
#[inline]
pub fn valid_utf8(bytes: &[u8]) -> bool {
    count_utf8(bytes) >= 0
}

/// Advances past one UTF-8 codepoint starting at `start` within `bytes`, returning the
/// new byte index (or `bytes.len()` if invalid/truncated).
/// Matches pointer advancement of `SkUTF::NextUTF8(&ptr, end)`.
pub fn next_utf8_codepoint_end(bytes: &[u8], start: usize) -> usize {
    let end = bytes.len();
    if start >= end {
        return end;
    }
    let ty = utf8_byte_type(bytes[start]);
    if ty <= 0 {
        return end;
    }
    let seq_len = ty as usize;
    if start + seq_len > end {
        return end;
    }
    for k in 1..seq_len {
        if utf8_byte_type(bytes[start + k]) != 0 {
            return end;
        }
    }
    start + seq_len
}

/// Advances byte offset `index` forward to the next UTF-8 codepoint boundary.
/// Matches `next_utf8(p, end)` in `editor.cpp`.
pub fn next_utf8(bytes: &[u8], index: usize) -> usize {
    let len = bytes.len();
    let mut p = index;
    if p < len {
        p += 1;
        while p < len && is_utf8_continuation(bytes[p]) {
            p += 1;
        }
    }
    p
}

/// Walks backwards from `index` while pointing at UTF-8 continuation bytes.
/// Matches `align_utf8(p, begin)` in `editor.cpp`.
pub fn align_utf8(bytes: &[u8], index: usize) -> usize {
    let mut p = index.min(bytes.len());
    while p > 0 && p < bytes.len() && is_utf8_continuation(bytes[p]) {
        p -= 1;
    }
    p
}

/// Steps backwards one UTF-8 codepoint from `index`.
/// Matches `prev_utf8(p, begin)` in `editor.cpp`.
pub fn prev_utf8(bytes: &[u8], index: usize) -> usize {
    if index > 0 {
        align_utf8(bytes, index - 1)
    } else {
        0
    }
}

/// Clamps `col` to `bytes.len()` and aligns backward to a UTF-8 leading byte.
/// Matches `align_column(str, p)` in `editor.cpp`.
pub fn align_column(bytes: &[u8], col: usize) -> usize {
    if col >= bytes.len() {
        return bytes.len();
    }
    align_utf8(bytes, col)
}

/// Counts occurrences of `byte` in `bytes`.
/// Matches `count_char` in `editor.cpp`.
#[inline]
pub fn count_byte(bytes: &[u8], byte: u8) -> usize {
    bytes.iter().filter(|&&b| b == byte).count()
}

/// Splits `bytes` on `'\n'` identically to `readlines` + `remove_newline` in `editor.cpp`.
/// Returns `(start, len)` ranges (excluding any trailing `'\n'` on each chunk).
///
/// Note: matching `editor.cpp`, if `bytes` ends with `'\n'`, `readlines` emits chunks up to
/// the final `'\n'`, leaving the extra trailing line inserted via `newlinecount` empty.
/// Use [`split_lines_with_trailing_empty`] when you want all `count('\n') + 1` lines.
pub fn readlines_stripped_ranges(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let end = bytes.len();
    let mut start = 0usize;
    let mut ptr = 0usize;
    while ptr < end {
        while ptr < end {
            let b = bytes[ptr];
            ptr += 1;
            if b == b'\n' {
                break;
            }
        }
        let raw_len = ptr - start;
        let stripped_len = if raw_len > 0 && bytes[start + raw_len - 1] == b'\n' {
            raw_len - 1
        } else {
            raw_len
        };
        out.push((start, stripped_len));
        start = ptr;
    }
    out
}

/// Splits `bytes` into exactly `count_byte(bytes, b'\n') + 1` line slices (with `'\n'` stripped),
/// matching the resulting `fLines` contents after `Editor::insert` splits a line containing `'\n'`.
pub fn split_lines_with_trailing_empty(bytes: &[u8]) -> Vec<(usize, usize)> {
    let newline_count = count_byte(bytes, b'\n');
    let mut ranges = readlines_stripped_ranges(bytes);
    while ranges.len() < newline_count + 1 {
        ranges.push((bytes.len(), 0));
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_validation_and_counting() {
        assert_eq!(count_utf8(b""), 0);
        assert_eq!(count_utf8(b"hello"), 5);
        // 2-byte (é), 3-byte (中), 4-byte (😀)
        let s = "aé中😀";
        assert_eq!(count_utf8(s.as_bytes()), 4);
        assert!(valid_utf8(s.as_bytes()));

        // Invalid leading bytes (0xC0, 0xC1, 0xF5, 0xFF)
        assert_eq!(count_utf8(&[0xC0, 0x80]), -1);
        assert_eq!(count_utf8(&[0xC1, 0xBF]), -1);
        assert_eq!(count_utf8(&[0xF5, 0x80, 0x80, 0x80]), -1);
        assert_eq!(count_utf8(&[0xFF]), -1);
        // Lone continuation byte
        assert_eq!(count_utf8(&[0x80]), -1);
        // Truncated 3-byte sequence
        assert_eq!(count_utf8(&[0xE4, 0xB8]), -1);
        // Bad continuation byte
        assert_eq!(count_utf8(&[0xE4, 0x20, 0xAD]), -1);
    }

    #[test]
    fn utf8_stepping_and_alignment() {
        let s = "aé中😀b".as_bytes();
        // Byte offsets: a=0(1), é=1(2), 中=3(3), 😀=6(4), b=10(1), end=11
        assert_eq!(next_utf8(s, 0), 1);
        assert_eq!(next_utf8(s, 1), 3);
        assert_eq!(next_utf8(s, 3), 6);
        assert_eq!(next_utf8(s, 6), 10);
        assert_eq!(next_utf8(s, 10), 11);
        assert_eq!(next_utf8(s, 11), 11);

        assert_eq!(prev_utf8(s, 11), 10);
        assert_eq!(prev_utf8(s, 10), 6);
        assert_eq!(prev_utf8(s, 6), 3);
        assert_eq!(prev_utf8(s, 3), 1);
        assert_eq!(prev_utf8(s, 1), 0);
        assert_eq!(prev_utf8(s, 0), 0);

        // Alignment into middle of multi-byte characters
        assert_eq!(align_column(s, 2), 1);
        assert_eq!(align_column(s, 4), 3);
        assert_eq!(align_column(s, 5), 3);
        assert_eq!(align_column(s, 7), 6);
        assert_eq!(align_column(s, 9), 6);
        assert_eq!(align_column(s, 100), 11);
    }

    #[test]
    fn line_splitting_matches_readlines() {
        fn collect(b: &[u8]) -> Vec<&[u8]> {
            split_lines_with_trailing_empty(b)
                .into_iter()
                .map(|(s, l)| &b[s..s + l])
                .collect()
        }
        assert_eq!(collect(b"abc"), vec![&b"abc"[..]]);
        assert_eq!(collect(b"a\nb"), vec![&b"a"[..], &b"b"[..]]);
        assert_eq!(collect(b"abc\n"), vec![&b"abc"[..], &b""[..]]);
        assert_eq!(collect(b"\n"), vec![&b""[..], &b""[..]]);
        assert_eq!(collect(b"a\n\nb\n"), vec![&b"a"[..], &b""[..], &b"b"[..], &b""[..]]);
    }
}
