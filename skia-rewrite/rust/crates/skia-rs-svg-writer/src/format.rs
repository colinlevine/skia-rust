//! Formatting, encoding, and flag helpers matching `src/svg/SkSVGCanvas.cpp` and `src/svg/SkSVGDevice.cpp`.

/// `SkSVGCanvas::Flags` bitmask constants.
pub const FLAG_CONVERT_TEXT_TO_PATHS: u32 = 0x01;
pub const FLAG_NO_PRETTY_XML: u32 = 0x02;
pub const FLAG_RELATIVE_PATH_ENCODING: u32 = 0x04;

/// `SkXMLStreamWriter::kNoPretty_Flag`.
pub const XML_WRITER_NO_PRETTY_FLAG: u32 = 0x01;

/// `SkMatrix::TypeMask` constants.
pub const MATRIX_IDENTITY_MASK: u32 = 0x00;
pub const MATRIX_TRANSLATE_MASK: u32 = 0x01;
pub const MATRIX_SCALE_MASK: u32 = 0x02;
pub const MATRIX_AFFINE_MASK: u32 = 0x04;
pub const MATRIX_PERSPECTIVE_MASK: u32 = 0x08;

/// `SkTileMode` numeric values (matching `include/core/SkTileMode.h`).
pub const TILE_MODE_CLAMP: u32 = 0;
pub const TILE_MODE_REPEAT: u32 = 1;

/// Converts `SkSVGCanvas::Flags` into `SkXMLStreamWriter` flags.
#[inline]
pub const fn xml_stream_flags(canvas_flags: u32) -> u32 {
    if (canvas_flags & FLAG_NO_PRETTY_XML) != 0 {
        XML_WRITER_NO_PRETTY_FLAG
    } else {
        0
    }
}

/// Returns `true` when `SkSVGCanvas::kRelativePathEncoding_Flag` is set.
#[inline]
pub const fn is_relative_path_encoding(canvas_flags: u32) -> bool {
    (canvas_flags & FLAG_RELATIVE_PATH_ENCODING) != 0
}

/// Returns `true` when glyph runs should be converted to `<path>` elements.
#[inline]
pub const fn should_convert_text_to_paths(canvas_flags: u32, has_path_effect: bool) -> bool {
    (canvas_flags & FLAG_CONVERT_TEXT_TO_PATHS) != 0 || has_path_effect
}

/// Matches `RequiresViewportReset` in `SkSVGDevice.cpp`:
/// returns `true` when an image shader uses `SkTileMode::kRepeat` on either axis.
#[inline]
pub const fn requires_viewport_reset(tile_x: u32, tile_y: u32) -> bool {
    tile_x == TILE_MODE_REPEAT || tile_y == TILE_MODE_REPEAT
}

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

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// Exact powers of 10 in IEEE-754 `f64` (`10^0..=10^15`).
const POW10_F64: [f64; 16] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

/// Stack-backed `core::fmt::Write` buffer used by the zero-alloc `format_c99_g` fallback.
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

/// Writes unsigned `u64` decimal digits into `out`, returning bytes written.
#[inline]
pub(crate) fn write_u64_decimal(mut v: u64, out: &mut [u8]) -> usize {
    let mut tmp = [0u8; 20];
    let mut p = 20usize;
    while v >= 100 {
        let idx = ((v % 100) * 2) as usize;
        v /= 100;
        p -= 2;
        tmp[p] = DIGIT_PAIRS[idx];
        tmp[p + 1] = DIGIT_PAIRS[idx + 1];
    }
    if v >= 10 {
        let idx = (v * 2) as usize;
        p -= 2;
        tmp[p] = DIGIT_PAIRS[idx];
        tmp[p + 1] = DIGIT_PAIRS[idx + 1];
    } else {
        p -= 1;
        tmp[p] = b'0' + v as u8;
    }
    let len = 20 - p;
    out[..len].copy_from_slice(&tmp[p..20]);
    len
}

/// Writes signed `i32` decimal digits into `out`, returning bytes written.
#[inline]
pub fn format_s32_stack(v: i32, out: &mut [u8; 16]) -> usize {
    let mut pos = 0usize;
    let mag: u64 = if v < 0 {
        out[0] = b'-';
        pos = 1;
        v.unsigned_abs() as u64
    } else {
        v as u64
    };
    pos + write_u64_decimal(mag, &mut out[pos..])
}

