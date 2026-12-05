//! 2D and 3D Lottie layer transforms (`modules/skottie/src/Transform.cpp`),
//! built on `skia-rs-geometry` for bit-exact `SkMatrix` / `SkM44` parity.

use crate::{degrees_to_radians, pin_f32, radians_to_degrees};
use skia_rs_geometry::{Matrix, M44, V3};

/// AE maximum skew angle limit (`Transform.cpp`: `kMaxSkewAngle = 85`).
pub const MAX_SKEW_ANGLE: f32 = 85.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2DParams {
    pub anchor_point: [f32; 2],
    pub position: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub skew: f32,
    pub skew_axis: f32,
    pub orientation: f32,
}

impl Default for Transform2DParams {
    fn default() -> Self {
        Self {
            anchor_point: [0.0, 0.0],
            position: [0.0, 0.0],
            scale: [100.0, 100.0],
            rotation: 0.0,
            skew: 0.0,
            skew_axis: 0.0,
            orientation: 0.0,
        }
    }
}

#[inline]
fn matrix_concat(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = Matrix::identity();
    out.set_concat(a, b);
    out
}

#[inline]
fn matrix_rotate_deg(deg: f32) -> Matrix {
    let mut m = Matrix::identity();
    m.set_rotate(deg);
    m
}

/// Exact match for `SkMatrix::RotateRad(rad)` (`RotateDeg(SkRadiansToDegrees(rad))`).
#[inline]
fn matrix_rotate_rad(rad: f32) -> Matrix {
    matrix_rotate_deg(radians_to_degrees(rad))
}

#[inline]
fn matrix_skew(kx: f32, ky: f32) -> Matrix {
    let mut m = Matrix::identity();
    m.set_skew(kx, ky);
    m
}

#[inline]
fn matrix_scale(sx: f32, sy: f32) -> Matrix {
    let mut m = Matrix::identity();
    m.set_scale(sx, sy);
    m
}

