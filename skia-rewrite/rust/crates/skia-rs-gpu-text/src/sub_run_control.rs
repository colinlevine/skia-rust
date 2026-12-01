#![forbid(unsafe_code)]

//! Port of `src/text/gpu/SubRunControl.cpp`.
//!
//! Decides whether a glyph run should use Direct masks, Scaled Distance Field
//! Text (SDFT), Paths, or Transformed masks, and computes canonical SDF font
//! parameters and reusable scale ranges.

use crate::PaintStyle;
use skia_rs_geometry::{scalar_nearly_equal, Matrix, SK_SCALAR_NEARLY_ZERO};

/// Matches `SkGlyphDigest::kSkSideTooBigForAtlas`.
pub const SK_SIDE_TOO_BIG_FOR_ATLAS: f32 = 256.0;

/// SDF font size tier limits matching `SubRunControl.cpp`.
pub const SMALL_DF_FONT_LIMIT: f32 = 32.0;
pub const MEDIUM_DF_FONT_LIMIT: f32 = 72.0;
pub const LARGE_DF_FONT_LIMIT: f32 = 162.0;
pub const EXTRA_LARGE_DF_FONT_LIMIT: f32 = 256.0;

/// Mirrors `sktext::gpu::SDFTMatrixRange`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SdftMatrixRange {
    pub min: f32,
    pub max: f32,
}

impl SdftMatrixRange {
    #[inline]
    pub const fn new(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    /// Mirrors `SDFTMatrixRange::matrixInRange(const SkMatrix&)`.
    #[inline]
    pub fn matrix_in_range(self, matrix: &Matrix) -> bool {
        let max_scale = matrix.get_max_scale();
        self.min < max_scale && max_scale <= self.max
    }

    /// Mirrors `SDFTMatrixRange::isValid()`.
    #[inline]
    pub fn is_valid(self) -> bool {
        self.min.is_finite() && self.max.is_finite() && 0.0 <= self.min && 0.0 <= self.max
    }

    /// Validates a deserialized `(min, max)` pair, returning `(valid, range)`.
    #[inline]
    pub fn from_scalars(min: f32, max: f32) -> (bool, Self) {
        let range = Self { min, max };
        if range.is_valid() {
            (true, range)
        } else {
            (false, Self { min: 0.0, max: 0.0 })
        }
    }
}

/// Output of `SubRunControl::getSDFFont`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SdfFontSpec {
    pub df_mask_size: f32,
    pub strike_to_source_scale: f32,
    pub matrix_range: SdftMatrixRange,
}

/// Parameters held by `sktext::gpu::SubRunControl`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SubRunControlParams {
    pub min_distance_field_font_size: f32,
    pub max_distance_field_font_size: f32,
    pub able_to_use_sdft: bool,
    pub able_to_use_perspective_sdft: bool,
    pub force_path_aa: bool,
    pub use_bilerp: bool,
}

/// Mirrors `SubRunControl::MinSDFTRange`.
#[inline]
pub const fn min_sdft_range(use_sdft_for_small_text: bool, min: f32) -> f32 {
    if !use_sdft_for_small_text {
        LARGE_DF_FONT_LIMIT
    } else {
        min
    }
}

impl SubRunControlParams {
    /// Mirrors `SubRunControl::SubRunControl(...)`.
    pub fn new(
        able_to_use_sdft: bool,
        use_sdft_for_small_text: bool,
        able_to_use_perspective_sdft: bool,
        min: f32,
        max: f32,
        force_path_aa: bool,
        use_bilerp: bool,
    ) -> Option<Self> {
        if !(0.0 < min && min <= max) {
            return None;
        }
        Some(Self {
            min_distance_field_font_size: min_sdft_range(use_sdft_for_small_text, min),
            max_distance_field_font_size: max,
            able_to_use_sdft,
            able_to_use_perspective_sdft,
            force_path_aa,
            use_bilerp,
        })
    }

