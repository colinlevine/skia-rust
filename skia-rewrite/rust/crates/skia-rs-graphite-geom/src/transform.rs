//! Safe Rust port of `src/gpu/graphite/geom/Transform.cpp`.

use skia_rs_geometry::matrix_invert::invert_2x2_matrix;
use skia_rs_geometry::{cpp_min_f32, M44, V2, V4};

use crate::ieee_float_divide;
use crate::rect::GraphiteRect;

/// Exact match to `skgpu::graphite::Transform::Type`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TransformType {
    Identity = 0,
    SimpleRectStaysRect = 1,
    RectStaysRect = 2,
    Affine = 3,
    Perspective = 4,
    Invalid = 5,
}

impl TransformType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Identity,
            1 => Self::SimpleRectStaysRect,
            2 => Self::RectStaysRect,
            3 => Self::Affine,
            4 => Self::Perspective,
            _ => Self::Invalid,
        }
    }
}

/// Safe Rust representation matching `skgpu::graphite::Transform`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct Transform {
    pub m: M44,
    pub inv_m: M44,
    pub typ: TransformType,
    pub min_scale_factor: f32,
    pub max_scale_factor: f32,
}

#[inline]
fn scale_translate_rect(rect_vals: [f32; 4], sx: f32, sy: f32, tx: f32, ty: f32) -> [f32; 4] {
    [
        rect_vals[0] * sx + tx,
        rect_vals[1] * sy + ty,
        rect_vals[2] * sx - tx,
        rect_vals[3] * sy - ty,
    ]
}

#[inline]
pub fn map_rect_with_type(typ: TransformType, m: &M44, r: GraphiteRect) -> GraphiteRect {
    match typ {
        TransformType::Identity => r,
        TransformType::SimpleRectStaysRect => GraphiteRect::from_vals(scale_translate_rect(
            r.vals,
            m.rc(0, 0),
            m.rc(1, 1),
            m.rc(0, 3),
            m.rc(1, 3),
        )),
        TransformType::RectStaysRect => {
            let xformed = if m.rc(0, 0) == 0.0 {
                let s = scale_translate_rect(
                    r.vals,
                    m.rc(1, 0),
                    m.rc(0, 1),
                    m.rc(1, 3),
                    m.rc(0, 3),
                );
                // shuffle<1, 0, 3, 2>
                [s[1], s[0], s[3], s[2]]
            } else {
                scale_translate_rect(r.vals, m.rc(0, 0), m.rc(1, 1), m.rc(0, 3), m.rc(1, 3))
            };
            GraphiteRect::from_vals(xformed).make_sorted()
        }
        TransformType::Affine | TransformType::Perspective => {
            GraphiteRect::from_sk_rect(m.map_rect(r.as_sk_rect()))
        }
        TransformType::Invalid => GraphiteRect::infinite_inverted(),
    }
}

pub fn map_points_v4(m: &M44, input: &[V4], output: &mut [V4]) {
    let c0 = [m.mat[0], m.mat[1], m.mat[2], m.mat[3]];
    let c1 = [m.mat[4], m.mat[5], m.mat[6], m.mat[7]];
    let c2 = [m.mat[8], m.mat[9], m.mat[10], m.mat[11]];
    let c3 = [m.mat[12], m.mat[13], m.mat[14], m.mat[15]];

    for (inp, out) in input.iter().zip(output.iter_mut()) {
        out.x = c0[0] * inp.x + c1[0] * inp.y + c2[0] * inp.z + c3[0] * inp.w;
        out.y = c0[1] * inp.x + c1[1] * inp.y + c2[1] * inp.z + c3[1] * inp.w;
        out.z = c0[2] * inp.x + c1[2] * inp.y + c2[2] * inp.z + c3[2] * inp.w;
        out.w = c0[3] * inp.x + c1[3] * inp.y + c2[3] * inp.z + c3[3] * inp.w;
    }
}

pub fn map_points_v2(m: &M44, input: &[V2], output: &mut [V4]) {
    let c0 = [m.mat[0], m.mat[1], m.mat[2], m.mat[3]];
    let c1 = [m.mat[4], m.mat[5], m.mat[6], m.mat[7]];
    let c3 = [m.mat[12], m.mat[13], m.mat[14], m.mat[15]];

    for (inp, out) in input.iter().zip(output.iter_mut()) {
        out.x = c0[0] * inp.x + c1[0] * inp.y + c3[0];
        out.y = c0[1] * inp.x + c1[1] * inp.y + c3[1];
        out.z = c0[2] * inp.x + c1[2] * inp.y + c3[2];
        out.w = c0[3] * inp.x + c1[3] * inp.y + c3[3];
    }
}

