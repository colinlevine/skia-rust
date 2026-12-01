//! Safe Rust port of `SmallPathShapeData.cpp`, `SmallPathAtlasMgr.cpp`,
//! and `SmallPathRenderer.cpp`.

use crate::types::{AaType, CanDrawPath};
use crate::{matrix_cheap_equal, matrix_map_rect, scalar_to_fixed};
use skia_rs_geometry::{
    cpp_max_f32, cpp_min_f32, IRect, Matrix, Point3, Rect, SK_SCALAR_NEARLY_ZERO,
};
use std::collections::HashMap;

/// Constants matching `SmallPathRenderer.cpp`.
pub const IDEAL_MIN_MIP: f32 = 12.0;
pub const MAX_MIP: f32 = 162.0;
pub const MAX_DIM: f32 = 73.0;
pub const MIN_SIZE: f32 = 0.5;
pub const MAX_SIZE: f32 = 2.0 * MAX_MIP;
pub const ANTI_ALIAS_PAD: i32 = 1;
pub const DISTANCE_FIELD_PAD: i32 = 4;

/// Constants matching `SmallPathAtlasMgr.cpp`.
pub const SMALL_PATH_MAX_ATLAS_TEXTURE_BYTES: usize = 2048 * 2048;
pub const SMALL_PATH_PLOT_WIDTH: usize = 512;
pub const SMALL_PATH_PLOT_HEIGHT: usize = 256;

/// `SmallPathShapeDataKey::Type` tags.
pub const SHAPE_KEY_TYPE_SDF: u32 = 0;
pub const SHAPE_KEY_TYPE_BITMAP: u32 = 1;

/// `GrDistanceFieldEffectFlags` bit values matching `GrDistanceFieldGeoProc.h`.
pub const DF_FLAG_SIMILARITY: u32 = 0x001;
pub const DF_FLAG_SCALE_ONLY: u32 = 0x002;
pub const DF_FLAG_PERSPECTIVE: u32 = 0x004;
pub const DF_FLAG_GAMMA_CORRECT: u32 = 0x040;
pub const DF_FLAG_WIDE_COLOR: u32 = 0x100;

/// Builds the 2 header `u32` words for an SDF `SmallPathShapeDataKey`.
#[inline]
pub const fn build_sdf_key_header(dim: u32) -> [u32; 2] {
    [SHAPE_KEY_TYPE_SDF, dim]
}

/// Builds the 6 header `u32` words for a bitmap `SmallPathShapeDataKey`.
/// Matches `SmallPathShapeDataKey::SmallPathShapeDataKey(const GrStyledShape&, const SkMatrix&)`.
pub fn build_bitmap_key_header(ctm: &Matrix) -> [u32; 6] {
    let mat = ctm.mat;
    let sx = mat[0];
    let kx = mat[1];
    let mut tx = mat[2];
    let ky = mat[3];
    let sy = mat[4];
    let mut ty = mat[5];
    tx -= tx.floor();
    ty -= ty.floor();
    let frac_x = scalar_to_fixed(tx) & 0x0000_FF00;
    let frac_y = scalar_to_fixed(ty) & 0x0000_FF00;
    [
        SHAPE_KEY_TYPE_BITMAP,
        sx.to_bits(),
        sy.to_bits(),
        kx.to_bits(),
        ky.to_bits(),
        (frac_x as u32) | ((frac_y >> 8) as u32),
    ]
}

/// Matches `SmallPathRenderer::onCanDrawPath`.
#[allow(clippy::too_many_arguments)]
pub fn can_draw_path(
    shader_derivative_support: bool,
    has_unstyled_key: bool,
    is_simple_fill: bool,
    aa_type: AaType,
    inverse_filled: bool,
    styled_bounds: Rect,
    view_matrix: &Matrix,
) -> CanDrawPath {
    if !shader_derivative_support
        || !has_unstyled_key
        || !is_simple_fill
        || !matches!(aa_type, AaType::Coverage)
        || inverse_filled
    {
        return CanDrawPath::No;
    }

    let scale_factors: [f32; 2] = if view_matrix.has_perspective() {
        if styled_bounds.is_empty() {
            return CanDrawPath::No;
        }
        let xformed = matrix_map_rect(view_matrix, styled_bounds);
        let sx = xformed.width() / styled_bounds.width();
        let sy = xformed.height() / styled_bounds.height();
        [cpp_min_f32(sx, sy), cpp_max_f32(sx, sy)]
    } else {
        match view_matrix.get_min_max_scales() {
            Some(sf) => sf,
            None => return CanDrawPath::No,
        }
    };

    if scale_factors[0] == 0.0 || (scale_factors[1] / scale_factors[0]) > 4.0_f32 {
        return CanDrawPath::No;
    }

    let min_dim = cpp_min_f32(styled_bounds.width(), styled_bounds.height());
    let max_dim = cpp_max_f32(styled_bounds.width(), styled_bounds.height());
    let min_size = min_dim * scale_factors[0].abs();
    let max_size = max_dim * scale_factors[1].abs();
    if max_dim > MAX_DIM || MIN_SIZE > min_size || max_size > MAX_SIZE {
        return CanDrawPath::No;
    }
    CanDrawPath::Yes
}

