#![forbid(unsafe_code)]

//! Algorithmic logic ported from `Device.cpp`, `Device_drawTexture.cpp`, and `GrCanvas.cpp`.

use crate::{rect_make_outset, scalar_round_to_scalar};
use skia_rs_geometry::{Matrix, Rect, SK_SCALAR_NEARLY_ZERO};

/// Matches `Device::DeviceFlags`.
pub const DEVICE_FLAG_NONE: u32 = 0;
pub const DEVICE_FLAG_NEED_CLEAR: u32 = 1 << 0;
pub const DEVICE_FLAG_IS_OPAQUE: u32 = 1 << 1;

/// Matches `SkAlphaType`: `kOpaque = 1`, `kPremul = 2`.
pub const ALPHA_TYPE_OPAQUE: i32 = 1;
pub const ALPHA_TYPE_PREMUL: i32 = 2;

/// Matches `Device_drawTexture.cpp` `kColorBleedTolerance`.
pub const COLOR_BLEED_TOLERANCE: f32 = 0.001;

/// Matches `GrTextureEffect::kLinearInset` (`0.5f`).
pub const TEXTURE_LINEAR_INSET: f32 = 0.5;

/// Matches `Device::CheckAlphaTypeAndGetFlags`.
pub fn check_alpha_type_and_get_flags(alpha_type: i32, init_clear: bool) -> Option<u32> {
    let mut flags = DEVICE_FLAG_NONE;
    match alpha_type {
        ALPHA_TYPE_PREMUL => {}
        ALPHA_TYPE_OPAQUE => flags |= DEVICE_FLAG_IS_OPAQUE,
        _ => return None,
    }
    if init_clear {
        flags |= DEVICE_FLAG_NEED_CLEAR;
    }
    Some(flags)
}

/// Matches `Device.cpp` `force_aa_clip`.
#[inline]
pub const fn force_aa_clip(num_samples: i32, always_antialias: bool) -> bool {
    num_samples > 1 || always_antialias
}

/// Matches `Device::drawPoints` hairline vertex path check.
#[inline]
pub fn is_hairline_points_draw(
    stroke_width: f32,
    has_scales: bool,
    scale_min: f32,
    scale_max: f32,
    is_lines_or_polygon: bool,
    avoid_line_draws: bool,
) -> bool {
    let width_ok = stroke_width == 0.0
        || (stroke_width == 1.0
            && has_scales
            && (scale_min - 1.0).abs() <= SK_SCALAR_NEARLY_ZERO
            && (scale_max - 1.0).abs() <= SK_SCALAR_NEARLY_ZERO);
    width_ok && !(is_lines_or_polygon && avoid_line_draws)
}

/// Matches `Device::drawViewLattice` RGB stripping condition.
#[inline]
pub const fn should_strip_lattice_paint_rgb(is_alpha_only: bool, paint_color: u32) -> bool {
    !is_alpha_only && (paint_color & 0x00FF_FFFF) != 0x00FF_FFFF
}

/// Matches `Device_drawTexture.cpp` `has_aligned_samples`.
#[inline]
pub fn has_aligned_samples(src_rect: Rect, transformed_rect: Rect) -> bool {
    (scalar_round_to_scalar(transformed_rect.left) - transformed_rect.left).abs()
        < COLOR_BLEED_TOLERANCE
        && (scalar_round_to_scalar(transformed_rect.top) - transformed_rect.top).abs()
            < COLOR_BLEED_TOLERANCE
        && (transformed_rect.width() - src_rect.width()).abs() < COLOR_BLEED_TOLERANCE
        && (transformed_rect.height() - src_rect.height()).abs() < COLOR_BLEED_TOLERANCE
}

/// Matches `Device_drawTexture.cpp` `may_color_bleed`.
pub fn may_color_bleed(
    src_rect: Rect,
    transformed_rect: Rect,
    m: &Matrix,
    num_samples: i32,
) -> bool {
    let inset = if num_samples > 1 { 1.0 } else { 0.5 };
    let inner_src_rect = src_rect.make_inset(inset, inset);
    let inner_transformed_rect = match m.map_rect_non_perspective(inner_src_rect) {
        Some((r, _)) => r,
        None => return true,
    };

    let outer_transformed_rect =
        transformed_rect.make_inset(COLOR_BLEED_TOLERANCE, COLOR_BLEED_TOLERANCE);
    let inner_expanded = rect_make_outset(
        inner_transformed_rect,
        COLOR_BLEED_TOLERANCE,
        COLOR_BLEED_TOLERANCE,
    );
    let outer_i = outer_transformed_rect.round();
    let inner_i = inner_expanded.round();
    inner_i != outer_i
}

/// Matches `Device_drawTexture.cpp` `can_ignore_linear_filtering_subset`.
pub fn can_ignore_linear_filtering_subset(
    src_subset: Rect,
    src_rect_to_device_space: &Matrix,
    num_samples: i32,
) -> bool {
    if src_rect_to_device_space.rect_stays_rect() {
        if let Some((transformed_rect, _)) =
            src_rect_to_device_space.map_rect_non_perspective(src_subset)
        {
            if has_aligned_samples(src_subset, transformed_rect)
                || !may_color_bleed(
                    src_subset,
                    transformed_rect,
                    src_rect_to_device_space,
                    num_samples,
                )
            {
                return true;
            }
        }
    }
    false
}

