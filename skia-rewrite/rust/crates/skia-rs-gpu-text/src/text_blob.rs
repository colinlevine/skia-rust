#![forbid(unsafe_code)]

//! Port of `src/text/gpu/TextBlob.cpp`.
//!
//! Implements canonical luminance color computation, `TextBlob::Key` creation
//! & equality comparison, and blob reuse/invalidation checks.

use crate::{scalar_is_int, PaintStyle};
use skia_rs_geometry::{
    matrix::{MSCALE_X, MSCALE_Y, MSKEW_X, MSKEW_Y, MTRANS_X, MTRANS_Y, UNKNOWN_MASK},
    Matrix, Point, Vector,
};
use skia_rs_text::scaler_context::{canonical_color, compute_luminance};

/// Transparent color constant matching `SK_ColorTRANSPARENT`.
pub const COLOR_TRANSPARENT: u32 = 0;

/// Mirrors `can_use_direct` in `src/text/gpu/TextBlob.cpp:39-52`.
///
/// Note: Intentionally mirrors `TextBlob.cpp`'s exact logic (which compares the
/// upper 2x2 and checks `SkScalarIsInt(translation.x) && SkScalarIsInt(translation.y)`
/// on `positionMatrix.mapOrigin() - initialPositionMatrix.mapOrigin()`).
#[inline]
pub fn can_use_direct_blob(
    initial_position_matrix: &Matrix,
    position_matrix: &Matrix,
) -> (bool, Vector) {
    let mut p0 = [Point::new(0.0, 0.0)];
    let mut p1 = [Point::new(0.0, 0.0)];
    initial_position_matrix.map_points_in_place(&mut p0);
    position_matrix.map_points_in_place(&mut p1);
    let translation = Vector::new(p1[0].x - p0[0].x, p1[0].y - p0[0].y);
    let compatible = initial_position_matrix.mat[MSCALE_X] == position_matrix.mat[MSCALE_X]
        && initial_position_matrix.mat[MSCALE_Y] == position_matrix.mat[MSCALE_Y]
        && initial_position_matrix.mat[MSKEW_X] == position_matrix.mat[MSKEW_X]
        && initial_position_matrix.mat[MSKEW_Y] == position_matrix.mat[MSKEW_Y]
        && scalar_is_int(translation.x)
        && scalar_is_int(translation.y);
    (compatible, translation)
}

/// Mirrors `compute_canonical_color(const SkPaint& paint, bool lcd)` in `TextBlob.cpp`.
///
/// `luminance_color` is the result of `SkPaintPriv::ComputeLuminanceColor(paint)`.
#[inline]
pub const fn compute_canonical_color(luminance_color: u32, lcd: bool) -> u32 {
    if lcd {
        COLOR_TRANSPARENT
    } else {
        let r = (luminance_color >> 16) & 0xFF;
        let g = (luminance_color >> 8) & 0xFF;
        let b = luminance_color & 0xFF;
        let lum = compute_luminance(r, g, b);
        canonical_color(0xFF00_0000 | (lum << 16) | (lum << 8) | lum)
    }
}

/// Mirrors the cacheability predicate in `TextBlob::Key::Make`.
#[inline]
pub const fn can_cache_blob(
    glyph_run_list_can_cache: bool,
    has_path_effect: bool,
    has_mask_filter: bool,
    mask_filter_is_blur: bool,
) -> bool {
    glyph_run_list_can_cache && !(has_path_effect || (has_mask_filter && !mask_filter_is_blur))
}

/// Computes the canonical `fPositionMatrix` stored inside `TextBlob::Key`.
pub fn make_key_position_matrix(draw_matrix: &Matrix, has_some_direct_subruns: bool) -> Matrix {
    if has_some_direct_subruns {
        let mut mapped_origin = [Point::new(0.0, 0.0)];
        draw_matrix.map_points_in_place(&mut mapped_origin);
        let mut out = *draw_matrix;
        out.mat[MTRANS_X] = mapped_origin[0].x - mapped_origin[0].x.floor();
        out.mat[MTRANS_Y] = mapped_origin[0].y - mapped_origin[0].y.floor();
        out.type_mask = UNKNOWN_MASK;
        out
    } else {
        Matrix::identity()
    }
}

/// FFI-friendly mirror of `TextBlob::Key`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct TextBlobKey {
    pub unique_id: u32,
    pub canonical_color: u32,
    pub frame_width: f32,
    pub miter_limit: f32,
    pub pixel_geometry: u32,
    pub blur_sigma: f32,
    pub blur_style: i32,
    pub scaler_context_flags: u32,
    pub position_matrix: Matrix,
    pub has_some_direct_subruns: bool,
    pub has_blur: bool,
    pub style: u8,
    pub join: u8,
}

