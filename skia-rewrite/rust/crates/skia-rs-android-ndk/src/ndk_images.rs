//! Safe Rust logic for `src/ports/SkImageEncoder_NDK.cpp` and
//! `src/ports/SkImageGeneratorNDK.cpp`.

use crate::ndk_conversions::{
    to_android_bitmap_alpha_flags, to_android_bitmap_format, NdkBitmapFormat, NdkDataSpace,
    ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE, SK_ALPHA_TYPE_OPAQUE, SK_ALPHA_TYPE_PREMUL,
    SK_ALPHA_TYPE_UNKNOWN, SK_ALPHA_TYPE_UNPREMUL,
};

/// Canonical Android bitmap compression formats for `AndroidBitmap_compress`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum NdkCompressFormat {
    Jpeg = 0,
    Png = 1,
    WebpLossy = 2,
    WebpLossless = 3,
}

/// Validated `AndroidBitmapInfo` specification built from an `SkPixmap`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NdkBitmapInfoSpec {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: NdkBitmapFormat,
    pub alpha_flags: u32,
    pub alpha_valid: bool,
}

/// Mirrors `info_for_pixmap` in `SkImageEncoder_NDK.cpp`.
/// Any dimension or stride that does not fit in `u32` (negative or > u32::MAX)
/// is set to `0` so `AndroidBitmap_compress` rejects it.
pub fn build_encoder_bitmap_info(
    width: i32,
    height: i32,
    row_bytes: usize,
    sk_color_type: i32,
    sk_alpha_type: i32,
) -> NdkBitmapInfoSpec {
    let w = if width >= 0 { width as u32 } else { 0 };
    let h = if height >= 0 { height as u32 } else { 0 };
    let stride = if row_bytes <= u32::MAX as usize {
        row_bytes as u32
    } else {
        0
    };
    let format = to_android_bitmap_format(sk_color_type);
    let (alpha_flags, alpha_valid) = to_android_bitmap_alpha_flags(sk_alpha_type);
    NdkBitmapInfoSpec {
        width: w,
        height: h,
        stride,
        format,
        alpha_flags,
        alpha_valid,
    }
}

/// Selects the Android compress format for WebP based on `SkWebpEncoder::Compression`.
pub fn select_webp_compress_format(is_lossless: bool) -> NdkCompressFormat {
    if is_lossless {
        NdkCompressFormat::WebpLossless
    } else {
        NdkCompressFormat::WebpLossy
    }
}

/// PNG quality constant passed to `AndroidBitmap_compress` (always 100).
pub const PNG_ENCODE_QUALITY: i32 = 100;

/// Normalized `AImageDecoder` decode return code.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum NdkDecodeStatus {
    Success = 0,
    Incomplete = 1,
    Error = 2,
    Other = 3,
}

/// Action required for `AImageDecoder` data space state before decoding.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum DataSpaceAction {
    /// No `AImageDecoder_setDataSpace` or recreation needed.
    KeepCurrent = 0,
    /// Call `AImageDecoder_setDataSpace` with the requested data space.
    SetRequested = 1,
    /// Recreate `AImageDecoder` because default data space is `ADATASPACE_UNKNOWN`.
    RecreateDecoder = 2,
    /// Call `AImageDecoder_setDataSpace` with the image's default data space.
    ResetToDefault = 3,
}

/// Action required for `AImageDecoder` alpha handling before decoding.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum AlphaAction {
    Reject = 0,
    KeepDefault = 1,
    RequireUnpremultiplied = 2,
}

/// Action required for `AImageDecoder` target size scaling before decoding.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum TargetSizePlan {
    /// Dimensions match; call `AImageDecoder_setTargetSize` directly.
    ExactMatch = 0,
    /// JPEG: check sample sizes 2, 4, 8 via `AImageDecoder_computeSampledSize`.
    CheckJpegSampleSizes = 1,
    /// WebP: arbitrary downscale allowed (`dst <= src`).
    AllowWebpDownscale = 2,
    /// Scaling unsupported for this format or upscale requested.
    Reject = 3,
}

/// JPEG sample sizes supported by `SkImageGeneratorNDK`.
pub const JPEG_SUPPORTED_SAMPLE_SIZES: [i32; 3] = [2, 4, 8];

