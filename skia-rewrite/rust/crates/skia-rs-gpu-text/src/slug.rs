#![forbid(unsafe_code)]

//! Port of `src/text/gpu/Slug.cpp` and `src/text/gpu/SlugImpl.cpp`.
//!
//! Validates Slug bounds/origin, computes position matrices, and checks
//! direct-mask draw compatibility (`SlugImpl::canDraw`).

use crate::vertex_filler;
use skia_rs_geometry::{Matrix, Point, Rect};

/// Computes `drawMatrix.preTranslate(drawOrigin.x, drawOrigin.y)`.
#[inline]
pub fn position_matrix(draw_matrix: &Matrix, draw_origin: Point) -> Matrix {
    let mut m = *draw_matrix;
    m.pre_translate(draw_origin.x, draw_origin.y);
    m
}

/// Mirrors `valid_bounds_and_origin` in `SlugImpl.cpp`.
///
/// Every Slug has finite, non-empty source bounds and a finite origin.
#[inline]
pub fn valid_bounds_and_origin(source_bounds: Rect, origin: Point) -> bool {
    source_bounds.is_finite() && !source_bounds.is_empty() && origin.is_finite()
}

/// Result of validating inputs to `SlugImpl::Make`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SlugMakeValidation {
    pub valid: bool,
    pub position_matrix: Matrix,
}

/// Mirrors the preconditions in `SlugImpl::Make`.
#[inline]
pub fn validate_make_slug(
    view_matrix: &Matrix,
    source_bounds: Rect,
    origin: Point,
) -> SlugMakeValidation {
    let pos_mat = position_matrix(view_matrix, origin);
    let valid = pos_mat.is_finite() && valid_bounds_and_origin(source_bounds, origin);
    SlugMakeValidation {
        valid,
        position_matrix: pos_mat,
    }
}

/// Mirrors `SlugImpl::canDraw(const SkMatrix& drawMatrix, bool supportBilerpAtlas)`.
#[inline]
pub fn can_draw(
    initial_position_matrix: &Matrix,
    draw_matrix: &Matrix,
    origin: Point,
    has_direct_mask_subruns: bool,
    support_bilerp_atlas: bool,
) -> bool {
    if support_bilerp_atlas || !has_direct_mask_subruns {
        return true;
    }
    let pos_mat = position_matrix(draw_matrix, origin);
    vertex_filler::can_use_direct(initial_position_matrix, &pos_mat).can_use_direct
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_bounds_and_origin_checks() {
        assert!(valid_bounds_and_origin(
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0),
            Point::new(1.0, 2.0)
        ));
        assert!(!valid_bounds_and_origin(
            Rect::make_empty(),
            Point::new(0.0, 0.0)
        ));
        assert!(!valid_bounds_and_origin(
            Rect::from_ltrb(0.0, 0.0, f32::INFINITY, 10.0),
            Point::new(0.0, 0.0)
        ));
        assert!(!valid_bounds_and_origin(
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0),
            Point::new(f32::NAN, 0.0)
        ));
    }

    #[test]
    fn can_draw_direct_and_bilerp_rules() {
        let origin = Point::new(5.0, 10.0);
        let init_draw = Matrix::identity();
        let init_pos = position_matrix(&init_draw, origin);

        // Integer translation -> direct allowed even without bilerp
        let int_shift = Matrix::translate(3.0, -4.0);
        assert!(can_draw(&init_pos, &int_shift, origin, true, false));

        // Fractional translation -> rejected without bilerp if direct subruns exist
        let frac_shift = Matrix::translate(3.5, 0.0);
        assert!(!can_draw(&init_pos, &frac_shift, origin, true, false));
        // Allowed if bilerp is supported or no direct subruns exist
        assert!(can_draw(&init_pos, &frac_shift, origin, true, true));
        assert!(can_draw(&init_pos, &frac_shift, origin, false, false));
    }
}
