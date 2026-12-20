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

/// Returns the length of the leading pure-ASCII prefix (`b < 0x80`) of `bytes`.
#[inline]
pub fn ascii_prefix_len(bytes: &[u8]) -> usize {
    #[cfg(target_endian = "little")]
    {
        const HI_BITS: u64 = 0x8080_8080_8080_8080;
        let mut pos = 0usize;
        let (chunks, rem) = bytes.as_chunks::<8>();
        for c in chunks {
            let m = u64::from_ne_bytes(*c) & HI_BITS;
            if m != 0 {
                return pos + (m.trailing_zeros() as usize >> 3);
            }
            pos += 8;
        }
        for &b in rem {
            if b >= 0x80 {
                return pos;
            }
            pos += 1;
        }
        pos
    }
    #[cfg(not(target_endian = "little"))]
    {
        let mut i = 0;
        while i < bytes.len() && bytes[i] < 0x80 {
            i += 1;
        }
        i
    }
}

/// Counts UTF-8 codepoints matching `SkUTF::CountUTF8`.
/// Returns `-1` if `bytes` contains invalid UTF-8.
pub fn count_utf8(bytes: &[u8]) -> i32 {
    let mut count = 0i32;
    let mut pos = 0usize;
    while pos < bytes.len() {
        let ascii = ascii_prefix_len(&bytes[pos..]);
        if ascii > 0 {
            count += ascii as i32;
            pos += ascii;
            if pos >= bytes.len() {
                break;
            }
        }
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

/// Converts UTF-8 bytes into a caller-supplied UTF-16 slice, returning `Some(units_written)`
/// or `None` on invalid UTF-8 / insufficient capacity.
pub fn utf8_to_utf16_into(bytes: &[u8], dst: &mut [u16]) -> Option<usize> {
    let mut pos = 0usize;
    let mut out_pos = 0usize;
    while pos < bytes.len() {
        let b = bytes[pos];
        if b < 0x80 {
            if out_pos >= dst.len() {
                return None;
            }
            dst[out_pos] = b as u16;
            pos += 1;
            out_pos += 1;
            continue;
        }
        let (uni, consumed) = next_utf8(&bytes[pos..]);
        if uni < 0 {
            return None;
        }
        let (units, len) = to_utf16(uni);
        if len == 0 || out_pos + len > dst.len() {
            return None;
        }
        dst[out_pos..out_pos + len].copy_from_slice(&units[..len]);
        out_pos += len;
        pos += consumed;
    }
    Some(out_pos)
}

/// Safe AVX2 (16–32 bytes/iter ASCII fast path) UTF-8 to UTF-16 conversion.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn utf8_to_utf16_into_avx2(src: &[u8], dst: &mut [u16]) -> Option<usize> {
    use core::arch::x86_64::*;

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_m256i(b: &[u8; 32]) -> __m256i {
        let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
        let q2 = i64::from_ne_bytes([b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23]]);
        let q3 = i64::from_ne_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]);
        _mm256_setr_epi64x(q0, q1, q2, q3)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_m128i(b: &[u8; 16]) -> __m128i {
        let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
        _mm_set_epi64x(q1, q0)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_u16x16(v: __m256i, out: &mut [u16; 16]) {
        let lo = _mm256_castsi256_si128(v);
        let hi = _mm256_extracti128_si256::<1>(v);
        let q0 = _mm_extract_epi64::<0>(lo) as u64;
        let q1 = _mm_extract_epi64::<1>(lo) as u64;
        let q2 = _mm_extract_epi64::<0>(hi) as u64;
        let q3 = _mm_extract_epi64::<1>(hi) as u64;
        *out = [
            q0 as u16,
            (q0 >> 16) as u16,
            (q0 >> 32) as u16,
            (q0 >> 48) as u16,
            q1 as u16,
            (q1 >> 16) as u16,
            (q1 >> 32) as u16,
            (q1 >> 48) as u16,
            q2 as u16,
            (q2 >> 16) as u16,
            (q2 >> 32) as u16,
            (q2 >> 48) as u16,
            q3 as u16,
            (q3 >> 16) as u16,
            (q3 >> 32) as u16,
            (q3 >> 48) as u16,
        ];
    }

    let mut pos = 0usize;
    let mut out_pos = 0usize;

    while src.len() - pos >= 32 && dst.len() - out_pos >= 32 {
        let (c32, _) = src[pos..].as_chunks::<32>();
        let v = load_m256i(&c32[0]);
        let mask = _mm256_movemask_epi8(v) as u32;
        if mask == 0 {
            let lo = _mm256_cvtepu8_epi16(_mm256_castsi256_si128(v));
            let hi = _mm256_cvtepu8_epi16(_mm256_extracti128_si256::<1>(v));
            let (d0, _) = dst[out_pos..].as_chunks_mut::<16>();
            store_u16x16(lo, &mut d0[0]);
            let (d1, _) = dst[out_pos + 16..].as_chunks_mut::<16>();
            store_u16x16(hi, &mut d1[0]);
            pos += 32;
            out_pos += 32;
            continue;
        }
        let mut ascii_run = mask.trailing_zeros() as usize;
        if ascii_run >= 16 {
            let lo = _mm256_cvtepu8_epi16(_mm256_castsi256_si128(v));
            let (d0, _) = dst[out_pos..].as_chunks_mut::<16>();
            store_u16x16(lo, &mut d0[0]);
            pos += 16;
            out_pos += 16;
            ascii_run -= 16;
        }
        for i in 0..ascii_run {
            dst[out_pos + i] = src[pos + i] as u16;
        }
        pos += ascii_run;
        out_pos += ascii_run;

        let (uni, consumed) = next_utf8(&src[pos..]);
        if uni < 0 {
            return None;
        }
        let (units, len) = to_utf16(uni);
        if len == 0 || out_pos + len > dst.len() {
            return None;
        }
        dst[out_pos..out_pos + len].copy_from_slice(&units[..len]);
        out_pos += len;
        pos += consumed;
    }

    if src.len() - pos >= 16 && dst.len() - out_pos >= 16 {
        let (c16, _) = src[pos..].as_chunks::<16>();
        let v16 = load_m128i(&c16[0]);
        if _mm_movemask_epi8(v16) == 0 {
            let wide = _mm256_cvtepu8_epi16(v16);
            let (d0, _) = dst[out_pos..].as_chunks_mut::<16>();
            store_u16x16(wide, &mut d0[0]);
            pos += 16;
            out_pos += 16;
        }
    }

    let tail = utf8_to_utf16_into(&src[pos..], &mut dst[out_pos..])?;
    Some(out_pos + tail)
}

/// Converts UTF-8 bytes to UTF-16 code units matching `SkUTF::UTF8ToUTF16`.
/// Returns `None` on invalid UTF-8.
pub fn utf8_to_utf16(bytes: &[u8]) -> Option<Vec<u16>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    let mut out = vec![0u16; bytes.len()];
    let written = utf8_to_utf16_into(bytes, &mut out)?;
    out.truncate(written);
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