/// Sticky `ADataSpace` state machine for `ImageGeneratorNDK`.
#[derive(Clone, Debug, Default)]
pub struct ImageGeneratorNdkState {
    previously_set_data_space: bool,
}

impl ImageGeneratorNdkState {
    pub fn new() -> Self {
        Self {
            previously_set_data_space: false,
        }
    }

    pub fn previously_set_data_space(&self) -> bool {
        self.previously_set_data_space
    }

    /// Plans the data-space step for `ImageGeneratorNDK::onGetPixels`.
    /// Call `commit_data_space_set()` or `commit_data_space_reset()` once the
    /// NDK call succeeds.
    pub fn plan_data_space(
        &self,
        has_requested_color_space: bool,
        default_data_space: NdkDataSpace,
    ) -> DataSpaceAction {
        if has_requested_color_space {
            DataSpaceAction::SetRequested
        } else if self.previously_set_data_space {
            if default_data_space == NdkDataSpace::Unknown {
                DataSpaceAction::RecreateDecoder
            } else {
                DataSpaceAction::ResetToDefault
            }
        } else {
            DataSpaceAction::KeepCurrent
        }
    }

    pub fn commit_data_space_set(&mut self) {
        self.previously_set_data_space = true;
    }

    pub fn commit_data_space_reset(&mut self) {
        self.previously_set_data_space = false;
    }
}

/// Computes initial `SkAlphaType` from `AImageDecoderHeaderInfo_getAlphaFlags`.
pub fn initial_alpha_type_from_header(alpha_flags: u32) -> i32 {
    if alpha_flags == ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE {
        SK_ALPHA_TYPE_OPAQUE
    } else {
        SK_ALPHA_TYPE_PREMUL
    }
}

/// Plans alpha validation/configuration for `ImageGeneratorNDK::onGetPixels`.
pub fn plan_alpha_action(requested_alpha: i32, image_alpha: i32) -> AlphaAction {
    match requested_alpha {
        SK_ALPHA_TYPE_UNKNOWN => AlphaAction::Reject,
        SK_ALPHA_TYPE_OPAQUE => {
            if image_alpha != SK_ALPHA_TYPE_OPAQUE {
                AlphaAction::Reject
            } else {
                AlphaAction::KeepDefault
            }
        }
        SK_ALPHA_TYPE_UNPREMUL => AlphaAction::RequireUnpremultiplied,
        SK_ALPHA_TYPE_PREMUL => AlphaAction::KeepDefault,
        _ => AlphaAction::Reject,
    }
}

/// Plans scaling eligibility for `set_target_size` in `SkImageGeneratorNDK.cpp`.
pub fn plan_target_size(
    src_width: i32,
    src_height: i32,
    dst_width: i32,
    dst_height: i32,
    mime_type: &str,
) -> TargetSizePlan {
    if src_width == dst_width && src_height == dst_height {
        return TargetSizePlan::ExactMatch;
    }
    if mime_type == "image/jpeg" {
        TargetSizePlan::CheckJpegSampleSizes
    } else if mime_type == "image/webp" {
        if dst_width > src_width || dst_height > src_height {
            TargetSizePlan::Reject
        } else {
            TargetSizePlan::AllowWebpDownscale
        }
    } else {
        TargetSizePlan::Reject
    }
}

