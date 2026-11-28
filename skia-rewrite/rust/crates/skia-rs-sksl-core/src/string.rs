//! Safe Rust implementation of SkSL numeric formatting and parsing
//! (`src/sksl/SkSLString.cpp`).
//!
//! Matches `skstd::to_string(float)`, `skstd::to_string(double)`, `SkSL::stod`, and
//! `SkSL::stoi` byte-for-byte.

/// Formats a finite `f64` identically to C/C++ classic-locale `printf("%.*g", precision, value)`.
fn format_general_f64(value: f64, precision: usize) -> String {
    debug_assert!(precision >= 1);

    if value.is_nan() {
        return if value.is_sign_negative() {
            String::from("-nan")
        } else {
            String::from("nan")
        };
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            String::from("-inf")
        } else {
            String::from("inf")
        };
    }

    let neg = value.is_sign_negative();
    let abs = value.abs();

    if abs == 0.0 {
        return if neg {
            String::from("-0")
        } else {
            String::from("0")
        };
    }

    // Rust's `{:.prec$e}` performs exact IEEE-754 round-half-to-even decimal rounding
    // to `precision` significant digits, matching glibc/libstdc++ `%.*g`.
    let sci = format!("{:.prec$e}", abs, prec = precision - 1);
    let e_pos = sci.find('e').expect("scientific format contains 'e'");
    let mantissa = &sci[..e_pos];
    let exp: i32 = sci[e_pos + 1..]
        .parse()
        .expect("scientific format exponent is valid i32");

    // Extract the raw significant digits without the decimal point.
    let mut digits = Vec::with_capacity(precision);
    for b in mantissa.bytes() {
        if b.is_ascii_digit() {
            digits.push(b);
        }
    }

    let mut out = String::with_capacity(precision + 10);
    if neg {
        out.push('-');
    }

    // C `%g` rule: use scientific notation if `exp < -4 || exp >= precision`,
    // otherwise fixed-point notation; always strip trailing fractional zeros
    // and any trailing decimal point.
    if exp < -4 || exp >= precision as i32 {
        // Trim trailing zeros from digits[1..]
        let mut last_nonzero = digits.len();
        while last_nonzero > 1 && digits[last_nonzero - 1] == b'0' {
            last_nonzero -= 1;
        }
        out.push(digits[0] as char);
        if last_nonzero > 1 {
            out.push('.');
            for &d in &digits[1..last_nonzero] {
                out.push(d as char);
            }
        }
        out.push('e');
        if exp < 0 {
            out.push('-');
        } else {
            out.push('+');
        }
        let abs_exp = exp.unsigned_abs();
        if abs_exp < 10 {
            out.push('0');
        }
        // Format exponent digits
        let exp_str = abs_exp.to_string();
        out.push_str(&exp_str);
    } else {
        // Fixed-point notation: `-4 <= exp < precision`
        if exp < 0 {
            // 0.<(-exp - 1) zeros><digits> with trailing zeros trimmed
            let mut last_nonzero = digits.len();
            while last_nonzero > 0 && digits[last_nonzero - 1] == b'0' {
                last_nonzero -= 1;
            }
            out.push_str("0.");
            for _ in 0..((-exp - 1) as usize) {
                out.push('0');
            }
            for &d in &digits[..last_nonzero] {
                out.push(d as char);
            }
        } else {
            let int_digits = (exp + 1) as usize;
            // All integer digits (may be <= digits.len() because exp < precision)
            for &d in &digits[..int_digits] {
                out.push(d as char);
            }
            // Fractional digits with trailing zeros trimmed
            let mut last_nonzero = digits.len();
            while last_nonzero > int_digits && digits[last_nonzero - 1] == b'0' {
                last_nonzero -= 1;
            }
            if last_nonzero > int_digits {
                out.push('.');
                for &d in &digits[int_digits..last_nonzero] {
                    out.push(d as char);
                }
            }
        }
    }

    out
}

/// Exact port of `skstd::to_string(float)` in `src/sksl/SkSLString.cpp`.
pub fn to_string_f32(value: f32) -> String {
    let mut text = format_general_f64(value as f64, 7);
    if value.is_finite() {
        let roundtripped = text.parse::<f64>().unwrap_or(f64::NAN) as f32;
        if value != roundtripped {
            text = format_general_f64(value as f64, 9);
        }
    }
    if !text.contains('.') && !text.contains('e') {
        text.push_str(".0");
    }
    text
}

