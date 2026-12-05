//! Safe Rust implementations of Skottie layer logic (`modules/skottie/src/layers/`):
//! - `AudioLayer.cpp`
//! - `FootageLayer.cpp`
//! - `NullLayer.cpp`
//! - `PrecompLayer.cpp`
//! - `SolidLayer.cpp`
//! - `TextLayer.cpp`

use crate::{ieee_float_divide, mat3_identity, mat3_mul, scalar_nearly_equal};

// ============================================================================
// AudioLayer.cpp
// ============================================================================

/// Computes the audio track seek time (in seconds) matching
/// `ForwardingPlaybackController::onSeek` in `AudioLayer.cpp`.
/// Returns `-1.0` when `t` is outside `[in_point, out_point]`.
#[inline]
pub fn compute_audio_seek_time(t: f32, in_point: f32, out_point: f32, fps: f32) -> f32 {
    if t < in_point || t > out_point {
        -1.0
    } else {
        (t - in_point) / fps
    }
}

// ============================================================================
// FootageLayer.cpp
// ============================================================================

/// ImageAsset::SizeFit values matching `modules/skresources/include/SkResources.h`.
pub const SIZE_FIT_FILL: i32 = 0;
pub const SIZE_FIT_START: i32 = 1;
pub const SIZE_FIT_CENTER: i32 = 2;
pub const SIZE_FIT_END: i32 = 3;
pub const SIZE_FIT_NONE: i32 = 4;

/// Computes the footage timestamp `(t + time_bias) * time_scale`.
#[inline]
pub fn compute_footage_time(t: f32, time_bias: f32, time_scale: f32) -> f32 {
    (t + time_bias) * time_scale
}

/// Computes `SkMatrix::RectToRectOrIdentity(src, dst, stf)` matching Skia's `SkMatrix`.
pub fn rect_to_rect_or_identity(src: [f32; 4], dst: [f32; 4], stf: i32) -> [f32; 9] {
    let src_w = src[2] - src[0];
    let src_h = src[3] - src[1];
    // SkRect::isEmpty() is !(fLeft < fRight && fTop < fBottom)
    if !(src[0] < src[2] && src[1] < src[3]) {
        return mat3_identity();
    }

    let dst_w = dst[2] - dst[0];
    let dst_h = dst[3] - dst[1];

    let mut sx = dst_w / src_w;
    let mut sy = dst_h / src_h;
    let mut x_larger = false;

    if stf != SIZE_FIT_FILL {
        if sx > sy {
            x_larger = true;
            sx = sy;
        } else {
            sy = sx;
        }
    }

    let mut tx = dst[0] - src[0] * sx;
    let mut ty = dst[1] - src[1] * sy;
    if stf == SIZE_FIT_CENTER || stf == SIZE_FIT_END {
        let mut diff = if x_larger {
            dst_w - src_w * sy
        } else {
            dst_h - src_h * sy
        };
        if stf == SIZE_FIT_CENTER {
            diff /= 2.0;
        }
        if x_larger {
            tx += diff;
        } else {
            ty += diff;
        }
    }

    [
        sx, 0.0, tx,
        0.0, sy, ty,
        0.0, 0.0, 1.0,
    ]
}

/// Computes `image_matrix(frame_data, dest_size)` matching `FootageLayer.cpp`.
pub fn compute_footage_image_matrix(
    has_image: bool,
    img_bounds: [f32; 4],
    dest_w: i32,
    dest_h: i32,
    scaling: i32,
    frame_matrix: [f32; 9],
) -> [f32; 9] {
    if !has_image {
        return mat3_identity();
    }

    let size_fit = if scaling == SIZE_FIT_NONE {
        mat3_identity()
    } else {
        let dst = [0.0, 0.0, dest_w as f32, dest_h as f32];
        rect_to_rect_or_identity(img_bounds, dst, scaling)
    };

    mat3_mul(frame_matrix, size_fit)
}

// ============================================================================
// PrecompLayer.cpp
// ============================================================================

/// Result of analyzing precomp layer timing parameters (`st`, `sr`, `tm`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecompTimeMapping {
    pub requires_time_mapping: bool,
    pub time_bias: f32,
    pub time_scale: f32,
}