/// Matches `SmallPathOp` constructor `fUsesDistanceField` decision.
#[inline]
pub fn should_use_distance_field(
    op_bounds: Rect,
    has_perspective: bool,
    force_distance_field_always: bool,
) -> bool {
    let mut use_df = if force_distance_field_always {
        true
    } else {
        op_bounds.width() > MAX_MIP || op_bounds.height() > MAX_MIP
    };
    use_df = use_df || has_perspective;
    use_df
}

/// Matches `SmallPathOp::onPrepareDraws` distance-field effect flag computation.
pub fn compute_df_effect_flags(ctm: &Matrix, gamma_correct: bool, wide_color: bool) -> u32 {
    let mut flags = 0u32;
    if ctm.is_scale_translate() {
        flags |= DF_FLAG_SCALE_ONLY;
    }
    if ctm.is_similarity(SK_SCALAR_NEARLY_ZERO) {
        flags |= DF_FLAG_SIMILARITY;
    }
    if gamma_correct {
        flags |= DF_FLAG_GAMMA_CORRECT;
    }
    if wide_color {
        flags |= DF_FLAG_WIDE_COLOR;
    }
    flags |= DF_FLAG_PERSPECTIVE;
    flags
}

/// MIP level result for distance-field small paths.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DfMipParams {
    pub ceil_desired_dimension: i32,
    pub scale: f32,
}

/// Computes `(ceilDesiredDimension, scale)` matching `SmallPathOp::onPrepareDraws`.
pub fn compute_df_mip_params(shape_bounds: Rect, view_matrix: &Matrix) -> DfMipParams {
    let max_scale = if view_matrix.has_perspective() {
        let xformed = matrix_map_rect(view_matrix, shape_bounds);
        cpp_max_f32(
            xformed.width() / shape_bounds.width(),
            xformed.height() / shape_bounds.height(),
        )
        .abs()
    } else {
        view_matrix.get_max_scale().abs()
    };

    let max_dim = cpp_max_f32(shape_bounds.width(), shape_bounds.height());
    let mut mip_scale = 1.0_f32;
    if max_scale <= 0.5_f32 {
        let log = (1.0_f32 / max_scale).log2().floor();
        mip_scale = 2.0_f32.powf(-log);
    } else if max_scale > 1.0_f32 {
        let log = max_scale.log2().ceil();
        mip_scale = 2.0_f32.powf(log);
    }

    let mut mip_size = mip_scale * max_dim.abs();
    if mip_size < IDEAL_MIN_MIP && mip_size > 0.0 {
        let mut new_mip_size = mip_size;
        loop {
            new_mip_size *= 2.0_f32;
            if !(new_mip_size < IDEAL_MIN_MIP) {
                break;
            }
        }
        while new_mip_size > 4.0_f32 * mip_size {
            new_mip_size *= 0.25_f32;
        }
        mip_size = new_mip_size;
    }

    let desired_dimension = cpp_min_f32(mip_size, MAX_MIP);
    let ceil_desired_dimension = skia_rs_geometry::float_saturate2int(desired_dimension.ceil());
    let scale = desired_dimension / max_dim;

    DfMipParams {
        ceil_desired_dimension,
        scale,
    }
}

/// Atlas rasterization layout for a distance-field or bitmap small path.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SmallPathAtlasLayout {
    pub dev_path_bounds: IRect,
    pub df_bounds: IRect,
    pub draw_matrix: Matrix,
    pub draw_bounds: Rect,
}