/// Computes the 3x3 row-major matrix matching `TransformAdapter2D::totalMatrix()`.
pub fn compute_transform_2d(params: &Transform2DParams) -> [f32; 9] {
    let skew_matrix = if params.skew == 0.0 {
        Matrix::identity()
    } else {
        let sk = -degrees_to_radians(pin_f32(params.skew, -MAX_SKEW_ANGLE, MAX_SKEW_ANGLE));
        let sa = degrees_to_radians(params.skew_axis);
        let a = matrix_concat(&matrix_rotate_rad(sa), &matrix_skew(sk.tan(), 0.0));
        matrix_concat(&a, &matrix_rotate_rad(-sa))
    };

    let t_pos = Matrix::translate(params.position[0], params.position[1]);
    let t_rot = matrix_rotate_deg(params.rotation + params.orientation);
    let t_scl = matrix_scale(params.scale[0] / 100.0, params.scale[1] / 100.0);
    let t_anc = Matrix::translate(-params.anchor_point[0], -params.anchor_point[1]);

    // Left-to-right multiplication order matching C++ operator*:
    // (((T_pos * T_rot) * T_skew) * T_scale) * T_anchor
    let m = matrix_concat(&t_pos, &t_rot);
    let m = matrix_concat(&m, &skew_matrix);
    let m = matrix_concat(&m, &t_scl);
    let m = matrix_concat(&m, &t_anc);
    m.mat
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform3DParams {
    pub anchor_point: [f32; 3],
    pub position: [f32; 3],
    pub scale: [f32; 3],
    pub orientation: [f32; 3],
    pub rx: f32,
    pub ry: f32,
    pub rz: f32,
}

impl Default for Transform3DParams {
    fn default() -> Self {
        Self {
            anchor_point: [0.0, 0.0, 0.0],
            position: [0.0, 0.0, 0.0],
            scale: [100.0, 100.0, 100.0],
            orientation: [0.0, 0.0, 0.0],
            rx: 0.0,
            ry: 0.0,
            rz: 0.0,
        }
    }
}

#[inline]
pub(crate) fn m44_concat(a: &M44, b: &M44) -> M44 {
    let mut out = M44::identity();
    out.set_concat(a, b);
    out
}

#[inline]
pub(crate) fn m44_translate(x: f32, y: f32, z: f32) -> M44 {
    M44::from_rows_scalar(
        1.0, 0.0, 0.0, x,
        0.0, 1.0, 0.0, y,
        0.0, 0.0, 1.0, z,
        0.0, 0.0, 0.0, 1.0,
    )
}

#[inline]
pub(crate) fn m44_scale(x: f32, y: f32, z: f32) -> M44 {
    M44::from_rows_scalar(
        x, 0.0, 0.0, 0.0,
        0.0, y, 0.0, 0.0,
        0.0, 0.0, z, 0.0,
        0.0, 0.0, 0.0, 1.0,
    )
}

#[inline]
pub(crate) fn m44_rotate(axis: V3, radians: f32) -> M44 {
    let mut m = M44::identity();
    m.set_rotate(axis, radians);
    m
}

/// Combines 3D orientation vector and axis-wise `(rx, ry, rz)` rotations.
#[inline]
pub fn compute_3d_rotation(orientation: [f32; 3], rx: f32, ry: f32, rz: f32) -> [f32; 3] {
    [orientation[0] + rx, orientation[1] + ry, orientation[2] + rz]
}

/// Computes the 4x4 column-major matrix matching `TransformAdapter3D::totalMatrix()`.
pub fn compute_transform_3d(params: &Transform3DParams) -> [f32; 16] {
    let rot = compute_3d_rotation(params.orientation, params.rx, params.ry, params.rz);

    let m = m44_translate(params.position[0], params.position[1], params.position[2]);
    let m = m44_concat(&m, &m44_rotate(V3::new(1.0, 0.0, 0.0), degrees_to_radians(rot[0])));
    let m = m44_concat(&m, &m44_rotate(V3::new(0.0, 1.0, 0.0), degrees_to_radians(rot[1])));
    let m = m44_concat(&m, &m44_rotate(V3::new(0.0, 0.0, 1.0), degrees_to_radians(rot[2])));
    let m = m44_concat(
        &m,
        &m44_scale(
            params.scale[0] / 100.0,
            params.scale[1] / 100.0,
            params.scale[2] / 100.0,
        ),
    );
    let m = m44_concat(
        &m,
        &m44_translate(
            -params.anchor_point[0],
            -params.anchor_point[1],
            -params.anchor_point[2],
        ),
    );
    m.mat
}

/// Returns `true` iff `mat` is element-wise equal to the 4x4 identity matrix.
#[inline]
pub fn m44_is_identity(mat: &[f32; 16]) -> bool {
    M44 { mat: *mat } == M44::identity()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_transform_2d_identity_and_components() {
        let p = Transform2DParams::default();
        let m = compute_transform_2d(&p);
        assert_eq!(m, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

        let p2 = Transform2DParams {
            anchor_point: [10.0, 20.0],
            position: [50.0, 60.0],
            scale: [200.0, 50.0],
            rotation: 90.0,
            skew: 0.0,
            skew_axis: 0.0,
            orientation: 0.0,
        };
        let m2 = compute_transform_2d(&p2);
        // Point (10, 20) maps to position (50, 60)
        let x = m2[0] * 10.0 + m2[1] * 20.0 + m2[2];
        let y = m2[3] * 10.0 + m2[4] * 20.0 + m2[5];
        assert!((x - 50.0).abs() < 1e-4);
        assert!((y - 60.0).abs() < 1e-4);
    }

    #[test]
    fn test_transform_2d_skew_clamping() {
        let mut p1 = Transform2DParams::default();
        p1.skew = 85.0;
        let mut p2 = Transform2DParams::default();
        p2.skew = 120.0; // clamped to 85
        assert_eq!(compute_transform_2d(&p1), compute_transform_2d(&p2));
    }

    #[test]
    fn test_transform_3d_identity_and_translation() {
        let p = Transform3DParams::default();
        let m = compute_transform_3d(&p);
        assert!(m44_is_identity(&m));

        let mut p2 = Transform3DParams::default();
        p2.position = [10.0, 20.0, 30.0];
        p2.anchor_point = [1.0, 2.0, 3.0];
        p2.scale = [200.0, 200.0, 200.0];
        let m2 = compute_transform_3d(&p2);
        assert!(!m44_is_identity(&m2));
        // Column-major: col 3 is translation
        assert!((m2[12] - 8.0).abs() < 1e-5);
        assert!((m2[13] - 16.0).abs() < 1e-5);
        assert!((m2[14] - 24.0).abs() < 1e-5);
    }
}
