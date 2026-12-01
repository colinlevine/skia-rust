#![forbid(unsafe_code)]

//! Port of `src/text/gpu/VertexFiller.cpp`.
//!
//! Handles direct-mask position validation, view-difference matrix computation,
//! device rect mapping (including perspective bounds via `PathBuilder`), and
//! `boundsAndDeviceMatrix` for GPU atlas text rendering.

use crate::{scalar_is_int, GpuMaskFormat};
use skia_rs_geometry::{
    matrix::{MSCALE_X, MSCALE_Y, MSKEW_X, MSKEW_Y, MTRANS_X, MTRANS_Y},
    Matrix, Point, Rect, Vector,
};
use skia_rs_path::{builder::PathBuilder, Direction, FillType};

/// Direct-mask glyph positions and draw offsets are limited to +/- 2^21.
pub const MAX_DIRECT_COORD: f32 = (1u32 << 21) as f32;

/// Mirrors `VertexFiller::ValidDirectPosition(SkPoint pt)`.
#[inline]
pub fn valid_direct_position(pt: Point) -> bool {
    pt.is_finite()
        && pt.x.abs() <= MAX_DIRECT_COORD
        && pt.y.abs() <= MAX_DIRECT_COORD
        && scalar_is_int(pt.x)
        && scalar_is_int(pt.y)
}

/// Mirrors `VertexFiller::isLCD()`.
#[inline]
pub const fn is_lcd(mask_format: GpuMaskFormat) -> bool {
    matches!(mask_format, GpuMaskFormat::A565)
}

/// Result of `VertexFiller::CanUseDirect`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CanUseDirectResult {
    pub can_use_direct: bool,
    pub offset: Vector,
}

/// Mirrors `VertexFiller::CanUseDirect(creationMatrix, positionMatrix)`.
pub fn can_use_direct(creation_matrix: &Matrix, position_matrix: &Matrix) -> CanUseDirectResult {
    if !creation_matrix.is_finite()
        || !position_matrix.is_finite()
        || creation_matrix.has_perspective()
        || position_matrix.has_perspective()
        || creation_matrix.mat[MSCALE_X] != position_matrix.mat[MSCALE_X]
        || creation_matrix.mat[MSCALE_Y] != position_matrix.mat[MSCALE_Y]
        || creation_matrix.mat[MSKEW_X] != position_matrix.mat[MSKEW_X]
        || creation_matrix.mat[MSKEW_Y] != position_matrix.mat[MSKEW_Y]
    {
        return CanUseDirectResult {
            can_use_direct: false,
            offset: Vector::new(0.0, 0.0),
        };
    }

    let dx = position_matrix.mat[MTRANS_X] as f64 - creation_matrix.mat[MTRANS_X] as f64;
    let dy = position_matrix.mat[MTRANS_Y] as f64 - creation_matrix.mat[MTRANS_Y] as f64;
    let offset = Vector::new(dx as f32, dy as f32);
    if (offset.x as f64) != dx || (offset.y as f64) != dy || !valid_direct_position(offset) {
        return CanUseDirectResult {
            can_use_direct: false,
            offset: Vector::new(0.0, 0.0),
        };
    }

    CanUseDirectResult {
        can_use_direct: true,
        offset,
    }
}

/// Mirrors `VertexFiller::viewDifference(positionMatrix)`.
pub fn view_difference(creation_matrix: &Matrix, position_matrix: &Matrix) -> Matrix {
    if let Some(inverse) = creation_matrix.invert() {
        let mut out = Matrix::identity();
        out.set_concat(position_matrix, &inverse);
        out
    } else {
        Matrix::identity()
    }
}

/// Maps `rect` through `matrix`, matching `SkMatrix::mapRect` for both affine
/// and perspective matrices.
pub fn map_rect(matrix: &Matrix, rect: Rect) -> Rect {
    if let Some((dst, _stays_rect)) = matrix.map_rect_non_perspective(rect) {
        return dst;
    }
    let mut builder = PathBuilder::new(FillType::Winding);
    builder.add_rect(rect, Direction::Cw, 0);
    builder.transform(matrix);
    builder.compute_bounds()
}

/// Result of `VertexFiller::deviceRectAndCheckTransform`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DeviceRectTransformResult {
    pub is_direct: bool,
    pub device_rect: Rect,
}

