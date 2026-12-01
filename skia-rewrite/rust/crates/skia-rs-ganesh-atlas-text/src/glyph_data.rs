//! Safe Rust port of `src/gpu/ganesh/text/GlyphData.cpp` and `src/gpu/ganesh/text/GlyphData.h`.

use skia_rs_geometry::{IRect, Matrix, Point, Point3, Vector};
use skia_rs_gpu_text::GpuMaskFormat;

/// Mirrors `AtlasPt` in `GlyphData.cpp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AtlasPt {
    pub u: u16,
    pub v: u16,
}

/// Mirrors `Mask2DVertex` (16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Mask2DVertex {
    pub device_pos: Point,
    pub color: u32,
    pub atlas_pos: AtlasPt,
}

/// Mirrors `ARGB2DVertex` (12 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Argb2DVertex {
    pub device_pos: Point,
    pub atlas_pos: AtlasPt,
}

/// Mirrors `Mask3DVertex` (20 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Mask3DVertex {
    pub device_pos: Point3,
    pub color: u32,
    pub atlas_pos: AtlasPt,
}

/// Mirrors `ARGB3DVertex` (16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Argb3DVertex {
    pub device_pos: Point3,
    pub atlas_pos: AtlasPt,
}

pub const MASK_2D_VERTEX_SIZE: usize = core::mem::size_of::<Mask2DVertex>();
pub const ARGB_2D_VERTEX_SIZE: usize = core::mem::size_of::<Argb2DVertex>();
pub const MASK_3D_VERTEX_SIZE: usize = core::mem::size_of::<Mask3DVertex>();
pub const ARGB_3D_VERTEX_SIZE: usize = core::mem::size_of::<Argb3DVertex>();

/// Mirrors `GlyphData::vertexStride`.
#[inline]
pub const fn vertex_stride(mask_format: GpuMaskFormat, has_perspective: bool) -> usize {
    if !matches!(mask_format, GpuMaskFormat::Argb) {
        if has_perspective {
            MASK_3D_VERTEX_SIZE
        } else {
            MASK_2D_VERTEX_SIZE
        }
    } else if has_perspective {
        ARGB_3D_VERTEX_SIZE
    } else {
        ARGB_2D_VERTEX_SIZE
    }
}

/// Mirrors the generation-update condition in `GlyphData::regenerateAtlas`.
#[inline]
pub const fn should_update_atlas_generation(
    success: bool,
    begin: i32,
    glyphs_placed_in_atlas: i32,
    total_glyph_count: i32,
) -> bool {
    success && begin == 0 && glyphs_placed_in_atlas == total_glyph_count
}

