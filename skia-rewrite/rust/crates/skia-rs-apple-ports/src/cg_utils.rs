//! CoreGraphics bitmap/image format planning (`src/utils/mac/SkCreateCGImageRef.cpp`).

/// SkColorType subset handled by CoreGraphics utilities (matches `include/core/SkColorType.h`).
pub const SK_COLOR_TYPE_RGB_565: i32 = 2;
pub const SK_COLOR_TYPE_ARGB_4444: i32 = 3;
pub const SK_COLOR_TYPE_RGBA_8888: i32 = 4;
pub const SK_COLOR_TYPE_BGRA_8888: i32 = 6;

/// SkAlphaType enum values (matches `include/core/SkAlphaType.h`).
pub const SK_ALPHA_TYPE_UNKNOWN: i32 = 0;
pub const SK_ALPHA_TYPE_OPAQUE: i32 = 1;
pub const SK_ALPHA_TYPE_PREMUL: i32 = 2;
pub const SK_ALPHA_TYPE_UNPREMUL: i32 = 3;

/// CoreGraphics byte-order tag mapped to Apple `kCGBitmapByteOrder*` constants in C++.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CgByteOrder {
    Default = 0,
    Order32Big = 1,
    Order32Little = 2,
    Order16Little = 3,
}

/// CoreGraphics alpha-info tag mapped to Apple `kCGImageAlpha*` constants in C++.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CgAlphaInfo {
    None = 0,
    NoneSkipLast = 1,
    PremultipliedLast = 2,
    Last = 3,
    NoneSkipFirst = 4,
    PremultipliedFirst = 5,
    First = 6,
}

/// Resolved CoreGraphics pixel format plan for `SkCreateCGImageRef`,
/// `SkCreateCGContext`, and `SkCopyPixelsFromCGImage`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CgFormatPlan {
    pub valid: bool,
    pub bits_per_component: u32,
    pub byte_order: CgByteOrder,
    pub alpha_info: CgAlphaInfo,
    pub upscale_to_32: bool,
}

impl CgFormatPlan {
    pub const INVALID: Self = Self {
        valid: false,
        bits_per_component: 0,
        byte_order: CgByteOrder::Default,
        alpha_info: CgAlphaInfo::None,
        upscale_to_32: false,
    };
}

fn alpha_info_rgba(alpha_type: i32) -> CgAlphaInfo {
    match alpha_type {
        SK_ALPHA_TYPE_OPAQUE => CgAlphaInfo::NoneSkipLast,
        SK_ALPHA_TYPE_PREMUL => CgAlphaInfo::PremultipliedLast,
        SK_ALPHA_TYPE_UNPREMUL => CgAlphaInfo::Last,
        _ => CgAlphaInfo::None,
    }
}

fn alpha_info_bgra(alpha_type: i32) -> CgAlphaInfo {
    match alpha_type {
        SK_ALPHA_TYPE_OPAQUE => CgAlphaInfo::NoneSkipFirst,
        SK_ALPHA_TYPE_PREMUL => CgAlphaInfo::PremultipliedFirst,
        SK_ALPHA_TYPE_UNPREMUL => CgAlphaInfo::First,
        _ => CgAlphaInfo::None,
    }
}

fn alpha_info_4444(alpha_type: i32) -> CgAlphaInfo {
    match alpha_type {
        SK_ALPHA_TYPE_OPAQUE => CgAlphaInfo::NoneSkipLast,
        _ => CgAlphaInfo::PremultipliedLast,
    }
}

/// Compute CoreGraphics format info for `SkCreateCGImageRef` (`get_bitmap_info`).
pub fn plan_cg_image_format(color_type: i32, alpha_type: i32) -> CgFormatPlan {
    match color_type {
        SK_COLOR_TYPE_RGB_565 => CgFormatPlan {
            valid: true,
            bits_per_component: 8,
            byte_order: CgByteOrder::Order32Big,
            alpha_info: alpha_info_rgba(SK_ALPHA_TYPE_OPAQUE),
            upscale_to_32: true,
        },
        SK_COLOR_TYPE_RGBA_8888 => CgFormatPlan {
            valid: true,
            bits_per_component: 8,
            byte_order: CgByteOrder::Order32Big,
            alpha_info: alpha_info_rgba(alpha_type),
            upscale_to_32: false,
        },
        SK_COLOR_TYPE_BGRA_8888 => CgFormatPlan {
            valid: true,
            bits_per_component: 8,
            byte_order: CgByteOrder::Order32Little,
            alpha_info: alpha_info_bgra(alpha_type),
            upscale_to_32: false,
        },
        SK_COLOR_TYPE_ARGB_4444 => CgFormatPlan {
            valid: true,
            bits_per_component: 4,
            byte_order: CgByteOrder::Order16Little,
            alpha_info: alpha_info_4444(alpha_type),
            upscale_to_32: false,
        },
        _ => CgFormatPlan::INVALID,
    }
}

