#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's XML (`src/xml/`) and JSON (`modules/jsonreader/`) modules.
//!
//! - [`xml_parser`]: `SkXMLParserError` formatting, Expat hash-salt PRNG, and text-buffering state.
//!   Note: low-level XML tokenization remains backed by `third_party/expat` across the FFI boundary.
//! - [`dom`]: `SkDOM` tree builder, string/node/attribute arena, traversal, and `SkParse`-compatible
//!   attribute parsers.
//! - [`xml_writer`]: `SkXMLWriter` / `SkXMLStreamWriter` markup escaping, attribute formatting,
//!   indentation, and DOM serialization matching Skia bit-for-bit.
//! - [`json`]: `skjson` iterative JSON parser, post-order DOM arena, reverse-lookup object access,
//!   and serializer matching Skia's `SkJSONReader` behavior.

pub mod dom;
pub mod json;
pub mod xml_parser;
pub mod xml_writer;

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// Appends decimal `u32` digits into `out`, returning bytes written.
pub(crate) fn str_append_u32(mut val: u32, out: &mut [u8]) -> usize {
    let mut tmp = [0u8; 10];
    let mut p = 10usize;
    loop {
        p -= 1;
        tmp[p] = b'0' + (val % 10) as u8;
        val /= 10;
        if val == 0 {
            break;
        }
    }
    let len = 10 - p;
    let n = len.min(out.len());
    out[..n].copy_from_slice(&tmp[p..p + n]);
    n
}

/// Formats `u32` as uppercase hex padded to `min_digits` (clamped to `0..=8`), matching
/// `SkString::insertHex`.
pub(crate) fn format_hex_u32(mut hex: u32, min_digits: i32, out: &mut [u8; 8]) -> usize {
    let mut min_d = min_digits.clamp(0, 8);
    let mut buf = [0u8; 8];
    let mut p = 8usize;
    loop {
        p -= 1;
        buf[p] = HEX_UPPER[(hex & 0xF) as usize];
        hex >>= 4;
        min_d -= 1;
        if hex == 0 {
            break;
        }
    }
    while min_d > 0 && p > 0 {
        p -= 1;
        buf[p] = b'0';
        min_d -= 1;
    }
    let len = 8 - p;
    out[..len].copy_from_slice(&buf[p..8]);
    len
}

/// Formats a finite `f64` with C99 `%.{sig_digits}g` semantics into `Vec<u8>`.
/// Matches `skia-rs-core-types::string::format_c99_g` bit-for-bit.
pub(crate) fn format_c99_g(val: f64, sig_digits: usize) -> Vec<u8> {
    debug_assert!(sig_digits >= 1);
    let mut out = Vec::with_capacity(24);
    if val.is_sign_negative() {
        out.push(b'-');
    }
    let abs_val = val.abs();
    if abs_val == 0.0 {
        out.push(b'0');
        return out;
    }

    let sci = format!("{:.*e}", sig_digits - 1, abs_val);
    let (mantissa, exp_str) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp_str.parse().unwrap_or(0);

    let mut digits = Vec::with_capacity(sig_digits);
    for b in mantissa.bytes() {
        if b.is_ascii_digit() {
            digits.push(b);
        }
    }

    if exp < -4 || exp >= sig_digits as i32 {
        out.push(digits[0]);
        let mut last = digits.len();
        while last > 1 && digits[last - 1] == b'0' {
            last -= 1;
        }
        if last > 1 {
            out.push(b'.');
            out.extend_from_slice(&digits[1..last]);
        }
        out.push(b'e');
        if exp >= 0 {
            out.push(b'+');
        } else {
            out.push(b'-');
        }
        let abs_exp = exp.unsigned_abs();
        if abs_exp < 10 {
            out.push(b'0');
            out.push(b'0' + abs_exp as u8);
        } else {
            let mut ebuf = [0u8; 10];
            let elen = str_append_u32(abs_exp, &mut ebuf);
            out.extend_from_slice(&ebuf[..elen]);
        }
    } else if exp < 0 {
        out.extend_from_slice(b"0.");
        let leading_zeros = (-exp - 1) as usize;
        for _ in 0..leading_zeros {
            out.push(b'0');
        }
        let mut last = digits.len();
        while last > 0 && digits[last - 1] == b'0' {
            last -= 1;
        }
        out.extend_from_slice(&digits[..last]);
    } else {
        let int_len = (exp as usize) + 1;
        if int_len <= digits.len() {
            out.extend_from_slice(&digits[..int_len]);
            let frac = &digits[int_len..];
            let mut last = frac.len();
            while last > 0 && frac[last - 1] == b'0' {
                last -= 1;
            }
            if last > 0 {
                out.push(b'.');
                out.extend_from_slice(&frac[..last]);
            }
        } else {
            out.extend_from_slice(&digits);
            for _ in 0..(int_len - digits.len()) {
                out.push(b'0');
            }
        }
    }

    out
}

/// Formats an `f32` scalar matching `SkStrAppendScalar(char[], SkScalar)` bit-for-bit.
pub(crate) fn format_sk_scalar(value: f32) -> Vec<u8> {
    if value.is_nan() {
        b"nan".to_vec()
    } else if value.is_infinite() {
        if value > 0.0 {
            b"inf".to_vec()
        } else {
            b"-inf".to_vec()
        }
    } else {
        format_c99_g(value as f64, 8)
    }
}

/// Encodes a Unicode code point (including unpaired surrogates in `0..=0x10FFFF`) to UTF-8,
/// matching `SkUTF::ToUTF8` bit-for-bit. Returns number of bytes written (`0..=4`).
pub(crate) fn sk_utf_to_utf8(mut uni: u32, out: &mut [u8; 4]) -> usize {
    if uni > 0x10_FFFF {
        return 0;
    }
    if uni <= 0x7F {
        out[0] = uni as u8;
        return 1;
    }
    let mut tmp = [0u8; 4];
    let mut p = 0usize;
    let mut count = 1usize;
    while uni > (0x7Fu32 >> count) {
        tmp[p] = (0x80 | (uni & 0x3F)) as u8;
        p += 1;
        uni >>= 6;
        count += 1;
    }
    out[0] = (!(0xFFu32 >> count) as u8) | (uni as u8);
    for k in 0..(count - 1) {
        out[count - 1 - k] = tmp[k];
    }
    count
}
