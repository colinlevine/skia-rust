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

/// Returns the length of the leading pure-ASCII prefix (`b < 0x80`) of `bytes`.
///
/// Uses safe 8-byte SWAR on all architectures (auto-vectorizable). For runtime-dispatched
/// 32-byte AVX2 on `x86_64`, use [`ascii_prefix_len_avx2`].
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
        ascii_prefix_len_scalar(bytes)
    }
}

/// Safe AVX2 (32 bytes/iter) implementation of [`ascii_prefix_len`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn ascii_prefix_len_avx2(bytes: &[u8]) -> usize {
    simd_x86::ascii_prefix_len_avx2(bytes)
}

/// Safe AVX2 (32 bytes/iter) `is_ascii` check.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn is_ascii_avx2(bytes: &[u8]) -> bool {
    simd_x86::ascii_prefix_len_avx2(bytes) == bytes.len()
}

/// Scalar implementation of `ascii_prefix_len`.
#[inline]
pub fn ascii_prefix_len_scalar(bytes: &[u8]) -> usize {
    let mut i = 0;
    while i < bytes.len() && bytes[i] < 0x80 {
        i += 1;
    }
    i
}

/// Returns `true` iff every byte in `bytes` is ASCII (`< 0x80`).
#[inline]
pub fn is_ascii(bytes: &[u8]) -> bool {
    ascii_prefix_len(bytes) == bytes.len()
}

/// Counts UTF-8 codepoints matching `SkUTF::CountUTF8`.
/// Returns `-1` if `bytes` contains invalid UTF-8.
pub fn count_utf8(bytes: &[u8]) -> i32 {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos < bytes.len() {
        let ascii = ascii_prefix_len(&bytes[pos..]);
        if ascii > 0 {
            count += ascii;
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
    count as i32
}

/// Safe AVX2-accelerated `count_utf8`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn count_utf8_avx2(bytes: &[u8]) -> i32 {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos < bytes.len() {
        let ascii = simd_x86::ascii_prefix_len_avx2(&bytes[pos..]);
        if ascii > 0 {
            count += ascii;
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
    count as i32
}

/// Converts a UTF-8 byte slice into a caller-supplied UTF-16 buffer, returning
/// `Some(units_written)` on success or `None` on invalid UTF-8 or insufficient capacity.
///
/// For runtime-dispatched 16–32 bytes/iter AVX2 on `x86_64`, use [`utf8_to_utf16_into_avx2`].
#[inline]
pub fn utf8_to_utf16_into(src: &[u8], dst: &mut [u16]) -> Option<usize> {
    utf8_to_utf16_into_scalar(src, dst)
}

/// Safe AVX2 (16–32 bytes/iter ASCII fast path) implementation of [`utf8_to_utf16_into`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn utf8_to_utf16_into_avx2(src: &[u8], dst: &mut [u16]) -> Option<usize> {
    simd_x86::utf8_to_utf16_into_avx2(src, dst)
}

/// Safe AVX2 implementation of [`utf8_to_utf16`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn utf8_to_utf16_avx2(src: &[u8]) -> Option<Vec<u16>> {
    if src.is_empty() {
        return Some(Vec::new());
    }
    let mut out = vec![0u16; src.len()];
    let written = simd_x86::utf8_to_utf16_into_avx2(src, &mut out)?;
    out.truncate(written);
    Some(out)
}

/// Scalar (with SWAR ASCII prefix fast path) implementation of `utf8_to_utf16_into`.
pub fn utf8_to_utf16_into_scalar(src: &[u8], dst: &mut [u16]) -> Option<usize> {
    let mut pos = 0usize;
    let mut out_pos = 0usize;
    while pos < src.len() {
        let b = src[pos];
        if b < 0x80 {
            if out_pos >= dst.len() {
                return None;
            }
            dst[out_pos] = b as u16;
            pos += 1;
            out_pos += 1;
            continue;
        }
        let (uni, consumed) = next_utf8(&src[pos..]);
        pos += consumed;
        if uni < 0 {
            return None;
        }
        let (buf, count) = to_utf16(uni);
        if count == 0 || out_pos + count > dst.len() {
            return None;
        }
        dst[out_pos..out_pos + count].copy_from_slice(&buf[..count]);
        out_pos += count;
    }
    Some(out_pos)
}

