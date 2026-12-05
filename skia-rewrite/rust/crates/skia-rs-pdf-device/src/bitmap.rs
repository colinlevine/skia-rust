//! Safe Rust port of `src/pdf/SkPDFBitmap.cpp`.

/// Stream encoding format for PDF Image XObjects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum StreamFormat {
    Dct = 0,
    Flate = 1,
    Uncompressed = 2,
}

impl StreamFormat {
    /// Returns the PDF `/Filter` name if applicable (`None` for Uncompressed).
    pub fn filter_name(self) -> Option<&'static str> {
        match self {
            Self::Dct => Some("DCTDecode"),
            Self::Flate => Some("FlateDecode"),
            Self::Uncompressed => None,
        }
    }

    /// Whether `/ColorTransform 0` must be emitted (true for DCTDecode).
    pub fn has_color_transform_zero(self) -> bool {
        matches!(self, Self::Dct)
    }

    /// Chooses `Uncompressed` vs `Flate` from `SkPDF::Metadata::CompressionLevel` (`0` = None).
    pub fn from_compression_level(compression_level: i32) -> Self {
        if compression_level == 0 {
            Self::Uncompressed
        } else {
            Self::Flate
        }
    }
}

/// Pixel color type categories handled by `SkPDFBitmap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PdfBitmapColorKind {
    Alpha8 = 0,
    Gray8 = 1,
    Bgra8888 = 2,
}

impl PdfBitmapColorKind {
    pub fn channels(self) -> i32 {
        match self {
            Self::Alpha8 | Self::Gray8 => 1,
            Self::Bgra8888 => 3,
        }
    }

    pub fn default_color_space(self) -> &'static str {
        match self {
            Self::Alpha8 | Self::Gray8 => "DeviceGray",
            Self::Bgra8888 => "DeviceRGB",
        }
    }
}

/// Checks whether an ICC profile's input channel count mismatches the expected PDF channels.
/// Matches `icc_channel_mismatch` in `SkPDFBitmap.cpp`.
#[inline]
pub fn icc_channel_mismatch(icc_channels: i32, expected_channels: i32) -> bool {
    0 < icc_channels && expected_channels != icc_channels
}

/// Classifies a JPEG candidate for direct `/DCTDecode` passthrough.
/// Matches the safety checks in `do_jpeg` in `SkPDFBitmap.cpp`.
///
/// `encoded_color`: `0` = YUV, `1` = Gray, other = unsupported.
/// `is_top_left_origin`: true iff `codec->getOrigin() == kTopLeft_SkEncodedOrigin`.
/// Returns `Some((channels, color_space_name))` if valid for passthrough, `None` otherwise.
pub fn classify_jpeg_passthrough(
    jpeg_w: i32,
    jpeg_h: i32,
    expected_w: i32,
    expected_h: i32,
    encoded_color: i32,
    is_top_left_origin: bool,
) -> Option<(i32, &'static str)> {
    let yuv = encoded_color == 0;
    let good_color_type = yuv || encoded_color == 1;
    if jpeg_w != expected_w || jpeg_h != expected_h || !good_color_type || !is_top_left_origin {
        return None;
    }
    if yuv {
        Some((3, "DeviceRGB"))
    } else {
        Some((1, "DeviceGray"))
    }
}

/// Exact port of `get_neighbor_avg_color` in `SkPDFBitmap.cpp`.
/// `pixels` is row-major `SkColor` (`0xAARRGGBB`, i.e. BGRA_8888 little-endian `u32`).
#[inline]
pub fn get_neighbor_avg_color(
    pixels: &[u32],
    width: usize,
    height: usize,
    x_orig: usize,
    y_orig: usize,
) -> u32 {
    let mut r: u32 = 0;
    let mut g: u32 = 0;
    let mut b: u32 = 0;
    let mut n: u32 = 0;

    let ymin = y_orig.saturating_sub(1);
    let ymax = (y_orig + 1).min(height - 1);
    let xmin = x_orig.saturating_sub(1);
    let xmax = (x_orig + 1).min(width - 1);

    for y in ymin..=ymax {
        let row_start = y * width;
        for x in xmin..=xmax {
            let color = pixels[row_start + x];
            // Matches `if (color != SK_ColorTRANSPARENT)` (SK_ColorTRANSPARENT == 0)
            if color != 0 {
                r += (color >> 16) & 0xFF;
                g += (color >> 8) & 0xFF;
                b += color & 0xFF;
                n += 1;
            }
        }
    }
    if n > 0 {
        0xFF00_0000 | ((r / n) << 16) | ((g / n) << 8) | (b / n)
    } else {
        0
    }
}