/// Computes precomp time-mapping decision and bias/scale matching `attachPrecompLayer`.
pub fn compute_precomp_time_mapping(
    start_time: f32,
    stretch_time: f32,
    has_remapper: bool,
) -> PrecompTimeMapping {
    let requires_time_mapping =
        !scalar_nearly_equal(start_time, 0.0) || !scalar_nearly_equal(stretch_time, 1.0) || has_remapper;
    let time_bias = -start_time;
    let raw_scale = ieee_float_divide(1.0, stretch_time);
    let time_scale = if raw_scale.is_finite() { raw_scale } else { 0.0 };
    PrecompTimeMapping {
        requires_time_mapping,
        time_bias,
        time_scale,
    }
}

/// Maps parent time `t` to child composition time matching `CompTimeMapper::onSeek`.
#[inline]
pub fn map_precomp_time(
    t: f32,
    has_remapper: bool,
    remapper_t: f32,
    remapper_scale: f32,
    time_bias: f32,
    time_scale: f32,
) -> f32 {
    if has_remapper {
        remapper_t * remapper_scale
    } else {
        (t + time_bias) * time_scale
    }
}

/// Maps frame time `t` to seconds for `ExternalLayer` (`AnimatorAdapter::onSeek`).
#[inline]
pub fn compute_external_precomp_time(t: f32, fps: f32) -> f32 {
    t / fps
}

// ============================================================================
// SolidLayer.cpp
// ============================================================================

/// Parses a Skia-compatible hex number (`SkParse::FindHex`).
fn find_hex(bytes: &[u8]) -> Option<u32> {
    let mut i = 0;
    while i < bytes.len() && bytes[i] <= b' ' && bytes[i] != 0 {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }

    let to_hex = |b: u8| -> Option<u32> {
        match b {
            b'0'..=b'9' => Some((b - b'0') as u32),
            b'a'..=b'f' => Some((b - b'a' + 10) as u32),
            b'A'..=b'F' => Some((b - b'A' + 10) as u32),
            _ => None,
        }
    };

    if to_hex(bytes[i]).is_none() {
        return None;
    }

    let mut n: u32 = 0;
    let mut max_digits: i32 = 8;
    while i < bytes.len() {
        if let Some(d) = to_hex(bytes[i]) {
            max_digits -= 1;
            if max_digits < 0 {
                return None;
            }
            n = (n << 4) | d;
            i += 1;
        } else {
            break;
        }
    }

    if i == bytes.len() || bytes[i] == 0 || bytes[i] <= b' ' {
        Some(n)
    } else {
        None
    }
}

/// Validates solid layer dimensions and parses `#RRGGBB` hex color matching `attachSolidLayer`.
/// Returns `Some(0xff000000 | c)` on success, `None` on error.
pub fn parse_solid_layer_color(w: f32, h: f32, hex_str: &[u8]) -> Option<u32> {
    // SkSize::isEmpty() is (fWidth <= 0 || fHeight <= 0)
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    if hex_str.is_empty() || hex_str[0] != b'#' {
        return None;
    }
    let c = find_hex(&hex_str[1..])?;
    Some(0xff00_0000 | c)
}

// ============================================================================
// TextLayer.cpp
// ============================================================================

/// Result of parsing a Lottie font style string (`TextLayer.cpp::FontStyle`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
    /// Byte offset into the input string of any unknown trailing token, or `usize::MAX` if none.
    pub unknown_offset: usize,
}

const WEIGHT_MAP: &[(&[u8], i32)] = &[
    (b"regular", 400),
    (b"medium", 500),
    (b"bold", 700),
    (b"light", 300),
    (b"black", 900),
    (b"thin", 100),
    (b"extra", 800),
    (b"extrabold", 800),
    (b"extralight", 200),
    (b"extrablack", 1000),
    (b"semibold", 600),
    (b"hairline", 100),
    (b"normal", 400),
    (b"plain", 400),
    (b"standard", 400),
    (b"roman", 400),
    (b"heavy", 900),
    (b"demi", 600),
    (b"demibold", 600),
    (b"ultra", 800),
    (b"ultrabold", 800),
    (b"ultrablack", 1000),
    (b"ultraheavy", 1000),
    (b"ultralight", 200),
];

