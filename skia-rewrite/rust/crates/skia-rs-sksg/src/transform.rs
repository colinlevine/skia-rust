//! Safe Rust implementation of `sksg::Transform`, `Concat`, `Inverse`,
//! `Matrix<SkMatrix>`, `Matrix<SkM44>`, and `TransformEffect` logic.

use crate::math::{Matrix3, Matrix44, Point, Rect};

/// Transform representation choice matching `Transform::MakeConcat` / `MakeInverse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformDim {
    /// 3x3 `SkMatrix`
    M33,
    /// 4x4 `SkM44`
    M44,
}

/// Decides whether `Transform::MakeConcat(a, b)` promotes to 4x4.
#[inline]
pub const fn concat_dim(a_is_44: bool, b_is_44: bool) -> TransformDim {
    if a_is_44 || b_is_44 {
        TransformDim::M44
    } else {
        TransformDim::M33
    }
}

/// Decides whether `Transform::MakeInverse(t)` uses 4x4.
#[inline]
pub const fn inverse_dim(t_is_44: bool) -> TransformDim {
    if t_is_44 {
        TransformDim::M44
    } else {
        TransformDim::M33
    }
}

/// Composes two 3x3 matrices `A * B`.
#[inline]
pub fn concat_m33(a: Matrix3, b: Matrix3) -> Matrix3 {
    Matrix3::concat(a, b)
}

/// Composes two 4x4 matrices `A * B`.
#[inline]
pub fn concat_m44(a: Matrix44, b: Matrix44) -> Matrix44 {
    Matrix44::concat(a, b)
}

/// Inverts a 3x3 matrix, falling back to identity if singular (`Inverse<SkMatrix>`).
#[inline]
pub fn invert_m33_or_identity(m: Matrix3) -> Matrix3 {
    m.invert().unwrap_or(Matrix3::IDENTITY)
}

/// Inverts a 4x4 matrix, falling back to identity if singular (`Inverse<SkM44>`).
#[inline]
pub fn invert_m44_or_identity(m: Matrix44) -> Matrix44 {
    m.invert().unwrap_or(Matrix44::IDENTITY)
}

/// Computes the child CTM for `TransformEffect::onRevalidate`: `SkMatrix::Concat(ctm, m)`.
#[inline]
pub fn transform_effect_child_ctm(ctm: Matrix3, local: Matrix3) -> Matrix3 {
    Matrix3::concat(ctm, local)
}

/// Maps child bounds through `local` for `TransformEffect::onRevalidate`: `m.mapRect(&bounds)`.
#[inline]
pub fn transform_effect_map_bounds(local: Matrix3, child_bounds: Rect) -> Rect {
    local.map_rect(child_bounds)
}

/// Maps a hit-test point through `TransformEffect`'s 4x4 transform:
/// `TransformPriv::As<SkM44>(fTransform).map(p.fX, p.fY, 0, 0)` -> `{p4.x, p4.y}`.
#[inline]
pub fn transform_effect_map_hit_point(m44: Matrix44, p: Point) -> Point {
    m44.map_xy_zero_zw(p.x, p.y)
}