/// Mirrors `VertexFiller::deviceRectAndCheckTransform(positionMatrix)`.
pub fn device_rect_and_check_transform(
    can_draw_direct: bool,
    creation_matrix: &Matrix,
    creation_bounds: Rect,
    position_matrix: &Matrix,
) -> DeviceRectTransformResult {
    if can_draw_direct {
        let direct = can_use_direct(creation_matrix, position_matrix);
        if direct.can_use_direct {
            return DeviceRectTransformResult {
                is_direct: true,
                device_rect: creation_bounds.make_offset(direct.offset.x, direct.offset.y),
            };
        }
    }

    if let Some(inverse) = creation_matrix.invert() {
        let mut view_diff = Matrix::identity();
        view_diff.set_concat(position_matrix, &inverse);
        return DeviceRectTransformResult {
            is_direct: false,
            device_rect: map_rect(&view_diff, creation_bounds),
        };
    }

    DeviceRectTransformResult {
        is_direct: false,
        device_rect: Rect::make_empty(),
    }
}

/// Result of `VertexFiller::boundsAndDeviceMatrix`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BoundsAndDeviceMatrixResult {
    pub bounds: Rect,
    pub device_matrix: Matrix,
}

/// Mirrors `VertexFiller::boundsAndDeviceMatrix(localToDevice, drawOrigin, supportBilerpAtlas)`.
pub fn bounds_and_device_matrix(
    can_draw_direct: bool,
    creation_matrix: &Matrix,
    creation_bounds: Rect,
    local_to_device: &Matrix,
    draw_origin: Point,
    support_bilerp_atlas: bool,
) -> BoundsAndDeviceMatrixResult {
    let mut position_matrix = *local_to_device;
    position_matrix.pre_translate(draw_origin.x, draw_origin.y);

    let direct = can_use_direct(creation_matrix, &position_matrix);
    if direct.can_use_direct {
        return BoundsAndDeviceMatrixResult {
            bounds: creation_bounds,
            device_matrix: Matrix::translate(direct.offset.x, direct.offset.y),
        };
    }

    if can_draw_direct && !support_bilerp_atlas {
        return BoundsAndDeviceMatrixResult {
            bounds: Rect::make_empty(),
            device_matrix: Matrix::identity(),
        };
    }

    let Some(inverse) = creation_matrix.invert() else {
        return BoundsAndDeviceMatrixResult {
            bounds: Rect::make_empty(),
            device_matrix: Matrix::identity(),
        };
    };

    let mut device_matrix = Matrix::identity();
    device_matrix.set_concat(&position_matrix, &inverse);
    BoundsAndDeviceMatrixResult {
        bounds: creation_bounds,
        device_matrix,
    }
}

/// Quad corner vertex with screen position and atlas UV coordinates.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AtlasQuadVertex {
    pub pos: Point,
    pub uv: [u16; 2],
}

