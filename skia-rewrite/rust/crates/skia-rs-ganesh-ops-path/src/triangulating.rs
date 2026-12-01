//! Safe Rust port of `src/gpu/ganesh/ops/TriangulatingPathRenderer.cpp`.

use crate::matrix_map_rect;
use crate::types::{AaType, CanDrawPath, MAX_GPU_PATH_RENDERER_VERBS};
use skia_rs_geometry::{IRect, Matrix, Rect};

/// Matches `#define GR_AA_TESSELLATOR_MAX_VERB_COUNT 10`.
pub const DEFAULT_AA_TESSELLATOR_MAX_VERB_COUNT: i32 = 10;

/// Matches `TessInfo` in `TriangulatingPathRenderer.cpp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TessInfo {
    pub num_vertices: i32,
    pub is_linear: bool,
    pub tolerance: f32,
}

/// Matches `cache_match(const SkData* data, SkScalar tol)`.
#[inline]
pub fn cache_match(info: &TessInfo, tol: f32) -> bool {
    info.is_linear || info.tolerance < 3.0_f32 * tol
}

/// Matches `is_newer_better(SkData* incumbent, SkData* challenger)`.
#[inline]
pub fn is_newer_better(incumbent: &TessInfo, challenger: &TessInfo) -> bool {
    if incumbent.is_linear || incumbent.tolerance <= challenger.tolerance {
        return false;
    }
    true
}

/// Matches `TriangulatingPathRenderer::onCanDrawPath`.
#[allow(clippy::too_many_arguments)]
pub const fn can_draw_path(
    is_dynamic_msaa: bool,
    is_simple_fill: bool,
    known_to_be_convex: bool,
    verb_count: i32,
    max_verb_count: i32,
    aa_type: AaType,
    has_unstyled_key: bool,
) -> CanDrawPath {
    if is_dynamic_msaa {
        return CanDrawPath::No;
    }
    if !is_simple_fill || known_to_be_convex {
        return CanDrawPath::No;
    }
    if verb_count > MAX_GPU_PATH_RENDERER_VERBS {
        return CanDrawPath::No;
    }
    match aa_type {
        AaType::None | AaType::Msaa => {
            if !has_unstyled_key {
                return CanDrawPath::No;
            }
        }
        AaType::Coverage => {
            if verb_count > max_verb_count {
                return CanDrawPath::No;
            }
        }
    }
    CanDrawPath::Yes
}

/// Computes `TriangulatingPathOp` device bounds (joining `devClipBounds` for inverse fills).
pub fn compute_op_bounds(
    shape_bounds: Rect,
    view_matrix: &Matrix,
    inverse_filled: bool,
    dev_clip_bounds: IRect,
) -> Rect {
    let mut dev_bounds = matrix_map_rect(view_matrix, shape_bounds);
    if inverse_filled {
        dev_bounds.join(Rect::from_ltrb(
            dev_clip_bounds.left as f32,
            dev_clip_bounds.top as f32,
            dev_clip_bounds.right as f32,
            dev_clip_bounds.bottom as f32,
        ));
    }
    dev_bounds
}

/// Maps `devClipBounds` back into path local space via `viewMatrix.invert()`.
/// Returns `None` if `viewMatrix` is not invertible (signaling empty linear triangulation).
pub fn compute_local_clip_bounds(view_matrix: &Matrix, dev_clip_bounds: IRect) -> Option<Rect> {
    let vmi = view_matrix.invert()?;
    let clip_rect = Rect::from_ltrb(
        dev_clip_bounds.left as f32,
        dev_clip_bounds.top as f32,
        dev_clip_bounds.right as f32,
        dev_clip_bounds.bottom as f32,
    );
    Some(matrix_map_rect(&vmi, clip_rect))
}

/// Produces the 4 clip-bounds `u32` words appended to `TriangulatingPathOp::CreateKey`.
#[inline]
pub const fn key_clip_bounds_words(inverse_fill: bool, dev_clip_bounds: IRect) -> [u32; 4] {
    if inverse_fill {
        [
            dev_clip_bounds.left as u32,
            dev_clip_bounds.top as u32,
            dev_clip_bounds.right as u32,
            dev_clip_bounds.bottom as u32,
        ]
    } else {
        [0, 0, 0, 0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_can_draw_path() {
        // Concave non-DMSAA non-AA with key -> Yes
        assert_eq!(
            can_draw_path(false, true, false, 20, 10, AaType::None, true),
            CanDrawPath::Yes
        );
        // Coverage AA with verb_count > max -> No
        assert_eq!(
            can_draw_path(false, true, false, 11, 10, AaType::Coverage, false),
            CanDrawPath::No
        );
        // Coverage AA with verb_count <= max, no key -> Yes
        assert_eq!(
            can_draw_path(false, true, false, 10, 10, AaType::Coverage, false),
            CanDrawPath::Yes
        );
        // DMSAA -> No
        assert_eq!(
            can_draw_path(true, true, false, 5, 10, AaType::Msaa, true),
            CanDrawPath::No
        );
    }

    #[test]
    fn test_cache_match_and_newer_better() {
        let lin = TessInfo {
            num_vertices: 12,
            is_linear: true,
            tolerance: 100.0,
        };
        let coarse = TessInfo {
            num_vertices: 12,
            is_linear: false,
            tolerance: 1.0,
        };
        let fine = TessInfo {
            num_vertices: 24,
            is_linear: false,
            tolerance: 0.25,
        };
        assert!(cache_match(&lin, 0.01));
        assert!(cache_match(&coarse, 0.5));
        assert!(!cache_match(&coarse, 0.25));
        assert!(!is_newer_better(&lin, &fine));
        assert!(is_newer_better(&coarse, &fine));
        assert!(!is_newer_better(&fine, &coarse));
    }
}