const SLANT_MAP: &[(&[u8], u8)] = &[
    (b"italic", 1),  // SkFontStyle::kItalic_Slant
    (b"oblique", 2), // SkFontStyle::kOblique_Slant
];

fn parse_style_token<T: Copy>(
    map: &[(&[u8], T)],
    lc: &[u8],
    mut pos: usize,
    result: &mut T,
) -> usize {
    while pos < lc.len() && lc[pos] == b' ' {
        pos += 1;
    }
    let rest = &lc[pos..];
    let tok_len = rest.iter().position(|&b| b == b' ').unwrap_or(rest.len());
    if tok_len > 0 {
        let tok = &rest[..tok_len];
        for &(key, val) in map {
            if tok == key {
                *result = val;
                return pos + tok_len;
            }
        }
    }
    pos
}

/// Parses a Lottie font style string into `(weight, width, slant)` plus optional unknown suffix offset.
/// Exact match for `TextLayer.cpp::FontStyle`.
pub fn parse_font_style(style: &[u8]) -> ParsedFontStyle {
    let lc: Vec<u8> = style
        .iter()
        .map(|&b| {
            if b.is_ascii_uppercase() {
                b + (b'a' - b'A')
            } else {
                b
            }
        })
        .collect();

    let mut weight = 400; // kNormal_Weight
    let mut slant = 0_u8; // kUpright_Slant

    let pos = parse_style_token(WEIGHT_MAP, &lc, 0, &mut weight);
    let mut pos = parse_style_token(SLANT_MAP, &lc, pos, &mut slant);

    while pos < lc.len() && lc[pos] == b' ' {
        pos += 1;
    }

    let unknown_offset = if pos < lc.len() { pos } else { usize::MAX };

    ParsedFontStyle {
        weight,
        width: 5, // kNormal_Width
        slant,
        unknown_offset,
    }
}

/// Validates and converts a 4-char CSS font-variation axis key to a big-endian `SkFourByteTag`.
/// Exact match for `ParseVariation` in `TextLayer.cpp`.
pub fn parse_variation_tag(s: &[u8]) -> Option<u32> {
    if s.len() != 4 {
        return None;
    }
    if !s.iter().all(|&b| (0x20..=0x7e).contains(&b)) {
        return None;
    }
    Some(((s[0] as u32) << 24) | ((s[1] as u32) << 16) | ((s[2] as u32) << 8) | (s[3] as u32))
}

/// Exact match for `AnimationBuilder::FontInfo::matches`.
#[inline]
pub fn font_info_matches(family_a: &[u8], style_a: &[u8], family_b: &[u8], style_b: &[u8]) -> bool {
    family_a == family_b && style_a == style_b
}

/// `Animation::Builder::kPreferEmbeddedFonts = 0x02`.
pub const FLAG_PREFER_EMBEDDED_FONTS: u32 = 0x02;

