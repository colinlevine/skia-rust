//! Color, matrix, rect/rrect, image-info, gradient, and encoder option logic
//! for CanvasKit (`canvaskit_bindings.cpp`).

/// Linear/sRGB 4-float RGBA color matching `SkColor4f` (`r, g, b, a`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color4f {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_array(v: [f32; 4]) -> Self {
        Self {
            r: v[0],
            g: v[1],
            b: v[2],
            a: v[3],
        }
    }

    pub const fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// Converts to packed ARGB8888 (`SkColor`), matching `SkColor4f::toSkColor()`.
    pub fn to_sk_color(self) -> u32 {
        let a = clamp_unit_to_u8(self.a);
        let r = clamp_unit_to_u8(self.r);
        let g = clamp_unit_to_u8(self.g);
        let b = clamp_unit_to_u8(self.b);
        ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    /// Converts from packed ARGB8888 (`SkColor`), matching `SkColor4f::FromColor()`.
    pub fn from_sk_color(c: u32) -> Self {
        const INV_255: f32 = 1.0 / 255.0;
        let a = ((c >> 24) & 0xFF) as f32 * INV_255;
        let r = ((c >> 16) & 0xFF) as f32 * INV_255;
        let g = ((c >> 8) & 0xFF) as f32 * INV_255;
        let b = (c & 0xFF) as f32 * INV_255;
        Self { r, g, b, a }
    }
}

#[inline]
fn clamp_unit_to_u8(x: f32) -> u8 {
    if !x.is_finite() || x <= 0.0 {
        0
    } else if x >= 1.0 {
        255
    } else {
        (x * 255.0 + 0.5) as u8
    }
}

/// 2D rectangle (`left, top, right, bottom`), matching `SkRect`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn to_array(self) -> [f32; 4] {
        [self.left, self.top, self.right, self.bottom]
    }
}

/// Integer 2D rectangle matching `SkIRect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub const fn make_wh(w: i32, h: i32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }
}

/// Rounded rectangle unpacked from CanvasKit's 12-float wire format:
/// `[left, top, right, bottom, ul_x, ul_y, ur_x, ur_y, lr_x, lr_y, ll_x, ll_y]`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UnpackedRRect {
    pub rect: Rect,
    pub radii: [[f32; 2]; 4],
}

/// Unpacks 12 floats from CanvasKit's RRect layout into a `Rect` and 4 corner radii.
pub fn unpack_rrect(twelve_floats: &[f32; 12]) -> UnpackedRRect {
    UnpackedRRect {
        rect: Rect::from_ltrb(
            twelve_floats[0],
            twelve_floats[1],
            twelve_floats[2],
            twelve_floats[3],
        ),
        radii: [
            [twelve_floats[4], twelve_floats[5]],
            [twelve_floats[6], twelve_floats[7]],
            [twelve_floats[8], twelve_floats[9]],
            [twelve_floats[10], twelve_floats[11]],
        ],
    }
}

/// 3x3 row-major matrix matching `SkMatrix::get9` / `SkMatrix::set9`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix3x3 {
    pub values: [f32; 9],
}

impl Default for Matrix3x3 {
    fn default() -> Self {
        Self::identity()
    }
}

impl Matrix3x3 {
    pub const fn identity() -> Self {
        Self {
            values: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }

    pub const fn from_array(values: [f32; 9]) -> Self {
        Self { values }
    }

    pub fn from_optional_slice(slice: Option<&[f32]>) -> Self {
        match slice {
            Some(s) if s.len() >= 9 => {
                let mut v = [0.0f32; 9];
                v.copy_from_slice(&s[..9]);
                Self { values: v }
            }
            _ => Self::identity(),
        }
    }
}

/// Transposes a 4x4 matrix between row-major and column-major storage.
pub fn transpose_m44(m: &[f32; 16]) -> [f32; 16] {
    [
        m[0], m[4], m[8], m[12], m[1], m[5], m[9], m[13], m[2], m[6], m[10], m[14], m[3], m[7],
        m[11], m[15],
    ]
}

/// CanvasKit-supported `SkColorType` subset (numeric values match `include/core/SkColorType.h`).
pub const SK_COLOR_TYPE_UNKNOWN: i32 = 0;
pub const SK_COLOR_TYPE_ALPHA_8: i32 = 1;
pub const SK_COLOR_TYPE_RGB_565: i32 = 2;
pub const SK_COLOR_TYPE_RGBA_8888: i32 = 4;
pub const SK_COLOR_TYPE_BGRA_8888: i32 = 6;
pub const SK_COLOR_TYPE_RGBA_1010102: i32 = 7;
pub const SK_COLOR_TYPE_RGB_101010X: i32 = 9;
pub const SK_COLOR_TYPE_GRAY_8: i32 = 13;
pub const SK_COLOR_TYPE_RGBA_F16: i32 = 15;
pub const SK_COLOR_TYPE_RGB_F16F16F16X: i32 = 16;
pub const SK_COLOR_TYPE_RGBA_F32: i32 = 17;

/// GL internal format constants matching `GrGLDefines.h`.
pub const GR_GL_RGBA8: u32 = 0x8058;
pub const GR_GL_RGBA16F: u32 = 0x881A;
pub const GR_GL_TEXTURE_2D: u32 = 0x0DE1;

/// WebGL surface color settings derived from color space sRGB status,
/// matching `ColorSettings` in `canvaskit_bindings.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebGlColorSettings {
    pub color_type: i32,
    pub pix_format: u32,
}

