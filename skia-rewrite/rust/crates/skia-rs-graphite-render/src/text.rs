//! Pure safe Rust ports of Graphite's text RenderSteps:
//! - `BitmapTextRenderStep.cpp`
//! - `SDFTextRenderStep.cpp`
//! - `SDFTextLCDRenderStep.cpp`

use crate::types::{step_flags, MaskFormat, PixelGeometry, RenderStepId};

/// `SK_DistanceFieldInset` from `src/core/SkDistanceFieldGen.h`.
pub const DISTANCE_FIELD_INSET: f32 = 2.0_f32;

/// `kLCDOffsetLimit = 3.f * (SK_DistanceFieldInset - 0.5f)` from `SDFTextLCDRenderStep.cpp`.
pub const LCD_OFFSET_LIMIT: f32 = 3.0_f32 * (DISTANCE_FIELD_INSET - 0.5_f32);

/// Maps `skgpu::MaskFormat` to `RenderStepID` for `BitmapTextRenderStep`.
#[inline]
pub const fn bitmap_text_variant_id(variant: MaskFormat) -> RenderStepId {
    match variant {
        MaskFormat::A8 => RenderStepId::BitmapTextMask,
        MaskFormat::A565 => RenderStepId::BitmapTextLCD,
        MaskFormat::ARGB => RenderStepId::BitmapTextColor,
    }
}

/// Exact port of `BitmapTextRenderStep::Flags(skgpu::MaskFormat)`.
#[inline]
pub const fn bitmap_text_flags(variant: MaskFormat) -> u32 {
    match variant {
        MaskFormat::A8 => {
            step_flags::PERFORMS_SHADING | step_flags::HAS_TEXTURES | step_flags::EMITS_COVERAGE
        }
        MaskFormat::A565 => {
            step_flags::PERFORMS_SHADING
                | step_flags::HAS_TEXTURES
                | step_flags::EMITS_COVERAGE
                | step_flags::LCD_COVERAGE
        }
        MaskFormat::ARGB => {
            step_flags::PERFORMS_SHADING
                | step_flags::HAS_TEXTURES
                | step_flags::EMITS_PRIMITIVE_COLOR
        }
    }
}

/// Computes `atlasDimensionsInverse = {1.f / w, 1.f / h}` for text atlas uniform upload.
#[inline]
pub fn text_atlas_dimensions_inv(width: i32, height: i32) -> [f32; 2] {
    [1.0_f32 / (width as f32), 1.0_f32 / (height as f32)]
}

/// Returns the 4 texture proxy slot indices to bind for a text atlas with `num_proxies` active pages.
/// Pages `[0..min(num_proxies, 4)]` bind themselves; remaining slots fall back to proxy `0`.
#[inline]
pub fn text_atlas_proxy_slots(num_proxies: u32) -> [u32; 4] {
    let mut slots = [0u32; 4];
    let active = (num_proxies as usize).min(4);
    for (i, slot) in slots.iter_mut().enumerate().take(active) {
        *slot = i as u32;
    }
    slots
}

/// Computes `gammaParams` uniform (`half2`) for `SDFTextRenderStep`.
#[inline]
pub fn sdf_text_gamma_params(gamma_adjustment: f32, use_gamma_correct: bool) -> [f32; 2] {
    [
        gamma_adjustment,
        if use_gamma_correct { 1.0_f32 } else { 0.0_f32 },
    ]
}

/// Computes `pixelGeometryDelta` uniform (`half2`) for `SDFTextLCDRenderStep`.
pub fn sdf_text_lcd_pixel_geometry_delta(
    pixel_geom: PixelGeometry,
    atlas_width: i32,
    atlas_height: i32,
    max_lcd_offset: f32,
    sdf_text_enabled: bool,
) -> [f32; 2] {
    let mut delta = [0.0_f32, 0.0_f32];
    if sdf_text_enabled && max_lcd_offset < LCD_OFFSET_LIMIT {
        if pixel_geom.is_h() {
            delta = [1.0_f32 / ((3 * atlas_width) as f32), 0.0_f32];
        } else if pixel_geom.is_v() {
            delta = [0.0_f32, 1.0_f32 / ((3 * atlas_height) as f32)];
        }
        if pixel_geom.is_bgr() {
            delta = [-delta[0], -delta[1]];
        }
    }
    delta
}

/// Computes `gammaParams` uniform (`half4`) for `SDFTextLCDRenderStep`.
#[inline]
pub fn sdf_text_lcd_gamma_params(
    red_adj: f32,
    green_adj: f32,
    blue_adj: f32,
    use_gamma_correct: bool,
) -> [f32; 4] {
    [
        red_adj,
        green_adj,
        blue_adj,
        if use_gamma_correct { 1.0_f32 } else { 0.0_f32 },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_text_variants_and_flags() {
        assert_eq!(bitmap_text_variant_id(MaskFormat::A8), RenderStepId::BitmapTextMask);
        assert_eq!(bitmap_text_variant_id(MaskFormat::A565), RenderStepId::BitmapTextLCD);
        assert_eq!(bitmap_text_variant_id(MaskFormat::ARGB), RenderStepId::BitmapTextColor);

        assert_eq!(
            bitmap_text_flags(MaskFormat::A565) & step_flags::LCD_COVERAGE,
            step_flags::LCD_COVERAGE
        );
        assert_eq!(
            bitmap_text_flags(MaskFormat::ARGB) & step_flags::EMITS_PRIMITIVE_COLOR,
            step_flags::EMITS_PRIMITIVE_COLOR
        );
        assert_eq!(text_atlas_proxy_slots(2), [0, 1, 0, 0]);
        assert_eq!(text_atlas_proxy_slots(4), [0, 1, 2, 3]);
    }

    #[test]
    fn sdf_text_lcd_delta_calculations() {
        assert_eq!(LCD_OFFSET_LIMIT, 4.5);
        assert_eq!(
            sdf_text_lcd_pixel_geometry_delta(PixelGeometry::RgbH, 512, 256, 1.0, true),
            [1.0 / 1536.0, 0.0]
        );
        assert_eq!(
            sdf_text_lcd_pixel_geometry_delta(PixelGeometry::BgrV, 512, 256, 1.0, true),
            [0.0, -1.0 / 768.0]
        );
        // Exceeding LCD_OFFSET_LIMIT zeros out the delta
        assert_eq!(
            sdf_text_lcd_pixel_geometry_delta(PixelGeometry::RgbH, 512, 256, 5.0, true),
            [0.0, 0.0]
        );
    }
}