/// Computes clipped 2D direct-mask glyph quad geometry & atlas UVs.
pub fn clip_direct_glyph_quad(
    left_top: Point,
    draw_offset: Vector,
    atlas_l: u16,
    atlas_t: u16,
    atlas_r: u16,
    atlas_b: u16,
    clip_rect: Option<Rect>,
) -> Option<[AtlasQuadVertex; 4]> {
    let w = (atlas_r.saturating_sub(atlas_l)) as f32;
    let h = (atlas_b.saturating_sub(atlas_t)) as f32;
    let mut l = left_top.x + draw_offset.x;
    let mut t = left_top.y + draw_offset.y;
    let mut r = l + w;
    let mut b = t + h;
    let mut u0 = atlas_l;
    let mut v0 = atlas_t;
    let mut u1 = atlas_r;
    let mut v1 = atlas_b;

    if let Some(clip) = clip_rect {
        if r <= clip.left || l >= clip.right || b <= clip.top || t >= clip.bottom {
            return None;
        }
        if l < clip.left {
            let dl = (clip.left - l).round() as u16;
            l = clip.left;
            u0 = u0.saturating_add(dl).min(u1);
        }
        if r > clip.right {
            let dr = (r - clip.right).round() as u16;
            r = clip.right;
            u1 = u1.saturating_sub(dr).max(u0);
        }
        if t < clip.top {
            let dt = (clip.top - t).round() as u16;
            t = clip.top;
            v0 = v0.saturating_add(dt).min(v1);
        }
        if b > clip.bottom {
            let db = (b - clip.bottom).round() as u16;
            b = clip.bottom;
            v1 = v1.saturating_sub(db).max(v0);
        }
        if l >= r || t >= b {
            return None;
        }
    }

    Some([
        AtlasQuadVertex {
            pos: Point::new(l, t),
            uv: [u0, v0],
        },
        AtlasQuadVertex {
            pos: Point::new(l, b),
            uv: [u0, v1],
        },
        AtlasQuadVertex {
            pos: Point::new(r, t),
            uv: [u1, v0],
        },
        AtlasQuadVertex {
            pos: Point::new(r, b),
            uv: [u1, v1],
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_direct_position_boundaries() {
        assert!(valid_direct_position(Point::new(0.0, 0.0)));
        assert!(valid_direct_position(Point::new(
            MAX_DIRECT_COORD,
            -MAX_DIRECT_COORD
        )));
        assert!(!valid_direct_position(Point::new(
            MAX_DIRECT_COORD + 1.0,
            0.0
        )));
        assert!(!valid_direct_position(Point::new(0.5, 0.0)));
        assert!(!valid_direct_position(Point::new(f32::NAN, 0.0)));
        assert!(!valid_direct_position(Point::new(f32::INFINITY, 0.0)));
    }

    #[test]
    fn can_use_direct_checks_integer_translate() {
        let mut c = Matrix::identity();
        c.set_scale(2.0, 2.0);
        c.post_translate(10.0, 20.0);

        let mut p_ok = c;
        p_ok.post_translate(5.0, -3.0);
        let r_ok = can_use_direct(&c, &p_ok);
        assert!(r_ok.can_use_direct);
        assert_eq!(r_ok.offset, Vector::new(5.0, -3.0));

        let mut p_frac = c;
        p_frac.post_translate(0.25, 0.0);
        assert!(!can_use_direct(&c, &p_frac).can_use_direct);

        let mut p_scale = c;
        p_scale.mat[MSCALE_X] = 2.1;
        p_scale.type_mask = skia_rs_geometry::matrix::UNKNOWN_MASK;
        assert!(!can_use_direct(&c, &p_scale).can_use_direct);
    }

    #[test]
    fn device_rect_and_bounds_and_device_matrix() {
        let creation = Matrix::translate(10.0, 20.0);
        let bounds = Rect::from_ltrb(0.0, 0.0, 50.0, 30.0);

        // Direct integer translate
        let pos = Matrix::translate(15.0, 22.0);
        let res = device_rect_and_check_transform(true, &creation, bounds, &pos);
        assert!(res.is_direct);
        assert_eq!(res.device_rect, Rect::from_ltrb(5.0, 2.0, 55.0, 32.0));

        // Non-direct fractional translate with bilerp disabled -> empty bounds
        let mut local = Matrix::identity();
        local.set_translate(10.5, 20.0);
        let no_bilerp =
            bounds_and_device_matrix(true, &creation, bounds, &local, Point::new(0.0, 0.0), false);
        assert!(no_bilerp.bounds.is_empty());

        // With bilerp enabled -> valid bounds + relative transform
        let with_bilerp =
            bounds_and_device_matrix(true, &creation, bounds, &local, Point::new(0.0, 0.0), true);
        assert_eq!(with_bilerp.bounds, bounds);
        assert!((with_bilerp.device_matrix.mat[MTRANS_X] - 0.5).abs() < 1e-6);

        // Singular creation matrix -> empty bounds
        let mut singular = Matrix::identity();
        singular.set_scale(0.0, 0.0);
        let res_sing = device_rect_and_check_transform(false, &singular, bounds, &pos);
        assert!(!res_sing.is_direct);
        assert!(res_sing.device_rect.is_empty());
    }

    #[test]
    fn direct_quad_clipping() {
        let quad = clip_direct_glyph_quad(
            Point::new(10.0, 10.0),
            Vector::new(0.0, 0.0),
            0,
            0,
            20,
            20,
            Some(Rect::from_ltrb(15.0, 12.0, 25.0, 30.0)),
        )
        .unwrap();
        assert_eq!(quad[0].pos, Point::new(15.0, 12.0));
        assert_eq!(quad[0].uv, [5, 2]);
        assert_eq!(quad[3].pos, Point::new(25.0, 30.0));
        assert_eq!(quad[3].uv, [15, 20]);
    }
}
