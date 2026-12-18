//! Optional image codec logic for CrabbyAvif (`SkCrabbyAvifCodec`) and JPEG XL (`SkJpegxlCodec`).
//!
//! Replaces logic from:
//! - `src/codec/SkCrabbyAvifCodec.cpp`
//! - `src/codec/SkJpegxlCodec.cpp`

/// SkColorType integer values matching `include/core/SkColorType.h`.
pub mod color_type {
    pub const UNKNOWN: i32 = 0;
    pub const ALPHA_8: i32 = 1;
    pub const RGB_565: i32 = 2;
    pub const RGBA_8888: i32 = 4;
    pub const BGRA_8888: i32 = 6;
    pub const RGBA_1010102: i32 = 7;
    pub const GRAY_8: i32 = 14;
    pub const RGBA_F16: i32 = 16;
}

/// SkAlphaType integer values matching `include/core/SkAlphaType.h`.
pub mod alpha_type {
    pub const UNKNOWN: i32 = 0;
    pub const OPAQUE: i32 = 1;
    pub const PREMUL: i32 = 2;
    pub const UNPREMUL: i32 = 3;
}

/// SkEncodedInfo::Color values matching `include/private/SkEncodedInfo.h`.
pub mod encoded_color {
    pub const GRAY: i32 = 0;
    pub const GRAY_ALPHA: i32 = 1;
    pub const RGB: i32 = 3;
    pub const RGBA: i32 = 5;
}

/// SkEncodedInfo::Alpha values matching `include/private/SkEncodedInfo.h`.
pub mod encoded_alpha {
    pub const OPAQUE: i32 = 0;
    pub const UNPREMUL: i32 = 1;
}

// ============================================================================
// 1. AVIF (CrabbyAvif)
// ============================================================================

/// Lightweight ISOBMFF `ftyp` header check for AVIF/HEIF streams.
pub fn is_avif_ftyp(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    if &bytes[4..8] != b"ftyp" {
        return false;
    }
    let box_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let limit = if box_size == 0 {
        bytes.len()
    } else {
        box_size.min(bytes.len())
    };
    let is_brand = |b: &[u8]| matches!(b, b"avif" | b"avis" | b"heic" | b"heix" | b"mif1" | b"msf1");
    if is_brand(&bytes[8..12]) {
        return true;
    }
    let mut off = 16;
    while off + 4 <= limit {
        if is_brand(&bytes[off..off + 4]) {
            return true;
        }
        off += 4;
    }
    false
}

/// Computes `SkEncodedOrigin` (1..=8) from AVIF `irot` (0..=3 CCW 90-deg steps) and `imir`
/// (0=top-bottom, 1=left-right) transform metadata.
pub fn avif_compute_encoded_origin(
    has_irot: bool,
    irot_angle: u8,
    has_imir: bool,
    imir_axis: u8,
) -> i32 {
    // SkEncodedOrigin values:
    // 1=TopLeft, 2=TopRight, 3=BottomRight, 4=BottomLeft,
    // 5=LeftTop, 6=RightTop, 7=RightBottom, 8=LeftBottom
    const TABLE: [[i32; 4]; 3] = [
        // No mirroring
        [1, 8, 3, 6],
        // Top-to-bottom mirroring (axis == 0)
        [4, 5, 2, 7],
        // Left-to-right mirroring (axis == 1)
        [2, 7, 4, 5],
    ];
    let angle = if has_irot && irot_angle <= 3 {
        irot_angle as usize
    } else {
        0
    };
    let axis_row = if has_imir && imir_axis <= 1 {
        (imir_axis as usize) + 1
    } else {
        0
    };
    TABLE[axis_row][angle]
}

/// Rational numbers describing an AVIF gainmap (`avifGainMap`).
#[derive(Debug, Clone, Copy)]
pub struct AvifGainmapRaw {
    pub base_hdr_headroom_n: u32,
    pub base_hdr_headroom_d: u32,
    pub alt_hdr_headroom_n: u32,
    pub alt_hdr_headroom_d: u32,
    pub gainmap_min_n: [i32; 3],
    pub gainmap_min_d: [u32; 3],
    pub gainmap_max_n: [i32; 3],
    pub gainmap_max_d: [u32; 3],
    pub gainmap_gamma_n: [u32; 3],
    pub gainmap_gamma_d: [u32; 3],
    pub base_offset_n: [i32; 3],
    pub base_offset_d: [u32; 3],
    pub alt_offset_n: [i32; 3],
    pub alt_offset_d: [u32; 3],
    pub use_base_color_space: bool,
}

