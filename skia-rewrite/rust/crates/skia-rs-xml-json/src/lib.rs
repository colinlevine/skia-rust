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

const DIGIT_PAIRS: &[u8; 200] = b"00010203040506070809\
10111213141516171819\
20212223242526272829\
30313233343536373839\
40414243444546474849\
50515253545556575859\
60616263646566676869\
70717273747576777879\
80818283848586878889\
90919293949596979899";

const POW10_F64: [f64; 16] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

struct StackFmtBuf {
    buf: [u8; 64],
    len: usize,
}

impl StackFmtBuf {
    #[inline]
    const fn new() -> Self {
        Self {
            buf: [0u8; 64],
            len: 0,
        }
    }

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl core::fmt::Write for StackFmtBuf {
    #[inline]
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let avail = self.buf.len() - self.len;
        let n = bytes.len().min(avail);
        self.buf[self.len..self.len + n].copy_from_slice(&bytes[..n]);
        self.len += n;
        Ok(())
    }
}

/// Appends decimal `u64` digits into `out`, returning bytes written.
#[inline]
pub(crate) fn str_append_u64(mut val: u64, out: &mut [u8]) -> usize {
    let mut tmp = [0u8; 20];
    let mut p = 20usize;
    while val >= 100 {
        let idx = ((val % 100) * 2) as usize;
        val /= 100;
        p -= 2;
        tmp[p] = DIGIT_PAIRS[idx];
        tmp[p + 1] = DIGIT_PAIRS[idx + 1];
    }
    if val >= 10 {
        let idx = (val * 2) as usize;
        p -= 2;
        tmp[p] = DIGIT_PAIRS[idx];
        tmp[p + 1] = DIGIT_PAIRS[idx + 1];
    } else {
        p -= 1;
        tmp[p] = b'0' + val as u8;
    }
    let len = 20 - p;
    let n = len.min(out.len());
    out[..n].copy_from_slice(&tmp[p..p + n]);
    n
}