pub const fn resolve_webgl_color_settings(is_srgb_or_null: bool) -> WebGlColorSettings {
    if is_srgb_or_null {
        WebGlColorSettings {
            color_type: SK_COLOR_TYPE_RGBA_8888,
            pix_format: GR_GL_RGBA8,
        }
    } else {
        WebGlColorSettings {
            color_type: SK_COLOR_TYPE_RGBA_F16,
            pix_format: GR_GL_RGBA16F,
        }
    }
}

/// Returns true iff `color_type` is accepted by CanvasKit gradient constructors
/// (`kRGBA_8888_SkColorType` or `kRGBA_F32_SkColorType`).
pub const fn supported_for_gradients(color_type: i32) -> bool {
    color_type == SK_COLOR_TYPE_RGBA_8888 || color_type == SK_COLOR_TYPE_RGBA_F32
}

/// Decodes CanvasKit gradient color buffers into `Vec<Color4f>`.
///
/// - When `color_type == SK_COLOR_TYPE_RGBA_8888`, `raw_u32` holds packed `SkColor` values.
/// - When `color_type == SK_COLOR_TYPE_RGBA_F32`, `raw_f32` holds `count * 4` floats.
pub fn convert_gradient_colors(
    color_type: i32,
    raw_u32: &[u32],
    raw_f32: &[f32],
    count: usize,
) -> Option<Vec<Color4f>> {
    if !supported_for_gradients(color_type) {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    if color_type == SK_COLOR_TYPE_RGBA_8888 {
        if raw_u32.len() < count {
            return None;
        }
        for &c in &raw_u32[..count] {
            out.push(Color4f::from_sk_color(c));
        }
    } else {
        let needed = count.checked_mul(4)?;
        if raw_f32.len() < needed {
            return None;
        }
        for i in 0..count {
            let base = i * 4;
            out.push(Color4f::new(
                raw_f32[base],
                raw_f32[base + 1],
                raw_f32[base + 2],
                raw_f32[base + 3],
            ));
        }
    }
    Some(out)
}

/// Returns true if the legacy gradient flags request premultiplied interpolation (`flags & 1 != 0`).
pub const fn gradient_in_premul(legacy_grad_flags: u32) -> bool {
    (legacy_grad_flags & 1) != 0
}

/// Encoded image format identifier for CanvasKit `encodeImage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeFormat {
    Png,
    Jpeg,
    Webp,
}

/// Normalized encoder options matching `encodeImage` in `canvaskit_bindings.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizedEncodeOptions {
    pub format: EncodeFormat,
    pub quality: i32,
    pub webp_lossless: bool,
}

pub const fn normalize_encode_options(format: EncodeFormat, quality: i32) -> NormalizedEncodeOptions {
    match format {
        EncodeFormat::Jpeg => NormalizedEncodeOptions {
            format,
            quality,
            webp_lossless: false,
        },
        EncodeFormat::Png => NormalizedEncodeOptions {
            format,
            quality: 100,
            webp_lossless: true,
        },
        EncodeFormat::Webp => {
            if quality >= 100 {
                NormalizedEncodeOptions {
                    format,
                    quality: 75, // effort to compress
                    webp_lossless: true,
                }
            } else {
                NormalizedEncodeOptions {
                    format,
                    quality,
                    webp_lossless: false,
                }
            }
        }
    }
}

