//! Exact float and immediate formatting matching `src/sksl/SkSLString.cpp`
//! (`skstd::to_string(float)`) and `SkSL::RP::Program::Dumper::imm` byte-for-byte.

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

    let sci = format!("{:.prec$e}", abs, prec = precision - 1);
    let e_pos = sci.find('e').expect("scientific format contains 'e'");
    let mantissa = &sci[..e_pos];
    let exp: i32 = sci[e_pos + 1..]
        .parse()
        .expect("scientific format exponent is valid i32");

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

    if exp < -4 || exp >= precision as i32 {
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
        out.push_str(&abs_exp.to_string());
    } else if exp < 0 {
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
        for &d in &digits[..int_digits] {
            out.push(d as char);
        }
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

/// Exact port of `SkSL::RP::Program::Dumper::imm(float immFloat, bool showAsFloat)`.
///
/// Takes the raw 32-bit pattern so IEEE-754 `-0.0` (`0x80000000`) and NaN payloads
/// are preserved bit-for-bit.
pub fn format_imm(bits: u32, show_as_float: bool) -> String {
    if bits == 0 {
        return String::from("0");
    }
    let mut text = format!("0x{:08X}", bits);
    if show_as_float {
        let imm_float = f32::from_bits(bits);
        if imm_float.is_finite() {
            text.push_str(" (");
            text.push_str(&to_string_f32(imm_float));
            text.push(')');
        }
    }
    text
}
