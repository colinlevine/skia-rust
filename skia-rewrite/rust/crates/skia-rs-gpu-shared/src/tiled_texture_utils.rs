//! Safe Rust port of `src/gpu/TiledTextureUtils.cpp` and `src/gpu/TiledTextureUtils.h`.

use skia_rs_geometry::matrix::ScaleToFit;
use skia_rs_geometry::{IRect, ISize, Matrix, Point, Rect, SK_SCALAR_ROOT_2_OVER_2};
use skia_rs_math::safe_math;
use skia_rs_path::builder::PathBuilder;
use skia_rs_path::types::{Direction, FillType};

pub const BMP_SMALL_TILE_SIZE: i32 = 1 << 10;
pub const BICUBIC_FILTER_TEXEL_PAD: i32 = 2;

// QuadAAFlags constants matching `SkCanvas::QuadAAFlags` (`include/core/SkCanvas.h`).
pub const QUAD_AA_NONE: u32 = 0b0000;
pub const QUAD_AA_LEFT: u32 = 0b0001;
pub const QUAD_AA_TOP: u32 = 0b0010;
pub const QUAD_AA_RIGHT: u32 = 0b0100;
pub const QUAD_AA_BOTTOM: u32 = 0b1000;

/// Mirror of `skgpu::TiledTextureUtils::ImageDrawMode`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ImageDrawMode {
    Optimized = 0,
    Decal = 1,
    Skip = 2,
}

/// Maps `src` rect through `matrix`, handling perspective identically to `SkMatrix::mapRect`.
fn map_rect_full(matrix: &Matrix, src: Rect) -> (Rect, bool) {
    if let Some((dst, stays_rect)) = matrix.map_rect_non_perspective(src) {
        return (dst, stays_rect);
    }
    let mut builder = PathBuilder::new(FillType::Winding);
    builder.add_rect(src, Direction::Cw, 0);
    builder.transform(matrix);
    (builder.compute_bounds(), false)
}

#[inline]
pub fn get_tile_count(src_rect: IRect, tile_size: i32) -> usize {
    let tiles_x = (src_rect.right / tile_size) - (src_rect.left / tile_size) + 1;
    let tiles_y = (src_rect.bottom / tile_size) - (src_rect.top / tile_size) + 1;
    safe_math::mul(tiles_x as usize, tiles_y as usize)
}

pub fn determine_tile_size(src: IRect, max_tile_size: i32) -> i32 {
    if max_tile_size <= BMP_SMALL_TILE_SIZE {
        return max_tile_size;
    }

    let mut max_tile_total = get_tile_count(src, max_tile_size);
    let mut small_total = get_tile_count(src, BMP_SMALL_TILE_SIZE);

    let max_sq = (max_tile_size.wrapping_mul(max_tile_size)) as usize;
    let small_sq = (BMP_SMALL_TILE_SIZE * BMP_SMALL_TILE_SIZE) as usize;
    max_tile_total = max_tile_total.wrapping_mul(max_sq);
    small_total = small_total.wrapping_mul(small_sq);

    if max_tile_total > small_total.wrapping_mul(2) {
        BMP_SMALL_TILE_SIZE
    } else {
        max_tile_size
    }
}

pub fn determine_clipped_src_rect(
    mut clipped_src_irect: IRect,
    view_matrix: &Matrix,
    src_to_dst_rect: &Matrix,
    image_dimensions: ISize,
    src_rect_opt: Option<Rect>,
) -> IRect {
    let mut combined = Matrix::identity();
    combined.set_concat(view_matrix, src_to_dst_rect);
    let Some(inv) = combined.invert() else {
        return IRect::make_empty();
    };
    let clipped_f = Rect::make_ltrb(
        clipped_src_irect.left as f32,
        clipped_src_irect.top as f32,
        clipped_src_irect.right as f32,
        clipped_src_irect.bottom as f32,
    );
    let (mut clipped_src_rect, _) = map_rect_full(&inv, clipped_f);
    if let Some(src_rect) = src_rect_opt {
        if !clipped_src_rect.intersect(src_rect) {
            return IRect::make_empty();
        }
    }
    clipped_src_irect = clipped_src_rect.round_out();
    let bmp_bounds = IRect::make_ltrb(0, 0, image_dimensions.width, image_dimensions.height);
    let mut intersected = IRect::make_empty();
    if !intersected.intersect_pair(clipped_src_irect, bmp_bounds) {
        return IRect::make_empty();
    }
    intersected
}