/// Returns singular value decomposition of the 2x2 matrix `[m00 m01; m10 m11]` as `(min, max)`.
#[inline]
pub fn compute_svd(m00: f32, m01: f32, m10: f32, m11: f32) -> (f32, f32) {
    let s1 = m00 * m00 + m01 * m01 + m10 * m10 + m11 * m11;
    let e = m00 * m00 + m01 * m01 - m10 * m10 - m11 * m11;
    let f = m00 * m10 + m01 * m11;
    let s2 = (e * e + 4.0 * f * f).sqrt();
    ((0.5 * (s1 - s2)).sqrt(), (0.5 * (s1 + s2)).sqrt())
}

#[inline]
fn sort_scale(sx: f32, sy: f32) -> (f32, f32) {
    let min = sx.abs();
    let max = sy.abs();
    if min > max {
        (max, min)
    } else {
        (min, max)
    }
}

impl Transform {
    pub fn identity() -> Self {
        Self {
            m: M44::identity(),
            inv_m: M44::identity(),
            typ: TransformType::Identity,
            min_scale_factor: 1.0,
            max_scale_factor: 1.0,
        }
    }

    pub fn from_m44(m: M44) -> Self {
        let mut t = Self {
            m,
            inv_m: M44::identity(),
            typ: TransformType::Invalid,
            min_scale_factor: 1.0,
            max_scale_factor: 1.0,
        };

        let row3 = [m.mat[3], m.mat[7], m.mat[11], m.mat[15]];
        let no_persp = [0.0_f32, 0.0, 0.0, 1.0];
        let col2 = [m.mat[8], m.mat[9], m.mat[10], m.mat[11]];
        let row2 = [m.mat[2], m.mat[6], m.mat[10], m.mat[14]];
        let no_z = [0.0_f32, 0.0, 1.0, 0.0];

        if row3 != no_persp {
            if let Some(inv) = m.invert() {
                t.inv_m = inv;
                t.typ = TransformType::Perspective;
            } else {
                t.typ = TransformType::Invalid;
            }
            return t;
        } else if col2 != no_z || row2 != no_z {
            if let Some(inv) = m.invert() {
                t.inv_m = inv;
                t.typ = TransformType::Affine;
                let (min_s, max_s) = compute_svd(m.rc(0, 0), m.rc(0, 1), m.rc(1, 0), m.rc(1, 1));
                t.min_scale_factor = min_s;
                t.max_scale_factor = max_s;
            } else {
                t.typ = TransformType::Invalid;
            }
            return t;
        }

        let sx = m.rc(0, 0);
        let sy = m.rc(1, 1);
        let kx = m.rc(0, 1);
        let ky = m.rc(1, 0);
        let tx = m.rc(0, 3);
        let ty = m.rc(1, 3);

        if kx == 0.0 && ky == 0.0 {
            if sx == 0.0 || sy == 0.0 {
                t.typ = TransformType::Invalid;
            } else if sx == 1.0 && sy == 1.0 && tx == 0.0 && ty == 0.0 {
                t.typ = TransformType::Identity;
                t.inv_m = M44::identity();
            } else {
                let ix = 1.0 / sx;
                let iy = 1.0 / sy;
                t.typ = if sx > 0.0 && sy > 0.0 {
                    TransformType::SimpleRectStaysRect
                } else {
                    TransformType::RectStaysRect
                };
                t.inv_m = M44::from_rows_scalar(
                    ix, 0.0, 0.0, -ix * tx,
                    0.0, iy, 0.0, -iy * ty,
                    0.0, 0.0, 1.0, 0.0,
                    0.0, 0.0, 0.0, 1.0,
                );
                let (min_s, max_s) = sort_scale(sx, sy);
                t.min_scale_factor = min_s;
                t.max_scale_factor = max_s;
            }
        } else if sx == 0.0 && sy == 0.0 {
            if kx == 0.0 || ky == 0.0 {
                t.typ = TransformType::Invalid;
            } else {
                let ix = 1.0 / kx;
                let iy = 1.0 / ky;
                t.typ = TransformType::RectStaysRect;
                t.inv_m = M44::from_rows_scalar(
                    0.0, iy, 0.0, -iy * ty,
                    ix, 0.0, 0.0, -ix * tx,
                    0.0, 0.0, 1.0, 0.0,
                    0.0, 0.0, 0.0, 1.0,
                );
                let (min_s, max_s) = sort_scale(kx, ky);
                t.min_scale_factor = min_s;
                t.max_scale_factor = max_s;
            }
        } else {
            let upper = [sx, ky, kx, sy]; // col-major
            let mut inv_upper = [0.0_f32; 4];
            if invert_2x2_matrix(&upper, Some(&mut inv_upper)) == 0.0 {
                t.typ = TransformType::Invalid;
            } else {
                t.typ = TransformType::Affine;
                t.inv_m = M44::from_rows_scalar(
                    inv_upper[0],
                    inv_upper[2],
                    0.0,
                    -inv_upper[0] * tx - inv_upper[2] * ty,
                    inv_upper[1],
                    inv_upper[3],
                    0.0,
                    -inv_upper[1] * tx - inv_upper[3] * ty,
                    0.0,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                );
                let (min_s, max_s) = compute_svd(sx, kx, ky, sy);
                t.min_scale_factor = min_s;
                t.max_scale_factor = max_s;
            }
        }

        t
    }