    /// Mirrors `SubRunControl::isSDFT`.
    #[inline]
    pub fn is_sdft(
        &self,
        approximate_device_text_size: f32,
        paint_style: u8,
        stroke_width: f32,
        has_mask_filter: bool,
        matrix_has_perspective: bool,
    ) -> bool {
        let wide_stroke = paint_style == PaintStyle::Stroke as u8 && stroke_width > 0.0;
        self.able_to_use_sdft
            && !has_mask_filter
            && (paint_style == PaintStyle::Fill as u8 || wide_stroke)
            && 0.0 < approximate_device_text_size
            && (self.able_to_use_perspective_sdft || !matrix_has_perspective)
            && (self.min_distance_field_font_size <= approximate_device_text_size
                || matrix_has_perspective)
            && approximate_device_text_size <= self.max_distance_field_font_size
    }

    /// Mirrors `SubRunControl::isDirect`.
    #[inline]
    pub fn is_direct(
        &self,
        approximate_device_text_size: f32,
        paint_style: u8,
        stroke_width: f32,
        has_mask_filter: bool,
        matrix_has_perspective: bool,
        sdf_text_disabled: bool,
    ) -> bool {
        let is_sdft = if sdf_text_disabled {
            false
        } else {
            self.is_sdft(
                approximate_device_text_size,
                paint_style,
                stroke_width,
                has_mask_filter,
                matrix_has_perspective,
            )
        };
        let max_atlas_dimension = if self.use_bilerp {
            SK_SIDE_TOO_BIG_FOR_ATLAS - 2.0
        } else {
            SK_SIDE_TOO_BIG_FOR_ATLAS
        };
        !is_sdft
            && !matrix_has_perspective
            && 0.0 < approximate_device_text_size
            && approximate_device_text_size < max_atlas_dimension
    }