/// Converts a UTF-8 byte slice to UTF-16 code units, matching
/// `SkUnicode::convertUtf8ToUtf16`.
///
/// Returns `None` if `src` contains invalid UTF-8 (matching `SkUTF::UTF8ToUTF16 < 0`).
pub fn utf8_to_utf16(src: &[u8]) -> Option<Vec<u16>> {
    if src.is_empty() {
        return Some(Vec::new());
    }
    let mut out = vec![0u16; src.len()];
    let written = utf8_to_utf16_into(src, &mut out)?;
    out.truncate(written);
    Some(out)
}

/// Converts a UTF-16 code unit slice into a caller-supplied UTF-8 byte buffer, returning
/// `Some(bytes_written)` on success or `None` on invalid UTF-16 or insufficient capacity.
///
/// For runtime-dispatched 16–32 units/iter AVX2 on `x86_64`, use [`utf16_to_utf8_into_avx2`].
#[inline]
pub fn utf16_to_utf8_into(src: &[u16], dst: &mut [u8]) -> Option<usize> {
    utf16_to_utf8_into_scalar(src, dst)
}

/// Safe AVX2 (16–32 units/iter ASCII fast path) implementation of [`utf16_to_utf8_into`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn utf16_to_utf8_into_avx2(src: &[u16], dst: &mut [u8]) -> Option<usize> {
    simd_x86::utf16_to_utf8_into_avx2(src, dst)
}