/// Mirrors the `AImageDecoder_decodeImage` switch in `ImageGeneratorNDK::onGetPixels`.
pub fn is_decode_status_acceptable(status: NdkDecodeStatus) -> bool {
    matches!(
        status,
        NdkDecodeStatus::Success | NdkDecodeStatus::Incomplete | NdkDecodeStatus::Error
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ndk_conversions::{
        ANDROID_BITMAP_FLAGS_ALPHA_PREMUL, SK_COLOR_TYPE_RGBA_8888,
    };

    #[test]
    fn encoder_bitmap_info_rejects_negative_and_overflow() {
        let ok = build_encoder_bitmap_info(640, 480, 2560, SK_COLOR_TYPE_RGBA_8888, SK_ALPHA_TYPE_PREMUL);
        assert_eq!(ok.width, 640);
        assert_eq!(ok.height, 480);
        assert_eq!(ok.stride, 2560);
        assert_eq!(ok.format, NdkBitmapFormat::Rgba8888);
        assert_eq!(ok.alpha_flags, ANDROID_BITMAP_FLAGS_ALPHA_PREMUL);
        assert!(ok.alpha_valid);

        let bad = build_encoder_bitmap_info(-1, -5, usize::MAX, SK_COLOR_TYPE_RGBA_8888, SK_ALPHA_TYPE_UNKNOWN);
        assert_eq!(bad.width, 0);
        assert_eq!(bad.height, 0);
        #[cfg(target_pointer_width = "64")]
        assert_eq!(bad.stride, 0);
        assert!(!bad.alpha_valid);
    }

    #[test]
    fn webp_format_selection() {
        assert_eq!(select_webp_compress_format(true), NdkCompressFormat::WebpLossless);
        assert_eq!(select_webp_compress_format(false), NdkCompressFormat::WebpLossy);
    }

    #[test]
    fn decoder_data_space_state_machine() {
        let mut st = ImageGeneratorNdkState::new();
        assert_eq!(st.plan_data_space(false, NdkDataSpace::Unknown), DataSpaceAction::KeepCurrent);

        // Request color space -> SetRequested
        assert_eq!(st.plan_data_space(true, NdkDataSpace::Unknown), DataSpaceAction::SetRequested);
        st.commit_data_space_set();
        assert!(st.previously_set_data_space());

        // Null requested cs + Unknown default -> RecreateDecoder
        assert_eq!(st.plan_data_space(false, NdkDataSpace::Unknown), DataSpaceAction::RecreateDecoder);
        // Null requested cs + known default -> ResetToDefault
        assert_eq!(st.plan_data_space(false, NdkDataSpace::Srgb), DataSpaceAction::ResetToDefault);

        st.commit_data_space_reset();
        assert!(!st.previously_set_data_space());
        assert_eq!(st.plan_data_space(false, NdkDataSpace::Unknown), DataSpaceAction::KeepCurrent);
    }

    #[test]
    fn decoder_alpha_and_scaling_plans() {
        assert_eq!(initial_alpha_type_from_header(ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE), SK_ALPHA_TYPE_OPAQUE);
        assert_eq!(initial_alpha_type_from_header(ANDROID_BITMAP_FLAGS_ALPHA_PREMUL), SK_ALPHA_TYPE_PREMUL);

        assert_eq!(plan_alpha_action(SK_ALPHA_TYPE_UNKNOWN, SK_ALPHA_TYPE_OPAQUE), AlphaAction::Reject);
        assert_eq!(plan_alpha_action(SK_ALPHA_TYPE_OPAQUE, SK_ALPHA_TYPE_PREMUL), AlphaAction::Reject);
        assert_eq!(plan_alpha_action(SK_ALPHA_TYPE_OPAQUE, SK_ALPHA_TYPE_OPAQUE), AlphaAction::KeepDefault);
        assert_eq!(plan_alpha_action(SK_ALPHA_TYPE_UNPREMUL, SK_ALPHA_TYPE_PREMUL), AlphaAction::RequireUnpremultiplied);
        assert_eq!(plan_alpha_action(SK_ALPHA_TYPE_PREMUL, SK_ALPHA_TYPE_PREMUL), AlphaAction::KeepDefault);

        assert_eq!(plan_target_size(100, 80, 100, 80, "image/png"), TargetSizePlan::ExactMatch);
        assert_eq!(plan_target_size(100, 80, 50, 40, "image/png"), TargetSizePlan::Reject);
        assert_eq!(plan_target_size(100, 80, 50, 40, "image/jpeg"), TargetSizePlan::CheckJpegSampleSizes);
        assert_eq!(plan_target_size(100, 80, 50, 40, "image/webp"), TargetSizePlan::AllowWebpDownscale);
        assert_eq!(plan_target_size(100, 80, 120, 40, "image/webp"), TargetSizePlan::Reject);
        assert_eq!(plan_target_size(100, 80, 50, 90, "image/webp"), TargetSizePlan::Reject);

        assert!(is_decode_status_acceptable(NdkDecodeStatus::Success));
        assert!(is_decode_status_acceptable(NdkDecodeStatus::Incomplete));
        assert!(is_decode_status_acceptable(NdkDecodeStatus::Error));
        assert!(!is_decode_status_acceptable(NdkDecodeStatus::Other));
    }
}
