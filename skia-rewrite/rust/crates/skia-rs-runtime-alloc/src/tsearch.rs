//! Pure-Rust binary search (`SkTSearch`, `SkStrSearch`, `SkStrLCSearch`) and
//! ASCII lower-casing (`SkAutoAsciiToLC`).
//!
//! Ports `src/core/SkTSearch.cpp` and `src/core/SkTSearch.h` bit-for-bit.

use std::cmp::Ordering;

/// Inline stack storage capacity of `SkAutoAsciiToLC` (excludes trailing NUL).
pub const ASCII_TO_LC_INLINE_STORAGE: usize = 64;

/// Generic binary search matching `SkTSearch` in `src/core/SkTSearch.h`.
///
/// Returns `0..count` if found, or `!insert_index` (negative) if not found.
pub fn t_search<T, K, F1, F2>(slice: &[T], key: &K, less_tk: F1, less_kt: F2) -> i32
where
    F1: Fn(&T, &K) -> bool,
    F2: Fn(&K, &T) -> bool,
{
    let count = slice.len();
    if count == 0 {
        return !0;
    }

    let mut lo: usize = 0;
    let mut hi: usize = count - 1;

    while lo < hi {
        let mid = lo + ((hi - lo) >> 1);
        if less_tk(&slice[mid], key) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }

    let elem = &slice[hi];
    let mut result = hi as i32;
    if less_tk(elem, key) {
        result += 1;
        result = !result;
    } else if less_kt(key, elem) {
        result = !result;
    }
    result
}

/// Compares a NUL-terminated string `elem` (slice up to its NUL, without NUL) against
/// `target` of length `target.len()` using exact C `strncmp(elem, target, target_len)`
/// followed by `strlen(elem) > target_len`.
///
/// Mirrors `SkStrSearch` in `src/core/SkTSearch.cpp` bit-for-bit.
#[inline]
pub fn str_cmp_cstr_vs_slice(elem: &[u8], target: &[u8]) -> Ordering {
    let target_len = target.len();
    for (i, &b) in target.iter().enumerate() {
        let a = elem.get(i).copied().unwrap_or(0);
        if a != b {
            return a.cmp(&b);
        }
        if a == 0 {
            // Both `a` and `b` are NUL: C `strncmp` stops here and returns 0,
            // and `strlen(elem) == i < target_len`, so `strlen(elem) > target_len` is false.
            return Ordering::Equal;
        }
    }
    if elem.len() > target_len {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// Binary searches a sorted table of `count` NUL-terminated strings retrieved via `get_elem(idx)`.
///
/// Mirrors `SkStrSearch(const char*const* base, int count, const char target[], size_t target_len, size_t elemSize)`
/// bit-for-bit, returning `0..count` if found or `!insert_index` if not found.
pub fn str_search_by<'a, F>(count: i32, target: &[u8], mut get_elem: F) -> i32
where
    F: FnMut(usize) -> &'a [u8],
{
    if count <= 0 {
        return !0;
    }

    let mut lo: i32 = 0;
    let mut hi: i32 = count - 1;

    while lo < hi {
        let mid = lo + ((hi - lo) >> 1);
        let elem = get_elem(mid as usize);
        match str_cmp_cstr_vs_slice(elem, target) {
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
            Ordering::Equal => return mid,
        }
    }

    let elem = get_elem(hi as usize);
    match str_cmp_cstr_vs_slice(elem, target) {
        Ordering::Less => !(hi + 1),
        Ordering::Greater => !hi,
        Ordering::Equal => hi,
    }
}

/// Convenience wrapper over `str_search_by` for a slice of byte slices.
pub fn str_search(table: &[&[u8]], target: &[u8]) -> i32 {
    str_search_by(table.len() as i32, target, |i| table[i])
}

/// Converts a single byte to ASCII lowercase while leaving non-ASCII (UTF-8 high-bit) bytes
/// unchanged.
///
/// Mirrors `SkAutoAsciiToLC`:
/// ```c
/// if ((c & 0x80) == 0) { c = tolower(c); }
/// ```
#[inline]
pub const fn ascii_to_lower_byte(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + (b'a' - b'A')
    } else {
        b
    }
}

/// Writes ASCII-lowercased bytes of `src` into `dst[..src.len()]`.
///
/// `dst` must have length at least `src.len()`.
pub fn ascii_to_lower_into(src: &[u8], dst: &mut [u8]) {
    debug_assert!(dst.len() >= src.len());
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = ascii_to_lower_byte(s);
    }
}