/// Writes `u32` lowercase hex into `out`, returning bytes written.
#[inline]
pub(crate) fn write_u32_hex_lower(mut v: u32, out: &mut [u8]) -> usize {
    const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
    let mut tmp = [0u8; 8];
    let mut p = 8usize;
    loop {
        p -= 1;
        tmp[p] = HEX_LOWER[(v & 0xf) as usize];
        v >>= 4;
        if v == 0 {
            break;
        }
    }
    let len = 8 - p;
    out[..len].copy_from_slice(&tmp[p..8]);
    len
}

/// Writes exactly `count` decimal digits of `n` (where `10^(count-1) <= n < 10^count`) into `digits`.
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

/// Formats fixed-point C99 `%g` digits (where `-4 <= exp < sig_digits`) into `out`,
/// returning total bytes written starting from `pos`.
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

/// Zero-allocation stack-buffer formatter with exact C99 `printf("%.{sig_digits}g", val)` semantics.
///
/// Supports `1 <= sig_digits <= 20` (Skia uses `6` for transforms and `8` for `SkScalar`).
/// Returns the number of UTF-8 ASCII bytes written into `out`.
pub fn fmt_c99_g_stack(val: f64, sig_digits: usize, out: &mut [u8; 64]) -> usize {
    debug_assert!((1..=20).contains(&sig_digits));

    if val.is_nan() {
        return if val.is_sign_negative() {
            out[..4].copy_from_slice(b"-nan");
            4
        } else {
            out[..3].copy_from_slice(b"nan");
            3
        };
    }
    if val.is_infinite() {
        return if val.is_sign_negative() {
            out[..4].copy_from_slice(b"-inf");
            4
        } else {
            out[..3].copy_from_slice(b"inf");
            3
        };
    }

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

    // Fast path 1: exact small integers in [1, 10^sig_digits) — zero rounding, zero Dragon4.
    if sig_digits <= 15 && abs_val >= 1.0 && abs_val < POW10_F64[sig_digits] {
        let trunc = abs_val.trunc();
        if trunc == abs_val {
            return pos + write_u64_decimal(trunc as u64, &mut out[pos..]);
        }
    }

    // Fast path 2: finite non-integer decimals in [1e-4, 10^sig_digits) for sig_digits <= 9.
    // All POW10_F64[0..=12] are exact in IEEE-754 f64, so `scaled = abs_val * 10^k` has at most
    // 0.5 ULP (< 6e-8) error. Rejecting values within 1e-4 of any rounding tie or decade boundary
    // guarantees 100% bit-exact agreement with infinite-precision round-half-to-even.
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

    // Exact zero-allocation fallback using Rust's stack-buffered LowerExp formatter.
    fmt_c99_g_stack_exact(abs_val, sig_digits, out, pos)
}

#[cold]
fn fmt_c99_g_stack_exact(abs_val: f64, sig_digits: usize, out: &mut [u8; 64], mut pos: usize) -> usize {
    use core::fmt::Write;

    let mut sci_buf = StackFmtBuf::new();
    let _ = write!(&mut sci_buf, "{:.*e}", sig_digits - 1, abs_val);
    let sci = sci_buf.as_bytes();

    // Locate 'e' separator.
    let mut e_idx = sci.len();
    for (i, &b) in sci.iter().enumerate() {
        if b == b'e' {
            e_idx = i;
            break;
        }
    }

    // Parse signed exponent without heap allocation.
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

    // Collect mantissa digits onto stack.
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
        // Scientific notation: d[.ddd]e±dd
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
            pos += write_u64_decimal(abs_exp as u64, &mut out[pos..]);
        }
        pos
    } else {
        emit_fixed_digits(digits, exp, out, pos)
    }
}

/// Formats an `f64` with C99 `printf("%.{sig_digits}g", val)` semantics.
///
/// - `sig_digits = 6` matches `printf("%g", ...)`.
/// - `sig_digits = 8` matches `printf("%.8g", ...)`.
pub fn format_c99_g(val: f64, sig_digits: usize) -> String {
    debug_assert!(sig_digits >= 1);
    let mut buf = [0u8; 64];
    let len = fmt_c99_g_stack(val, sig_digits, &mut buf);
    // Safety: fmt_c99_g_stack only writes ASCII bytes.
    String::from_utf8(buf[..len].to_vec()).unwrap_or_default()
}