/// Sniffed container format for `DecodeImageData` (checked in alphabetical order
/// matching `canvaskit_bindings.cpp`: BMP, GIF, ICO, JPEG, PNG, WBMP, WEBP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SniffedImageFormat {
    Unknown = 0,
    Bmp = 1,
    Gif = 2,
    Ico = 3,
    Jpeg = 4,
    Png = 5,
    Wbmp = 6,
    Webp = 7,
}

/// Identifies the encoded image container format from leading header bytes.
pub fn sniff_image_format(data: &[u8]) -> SniffedImageFormat {
    if data.len() >= 2 && data[0] == b'B' && data[1] == b'M' {
        return SniffedImageFormat::Bmp;
    }
    if data.len() >= 6 && (&data[..6] == b"GIF87a" || &data[..6] == b"GIF89a") {
        return SniffedImageFormat::Gif;
    }
    if data.len() >= 4
        && data[0] == 0x00
        && data[1] == 0x00
        && (data[2] == 0x01 || data[2] == 0x02)
        && data[3] == 0x00
    {
        return SniffedImageFormat::Ico;
    }
    if data.len() >= 3 && data[0] == 0xFF && data[1] == 0xD8 && data[2] == 0xFF {
        return SniffedImageFormat::Jpeg;
    }
    if data.len() >= 8 && &data[..8] == b"\x89PNG\r\n\x1A\n" {
        return SniffedImageFormat::Png;
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return SniffedImageFormat::Webp;
    }
    // WBMP: type 0 (0x00), fixed header byte 0x00, followed by multibyte width & height > 0
    if is_valid_wbmp_header(data) {
        return SniffedImageFormat::Wbmp;
    }
    SniffedImageFormat::Unknown
}

fn is_valid_wbmp_header(data: &[u8]) -> bool {
    if data.len() < 4 || data[0] != 0 || data[1] != 0 {
        return false;
    }
    let mut idx = 2usize;
    let Some(w) = read_wbmp_varint(data, &mut idx) else {
        return false;
    };
    let Some(h) = read_wbmp_varint(data, &mut idx) else {
        return false;
    };
    w > 0 && h > 0
}

fn read_wbmp_varint(data: &[u8], idx: &mut usize) -> Option<u32> {
    let mut value: u32 = 0;
    for _ in 0..5 {
        let &byte = data.get(*idx)?;
        *idx += 1;
        value = value.checked_shl(7)?.checked_add((byte & 0x7F) as u32)?;
        if (byte & 0x80) == 0 {
            return Some(value);
        }
    }
    None
}

/// Validates glyph count vs position float count for `Font::_getGlyphIntercepts`.
pub const fn validate_glyph_intercept_counts(num_glyphs: usize, num_pos_floats: usize) -> bool {
    num_glyphs <= (num_pos_floats >> 1)
}

/// Bytes per pixel for supported CanvasKit `SkColorType` values.
pub const fn bytes_per_pixel(color_type: i32) -> usize {
    match color_type {
        SK_COLOR_TYPE_ALPHA_8 | SK_COLOR_TYPE_GRAY_8 => 1,
        SK_COLOR_TYPE_RGB_565 => 2,
        SK_COLOR_TYPE_RGBA_8888
        | SK_COLOR_TYPE_BGRA_8888
        | SK_COLOR_TYPE_RGBA_1010102
        | SK_COLOR_TYPE_RGB_101010X => 4,
        SK_COLOR_TYPE_RGBA_F16 | SK_COLOR_TYPE_RGB_F16F16F16X => 8,
        SK_COLOR_TYPE_RGBA_F32 => 16,
        _ => 0,
    }
}

