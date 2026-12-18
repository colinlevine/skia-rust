//! ImageIO / CoreGraphics image generator header & decode validation
//! (`src/ports/SkImageGeneratorCG.cpp`).

use crate::cg_utils::{SK_ALPHA_TYPE_OPAQUE, SK_ALPHA_TYPE_PREMUL};

/// Default EXIF orientation (`kTopLeft_SkEncodedOrigin`).
pub const SK_ENCODED_ORIGIN_DEFAULT: i32 = 1;
/// First EXIF orientation that swaps width and height (`kLeftTop_SkEncodedOrigin`).
pub const SK_ENCODED_ORIGIN_LEFT_TOP: i32 = 5;

/// Resolved image metadata from `CGImageSourceCopyPropertiesAtIndex`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ImageCgHeaderPlan {
    pub width: i32,
    pub height: i32,
    pub alpha_type: i32,
    pub origin: i32,
    pub swaps_width_height: bool,
}

/// Returns `true` if `origin` corresponds to a 90-degree rotation (EXIF orientations 5..=8).
pub fn encoded_origin_swaps_width_height(origin: i32) -> bool {
    origin >= SK_ENCODED_ORIGIN_LEFT_TOP
}

/// Plan the `SkImageInfo` dimensions, alpha type, and `SkEncodedOrigin` from
/// ImageIO property values.
pub fn plan_image_cg_header(
    raw_width: i32,
    raw_height: i32,
    has_alpha: bool,
    has_orientation: bool,
    raw_orientation: i32,
) -> ImageCgHeaderPlan {
    let alpha_type = if has_alpha {
        SK_ALPHA_TYPE_PREMUL
    } else {
        SK_ALPHA_TYPE_OPAQUE
    };
    let origin = if has_orientation {
        raw_orientation
    } else {
        SK_ENCODED_ORIGIN_DEFAULT
    };
    let swaps = encoded_origin_swaps_width_height(origin);
    let (width, height) = if swaps {
        (raw_height, raw_width)
    } else {
        (raw_width, raw_height)
    };
    ImageCgHeaderPlan {
        width,
        height,
        alpha_type,
        origin,
        swaps_width_height: swaps,
    }
}

/// Validate destination `SkImageInfo` compatibility in `ImageGeneratorCG::onGetPixels`.
pub fn validate_image_cg_get_pixels(
    dst_is_n32: bool,
    dst_alpha_type: i32,
    src_alpha_type: i32,
) -> bool {
    if !dst_is_n32 {
        return false;
    }
    match dst_alpha_type {
        SK_ALPHA_TYPE_OPAQUE => src_alpha_type == SK_ALPHA_TYPE_OPAQUE,
        SK_ALPHA_TYPE_PREMUL => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cg_utils::SK_ALPHA_TYPE_UNPREMUL;

    #[test]
    fn header_plan_handles_orientation_swap_and_alpha() {
        let p = plan_image_cg_header(640, 480, true, true, 6);
        assert_eq!(p.width, 480);
        assert_eq!(p.height, 640);
        assert_eq!(p.alpha_type, SK_ALPHA_TYPE_PREMUL);
        assert_eq!(p.origin, 6);
        assert!(p.swaps_width_height);

        let p2 = plan_image_cg_header(100, 200, false, false, 0);
        assert_eq!(p2.width, 100);
        assert_eq!(p2.height, 200);
        assert_eq!(p2.alpha_type, SK_ALPHA_TYPE_OPAQUE);
        assert_eq!(p2.origin, SK_ENCODED_ORIGIN_DEFAULT);
        assert!(!p2.swaps_width_height);
    }

    #[test]
    fn get_pixels_validation_matches_upstream() {
        assert!(!validate_image_cg_get_pixels(
            false,
            SK_ALPHA_TYPE_PREMUL,
            SK_ALPHA_TYPE_PREMUL
        ));
        assert!(validate_image_cg_get_pixels(
            true,
            SK_ALPHA_TYPE_OPAQUE,
            SK_ALPHA_TYPE_OPAQUE
        ));
        assert!(!validate_image_cg_get_pixels(
            true,
            SK_ALPHA_TYPE_OPAQUE,
            SK_ALPHA_TYPE_PREMUL
        ));
        assert!(validate_image_cg_get_pixels(
            true,
            SK_ALPHA_TYPE_PREMUL,
            SK_ALPHA_TYPE_OPAQUE
        ));
        assert!(!validate_image_cg_get_pixels(
            true,
            SK_ALPHA_TYPE_UNPREMUL,
            SK_ALPHA_TYPE_PREMUL
        ));
    }
}
