#![forbid(unsafe_code)]

//! Safe Rust port of `src/utils/SkParse.cpp`.

#[inline]
fn is_between(c: u8, min: u8, max: u8) -> bool {
    c >= min && c <= max
}

#[inline]
pub(crate) fn is_ws(c: u8) -> bool {
    is_between(c, 1, 32)
}

#[inline]
fn is_digit(c: u8) -> bool {
    is_between(c, b'0', b'9')
}

#[inline]
fn is_sep(c: u8) -> bool {
    is_ws(c) || c == b',' || c == b';'
}

#[inline]
fn to_hex(c: u8) -> i32 {
    if is_digit(c) {
        return (c - b'0') as i32;
    }
    let lc = c | 0x20;
    if is_between(lc, b'a', b'f') {
        (lc + 10 - b'a') as i32
    } else {
        -1
    }
}

#[inline]
fn is_hex(c: u8) -> bool {
    to_hex(c) >= 0
}

#[inline]
fn trim_at_nul(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&b| b == 0) {
        Some(pos) => &bytes[..pos],
        None => bytes,
    }
}

#[inline]
fn skip_ws_offset(bytes: &[u8]) -> usize {
    let mut i = 0;
    while i < bytes.len() && is_ws(bytes[i]) {
        i += 1;
    }
    i
}

#[inline]
fn skip_sep_offset(bytes: &[u8]) -> usize {
    let mut i = 0;
    while i < bytes.len() && is_sep(bytes[i]) {
        i += 1;
    }
    i
}