/// Exact port of `skgpu::TiledTextureUtils::ShouldTileImage`.
/// Returns `Some((tile_size, clipped_subset))` if the image should be tiled.
pub fn should_tile_image(
    conservative_clip_bounds: IRect,
    image_size: ISize,
    ctm: &Matrix,
    src_to_dst: &Matrix,
    src: Option<Rect>,
    max_tile_size: i32,
    cache_size: usize,
) -> Option<(i32, IRect)> {
    if image_size.width > max_tile_size || image_size.height > max_tile_size {
        let clipped_subset =
            determine_clipped_src_rect(conservative_clip_bounds, ctm, src_to_dst, image_size, src);
        let tile_size = determine_tile_size(clipped_subset, max_tile_size);
        return Some((tile_size, clipped_subset));
    }

    let area = (image_size.width.wrapping_mul(image_size.height)) as usize;
    if area < (4 * BMP_SMALL_TILE_SIZE * BMP_SMALL_TILE_SIZE) as usize {
        return None;
    }

    if cache_size == 0 {
        return None;
    }

    let bmp_size = area.wrapping_mul(4); // sizeof(SkPMColor) == 4
    if bmp_size < cache_size / 2 {
        return None;
    }

    let clipped_subset =
        determine_clipped_src_rect(conservative_clip_bounds, ctm, src_to_dst, image_size, src);
    let tile_size = BMP_SMALL_TILE_SIZE;
    let used_tile_bytes = get_tile_count(clipped_subset, BMP_SMALL_TILE_SIZE)
        .wrapping_mul(BMP_SMALL_TILE_SIZE as usize)
        .wrapping_mul(BMP_SMALL_TILE_SIZE as usize)
        .wrapping_mul(4);

    if used_tile_bytes.wrapping_mul(2) < bmp_size {
        Some((tile_size, clipped_subset))
    } else {
        None
    }
}

/// Exact port of `skgpu::TiledTextureUtils::OptimizeSampleArea`.
pub fn optimize_sample_area(
    image_size: ISize,
    orig_src_rect: Rect,
    orig_dst_rect: Rect,
    dst_clip: Option<[Point; 4]>,
) -> (ImageDrawMode, Rect, Rect, Matrix) {
    if orig_src_rect.is_empty() || orig_dst_rect.is_empty() {
        return (
            ImageDrawMode::Skip,
            Rect::make_empty(),
            Rect::make_empty(),
            Matrix::identity(),
        );
    }

    let src_to_dst =
        Matrix::rect_to_rect(orig_src_rect, orig_dst_rect, ScaleToFit::Fill).unwrap_or_default();

    let mut src = orig_src_rect;
    let mut dst = orig_dst_rect;

    let src_bounds = Rect::make_ltrb(0.0, 0.0, image_size.width as f32, image_size.height as f32);

    if !src_bounds.contains_rect(src) {
        if !src.intersect(src_bounds) {
            return (ImageDrawMode::Skip, src, dst, src_to_dst);
        }
        let (mapped_dst, _) = map_rect_full(&src_to_dst, src);
        dst = mapped_dst;

        if let Some(clip_pts) = dst_clip {
            for pt in &clip_pts {
                if !dst.contains_xy(pt.x, pt.y) {
                    return (ImageDrawMode::Decal, src, orig_dst_rect, src_to_dst);
                }
            }
        }
    }

    (ImageDrawMode::Optimized, src, dst, src_to_dst)
}

/// Exact port of `skgpu::TiledTextureUtils::CanDisableMipmap`.
pub fn can_disable_mipmap(
    view_m: &Matrix,
    local_m: &Matrix,
    sharpen_mipmapped_textures: bool,
) -> bool {
    let mut matrix = Matrix::identity();
    matrix.set_concat(view_m, local_m);
    let mip_scale = if sharpen_mipmapped_textures {
        SK_SCALAR_ROOT_2_OVER_2
    } else {
        1.0_f32
    };
    matrix.get_min_scale() >= mip_scale
}