/// Determines whether embedded fonts should be prioritized over native fonts (`TextLayer.cpp`).
#[inline]
pub fn should_prioritize_embedded_fonts(flags: u32, has_comp_glyphs: bool) -> bool {
    (flags & FLAG_PREFER_EMBEDDED_FONTS) != 0 || has_comp_glyphs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audio_seek_time() {
        assert_eq!(compute_audio_seek_time(5.0, 10.0, 40.0, 30.0), -1.0);
        assert_eq!(compute_audio_seek_time(45.0, 10.0, 40.0, 30.0), -1.0);
        assert_eq!(compute_audio_seek_time(10.0, 10.0, 40.0, 30.0), 0.0);
        assert_eq!(compute_audio_seek_time(25.0, 10.0, 40.0, 30.0), 0.5);
        assert_eq!(compute_audio_seek_time(40.0, 10.0, 40.0, 30.0), 1.0);
    }

    #[test]
    fn test_footage_image_matrix() {
        let id = mat3_identity();
        // No image -> identity
        assert_eq!(
            compute_footage_image_matrix(false, [0.0, 0.0, 100.0, 50.0], 200, 200, SIZE_FIT_CENTER, id),
            id
        );
        // SizeFit::kNone -> returns frame_matrix directly
        let fm = [2.0, 0.0, 5.0, 0.0, 2.0, 6.0, 0.0, 0.0, 1.0];
        assert_eq!(
            compute_footage_image_matrix(true, [0.0, 0.0, 100.0, 50.0], 200, 200, SIZE_FIT_NONE, fm),
            fm
        );
        // SizeFit::kCenter: 100x50 -> 200x200 => scale 2, ty = (200 - 100)/2 = 50
        let m = compute_footage_image_matrix(true, [0.0, 0.0, 100.0, 50.0], 200, 200, SIZE_FIT_CENTER, id);
        assert_eq!(m, [2.0, 0.0, 0.0, 0.0, 2.0, 50.0, 0.0, 0.0, 1.0]);
        // SizeFit::kFill: 100x50 -> 200x200 => sx=2, sy=4
        let m_fill = compute_footage_image_matrix(true, [0.0, 0.0, 100.0, 50.0], 200, 200, SIZE_FIT_FILL, id);
        assert_eq!(m_fill, [2.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn test_precomp_time_mapping() {
        let tm0 = compute_precomp_time_mapping(0.0, 1.0, false);
        assert!(!tm0.requires_time_mapping);

        let tm1 = compute_precomp_time_mapping(10.0, 2.0, false);
        assert!(tm1.requires_time_mapping);
        assert_eq!(tm1.time_bias, -10.0);
        assert_eq!(tm1.time_scale, 0.5);
        assert_eq!(map_precomp_time(30.0, false, 0.0, 30.0, tm1.time_bias, tm1.time_scale), 10.0);

        // Zero stretch -> infinite scale -> clamped to 0.0
        let tm_zero = compute_precomp_time_mapping(0.0, 0.0, false);
        assert!(tm_zero.requires_time_mapping);
        assert_eq!(tm_zero.time_scale, 0.0);

        // Remapper overrides bias/scale
        assert_eq!(map_precomp_time(99.0, true, 1.5, 60.0, -10.0, 0.5), 90.0);
    }

    #[test]
    fn test_solid_layer_color() {
        assert_eq!(parse_solid_layer_color(100.0, 100.0, b"#123456"), Some(0xff12_3456));
        assert_eq!(parse_solid_layer_color(100.0, 100.0, b"#abcdef"), Some(0xffab_cdef));
        assert_eq!(parse_solid_layer_color(0.0, 100.0, b"#ffffff"), None);
        assert_eq!(parse_solid_layer_color(100.0, -1.0, b"#ffffff"), None);
        assert_eq!(parse_solid_layer_color(100.0, 100.0, b"ffffff"), None);
        assert_eq!(parse_solid_layer_color(100.0, 100.0, b"#xyz"), None);
        assert_eq!(parse_solid_layer_color(100.0, 100.0, b"#123456789"), None);
    }

    #[test]
    fn test_font_style_and_variation() {
        let s1 = parse_font_style(b"Bold Italic");
        assert_eq!(s1.weight, 700);
        assert_eq!(s1.slant, 1);
        assert_eq!(s1.unknown_offset, usize::MAX);

        let s2 = parse_font_style(b"  ExtraLight  Oblique  ");
        assert_eq!(s2.weight, 200);
        assert_eq!(s2.slant, 2);
        assert_eq!(s2.unknown_offset, usize::MAX);

        let s3 = parse_font_style(b"Regular Foo");
        assert_eq!(s3.weight, 400);
        assert_eq!(s3.slant, 0);
        assert_eq!(s3.unknown_offset, 8);

        let s4 = parse_font_style(b"Italic");
        assert_eq!(s4.weight, 400);
        assert_eq!(s4.slant, 1);
        assert_eq!(s4.unknown_offset, usize::MAX);

        assert_eq!(parse_variation_tag(b"wght"), Some(0x7767_6874));
        assert_eq!(parse_variation_tag(b"wgh"), None);
        assert_eq!(parse_variation_tag(b"wg\x1ft"), None);
    }
}