/// Port of `SkParse::Count(const char str[])`.
pub fn count(bytes: &[u8]) -> i32 {
    let bytes = trim_at_nul(bytes);
    let mut i = 0;
    let mut count = 0i32;
    loop {
        while i < bytes.len() && is_sep(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() {
            return count;
        }
        count += 1;
        while i < bytes.len() && !is_sep(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() {
            return count;
        }
    }
}

/// Port of `SkParse::Count(const char str[], char separator)`.
pub fn count_sep(bytes: &[u8], separator: u8) -> i32 {
    let bytes = trim_at_nul(bytes);
    let mut i = 0;
    let mut count = 0i32;
    loop {
        while i < bytes.len() && bytes[i] == separator {
            i += 1;
        }
        if i >= bytes.len() {
            return count;
        }
        count += 1;
        while i < bytes.len() && bytes[i] != separator {
            i += 1;
        }
        if i >= bytes.len() {
            return count;
        }
    }
}

/// Port of `SkParse::FindHex(const char str[], uint32_t* value)`.
/// Returns `(value, consumed_offset)` where `consumed_offset` points to the trailing NUL or whitespace.
pub fn find_hex(bytes: &[u8]) -> Option<(u32, usize)> {
    let mut i = skip_ws_offset(bytes);
    if i >= bytes.len() || !is_hex(bytes[i]) {
        return None;
    }

    let mut n: u32 = 0;
    let mut max_digits = 8i32;
    while i < bytes.len() {
        let digit = to_hex(bytes[i]);
        if digit < 0 {
            break;
        }
        max_digits -= 1;
        if max_digits < 0 {
            return None;
        }
        n = (n << 4) | (digit as u32);
        i += 1;
    }

    if i == bytes.len() || bytes[i] == 0 || is_ws(bytes[i]) {
        Some((n, i))
    } else {
        None
    }
}

/// Port of `SkParse::FindS32(const char str[], int32_t* value)`.
/// Returns `(value, consumed_offset)`.
pub fn find_s32(bytes: &[u8]) -> Option<(i32, usize)> {
    let mut i = skip_ws_offset(bytes);
    if i >= bytes.len() {
        return None;
    }

    let mut sign = 1i64;
    let mut max_abs_value = i32::MAX as i64;
    if bytes[i] == b'-' {
        sign = -1;
        max_abs_value = -(i32::MIN as i64);
        i += 1;
    }

    if i >= bytes.len() || !is_digit(bytes[i]) {
        return None;
    }

    let mut n = 0i64;
    while i < bytes.len() && is_digit(bytes[i]) {
        n = 10 * n + (bytes[i] - b'0') as i64;
        if n > max_abs_value {
            return None;
        }
        i += 1;
    }

    Some(((sign * n) as i32, i))
}

/// Parse a C99 hexadecimal floating-point literal (after sign and `0x`/`0X`).
/// Returns `Some((f64_magnitude, end_index))` if valid.
fn parse_hex_float(bytes: &[u8], start: usize) -> Option<(f64, usize)> {
    let mut i = start;
    let mut seen_digit = false;
    let mut seen_dot = false;
    let mut sig: u64 = 0;
    let mut sig_bits: i32 = 0;
    let mut exp_adjust: i64 = 0;
    let mut sticky = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'.' && !seen_dot {
            seen_dot = true;
            i += 1;
            continue;
        }
        let d = to_hex(b);
        if d < 0 {
            break;
        }
        seen_digit = true;
        i += 1;
        let d = d as u64;
        if sig == 0 && d == 0 {
            if seen_dot {
                exp_adjust -= 4;
            }
            continue;
        }
        if sig_bits == 0 {
            let lz = (d as u8).leading_zeros() as i32 - 4; // 0..3
            let bits = 4 - lz;
            sig = d;
            sig_bits = bits;
            if seen_dot {
                exp_adjust -= 4;
            }
        } else if sig_bits + 4 <= 60 {
            sig = (sig << 4) | d;
            sig_bits += 4;
            if seen_dot {
                exp_adjust -= 4;
            }
        } else {
            // We have enough bits (>= 57) for exact IEEE-754 f64 rounding (53 bits + guard + round + sticky).
            let take = (60 - sig_bits).max(0);
            if take > 0 {
                let shift_out = 4 - take;
                sig = (sig << take) | (d >> shift_out);
                sig_bits += take;
                if (d & ((1u64 << shift_out) - 1)) != 0 {
                    sticky = true;
                }
                if !seen_dot {
                    exp_adjust += shift_out as i64;
                } else {
                    exp_adjust -= take as i64;
                }
            } else {
                if d != 0 {
                    sticky = true;
                }
                if !seen_dot {
                    exp_adjust += 4;
                }
            }
        }
    }

    if !seen_digit {
        return None;
    }

    let mut end = i;
    let mut bin_exp: i64 = 0;
    if i < bytes.len() && (bytes[i] == b'p' || bytes[i] == b'P') {
        let mut j = i + 1;
        let mut exp_neg = false;
        if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
            exp_neg = bytes[j] == b'-';
            j += 1;
        }
        let exp_digits_start = j;
        let mut e: i64 = 0;
        while j < bytes.len() && is_digit(bytes[j]) {
            if e < 1_000_000 {
                e = e * 10 + (bytes[j] - b'0') as i64;
            }
            j += 1;
        }
        if j > exp_digits_start {
            bin_exp = if exp_neg { -e } else { e };
            end = j;
        }
    }

    if sig == 0 {
        return Some((0.0, end));
    }

    // Value is `sig * 2^(bin_exp + exp_adjust)`, where `sig` has `sig_bits` significant bits
    // (i.e. `2^(sig_bits-1) <= sig < 2^sig_bits`).
    // Unbiased IEEE-754 exponent e2 such that value = 1.xxxx * 2^e2:
    let e2 = bin_exp + exp_adjust + (sig_bits as i64 - 1);
    if e2 > 1023 {
        return Some((f64::INFINITY, end));
    }
    if e2 < -1075 {
        return Some((0.0, end));
    }

    // Target number of precision bits: 53 for normal (e2 >= -1022), else 53 - (-1022 - e2).
    let target_bits = if e2 >= -1022 {
        53i32
    } else {
        (53 + (e2 + 1022) as i32).max(0)
    };

    let (mut mant, mut exp_field) = if target_bits == 0 {
        // Value is strictly < 2^-1074 if !sticky and sig == 1<<(sig_bits-1), or > if more bits.
        // Round to nearest-even toward 0 or 1 ULP (2^-1074):
        let half = 1u64 << (sig_bits - 1);
        let round_up = sig > half || (sig == half && sticky);
        if round_up {
            (1u64, 0u64)
        } else {
            (0u64, 0u64)
        }
    } else {
        let mut m = sig;
        if sig_bits < target_bits {
            m <<= (target_bits - sig_bits) as u32;
        } else if sig_bits > target_bits {
            let shift = (sig_bits - target_bits) as u32;
            let low_mask = (1u64 << shift) - 1;
            let low = m & low_mask;
            let half = 1u64 << (shift - 1);
            m >>= shift;
            let round_up = low > half || (low == half && (sticky || (m & 1) != 0));
            if round_up {
                m += 1;
            }
        }
        if e2 >= -1022 {
            let mut ef = (e2 + 1023) as u64;
            if m >= (1u64 << 53) {
                m >>= 1;
                ef += 1;
            }
            if ef >= 2047 {
                return Some((f64::INFINITY, end));
            }
            (m & ((1u64 << 52) - 1), ef)
        } else {
            if m >= (1u64 << 52) {
                (m & ((1u64 << 52) - 1), 1u64)
            } else {
                (m, 0u64)
            }
        }
    };

    let bits = (exp_field << 52) | mant;
    let _ = (&mut mant, &mut exp_field);
    Some((f64::from_bits(bits), end))
}