/// Formats signed `i32` into `out`, returning bytes written.
#[inline]
pub(crate) fn format_i32_stack(val: i32, out: &mut [u8; 16]) -> usize {
    let mut pos = 0usize;
    let mag: u64 = if val < 0 {
        out[0] = b'-';
        pos = 1;
        val.unsigned_abs() as u64
    } else {
        val as u64
    };
    pos + str_append_u64(mag, &mut out[pos..])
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

#[inline]
fn write_exact_digits(mut n: u64, count: usize, digits: &mut [u8; 12]) {
    let mut p = count;
    while p >= 2 {
        let idx = ((n % 100) * 2) as usize;
        n /= 100;
        p -= 2;
        digits[p] = DIGIT_PAIRS[idx];
        digits[p + 1] = DIGIT_PAIRS[idx + 1];
    }
    if p == 1 {
        digits[0] = b'0' + (n as u8);
    }
}

#[inline]
fn emit_fixed_digits(digits: &[u8], exp: i32, out: &mut [u8; 64], mut pos: usize) -> usize {
    if exp < 0 {
        out[pos] = b'0';
        out[pos + 1] = b'.';
        pos += 2;
        let leading_zeros = (-exp - 1) as usize;
        for _ in 0..leading_zeros {
            out[pos] = b'0';
            pos += 1;
        }
        let mut last = digits.len();
        while last > 0 && digits[last - 1] == b'0' {
            last -= 1;
        }
        out[pos..pos + last].copy_from_slice(&digits[..last]);
        pos + last
    } else {
        let int_len = (exp as usize) + 1;
        if int_len <= digits.len() {
            out[pos..pos + int_len].copy_from_slice(&digits[..int_len]);
            pos += int_len;
            let frac = &digits[int_len..];
            let mut last = frac.len();
            while last > 0 && frac[last - 1] == b'0' {
                last -= 1;
            }
            if last > 0 {
                out[pos] = b'.';
                pos += 1;
                out[pos..pos + last].copy_from_slice(&frac[..last]);
                pos += last;
            }
            pos
        } else {
            let dlen = digits.len();
            out[pos..pos + dlen].copy_from_slice(digits);
            pos += dlen;
            let zeros = int_len - dlen;
            for _ in 0..zeros {
                out[pos] = b'0';
                pos += 1;
            }
            pos
        }
    }
}

/// Zero-allocation stack-buffer C99 `%.{sig_digits}g` formatter for finite `f64`.
/// Matches `skia-rs-core-types::string::format_c99_g` bit-for-bit.
pub(crate) fn fmt_c99_g_stack(val: f64, sig_digits: usize, out: &mut [u8; 64]) -> usize {
    debug_assert!((1..=20).contains(&sig_digits));
    let mut pos = 0usize;
    if val.is_sign_negative() {
        out[0] = b'-';
        pos = 1;
    }
    let abs_val = val.abs();
    if abs_val == 0.0 {
        out[pos] = b'0';
        return pos + 1;
    }

    if sig_digits <= 15 && abs_val >= 1.0 && abs_val < POW10_F64[sig_digits] {
        let trunc = abs_val.trunc();
        if trunc == abs_val {
            return pos + str_append_u64(trunc as u64, &mut out[pos..]);
        }
    }

    if sig_digits <= 9 && abs_val >= 1e-4 && abs_val < POW10_F64[sig_digits] {
        let exp: i32 = if abs_val >= 1.0 {
            if abs_val < 1e4 {
                if abs_val < 1e2 {
                    if abs_val < 1e1 {
                        0
                    } else {
                        1
                    }
                } else if abs_val < 1e3 {
                    2
                } else {
                    3
                }
            } else if abs_val < 1e6 {
                if abs_val < 1e5 {
                    4
                } else {
                    5
                }
            } else if abs_val < 1e8 {
                if abs_val < 1e7 {
                    6
                } else {
                    7
                }
            } else {
                8
            }
        } else if abs_val >= 1e-2 {
            if abs_val >= 1e-1 {
                -1
            } else {
                -2
            }
        } else if abs_val >= 1e-3 {
            -3
        } else {
            -4
        };

        if exp < sig_digits as i32 {
            let k = (sig_digits as i32 - 1 - exp) as usize;
            let scaled = abs_val * POW10_F64[k];
            let lo = POW10_F64[sig_digits - 1];
            let hi = POW10_F64[sig_digits];
            if scaled >= lo + 1e-4 && scaled <= hi - 0.5 - 1e-4 {
                let floored = scaled.floor();
                let frac = scaled - floored;
                if (frac - 0.5).abs() > 1e-4 {
                    let n = floored as u64 + u64::from(frac > 0.5);
                    let mut digits = [0u8; 12];
                    write_exact_digits(n, sig_digits, &mut digits);
                    return emit_fixed_digits(&digits[..sig_digits], exp, out, pos);
                }
            }
        }
    }

    fmt_c99_g_stack_exact(abs_val, sig_digits, out, pos)
}

#[cold]
fn fmt_c99_g_stack_exact(abs_val: f64, sig_digits: usize, out: &mut [u8; 64], mut pos: usize) -> usize {
    use core::fmt::Write;

    let mut sci_buf = StackFmtBuf::new();
    let _ = write!(&mut sci_buf, "{:.*e}", sig_digits - 1, abs_val);
    let sci = sci_buf.as_bytes();

    let mut e_idx = sci.len();
    for (i, &b) in sci.iter().enumerate() {
        if b == b'e' {
            e_idx = i;
            break;
        }
    }

    let mut exp: i32 = 0;
    if e_idx + 1 < sci.len() {
        let mut i = e_idx + 1;
        let neg = if sci[i] == b'-' {
            i += 1;
            true
        } else {
            if sci[i] == b'+' {
                i += 1;
            }
            false
        };
        while i < sci.len() {
            exp = exp * 10 + (sci[i] - b'0') as i32;
            i += 1;
        }
        if neg {
            exp = -exp;
        }
    }

    let mut digits = [0u8; 32];
    let mut dlen = 0usize;
    for &b in &sci[..e_idx] {
        if b.is_ascii_digit() && dlen < digits.len() {
            digits[dlen] = b;
            dlen += 1;
        }
    }
    let digits = &digits[..dlen];

    if exp < -4 || exp >= sig_digits as i32 {
        out[pos] = digits[0];
        pos += 1;
        let mut last = digits.len();
        while last > 1 && digits[last - 1] == b'0' {
            last -= 1;
        }
        if last > 1 {
            out[pos] = b'.';
            pos += 1;
            out[pos..pos + (last - 1)].copy_from_slice(&digits[1..last]);
            pos += last - 1;
        }
        out[pos] = b'e';
        out[pos + 1] = if exp >= 0 { b'+' } else { b'-' };
        pos += 2;
        let abs_exp = exp.unsigned_abs();
        if abs_exp < 10 {
            out[pos] = b'0';
            out[pos + 1] = b'0' + abs_exp as u8;
            pos += 2;
        } else {
            pos += str_append_u64(abs_exp as u64, &mut out[pos..]);
        }
        pos
    } else {
        emit_fixed_digits(digits, exp, out, pos)
    }
}

/// Zero-allocation stack formatter for `SkScalar` (`f32`) matching `SkStrAppendScalar`.
#[inline]
pub(crate) fn fmt_sk_scalar_stack(value: f32, out: &mut [u8; 64]) -> usize {
    if value.is_nan() {
        out[..3].copy_from_slice(b"nan");
        3
    } else if value.is_infinite() {
        if value > 0.0 {
            out[..3].copy_from_slice(b"inf");
            3
        } else {
            out[..4].copy_from_slice(b"-inf");
            4
        }
    } else {
        fmt_c99_g_stack(value as f64, 8, out)
    }
}

/// Formats an `f32` scalar matching `SkStrAppendScalar(char[], SkScalar)` bit-for-bit.
pub(crate) fn format_sk_scalar(value: f32) -> Vec<u8> {
    let mut buf = [0u8; 64];
    let n = fmt_sk_scalar_stack(value, &mut buf);
    buf[..n].to_vec()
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
