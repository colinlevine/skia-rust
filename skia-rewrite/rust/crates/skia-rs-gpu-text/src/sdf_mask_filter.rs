#![forbid(unsafe_code)]

//! Port of `src/text/gpu/SDFMaskFilter.cpp`.
//!
//! Converts an A8, BW, or LCD16 alpha mask into a signed distance field mask
//! with `SK_DISTANCE_FIELD_PAD` border padding.

use skia_rs_geometry::Rect;
use skia_rs_scan::distance_field;
use skia_rs_text::MaskFormat as SkMaskFormat;

/// Matches `SK_DistanceFieldPad` in `src/core/SkDistanceFieldGen.h`.
pub const SK_DISTANCE_FIELD_PAD: i32 = 4;

/// Matches `SK_DistanceFieldInset` in `src/core/SkDistanceFieldGen.h`.
pub const SK_DISTANCE_FIELD_INSET: i32 = 2;

/// Matches `SK_DistanceFieldMagnitude` in `src/core/SkDistanceFieldGen.h`.
pub const SK_DISTANCE_FIELD_MAGNITUDE: i32 = 4;

/// Returns true if `src_format` (an `SkMask::Format` discriminant) is supported by `SDFMaskFilter`.
#[inline]
pub const fn is_supported_source_format(src_format: u8) -> bool {
    src_format == SkMaskFormat::A8 as u8
        || src_format == SkMaskFormat::BW as u8
        || src_format == SkMaskFormat::LCD16 as u8
}

/// Validates source format and computes required SDF buffer size in bytes.
/// Returns `None` if format is unsupported or dimensions cannot be allocated.
#[inline]
pub fn validate_and_compute_dst_size(src_format: u8, width: i32, height: i32) -> Option<usize> {
    if !is_supported_source_format(src_format) {
        return None;
    }
    let size = distance_field::compute_distance_field_size(width, height);
    if size == 0 {
        None
    } else {
        Some(size)
    }
}

/// Mirrors `SDFMaskFilterImpl::computeFastBounds`.
#[inline]
pub fn compute_fast_bounds(src: Rect) -> Rect {
    let pad = SK_DISTANCE_FIELD_PAD as f32;
    Rect {
        left: src.left - pad,
        top: src.top - pad,
        right: src.right + pad,
        bottom: src.bottom + pad,
    }
}

/// Generates signed distance field pixels into `dst` from `src` according to `src_format`.
pub fn generate_sdf_mask(
    src_format: u8,
    dst: &mut [u8],
    src: &[u8],
    width: i32,
    height: i32,
    row_bytes: usize,
) -> bool {
    if src_format == SkMaskFormat::A8 as u8 {
        distance_field::generate_distance_field_from_a8_image(dst, src, width, height, row_bytes)
    } else if src_format == SkMaskFormat::LCD16 as u8 {
        distance_field::generate_distance_field_from_lcd16_mask(dst, src, width, height, row_bytes)
    } else if src_format == SkMaskFormat::BW as u8 {
        distance_field::generate_distance_field_from_bw_image(dst, src, width, height, row_bytes)
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_formats_and_fast_bounds() {
        assert!(is_supported_source_format(SkMaskFormat::A8 as u8));
        assert!(is_supported_source_format(SkMaskFormat::BW as u8));
        assert!(is_supported_source_format(SkMaskFormat::LCD16 as u8));
        assert!(!is_supported_source_format(SkMaskFormat::ARGB32 as u8));
        assert!(!is_supported_source_format(SkMaskFormat::SDF as u8));
        assert!(!is_supported_source_format(SkMaskFormat::Format3D as u8));

        let b = compute_fast_bounds(Rect::from_ltrb(10.0, 20.0, 30.0, 40.0));
        assert_eq!(b, Rect::from_ltrb(6.0, 16.0, 34.0, 44.0));
    }

    #[test]
    fn validate_size_and_generate_a8() {
        let size = validate_and_compute_dst_size(SkMaskFormat::A8 as u8, 4, 4).unwrap();
        // (4 + 2*4) * (4 + 2*4) = 12 * 12 = 144
        assert_eq!(size, 144);
        assert_eq!(
            validate_and_compute_dst_size(SkMaskFormat::ARGB32 as u8, 4, 4),
            None
        );
        assert_eq!(
            validate_and_compute_dst_size(SkMaskFormat::A8 as u8, -1, 4),
            None
        );

        let src = vec![0xFFu8; 16];
        let mut dst = vec![0u8; size];
        assert!(generate_sdf_mask(
            SkMaskFormat::A8 as u8,
            &mut dst,
            &src,
            4,
            4,
            4
        ));
        // Center pixel inside solid 4x4 square should have positive distance (> 128).
        assert!(dst[6 * 12 + 6] > 128);
        // Far corner outside should have negative distance (< 128).
        assert!(dst[0] < 128);
    }
}