/// Allocates a `Vec<u8>` with ASCII-lowercased bytes of `src`.
pub fn ascii_to_lower_vec(src: &[u8]) -> Vec<u8> {
    src.iter().copied().map(ascii_to_lower_byte).collect()
}

/// Binary searches a sorted table of lower-case NUL-terminated strings, converting `target`
/// to ASCII lower-case first (using stack storage for `<= 64` bytes).
///
/// Mirrors `SkStrLCSearch`.
pub fn str_lc_search_by<'a, F>(count: i32, target: &[u8], get_elem: F) -> i32
where
    F: FnMut(usize) -> &'a [u8],
{
    if target.len() <= ASCII_TO_LC_INLINE_STORAGE {
        let mut buf = [0u8; ASCII_TO_LC_INLINE_STORAGE];
        ascii_to_lower_into(target, &mut buf[..target.len()]);
        str_search_by(count, &buf[..target.len()], get_elem)
    } else {
        let lc = ascii_to_lower_vec(target);
        str_search_by(count, &lc, get_elem)
    }
}

/// Convenience wrapper over `str_lc_search_by` for a slice of byte slices.
pub fn str_lc_search(table: &[&[u8]], target: &[u8]) -> i32 {
    str_lc_search_by(table.len() as i32, target, |i| table[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t_search_empty_and_single() {
        let empty: &[i32] = &[];
        assert_eq!(t_search(empty, &5, |a, b| a < b, |a, b| a < b), !0);

        let one = &[10];
        assert_eq!(t_search(one, &5, |a, b| a < b, |a, b| a < b), !0);
        assert_eq!(t_search(one, &10, |a, b| a < b, |a, b| a < b), 0);
        assert_eq!(t_search(one, &15, |a, b| a < b, |a, b| a < b), !1);
    }

    #[test]
    fn t_search_sorted_and_insert_points() {
        let arr = &[1, 3, 5, 7, 9, 11];
        for (i, v) in arr.iter().enumerate() {
            assert_eq!(t_search(arr, v, |a, b| a < b, |a, b| a < b), i as i32);
        }
        assert_eq!(t_search(arr, &0, |a, b| a < b, |a, b| a < b), !0);
        assert_eq!(t_search(arr, &2, |a, b| a < b, |a, b| a < b), !1);
        assert_eq!(t_search(arr, &6, |a, b| a < b, |a, b| a < b), !3);
        assert_eq!(t_search(arr, &12, |a, b| a < b, |a, b| a < b), !6);
    }

    #[test]
    fn str_search_exact_prefix_and_missing() {
        let table: &[&[u8]] = &[b"alpha", b"beta", b"betamax", b"delta", b"gamma"];
        assert_eq!(str_search(table, b"alpha"), 0);
        assert_eq!(str_search(table, b"beta"), 1);
        assert_eq!(str_search(table, b"betamax"), 2);
        assert_eq!(str_search(table, b"delta"), 3);
        assert_eq!(str_search(table, b"gamma"), 4);

        // Prefix of an element in table must NOT match the longer element
        assert_eq!(str_search(table, b"bet"), !1);
        assert_eq!(str_search(table, b"betam"), !2);
        assert_eq!(str_search(table, b"a"), !0);
        assert_eq!(str_search(table, b"zebra"), !5);
        assert_eq!(str_search(&[], b"alpha"), !0);
    }

    #[test]
    fn str_search_embedded_nul_matches_c_strncmp() {
        let table: &[&[u8]] = &[b"ab", b"abc"];
        // target = b"ab\0xyz" with target_len = 6:
        // strncmp("ab", "ab\0xyz", 6) == 0 and strlen("ab") == 2 <= 6 -> Equal!
        assert_eq!(str_search(table, b"ab\0xyz"), 0);
    }

    #[test]
    fn ascii_to_lc_preserves_utf8_and_lowercases_ascii() {
        let input = b"HeLLo_123!\xC3\x89\xFF"; // UTF-8 É (0xC3 0x89) untouched
        let out = ascii_to_lower_vec(input);
        assert_eq!(out, b"hello_123!\xC3\x89\xFF");
    }

    #[test]
    fn str_lc_search_short_and_long() {
        let long_lower = vec![b'a'; 80];
        let long_upper = vec![b'A'; 80];
        let table: &[&[u8]] = &[&long_lower, b"alice", b"bob", b"charlie"];

        assert_eq!(str_lc_search(table, &long_upper), 0);
        assert_eq!(str_lc_search(table, b"ALICE"), 1);
        assert_eq!(str_lc_search(table, b"BoB"), 2);
        assert_eq!(str_lc_search(table, b"CHARLIE"), 3);
        assert_eq!(str_lc_search(table, b"CAROL"), !3);
    }
}