/// Exact port of `skgpu::TiledTextureUtils::ClampedOutsetWithOffset`.
pub fn clamped_outset_with_offset(i_rect: &mut IRect, outset: i32, offset: &mut Point, clamp: IRect) {
    i_rect.left -= outset;
    i_rect.top -= outset;
    i_rect.right += outset;
    i_rect.bottom += outset;

    let left_clamp_delta = clamp.left - i_rect.left;
    if left_clamp_delta > 0 {
        offset.x -= (outset - left_clamp_delta) as f32;
        i_rect.left = clamp.left;
    } else {
        offset.x -= outset as f32;
    }

    let top_clamp_delta = clamp.top - i_rect.top;
    if top_clamp_delta > 0 {
        offset.y -= (outset - top_clamp_delta) as f32;
        i_rect.top = clamp.top;
    } else {
        offset.y -= outset as f32;
    }

    if i_rect.right > clamp.right {
        i_rect.right = clamp.right;
    }
    if i_rect.bottom > clamp.bottom {
        i_rect.bottom = clamp.bottom;
    }
}

/// Computes `tileFilterPad` in `DrawAsTiledImageRect`.
#[inline]
pub const fn compute_tile_filter_pad(use_cubic: bool, filter_is_linear: bool, is_aniso: bool) -> i32 {
    if use_cubic {
        BICUBIC_FILTER_TEXEL_PAD
    } else if filter_is_linear || is_aniso {
        1
    } else {
        0
    }
}

/// Planned tile emitted by `plan_tiled_image_draw`, matching the tile loop in `draw_tiled_image`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PlannedTile {
    pub tile_subset: IRect,
    pub local_src_rect: Rect,
    pub dst_rect: Rect,
    pub aa_flags: u32,
}