    #[inline]
    pub fn valid(&self) -> bool {
        self.typ != TransformType::Invalid
    }

    pub fn scale_factors(&self, p: V2) -> (f32, f32) {
        debug_assert!(self.valid());
        if self.typ < TransformType::Perspective {
            return (self.min_scale_factor, self.max_scale_factor);
        }

        let dev_p = self.m.map(p.x, p.y, 0.0, 1.0);

        let dxdu = self.m.rc(0, 0);
        let dxdv = self.m.rc(0, 1);
        let dydu = self.m.rc(1, 0);
        let dydv = self.m.rc(1, 1);
        let dwdu = self.m.rc(3, 0);
        let dwdv = self.m.rc(3, 1);

        let inv_w2 = ieee_float_divide(1.0, dev_p.w * dev_p.w);
        let dfdu = (dev_p.w * dxdu - dev_p.x * dwdu) * inv_w2;
        let dfdv = (dev_p.w * dxdv - dev_p.x * dwdv) * inv_w2;
        let dgdu = (dev_p.w * dydu - dev_p.y * dwdu) * inv_w2;
        let dgdv = (dev_p.w * dydv - dev_p.y * dwdv) * inv_w2;

        compute_svd(dfdu, dfdv, dgdu, dgdv)
    }

    pub fn local_aa_radius(&self, bounds: GraphiteRect) -> f32 {
        debug_assert!(self.valid());

        let min = if self.typ < TransformType::Perspective {
            self.min_scale_factor
        } else {
            let tl = self
                .scale_factors(V2 {
                    x: bounds.left(),
                    y: bounds.top(),
                })
                .0;
            let tr = self
                .scale_factors(V2 {
                    x: bounds.right(),
                    y: bounds.top(),
                })
                .0;
            let br = self
                .scale_factors(V2 {
                    x: bounds.right(),
                    y: bounds.bot(),
                })
                .0;
            let bl = self
                .scale_factors(V2 {
                    x: bounds.left(),
                    y: bounds.bot(),
                })
                .0;
            cpp_min_f32(cpp_min_f32(tl, tr), cpp_min_f32(br, bl))
        };

        let aa_radius = ieee_float_divide(1.0, min);
        if aa_radius.is_finite() {
            aa_radius
        } else {
            f32::INFINITY
        }
    }

    #[inline]
    pub fn map_rect(&self, rect: GraphiteRect) -> GraphiteRect {
        debug_assert!(self.valid());
        map_rect_with_type(self.typ, &self.m, rect)
    }

    #[inline]
    pub fn inverse_map_rect(&self, rect: GraphiteRect) -> GraphiteRect {
        debug_assert!(self.valid());
        map_rect_with_type(self.typ, &self.inv_m, rect)
    }

    pub fn map_rect_points(&self, local_rect: GraphiteRect) -> [V4; 4] {
        debug_assert!(self.valid());
        let local_corners = [
            V2 {
                x: local_rect.left(),
                y: local_rect.top(),
            },
            V2 {
                x: local_rect.right(),
                y: local_rect.top(),
            },
            V2 {
                x: local_rect.right(),
                y: local_rect.bot(),
            },
            V2 {
                x: local_rect.left(),
                y: local_rect.bot(),
            },
        ];
        let mut out = [V4::default(); 4];
        map_points_v2(&self.m, &local_corners, &mut out);
        out
    }

