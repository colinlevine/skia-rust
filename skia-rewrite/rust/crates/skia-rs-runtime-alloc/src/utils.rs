//! Pure-Rust hex digit tables and utility helpers.
//!
//! Ports `src/core/SkUtils.cpp` (`SkHexadecimalDigits::gUpper`, `SkHexadecimalDigits::gLower`).

/// Uppercase hexadecimal digits `'0'..='9', 'A'..='F'` (`SkHexadecimalDigits::gUpper`).
pub const HEX_DIGITS_UPPER: [u8; 16] = *b"0123456789ABCDEF";

/// Lowercase hexadecimal digits `'0'..='9', 'a'..='f'` (`SkHexadecimalDigits::gLower`).
pub const HEX_DIGITS_LOWER: [u8; 16] = *b"0123456789abcdef";

/// Returns the uppercase ASCII hex character for the low 4 bits of `nibble`.
#[inline]
pub const fn hex_digit_upper(nibble: u8) -> u8 {
    HEX_DIGITS_UPPER[(nibble & 0x0F) as usize]
}

/// Returns the lowercase ASCII hex character for the low 4 bits of `nibble`.
#[inline]
pub const fn hex_digit_lower(nibble: u8) -> u8 {
    HEX_DIGITS_LOWER[(nibble & 0x0F) as usize]
}

/// Encodes `bytes` as uppercase hex ASCII into `out`, returning the number of bytes written.
pub fn encode_hex_upper(bytes: &[u8], out: &mut [u8]) -> usize {
    let pairs = bytes.len().min(out.len() / 2);
    for (i, &b) in bytes[..pairs].iter().enumerate() {
        out[2 * i] = HEX_DIGITS_UPPER[(b >> 4) as usize];
        out[2 * i + 1] = HEX_DIGITS_UPPER[(b & 0x0F) as usize];
    }
    pairs * 2
}

/// Encodes `bytes` as lowercase hex ASCII into `out`, returning the number of bytes written.
pub fn encode_hex_lower(bytes: &[u8], out: &mut [u8]) -> usize {
    let pairs = bytes.len().min(out.len() / 2);
    for (i, &b) in bytes[..pairs].iter().enumerate() {
        out[2 * i] = HEX_DIGITS_LOWER[(b >> 4) as usize];
        out[2 * i + 1] = HEX_DIGITS_LOWER[(b & 0x0F) as usize];
    }
    pairs * 2
}

/// Decodes an ASCII hex digit (`0-9`, `a-f`, `A-F`) into `0..=15`.
#[inline]
pub const fn decode_hex_digit(ch: u8) -> Option<u8> {
    match ch {
        b'0'..=b'9' => Some(ch - b'0'),
        b'a'..=b'f' => Some(ch - b'a' + 10),
        b'A'..=b'F' => Some(ch - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_tables_exact() {
        assert_eq!(&HEX_DIGITS_UPPER, b"0123456789ABCDEF");
        assert_eq!(&HEX_DIGITS_LOWER, b"0123456789abcdef");
        for i in 0u8..16 {
            assert_eq!(decode_hex_digit(hex_digit_upper(i)), Some(i));
            assert_eq!(decode_hex_digit(hex_digit_lower(i)), Some(i));
        }
        assert_eq!(decode_hex_digit(b'g'), None);
        assert_eq!(decode_hex_digit(b'/'), None);
    }

    #[test]
    fn encode_hex_round_trip() {
        let data = [0x00u8, 0xAB, 0xCD, 0xEF, 0x19];
        let mut upper = [0u8; 10];
        let mut lower = [0u8; 10];
        assert_eq!(encode_hex_upper(&data, &mut upper), 10);
        assert_eq!(encode_hex_lower(&data, &mut lower), 10);
        assert_eq!(&upper, b"00ABCDEF19");
        assert_eq!(&lower, b"00abcdef19");
    }
}
