#![forbid(unsafe_code)]

//! Safe Rust port of `src/utils/SkCamera.cpp` (`SkPatch3D`, `SkCamera3D`, `Sk3DView`).

use skia_rs_geometry::{M44, SK_SCALAR_PI, V3};

#[inline]
fn scalar_dot_div(a: [f32; 3], b: [f32; 3], denom: f32) -> f32 {
    let mut prod = 0.0_f32;
    prod += a[0] * b[0];
    prod += a[1] * b[1];
    prod += a[2] * b[2];
    prod / denom
}

#[inline]
fn v3_normalize(v: V3) -> V3 {
    v.scale(1.0_f32 / v.length())
}

#[inline]
fn v3_mul_componentwise(a: V3, b: V3) -> V3 {
    V3::new(a.x * b.x, a.y * b.y, a.z * b.z)
}

/// Port of `SkPatch3D`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Patch3D {
    pub u: V3,
    pub v: V3,
    pub origin: V3,
}

impl Default for Patch3D {
    fn default() -> Self {
        Self::new()
    }
}

impl Patch3D {
    #[inline]
    pub fn new() -> Self {
        Self {
            u: V3::new(1.0, 0.0, 0.0),
            v: V3::new(0.0, -1.0, 0.0),
            origin: V3::new(0.0, 0.0, 0.0),
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    #[inline]
    pub fn transform(&self, m: &M44) -> Self {
        let u4 = m.map(self.u.x, self.u.y, self.u.z, 0.0);
        let v4 = m.map(self.v.x, self.v.y, self.v.z, 0.0);
        let o4 = m.map(self.origin.x, self.origin.y, self.origin.z, 1.0);
        Self {
            u: V3::new(u4.x, u4.y, u4.z),
            v: V3::new(v4.x, v4.y, v4.z),
            origin: V3::new(o4.x, o4.y, o4.z),
        }
    }

    /// Matches `SkPatch3D::dotWith` bit-for-bit (preserving upstream `cy` formula).
    #[inline]
    pub fn dot_with(&self, dx: f32, dy: f32, dz: f32) -> f32 {
        let cx = self.u.y * self.v.z - self.u.z * self.v.y;
        let cy = self.u.z * self.v.x - self.u.x * self.v.y;
        let cz = self.u.x * self.v.y - self.u.y * self.v.x;
        cx * dx + cy * dy + cz * dz
    }

    #[inline]
    pub fn dot_with_v3(&self, v: V3) -> f32 {
        self.dot_with(v.x, v.y, v.z)
    }
}

/// Port of `SkCamera3D`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Camera3D {
    pub location: V3,
    pub axis: V3,
    pub zenith: V3,
    pub observer: V3,
    pub orientation: [f32; 9],
    pub need_to_update: bool,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self::new()
    }
}

impl Camera3D {
    #[inline]
    pub fn new() -> Self {
        let mut c = Self {
            location: V3::default(),
            axis: V3::default(),
            zenith: V3::default(),
            observer: V3::default(),
            orientation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            need_to_update: true,
        };
        c.reset();
        c
    }

    #[inline]
    pub fn reset(&mut self) {
        self.location = V3::new(0.0, 0.0, -576.0);
        self.axis = V3::new(0.0, 0.0, 1.0);
        self.zenith = V3::new(0.0, -1.0, 0.0);
        self.observer = V3::new(0.0, 0.0, self.location.z);
        self.need_to_update = true;
    }

    #[inline]
    pub fn update(&mut self) {
        self.need_to_update = true;
    }

    /// Matches `SkCamera3D::doUpdate` bit-for-bit.
    pub fn do_update(&mut self) {
        let axis = v3_normalize(self.axis);
        // Note: In Skia's SkM44.h, `SkV3 * SkV3` is component-wise multiplication.
        let zenith = v3_normalize(self.zenith.sub(v3_mul_componentwise(
            v3_mul_componentwise(axis, self.zenith),
            axis,
        )));
        let cross = axis.cross(zenith);

        let x = self.observer.x;
        let y = self.observer.y;
        let z = self.observer.z;

        self.orientation = [
            x * axis.x - z * cross.x,
            x * axis.y - z * cross.y,
            x * axis.z - z * cross.z,
            y * axis.x - z * zenith.x,
            y * axis.y - z * zenith.y,
            y * axis.z - z * zenith.z,
            axis.x,
            axis.y,
            axis.z,
        ];
    }