    pub fn map_points_v2(&self, local_in: &[V2], device_out: &mut [V4]) {
        debug_assert!(self.valid());
        map_points_v2(&self.m, local_in, device_out);
    }

    pub fn map_points_v4(&self, local_in: &[V4], device_out: &mut [V4]) {
        debug_assert!(self.valid());
        map_points_v4(&self.m, local_in, device_out);
    }

    pub fn inverse_map_points_v4(&self, device_in: &[V4], local_out: &mut [V4]) {
        debug_assert!(self.valid());
        map_points_v4(&self.inv_m, device_in, local_out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_translate() {
        let t = Transform::from_m44(M44::identity());
        assert_eq!(t.typ, TransformType::Identity);
        assert_eq!(t.min_scale_factor, 1.0);
        assert_eq!(t.max_scale_factor, 1.0);

        let mut tm = M44::identity();
        tm.pre_translate(10.0, -5.0, 0.0);
        let t2 = Transform::from_m44(tm);
        assert_eq!(t2.typ, TransformType::SimpleRectStaysRect);
        let r = GraphiteRect::xywh(1.0, 2.0, 3.0, 4.0);
        let mapped = t2.map_rect(r);
        assert_eq!(mapped.ltrb(), [11.0, -3.0, 14.0, 1.0]);
        let unmapped = t2.inverse_map_rect(mapped);
        assert_eq!(unmapped.ltrb(), r.ltrb());
    }

    #[test]
    fn rotate_90_and_mirror() {
        // 90 deg rotation: [0 -1 0 0; 1 0 0 0; 0 0 1 0; 0 0 0 1]
        let m90 = M44::from_rows_scalar(
            0.0, -1.0, 0.0, 0.0,
            1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        );
        let t = Transform::from_m44(m90);
        assert_eq!(t.typ, TransformType::RectStaysRect);
        let r = GraphiteRect::new(1.0, 2.0, 4.0, 6.0);
        let mapped = t.map_rect(r);
        assert_eq!(mapped.ltrb(), [-6.0, 1.0, -2.0, 4.0]);
        assert_eq!(t.inverse_map_rect(mapped).ltrb(), r.ltrb());

        // Mirror X: [-2 0 0 10; 0 3 0 0; ...]
        let mm = M44::from_rows_scalar(
            -2.0, 0.0, 0.0, 10.0,
            0.0, 3.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        );
        let tm = Transform::from_m44(mm);
        assert_eq!(tm.typ, TransformType::RectStaysRect);
        assert_eq!(tm.min_scale_factor, 2.0);
        assert_eq!(tm.max_scale_factor, 3.0);
        assert_eq!(tm.local_aa_radius(r), 0.5);
    }

    #[test]
    fn affine_perspective_and_invalid() {
        let singular = M44::from_rows_scalar(
            0.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        );
        assert_eq!(Transform::from_m44(singular).typ, TransformType::Invalid);

        let affine = M44::from_rows_scalar(
            1.0, 0.5, 0.0, 2.0,
            0.0, 2.0, 0.0, 3.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        );
        let ta = Transform::from_m44(affine);
        assert_eq!(ta.typ, TransformType::Affine);
        let pts = [V4 { x: 2.0, y: 4.0, z: 0.0, w: 1.0 }];
        let mut dev = [V4::default()];
        let mut back = [V4::default()];
        ta.map_points_v4(&pts, &mut dev);
        ta.inverse_map_points_v4(&dev, &mut back);
        assert!((back[0].x - 2.0).abs() < 1e-5);
        assert!((back[0].y - 4.0).abs() < 1e-5);

        let persp = M44::from_rows_scalar(
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.01, 0.0, 0.0, 1.0,
        );
        let tp = Transform::from_m44(persp);
        assert_eq!(tp.typ, TransformType::Perspective);
        let (mn, mx) = tp.scale_factors(V2 { x: 0.0, y: 0.0 });
        assert!((mn - 1.0).abs() < 1e-5 && (mx - 1.0).abs() < 1e-5);
        let r = GraphiteRect::new(0.0, 0.0, 10.0, 10.0);
        assert!(tp.local_aa_radius(r).is_finite());
    }
}