/// Extracts RGB bytes from tightly packed `kBGRA_8888_SkColorType` (`u32` `0xAARRGGBB`) pixels,
/// replacing fully transparent (`alpha == 0`) pixels with their 3x3 neighbor average color.
/// Calls `write_chunk` in chunks up to 3072 bytes (matching `byteBuffer[3072]` in `SkPDFBitmap.cpp`).
pub fn extract_bgra_rgb_chunks(
    pixels: &[u32],
    width: usize,
    height: usize,
    mut write_chunk: impl FnMut(&[u8]),
) {
    debug_assert_eq!(pixels.len(), width * height);
    let mut byte_buffer = [0u8; 3072];
    let mut dst = 0usize;

    for y in 0..height {
        let row_start = y * width;
        for x in 0..width {
            let mut color = pixels[row_start + x];
            if ((color >> 24) & 0xFF) == 0 {
                color = get_neighbor_avg_color(pixels, width, height, x, y);
            }
            byte_buffer[dst] = ((color >> 16) & 0xFF) as u8;
            byte_buffer[dst + 1] = ((color >> 8) & 0xFF) as u8;
            byte_buffer[dst + 2] = (color & 0xFF) as u8;
            dst += 3;
            if dst == byte_buffer.len() {
                write_chunk(&byte_buffer);
                dst = 0;
            }
        }
    }
    if dst > 0 {
        write_chunk(&byte_buffer[..dst]);
    }
}

/// Extracts alpha bytes from tightly packed `kBGRA_8888_SkColorType` (`u32` `0xAARRGGBB`) pixels.
/// Calls `write_chunk` in chunks up to 4092 bytes (matching `byteBuffer[4092]` in `SkPDFBitmap.cpp`).
pub fn extract_bgra_alpha_chunks(pixels: &[u32], mut write_chunk: impl FnMut(&[u8])) {
    let mut byte_buffer = [0u8; 4092];
    let mut dst = 0usize;

    for &px in pixels {
        byte_buffer[dst] = ((px >> 24) & 0xFF) as u8;
        dst += 1;
        if dst == byte_buffer.len() {
            write_chunk(&byte_buffer);
            dst = 0;
        }
    }
    if dst > 0 {
        write_chunk(&byte_buffer[..dst]);
    }
}

/// Emits `n` zero bytes in 4096-byte chunks (matching `fill_stream(stream, '\x00', n)`).
pub fn emit_zero_chunks(n: usize, mut write_chunk: impl FnMut(&[u8])) {
    let buffer = [0u8; 4096];
    let full = n / buffer.len();
    for _ in 0..full {
        write_chunk(&buffer);
    }
    let rem = n % buffer.len();
    if rem > 0 {
        write_chunk(&buffer[..rem]);
    }
}

/// Serializes a PDF Image XObject dictionary (including `/Filter`, optional `/ColorTransform`,
/// `/SMask`, `/ColorSpace` or `[/ICCBased <ref>]`, and `/Length`), matching `emit_image_stream`.
#[allow(clippy::too_many_arguments)]
pub fn serialize_image_stream_dict(
    width: i32,
    height: i32,
    color_space_name: &'static str,
    icc_ref: i32,
    smask_ref: i32,
    length: usize,
    format: StreamFormat,
) -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::{PdfArray, PdfDict};
    let mut dict = PdfDict::with_type("XObject");
    dict.insert_name("Subtype", "Image");
    dict.insert_int("Width", width);
    dict.insert_int("Height", height);
    if icc_ref >= 0 {
        let mut icc = PdfArray::with_capacity(2);
        icc.push_name_escaped(b"ICCBased");
        icc.push_ref(icc_ref);
        dict.insert_array("ColorSpace", icc);
    } else {
        dict.insert_name("ColorSpace", color_space_name);
    }
    if smask_ref >= 0 {
        dict.insert_ref("SMask", smask_ref);
    }
    dict.insert_int("BitsPerComponent", 8);
    if let Some(filter) = format.filter_name() {
        dict.insert_name("Filter", filter);
    }
    if format == StreamFormat::Dct {
        dict.insert_int("ColorTransform", 0);
    }
    dict.insert_int("Length", length as i32);
    dict.to_bytes()
}

