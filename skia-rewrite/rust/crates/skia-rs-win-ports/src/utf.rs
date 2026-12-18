//! UTF-8 ↔ UTF-16 conversion, Unicode encoding, and PostScript-safe Base64 GUID formatting.

/// PostScript-safe Base64 alphabet matching `SkFontHost_win.cpp` (`postscript_safe_base64_encode`).
const PS_SAFE_B64_ALPHABET: &[u8; 65] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_=";

/// Converts a UTF-8 byte slice to a NUL-terminated UTF-16 `Vec<u16>`.
///
/// Invalid UTF-8 sequences are replaced with U+FFFD, matching `MultiByteToWideChar(CP_UTF8, 0, ...)`.
pub fn utf8_to_utf16_nul(input: &[u8]) -> Vec<u16> {
    let s = String::from_utf8_lossy(input);
    let mut out = Vec::with_capacity(s.len() + 1);
    out.extend(s.encode_utf16());
    out.push(0);
    out
}

/// Converts a UTF-16 code unit slice to UTF-8 bytes (no trailing NUL).
///
/// Unpaired surrogates are replaced with U+FFFD.
pub fn utf16_to_utf8(input: &[u16]) -> Vec<u8> {
    if input.is_empty() {
        return Vec::new();
    }
    let mut out = String::with_capacity(input.len());
    for decoded in char::decode_utf16(input.iter().copied()) {
        match decoded {
            Ok(c) => out.push(c),
            Err(_) => out.push(char::REPLACEMENT_CHARACTER),
        }
    }
    out.into_bytes()
}

/// Converts a NUL-terminated UTF-16 slice (up to the first `0` code unit) to UTF-8 bytes.
pub fn utf16_nul_to_utf8(input: &[u16]) -> Vec<u8> {
    let len = input.iter().position(|&c| c == 0).unwrap_or(input.len());
    utf16_to_utf8(&input[..len])
}

/// Encodes a single Unicode scalar value (or raw `SkUnichar` code point) to 1 or 2 UTF-16 units.
///
/// Mirrors `SkUTF::ToUTF16`.
pub fn unichar_to_utf16(ch: u32) -> ([u16; 2], usize) {
    if ch <= 0xFFFF {
        ([ch as u16, 0], 1)
    } else if ch <= 0x10_FFFF {
        let adjusted = ch - 0x1_0000;
        let high = 0xD800 + ((adjusted >> 10) as u16);
        let low = 0xDC00 + ((adjusted & 0x3FF) as u16);
        ([high, low], 2)
    } else {
        ([0xFFFD, 0], 1)
    }
}

/// Encodes a sequence of `(character, variation_selector)` entries into a UTF-16 buffer
/// (matching `SkFontMgr_DirectWrite::fallback1`).
pub fn cmap_entries_to_utf16(entries: &[(u32, u32)]) -> Vec<u16> {
    let mut out = Vec::with_capacity(entries.len() * 2);
    for &(character, variation) in entries {
        let (units, len) = unichar_to_utf16(character);
        out.extend_from_slice(&units[..len]);
        if variation != 0 {
            let (v_units, v_len) = unichar_to_utf16(variation);
            out.extend_from_slice(&v_units[..v_len]);
        }
    }
    out
}

/// Copies a UTF-8 family name into a fixed-size UTF-16 buffer of `max_len` code units
/// (e.g. `LF_FACESIZE = 32`), guaranteeing NUL termination.
pub fn utf8_to_fixed_utf16_buf(src: &[u8], max_len: usize) -> Vec<u16> {
    if max_len == 0 {
        return Vec::new();
    }
    let mut out = vec![0u16; max_len];
    let s = String::from_utf8_lossy(src);
    let mut i = 0;
    for unit in s.encode_utf16() {
        if i + 1 >= max_len {
            break;
        }
        out[i] = unit;
        i += 1;
    }
    out[i] = 0;
    out
}

/// Copies a byte slice into a fixed-size ANSI buffer of `max_len` bytes, guaranteeing NUL termination.
pub fn bytes_to_fixed_ansi_buf(src: &[u8], max_len: usize) -> Vec<u8> {
    if max_len == 0 {
        return Vec::new();
    }
    let mut out = vec![0u8; max_len];
    let copy_len = src.len().min(max_len - 1);
    out[..copy_len].copy_from_slice(&src[..copy_len]);
    out[copy_len] = 0;
    out
}

