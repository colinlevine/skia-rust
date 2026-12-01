//! Safe Rust port of `src/gpu/ganesh/ops/SoftwarePathRenderer.cpp`.

use crate::types::{AaType, CanDrawPath, PaintCap};
use crate::{matrix_map_rect, scalar_fraction, scalar_to_fixed};
use skia_rs_geometry::{scalar_round_to_int, IRect, Matrix, Rect};

/// Largest `i32` exactly representable as `f32` (`kMaxInt = 2147483520`).
pub const K_MAX_INT: i32 = 2_147_483_520;

/// Matches `SoftwarePathRenderer::onCanDrawPath`.
#[inline]
pub const fn can_draw_path(
    style_applies: bool,
    has_proxy_provider: bool,
    aa_type: AaType,
) -> CanDrawPath {
    if !style_applies
        && has_proxy_provider
        && matches!(aa_type, AaType::Coverage | AaType::None)
    {
        CanDrawPath::AsBackup
    } else {
        CanDrawPath::No
    }
}

/// Matches `get_unclipped_shape_dev_bounds` in `SoftwarePathRenderer.cpp`.
pub fn get_unclipped_shape_dev_bounds(shape_bounds: Rect, matrix: &Matrix) -> Option<IRect> {
    if shape_bounds.is_empty() {
        return None;
    }
    let mut shape_dev_bounds = matrix_map_rect(matrix, shape_bounds);
    let max_rect = Rect::from_ltrb(
        i32::MIN as f32,
        i32::MIN as f32,
        K_MAX_INT as f32,
        K_MAX_INT as f32,
    );
    if !shape_dev_bounds.intersect(max_rect) {
        return None;
    }
    if scalar_round_to_int(shape_dev_bounds.width()) > K_MAX_INT
        || scalar_round_to_int(shape_dev_bounds.height()) > K_MAX_INT
    {
        return None;
    }
    Some(shape_dev_bounds.round_out())
}

/// Matches `SoftwarePathRenderer::GetShapeAndClipBounds`.
/// Returns `(intersects, unclipped_dev_shape_bounds, clipped_dev_shape_bounds)`.
pub fn get_shape_and_clip_bounds(
    shape_bounds: Rect,
    matrix: &Matrix,
    dev_clip_bounds: IRect,
) -> (bool, IRect, IRect) {
    let Some(unclipped) = get_unclipped_shape_dev_bounds(shape_bounds, matrix) else {
        return (false, IRect::EMPTY, IRect::EMPTY);
    };
    let mut clipped = IRect::EMPTY;
    if !clipped.intersect_pair(dev_clip_bounds, unclipped) {
        return (false, unclipped, IRect::EMPTY);
    }
    (true, unclipped, clipped)
}

/// Computes the up-to-4 surrounding rects for `SoftwarePathRenderer::DrawAroundInvPath`.
/// Returns `(rect_count, rects)` in exact order: top, left, right, bottom.
pub fn compute_inverse_fill_outer_rects(
    dev_clip_bounds: IRect,
    dev_path_bounds: IRect,
) -> (usize, [Rect; 4]) {
    let mut rects = [Rect::EMPTY; 4];
    let mut count = 0;

    if dev_clip_bounds.top < dev_path_bounds.top {
        rects[count] = Rect::from_ltrb(
            dev_clip_bounds.left as f32,
            dev_clip_bounds.top as f32,
            dev_clip_bounds.right as f32,
            dev_path_bounds.top as f32,
        );
        count += 1;
    }
    if dev_clip_bounds.left < dev_path_bounds.left {
        rects[count] = Rect::from_ltrb(
            dev_clip_bounds.left as f32,
            dev_path_bounds.top as f32,
            dev_path_bounds.left as f32,
            dev_path_bounds.bottom as f32,
        );
        count += 1;
    }
    if dev_clip_bounds.right > dev_path_bounds.right {
        rects[count] = Rect::from_ltrb(
            dev_path_bounds.right as f32,
            dev_path_bounds.top as f32,
            dev_clip_bounds.right as f32,
            dev_path_bounds.bottom as f32,
        );
        count += 1;
    }
    if dev_clip_bounds.bottom > dev_path_bounds.bottom {
        rects[count] = Rect::from_ltrb(
            dev_clip_bounds.left as f32,
            dev_path_bounds.bottom as f32,
            dev_clip_bounds.right as f32,
            dev_clip_bounds.bottom as f32,
        );
        count += 1;
    }

    (count, rects)
}

/// Mask draw geometry computed by `SoftwarePathRenderer::DrawToTargetWithShapeMask`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ShapeMaskDrawPlan {
    pub invert_matrix: Matrix,
    pub dst_rect: Rect,
    pub mask_matrix: Matrix,
    pub mask_subset: Rect,
}

/// Matches `SoftwarePathRenderer::DrawToTargetWithShapeMask` matrix and rect setup.
pub fn compute_shape_mask_draw_plan(
    view_matrix: &Matrix,
    device_space_rect_to_draw: IRect,
) -> Option<ShapeMaskDrawPlan> {
    let invert_matrix = view_matrix.invert()?;
    let dst_rect = Rect::from_ltrb(
        device_space_rect_to_draw.left as f32,
        device_space_rect_to_draw.top as f32,
        device_space_rect_to_draw.right as f32,
        device_space_rect_to_draw.bottom as f32,
    );
    let mut mask_matrix = Matrix::translate(
        -(device_space_rect_to_draw.left as f32),
        -(device_space_rect_to_draw.top as f32),
    );
    mask_matrix.pre_concat(view_matrix);
    let mask_subset = Rect::from_ltrb(
        0.0,
        0.0,
        device_space_rect_to_draw.width() as f32,
        device_space_rect_to_draw.height() as f32,
    );
    Some(ShapeMaskDrawPlan {
        invert_matrix,
        dst_rect,
        mask_matrix,
        mask_subset,
    })
}

