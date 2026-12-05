//! 3D camera projection and look-at matrix computation (`modules/skottie/src/Camera.cpp`).

use crate::transform::{m44_concat, m44_rotate, m44_scale, m44_translate};
use crate::{degrees_to_radians, ieee_float_divide};
use skia_rs_geometry::{M44, V3};

/// Default After Effects camera zoom distance (`Camera.cpp`: `kDefaultAEZoom`).
pub const DEFAULT_AE_ZOOM: f32 = 879.13_f32;

/// AE camera type (`one-node` vs `two-node`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraType {
    /// Implicitly facing forward (decreasing z), does not auto-orient.
    OneNode = 0,
    /// Explicitly facing a point of interest (the anchor point), auto-orients.
    TwoNode = 1,
}

/// Computes the camera point of interest (`CameraAdaper::poi`).
#[inline]
pub fn compute_camera_poi(
    camera_type: CameraType,
    pos: [f32; 3],
    anchor_point: [f32; 3],
) -> [f32; 3] {
    match camera_type {
        CameraType::OneNode => [pos[0], pos[1], -pos[2] - 1.0],
        CameraType::TwoNode => [anchor_point[0], anchor_point[1], -anchor_point[2]],
    }
}

/// Computes the 4x4 column-major camera projection + view matrix matching
/// `ComputeCameraMatrix` in `Camera.cpp`.
pub fn compute_camera_matrix(
    position: [f32; 3],
    poi: [f32; 3],
    rotation: [f32; 3],
    viewport_w: f32,
    viewport_h: f32,
    zoom: f32,
) -> [f32; 16] {
    // cam_t = Rotate(Z, -rot.z) * Rotate(Y, rot.y) * Rotate(X, rot.x)
    //       * LookAt({pos.x, pos.y, -pos.z}, poi, {0, 1, 0}) * Scale(1, 1, -1)
    let cam_t = m44_rotate(V3::new(0.0, 0.0, 1.0), degrees_to_radians(-rotation[2]));
    let cam_t = m44_concat(
        &cam_t,
        &m44_rotate(V3::new(0.0, 1.0, 0.0), degrees_to_radians(rotation[1])),
    );
    let cam_t = m44_concat(
        &cam_t,
        &m44_rotate(V3::new(1.0, 0.0, 0.0), degrees_to_radians(rotation[0])),
    );
    let look_at = M44::look_at(
        V3::new(position[0], position[1], -position[2]),
        V3::new(poi[0], poi[1], poi[2]),
        V3::new(0.0, 1.0, 0.0),
    );
    let cam_t = m44_concat(&cam_t, &look_at);
    let cam_t = m44_concat(&cam_t, &m44_scale(1.0, 1.0, -1.0));

    let view_size = if viewport_w < viewport_h {
        viewport_h
    } else {
        viewport_w
    };
    let view_distance = zoom;
    let view_angle = ieee_float_divide(view_size * 0.5, view_distance).atan();

    let persp_t = m44_concat(
        &m44_scale(view_size * 0.5, view_size * 0.5, 1.0),
        &M44::perspective(0.0, view_distance, 2.0 * view_angle),
    );

    let center_t = m44_translate(viewport_w * 0.5, viewport_h * 0.5, 0.0);
    let res = m44_concat(&center_t, &persp_t);
    let res = m44_concat(&res, &cam_t);
    res.mat
}

/// Computes the implicit/default 3D camera transform for a viewport
/// (`CameraAdaper::DefaultCameraTransform`).
pub fn default_camera_matrix(viewport_w: f32, viewport_h: f32) -> [f32; 16] {
    let cx = viewport_w * 0.5;
    let cy = viewport_h * 0.5;
    let pos = [cx, cy, -DEFAULT_AE_ZOOM];
    let poi = [pos[0], pos[1], -pos[2] - 1.0];
    let rot = [0.0, 0.0, 0.0];
    compute_camera_matrix(pos, poi, rot, viewport_w, viewport_h, DEFAULT_AE_ZOOM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_camera_projection() {
        let w = 400.0;
        let h = 300.0;
        let mat = M44 {
            mat: default_camera_matrix(w, h),
        };
        // Center point (w/2, h/2, 0) maps exactly to itself.
        let center = mat.map(200.0, 150.0, 0.0, 1.0);
        assert!((center.x / center.w - 200.0).abs() < 1e-4);
        assert!((center.y / center.w - 150.0).abs() < 1e-4);

        // SkM44::Perspective keeps m(3,3) = 1, so at z=0 w = zoom + 1.
        let scale = DEFAULT_AE_ZOOM / (DEFAULT_AE_ZOOM + 1.0);
        for (px, py) in [(0.0, 0.0), (400.0, 300.0), (123.0, 45.0)] {
            let v = mat.map(px, py, 0.0, 1.0);
            let expected_x = 200.0 + (px - 200.0) * scale;
            let expected_y = 150.0 + (py - 150.0) * scale;
            assert!((v.x / v.w - expected_x).abs() < 1e-3);
            assert!((v.y / v.w - expected_y).abs() < 1e-3);
        }
    }

    #[test]
    fn test_two_node_camera_rotation() {
        let mat = compute_camera_matrix(
            [100.0, 100.0, -500.0],
            [100.0, 100.0, 0.0],
            [10.0, 20.0, 30.0],
            200.0,
            200.0,
            500.0,
        );
        assert!(mat.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn test_camera_poi() {
        assert_eq!(
            compute_camera_poi(CameraType::OneNode, [10.0, 20.0, -500.0], [1.0, 2.0, 3.0]),
            [10.0, 20.0, 499.0]
        );
        assert_eq!(
            compute_camera_poi(CameraType::TwoNode, [10.0, 20.0, -500.0], [1.0, 2.0, 3.0]),
            [1.0, 2.0, -3.0]
        );
    }
}