/// Encodes a 16-byte Windows `GUID` into a 24-character NUL-terminated PostScript-safe Base64 ID.
///
/// Exact equivalent of `format_guid_b64` in `SkFontHost_win.cpp` (using `SkBase64::Encode` with
/// `postscript_safe_base64_encode`).
pub fn format_guid_b64(guid_bytes: &[u8; 16]) -> [u8; 25] {
    let mut out = [0u8; 25];
    let mut in_idx = 0;
    let mut out_idx = 0;
    while in_idx + 3 <= 16 {
        let b0 = guid_bytes[in_idx] as usize;
        let b1 = guid_bytes[in_idx + 1] as usize;
        let b2 = guid_bytes[in_idx + 2] as usize;
        out[out_idx] = PS_SAFE_B64_ALPHABET[b0 >> 2];
        out[out_idx + 1] = PS_SAFE_B64_ALPHABET[((b0 & 0x03) << 4) | (b1 >> 4)];
        out[out_idx + 2] = PS_SAFE_B64_ALPHABET[((b1 & 0x0F) << 2) | (b2 >> 6)];
        out[out_idx + 3] = PS_SAFE_B64_ALPHABET[b2 & 0x3F];
        in_idx += 3;
        out_idx += 4;
    }
    // 16 % 3 == 1 remaining byte
    let rem = guid_bytes[15] as usize;
    out[out_idx] = PS_SAFE_B64_ALPHABET[rem >> 2];
    out[out_idx + 1] = PS_SAFE_B64_ALPHABET[(rem & 0x03) << 4];
    out[out_idx + 2] = PS_SAFE_B64_ALPHABET[64]; // '='
    out[out_idx + 3] = PS_SAFE_B64_ALPHABET[64]; // '='
    out[24] = 0;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_utf16_roundtrip_ascii_and_unicode() {
        let input = "Segoe UI — 日本語 😀";
        let utf16 = utf8_to_utf16_nul(input.as_bytes());
        assert_eq!(*utf16.last().unwrap(), 0);
        let back = utf16_nul_to_utf8(&utf16);
        assert_eq!(back, input.as_bytes());
    }

    #[test]
    fn unichar_bmp_and_surrogate() {
        let (u_bmp, len_bmp) = unichar_to_utf16('A' as u32);
        assert_eq!(len_bmp, 1);
        assert_eq!(u_bmp[0], 0x0041);

        let (u_emoji, len_emoji) = unichar_to_utf16(0x1F600);
        assert_eq!(len_emoji, 2);
        assert_eq!(u_emoji, [0xD83D, 0xDE00]);
    }

    #[test]
    fn cmap_entries_encoding() {
        let encoded = cmap_entries_to_utf16(&[(0x1F600, 0xFE0F), (0x0041, 0)]);
        assert_eq!(encoded, vec![0xD83D, 0xDE00, 0xFE0F, 0x0041]);
    }

    #[test]
    fn fixed_buf_truncation() {
        let buf = utf8_to_fixed_utf16_buf(b"ABCDEFGHIJ", 5);
        assert_eq!(buf, vec!['A' as u16, 'B' as u16, 'C' as u16, 'D' as u16, 0]);
        let ansi = bytes_to_fixed_ansi_buf(b"ABCDEFGHIJ", 5);
        assert_eq!(ansi, vec![b'A', b'B', b'C', b'D', 0]);
    }

    #[test]
    fn guid_base64_format() {
        let zeros = [0u8; 16];
        let enc = format_guid_b64(&zeros);
        assert_eq!(&enc[..24], b"AAAAAAAAAAAAAAAAAAAAAA==");
        assert_eq!(enc[24], 0);

        let all_ff = [0xFFu8; 16];
        let enc_ff = format_guid_b64(&all_ff);
        // No '/' character (PostScript safe uses '-' and '_')
        assert!(!enc_ff.contains(&b'/'));
        assert!(!enc_ff.contains(&b'+'));
        assert_eq!(&enc_ff[..24], b"_____________________w==");
        assert_eq!(enc_ff[24], 0);
    }
}