/// Exact port of `skstd::to_string(double)` in `src/sksl/SkSLString.cpp`.
pub fn to_string_f64(value: f64) -> String {
    let mut text = format_general_f64(value, 7);
    if value.is_finite() {
        let roundtripped = text.parse::<f64>().unwrap_or(f64::NAN);
        if value != roundtripped {
            text = format_general_f64(value, 17);
        }
    }
    if !text.contains('.') && !text.contains('e') {
        text.push_str(".0");
    }
    text
}

/// Exact port of `SkSL::stod(std::string_view s, SKSL_FLOAT* value)` (`SKSL_FLOAT = float`).
///
/// Mirrors `std::stringstream` (`std::locale::classic()`) `operator>>(float&)`:
/// - Skips leading ASCII whitespace.
/// - Parses optional sign, mantissa digits with optional `.`, and optional `[eE][+-]?[0-9]+`.
/// - Stops at the first character that cannot continue a decimal float (e.g. `"1.5abc"` -> `1.5`,
///   `"0x10"` -> `0.0`).
/// - Fails on empty/non-numeric input, incomplete exponent (`"1.5e"`), overflow to infinity,
///   or non-finite result.
pub fn stod(s: &str) -> Option<f32> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Skip leading C-locale whitespace (`isspace`)
    while i < len && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }
    if i >= len {
        return None;
    }

    let num_start = i;

    // Optional sign
    if bytes[i] == b'+' || bytes[i] == b'-' {
        i += 1;
    }

    // Integer part digits
    let int_start = i;
    while i < len && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let has_int_digits = i > int_start;

    // Optional fractional part
    let mut has_frac_digits = false;
    if i < len && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
        has_frac_digits = i > frac_start;
    }

    if !has_int_digits && !has_frac_digits {
        return None;
    }

    // Optional exponent: if `[eE]` is present, at least one exponent digit MUST follow
    // (otherwise `std::num_get` fails with `failbit`).
    if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return None;
        }
    }

    let slice = &s[num_start..i];
    let val: f32 = slice.parse().ok()?;
    if val.is_finite() {
        Some(val)
    } else {
        None
    }
}

/// Exact port of `SkSL::stoi(std::string_view s, SKSL_INT* value)` (`SKSL_INT = int64_t`).
///
/// Mirrors `SkSLString.cpp`:
/// - Empty input fails.
/// - Strips a single trailing `'u'` or `'U'`.
/// - Parses with `strtoull(..., base = 0)` semantics (leading whitespace, optional `+/-`,
///   `0x`/`0X` hex, `0` octal, otherwise decimal).
/// - Requires the entire remaining string to be consumed, no overflow, and `result <= 0xFFFF_FFFF`.
pub fn stoi(s: &str) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    let mut bytes = s.as_bytes();
    if matches!(bytes.last(), Some(b'u') | Some(b'U')) {
        bytes = &bytes[..bytes.len() - 1];
    }

    let mut i = 0;
    let len = bytes.len();
    while i < len && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }

    // Matches `strtoull("", &p, 0)` where `p == strEnd` and result == 0 (e.g. input `"u"`).
    if i == len {
        return Some(0);
    }

    let mut negative = false;
    if bytes[i] == b'+' {
        i += 1;
    } else if bytes[i] == b'-' {
        negative = true;
        i += 1;
    }

    if i >= len {
        return None;
    }

    let base: u64;
    if bytes[i] == b'0' {
        if i + 1 < len && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
            base = 16;
            i += 2;
            // Must have at least one hex digit after `0x`!
            if i >= len || !bytes[i].is_ascii_hexdigit() {
                return None;
            }
        } else {
            base = 8;
        }
    } else {
        base = 10;
    }

    let digit_start = i;
    let mut acc: u64 = 0;
    while i < len {
        let d = match bytes[i] {
            b'0'..=b'9' => (bytes[i] - b'0') as u64,
            b'a'..=b'f' => (bytes[i] - b'a' + 10) as u64,
            b'A'..=b'F' => (bytes[i] - b'A' + 10) as u64,
            _ => return None,
        };
        if d >= base {
            return None;
        }
        acc = acc.checked_mul(base)?.checked_add(d)?;
        i += 1;
    }

    if i == digit_start {
        return None;
    }

    let final_val = if negative { acc.wrapping_neg() } else { acc };
    if final_val <= 0xFFFF_FFFF {
        Some(final_val as i64)
    } else {
        None
    }
}