/// Zero-allocation stack-buffer formatter for `SkScalar` (`f32`) matching `SkStrAppendScalar`.
#[inline]
pub fn fmt_scalar_stack(value: f32, out: &mut [u8; 64]) -> usize {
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

/// Formats an `SkScalar` (`f32`) matching `SkStrAppendScalar`.
pub fn format_scalar(value: f32) -> String {
    let mut buf = [0u8; 64];
    let len = fmt_scalar_stack(value, &mut buf);
    String::from_utf8(buf[..len].to_vec()).unwrap_or_default()
}

/// Zero-allocation stack-buffer version of `svg_color(SkColor color)` (writes at most 7 bytes).
#[inline]
pub fn format_svg_color(color: u32, out: &mut [u8; 32]) -> usize {
    let rgb = color & 0x00ff_ffff;
    if let Some(named) = named_html4_color(rgb) {
        let bytes = named.as_bytes();
        out[..bytes.len()].copy_from_slice(bytes);
        return bytes.len();
    }

    let r = ((color >> 16) & 0xff) as u8;
    let g = ((color >> 8) & 0xff) as u8;
    let b = (color & 0xff) as u8;

    let rh = (r >> 4) as usize;
    let rl = (r & 0xf) as usize;
    let gh = (g >> 4) as usize;
    let gl = (g & 0xf) as usize;
    let bh = (b >> 4) as usize;
    let bl = (b & 0xf) as usize;

    out[0] = b'#';
    if rh == rl && gh == gl && bh == bl {
        out[1] = HEX_UPPER[rh];
        out[2] = HEX_UPPER[gh];
        out[3] = HEX_UPPER[bh];
        4
    } else {
        out[1] = HEX_UPPER[rh];
        out[2] = HEX_UPPER[rl];
        out[3] = HEX_UPPER[gh];
        out[4] = HEX_UPPER[gl];
        out[5] = HEX_UPPER[bh];
        out[6] = HEX_UPPER[bl];
        7
    }
}

/// Exact port of `svg_color(SkColor color)` in `SkSVGDevice.cpp`.
///
/// Uses the 16 HTML4 CSS3 named colors, then short `#RGB` uppercase hex when each
/// channel has repeated nibbles, otherwise `#RRGGBB` uppercase hex.
pub fn svg_color(color: u32) -> String {
    let mut buf = [0u8; 32];
    let len = format_svg_color(color, &mut buf);
    String::from_utf8(buf[..len].to_vec()).unwrap_or_default()
}

/// HTML4 CSS3 named color lookup (`https://www.w3.org/TR/css-color-3/#html4`).
pub const fn named_html4_color(rgb: u32) -> Option<&'static str> {
    match rgb & 0x00ff_ffff {
        0x000000 => Some("black"),
        0x000080 => Some("navy"),
        0x0000ff => Some("blue"),
        0x008000 => Some("green"),
        0x008080 => Some("teal"),
        0x00ff00 => Some("lime"),
        0x00ffff => Some("aqua"),
        0x800000 => Some("maroon"),
        0x800080 => Some("purple"),
        0x808000 => Some("olive"),
        0x808080 => Some("gray"),
        0xc0c0c0 => Some("silver"),
        0xff0000 => Some("red"),
        0xff00ff => Some("fuchsia"),
        0xffff00 => Some("yellow"),
        0xffffff => Some("white"),
        _ => None,
    }
}

/// Exact port of `svg_opacity(SkColor color)` in `SkSVGDevice.cpp`.
#[inline]
pub fn svg_opacity(color: u32) -> f32 {
    let alpha = ((color >> 24) & 0xff) as i32;
    (alpha as f32) / 255.0_f32
}

/// Exact port of `svg_cap(SkPaint::Cap)` in `SkSVGDevice.cpp`.
///
/// - `0` (`kButt_Cap`, SVG default) -> `None`
/// - `1` (`kRound_Cap`) -> `Some("round")`
/// - `2` (`kSquare_Cap`) -> `Some("square")`
#[inline]
pub const fn svg_cap(cap: u32) -> Option<&'static str> {
    match cap {
        0 => None,
        1 => Some("round"),
        2 => Some("square"),
        _ => None,
    }
}