    /// Matches `SkCamera3D::patchToMatrix` bit-for-bit, returning row-major 3x3 matrix values
    /// matching `SkMatrix::fMat[0..9]`.
    pub fn patch_to_matrix(&mut self, quilt: &Patch3D) -> [f32; 9] {
        if self.need_to_update {
            self.do_update();
            self.need_to_update = false;
        }

        let m = self.orientation;
        let row0 = [m[0], m[1], m[2]];
        let row1 = [m[3], m[4], m[5]];
        let row2 = [m[6], m[7], m[8]];

        let diff = quilt.origin.sub(self.location);
        let dot = diff.dot(V3::new(m[6], m[7], m[8]));

        let u = [quilt.u.x, quilt.u.y, quilt.u.z];
        let v = [quilt.v.x, quilt.v.y, quilt.v.z];
        let d = [diff.x, diff.y, diff.z];

        [
            scalar_dot_div(u, row0, dot), // kMScaleX
            scalar_dot_div(v, row0, dot), // kMSkewX
            scalar_dot_div(d, row0, dot), // kMTransX
            scalar_dot_div(u, row1, dot), // kMSkewY
            scalar_dot_div(v, row1, dot), // kMScaleY
            scalar_dot_div(d, row1, dot), // kMTransY
            scalar_dot_div(u, row2, dot), // kMPersp0
            scalar_dot_div(v, row2, dot), // kMPersp1
            1.0_f32,                      // kMPersp2
        ]
    }
}

/// Applies `Sk3DView::rotateX(deg)` to `m`.
#[inline]
pub fn m44_pre_rotate_x(m: &mut M44, deg: f32) {
    let mut r = M44::identity();
    r.set_rotate(V3::new(1.0, 0.0, 0.0), deg * SK_SCALAR_PI / 180.0);
    let tmp = *m;
    m.set_concat(&tmp, &r);
}

/// Applies `Sk3DView::rotateY(deg)` to `m`.
#[inline]
pub fn m44_pre_rotate_y(m: &mut M44, deg: f32) {
    let mut r = M44::identity();
    r.set_rotate(V3::new(0.0, -1.0, 0.0), deg * SK_SCALAR_PI / 180.0);
    let tmp = *m;
    m.set_concat(&tmp, &r);
}

/// Applies `Sk3DView::rotateZ(deg)` to `m`.
#[inline]
pub fn m44_pre_rotate_z(m: &mut M44, deg: f32) {
    let mut r = M44::identity();
    r.set_rotate(V3::new(0.0, 0.0, 1.0), deg * SK_SCALAR_PI / 180.0);
    let tmp = *m;
    m.set_concat(&tmp, &r);
}

/// Port of `Sk3DView`.
#[derive(Clone, Debug)]
pub struct View3D {
    stack: Vec<M44>,
    pub camera: Camera3D,
}

impl Default for View3D {
    fn default() -> Self {
        Self::new()
    }
}

impl View3D {
    pub fn new() -> Self {
        Self {
            stack: vec![M44::identity()],
            camera: Camera3D::new(),
        }
    }

    pub fn save(&mut self) {
        let top = *self.stack.last().expect("View3D stack never empty");
        self.stack.push(top);
    }

    pub fn restore(&mut self) {
        assert!(self.stack.len() > 1, "View3D::restore underflow");
        self.stack.pop();
    }

    #[inline]
    pub fn current_matrix(&self) -> &M44 {
        self.stack.last().expect("View3D stack never empty")
    }

    #[inline]
    pub fn current_matrix_mut(&mut self) -> &mut M44 {
        self.stack.last_mut().expect("View3D stack never empty")
    }

    pub fn translate(&mut self, x: f32, y: f32, z: f32) {
        self.current_matrix_mut().pre_translate(x, y, z);
    }

    pub fn rotate_x(&mut self, deg: f32) {
        m44_pre_rotate_x(self.current_matrix_mut(), deg);
    }