/// Safe AVX2 implementation of [`utf16_to_utf8`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn utf16_to_utf8_avx2(src: &[u16]) -> Option<Vec<u8>> {
    if src.is_empty() {
        return Some(Vec::new());
    }
    let mut out = vec![0u8; src.len()];
    let (in_done, out_done) = simd_x86::utf16_ascii_prefix_to_utf8_avx2(src, &mut out);
    if in_done == src.len() {
        out.truncate(out_done);
        return Some(out);
    }
    out.truncate(out_done);
    let mut pos = in_done;
    while pos < src.len() {
        let u = src[pos];
        if u < 0x80 {
            out.push(u as u8);
            pos += 1;
            continue;
        }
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

/// Scalar implementation of `utf16_to_utf8_into`.
pub fn utf16_to_utf8_into_scalar(src: &[u16], dst: &mut [u8]) -> Option<usize> {
    let mut pos = 0usize;
    let mut out_pos = 0usize;
    while pos < src.len() {
        let u = src[pos];
        if u < 0x80 {
            if out_pos >= dst.len() {
                return None;
            }
            dst[out_pos] = u as u8;
            pos += 1;
            out_pos += 1;
            continue;
        }
        let (uni, consumed) = next_utf16(&src[pos..]);
        pos += consumed;
        if uni < 0 {
            return None;
        }
        let (buf, count) = to_utf8(uni);
        if count == 0 || out_pos + count > dst.len() {
            return None;
        }
        dst[out_pos..out_pos + count].copy_from_slice(&buf[..count]);
        out_pos += count;
    }
    Some(out_pos)
}

/// Converts a UTF-16 code unit slice to UTF-8 bytes, matching
/// `SkUnicode::convertUtf16ToUtf8`.
///
/// Returns `None` if `src` contains invalid UTF-16 (matching `SkUTF::UTF16ToUTF8 < 0`).
pub fn utf16_to_utf8(src: &[u16]) -> Option<Vec<u8>> {
    if src.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(src.len());
    let mut pos = 0usize;
    while pos < src.len() {
        let u = src[pos];
        if u < 0x80 {
            out.push(u as u8);
            pos += 1;
            continue;
        }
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

#[cfg(target_arch = "x86_64")]
mod simd_x86 {
    use core::arch::x86_64::*;

    use super::{next_utf16, next_utf8, to_utf16, to_utf8};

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
    fn store_m256i(v: __m256i, out: &mut [u8; 32]) {
        let lo = _mm256_castsi256_si128(v);
        let hi = _mm256_extracti128_si256::<1>(v);
        let b0 = _mm_extract_epi64::<0>(lo).to_ne_bytes();
        let b1 = _mm_extract_epi64::<1>(lo).to_ne_bytes();
        let b2 = _mm_extract_epi64::<0>(hi).to_ne_bytes();
        let b3 = _mm_extract_epi64::<1>(hi).to_ne_bytes();
        *out = [
            b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7], b1[0], b1[1], b1[2], b1[3],
            b1[4], b1[5], b1[6], b1[7], b2[0], b2[1], b2[2], b2[3], b2[4], b2[5], b2[6], b2[7],
            b3[0], b3[1], b3[2], b3[3], b3[4], b3[5], b3[6], b3[7],
        ];
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_m128i(v: __m128i, out: &mut [u8; 16]) {
        let b0 = _mm_extract_epi64::<0>(v).to_ne_bytes();
        let b1 = _mm_extract_epi64::<1>(v).to_ne_bytes();
        *out = [
            b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7], b1[0], b1[1], b1[2], b1[3],
            b1[4], b1[5], b1[6], b1[7],
        ];
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_u16x16(u: &[u16; 16]) -> __m256i {
        let q0 = (u[0] as u64)
            | ((u[1] as u64) << 16)
            | ((u[2] as u64) << 32)
            | ((u[3] as u64) << 48);
        let q1 = (u[4] as u64)
            | ((u[5] as u64) << 16)
            | ((u[6] as u64) << 32)
            | ((u[7] as u64) << 48);
        let q2 = (u[8] as u64)
            | ((u[9] as u64) << 16)
            | ((u[10] as u64) << 32)
            | ((u[11] as u64) << 48);
        let q3 = (u[12] as u64)
            | ((u[13] as u64) << 16)
            | ((u[14] as u64) << 32)
            | ((u[15] as u64) << 48);
        _mm256_setr_epi64x(q0 as i64, q1 as i64, q2 as i64, q3 as i64)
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

    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack_u16_to_u8_32(lo: __m256i, hi: __m256i) -> __m256i {
        _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packus_epi16(lo, hi))
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack_u16_to_u8_16(v: __m256i) -> __m128i {
        let p = _mm256_packus_epi16(v, v);
        let lo = _mm256_castsi256_si128(p);
        let hi = _mm256_extracti128_si256::<1>(p);
        _mm_unpacklo_epi64(lo, hi)
    }

    #[inline(always)]
    fn first_chunk<T, const N: usize>(s: &[T]) -> &[T; N] {
        let (chunks, _) = s.as_chunks::<N>();
        &chunks[0]
    }

    #[inline(always)]
    fn first_chunk_mut<T, const N: usize>(s: &mut [T]) -> &mut [T; N] {
        let (chunks, _) = s.as_chunks_mut::<N>();
        &mut chunks[0]
    }

    #[target_feature(enable = "avx2")]
    pub fn ascii_prefix_len_avx2(bytes: &[u8]) -> usize {
        let mut pos = 0usize;
        let (chunks32, rem32) = bytes.as_chunks::<32>();
        for c in chunks32 {
            let v = load_m256i(c);
            let mask = _mm256_movemask_epi8(v) as u32;
            if mask != 0 {
                return pos + mask.trailing_zeros() as usize;
            }
            pos += 32;
        }
        let (chunks16, rem16) = rem32.as_chunks::<16>();
        if let Some(c) = chunks16.first() {
            let v = load_m128i(c);
            let mask = _mm_movemask_epi8(v) as u32;
            if mask != 0 {
                return pos + mask.trailing_zeros() as usize;
            }
            pos += 16;
        }
        for &b in rem16 {
            if b >= 0x80 {
                return pos;
            }
            pos += 1;
        }
        pos
    }

    #[target_feature(enable = "avx2")]
    pub fn utf8_to_utf16_into_avx2(src: &[u8], dst: &mut [u16]) -> Option<usize> {
        let mut pos = 0usize;
        let mut out_pos = 0usize;

        while src.len() - pos >= 32 && dst.len() - out_pos >= 32 {
            let v = load_m256i(first_chunk::<u8, 32>(&src[pos..]));
            let mask = _mm256_movemask_epi8(v) as u32;
            if mask == 0 {
                let lo = _mm256_cvtepu8_epi16(_mm256_castsi256_si128(v));
                let hi = _mm256_cvtepu8_epi16(_mm256_extracti128_si256::<1>(v));
                store_u16x16(lo, first_chunk_mut::<u16, 16>(&mut dst[out_pos..]));
                store_u16x16(hi, first_chunk_mut::<u16, 16>(&mut dst[out_pos + 16..]));
                pos += 32;
                out_pos += 32;
                continue;
            }
            let mut ascii_run = mask.trailing_zeros() as usize;
            if ascii_run >= 16 {
                let lo = _mm256_cvtepu8_epi16(_mm256_castsi256_si128(v));
                store_u16x16(lo, first_chunk_mut::<u16, 16>(&mut dst[out_pos..]));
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
            pos += consumed;
            if uni < 0 {
                return None;
            }
            let (buf, count) = to_utf16(uni);
            if count == 0 || out_pos + count > dst.len() {
                return None;
            }
            dst[out_pos..out_pos + count].copy_from_slice(&buf[..count]);
            out_pos += count;
        }

        if src.len() - pos >= 16 && dst.len() - out_pos >= 16 {
            let v16 = load_m128i(first_chunk::<u8, 16>(&src[pos..]));
            let mask = _mm_movemask_epi8(v16) as u32;
            if mask == 0 {
                let wide = _mm256_cvtepu8_epi16(v16);
                store_u16x16(wide, first_chunk_mut::<u16, 16>(&mut dst[out_pos..]));
                pos += 16;
                out_pos += 16;
            }
        }

        while pos < src.len() {
            let b = src[pos];
            if b < 0x80 {
                if out_pos >= dst.len() {
                    return None;
                }
                dst[out_pos] = b as u16;
                pos += 1;
                out_pos += 1;
                continue;
            }
            let (uni, consumed) = next_utf8(&src[pos..]);
            pos += consumed;
            if uni < 0 {
                return None;
            }
            let (buf, count) = to_utf16(uni);
            if count == 0 || out_pos + count > dst.len() {
                return None;
            }
            dst[out_pos..out_pos + count].copy_from_slice(&buf[..count]);
            out_pos += count;
        }
        Some(out_pos)
    }

    #[target_feature(enable = "avx2")]
    pub fn utf16_ascii_prefix_to_utf8_avx2(src: &[u16], dst: &mut [u8]) -> (usize, usize) {
        let non_ascii = _mm256_set1_epi16(!0x007Fi16);
        let mut pos = 0usize;
        let mut out_pos = 0usize;

        while src.len() - pos >= 32 && dst.len() - out_pos >= 32 {
            let v0 = load_u16x16(first_chunk::<u16, 16>(&src[pos..]));
            let v1 = load_u16x16(first_chunk::<u16, 16>(&src[pos + 16..]));
            if _mm256_testz_si256(_mm256_or_si256(v0, v1), non_ascii) != 0 {
                let packed = pack_u16_to_u8_32(v0, v1);
                store_m256i(packed, first_chunk_mut::<u8, 32>(&mut dst[out_pos..]));
                pos += 32;
                out_pos += 32;
                continue;
            }
            if _mm256_testz_si256(v0, non_ascii) != 0 {
                let packed = pack_u16_to_u8_16(v0);
                store_m128i(packed, first_chunk_mut::<u8, 16>(&mut dst[out_pos..]));
                pos += 16;
                out_pos += 16;
            }
            break;
        }

        if src.len() - pos >= 16 && dst.len() - out_pos >= 16 {
            let v0 = load_u16x16(first_chunk::<u16, 16>(&src[pos..]));
            if _mm256_testz_si256(v0, non_ascii) != 0 {
                let packed = pack_u16_to_u8_16(v0);
                store_m128i(packed, first_chunk_mut::<u8, 16>(&mut dst[out_pos..]));
                pos += 16;
                out_pos += 16;
            }
        }

        (pos, out_pos)
    }

    #[target_feature(enable = "avx2")]
    pub fn utf16_to_utf8_into_avx2(src: &[u16], dst: &mut [u8]) -> Option<usize> {
        let non_ascii = _mm256_set1_epi16(!0x007Fi16);
        let mut pos = 0usize;
        let mut out_pos = 0usize;

        while src.len() - pos >= 32 && dst.len() - out_pos >= 32 {
            let v0 = load_u16x16(first_chunk::<u16, 16>(&src[pos..]));
            let v1 = load_u16x16(first_chunk::<u16, 16>(&src[pos + 16..]));
            if _mm256_testz_si256(_mm256_or_si256(v0, v1), non_ascii) != 0 {
                let packed = pack_u16_to_u8_32(v0, v1);
                store_m256i(packed, first_chunk_mut::<u8, 32>(&mut dst[out_pos..]));
                pos += 32;
                out_pos += 32;
                continue;
            }
            if _mm256_testz_si256(v0, non_ascii) != 0 {
                let packed = pack_u16_to_u8_16(v0);
                store_m128i(packed, first_chunk_mut::<u8, 16>(&mut dst[out_pos..]));
                pos += 16;
                out_pos += 16;
            }
            while pos < src.len() && src[pos] < 0x80 {
                if out_pos >= dst.len() {
                    return None;
                }
                dst[out_pos] = src[pos] as u8;
                pos += 1;
                out_pos += 1;
            }
            if pos < src.len() {
                let (uni, consumed) = next_utf16(&src[pos..]);
                pos += consumed;
                if uni < 0 {
                    return None;
                }
                let (buf, count) = to_utf8(uni);
                if count == 0 || out_pos + count > dst.len() {
                    return None;
                }
                dst[out_pos..out_pos + count].copy_from_slice(&buf[..count]);
                out_pos += count;
            }
        }

        if src.len() - pos >= 16 && dst.len() - out_pos >= 16 {
            let v0 = load_u16x16(first_chunk::<u16, 16>(&src[pos..]));
            if _mm256_testz_si256(v0, non_ascii) != 0 {
                let packed = pack_u16_to_u8_16(v0);
                store_m128i(packed, first_chunk_mut::<u8, 16>(&mut dst[out_pos..]));
                pos += 16;
                out_pos += 16;
            }
        }

        while pos < src.len() {
            let u = src[pos];
            if u < 0x80 {
                if out_pos >= dst.len() {
                    return None;
                }
                dst[out_pos] = u as u8;
                pos += 1;
                out_pos += 1;
                continue;
            }
            let (uni, consumed) = next_utf16(&src[pos..]);
            pos += consumed;
            if uni < 0 {
                return None;
            }
            let (buf, count) = to_utf8(uni);
            if count == 0 || out_pos + count > dst.len() {
                return None;
            }
            dst[out_pos..out_pos + count].copy_from_slice(&buf[..count]);
            out_pos += count;
        }
        Some(out_pos)
    }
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
    let first_ascii = ascii_prefix_len(utf8);
    if first_ascii == utf8.len() {
        let mapping: Vec<usize> = (0..=utf8.len()).collect();
        return UtfConversionMapping {
            utf8_index_for_utf16_index: mapping.clone(),
            utf16_index_for_utf8_index: mapping,
        };
    }

    let mut utf8_for_utf16 = Vec::with_capacity(utf8.len() + 1);
    let mut utf16_for_utf8 = Vec::with_capacity(utf8.len() + 1);

    for i in 0..first_ascii {
        utf8_for_utf16.push(i);
        utf16_for_utf8.push(i);
    }

    let mut pos = first_ascii;
    while pos < utf8.len() {
        let ascii = ascii_prefix_len(&utf8[pos..]);
        if ascii > 0 {
            let base16 = utf8_for_utf16.len();
            for k in 0..ascii {
                utf8_for_utf16.push(pos + k);
                utf16_for_utf8.push(base16 + k);
            }
            pos += ascii;
            if pos >= utf8.len() {
                break;
            }
        }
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

/// Zero-allocation forward streaming mapper from monotonically non-decreasing
/// UTF-16 code unit offsets to UTF-8 byte offsets, bit-identical to indexing into
/// `extract_utf_conversion_mapping(utf8).utf8_index_for_utf16_index`.
pub struct Utf16ToUtf8Cursor<'a> {
    utf8: &'a [u8],
    pos8: usize,
    pos16: usize,
    prev_char_start8: usize,
}

impl<'a> Utf16ToUtf8Cursor<'a> {
    #[inline]
    pub fn new(utf8: &'a [u8]) -> Self {
        Self {
            utf8,
            pos8: 0,
            pos16: 0,
            prev_char_start8: 0,
        }
    }

    /// Maps a monotonically non-decreasing `target16` UTF-16 code unit offset
    /// to its corresponding UTF-8 byte offset.
    #[inline]
    pub fn map_next(&mut self, target16: usize) -> usize {
        while self.pos16 < target16 && self.pos8 < self.utf8.len() {
            if self.utf8[self.pos8] < 0x80 {
                let ascii = ascii_prefix_len(&self.utf8[self.pos8..]);
                let step = ascii.min(target16 - self.pos16);
                self.prev_char_start8 = self.pos8 + step - 1;
                self.pos8 += step;
                self.pos16 += step;
            } else {
                self.prev_char_start8 = self.pos8;
                let (u, consumed) = next_utf8(&self.utf8[self.pos8..]);
                let count16 = if utf16_len_for_unichar(u) > 1 { 2 } else { 1 };
                self.pos8 += consumed;
                self.pos16 += count16;
            }
        }
        if target16 == self.pos16 {
            self.pos8
        } else if target16 < self.pos16 {
            self.prev_char_start8
        } else {
            self.utf8.len()
        }
    }
}

/// Maps a slice of UTF-16 code unit positions to their corresponding UTF-8 byte positions
/// using `extract_utf_conversion_mapping` (used by `SkUnicode_icu::getUtf8Words`).
pub fn map_utf16_positions_to_utf8(utf8: &[u8], utf16_positions: &[usize]) -> Vec<usize> {
    if is_ascii(utf8) {
        let len = utf8.len();
        return utf16_positions.iter().map(|&p| p.min(len)).collect();
    }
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

    #[test]
    fn avx2_vs_scalar_ascii_and_utf_edge_lengths_0_to_67() {
        for len in 0..=67usize {
            let ascii: Vec<u8> = (0..len).map(|i| ((i * 37) % 128) as u8).collect();
            assert_eq!(ascii_prefix_len(&ascii), ascii_prefix_len_scalar(&ascii));
            assert_eq!(ascii_prefix_len(&ascii), len);
            assert!(is_ascii(&ascii));
            assert_eq!(count_utf8(&ascii), len as i32);

            // UTF-8 -> UTF-16 scalar vs AVX2
            let mut dst_simd = vec![0u16; len + 4];
            let mut dst_scalar = vec![0u16; len + 4];
            let n_simd = utf8_to_utf16_into(&ascii, &mut dst_simd).unwrap();
            let n_scalar = utf8_to_utf16_into_scalar(&ascii, &mut dst_scalar).unwrap();
            assert_eq!(n_simd, n_scalar);
            assert_eq!(&dst_simd[..n_simd], &dst_scalar[..n_scalar]);
            assert_eq!(utf8_to_utf16(&ascii).unwrap(), &dst_scalar[..n_scalar]);

            // UTF-16 -> UTF-8 scalar vs AVX2
            let mut out_simd = vec![0u8; len * 3 + 4];
            let mut out_scalar = vec![0u8; len * 3 + 4];
            let m_simd = utf16_to_utf8_into(&dst_simd[..n_simd], &mut out_simd).unwrap();
            let m_scalar = utf16_to_utf8_into_scalar(&dst_simd[..n_simd], &mut out_scalar).unwrap();
            assert_eq!(m_simd, m_scalar);
            assert_eq!(&out_simd[..m_simd], &out_scalar[..m_scalar]);
            assert_eq!(&out_simd[..m_simd], ascii.as_slice());
            assert_eq!(utf16_to_utf8(&dst_simd[..n_simd]).unwrap(), ascii);

            // Inject non-ASCII at every position 0..len
            for pos in 0..len {
                let mut mixed = ascii.clone();
                // Replace byte at pos with 2-byte, 3-byte, or 4-byte UTF-8
                let replacement: &[u8] = match pos % 3 {
                    0 => "é".as_bytes(),
                    1 => "中".as_bytes(),
                    _ => "😀".as_bytes(),
                };
                mixed.splice(pos..pos + 1, replacement.iter().copied());
                assert_eq!(ascii_prefix_len(&mixed), pos);
                assert_eq!(ascii_prefix_len(&mixed), ascii_prefix_len_scalar(&mixed));
                assert!(!is_ascii(&mixed));

                let mut u16_a = vec![0u16; mixed.len() + 4];
                let mut u16_b = vec![0u16; mixed.len() + 4];
                let na = utf8_to_utf16_into(&mixed, &mut u16_a).unwrap();
                let nb = utf8_to_utf16_into_scalar(&mixed, &mut u16_b).unwrap();
                assert_eq!(na, nb);
                assert_eq!(&u16_a[..na], &u16_b[..nb]);

                let mut u8_a = vec![0u8; na * 3 + 4];
                let mut u8_b = vec![0u8; na * 3 + 4];
                let ma = utf16_to_utf8_into(&u16_a[..na], &mut u8_a).unwrap();
                let mb = utf16_to_utf8_into_scalar(&u16_a[..na], &mut u8_b).unwrap();
                assert_eq!(ma, mb);
                assert_eq!(&u8_a[..ma], &u8_b[..mb]);
                assert_eq!(&u8_a[..ma], mixed.as_slice());
                assert_eq!(utf16_to_utf8(&u16_a[..na]).unwrap(), mixed);
            }
        }
    }

    #[test]
    fn avx2_vs_scalar_invalid_utf8_and_utf16_at_all_offsets() {
        for len in 1..=67usize {
            for bad_pos in 0..len {
                let mut buf = vec![b'A'; len];
                buf[bad_pos] = match bad_pos % 4 {
                    0 => 0x80,
                    1 => 0xC0,
                    2 => 0xF5,
                    _ => 0xFF,
                };
                let mut d1 = vec![0u16; len + 4];
                let mut d2 = vec![0u16; len + 4];
                assert_eq!(utf8_to_utf16_into(&buf, &mut d1), None);
                assert_eq!(utf8_to_utf16_into_scalar(&buf, &mut d2), None);
                assert_eq!(utf8_to_utf16(&buf), None);
                assert_eq!(count_utf8(&buf), -1);

                let mut u16_buf = vec![b'B' as u16; len];
                u16_buf[bad_pos] = if bad_pos % 2 == 0 { 0xD800 } else { 0xDC00 };
                let mut o1 = vec![0u8; len * 3 + 4];
                let mut o2 = vec![0u8; len * 3 + 4];
                assert_eq!(utf16_to_utf8_into(&u16_buf, &mut o1), None);
                assert_eq!(utf16_to_utf8_into_scalar(&u16_buf, &mut o2), None);
                assert_eq!(utf16_to_utf8(&u16_buf), None);
            }
        }
    }

    #[test]
    fn utf16_to_utf8_cursor_matches_mapping_table_exactly() {
        let samples: &[&[u8]] = &[
            b"",
            b"Pure ASCII text longer than 32 bytes for AVX2 prefix testing 0123456789!",
            "aЖ中😀".as_bytes(),
            "Hello, Мир! 日本語 😀😃😄 \u{2028}\u{10FFFF} trailing ascii 0123456789abcdef0123456789abcdef"
                .as_bytes(),
            b"abc\x80def",
            b"0123456789abcdef0123456789abcdef\xE4\xB8\xAD\xF0\x9F\x98\x80end",
        ];
        for &sample in samples {
            let mapping = extract_utf_conversion_mapping(sample);
            let table = &mapping.utf8_index_for_utf16_index;
            let mut cursor = Utf16ToUtf8Cursor::new(sample);
            for i16 in 0..=table.len() + 2 {
                let expected = table.get(i16).copied().unwrap_or(sample.len());
                let got = cursor.map_next(i16);
                assert_eq!(got, expected, "mismatch at i16={} for len={}", i16, sample.len());
            }
            // Also test repeated queries at the same position (e.g. duplicate word breaks)
            let mut cursor2 = Utf16ToUtf8Cursor::new(sample);
            for i16 in 0..table.len() {
                let expected = table[i16];
                assert_eq!(cursor2.map_next(i16), expected);
                assert_eq!(cursor2.map_next(i16), expected);
            }
        }
    }
}