/// Exact port of `svg_join(SkPaint::Join)` in `SkSVGDevice.cpp`.
///
/// - `0` (`kMiter_Join`, SVG default) -> `None`
/// - `1` (`kRound_Join`) -> `Some("round")`
/// - `2` (`kBevel_Join`) -> `Some("bevel")`
#[inline]
pub const fn svg_join(join: u32) -> Option<&'static str> {
    match join {
        0 => None,
        1 => Some("round"),
        2 => Some("bevel"),
        _ => None,
    }
}

#[inline]
fn push_bytes(out: &mut [u8], pos: &mut usize, src: &[u8]) {
    let n = src.len();
    out[*pos..*pos + n].copy_from_slice(src);
    *pos += n;
}

#[inline]
fn push_g6(out: &mut [u8], pos: &mut usize, val: f32) {
    let mut tmp = [0u8; 64];
    let n = fmt_c99_g_stack(val as f64, 6, &mut tmp);
    push_bytes(out, pos, &tmp[..n]);
}

/// Zero-allocation stack-buffer version of `svg_transform(const SkMatrix& t)`.
/// Returns the byte length written into `out` (0 for `MATRIX_PERSPECTIVE_MASK`).
pub fn format_svg_transform(
    type_mask: u32,
    sx: f32,
    ky: f32,
    kx: f32,
    sy: f32,
    tx: f32,
    ty: f32,
    out: &mut [u8; 192],
) -> usize {
    let mut pos = 0usize;
    match type_mask {
        MATRIX_PERSPECTIVE_MASK => 0,
        MATRIX_TRANSLATE_MASK => {
            push_bytes(out, &mut pos, b"translate(");
            push_g6(out, &mut pos, tx);
            out[pos] = b' ';
            pos += 1;
            push_g6(out, &mut pos, ty);
            out[pos] = b')';
            pos + 1
        }
        MATRIX_SCALE_MASK => {
            push_bytes(out, &mut pos, b"scale(");
            push_g6(out, &mut pos, sx);
            out[pos] = b' ';
            pos += 1;
            push_g6(out, &mut pos, sy);
            out[pos] = b')';
            pos + 1
        }
        _ => {
            push_bytes(out, &mut pos, b"matrix(");
            push_g6(out, &mut pos, sx);
            out[pos] = b' ';
            pos += 1;
            push_g6(out, &mut pos, ky);
            out[pos] = b' ';
            pos += 1;
            push_g6(out, &mut pos, kx);
            out[pos] = b' ';
            pos += 1;
            push_g6(out, &mut pos, sy);
            out[pos] = b' ';
            pos += 1;
            push_g6(out, &mut pos, tx);
            out[pos] = b' ';
            pos += 1;
            push_g6(out, &mut pos, ty);
            out[pos] = b')';
            pos + 1
        }
    }
}

/// Exact port of `svg_transform(const SkMatrix& t)` in `SkSVGDevice.cpp`.
///
/// Preserves the exact `switch (t.getType())` dispatch and `%g` (6-sig-digit) formatting:
/// - `kPerspective_Mask` (exact) -> `""`
/// - `kTranslate_Mask` (exact) -> `"translate(%g %g)"`
/// - `kScale_Mask` (exact) -> `"scale(%g %g)"`
/// - otherwise -> `"matrix(%g %g %g %g %g %g)"` with `(sx, ky, kx, sy, tx, ty)`.
pub fn svg_transform(
    type_mask: u32,
    sx: f32,
    ky: f32,
    kx: f32,
    sy: f32,
    tx: f32,
    ty: f32,
) -> String {
    let mut buf = [0u8; 192];
    let len = format_svg_transform(type_mask, sx, ky, kx, sy, tx, ty, &mut buf);
    String::from_utf8(buf[..len].to_vec()).unwrap_or_default()
}

/// Image signature classification matching `is_png` / `is_jpeg` in `SkSVGDevice.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ImageSignature {
    Other = 0,
    Png = 1,
    Jpeg = 2,
}

const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
const JPEG_SIG: [u8; 3] = [0xFF, 0xD8, 0xFF];