/// Pure-Rust C99 `strtod`-compatible prefix parser.
/// Assumes leading Skia whitespace has already been skipped.
/// Returns `Some((f64_value, consumed_len))`.
fn parse_c_strtod(bytes: &[u8]) -> Option<(f64, usize)> {
    if bytes.is_empty() {
        return None;
    }

    let mut i = 0usize;
    let mut neg = false;
    if bytes[i] == b'+' {
        i += 1;
    } else if bytes[i] == b'-' {
        neg = true;
        i += 1;
    }

    if i >= bytes.len() {
        return None;
    }

    let rem = &bytes[i..];

    // Check INF / INFINITY (case-insensitive)
    if rem.len() >= 3 && rem[..3].eq_ignore_ascii_case(b"inf") {
        let len = if rem.len() >= 8 && rem[..8].eq_ignore_ascii_case(b"infinity") {
            8
        } else {
            3
        };
        let val = if neg {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        return Some((val, i + len));
    }

    // Check NAN / NAN(n-char-sequence) (case-insensitive)
    if rem.len() >= 3 && rem[..3].eq_ignore_ascii_case(b"nan") {
        let mut len = 3;
        if rem.len() > 3 && rem[3] == b'(' {
            let mut j = 4;
            while j < rem.len()
                && (rem[j].is_ascii_alphanumeric() || rem[j] == b'_')
            {
                j += 1;
            }
            if j < rem.len() && rem[j] == b')' {
                len = j + 1;
            }
        }
        let val = if neg { -f64::NAN } else { f64::NAN };
        return Some((val, i + len));
    }

    // Check hex float 0x / 0X
    if rem.len() >= 2 && rem[0] == b'0' && (rem[1] == b'x' || rem[1] == b'X') {
        if let Some((mag, end)) = parse_hex_float(bytes, i + 2) {
            let val = if neg { -mag } else { mag };
            return Some((val, end));
        }
        // Per C99 strtod: "0x" with no hex digits parses as "0" and stops at 'x'.
        let val = if neg { -0.0_f64 } else { 0.0_f64 };
        return Some((val, i + 1));
    }

    // Decimal floating-point prefix
    let mut j = i;
    let mut has_digits = false;
    while j < bytes.len() && is_digit(bytes[j]) {
        has_digits = true;
        j += 1;
    }
    if j < bytes.len() && bytes[j] == b'.' {
        j += 1;
        while j < bytes.len() && is_digit(bytes[j]) {
            has_digits = true;
            j += 1;
        }
    }
    if !has_digits {
        return None;
    }

    let mut end = j;
    if j < bytes.len() && (bytes[j] == b'e' || bytes[j] == b'E') {
        let mut k = j + 1;
        if k < bytes.len() && (bytes[k] == b'+' || bytes[k] == b'-') {
            k += 1;
        }
        let exp_start = k;
        while k < bytes.len() && is_digit(bytes[k]) {
            k += 1;
        }
        if k > exp_start {
            end = k;
        }
    }

    // Safe: `bytes[..end]` consists exclusively of ASCII `[+-0-9.eE]`.
    let token = std::str::from_utf8(&bytes[..end]).ok()?;
    let val = token.parse::<f64>().ok()?;
    Some((val, end))
}

/// Port of `SkParse::FindScalar(const char str[], SkScalar* value)`.
/// Returns `(value, consumed_offset)`.
pub fn find_scalar(bytes: &[u8]) -> Option<(f32, usize)> {
    let ws = skip_ws_offset(bytes);
    let (v, consumed) = parse_c_strtod(&bytes[ws..])?;
    Some((v as f32, ws + consumed))
}

/// Port of `SkParse::FindScalars(const char str[], SkScalar value[], int count)`.
/// Returns `Some(consumed_offset)` on success.
pub fn find_scalars(bytes: &[u8], mut out: Option<&mut [f32]>, count: usize) -> Option<usize> {
    if count == 0 {
        return Some(0);
    }

    let mut pos = 0usize;
    let mut rem = count;
    let mut idx = 0usize;
    loop {
        let (val, consumed) = find_scalar(&bytes[pos..])?;
        if let Some(ref mut slice) = out {
            slice[idx] = val;
        }
        pos += consumed;
        rem -= 1;
        if rem == 0 {
            break;
        }
        pos += skip_sep_offset(&bytes[pos..]);
        idx += 1;
    }
    Some(pos)
}

/// Port of `SkParse::FindBool(const char str[], bool* value)`.
pub fn find_bool(bytes: &[u8]) -> Option<bool> {
    let bytes = trim_at_nul(bytes);
    match bytes {
        b"yes" | b"1" | b"true" => Some(true),
        b"no" | b"0" | b"false" => Some(false),
        _ => None,
    }
}

/// Port of `SkParse::FindList(const char target[], const char list[])`.
pub fn find_list(target: &[u8], list: &[u8]) -> i32 {
    let target = trim_at_nul(target);
    let list = trim_at_nul(list);
    let mut pos = 0usize;
    let mut index = 0i32;

    loop {
        let rel_end = list[pos..].iter().position(|&b| b == b',');
        let entry = match rel_end {
            Some(len) => &list[pos..pos + len],
            None => &list[pos..],
        };
        if entry == target {
            return index;
        }
        match rel_end {
            Some(len) => {
                pos += len + 1;
                index += 1;
            }
            None => break,
        }
    }
    -1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_count() {
        assert_eq!(count(b""), 0);
        assert_eq!(count(b"   ,,, ;;; "), 0);
        assert_eq!(count(b"1 2 3"), 3);
        assert_eq!(count(b" 1,2;3 "), 3);
        assert_eq!(count_sep(b"a:b:c", b':'), 3);
        assert_eq!(count_sep(b"::a::b::", b':'), 2);
        assert_eq!(count_sep(b"", b','), 0);
    }

    #[test]
    fn test_find_hex() {
        assert_eq!(find_hex(b"  deadBEEF"), Some((0xDEAD_BEEF, 10)));
        assert_eq!(find_hex(b"ff rest"), Some((0xFF, 2)));
        assert_eq!(find_hex(b"123456789"), None); // > 8 digits
        assert_eq!(find_hex(b"ffg"), None); // invalid trailing char
        assert_eq!(find_hex(b""), None);
    }

    #[test]
    fn test_find_s32() {
        assert_eq!(find_s32(b"  42abc"), Some((42, 4)));
        assert_eq!(find_s32(b"-2147483648"), Some((i32::MIN, 11)));
        assert_eq!(find_s32(b"2147483647"), Some((i32::MAX, 10)));
        assert_eq!(find_s32(b"2147483648"), None); // overflow
        assert_eq!(find_s32(b"-2147483649"), None); // underflow
        assert_eq!(find_s32(b"+10"), None); // SkParse::FindS32 rejects '+'
        assert_eq!(find_s32(b"-"), None);
    }

    #[test]
    fn test_find_scalar_and_scalars() {
        assert_eq!(find_scalar(b"  -3.5e2xyz"), Some((-350.0, 8)));
        assert_eq!(find_scalar(b"1.5e+"), Some((1.5, 3)));
        assert_eq!(find_scalar(b"0x"), Some((0.0, 1)));
        assert_eq!(find_scalar(b"0x1.8p2"), Some((6.0, 7)));
        assert_eq!(find_scalar(b"-0x1p-1"), Some((-0.5, 7)));
        assert_eq!(find_scalar(b"Infinity"), Some((f32::INFINITY, 8)));
        assert_eq!(find_scalar(b"-infinit"), Some((f32::NEG_INFINITY, 4)));
        let (nan_val, nan_len) = find_scalar(b"NaN(abc)rest").unwrap();
        assert!(nan_val.is_nan());
        assert_eq!(nan_len, 8);
        assert_eq!(find_scalar(b"abc"), None);

        let mut vals = [0.0f32; 3];
        assert_eq!(find_scalars(b"1.0, 2.5; -3.25 tail", Some(&mut vals), 3), Some(15));
        assert_eq!(vals, [1.0, 2.5, -3.25]);
        assert_eq!(find_scalars(b"1.0, 2.5", None, 2), Some(8));
        assert_eq!(find_scalars(b"anything", None, 0), Some(0));
    }

    #[test]
    fn test_find_bool_and_list() {
        assert_eq!(find_bool(b"yes"), Some(true));
        assert_eq!(find_bool(b"1"), Some(true));
        assert_eq!(find_bool(b"true"), Some(true));
        assert_eq!(find_bool(b"no"), Some(false));
        assert_eq!(find_bool(b"0"), Some(false));
        assert_eq!(find_bool(b"false"), Some(false));
        assert_eq!(find_bool(b"TRUE"), None);
        assert_eq!(find_bool(b"yes "), None);

        assert_eq!(find_list(b"alpha", b"alpha,beta,gamma"), 0);
        assert_eq!(find_list(b"beta", b"alpha,beta,gamma"), 1);
        assert_eq!(find_list(b"gamma", b"alpha,beta,gamma"), 2);
        assert_eq!(find_list(b"delta", b"alpha,beta,gamma"), -1);
        assert_eq!(find_list(b"", b",a"), 0);
    }

    #[test]
    fn test_embedded_nul_termination() {
        assert_eq!(find_hex(b"  ff\0rest"), Some((0xFF, 4)));
        assert_eq!(find_hex(b"  \0ff"), None);
        assert_eq!(find_hex(b"ffg\0rest"), None);

        assert_eq!(find_s32(b"  -42\099"), Some((-42, 5)));
        assert_eq!(find_s32(b"  \042"), None);
        assert_eq!(find_s32(b"-\042"), None);

        assert_eq!(find_scalar(b"  1.5\0e2"), Some((1.5, 5)));
        assert_eq!(find_scalar(b"  \01.5"), None);
        assert_eq!(find_scalar(b"0x1\0.8p2"), Some((1.0, 3)));
    }

    #[test]
    fn test_embedded_nul_in_scalars_and_nan() {
        let (v, l) = find_scalar(b"NaN(ab\0c)").unwrap();
        assert!(v.is_nan());
        assert_eq!(l, 3);

        let mut vals = [0.0f32; 2];
        assert_eq!(find_scalars(b"1.0, 2.0\0, 3.0", Some(&mut vals), 2), Some(8));
        assert_eq!(vals, [1.0, 2.0]);
        assert_eq!(find_scalars(b"1.0, \0, 2.0", Some(&mut vals), 2), None);
    }
}