/// Computed `SkGainmapInfo` scalar fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AvifGainmapParsed {
    pub display_ratio_sdr: f32,
    pub display_ratio_hdr: f32,
    pub base_is_hdr: bool,
    pub gainmap_ratio_min: [f32; 3],
    pub gainmap_ratio_max: [f32; 3],
    pub gainmap_gamma: [f32; 3],
    pub epsilon_sdr: [f32; 3],
    pub epsilon_hdr: [f32; 3],
    pub should_parse_alt_icc: bool,
}

#[inline]
fn ufrac_to_f32(n: u32, d: u32) -> f32 {
    ((n as f64) / (d as f64)) as f32
}

#[inline]
fn ifrac_to_f32(n: i32, d: u32) -> f32 {
    ((n as f64) / (d as f64)) as f32
}

/// Populates `SkGainmapInfo` values from AVIF gainmap rationals.
pub fn avif_populate_gainmap(
    raw: &AvifGainmapRaw,
    alt_icc: &[u8],
    base_icc: &[u8],
) -> Option<AvifGainmapParsed> {
    if raw.base_hdr_headroom_d == 0 || raw.alt_hdr_headroom_d == 0 {
        return None;
    }
    let base_headroom = ufrac_to_f32(raw.base_hdr_headroom_n, raw.base_hdr_headroom_d).exp2();
    let alt_headroom = ufrac_to_f32(raw.alt_hdr_headroom_n, raw.alt_hdr_headroom_d).exp2();
    let base_is_hdr = base_headroom > alt_headroom;
    let display_ratio_sdr = if base_is_hdr {
        alt_headroom
    } else {
        base_headroom
    };
    let display_ratio_hdr = if base_is_hdr {
        base_headroom
    } else {
        alt_headroom
    };

    let mut ratio_min = [0.0f32; 3];
    let mut ratio_max = [0.0f32; 3];
    let mut gamma = [0.0f32; 3];
    let mut eps_sdr = [0.0f32; 3];
    let mut eps_hdr = [0.0f32; 3];

    for i in 0..3 {
        if raw.gainmap_min_d[i] == 0
            || raw.gainmap_max_d[i] == 0
            || raw.gainmap_gamma_d[i] == 0
            || raw.base_offset_d[i] == 0
            || raw.alt_offset_d[i] == 0
            || raw.gainmap_gamma_n[i] == 0
        {
            return None;
        }
        ratio_min[i] = ifrac_to_f32(raw.gainmap_min_n[i], raw.gainmap_min_d[i]).exp2();
        ratio_max[i] = ifrac_to_f32(raw.gainmap_max_n[i], raw.gainmap_max_d[i]).exp2();
        // Numerator and denominator intentionally swapped to obtain 1.0 / gamma.
        gamma[i] = ufrac_to_f32(raw.gainmap_gamma_d[i], raw.gainmap_gamma_n[i]);
        let base_off = ifrac_to_f32(raw.base_offset_n[i], raw.base_offset_d[i]);
        let alt_off = ifrac_to_f32(raw.alt_offset_n[i], raw.alt_offset_d[i]);
        eps_sdr[i] = if base_is_hdr { alt_off } else { base_off };
        eps_hdr[i] = if base_is_hdr { base_off } else { alt_off };
    }

    let should_parse_alt_icc =
        !raw.use_base_color_space && !alt_icc.is_empty() && alt_icc != base_icc;

    Some(AvifGainmapParsed {
        display_ratio_sdr,
        display_ratio_hdr,
        base_is_hdr,
        gainmap_ratio_min: ratio_min,
        gainmap_ratio_max: ratio_max,
        gainmap_gamma: gamma,
        epsilon_sdr: eps_sdr,
        epsilon_hdr: eps_hdr,
        should_parse_alt_icc,
    })
}

/// Selects `(encoded_color, encoded_alpha)` for an AVIF image.
pub const fn avif_encoded_color_alpha(
    alpha_present: bool,
    gainmap_only: bool,
    is_yuv400: bool,
) -> (i32, i32) {
    if alpha_present && !gainmap_only {
        (encoded_color::RGBA, encoded_alpha::UNPREMUL)
    } else if is_yuv400 {
        (encoded_color::GRAY, encoded_alpha::OPAQUE)
    } else {
        (encoded_color::RGB, encoded_alpha::OPAQUE)
    }
}