/// Matches the cache eligibility and `boundsForMask` decision in `SoftwarePathRenderer::onDrawPath`.
/// Returns `(use_cache, bounds_for_mask)`.
#[allow(clippy::too_many_arguments)]
pub fn decide_mask_cache(
    allow_caching: bool,
    inverse_filled: bool,
    preserves_axis_alignment: bool,
    has_unstyled_key: bool,
    aa_type: AaType,
    unclipped_dev_shape_bounds: IRect,
    clipped_dev_shape_bounds: IRect,
    max_texture_size: i32,
) -> (bool, IRect) {
    let mut use_cache = allow_caching
        && !inverse_filled
        && preserves_axis_alignment
        && has_unstyled_key
        && matches!(aa_type, AaType::Coverage);

    let mut bounds_for_mask = clipped_dev_shape_bounds;
    if use_cache {
        let unclipped_w = unclipped_dev_shape_bounds.width();
        let unclipped_h = unclipped_dev_shape_bounds.height();
        let unclipped_area = (unclipped_w as i64) * (unclipped_h as i64);
        let clipped_area =
            (clipped_dev_shape_bounds.width() as i64) * (clipped_dev_shape_bounds.height() as i64);
        if unclipped_area > 2 * clipped_area
            || unclipped_w > max_texture_size
            || unclipped_h > max_texture_size
        {
            use_cache = false;
        } else {
            bounds_for_mask = unclipped_dev_shape_bounds;
        }
    }
    (use_cache, bounds_for_mask)
}

/// Builds the 7 header `u32` words for `SoftwarePathRenderer::onDrawPath` unique mask key.
pub fn build_sw_mask_key_header(
    bounds_for_mask: IRect,
    view_matrix: &Matrix,
    is_simple_hairline: bool,
    stroke_cap: PaintCap,
    android_framework: bool,
) -> [u32; 7] {
    let mat = view_matrix.mat;
    let sx = mat[0];
    let kx = mat[1];
    let tx = mat[2];
    let ky = mat[3];
    let sy = mat[4];
    let ty = mat[5];

    let (frac_x, frac_y) = if android_framework {
        (0i32, 0i32)
    } else {
        (
            scalar_to_fixed(scalar_fraction(tx)) & 0x0000_FF00,
            scalar_to_fixed(scalar_fraction(ty)) & 0x0000_FF00,
        )
    };
    let style_bits: u32 = if is_simple_hairline {
        ((stroke_cap as u32) << 1) | 1
    } else {
        0
    };
    let packed = (frac_x as u32) | ((frac_y >> 8) as u32) | (style_bits << 16);

    [
        bounds_for_mask.width() as u32,
        bounds_for_mask.height() as u32,
        sx.to_bits(),
        sy.to_bits(),
        kx.to_bits(),
        ky.to_bits(),
        packed,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_can_draw_path() {
        assert_eq!(can_draw_path(false, true, AaType::Coverage), CanDrawPath::AsBackup);
        assert_eq!(can_draw_path(false, true, AaType::None), CanDrawPath::AsBackup);
        assert_eq!(can_draw_path(false, true, AaType::Msaa), CanDrawPath::No);
        assert_eq!(can_draw_path(true, true, AaType::Coverage), CanDrawPath::No);
        assert_eq!(can_draw_path(false, false, AaType::Coverage), CanDrawPath::No);
    }

    #[test]
    fn test_inverse_outer_rects() {
        let clip = IRect::from_ltrb(0, 0, 100, 100);
        let path = IRect::from_ltrb(20, 30, 60, 70);
        let (cnt, rects) = compute_inverse_fill_outer_rects(clip, path);
        assert_eq!(cnt, 4);
        assert_eq!(rects[0], Rect::from_ltrb(0.0, 0.0, 100.0, 30.0));
        assert_eq!(rects[1], Rect::from_ltrb(0.0, 30.0, 20.0, 70.0));
        assert_eq!(rects[2], Rect::from_ltrb(60.0, 30.0, 100.0, 70.0));
        assert_eq!(rects[3], Rect::from_ltrb(0.0, 70.0, 100.0, 100.0));
    }

    #[test]
    fn test_decide_mask_cache_and_key() {
        let unclipped = IRect::from_ltrb(0, 0, 100, 100);
        let clipped = IRect::from_ltrb(0, 0, 80, 100);
        let (use_cache, b) = decide_mask_cache(
            true,
            false,
            true,
            true,
            AaType::Coverage,
            unclipped,
            clipped,
            4096,
        );
        assert!(use_cache);
        assert_eq!(b, unclipped);

        // < 50% visible => disables cache
        let small_clip = IRect::from_ltrb(0, 0, 10, 10);
        let (use_cache2, b2) = decide_mask_cache(
            true,
            false,
            true,
            true,
            AaType::Coverage,
            unclipped,
            small_clip,
            4096,
        );
        assert!(!use_cache2);
        assert_eq!(b2, small_clip);

        let m = Matrix::translate(10.5, 20.25);
        let hdr = build_sw_mask_key_header(unclipped, &m, true, PaintCap::Round, false);
        assert_eq!(hdr[0], 100);
        assert_eq!(hdr[1], 100);
        assert_eq!(hdr[2], 1.0_f32.to_bits());
        assert_eq!(hdr[3], 1.0_f32.to_bits());
        // fracX = 0.5 * 65536 = 0x8000, fracY = 0.25 * 65536 = 0x4000 => >> 8 = 0x40
        // styleBits = (1 << 1) | 1 = 3 => << 16 = 0x00030000
        assert_eq!(hdr[6], 0x0003_8040);
    }
}
