//! Safe Rust helpers for `sksg::Scene`.

use crate::math::Matrix3;

/// Root CTM used by `Scene::revalidate` (`SkMatrix::I()`).
#[inline]
pub const fn scene_root_ctm() -> Matrix3 {
    Matrix3::IDENTITY
}