/// Returns true if CICP profile should be synthesized (no ICC and PQ=16 or HLG=18).
pub const fn avif_should_use_cicp(has_icc: bool, transfer_characteristics: u16) -> bool {
    !has_icc && (transfer_characteristics == 16 || transfer_characteristics == 18)
}

/// Returns true if `SkCrabbyAvifCodec` supports converting to `dst_color_type`.
pub const fn avif_conversion_supported(dst_color_type: i32, encoded_is_gray: bool) -> bool {
    if dst_color_type == color_type::GRAY_8 {
        return encoded_is_gray;
    }
    matches!(
        dst_color_type,
        color_type::RGBA_8888
            | color_type::BGRA_8888
            | color_type::RGBA_1010102
            | color_type::RGBA_F16
            | color_type::RGB_565
    )
}

/// RGB output format selection for `crabbyavif::avifRGBImage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvifDecodeFormatPlan {
    /// `0` = YUV420_FLEXIBLE, `1` = P010.
    pub mediacodec_p010: bool,
    pub rgb_depth: u32,
    /// `0=RGBA, 1=BGRA, 2=RGBA1010102, 3=RGB565, 4=GRAY`.
    pub rgb_format: i32,
    pub is_float: bool,
    pub alpha_premultiplied: bool,
}

pub const fn avif_plan_decode_format(
    dst_color_type: i32,
    dst_alpha_type: i32,
) -> Option<AvifDecodeFormatPlan> {
    let alpha_premultiplied = dst_alpha_type == alpha_type::PREMUL;
    match dst_color_type {
        color_type::RGBA_8888 => Some(AvifDecodeFormatPlan {
            mediacodec_p010: false,
            rgb_depth: 8,
            rgb_format: 0,
            is_float: false,
            alpha_premultiplied,
        }),
        color_type::BGRA_8888 => Some(AvifDecodeFormatPlan {
            mediacodec_p010: false,
            rgb_depth: 8,
            rgb_format: 1,
            is_float: false,
            alpha_premultiplied,
        }),
        color_type::RGBA_F16 => Some(AvifDecodeFormatPlan {
            mediacodec_p010: true,
            rgb_depth: 16,
            rgb_format: 0,
            is_float: true,
            alpha_premultiplied,
        }),
        color_type::RGBA_1010102 => Some(AvifDecodeFormatPlan {
            mediacodec_p010: true,
            rgb_depth: 10,
            rgb_format: 2,
            is_float: false,
            alpha_premultiplied,
        }),
        color_type::RGB_565 => Some(AvifDecodeFormatPlan {
            mediacodec_p010: false,
            rgb_depth: 8,
            rgb_format: 3,
            is_float: false,
            alpha_premultiplied,
        }),
        color_type::GRAY_8 => Some(AvifDecodeFormatPlan {
            mediacodec_p010: false,
            rgb_depth: 8,
            rgb_format: 4,
            is_float: false,
            alpha_premultiplied,
        }),
        _ => None,
    }
}

/// Converts AVIF repetition count (`< 0` -> `-1` = `kRepetitionCountInfinite`).
pub const fn avif_repetition_count(raw: i32) -> i32 {
    if raw < 0 {
        -1
    } else {
        raw
    }
}

/// Converts AVIF frame duration (seconds) to milliseconds.
pub fn avif_duration_ms(duration_sec: f64) -> i32 {
    (duration_sec * 1000.0) as i32
}

// ============================================================================
// 2. JPEG XL (libjxl)
// ============================================================================

/// Detects JPEG XL raw codestream (`FF 0A`) or ISOBMFF container signature.
pub fn is_jxl_signature(bytes: &[u8]) -> bool {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0x0A {
        return true;
    }
    const CONTAINER: [u8; 12] = [
        0x00, 0x00, 0x00, 0x0C, 0x4A, 0x58, 0x4C, 0x20, 0x0D, 0x0A, 0x87, 0x0A,
    ];
    bytes.len() >= CONTAINER.len() && bytes[..CONTAINER.len()] == CONTAINER
}

/// Validated basic info derived from `JxlBasicInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JxlParsedBasicInfo {
    pub width: i32,
    pub height: i32,
    pub encoded_color: i32,
    pub encoded_alpha: i32,
    pub bits_per_component: i32,
}