/// Plans all visible tiles for `draw_tiled_image` in `TiledTextureUtils.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn plan_tiled_image_draw(
    original_size: ISize,
    tile_size: i32,
    src_to_dst: &Matrix,
    src_rect: Rect,
    clipped_src_irect: IRect,
    orig_aa_flags: u32,
    is_fast_constraint: bool,
    needs_filter_outset: bool,
    use_cubic: bool,
) -> Vec<PlannedTile> {
    let clipped_src_rect = Rect::make_ltrb(
        clipped_src_irect.left as f32,
        clipped_src_irect.top as f32,
        clipped_src_irect.right as f32,
        clipped_src_irect.bottom as f32,
    );

    let nx = original_size.width / tile_size;
    let ny = original_size.height / tile_size;
    let mut tiles = Vec::with_capacity((nx.max(0) as usize).saturating_mul(ny.max(0) as usize));

    for x in 0..=nx {
        for y in 0..=ny {
            let tile_right = if x == nx {
                original_size.width
            } else {
                (x + 1) * tile_size
            };
            let tile_bottom = if y == ny {
                original_size.height
            } else {
                (y + 1) * tile_size
            };
            let mut tile_r = Rect::make_ltrb(
                (x * tile_size) as f32,
                (y * tile_size) as f32,
                tile_right as f32,
                tile_bottom as f32,
            );

            if !Rect::intersects(tile_r, clipped_src_rect) {
                continue;
            }
            if !tile_r.intersect(src_rect) {
                continue;
            }

            let mut i_tile_r = tile_r.round_out();
            let mut offset = Point::new(i_tile_r.left as f32, i_tile_r.top as f32);
            let (rect_to_draw, stays_rect) = map_rect_full(src_to_dst, tile_r);
            if !stays_rect {
                continue;
            }

            if needs_filter_outset {
                let i_clamp_rect = if is_fast_constraint {
                    IRect::make_ltrb(0, 0, original_size.width, original_size.height)
                } else {
                    src_rect.round_out()
                };
                let outset = if use_cubic { BICUBIC_FILTER_TEXEL_PAD } else { 1 };
                clamped_outset_with_offset(&mut i_tile_r, outset, &mut offset, i_clamp_rect);
            }

            let mut aa_flags = QUAD_AA_NONE;
            if tile_r.left <= src_rect.left && (orig_aa_flags & QUAD_AA_LEFT) != 0 {
                aa_flags |= QUAD_AA_LEFT;
            }
            if tile_r.right >= src_rect.right && (orig_aa_flags & QUAD_AA_RIGHT) != 0 {
                aa_flags |= QUAD_AA_RIGHT;
            }
            if tile_r.top <= src_rect.top && (orig_aa_flags & QUAD_AA_TOP) != 0 {
                aa_flags |= QUAD_AA_TOP;
            }
            if tile_r.bottom >= src_rect.bottom && (orig_aa_flags & QUAD_AA_BOTTOM) != 0 {
                aa_flags |= QUAD_AA_BOTTOM;
            }

            tile_r = tile_r.make_offset(-offset.x, -offset.y);

            tiles.push(PlannedTile {
                tile_subset: i_tile_r,
                local_src_rect: tile_r,
                dst_rect: rect_to_draw,
                aa_flags,
            });
        }
    }

    tiles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamped_outset_behavior() {
        let mut r = IRect::make_ltrb(0, 0, 10, 10);
        let mut off = Point::new(0.0, 0.0);
        let clamp = IRect::make_ltrb(0, 0, 20, 20);
        clamped_outset_with_offset(&mut r, 2, &mut off, clamp);
        assert_eq!(r, IRect::make_ltrb(0, 0, 12, 12));
        assert_eq!(off, Point::new(0.0, 0.0));

        let mut r2 = IRect::make_ltrb(5, 5, 10, 10);
        let mut off2 = Point::new(5.0, 5.0);
        clamped_outset_with_offset(&mut r2, 2, &mut off2, clamp);
        assert_eq!(r2, IRect::make_ltrb(3, 3, 12, 12));
        assert_eq!(off2, Point::new(3.0, 3.0));
    }

    #[test]
    fn optimize_sample_area_modes() {
        let img = ISize { width: 100, height: 100 };
        let (mode, src, dst, _) = optimize_sample_area(
            img,
            Rect::make_ltrb(-10.0, -10.0, 50.0, 50.0),
            Rect::make_ltrb(0.0, 0.0, 60.0, 60.0),
            None,
        );
        assert_eq!(mode, ImageDrawMode::Optimized);
        assert_eq!(src, Rect::make_ltrb(0.0, 0.0, 50.0, 50.0));
        assert_eq!(dst, Rect::make_ltrb(10.0, 10.0, 60.0, 60.0));

        // Out-of-bounds dstClip triggers Decal
        let clip = [
            Point::new(0.0, 0.0),
            Point::new(60.0, 0.0),
            Point::new(60.0, 60.0),
            Point::new(0.0, 60.0),
        ];
        let (mode2, src2, dst2, _) = optimize_sample_area(
            img,
            Rect::make_ltrb(-10.0, -10.0, 50.0, 50.0),
            Rect::make_ltrb(0.0, 0.0, 60.0, 60.0),
            Some(clip),
        );
        assert_eq!(mode2, ImageDrawMode::Decal);
        assert_eq!(src2, Rect::make_ltrb(0.0, 0.0, 50.0, 50.0));
        assert_eq!(dst2, Rect::make_ltrb(0.0, 0.0, 60.0, 60.0));

        // Disjoint -> Skip
        let (mode3, _, _, _) = optimize_sample_area(
            img,
            Rect::make_ltrb(200.0, 200.0, 300.0, 300.0),
            Rect::make_ltrb(0.0, 0.0, 100.0, 100.0),
            None,
        );
        assert_eq!(mode3, ImageDrawMode::Skip);
    }

    #[test]
    fn should_tile_and_plan_tiles() {
        let img = ISize { width: 3000, height: 3000 };
        let clip = IRect::make_ltrb(0, 0, 1500, 1500);
        let id = Matrix::identity();
        let res = should_tile_image(clip, img, &id, &id, None, 2048, 0);
        assert!(res.is_some());
        let (tile_sz, subset) = res.unwrap();
        assert_eq!(subset, IRect::make_ltrb(0, 0, 1500, 1500));
        assert!(tile_sz == 1024 || tile_sz == 2048);

        let tiles = plan_tiled_image_draw(
            img,
            1024,
            &id,
            Rect::make_ltrb(0.0, 0.0, 3000.0, 3000.0),
            subset,
            QUAD_AA_LEFT | QUAD_AA_TOP | QUAD_AA_RIGHT | QUAD_AA_BOTTOM,
            false,
            true,
            false,
        );
        // 1500x1500 intersects 2x2 tiles of size 1024
        assert_eq!(tiles.len(), 4);
        assert_eq!(tiles[0].aa_flags, QUAD_AA_LEFT | QUAD_AA_TOP);
    }

    #[test]
    fn can_disable_mipmap_checks() {
        let id = Matrix::identity();
        assert!(can_disable_mipmap(&id, &id, false));
        let half = Matrix::scale_translate(0.5, 0.5, 0.0, 0.0);
        assert!(!can_disable_mipmap(&half, &id, false));
        let sharp = Matrix::scale_translate(0.75, 0.75, 0.0, 0.0);
        assert!(!can_disable_mipmap(&sharp, &id, false));
        assert!(can_disable_mipmap(&sharp, &id, true));
    }
}
