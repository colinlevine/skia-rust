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

/// Formats an `f64` with C99 `printf("%.{sig_digits}g", val)` semantics.
///
/// - `sig_digits = 6` matches `printf("%g", ...)`.
/// - `sig_digits = 8` matches `printf("%.8g", ...)`.
pub fn format_c99_g(val: f64, sig_digits: usize) -> String {
    debug_assert!(sig_digits >= 1);

    if val.is_nan() {
        return if val.is_sign_negative() {
            "-nan".to_string()
        } else {
            "nan".to_string()
        };
    }
    if val.is_infinite() {
        return if val.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }

    let mut out = String::with_capacity(24);
    if val.is_sign_negative() {
        out.push('-');
    }
    let abs_val = val.abs();
    if abs_val == 0.0 {
        out.push('0');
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
        // Scientific notation: d[.ddd]e±dd
        out.push(digits[0] as char);
        let mut last = digits.len();
        while last > 1 && digits[last - 1] == b'0' {
            last -= 1;
        }
        if last > 1 {
            out.push('.');
            for &d in &digits[1..last] {
                out.push(d as char);
            }
        }
        out.push('e');
        if exp >= 0 {
            out.push('+');
        } else {
            out.push('-');
        }
        let abs_exp = exp.unsigned_abs();
        if abs_exp < 10 {
            out.push('0');
            out.push((b'0' + abs_exp as u8) as char);
        } else {
            out.push_str(&abs_exp.to_string());
        }
    } else if exp < 0 {
        // Fixed notation: 0.000...digits (trailing zeros stripped)
        out.push_str("0.");
        let leading_zeros = (-exp - 1) as usize;
        for _ in 0..leading_zeros {
            out.push('0');
        }
        let mut last = digits.len();
        while last > 0 && digits[last - 1] == b'0' {
            last -= 1;
        }
        for &d in &digits[..last] {
            out.push(d as char);
        }
    } else {
        // Fixed notation: integer part + optional trimmed fractional part
        let int_len = (exp as usize) + 1;
        if int_len <= digits.len() {
            for &d in &digits[..int_len] {
                out.push(d as char);
            }
            let frac = &digits[int_len..];
            let mut last = frac.len();
            while last > 0 && frac[last - 1] == b'0' {
                last -= 1;
            }
            if last > 0 {
                out.push('.');
                for &d in &frac[..last] {
                    out.push(d as char);
                }
            }
        } else {
            for &d in &digits {
                out.push(d as char);
            }
            for _ in 0..(int_len - digits.len()) {
                out.push('0');
            }
        }
    }

    out
}

/// Formats an `SkScalar` (`f32`) matching `SkStrAppendScalar`.
pub fn format_scalar(value: f32) -> String {
    if value.is_nan() {
        "nan".to_string()
    } else if value.is_infinite() {
        if value > 0.0 {
            "inf".to_string()
        } else {
            "-inf".to_string()
        }
    } else {
        format_c99_g(value as f64, 8)
    }
}

/// Exact port of `svg_color(SkColor color)` in `SkSVGDevice.cpp`.
///
/// Uses the 16 HTML4 CSS3 named colors, then short `#RGB` uppercase hex when each
/// channel has repeated nibbles, otherwise `#RRGGBB` uppercase hex.
pub fn svg_color(color: u32) -> String {
    let rgb = color & 0x00ff_ffff;
    if let Some(named) = named_html4_color(rgb) {
        return named.to_string();
    }

    let r = ((color >> 16) & 0xff) as u8;
    let g = ((color >> 8) & 0xff) as u8;
    let b = (color & 0xff) as u8;

    let rh = r >> 4;
    let rl = r & 0xf;
    let gh = g >> 4;
    let gl = g & 0xf;
    let bh = b >> 4;
    let bl = b & 0xf;

    if rh == rl && gh == gl && bh == bl {
        format!("#{:1X}{:1X}{:1X}", rh, gh, bh)
    } else {
        format!("#{:02X}{:02X}{:02X}", r, g, b)
    }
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
    match type_mask {
        MATRIX_PERSPECTIVE_MASK => String::new(),
        MATRIX_TRANSLATE_MASK => format!(
            "translate({} {})",
            format_c99_g(tx as f64, 6),
            format_c99_g(ty as f64, 6)
        ),
        MATRIX_SCALE_MASK => format!(
            "scale({} {})",
            format_c99_g(sx as f64, 6),
            format_c99_g(sy as f64, 6)
        ),
        _ => format!(
            "matrix({} {} {} {} {} {})",
            format_c99_g(sx as f64, 6),
            format_c99_g(ky as f64, 6),
            format_c99_g(kx as f64, 6),
            format_c99_g(sy as f64, 6),
            format_c99_g(tx as f64, 6),
            format_c99_g(ty as f64, 6),
        ),
    }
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

/// Encodes `src` as standard RFC 4648 Base64 with `'='` padding (matching `SkBase64::Encode`).
pub fn base64_encode(src: &[u8]) -> String {
    let encoded_len = ((src.len() + 2) / 3) * 4;
    let mut out = Vec::with_capacity(encoded_len);
    let mut i = 0;
    while i + 3 <= src.len() {
        let n = ((src[i] as u32) << 16) | ((src[i + 1] as u32) << 8) | (src[i + 2] as u32);
        out.push(BASE64_TABLE[((n >> 18) & 0x3f) as usize]);
        out.push(BASE64_TABLE[((n >> 12) & 0x3f) as usize]);
        out.push(BASE64_TABLE[((n >> 6) & 0x3f) as usize]);
        out.push(BASE64_TABLE[(n & 0x3f) as usize]);
        i += 3;
    }
    let rem = src.len() - i;
    if rem == 1 {
        let n = (src[i] as u32) << 16;
        out.push(BASE64_TABLE[((n >> 18) & 0x3f) as usize]);
        out.push(BASE64_TABLE[((n >> 12) & 0x3f) as usize]);
        out.push(b'=');
        out.push(b'=');
    } else if rem == 2 {
        let n = ((src[i] as u32) << 16) | ((src[i + 1] as u32) << 8);
        out.push(BASE64_TABLE[((n >> 18) & 0x3f) as usize]);
        out.push(BASE64_TABLE[((n >> 12) & 0x3f) as usize]);
        out.push(BASE64_TABLE[((n >> 6) & 0x3f) as usize]);
        out.push(b'=');
    }
    // Safety: all pushed bytes are pure ASCII from BASE64_TABLE or '='.
    String::from_utf8(out).unwrap_or_default()
}

/// Encodes raw PNG or JPEG bytes into a `data:image/{png,jpeg};base64,...` URI.
pub fn encode_data_uri(bytes: &[u8], is_jpeg_data: bool) -> String {
    let prefix = if is_jpeg_data {
        "data:image/jpeg;base64,"
    } else {
        "data:image/png;base64,"
    };
    let b64 = base64_encode(bytes);
    let mut out = String::with_capacity(prefix.len() + b64.len());
    out.push_str(prefix);
    out.push_str(&b64);
    out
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