pub fn jxl_parse_basic_info(
    xsize: u32,
    ysize: u32,
    alpha_bits: u32,
    num_color_channels: u32,
    bits_per_sample: u32,
) -> Option<JxlParsedBasicInfo> {
    let width = i32::try_from(xsize).ok()?;
    let height = i32::try_from(ysize).ok()?;
    let has_alpha = alpha_bits != 0;
    let is_gray = num_color_channels == 1;
    let encoded_alpha = if has_alpha {
        encoded_alpha::UNPREMUL
    } else {
        encoded_alpha::OPAQUE
    };
    let encoded_color = match (has_alpha, is_gray) {
        (true, true) => encoded_color::GRAY_ALPHA,
        (true, false) => encoded_color::RGBA,
        (false, true) => encoded_color::GRAY,
        (false, false) => encoded_color::RGB,
    };
    let bits_per_component = if bits_per_sample > 8 { 16 } else { 8 };
    Some(JxlParsedBasicInfo {
        width,
        height,
        encoded_color,
        encoded_alpha,
        bits_per_component,
    })
}

/// Returns true if `SkJpegxlCodec` supports converting to `dst_color_type`.
pub const fn jxl_conversion_supported(
    dst_color_type: i32,
    src_is_opaque: bool,
    encoded_is_gray: bool,
    needs_color_xform: bool,
) -> bool {
    match dst_color_type {
        color_type::RGBA_8888
        | color_type::BGRA_8888
        | color_type::RGBA_1010102
        | color_type::RGBA_F16 => true,
        color_type::RGB_565 => src_is_opaque,
        color_type::GRAY_8 => encoded_is_gray,
        color_type::ALPHA_8 => encoded_is_gray && !needs_color_xform,
        _ => false,
    }
}

/// Returns true when JXL should output F16 pixels instead of U8.
pub const fn jxl_use_half_float_output(dst_color_type: i32, has_color_xform: bool) -> bool {
    dst_color_type == color_type::RGBA_F16 || has_color_xform
}

/// Plans frame seeking for JXL decoding: returns `(need_rewind, skip_frames)`.
pub const fn jxl_plan_frame_seek(last_processed_frame: i32, requested_frame: i32) -> (bool, u32) {
    let need_rewind = last_processed_frame >= requested_frame || last_processed_frame == -1;
    let next_frame = if need_rewind {
        0
    } else {
        last_processed_frame + 1
    };
    let skip = if next_frame < requested_frame {
        (requested_frame - next_frame) as u32
    } else {
        0
    };
    (need_rewind, skip)
}

/// Computes JXL frame duration in ms (`(1000 * duration * tps_den) / tps_num`).
pub const fn jxl_frame_duration_ms(duration: u32, tps_num: u32, tps_den: u32) -> i32 {
    if tps_num == 0 {
        return 0;
    }
    ((1000u64 * (duration as u64) * (tps_den as u64)) / (tps_num as u64)) as i32
}

/// Computes JXL repetition count matching `SkJpegxlCodec::onGetRepetitionCount`.
pub fn jxl_repetition_count(have_animation: bool, num_loops: u32) -> i32 {
    if !have_animation {
        return 0;
    }
    if num_loops == 0 {
        return -1; // SkCodec::kRepetitionCountInfinite
    }
    match i32::try_from(num_loops) {
        Ok(n) => n - 1,
        Err(_) => i32::MAX,
    }
}

/// Clamps `(x, y, num_pixels)` against `(width, height)` for `imageOutCallback`.
/// Returns `Some(clamped_pixels)` or `None` if out of bounds.
pub const fn jxl_clamp_callback_span(
    x: usize,
    y: usize,
    num_pixels: usize,
    width: usize,
    height: usize,
) -> Option<usize> {
    if y >= height || x >= width {
        return None;
    }
    let max_px = width - x;
    Some(if num_pixels > max_px { max_px } else { num_pixels })
}

#[inline]
fn premul_u8(c: u8, a: u8) -> u8 {
    (((c as u32) * (a as u32) + 127) / 255) as u8
}

