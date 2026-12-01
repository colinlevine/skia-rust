//! Safe Rust port of `src/gpu/ganesh/ops/AALinearizingConvexPathRenderer.cpp`.

use crate::types::{AaType, CanDrawPath, PaintJoin, StrokeStyle};
use crate::{matrix_map_point, matrix_map_rect};
use skia_rs_geometry::{Matrix, Point, Rect};

/// Matches `DEFAULT_BUFFER_SIZE` in `AALinearizingConvexPathRenderer.cpp`.
pub const DEFAULT_BUFFER_SIZE: usize = 100;

/// Matches `kMaxStrokeWidth = 20.0` in `AALinearizingConvexPathRenderer.cpp`.
pub const MAX_STROKE_WIDTH: f32 = 20.0_f32;

/// Matches `AALinearizingConvexPathRenderer::onCanDrawPath`.
#[allow(clippy::too_many_arguments)]
pub fn can_draw_path(
    aa_type: AaType,
    known_to_be_convex: bool,
    has_path_effect: bool,
    inverse_filled: bool,
    shape_bounds: Rect,
    stroke_style: StrokeStyle,
    stroke_width_raw: f32,
    join: PaintJoin,
    is_rect: bool,
    known_to_be_closed: bool,
    view_matrix: &Matrix,
) -> CanDrawPath {
    if !matches!(aa_type, AaType::Coverage) {
        return CanDrawPath::No;
    }
    if !known_to_be_convex {
        return CanDrawPath::No;
    }
    if has_path_effect {
        return CanDrawPath::No;
    }
    if inverse_filled {
        return CanDrawPath::No;
    }
    if shape_bounds.width() <= 0.0 && shape_bounds.height() <= 0.0 {
        return CanDrawPath::No;
    }

    if matches!(stroke_style, StrokeStyle::Stroke | StrokeStyle::StrokeAndFill) {
        if !view_matrix.is_similarity(skia_rs_geometry::SK_SCALAR_NEARLY_ZERO) {
            return CanDrawPath::No;
        }
        let stroke_width = view_matrix.get_max_scale() * stroke_width_raw;
        if stroke_width < 1.0_f32 && matches!(stroke_style, StrokeStyle::Stroke) {
            return CanDrawPath::No;
        }
        if (stroke_width > MAX_STROKE_WIDTH && !is_rect)
            || !known_to_be_closed
            || matches!(join, PaintJoin::Round)
        {
            return CanDrawPath::No;
        }
        return CanDrawPath::Yes;
    }

    if !matches!(stroke_style, StrokeStyle::Fill) {
        return CanDrawPath::No;
    }
    if view_matrix.has_perspective() {
        return CanDrawPath::No;
    }
    CanDrawPath::Yes
}

/// Computes the device-space outset bounds for `AAFlatteningConvexPathOp` constructor.
pub fn compute_dev_bounds(
    path_bounds: Rect,
    view_matrix: &Matrix,
    stroke_width: f32,
    join: PaintJoin,
    miter_limit: f32,
) -> Rect {
    let effective_stroke_width = view_matrix.get_max_scale() * stroke_width;
    let mut dev_outset = skia_rs_geometry::cpp_max_f32(0.0_f32, 0.5_f32 * effective_stroke_width)
        + 0.5_f32;
    if matches!(join, PaintJoin::Miter) {
        dev_outset *= skia_rs_geometry::cpp_max_f32(miter_limit, 1.0_f32);
    }
    dev_outset += 1.0_f32;
    let mapped = matrix_map_rect(view_matrix, path_bounds);
    mapped.make_inset(-dev_outset, -dev_outset)
}

/// Extracts local coordinates (if requested) and offset indices matching `extract_verts` in
/// `AALinearizingConvexPathRenderer.cpp`.
pub fn extract_local_coords_and_indices(
    points: &[Point],
    src_indices: &[i32],
    local_coords_matrix: Option<&Matrix>,
    first_index: u16,
    out_local_coords: &mut [Point],
    out_indices: &mut [u16],
) {
    if let Some(lcm) = local_coords_matrix {
        for (dst, &pt) in out_local_coords.iter_mut().zip(points.iter()) {
            *dst = matrix_map_point(lcm, pt);
        }
    }
    for (dst, &idx) in out_indices.iter_mut().zip(src_indices.iter()) {
        *dst = (idx as u16).wrapping_add(first_index);
    }
}

/// Computes next buffer capacity growth matching `AAFlatteningConvexPathOp::onPrepareDraws`.
/// Returns `None` if `new_cap * elem_size > i32::MAX`.
pub fn grow_buffer_capacity(
    current_count: i64,
    additional: i64,
    current_max: i64,
    elem_size: usize,
) -> Option<i64> {
    if current_count + additional <= current_max {
        return Some(current_max);
    }
    let new_max = (current_count + additional).max(current_max * 2);
    if new_max.saturating_mul(elem_size as i64) > i32::MAX as i64 {
        return None;
    }
    Some(new_max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_can_draw_path_fill_and_stroke() {
        let b = Rect::from_ltrb(0.0, 0.0, 20.0, 20.0);
        assert_eq!(
            can_draw_path(
                AaType::Coverage,
                true,
                false,
                false,
                b,
                StrokeStyle::Fill,
                -1.0,
                PaintJoin::Miter,
                true,
                true,
                &Matrix::identity()
            ),
            CanDrawPath::Yes
        );
        // Round join rejected for strokes
        assert_eq!(
            can_draw_path(
                AaType::Coverage,
                true,
                false,
                false,
                b,
                StrokeStyle::Stroke,
                4.0,
                PaintJoin::Round,
                false,
                true,
                &Matrix::identity()
            ),
            CanDrawPath::No
        );
        // Thick stroke allowed for rect, rejected for non-rect
        assert_eq!(
            can_draw_path(
                AaType::Coverage,
                true,
                false,
                false,
                b,
                StrokeStyle::Stroke,
                30.0,
                PaintJoin::Miter,
                true,
                true,
                &Matrix::identity()
            ),
            CanDrawPath::Yes
        );
        assert_eq!(
            can_draw_path(
                AaType::Coverage,
                true,
                false,
                false,
                b,
                StrokeStyle::Stroke,
                30.0,
                PaintJoin::Miter,
                false,
                true,
                &Matrix::identity()
            ),
            CanDrawPath::No
        );
    }

    #[test]
    fn test_compute_dev_bounds() {
        let b = Rect::from_ltrb(10.0, 20.0, 30.0, 40.0);
        // Fill: stroke_width = -1.0, miter = 4.0 => dev_outset = 0.5 * 4.0 + 1.0 = 3.0
        let dev = compute_dev_bounds(b, &Matrix::identity(), -1.0, PaintJoin::Miter, 4.0);
        assert_eq!(dev, Rect::from_ltrb(7.0, 17.0, 33.0, 43.0));
        // Stroke width 4.0, bevel join => dev_outset = 2.0 + 0.5 + 1.0 = 3.5
        let dev_bevel = compute_dev_bounds(b, &Matrix::identity(), 4.0, PaintJoin::Bevel, 4.0);
        assert_eq!(dev_bevel, Rect::from_ltrb(6.5, 16.5, 33.5, 43.5));
    }
}