/// Matches `SmallPathOp::addDFPathToAtlas` bounds and draw matrix calculation.
pub fn compute_df_atlas_layout(shape_bounds: Rect, scale: f32) -> SmallPathAtlasLayout {
    let mut scaled_bounds = Rect::from_ltrb(
        shape_bounds.left * scale,
        shape_bounds.top * scale,
        shape_bounds.right * scale,
        shape_bounds.bottom * scale,
    );
    let dx = scaled_bounds.left.floor();
    let dy = scaled_bounds.top.floor();
    scaled_bounds = scaled_bounds.make_offset(-dx, -dy);
    let mut dev_path_bounds = scaled_bounds.round_out();
    let w = dev_path_bounds.width() + 2 * ANTI_ALIAS_PAD;
    let h = dev_path_bounds.height() + 2 * ANTI_ALIAS_PAD;
    dev_path_bounds = IRect::from_wh(w, h);
    let translate_x = (ANTI_ALIAS_PAD as f32) - dx;
    let translate_y = (ANTI_ALIAS_PAD as f32) - dy;

    let mut draw_matrix = Matrix::identity();
    draw_matrix.set_scale(scale, scale);
    draw_matrix.post_translate(translate_x, translate_y);

    let df_bounds = IRect::from_ltrb(
        dev_path_bounds.left - DISTANCE_FIELD_PAD,
        dev_path_bounds.top - DISTANCE_FIELD_PAD,
        dev_path_bounds.right + DISTANCE_FIELD_PAD,
        dev_path_bounds.bottom + DISTANCE_FIELD_PAD,
    );

    let db_off = Rect::from_ltrb(
        dev_path_bounds.left as f32 - translate_x,
        dev_path_bounds.top as f32 - translate_y,
        dev_path_bounds.right as f32 - translate_x,
        dev_path_bounds.bottom as f32 - translate_y,
    );
    let draw_bounds = Rect::from_ltrb(
        db_off.left / scale,
        db_off.top / scale,
        db_off.right / scale,
        db_off.bottom / scale,
    );

    SmallPathAtlasLayout {
        dev_path_bounds,
        df_bounds,
        draw_matrix,
        draw_bounds,
    }
}

/// Matches `SmallPathOp::addBMPathToAtlas` bounds and draw matrix calculation.
pub fn compute_bm_atlas_layout(shape_bounds: Rect, ctm: &Matrix) -> Option<SmallPathAtlasLayout> {
    if shape_bounds.is_empty() {
        return None;
    }
    let mut draw_matrix = *ctm;
    let mut tx = ctm.mat[2];
    let mut ty = ctm.mat[5];
    tx -= tx.floor();
    ty -= ty.floor();
    draw_matrix.set_translate(tx, ty);

    let shape_dev_bounds = matrix_map_rect(&draw_matrix, shape_bounds);
    let dx = shape_dev_bounds.left.floor();
    let dy = shape_dev_bounds.top.floor();
    let mut dev_path_bounds = shape_dev_bounds.round_out();
    let w = dev_path_bounds.width() + 2 * ANTI_ALIAS_PAD;
    let h = dev_path_bounds.height() + 2 * ANTI_ALIAS_PAD;
    dev_path_bounds = IRect::from_wh(w, h);
    let translate_x = (ANTI_ALIAS_PAD as f32) - dx;
    let translate_y = (ANTI_ALIAS_PAD as f32) - dy;

    draw_matrix.post_translate(translate_x, translate_y);
    let draw_bounds = Rect::from_ltrb(
        dev_path_bounds.left as f32 - translate_x,
        dev_path_bounds.top as f32 - translate_y,
        dev_path_bounds.right as f32 - translate_x,
        dev_path_bounds.bottom as f32 - translate_y,
    );

    Some(SmallPathAtlasLayout {
        dev_path_bounds,
        df_bounds: dev_path_bounds,
        draw_matrix,
        draw_bounds,
    })
}

/// Computes homogeneous quad corners for DF small path vertex writing, or translated rect for BM.
/// Matches `SmallPathOp::writePathVertices`.
pub fn compute_df_quad_positions(shape_bounds: Rect, ctm: &Matrix) -> [Point3; 4] {
    let quad = shape_bounds.to_quad();
    let mut out = [Point3::default(); 4];
    ctm.map_points_to_homogeneous(&mut out, &quad);
    out
}

/// Computes translated bounds rect for bitmap small path vertex writing.
pub fn compute_bm_translated_bounds(shape_bounds: Rect, ctm: &Matrix) -> Rect {
    shape_bounds.make_offset(ctm.mat[2].floor(), ctm.mat[5].floor())
}

/// Matches `SmallPathOp::onCombineIfPossible` (after `fHelper.isCompatible`).
#[allow(clippy::too_many_arguments)]
pub fn can_combine(
    helper_compatible: bool,
    this_uses_df: bool,
    that_uses_df: bool,
    uses_local_coords: bool,
    this_ctm: &Matrix,
    that_ctm: &Matrix,
) -> bool {
    if !helper_compatible || this_uses_df != that_uses_df {
        return false;
    }
    if this_uses_df {
        if uses_local_coords && !matrix_cheap_equal(this_ctm, that_ctm) {
            return false;
        }
        if this_ctm.is_scale_translate() != that_ctm.is_scale_translate()
            || this_ctm.is_similarity(SK_SCALAR_NEARLY_ZERO)
                != that_ctm.is_similarity(SK_SCALAR_NEARLY_ZERO)
        {
            return false;
        }
    } else {
        if this_ctm.has_perspective() != that_ctm.has_perspective() {
            return false;
        }
        if (this_ctm.has_perspective() || uses_local_coords)
            && !matrix_cheap_equal(this_ctm, that_ctm)
        {
            return false;
        }
    }
    true
}