/// Matches `Device_drawTexture.cpp` `can_use_draw_texture`.
#[inline]
pub const fn can_use_draw_texture(
    has_color_filter: bool,
    has_shader: bool,
    has_mask_filter: bool,
    has_image_filter: bool,
    has_blender: bool,
    is_aniso: bool,
    use_cubic: bool,
    has_mipmap: bool,
) -> bool {
    !has_color_filter
        && !has_shader
        && !has_mask_filter
        && !has_image_filter
        && !has_blender
        && !is_aniso
        && !use_cubic
        && !has_mipmap
}

/// Matches `Device_drawTexture.cpp` `texture_color` for non-alpha-only textures.
#[inline]
pub fn texture_color_non_alpha(paint_alpha: f32, entry_alpha: f32) -> [f32; 4] {
    let a = (paint_alpha * entry_alpha).clamp(0.0, 1.0);
    [a, a, a, a]
}

/// Matches `Device_drawTexture.cpp` `draw_texture` approx-proxy strict constraint promotion.
#[inline]
pub fn promote_to_strict_constraint(
    already_strict: bool,
    proxy_is_functionally_exact: bool,
    proxy_bounds: Rect,
    src_rect: Rect,
) -> bool {
    if already_strict {
        return true;
    }
    if !proxy_is_functionally_exact {
        let safe_bounds = proxy_bounds.make_inset(TEXTURE_LINEAR_INSET, TEXTURE_LINEAR_INSET);
        if !safe_bounds.contains_rect(src_rect) {
            return true;
        }
    }
    false
}

/// Matches `Device::drawCoverageMask` matrix setup.
/// Returns `(textureMaskSpace, maskToLocal)` or `None` if either matrix is singular.
pub fn compute_coverage_mask_matrices(
    local_to_device: &Matrix,
    mask_to_device: &Matrix,
    subset_left: i32,
    subset_top: i32,
) -> Option<(Matrix, Matrix)> {
    let device_to_local = local_to_device.invert()?;
    let device_to_mask = mask_to_device.invert()?;

    let mut texture_mask_space = *local_to_device;
    texture_mask_space.post_concat(&device_to_mask);
    texture_mask_space.post_translate(subset_left as f32, subset_top as f32);

    let mut mask_to_local = Matrix::identity();
    mask_to_local.set_concat(&device_to_local, mask_to_device);

    Some((texture_mask_space, mask_to_local))
}

/// Matches `Device::drawBlurredRRect` & `GrBlurUtils.cpp` `direct_filter_mask` 3-sigma src outset.
#[inline]
pub fn compute_direct_blur_src_outset(
    xformed_sigma: f32,
    scale_x: f32,
    scale_y: f32,
) -> (f32, f32) {
    let three_sigma = 3.0 * xformed_sigma;
    (three_sigma / scale_x.abs(), three_sigma / scale_y.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_alpha_type_and_flags() {
        assert_eq!(check_alpha_type_and_get_flags(ALPHA_TYPE_PREMUL, false), Some(0));
        assert_eq!(
            check_alpha_type_and_get_flags(ALPHA_TYPE_OPAQUE, true),
            Some(DEVICE_FLAG_IS_OPAQUE | DEVICE_FLAG_NEED_CLEAR)
        );
        assert_eq!(check_alpha_type_and_get_flags(0, false), None);
        assert_eq!(check_alpha_type_and_get_flags(3, false), None);
    }

    #[test]
    fn test_color_bleed_and_subset_ignore() {
        let src = Rect {
            left: 10.0,
            top: 10.0,
            right: 50.0,
            bottom: 50.0,
        };
        let id = Matrix::identity();
        assert!(can_ignore_linear_filtering_subset(src, &id, 1));

        let mut rot = Matrix::identity();
        rot.set_rotate(45.0);
        assert!(!can_ignore_linear_filtering_subset(src, &rot, 1));
    }

    #[test]
    fn test_promote_to_strict_constraint() {
        let proxy_bounds = Rect {
            left: 0.0,
            top: 0.0,
            right: 100.0,
            bottom: 100.0,
        };
        let interior = Rect {
            left: 1.0,
            top: 1.0,
            right: 99.0,
            bottom: 99.0,
        };
        let edge = Rect {
            left: 0.0,
            top: 0.0,
            right: 100.0,
            bottom: 100.0,
        };
        assert!(!promote_to_strict_constraint(false, false, proxy_bounds, interior));
        assert!(promote_to_strict_constraint(false, false, proxy_bounds, edge));
        assert!(!promote_to_strict_constraint(false, true, proxy_bounds, edge));
    }

    #[test]
    fn test_coverage_mask_matrices() {
        let ltd = Matrix::translate(10.0, 20.0);
        let mtd = Matrix::translate(5.0, 5.0);
        let (tex_m, mask_to_local) = compute_coverage_mask_matrices(&ltd, &mtd, 3, 4).unwrap();
        // texture_mask_space = Translate(3, 4) * Translate(-5, -5) * Translate(10, 20) = Translate(8, 19)
        assert_eq!(tex_m.mat[2], 8.0);
        assert_eq!(tex_m.mat[5], 19.0);
        // mask_to_local = Translate(-10, -20) * Translate(5, 5) = Translate(-5, -15)
        assert_eq!(mask_to_local.mat[2], -5.0);
        assert_eq!(mask_to_local.mat[5], -15.0);
    }
}