/// Convenience helper returning all extracted RGB bytes for tests.
pub fn extract_bgra_rgb_vec(pixels: &[u32], width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 3);
    extract_bgra_rgb_chunks(pixels, width, height, |chunk| out.extend_from_slice(chunk));
    out
}

/// Convenience helper returning all extracted Alpha bytes for tests.
pub fn extract_bgra_alpha_vec(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len());
    extract_bgra_alpha_chunks(pixels, |chunk| out.extend_from_slice(chunk));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_format_and_classification() {
        assert_eq!(StreamFormat::from_compression_level(0), StreamFormat::Uncompressed);
        assert_eq!(StreamFormat::from_compression_level(-1), StreamFormat::Flate);
        assert_eq!(StreamFormat::from_compression_level(6), StreamFormat::Flate);
        assert_eq!(StreamFormat::Dct.filter_name(), Some("DCTDecode"));
        assert!(StreamFormat::Dct.has_color_transform_zero());
        assert_eq!(StreamFormat::Flate.filter_name(), Some("FlateDecode"));
        assert!(!StreamFormat::Flate.has_color_transform_zero());
        assert_eq!(StreamFormat::Uncompressed.filter_name(), None);
    }

    #[test]
    fn test_jpeg_passthrough_classification() {
        assert_eq!(
            classify_jpeg_passthrough(10, 20, 10, 20, 0, true),
            Some((3, "DeviceRGB"))
        );
        assert_eq!(
            classify_jpeg_passthrough(10, 20, 10, 20, 1, true),
            Some((1, "DeviceGray"))
        );
        assert_eq!(classify_jpeg_passthrough(10, 20, 10, 21, 0, true), None);
        assert_eq!(classify_jpeg_passthrough(10, 20, 10, 20, 2, true), None);
        assert_eq!(classify_jpeg_passthrough(10, 20, 10, 20, 0, false), None);
    }

    #[test]
    fn test_icc_channel_mismatch() {
        assert!(!icc_channel_mismatch(-1, 3));
        assert!(!icc_channel_mismatch(0, 3));
        assert!(!icc_channel_mismatch(3, 3));
        assert!(icc_channel_mismatch(1, 3));
        assert!(icc_channel_mismatch(4, 3));
    }

    #[test]
    fn test_neighbor_avg_color_and_rgb_alpha_extraction() {
        // 2x2 image:
        // (0,0) = transparent (0x00000000)
        // (1,0) = opaque red (0xFFFF0000)
        // (0,1) = semi-transparent blue (0x800000FF)
        // (1,1) = opaque white (0xFFFFFFFF)
        let pixels = [0x0000_0000u32, 0xFFFF_0000, 0x8000_00FF, 0xFFFF_FFFF];
        let rgb = extract_bgra_rgb_vec(&pixels, 2, 2);
        // Average of (255,0,0), (0,0,255), (255,255,255) = (510/3=170, 255/3=85, 510/3=170)
        assert_eq!(rgb, vec![170, 85, 170, 255, 0, 0, 0, 0, 255, 255, 255, 255]);

        let alpha = extract_bgra_alpha_vec(&pixels);
        assert_eq!(alpha, vec![0x00, 0xFF, 0x80, 0xFF]);
    }

    #[test]
    fn test_emit_zero_chunks() {
        let mut total = 0usize;
        emit_zero_chunks(9000, |c| {
            assert!(c.iter().all(|&b| b == 0));
            total += c.len();
        });
        assert_eq!(total, 9000);
    }
}
