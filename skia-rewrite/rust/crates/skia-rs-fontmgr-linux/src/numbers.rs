//! Exact number, fixed-point, and ASCII string helpers matching `SkFontMgr_android_parser.h/cpp`.

/// Parses a non-negative base-10 integer into `i32`, checking for overflow and rejecting empty or
/// non-digit strings. Matches `parse_non_negative_integer<int>` in `SkFontMgr_android_parser.h`.
pub fn parse_non_negative_integer_i32(s: &str) -> Option<i32> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    let n_max: i32 = i32::MAX / 10;
    let d_max: i32 = i32::MAX - (n_max * 10);
    let mut n: i32 = 0;

    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        let d = (b - b'0') as i32;
        if n > n_max || (n == n_max && d > d_max) {
            return None;
        }
        n = (n * 10) + d;
    }
    Some(n)
}

/// Parses a decimal string into a signed fixed-point `i32` value with fractional bias `N`.
///
/// Exact port of `parse_fixed<N, int32_t>` in `SkFontMgr_android_parser.h`:
/// - Syntax: `-?(([0-9]+(\.[0-9]+)?)|(\.[0-9]+))`
/// - Checks integer overflow against `i32::MAX >> N` before negation.
/// - Requires `32 - N >= 5` (four bits overhead + sign bit).
pub fn parse_fixed<const N: u32>(s: &str) -> Option<i32> {
    assert!(N <= 27, "N must leave four bits plus sign in i32");

    let mut bytes = s.as_bytes();
    let mut negate = false;
    if let Some(&b'-') = bytes.first() {
        negate = true;
        bytes = &bytes[1..];
    }
    if bytes.is_empty() {
        return None;
    }

    let limit = i32::MAX >> N;
    let n_max = limit / 10;
    let d_max = limit - (n_max * 10);

    let mut n: i32 = 0;
    let mut frac: i32 = 0;
    let mut idx = 0usize;

    while idx < bytes.len() {
        let b = bytes[idx];
        if !b.is_ascii_digit() {
            if b != b'.' || idx + 1 >= bytes.len() {
                return None;
            }
            let frac_bytes = &bytes[idx + 1..];
            for &fb in frac_bytes {
                if !fb.is_ascii_digit() {
                    return None;
                }
            }
            for &fb in frac_bytes.iter().rev() {
                let d = (fb - b'0') as i32;
                frac = (frac + (d << N)) / 10;
            }
            break;
        }
        let d = (b - b'0') as i32;
        if n > n_max || (n == n_max && d > d_max) {
            return None;
        }
        n = (n * 10) + d;
        idx += 1;
    }

    if negate {
        n = -n;
        frac = -frac;
    }
    Some(n.wrapping_shl(N).wrapping_add(frac))
}

/// Converts a 16.16 `SkFixed` value to `SkScalar` (`f32`), matching `SkFixedToScalar`.
#[inline]
pub fn fixed_to_scalar(x: i32) -> f32 {
    (x as f32) * 1.525_878_9e-5_f32
}

/// Packs 4 bytes into a big-endian OpenType/Skia `SkFourByteTag` (`SkSetFourByteTag`).
#[inline]
pub const fn four_byte_tag(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

/// Returns true for XML whitespace bytes matching `is_whitespace` in `SkFontMgr_android_parser.cpp`.
#[inline]
pub const fn is_xml_whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\r' | b'\t')
}

/// Trims leading and trailing XML whitespace (`' '`, `'\n'`, `'\r'`, `'\t'`) from `s`.
/// Matches `trim_string` in `SkFontMgr_android_parser.cpp`.
pub fn trim_xml_whitespace(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut start = 0usize;
    let mut end = bytes.len();
    while start < end && is_xml_whitespace(bytes[start]) {
        start += 1;
    }
    while end > start && is_xml_whitespace(bytes[end - 1]) {
        end -= 1;
    }
    &s[start..end]
}

/// ASCII-only lowercasing matching `SkAutoAsciiToLC` (leaves non-ASCII bytes unchanged).
pub fn ascii_to_lowercase(s: &str) -> String {
    s.to_ascii_lowercase()
}