/// Compute CoreGraphics format info for `SkCreateCGContext` and `SkCopyPixelsFromCGImage`.
pub fn plan_cg_context_format(color_type: i32, alpha_type: i32) -> CgFormatPlan {
    match color_type {
        SK_COLOR_TYPE_RGBA_8888 => CgFormatPlan {
            valid: true,
            bits_per_component: 8,
            byte_order: CgByteOrder::Order32Big,
            alpha_info: alpha_info_rgba(alpha_type),
            upscale_to_32: false,
        },
        SK_COLOR_TYPE_BGRA_8888 => CgFormatPlan {
            valid: true,
            bits_per_component: 8,
            byte_order: CgByteOrder::Order32Little,
            alpha_info: alpha_info_bgra(alpha_type),
            upscale_to_32: false,
        },
        _ => CgFormatPlan::INVALID,
    }
}

/// Returns `true` if the `CGImageAlphaInfo` guarantees the image has no alpha channel.
///
/// Matches `<CoreGraphics/CGImage.h>`:
/// `kCGImageAlphaNone = 0`, `kCGImageAlphaNoneSkipLast = 5`, `kCGImageAlphaNoneSkipFirst = 6`.
pub fn cg_alpha_info_is_known_opaque(cg_alpha_info: u32) -> bool {
    matches!(cg_alpha_info, 0 | 5 | 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_cg_image_format_covers_supported_and_unsupported() {
        let rgb565 = plan_cg_image_format(SK_COLOR_TYPE_RGB_565, SK_ALPHA_TYPE_OPAQUE);
        assert!(rgb565.valid);
        assert!(rgb565.upscale_to_32);
        assert_eq!(rgb565.bits_per_component, 8);
        assert_eq!(rgb565.byte_order, CgByteOrder::Order32Big);
        assert_eq!(rgb565.alpha_info, CgAlphaInfo::NoneSkipLast);

        let bgra = plan_cg_image_format(SK_COLOR_TYPE_BGRA_8888, SK_ALPHA_TYPE_PREMUL);
        assert!(bgra.valid);
        assert!(!bgra.upscale_to_32);
        assert_eq!(bgra.byte_order, CgByteOrder::Order32Little);
        assert_eq!(bgra.alpha_info, CgAlphaInfo::PremultipliedFirst);

        let a4444 = plan_cg_image_format(SK_COLOR_TYPE_ARGB_4444, SK_ALPHA_TYPE_UNPREMUL);
        assert!(a4444.valid);
        assert_eq!(a4444.bits_per_component, 4);
        assert_eq!(a4444.byte_order, CgByteOrder::Order16Little);
        assert_eq!(a4444.alpha_info, CgAlphaInfo::PremultipliedLast);

        let unsupported = plan_cg_image_format(1, SK_ALPHA_TYPE_PREMUL);
        assert!(!unsupported.valid);
    }

    #[test]
    fn plan_cg_context_format_rejects_565_and_4444() {
        assert!(!plan_cg_context_format(SK_COLOR_TYPE_RGB_565, SK_ALPHA_TYPE_OPAQUE).valid);
        assert!(!plan_cg_context_format(SK_COLOR_TYPE_ARGB_4444, SK_ALPHA_TYPE_PREMUL).valid);
        assert!(plan_cg_context_format(SK_COLOR_TYPE_RGBA_8888, SK_ALPHA_TYPE_UNPREMUL).valid);
    }

    #[test]
    fn cg_alpha_info_opaque_detection() {
        assert!(cg_alpha_info_is_known_opaque(0));
        assert!(cg_alpha_info_is_known_opaque(5));
        assert!(cg_alpha_info_is_known_opaque(6));
        assert!(!cg_alpha_info_is_known_opaque(1));
        assert!(!cg_alpha_info_is_known_opaque(2));
        assert!(!cg_alpha_info_is_known_opaque(3));
        assert!(!cg_alpha_info_is_known_opaque(4));
    }
}
