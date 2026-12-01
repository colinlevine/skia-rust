#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module P4.4 (`skia-rs-ganesh-geom`), covering all 13 active
//! Ganesh geometry & tessellation C++ source files in `skia_ganesh_private`:
//!
//! - `src/gpu/ganesh/geometry/GrPathUtils.cpp` -> [`path_utils`]
//! - `src/gpu/ganesh/geometry/GrQuad.cpp` & `GrQuadUtils.cpp` -> [`quad`]
//! - `src/gpu/ganesh/geometry/GrShape.cpp` & `GrStyledShape.cpp` -> [`shape`]
//! - `src/gpu/ganesh/geometry/GrAAConvexTessellator.cpp` -> [`aa_convex_tessellator`]
//! - `src/gpu/ganesh/geometry/GrTriangulator.cpp` & `GrAATriangulator.cpp` -> [`triangulator`]
//! - `src/gpu/ganesh/tessellate/GrTessellationShader.cpp`,
//!   `GrPathTessellationShader.cpp`, `GrStrokeTessellationShader.cpp`,
//!   `PathTessellator.cpp`, `StrokeTessellator.cpp` -> [`tessellate`]

pub mod aa_convex_tessellator;
pub mod path_utils;
pub mod quad;
pub mod shape;
pub mod tessellate;
pub mod triangulator;

/// Matches C++ `sk_float_round(x) = (float)std::floor((double)x + 0.5)`.
#[inline]
pub(crate) fn sk_float_round(x: f32) -> f32 {
    ((x as f64) + 0.5_f64).floor() as f32
}

/// Matches C++ `SkPointPriv::MakeOrthog(vec, side)`.
/// `side = -1` (kLeft_Side) -> `(vec.y, -vec.x)`.
/// `side = 1` (kRight_Side) -> `(-vec.y, vec.x)`.
#[inline]
pub(crate) fn make_orthog(v: skia_rs_geometry::Point, right_side: bool) -> skia_rs_geometry::Point {
    if right_side {
        skia_rs_geometry::Point::new(-v.y, v.x)
    } else {
        skia_rs_geometry::Point::new(v.y, -v.x)
    }
}

#[inline]
pub(crate) fn matrix_map_point(
    m: &skia_rs_geometry::Matrix,
    p: skia_rs_geometry::Point,
) -> skia_rs_geometry::Point {
    let mut dst = [skia_rs_geometry::Point::ZERO];
    m.map_points(&mut dst, &[p]);
    dst[0]
}

#[inline]
pub(crate) fn matrix_map_vector(
    m: &skia_rs_geometry::Matrix,
    v: skia_rs_geometry::Point,
) -> skia_rs_geometry::Point {
    let mut dst = [skia_rs_geometry::Point::ZERO];
    m.map_vectors(&mut dst, &[v]);
    dst[0]
}