#[inline]
fn write_mask_2d_vertex(dst: &mut [u8], pos: Point, color: u32, u: u16, v: u16) {
    dst[0..4].copy_from_slice(&pos.x.to_ne_bytes());
    dst[4..8].copy_from_slice(&pos.y.to_ne_bytes());
    dst[8..12].copy_from_slice(&color.to_ne_bytes());
    dst[12..14].copy_from_slice(&u.to_ne_bytes());
    dst[14..16].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
fn write_argb_2d_vertex(dst: &mut [u8], pos: Point, u: u16, v: u16) {
    dst[0..4].copy_from_slice(&pos.x.to_ne_bytes());
    dst[4..8].copy_from_slice(&pos.y.to_ne_bytes());
    dst[8..10].copy_from_slice(&u.to_ne_bytes());
    dst[10..12].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
fn write_mask_3d_vertex(dst: &mut [u8], pos: Point3, color: u32, u: u16, v: u16) {
    dst[0..4].copy_from_slice(&pos.x.to_ne_bytes());
    dst[4..8].copy_from_slice(&pos.y.to_ne_bytes());
    dst[8..12].copy_from_slice(&pos.z.to_ne_bytes());
    dst[12..16].copy_from_slice(&color.to_ne_bytes());
    dst[16..18].copy_from_slice(&u.to_ne_bytes());
    dst[18..20].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
fn write_argb_3d_vertex(dst: &mut [u8], pos: Point3, u: u16, v: u16) {
    dst[0..4].copy_from_slice(&pos.x.to_ne_bytes());
    dst[4..8].copy_from_slice(&pos.y.to_ne_bytes());
    dst[8..12].copy_from_slice(&pos.z.to_ne_bytes());
    dst[12..14].copy_from_slice(&u.to_ne_bytes());
    dst[14..16].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
fn write_2d_quad(
    dst: &mut [u8],
    is_argb: bool,
    color: u32,
    lt: Point,
    lb: Point,
    rt: Point,
    rb: Point,
    uvs: [u16; 4],
) {
    let [al, at, ar, ab] = uvs;
    if is_argb {
        write_argb_2d_vertex(&mut dst[0..12], lt, al, at);
        write_argb_2d_vertex(&mut dst[12..24], lb, al, ab);
        write_argb_2d_vertex(&mut dst[24..36], rt, ar, at);
        write_argb_2d_vertex(&mut dst[36..48], rb, ar, ab);
    } else {
        write_mask_2d_vertex(&mut dst[0..16], lt, color, al, at);
        write_mask_2d_vertex(&mut dst[16..32], lb, color, al, ab);
        write_mask_2d_vertex(&mut dst[32..48], rt, color, ar, at);
        write_mask_2d_vertex(&mut dst[48..64], rb, color, ar, ab);
    }
}

#[inline]
fn write_3d_quad(
    dst: &mut [u8],
    is_argb: bool,
    color: u32,
    lt: Point3,
    lb: Point3,
    rt: Point3,
    rb: Point3,
    uvs: [u16; 4],
) {
    let [al, at, ar, ab] = uvs;
    if is_argb {
        write_argb_3d_vertex(&mut dst[0..16], lt, al, at);
        write_argb_3d_vertex(&mut dst[16..32], lb, al, ab);
        write_argb_3d_vertex(&mut dst[32..48], rt, ar, at);
        write_argb_3d_vertex(&mut dst[48..64], rb, ar, ab);
    } else {
        write_mask_3d_vertex(&mut dst[0..20], lt, color, al, at);
        write_mask_3d_vertex(&mut dst[20..40], lb, color, al, ab);
        write_mask_3d_vertex(&mut dst[40..60], rt, color, ar, at);
        write_mask_3d_vertex(&mut dst[60..80], rb, color, ar, ab);
    }
}

/// Exact port of `fillDirectNoClipping` & `fillDirectClipped` in `GlyphData.cpp`.
pub fn fill_direct_vertices(
    uvs_list: &[[u16; 4]],
    top_lefts: &[Point],
    mask_format: GpuMaskFormat,
    color: u32,
    origin_offset: Vector,
    clip: Option<IRect>,
    out_bytes: &mut [u8],
) {
    let count = uvs_list.len().min(top_lefts.len());
    let is_argb = matches!(mask_format, GpuMaskFormat::Argb);
    let quad_bytes = if is_argb {
        4 * ARGB_2D_VERTEX_SIZE
    } else {
        4 * MASK_2D_VERTEX_SIZE
    };
    debug_assert!(out_bytes.len() >= count * quad_bytes);

    match clip {
        None => {
            for i in 0..count {
                let [al, at, ar, ab] = uvs_list[i];
                let w = ar.wrapping_sub(al) as f32;
                let h = ab.wrapping_sub(at) as f32;
                let dl = top_lefts[i].x + origin_offset.x;
                let dt = top_lefts[i].y + origin_offset.y;
                let dr = dl + w;
                let db = dt + h;
                let dst = &mut out_bytes[i * quad_bytes..(i + 1) * quad_bytes];
                write_2d_quad(
                    dst,
                    is_argb,
                    color,
                    Point::new(dl, dt),
                    Point::new(dl, db),
                    Point::new(dr, dt),
                    Point::new(dr, db),
                    [al, at, ar, ab],
                );
            }
        }
        Some(clip_rect) => {
            for i in 0..count {
                let [mut al, mut at, mut ar, mut ab] = uvs_list[i];
                let w = ar.wrapping_sub(al);
                let h = ab.wrapping_sub(at);
                let l = top_lefts[i].x + origin_offset.x;
                let t = top_lefts[i].y + origin_offset.y;
                let dev_irect = IRect {
                    left: l as i32,
                    top: t as i32,
                    right: (l + (w as f32)) as i32,
                    bottom: (t + (h as f32)) as i32,
                };

                let (dl, dt, dr, db) = if clip_rect.left <= dev_irect.left
                    && clip_rect.top <= dev_irect.top
                    && clip_rect.right >= dev_irect.right
                    && clip_rect.bottom >= dev_irect.bottom
                {
                    (
                        dev_irect.left as f32,
                        dev_irect.top as f32,
                        dev_irect.right as f32,
                        dev_irect.bottom as f32,
                    )
                } else {
                    let mut clipped = IRect::make_empty();
                    if clipped.intersect_pair(dev_irect, clip_rect) {
                        al = ((al as i32) + (clipped.left - dev_irect.left)) as u16;
                        at = ((at as i32) + (clipped.top - dev_irect.top)) as u16;
                        ar = ((ar as i32) + (clipped.right - dev_irect.right)) as u16;
                        ab = ((ab as i32) + (clipped.bottom - dev_irect.bottom)) as u16;
                        (
                            clipped.left as f32,
                            clipped.top as f32,
                            clipped.right as f32,
                            clipped.bottom as f32,
                        )
                    } else {
                        al = 0;
                        at = 0;
                        ar = 0;
                        ab = 0;
                        (0.0, 0.0, 0.0, 0.0)
                    }
                };

                let dst = &mut out_bytes[i * quad_bytes..(i + 1) * quad_bytes];
                write_2d_quad(
                    dst,
                    is_argb,
                    color,
                    Point::new(dl, dt),
                    Point::new(dl, db),
                    Point::new(dr, dt),
                    Point::new(dr, db),
                    [al, at, ar, ab],
                );
            }
        }
    }
}

/// Exact port of `fill2D` in `GlyphData.cpp`.
pub fn fill_transformed_2d_vertices(
    uvs_list: &[[u16; 4]],
    top_lefts: &[Point],
    mask_format: GpuMaskFormat,
    color: u32,
    view_difference: &Matrix,
    out_bytes: &mut [u8],
) {
    let count = uvs_list.len().min(top_lefts.len());
    let is_argb = matches!(mask_format, GpuMaskFormat::Argb);
    let quad_bytes = if is_argb {
        4 * ARGB_2D_VERTEX_SIZE
    } else {
        4 * MASK_2D_VERTEX_SIZE
    };
    debug_assert!(out_bytes.len() >= count * quad_bytes);

    for i in 0..count {
        let uvs = uvs_list[i];
        let w = uvs[2].wrapping_sub(uvs[0]) as f32;
        let h = uvs[3].wrapping_sub(uvs[1]) as f32;
        let l = top_lefts[i].x;
        let t = top_lefts[i].y;
        let r = l + w;
        let b = t + h;

        let src = [
            Point::new(l, t),
            Point::new(l, b),
            Point::new(r, t),
            Point::new(r, b),
        ];
        let mut mapped = [Point::new(0.0, 0.0); 4];
        view_difference.map_points(&mut mapped, &src);

        let dst = &mut out_bytes[i * quad_bytes..(i + 1) * quad_bytes];
        write_2d_quad(dst, is_argb, color, mapped[0], mapped[1], mapped[2], mapped[3], uvs);
    }
}

/// Exact port of `fill3D` in `GlyphData.cpp`.
pub fn fill_transformed_3d_vertices(
    uvs_list: &[[u16; 4]],
    top_lefts: &[Point],
    mask_format: GpuMaskFormat,
    color: u32,
    view_difference: &Matrix,
    out_bytes: &mut [u8],
) {
    let count = uvs_list.len().min(top_lefts.len());
    let is_argb = matches!(mask_format, GpuMaskFormat::Argb);
    let quad_bytes = if is_argb {
        4 * ARGB_3D_VERTEX_SIZE
    } else {
        4 * MASK_3D_VERTEX_SIZE
    };
    debug_assert!(out_bytes.len() >= count * quad_bytes);

    for i in 0..count {
        let uvs = uvs_list[i];
        let w = uvs[2].wrapping_sub(uvs[0]) as f32;
        let h = uvs[3].wrapping_sub(uvs[1]) as f32;
        let l = top_lefts[i].x;
        let t = top_lefts[i].y;
        let r = l + w;
        let b = t + h;

        let src = [
            Point::new(l, t),
            Point::new(l, b),
            Point::new(r, t),
            Point::new(r, b),
        ];
        let mut mapped = [Point3::new(0.0, 0.0, 0.0); 4];
        view_difference.map_points_to_homogeneous(&mut mapped, &src);

        let dst = &mut out_bytes[i * quad_bytes..(i + 1) * quad_bytes];
        write_3d_quad(dst, is_argb, color, mapped[0], mapped[1], mapped[2], mapped[3], uvs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_strides_match_cpp_structs() {
        assert_eq!(MASK_2D_VERTEX_SIZE, 16);
        assert_eq!(ARGB_2D_VERTEX_SIZE, 12);
        assert_eq!(MASK_3D_VERTEX_SIZE, 20);
        assert_eq!(ARGB_3D_VERTEX_SIZE, 16);

        assert_eq!(vertex_stride(GpuMaskFormat::A8, false), 16);
        assert_eq!(vertex_stride(GpuMaskFormat::A565, false), 16);
        assert_eq!(vertex_stride(GpuMaskFormat::A8, true), 20);
        assert_eq!(vertex_stride(GpuMaskFormat::Argb, false), 12);
        assert_eq!(vertex_stride(GpuMaskFormat::Argb, true), 16);
    }

    #[test]
    fn direct_unclipped_and_clipped_vertex_generation() {
        // Page index 1 in bits 13..14 -> 0x2000; U in [10, 20), V in [5, 15)
        let uvs = [[0x2000 | 10, 5, 0x2000 | 20, 15]];
        let top_lefts = [Point::new(100.0, 200.0)];
        let color = 0xFF11_2233;

        // Unclipped Mask2D
        let mut buf = vec![0u8; 4 * MASK_2D_VERTEX_SIZE];
        fill_direct_vertices(
            &uvs,
            &top_lefts,
            GpuMaskFormat::A8,
            color,
            Vector::new(2.0, -3.0),
            None,
            &mut buf,
        );
        // Vertex 0: (102, 197), color, (0x200A, 5)
        let v0x = f32::from_ne_bytes(buf[0..4].try_into().unwrap());
        let v0y = f32::from_ne_bytes(buf[4..8].try_into().unwrap());
        let v0c = u32::from_ne_bytes(buf[8..12].try_into().unwrap());
        let v0u = u16::from_ne_bytes(buf[12..14].try_into().unwrap());
        let v0v = u16::from_ne_bytes(buf[14..16].try_into().unwrap());
        assert_eq!((v0x, v0y, v0c, v0u, v0v), (102.0, 197.0, color, 0x200A, 5));

        // Vertex 3 (R, B): (112, 207), color, (0x2014, 15)
        let off3 = 3 * MASK_2D_VERTEX_SIZE;
        let v3x = f32::from_ne_bytes(buf[off3..off3 + 4].try_into().unwrap());
        let v3y = f32::from_ne_bytes(buf[off3 + 4..off3 + 8].try_into().unwrap());
        assert_eq!((v3x, v3y), (112.0, 207.0));

        // Clipped partially: clip [105, 199, 109, 204]
        let mut cbuf = vec![0u8; 4 * MASK_2D_VERTEX_SIZE];
        fill_direct_vertices(
            &uvs,
            &top_lefts,
            GpuMaskFormat::A8,
            color,
            Vector::new(2.0, -3.0),
            Some(IRect {
                left: 105,
                top: 199,
                right: 109,
                bottom: 204,
            }),
            &mut cbuf,
        );
        let c0x = f32::from_ne_bytes(cbuf[0..4].try_into().unwrap());
        let c0y = f32::from_ne_bytes(cbuf[4..8].try_into().unwrap());
        let c0u = u16::from_ne_bytes(cbuf[12..14].try_into().unwrap());
        let c0v = u16::from_ne_bytes(cbuf[14..16].try_into().unwrap());
        assert_eq!((c0x, c0y), (105.0, 199.0));
        // al shifted by +3 (105-102), at shifted by +2 (199-197)
        assert_eq!((c0u, c0v), (0x2000 | 13, 7));

        // Fully clipped -> zeroed
        let mut zbuf = vec![0xFFu8; 4 * ARGB_2D_VERTEX_SIZE];
        fill_direct_vertices(
            &uvs,
            &top_lefts,
            GpuMaskFormat::Argb,
            color,
            Vector::new(0.0, 0.0),
            Some(IRect {
                left: 0,
                top: 0,
                right: 10,
                bottom: 10,
            }),
            &mut zbuf,
        );
        assert!(zbuf.iter().all(|&b| b == 0));
    }

    #[test]
    fn transformed_2d_and_3d_vertices() {
        let uvs = [[0, 0, 10, 20]];
        let top_lefts = [Point::new(5.0, 6.0)];
        let mut m = Matrix::identity();
        m.set_scale(2.0, 3.0);

        let mut buf2 = vec![0u8; 4 * MASK_2D_VERTEX_SIZE];
        fill_transformed_2d_vertices(&uvs, &top_lefts, GpuMaskFormat::A8, 0xFFFF_FFFF, &m, &mut buf2);
        let v3 = 3 * MASK_2D_VERTEX_SIZE;
        // (5+10)*2 = 30, (6+20)*3 = 78
        assert_eq!(f32::from_ne_bytes(buf2[v3..v3 + 4].try_into().unwrap()), 30.0);
        assert_eq!(f32::from_ne_bytes(buf2[v3 + 4..v3 + 8].try_into().unwrap()), 78.0);

        // Perspective 3D
        let mut p = Matrix::identity();
        p.mat[6] = 0.01;
        p.type_mask = skia_rs_geometry::matrix::UNKNOWN_MASK;
        let mut buf3 = vec![0u8; 4 * ARGB_3D_VERTEX_SIZE];
        fill_transformed_3d_vertices(&uvs, &top_lefts, GpuMaskFormat::Argb, 0, &p, &mut buf3);
        let z0 = f32::from_ne_bytes(buf3[8..12].try_into().unwrap());
        assert!((z0 - (0.01 * 5.0 + 1.0)).abs() < 1e-6);
    }
}