/// Safe Rust shape-cache model mirroring `SmallPathAtlasMgr` (`fShapeCache`, `fShapeList`, eviction).
#[derive(Clone, Debug)]
pub struct SmallPathCacheEntry {
    pub key: Vec<u32>,
    pub bounds: Rect,
    pub plot_id: Option<u64>,
    pub invalidated: bool,
}

#[derive(Default, Debug)]
pub struct SmallPathShapeCache {
    entries: HashMap<Vec<u32>, SmallPathCacheEntry>,
}

impl SmallPathShapeCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn reset(&mut self) {
        self.entries.clear();
    }

    pub fn find_or_create(&mut self, key: Vec<u32>) -> &mut SmallPathCacheEntry {
        let should_delete = self
            .entries
            .get(&key)
            .map(|e| e.invalidated)
            .unwrap_or(false);
        if should_delete {
            self.entries.remove(&key);
        }
        self.entries
            .entry(key.clone())
            .or_insert_with(|| SmallPathCacheEntry {
                key,
                bounds: Rect::EMPTY,
                plot_id: None,
                invalidated: false,
            })
    }

    pub fn delete(&mut self, key: &[u32]) {
        self.entries.remove(key);
    }

    pub fn evict_plot(&mut self, plot_id: u64) -> usize {
        let before = self.entries.len();
        self.entries.retain(|_, e| e.plot_id != Some(plot_id));
        before - self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_small_path_keys() {
        assert_eq!(build_sdf_key_header(64), [0, 64]);
        let m = Matrix::translate(10.5, -0.75);
        let bm = build_bitmap_key_header(&m);
        assert_eq!(bm[0], SHAPE_KEY_TYPE_BITMAP);
        assert_eq!(bm[1], 1.0_f32.to_bits());
        assert_eq!(bm[2], 1.0_f32.to_bits());
        // tx=0.5 -> 0x8000; ty = -0.75 - (-1.0) = 0.25 -> 0x4000 >> 8 = 0x40
        assert_eq!(bm[5], 0x8040);
    }

    #[test]
    fn test_can_draw_path_and_mip() {
        let b = Rect::from_ltrb(0.0, 0.0, 32.0, 32.0);
        assert_eq!(
            can_draw_path(true, true, true, AaType::Coverage, false, b, &Matrix::identity()),
            CanDrawPath::Yes
        );
        // Too big (> kMaxDim=73)
        let big = Rect::from_ltrb(0.0, 0.0, 80.0, 32.0);
        assert_eq!(
            can_draw_path(true, true, true, AaType::Coverage, false, big, &Matrix::identity()),
            CanDrawPath::No
        );

        let mut m = Matrix::identity();
        m.set_scale(3.0, 3.0);
        let mip = compute_df_mip_params(b, &m);
        // max_scale = 3 => next pow2 = 4 => mip_size = 128 <= 162 => ceil = 128, scale = 4.0
        assert_eq!(mip.ceil_desired_dimension, 128);
        assert!((mip.scale - 4.0).abs() < 1e-5);
    }

    #[test]
    fn test_df_and_bm_layout() {
        let b = Rect::from_ltrb(0.25, 0.5, 10.25, 12.5);
        let df = compute_df_atlas_layout(b, 2.0);
        // scaled: [0.5, 1.0, 20.5, 25.0], dx=0, dy=1 -> offset [0.5, 0, 20.5, 24] -> roundOut [0,0,21,24]
        // + 2*pad(1) => 23x26, df_bounds outset by 4 => 31x34
        assert_eq!(df.dev_path_bounds, IRect::from_wh(23, 26));
        assert_eq!(df.df_bounds.width(), 31);
        assert_eq!(df.df_bounds.height(), 34);

        let bm = compute_bm_atlas_layout(b, &Matrix::identity()).expect("non-empty");
        assert_eq!(bm.dev_path_bounds, IRect::from_wh(13, 15));
    }

    #[test]
    fn test_shape_cache_eviction() {
        let mut cache = SmallPathShapeCache::new();
        {
            let e1 = cache.find_or_create(vec![0, 32, 1]);
            e1.plot_id = Some(7);
        }
        {
            let e2 = cache.find_or_create(vec![0, 64, 2]);
            e2.plot_id = Some(8);
        }
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.evict_plot(7), 1);
        assert_eq!(cache.len(), 1);
    }
}
