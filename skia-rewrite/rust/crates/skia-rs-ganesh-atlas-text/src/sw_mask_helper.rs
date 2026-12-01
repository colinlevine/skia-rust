//! Safe Rust port of `src/gpu/ganesh/GrSWMaskHelper.cpp`.

use skia_rs_geometry::{IRect, Matrix, Vector};

/// Mirrors `GrShape::Type` (`src/gpu/ganesh/geometry/GrShape.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Empty = 0,
    Point = 1,
    Rect = 2,
    RRect = 3,
    Path = 4,
    Arc = 5,
    Line = 6,
}

/// Dispatch decision for `GrSWMaskHelper::drawShape(const GrShape&, ...)`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SwMaskShapeAction {
    Skip = 0,
    DrawPaint = 1,
    DrawRect = 2,
    DrawRRect = 3,
    DrawPathCoverage = 4,
    DrawPath = 5,
}

/// Result of `compute_init_plan`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SwMaskInitPlan {
    pub translate_x: f32,
    pub translate_y: f32,
    pub bounds: IRect,
}

/// Paint parameters produced by `get_paint` in `GrSWMaskHelper.cpp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SwMaskPaintConfig {
    /// Unpremul ARGB color: `(alpha << 24) | 0x00FF_FFFF`.
    pub color: u32,
    pub anti_alias: bool,
    pub use_coverage_path: bool,
}

/// Mirrors the bounds and translation setup in `GrSWMaskHelper::init`.
#[inline]
pub fn compute_init_plan(result_bounds: IRect) -> SwMaskInitPlan {
    SwMaskInitPlan {
        translate_x: -(result_bounds.left as f32),
        translate_y: -(result_bounds.top as f32),
        bounds: IRect {
            left: 0,
            top: 0,
            right: result_bounds.width(),
            bottom: result_bounds.height(),
        },
    }
}

/// Mirrors `translatedMatrix = matrix; translatedMatrix.postTranslate(fTranslate.fX, fTranslate.fY)`.
#[inline]
pub fn compute_translated_matrix(matrix: &Matrix, translate: Vector) -> Matrix {
    let mut out = *matrix;
    out.post_translate(translate.x, translate.y);
    out
}

/// Mirrors `get_paint(GrAA, uint8_t alpha)` in `GrSWMaskHelper.cpp`.
#[inline]
pub const fn compute_paint_config(aa: bool, alpha: u8) -> SwMaskPaintConfig {
    SwMaskPaintConfig {
        color: ((alpha as u32) << 24) | 0x00FF_FFFF,
        anti_alias: aa,
        use_coverage_path: alpha == 0xFF,
    }
}

/// Mirrors the shape classification branches in `GrSWMaskHelper::drawShape(const GrShape&, ...)`.
#[inline]
pub const fn classify_shape_draw(kind: ShapeKind, inverted: bool, alpha: u8) -> SwMaskShapeAction {
    let is_zero_area = matches!(kind, ShapeKind::Empty | ShapeKind::Line | ShapeKind::Point);
    if inverted {
        if is_zero_area {
            return SwMaskShapeAction::DrawPaint;
        }
    } else if is_zero_area {
        return SwMaskShapeAction::Skip;
    } else if matches!(kind, ShapeKind::Rect) {
        return SwMaskShapeAction::DrawRect;
    } else if matches!(kind, ShapeKind::RRect) {
        return SwMaskShapeAction::DrawRRect;
    }

    if alpha == 0xFF {
        SwMaskShapeAction::DrawPathCoverage
    } else {
        SwMaskShapeAction::DrawPath
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sw_mask_init_plan_and_matrix_translation() {
        let plan = compute_init_plan(IRect {
            left: 10,
            top: 25,
            right: 50,
            bottom: 75,
        });
        assert_eq!(plan.translate_x, -10.0);
        assert_eq!(plan.translate_y, -25.0);
        assert_eq!(plan.bounds, IRect { left: 0, top: 0, right: 40, bottom: 50 });

        let mut m = Matrix::identity();
        m.set_scale(2.0, 3.0);
        let tm = compute_translated_matrix(&m, Vector::new(plan.translate_x, plan.translate_y));
        assert_eq!(tm.mat[2], -10.0);
        assert_eq!(tm.mat[5], -25.0);
    }

    #[test]
    fn sw_mask_shape_classification_and_paint_config() {
        let cfg = compute_paint_config(true, 0x80);
        assert_eq!(cfg.color, 0x80FF_FFFF);
        assert!(cfg.anti_alias);
        assert!(!cfg.use_coverage_path);

        assert_eq!(classify_shape_draw(ShapeKind::Empty, false, 0xFF), SwMaskShapeAction::Skip);
        assert_eq!(classify_shape_draw(ShapeKind::Empty, true, 0xFF), SwMaskShapeAction::DrawPaint);
        assert_eq!(classify_shape_draw(ShapeKind::Line, true, 0x80), SwMaskShapeAction::DrawPaint);
        assert_eq!(classify_shape_draw(ShapeKind::Rect, false, 0xFF), SwMaskShapeAction::DrawRect);
        assert_eq!(classify_shape_draw(ShapeKind::Rect, true, 0xFF), SwMaskShapeAction::DrawPathCoverage);
        assert_eq!(classify_shape_draw(ShapeKind::RRect, false, 0x80), SwMaskShapeAction::DrawRRect);
        assert_eq!(classify_shape_draw(ShapeKind::Path, false, 0x80), SwMaskShapeAction::DrawPath);
        assert_eq!(classify_shape_draw(ShapeKind::Arc, false, 0xFF), SwMaskShapeAction::DrawPathCoverage);
    }
}