impl TextBlobKey {
    /// Mirrors `TextBlob::Key::operator==(const Key& that) const`.
    pub fn equals(&self, that: &Self) -> bool {
        if self.unique_id != that.unique_id {
            return false;
        }
        if self.canonical_color != that.canonical_color {
            return false;
        }
        if self.style != that.style {
            return false;
        }
        if self.style != PaintStyle::Fill as u8
            && (self.frame_width != that.frame_width
                || self.miter_limit != that.miter_limit
                || self.join != that.join)
        {
            return false;
        }
        if self.pixel_geometry != that.pixel_geometry {
            return false;
        }
        if self.has_blur != that.has_blur {
            return false;
        }
        if self.has_blur
            && (self.blur_style != that.blur_style || self.blur_sigma != that.blur_sigma)
        {
            return false;
        }
        if self.scaler_context_flags != that.scaler_context_flags {
            return false;
        }

        // DirectSubRuns do not support perspective when used with a TextBlob.
        if self.position_matrix.has_perspective() && self.has_some_direct_subruns {
            return false;
        }

        if self.has_some_direct_subruns != that.has_some_direct_subruns {
            return false;
        }

        if self.has_some_direct_subruns {
            let (compatible, _) = can_use_direct_blob(&self.position_matrix, &that.position_matrix);
            return compatible;
        }

        true
    }
}

impl PartialEq for TextBlobKey {
    fn eq(&self, other: &Self) -> bool {
        self.equals(other)
    }
}

/// Checks whether two `Matrix` values are equal (matching `SkMatrix::operator==`).
#[inline]
pub fn matrices_equal(a: &Matrix, b: &Matrix) -> bool {
    a.mat == b.mat
}

/// Mirrors the preamble checks of `TextBlob::canReuse` before delegating to `fSubRuns->canReuse`.
#[inline]
pub fn can_reuse_preamble(
    subruns_empty: bool,
    initial_position: &Matrix,
    position_matrix: &Matrix,
    key_canonical_color: u32,
    initial_luminance: u32,
    paint_luminance: u32,
) -> bool {
    if subruns_empty && !matrices_equal(initial_position, position_matrix) {
        return false;
    }
    if key_canonical_color == COLOR_TRANSPARENT && initial_luminance != paint_luminance {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_key() -> TextBlobKey {
        TextBlobKey {
            unique_id: 42,
            canonical_color: compute_canonical_color(0xFF00_0000, false),
            frame_width: 0.0,
            miter_limit: 4.0,
            pixel_geometry: 0,
            blur_sigma: 0.0,
            blur_style: 0,
            scaler_context_flags: 0,
            position_matrix: Matrix::translate(0.25, 0.5),
            has_some_direct_subruns: true,
            has_blur: false,
            style: PaintStyle::Fill as u8,
            join: 0,
        }
    }

    #[test]
    fn canonical_color_lcd_vs_a8() {
        assert_eq!(
            compute_canonical_color(0xFF12_3456, true),
            COLOR_TRANSPARENT
        );
        let black = compute_canonical_color(0xFF00_0000, false);
        let white = compute_canonical_color(0xFFFF_FFFF, false);
        assert_eq!(black, 0xFF00_0000);
        assert_eq!(white, 0xFFFF_FFFF);
    }

    #[test]
    fn key_equality_and_fractional_translation() {
        let k1 = sample_key();
        let mut k2 = sample_key();
        // Integer shift in position_matrix stays equal for direct subruns
        k2.position_matrix = Matrix::translate(3.25, -2.5);
        assert_eq!(k1, k2);

        // Different fractional offset breaks equality
        k2.position_matrix = Matrix::translate(3.5, -2.5);
        assert_ne!(k1, k2);

        // Non-direct subruns ignore matrix completely
        let mut k3 = sample_key();
        k3.has_some_direct_subruns = false;
        let mut k4 = k3;
        k4.position_matrix = Matrix::scale_translate(5.0, 5.0, 0.7, 0.9);
        assert_eq!(k3, k4);
    }

    #[test]
    fn make_key_position_matrix_strips_integer_part() {
        let m = Matrix::translate(12.25, -3.75);
        let key_m = make_key_position_matrix(&m, true);
        assert!((key_m.mat[MTRANS_X] - 0.25).abs() < 1e-6);
        assert!((key_m.mat[MTRANS_Y] - 0.25).abs() < 1e-6);

        let key_non_direct = make_key_position_matrix(&m, false);
        assert!(key_non_direct.is_identity());
    }

    #[test]
    fn can_reuse_preamble_handles_empty_and_lcd() {
        let m1 = Matrix::translate(1.0, 2.0);
        let m2 = Matrix::translate(3.0, 4.0);
        // Empty subruns require identical matrix
        assert!(!can_reuse_preamble(true, &m1, &m2, 0xFF00_0000, 10, 10));
        assert!(can_reuse_preamble(true, &m1, &m1, 0xFF00_0000, 10, 10));
        // LCD (canonical_color == 0) requires identical luminance
        assert!(!can_reuse_preamble(
            false,
            &m1,
            &m2,
            COLOR_TRANSPARENT,
            10,
            11
        ));
        assert!(can_reuse_preamble(
            false,
            &m1,
            &m2,
            COLOR_TRANSPARENT,
            10,
            10
        ));
    }
}