/// Returns `true` if `bytes` begins with the 8-byte PNG signature.
#[inline]
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.len() >= PNG_SIG.len() && bytes[..PNG_SIG.len()] == PNG_SIG
}

/// Returns `true` if `bytes` begins with the 3-byte JPEG signature.
#[inline]
pub fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.len() >= JPEG_SIG.len() && bytes[..JPEG_SIG.len()] == JPEG_SIG
}

/// Classifies encoded image bytes as PNG, JPEG, or Other.
#[inline]
pub fn detect_image_signature(bytes: &[u8]) -> ImageSignature {
    if is_jpeg(bytes) {
        ImageSignature::Jpeg
    } else if is_png(bytes) {
        ImageSignature::Png
    } else {
        ImageSignature::Other
    }
}

const BASE64_TABLE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Appends RFC 4648 Base64 encoding of `src` directly into `out` (single pass, no extra allocs).
pub fn base64_encode_into(src: &[u8], out: &mut Vec<u8>) {
    let encoded_len = src.len().div_ceil(3) * 4;
    out.reserve(encoded_len);
    let (chunks, rem) = src.as_chunks::<3>();
    for c in chunks {
        let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
        let quad = [
            BASE64_TABLE[((n >> 18) & 0x3f) as usize],
            BASE64_TABLE[((n >> 12) & 0x3f) as usize],
            BASE64_TABLE[((n >> 6) & 0x3f) as usize],
            BASE64_TABLE[(n & 0x3f) as usize],
        ];
        out.extend_from_slice(&quad);
    }
    if rem.len() == 1 {
        let n = (rem[0] as u32) << 16;
        let quad = [
            BASE64_TABLE[((n >> 18) & 0x3f) as usize],
            BASE64_TABLE[((n >> 12) & 0x3f) as usize],
            b'=',
            b'=',
        ];
        out.extend_from_slice(&quad);
    } else if rem.len() == 2 {
        let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
        let quad = [
            BASE64_TABLE[((n >> 18) & 0x3f) as usize],
            BASE64_TABLE[((n >> 12) & 0x3f) as usize],
            BASE64_TABLE[((n >> 6) & 0x3f) as usize],
            b'=',
        ];
        out.extend_from_slice(&quad);
    }
}

/// Encodes `src` as standard RFC 4648 Base64 with `'='` padding (matching `SkBase64::Encode`).
pub fn base64_encode(src: &[u8]) -> String {
    let mut out = Vec::with_capacity(src.len().div_ceil(3) * 4);
    base64_encode_into(src, &mut out);
    // Safety: all pushed bytes are pure ASCII from BASE64_TABLE or '='.
    String::from_utf8(out).unwrap_or_default()
}

/// Appends `data:image/{png,jpeg};base64,...` directly into `out` in a single pass.
pub fn encode_data_uri_into(bytes: &[u8], is_jpeg_data: bool, out: &mut Vec<u8>) {
    let prefix: &[u8] = if is_jpeg_data {
        b"data:image/jpeg;base64,"
    } else {
        b"data:image/png;base64,"
    };
    out.reserve(prefix.len() + bytes.len().div_ceil(3) * 4);
    out.extend_from_slice(prefix);
    base64_encode_into(bytes, out);
}

/// Encodes raw PNG or JPEG bytes into a `data:image/{png,jpeg};base64,...` URI.
pub fn encode_data_uri(bytes: &[u8], is_jpeg_data: bool) -> String {
    let mut out = Vec::new();
    encode_data_uri_into(bytes, is_jpeg_data, &mut out);
    String::from_utf8(out).unwrap_or_default()
}

/// Exact port of `SkUTF::ToUTF8(SkUnichar uni, char utf8[4])`.
///
/// Appends the UTF-8 byte sequence for `0 <= uni <= 0x10FFFF` into `dst`.
/// Out-of-range values append 0 bytes (matching `SkString::appendUnichar`).
pub fn append_unichar_utf8(mut uni: i32, dst: &mut Vec<u8>) {
    if (uni as u32) > 0x10_FFFF {
        return;
    }
    if uni <= 127 {
        dst.push(uni as u8);
        return;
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
    dst.push((!(0xFFu32 >> count) as u8) | (uni as u8));
    for k in 0..(count - 1) {
        dst.push(tmp[count - 2 - k]);
    }
}