    /// Mirrors the SDF font tier & scale range calculation in `SubRunControl::getSDFFont`.
    #[inline]
    pub fn compute_sdf_font_spec(
        &self,
        text_size: f32,
        approximate_transformed_text_size: f32,
        is_mac: bool,
    ) -> SdfFontSpec {
        let scaled_text_size = if approximate_transformed_text_size <= 0.0
            || scalar_nearly_equal(
                text_size,
                approximate_transformed_text_size,
                SK_SCALAR_NEARLY_ZERO,
            ) {
            text_size
        } else {
            approximate_transformed_text_size
        };

        let (floor, ceil, df_mask_size) = if scaled_text_size <= SMALL_DF_FONT_LIMIT {
            (
                self.min_distance_field_font_size,
                SMALL_DF_FONT_LIMIT,
                SMALL_DF_FONT_LIMIT,
            )
        } else if scaled_text_size <= MEDIUM_DF_FONT_LIMIT {
            (
                SMALL_DF_FONT_LIMIT,
                MEDIUM_DF_FONT_LIMIT,
                MEDIUM_DF_FONT_LIMIT,
            )
        } else if is_mac && scaled_text_size <= LARGE_DF_FONT_LIMIT {
            (
                MEDIUM_DF_FONT_LIMIT,
                LARGE_DF_FONT_LIMIT,
                LARGE_DF_FONT_LIMIT,
            )
        } else if is_mac {
            (
                LARGE_DF_FONT_LIMIT,
                self.max_distance_field_font_size,
                EXTRA_LARGE_DF_FONT_LIMIT,
            )
        } else {
            (
                MEDIUM_DF_FONT_LIMIT,
                self.max_distance_field_font_size,
                LARGE_DF_FONT_LIMIT,
            )
        };

        let min_matrix_scale = floor / text_size;
        let max_matrix_scale = ceil / text_size;
        SdfFontSpec {
            df_mask_size,
            strike_to_source_scale: text_size / df_mask_size,
            matrix_range: SdftMatrixRange::new(min_matrix_scale, max_matrix_scale),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdft_and_direct_decisions() {
        let ctrl = SubRunControlParams::new(true, true, true, 18.0, 324.0, false, false).unwrap();
        // Size 12 -> direct, not SDFT
        assert!(!ctrl.is_sdft(12.0, PaintStyle::Fill as u8, 0.0, false, false));
        assert!(ctrl.is_direct(12.0, PaintStyle::Fill as u8, 0.0, false, false, false));

        // Size 24 -> SDFT, not direct
        assert!(ctrl.is_sdft(24.0, PaintStyle::Fill as u8, 0.0, false, false));
        assert!(!ctrl.is_direct(24.0, PaintStyle::Fill as u8, 0.0, false, false, false));

        // Mask filter disables SDFT -> falls back to direct
        assert!(!ctrl.is_sdft(24.0, PaintStyle::Fill as u8, 0.0, true, false));
        assert!(ctrl.is_direct(24.0, PaintStyle::Fill as u8, 0.0, true, false, false));

        // Perspective enables SDFT even below min size
        assert!(ctrl.is_sdft(10.0, PaintStyle::Fill as u8, 0.0, false, true));
        assert!(!ctrl.is_direct(10.0, PaintStyle::Fill as u8, 0.0, false, true, false));

        // Hairline stroke (stroke width == 0) is not SDFT
        assert!(!ctrl.is_sdft(24.0, PaintStyle::Stroke as u8, 0.0, false, false));
        // Wide stroke IS SDFT
        assert!(ctrl.is_sdft(24.0, PaintStyle::Stroke as u8, 2.0, false, false));

        // Bilerp reduces max direct size from 256 to 254
        let bilerp_ctrl =
            SubRunControlParams::new(false, false, false, 18.0, 324.0, false, true).unwrap();
        assert!(bilerp_ctrl.is_direct(253.0, PaintStyle::Fill as u8, 0.0, false, false, false));
        assert!(!bilerp_ctrl.is_direct(254.0, PaintStyle::Fill as u8, 0.0, false, false, false));
    }

    #[test]
    fn sdf_font_tiers() {
        let ctrl = SubRunControlParams::new(true, true, true, 18.0, 324.0, false, false).unwrap();
        let small = ctrl.compute_sdf_font_spec(16.0, 20.0, false);
        assert_eq!(small.df_mask_size, 32.0);
        assert_eq!(small.strike_to_source_scale, 0.5);
        assert_eq!(small.matrix_range, SdftMatrixRange::new(18.0 / 16.0, 2.0));

        let med = ctrl.compute_sdf_font_spec(20.0, 60.0, false);
        assert_eq!(med.df_mask_size, 72.0);

        let large = ctrl.compute_sdf_font_spec(20.0, 200.0, false);
        assert_eq!(large.df_mask_size, 162.0);

        let mac_xl = ctrl.compute_sdf_font_spec(20.0, 200.0, true);
        assert_eq!(mac_xl.df_mask_size, 256.0);
    }

    #[test]
    fn matrix_range_validation() {
        let r = SdftMatrixRange::new(0.5, 2.0);
        assert!(r.is_valid());
        let mut m = Matrix::identity();
        m.set_scale(1.0, 1.0);
        assert!(r.matrix_in_range(&m));
        m.set_scale(0.5, 0.5);
        assert!(!r.matrix_in_range(&m)); // strict < min
        m.set_scale(2.0, 2.0);
        assert!(r.matrix_in_range(&m)); // <= max

        assert!(!SdftMatrixRange::new(-1.0, 2.0).is_valid());
        assert!(!SdftMatrixRange::new(0.0, f32::NAN).is_valid());
        assert!(!SdftMatrixRange::new(0.0, f32::INFINITY).is_valid());
        // Valid range with min > max (perspective text below min SDFT size)
        assert!(SdftMatrixRange::new(2.0, 1.0).is_valid());
    }
}