#[inline]
fn pack_rgb565(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

/// Safe Rust pixel row converter for `SkJpegxlCodec::imageOutCallback` (non-colorXform path).
/// Returns `false` if `dst_color_type` is unsupported.
pub fn jxl_convert_row_chunk(
    dst_color_type: i32,
    premul: bool,
    src: &[u8],
    dst: &mut [u8],
    num_pixels: usize,
) -> bool {
    match dst_color_type {
        color_type::RGBA_8888 => {
            let byte_len = num_pixels * 4;
            if src.len() < byte_len || dst.len() < byte_len {
                return false;
            }
            if premul {
                for i in 0..num_pixels {
                    let o = i * 4;
                    let a = src[o + 3];
                    dst[o] = premul_u8(src[o], a);
                    dst[o + 1] = premul_u8(src[o + 1], a);
                    dst[o + 2] = premul_u8(src[o + 2], a);
                    dst[o + 3] = a;
                }
            } else {
                dst[..byte_len].copy_from_slice(&src[..byte_len]);
            }
            true
        }
        color_type::BGRA_8888 => {
            let byte_len = num_pixels * 4;
            if src.len() < byte_len || dst.len() < byte_len {
                return false;
            }
            for i in 0..num_pixels {
                let o = i * 4;
                let (r, g, b, a) = (src[o], src[o + 1], src[o + 2], src[o + 3]);
                if premul {
                    dst[o] = premul_u8(b, a);
                    dst[o + 1] = premul_u8(g, a);
                    dst[o + 2] = premul_u8(r, a);
                    dst[o + 3] = a;
                } else {
                    dst[o] = b;
                    dst[o + 1] = g;
                    dst[o + 2] = r;
                    dst[o + 3] = a;
                }
            }
            true
        }
        color_type::RGBA_F16 => {
            let byte_len = num_pixels * 8;
            if src.len() < byte_len || dst.len() < byte_len {
                return false;
            }
            dst[..byte_len].copy_from_slice(&src[..byte_len]);
            true
        }
        color_type::RGB_565 => {
            if src.len() < num_pixels * 4 || dst.len() < num_pixels * 2 {
                return false;
            }
            for i in 0..num_pixels {
                let packed = pack_rgb565(src[i * 4], src[i * 4 + 1], src[i * 4 + 2]);
                let le = packed.to_le_bytes();
                dst[i * 2] = le[0];
                dst[i * 2 + 1] = le[1];
            }
            true
        }
        color_type::GRAY_8 | color_type::ALPHA_8 => {
            if src.len() < num_pixels * 4 || dst.len() < num_pixels {
                return false;
            }
            for i in 0..num_pixels {
                dst[i] = src[i * 4];
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avif_header_origin_and_gainmap() {
        let mut hdr = [0u8; 20];
        hdr[3] = 20;
        hdr[4..8].copy_from_slice(b"ftyp");
        hdr[8..12].copy_from_slice(b"avif");
        assert!(is_avif_ftyp(&hdr));
        assert!(!is_avif_ftyp(b"not an avif"));

        assert_eq!(avif_compute_encoded_origin(false, 0, false, 0), 1);
        assert_eq!(avif_compute_encoded_origin(true, 1, false, 0), 8);
        assert_eq!(avif_compute_encoded_origin(true, 2, true, 0), 2);
        assert_eq!(avif_compute_encoded_origin(true, 3, true, 1), 5);

        let raw = AvifGainmapRaw {
            base_hdr_headroom_n: 0,
            base_hdr_headroom_d: 1,
            alt_hdr_headroom_n: 2,
            alt_hdr_headroom_d: 1,
            gainmap_min_n: [0, 0, 0],
            gainmap_min_d: [1, 1, 1],
            gainmap_max_n: [2, 2, 2],
            gainmap_max_d: [1, 1, 1],
            gainmap_gamma_n: [2, 2, 2],
            gainmap_gamma_d: [1, 1, 1],
            base_offset_n: [1, 1, 1],
            base_offset_d: [64, 64, 64],
            alt_offset_n: [1, 1, 1],
            alt_offset_d: [32, 32, 32],
            use_base_color_space: false,
        };
        let parsed = avif_populate_gainmap(&raw, b"alt", b"base").unwrap();
        assert!(!parsed.base_is_hdr);
        assert_eq!(parsed.display_ratio_sdr, 1.0);
        assert_eq!(parsed.display_ratio_hdr, 4.0);
        assert_eq!(parsed.gainmap_gamma, [0.5, 0.5, 0.5]);
        assert!(parsed.should_parse_alt_icc);

        let parsed_same = avif_populate_gainmap(&raw, b"same", b"same").unwrap();
        assert!(!parsed_same.should_parse_alt_icc);
    }

    #[test]
    fn avif_formats_and_animation() {
        assert!(avif_should_use_cicp(false, 16));
        assert!(avif_should_use_cicp(false, 18));
        assert!(!avif_should_use_cicp(true, 16));
        assert!(!avif_should_use_cicp(false, 1));
        assert!(avif_conversion_supported(color_type::GRAY_8, true));
        assert!(!avif_conversion_supported(color_type::GRAY_8, false));
        let p010 = avif_plan_decode_format(color_type::RGBA_F16, alpha_type::PREMUL).unwrap();
        assert!(p010.mediacodec_p010 && p010.is_float && p010.alpha_premultiplied);
        assert_eq!(avif_repetition_count(-1), -1);
        assert_eq!(avif_repetition_count(3), 3);
        assert_eq!(avif_duration_ms(0.1), 100);
    }

    #[test]
    fn jxl_signature_info_seek_and_rows() {
        assert!(is_jxl_signature(&[0xFF, 0x0A]));
        assert!(is_jxl_signature(&[
            0x00, 0x00, 0x00, 0x0C, 0x4A, 0x58, 0x4C, 0x20, 0x0D, 0x0A, 0x87, 0x0A
        ]));
        assert!(!is_jxl_signature(&[0x89, 0x50, 0x4E, 0x47]));

        let info = jxl_parse_basic_info(640, 480, 8, 3, 12).unwrap();
        assert_eq!(info.encoded_color, encoded_color::RGBA);
        assert_eq!(info.bits_per_component, 16);
        assert!(jxl_parse_basic_info(u32::MAX, 10, 0, 3, 8).is_none());

        assert_eq!(jxl_plan_frame_seek(-1, 3), (true, 3));
        assert_eq!(jxl_plan_frame_seek(1, 2), (false, 0));
        assert_eq!(jxl_plan_frame_seek(1, 4), (false, 2));
        assert_eq!(jxl_plan_frame_seek(3, 1), (true, 1));

        assert_eq!(jxl_repetition_count(false, 0), 0);
        assert_eq!(jxl_repetition_count(true, 0), -1);
        assert_eq!(jxl_repetition_count(true, 5), 4);
        assert_eq!(jxl_frame_duration_ms(10, 100, 1), 100);

        let src = [200u8, 100, 50, 128];
        let mut dst = [0u8; 4];
        assert!(jxl_convert_row_chunk(
            color_type::BGRA_8888,
            true,
            &src,
            &mut dst,
            1
        ));
        assert_eq!(dst, [premul_u8(50, 128), premul_u8(100, 128), premul_u8(200, 128), 128]);

        let mut dst565 = [0u8; 2];
        assert!(jxl_convert_row_chunk(
            color_type::RGB_565,
            false,
            &[255, 0, 0, 255],
            &mut dst565,
            1
        ));
        assert_eq!(u16::from_le_bytes(dst565), 0xF800);
    }

    #[test]
    fn avif_gainmap_zero_denominator_rejected_and_jxl_callback_clamp() {
        let bad = AvifGainmapRaw {
            base_hdr_headroom_n: 1,
            base_hdr_headroom_d: 0,
            alt_hdr_headroom_n: 1,
            alt_hdr_headroom_d: 1,
            gainmap_min_n: [0; 3],
            gainmap_min_d: [1; 3],
            gainmap_max_n: [1; 3],
            gainmap_max_d: [1; 3],
            gainmap_gamma_n: [1; 3],
            gainmap_gamma_d: [1; 3],
            base_offset_n: [0; 3],
            base_offset_d: [1; 3],
            alt_offset_n: [0; 3],
            alt_offset_d: [1; 3],
            use_base_color_space: true,
        };
        assert!(avif_populate_gainmap(&bad, b"", b"").is_none());

        assert_eq!(jxl_clamp_callback_span(10, 0, 5, 10, 10), None);
        assert_eq!(jxl_clamp_callback_span(0, 10, 5, 10, 10), None);
        assert_eq!(jxl_clamp_callback_span(7, 2, 10, 10, 10), Some(3));
        assert!(jxl_use_half_float_output(color_type::RGBA_F16, false));
        assert!(jxl_use_half_float_output(color_type::RGBA_8888, true));
        assert!(!jxl_use_half_float_output(color_type::RGBA_8888, false));

        // Gray8 extraction
        let mut gray = [0u8; 2];
        assert!(jxl_convert_row_chunk(
            color_type::GRAY_8,
            false,
            &[42, 0, 0, 255, 99, 1, 2, 255],
            &mut gray,
            2
        ));
        assert_eq!(gray, [42, 99]);
    }
}