/// Validates `SimpleImageInfo` dimensions and computes minimum row bytes.
pub fn min_row_bytes(width: i32, height: i32, color_type: i32) -> Option<usize> {
    if width < 0 || height < 0 {
        return None;
    }
    let bpp = bytes_per_pixel(color_type);
    if bpp == 0 && width > 0 {
        return None;
    }
    (width as usize).checked_mul(bpp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color4f_skcolor_roundtrip() {
        let c = Color4f::new(1.0, 0.5, 0.0, 1.0);
        let packed = c.to_sk_color();
        assert_eq!(packed, 0xFFFF8000);
        let back = Color4f::from_sk_color(packed);
        assert!((back.r - 1.0).abs() < 1e-3);
        assert!((back.g - 128.0 / 255.0).abs() < 1e-3);
        assert!((back.b - 0.0).abs() < 1e-3);
        assert!((back.a - 1.0).abs() < 1e-3);
    }

    #[test]
    fn color4f_clamping_and_nan() {
        let c = Color4f::new(-0.5, 2.0, f32::NAN, f32::INFINITY);
        assert_eq!(c.to_sk_color(), 0x0000FF00);
    }

    #[test]
    fn unpack_rrect_layout() {
        let floats = [
            1.0, 2.0, 30.0, 40.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0,
        ];
        let rr = unpack_rrect(&floats);
        assert_eq!(rr.rect, Rect::from_ltrb(1.0, 2.0, 30.0, 40.0));
        assert_eq!(rr.radii[0], [5.0, 6.0]);
        assert_eq!(rr.radii[3], [11.0, 12.0]);
    }

    #[test]
    fn matrix_optional_and_transpose() {
        assert_eq!(Matrix3x3::from_optional_slice(None), Matrix3x3::identity());
        let m44 = [
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0,
        ];
        let t = transpose_m44(&m44);
        assert_eq!(t[1], 5.0);
        assert_eq!(t[4], 2.0);
        assert_eq!(transpose_m44(&t), m44);
    }

    #[test]
    fn webgl_color_settings_and_gradients() {
        let srgb = resolve_webgl_color_settings(true);
        assert_eq!(srgb.color_type, SK_COLOR_TYPE_RGBA_8888);
        assert_eq!(srgb.pix_format, GR_GL_RGBA8);

        let wide = resolve_webgl_color_settings(false);
        assert_eq!(wide.color_type, SK_COLOR_TYPE_RGBA_F16);
        assert_eq!(wide.pix_format, GR_GL_RGBA16F);

        assert!(supported_for_gradients(SK_COLOR_TYPE_RGBA_8888));
        assert!(supported_for_gradients(SK_COLOR_TYPE_RGBA_F32));
        assert!(!supported_for_gradients(SK_COLOR_TYPE_RGB_565));

        let c32 = [0xFFFF0000u32, 0x8000FF00u32];
        let conv = convert_gradient_colors(SK_COLOR_TYPE_RGBA_8888, &c32, &[], 2).unwrap();
        assert_eq!(conv.len(), 2);
        assert!((conv[0].r - 1.0).abs() < 1e-6);
        assert!((conv[1].g - 1.0).abs() < 1e-6);
        assert!(gradient_in_premul(1));
        assert!(!gradient_in_premul(0));
    }

    #[test]
    fn encode_options_and_format_sniffing() {
        let webp_lossless = normalize_encode_options(EncodeFormat::Webp, 100);
        assert!(webp_lossless.webp_lossless);
        assert_eq!(webp_lossless.quality, 75);

        let webp_lossy = normalize_encode_options(EncodeFormat::Webp, 82);
        assert!(!webp_lossy.webp_lossless);
        assert_eq!(webp_lossy.quality, 82);

        assert_eq!(sniff_image_format(b"\x89PNG\r\n\x1A\n"), SniffedImageFormat::Png);
        assert_eq!(sniff_image_format(b"\xFF\xD8\xFF\xE0"), SniffedImageFormat::Jpeg);
        assert_eq!(sniff_image_format(b"RIFF\x00\x00\x00\x00WEBP"), SniffedImageFormat::Webp);
        assert_eq!(sniff_image_format(b"GIF89a"), SniffedImageFormat::Gif);
        assert_eq!(sniff_image_format(b"BM\x00\x00"), SniffedImageFormat::Bmp);
        assert_eq!(sniff_image_format(&[0, 0, 1, 0]), SniffedImageFormat::Ico);
        assert_eq!(sniff_image_format(&[0, 0, 16, 16]), SniffedImageFormat::Wbmp);
        assert_eq!(sniff_image_format(b"nope"), SniffedImageFormat::Unknown);
    }

    #[test]
    fn image_info_and_glyph_intercept_validation() {
        assert_eq!(min_row_bytes(10, 10, SK_COLOR_TYPE_RGBA_8888), Some(40));
        assert_eq!(min_row_bytes(10, 10, SK_COLOR_TYPE_RGBA_F16), Some(80));
        assert_eq!(min_row_bytes(-1, 10, SK_COLOR_TYPE_RGBA_8888), None);
        assert!(validate_glyph_intercept_counts(3, 6));
        assert!(!validate_glyph_intercept_counts(4, 6));
    }
}