    pub fn rotate_y(&mut self, deg: f32) {
        m44_pre_rotate_y(self.current_matrix_mut(), deg);
    }

    pub fn rotate_z(&mut self, deg: f32) {
        m44_pre_rotate_z(self.current_matrix_mut(), deg);
    }

    pub fn set_camera_location(&mut self, x: f32, y: f32, z: f32) {
        let lz = z * 72.0;
        self.camera.location = V3::new(x * 72.0, y * 72.0, lz);
        self.camera.observer = V3::new(0.0, 0.0, lz);
        self.camera.update();
    }

    pub fn get_camera_location_x(&self) -> f32 {
        self.camera.location.x / 72.0
    }

    pub fn get_camera_location_y(&self) -> f32 {
        self.camera.location.y / 72.0
    }

    pub fn get_camera_location_z(&self) -> f32 {
        self.camera.location.z / 72.0
    }

    pub fn dot_with_normal(&self, dx: f32, dy: f32, dz: f32) -> f32 {
        let patch = Patch3D::new().transform(self.current_matrix());
        patch.dot_with(dx, dy, dz)
    }

    pub fn get_matrix(&mut self) -> [f32; 9] {
        let patch = Patch3D::new().transform(self.current_matrix());
        self.camera.patch_to_matrix(&patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn test_identity_view_matrix() {
        let mut view = View3D::new();
        let m = view.get_matrix();
        // Default camera at (0,0,-576), observer at (0,0,-576), patch U=(1,0,0), V=(0,-1,0), O=(0,0,0)
        // Expected identity 3x3!
        let expected = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        for i in 0..9 {
            assert!(approx_eq(m[i], expected[i], 1e-6), "idx {i}: {} != {}", m[i], expected[i]);
        }
    }

    #[test]
    fn test_view_translate_and_save_restore() {
        let mut view = View3D::new();
        view.save();
        view.translate(10.0, 20.0, 0.0);
        let m = view.get_matrix();
        assert!(approx_eq(m[0], 1.0, 1e-6));
        assert!(approx_eq(m[4], 1.0, 1e-6));
        assert!(approx_eq(m[2], 10.0, 1e-5));
        assert!(approx_eq(m[5], -20.0, 1e-5));
        view.restore();
        let m2 = view.get_matrix();
        assert!(approx_eq(m2[2], 0.0, 1e-6));
        assert!(approx_eq(m2[5], 0.0, 1e-6));
    }

    #[test]
    fn test_view_rotations_and_perspective() {
        let mut view = View3D::new();
        view.rotate_y(45.0);
        let m = view.get_matrix();
        // Rotation around Y produces perspective in MPersp0 (m[6])
        assert!(m[6].abs() > 1e-4);
        assert!(approx_eq(m[8], 1.0, 1e-6));

        let mut view2 = View3D::new();
        view2.rotate_z(90.0);
        let mz = view2.get_matrix();
        assert!(approx_eq(mz[0], 0.0, 1e-5));
        assert!(approx_eq(mz[1], 1.0, 1e-5));
        assert!(approx_eq(mz[3], -1.0, 1e-5));
        assert!(approx_eq(mz[4], 0.0, 1e-5));

        let mut view3 = View3D::new();
        view3.rotate_x(30.0);
        let mx = view3.get_matrix();
        assert!(mx[7].abs() > 1e-4);
    }

    #[test]
    fn test_dot_with_normal_and_camera_location() {
        let mut view = View3D::new();
        // Default patch: U=(1,0,0), V=(0,-1,0) -> cx=0, cy=0 - 1*(-1) = 1 (upstream quirk!), cz=-1
        assert_eq!(view.dot_with_normal(0.0, 0.0, 1.0), -1.0);
        assert_eq!(view.dot_with_normal(0.0, 1.0, 0.0), 1.0);

        view.set_camera_location(1.0, 2.0, -8.0);
        assert_eq!(view.get_camera_location_x(), 1.0);
        assert_eq!(view.get_camera_location_y(), 2.0);
        assert_eq!(view.get_camera_location_z(), -8.0);
    }
}
