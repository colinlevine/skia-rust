//! Safe Rust port of `src/gpu/ganesh/geometry/GrQuad.cpp` & `GrQuadUtils.cpp`.

use skia_rs_geometry::matrix::{
    IDENTITY_MASK, MPERSP_0, MPERSP_1, MPERSP_2, MSCALE_X, MSCALE_Y, MSKEW_X, MSKEW_Y, MTRANS_X,
    MTRANS_Y, SCALE_MASK, TRANSLATE_MASK,
};
use skia_rs_geometry::{
    cpp_max_f32, cpp_min_f32, scalar_nearly_equal, scalar_nearly_zero, Matrix, Point, Rect,
    SK_SCALAR_NEARLY_ZERO, W0_PLANE_DISTANCE,
};

// General tolerance used for denominators, checking div-by-0
const TOLERANCE: f32 = 1e-9;
// Increased slop when comparing signed distances / lengths
const DIST_TOLERANCE: f32 = 1e-2;
const DIST2_TOLERANCE: f32 = DIST_TOLERANCE * DIST_TOLERANCE;
const INV_DIST_TOLERANCE: f32 = 1.0 / DIST_TOLERANCE;

/// Matches `GrQuad::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum QuadType {
    #[default]
    AxisAligned = 0,
    Rectilinear = 1,
    General = 2,
    Perspective = 3,
}

impl QuadType {
    #[inline]
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::AxisAligned,
            1 => Self::Rectilinear,
            2 => Self::General,
            _ => Self::Perspective,
        }
    }
}

/// Matches `GrAAType`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AAType {
    None = 0,
    Coverage = 1,
    Msaa = 2,
}

impl AAType {
    #[inline]
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Coverage,
            _ => Self::Msaa,
        }
    }
}

/// Bitflags matching `GrQuadAAFlags`.
pub const QUAD_AA_NONE: u32 = 0b0000;
pub const QUAD_AA_LEFT: u32 = 0b0001;
pub const QUAD_AA_TOP: u32 = 0b0010;
pub const QUAD_AA_RIGHT: u32 = 0b0100;
pub const QUAD_AA_BOTTOM: u32 = 0b1000;
pub const QUAD_AA_ALL: u32 = 0b1111;

/// Matches `GrQuad` memory layout: `float fX[4], fY[4], fW[4]; Type fType;`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Quad {
    pub x: [f32; 4],
    pub y: [f32; 4],
    pub w: [f32; 4],
    pub quad_type: QuadType,
}

impl Default for Quad {
    fn default() -> Self {
        Self {
            x: [0.0; 4],
            y: [0.0; 4],
            w: [1.0; 4],
            quad_type: QuadType::AxisAligned,
        }
    }
}

/// Matches `DrawQuad`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DrawQuad {
    pub device: Quad,
    pub local: Quad,
    pub edge_flags: u32,
}

// ============================================================================
// 4-lane vector helpers matching `skvx::Vec<4, float>` and `skvx::Vec<4, int32_t>`
// ============================================================================

type F4 = [f32; 4];
type M4 = [i32; 4]; // 0 = false, -1 (or non-zero) = true

#[inline]
fn m4_from_bools(b: [bool; 4]) -> M4 {
    [
        if b[0] { -1 } else { 0 },
        if b[1] { -1 } else { 0 },
        if b[2] { -1 } else { 0 },
        if b[3] { -1 } else { 0 },
    ]
}

#[inline]
fn m4_any(m: M4) -> bool {
    (m[0] | m[1] | m[2] | m[3]) != 0
}

#[inline]
fn m4_all(m: M4) -> bool {
    m[0] != 0 && m[1] != 0 && m[2] != 0 && m[3] != 0
}

#[inline]
fn m4_not(m: M4) -> M4 {
    [
        if m[0] == 0 { -1 } else { 0 },
        if m[1] == 0 { -1 } else { 0 },
        if m[2] == 0 { -1 } else { 0 },
        if m[3] == 0 { -1 } else { 0 },
    ]
}

#[inline]
fn m4_and(a: M4, b: M4) -> M4 {
    [a[0] & b[0], a[1] & b[1], a[2] & b[2], a[3] & b[3]]
}

#[inline]
fn m4_or(a: M4, b: M4) -> M4 {
    [a[0] | b[0], a[1] | b[1], a[2] | b[2], a[3] | b[3]]
}

#[inline]
fn m4_xor(a: M4, b: M4) -> M4 {
    [a[0] ^ b[0], a[1] ^ b[1], a[2] ^ b[2], a[3] ^ b[3]]
}

#[inline]
fn f4_add(a: F4, b: F4) -> F4 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

#[inline]
fn f4_sub(a: F4, b: F4) -> F4 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
}

#[inline]
fn f4_mul(a: F4, b: F4) -> F4 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

#[inline]
fn f4_div(a: F4, b: F4) -> F4 {
    [a[0] / b[0], a[1] / b[1], a[2] / b[2], a[3] / b[3]]
}

#[inline]
fn f4_neg(a: F4) -> F4 {
    [-a[0], -a[1], -a[2], -a[3]]
}

#[inline]
fn f4_scale(s: f32, a: F4) -> F4 {
    [s * a[0], s * a[1], s * a[2], s * a[3]]
}

#[inline]
fn f4_abs(a: F4) -> F4 {
    [a[0].abs(), a[1].abs(), a[2].abs(), a[3].abs()]
}

#[inline]
fn f4_sqrt(a: F4) -> F4 {
    [a[0].sqrt(), a[1].sqrt(), a[2].sqrt(), a[3].sqrt()]
}

#[inline]
fn f4_min(a: F4, b: F4) -> F4 {
    [
        if a[0] < b[0] { a[0] } else { b[0] },
        if a[1] < b[1] { a[1] } else { b[1] },
        if a[2] < b[2] { a[2] } else { b[2] },
        if a[3] < b[3] { a[3] } else { b[3] },
    ]
}

#[inline]
fn f4_max(a: F4, b: F4) -> F4 {
    [
        if a[0] < b[0] { b[0] } else { a[0] },
        if a[1] < b[1] { b[1] } else { a[1] },
        if a[2] < b[2] { b[2] } else { a[2] },
        if a[3] < b[3] { b[3] } else { a[3] },
    ]
}

#[inline]
fn f4_hmin(a: F4) -> f32 {
    let m0 = if a[0] < a[2] { a[0] } else { a[2] };
    let m1 = if a[1] < a[3] { a[1] } else { a[3] };
    if m0 < m1 { m0 } else { m1 }
}

#[inline]
fn f4_hmax(a: F4) -> f32 {
    let m0 = if a[0] < a[2] { a[2] } else { a[0] };
    let m1 = if a[1] < a[3] { a[3] } else { a[1] };
    if m0 < m1 { m1 } else { m0 }
}

#[inline]
fn f4_select(cond: M4, t: F4, e: F4) -> F4 {
    [
        if cond[0] != 0 { t[0] } else { e[0] },
        if cond[1] != 0 { t[1] } else { e[1] },
        if cond[2] != 0 { t[2] } else { e[2] },
        if cond[3] != 0 { t[3] } else { e[3] },
    ]
}

#[inline]
fn f4_lt(a: F4, b: F4) -> M4 {
    m4_from_bools([a[0] < b[0], a[1] < b[1], a[2] < b[2], a[3] < b[3]])
}

#[inline]
fn f4_le(a: F4, b: F4) -> M4 {
    m4_from_bools([a[0] <= b[0], a[1] <= b[1], a[2] <= b[2], a[3] <= b[3]])
}

#[inline]
fn f4_gt(a: F4, b: F4) -> M4 {
    m4_from_bools([a[0] > b[0], a[1] > b[1], a[2] > b[2], a[3] > b[3]])
}

#[inline]
fn f4_ge(a: F4, b: F4) -> M4 {
    m4_from_bools([a[0] >= b[0], a[1] >= b[1], a[2] >= b[2], a[3] >= b[3]])
}

#[inline]
fn f4_ne(a: F4, b: F4) -> M4 {
    m4_from_bools([a[0] != b[0], a[1] != b[1], a[2] != b[2], a[3] != b[3]])
}

#[inline]
fn next_cw<T: Copy>(v: [T; 4]) -> [T; 4] {
    [v[2], v[0], v[3], v[1]]
}

#[inline]
fn next_ccw<T: Copy>(v: [T; 4]) -> [T; 4] {
    [v[1], v[3], v[0], v[2]]
}

#[inline]
fn next_diag(v: F4) -> F4 {
    [v[3], v[2], v[1], v[0]]
}

#[inline]
fn shuffle<T: Copy>(v: [T; 4], i0: usize, i1: usize, i2: usize, i3: usize) -> [T; 4] {
    [v[i0], v[i1], v[i2], v[i3]]
}

#[inline]
fn correct_bad_edges(bad: M4, e1: &mut F4, e2: &mut F4, e3: Option<&mut F4>) {
    if m4_any(bad) {
        *e1 = f4_select(bad, f4_neg(next_diag(*e1)), *e1);
        *e2 = f4_select(bad, f4_neg(next_diag(*e2)), *e2);
        if let Some(e3) = e3 {
            *e3 = f4_select(bad, f4_neg(next_diag(*e3)), *e3);
        }
    }
}

#[inline]
fn correct_bad_coords(bad: M4, c1: &mut F4, c2: &mut F4, c3: Option<&mut F4>) {
    if m4_any(bad) {
        *c1 = f4_select(bad, next_ccw(*c1), *c1);
        *c2 = f4_select(bad, next_ccw(*c2), *c2);
        if let Some(c3) = c3 {
            *c3 = f4_select(bad, next_ccw(*c3), *c3);
        }
    }
}

// ============================================================================
// GrQuad methods (from GrQuad.cpp)
// ============================================================================

#[inline]
fn scalar_is_int(x: f32) -> bool {
    x == x.floor()
}

fn aa_affects_rect(edge_flags: u32, ql: f32, qt: f32, qr: f32, qb: f32) -> bool {
    ((edge_flags & QUAD_AA_LEFT) != 0 && !scalar_is_int(ql))
        || ((edge_flags & QUAD_AA_RIGHT) != 0 && !scalar_is_int(qr))
        || ((edge_flags & QUAD_AA_TOP) != 0 && !scalar_is_int(qt))
        || ((edge_flags & QUAD_AA_BOTTOM) != 0 && !scalar_is_int(qb))
}

fn map_rect_translate_scale(rect: &Rect, m: &Matrix) -> (F4, F4) {
    let tm = m.get_type_cached();
    let mut r = [rect.left, rect.top, rect.right, rect.bottom];
    if tm > IDENTITY_MASK {
        let tx = m.mat[MTRANS_X];
        let ty = m.mat[MTRANS_Y];
        let t = [tx, ty, tx, ty];
        if tm <= TRANSLATE_MASK {
            r = f4_add(r, t);
        } else {
            let sx = m.mat[MSCALE_X];
            let sy = m.mat[MSCALE_Y];
            let s = [sx, sy, sx, sy];
            r = f4_add(f4_mul(r, s), t);
        }
    }
    let xs = shuffle(r, 0, 0, 2, 2);
    let ys = shuffle(r, 1, 3, 1, 3);
    (xs, ys)
}

fn map_quad_general(qx: F4, qy: F4, m: &Matrix) -> (F4, F4, F4) {
    let sx = m.mat[MSCALE_X];
    let kx = m.mat[MSKEW_X];
    let tx = m.mat[MTRANS_X];
    let ky = m.mat[MSKEW_Y];
    let sy = m.mat[MSCALE_Y];
    let ty = m.mat[MTRANS_Y];
    let xs = f4_add(f4_scale(sx, qx), f4_add(f4_scale(kx, qy), [tx; 4]));
    let ys = f4_add(f4_scale(ky, qx), f4_add(f4_scale(sy, qy), [ty; 4]));
    let ws = if m.has_perspective() {
        let px = m.mat[MPERSP_0];
        let py = m.mat[MPERSP_1];
        let p2 = m.mat[MPERSP_2];
        f4_add(f4_scale(px, qx), f4_add(f4_scale(py, qy), [p2; 4]))
    } else {
        [1.0; 4]
    };
    (xs, ys, ws)
}

fn map_rect_general(rect: &Rect, m: &Matrix) -> (F4, F4, F4) {
    let rx = [rect.left, rect.left, rect.right, rect.right];
    let ry = [rect.top, rect.bottom, rect.top, rect.bottom];
    map_quad_general(rx, ry, m)
}

fn rearrange_sk_to_gr_points(pts: &[Point; 4]) -> (F4, F4) {
    let xs = [pts[0].x, pts[3].x, pts[1].x, pts[2].x];
    let ys = [pts[0].y, pts[3].y, pts[1].y, pts[2].y];
    (xs, ys)
}

fn quad_type_for_transformed_rect(m: &Matrix) -> QuadType {
    if m.rect_stays_rect() {
        QuadType::AxisAligned
    } else if m.preserves_right_angles(SK_SCALAR_NEARLY_ZERO) {
        QuadType::Rectilinear
    } else if m.has_perspective() {
        QuadType::Perspective
    } else {
        QuadType::General
    }
}

fn quad_type_for_points(pts: &[Point; 4], m: &Matrix) -> QuadType {
    if m.has_perspective() {
        return QuadType::Perspective;
    }
    if (pts[0].x == pts[3].x && pts[1].x == pts[2].x)
        && (pts[0].y == pts[1].y && pts[2].y == pts[3].y)
    {
        quad_type_for_transformed_rect(m)
    } else {
        QuadType::General
    }
}

impl Quad {
    pub fn from_rect(rect: &Rect) -> Self {
        Self {
            x: [rect.left, rect.left, rect.right, rect.right],
            y: [rect.top, rect.bottom, rect.top, rect.bottom],
            w: [1.0; 4],
            quad_type: QuadType::AxisAligned,
        }
    }

    pub fn make_from_rect(rect: &Rect, m: &Matrix) -> Self {
        let tm = m.get_type_cached();
        if tm <= (SCALE_MASK | TRANSLATE_MASK) {
            let (x, y) = map_rect_translate_scale(rect, m);
            Self {
                x,
                y,
                w: [1.0; 4],
                quad_type: QuadType::AxisAligned,
            }
        } else {
            let (x, y, w) = map_rect_general(rect, m);
            let quad_type = quad_type_for_transformed_rect(m);
            Self { x, y, w, quad_type }
        }
    }

    pub fn make_from_sk_quad(pts: &[Point; 4], m: &Matrix) -> Self {
        let (xs, ys) = rearrange_sk_to_gr_points(pts);
        let quad_type = quad_type_for_points(pts, m);
        if m.is_identity() {
            Self {
                x: xs,
                y: ys,
                w: [1.0; 4],
                quad_type,
            }
        } else {
            let (x, y, w) = map_quad_general(xs, ys, m);
            Self { x, y, w, quad_type }
        }
    }

    pub fn set_quad_type(&mut self, new_type: QuadType) {
        if new_type != QuadType::Perspective {
            self.w = [1.0; 4];
        }
        self.quad_type = new_type;
    }

    pub fn has_perspective(&self) -> bool {
        self.quad_type == QuadType::Perspective
    }

    pub fn is_finite(&self) -> bool {
        let mut accum = 0.0_f32;
        for i in 0..4 {
            accum *= self.x[i];
            accum *= self.y[i];
            accum *= self.w[i];
        }
        accum == 0.0
    }

    pub fn bounds(&self) -> Rect {
        if self.quad_type == QuadType::Perspective {
            return self.projected_bounds();
        }
        let min4 = |c: [f32; 4]| cpp_min_f32(cpp_min_f32(c[0], c[1]), cpp_min_f32(c[2], c[3]));
        let max4 = |c: [f32; 4]| cpp_max_f32(cpp_max_f32(c[0], c[1]), cpp_max_f32(c[2], c[3]));
        Rect::new(min4(self.x), min4(self.y), max4(self.x), max4(self.y))
    }

    /// Port of `GrQuad::projectedBounds` (defined in `GrQuadUtils.cpp`).
    pub fn projected_bounds(&self) -> Rect {
        let xs = self.x;
        let ys = self.y;
        let ws = self.w;
        let w0 = [W0_PLANE_DISTANCE; 4];
        let clip_w = f4_lt(ws, w0);
        if m4_any(clip_w) {
            let mut x2d = f4_div(xs, ws);
            let mut y2d = f4_div(ys, ws);
            let front_left = f4_hmin(f4_select(clip_w, [f32::INFINITY; 4], x2d));
            let front_top = f4_hmin(f4_select(clip_w, [f32::INFINITY; 4], y2d));
            let front_right = f4_hmax(f4_select(clip_w, [f32::NEG_INFINITY; 4], x2d));
            let front_bottom = f4_hmax(f4_select(clip_w, [f32::NEG_INFINITY; 4], y2d));

            let t = f4_div(f4_sub(w0, ws), f4_sub(next_ccw(ws), ws));
            let one_minus_t = f4_sub([1.0; 4], t);
            x2d = f4_div(
                f4_add(f4_mul(t, next_ccw(xs)), f4_mul(one_minus_t, xs)),
                w0,
            );
            y2d = f4_div(
                f4_add(f4_mul(t, next_ccw(ys)), f4_mul(one_minus_t, ys)),
                w0,
            );
            let cross_w = m4_xor(clip_w, f4_lt(next_ccw(ws), w0));
            Rect::new(
                f4_hmin(f4_select(cross_w, x2d, [front_left; 4])),
                f4_hmin(f4_select(cross_w, y2d, [front_top; 4])),
                f4_hmax(f4_select(cross_w, x2d, [front_right; 4])),
                f4_hmax(f4_select(cross_w, y2d, [front_bottom; 4])),
            )
        } else {
            let iw = f4_div([1.0; 4], ws);
            let x2d = f4_mul(xs, iw);
            let y2d = f4_mul(ys, iw);
            Rect::new(f4_hmin(x2d), f4_hmin(y2d), f4_hmax(x2d), f4_hmax(y2d))
        }
    }

    pub fn aa_has_effect_on_rect(&self, edge_flags: u32) -> bool {
        debug_assert_eq!(self.quad_type, QuadType::AxisAligned);
        aa_affects_rect(edge_flags, self.x[0], self.y[0], self.x[3], self.y[3])
    }

    pub fn as_rect(&self) -> Option<Rect> {
        if self.quad_type != QuadType::AxisAligned {
            return None;
        }
        let r = self.bounds();
        if self.x[0] == r.left && self.y[0] == r.top {
            Some(r)
        } else {
            None
        }
    }
}

// ============================================================================
// GrQuadUtils free functions
// ============================================================================

/// Port of `GrQuadUtils::ResolveAAType`.
pub fn resolve_aa_type(
    requested_aa_type: AAType,
    requested_edge_flags: u32,
    quad: &Quad,
) -> (AAType, u32) {
    let mut out_aa_type = requested_aa_type;
    let mut out_edge_flags = requested_edge_flags;

    match requested_aa_type {
        AAType::Coverage => {
            if requested_edge_flags == QUAD_AA_NONE {
                out_aa_type = AAType::None;
            } else if quad.quad_type == QuadType::AxisAligned
                && !quad.aa_has_effect_on_rect(requested_edge_flags)
            {
                out_aa_type = AAType::None;
                out_edge_flags = QUAD_AA_NONE;
            }
        }
        AAType::None => {
            out_edge_flags = QUAD_AA_NONE;
        }
        AAType::Msaa => {
            out_edge_flags = QUAD_AA_ALL;
        }
    }

    (out_aa_type, out_edge_flags)
}

/// Port of `GrQuadUtils::ClipToW0`.
pub fn clip_to_w0(quad: &mut DrawQuad, extra_vertices: &mut DrawQuad) -> i32 {
    if quad.device.quad_type < QuadType::Perspective {
        return 1;
    }

    let w0 = [W0_PLANE_DISTANCE; 4];
    let valid_w = f4_ge(quad.device.w, w0);
    if m4_all(valid_w) {
        return 1;
    } else if !m4_any(valid_w) {
        return 0;
    }

    let mut local_type = quad.local.quad_type;
    if local_type < QuadType::General {
        local_type = QuadType::General;
    }

    let mut v = Vertices::default();
    v.reset(&quad.device, Some(&quad.local));

    let clip_count = (if valid_w[0] != 0 { 0 } else { 1 })
        + (if valid_w[1] != 0 { 0 } else { 1 })
        + (if valid_w[2] != 0 { 0 } else { 1 })
        + (if valid_w[3] != 0 { 0 } else { 1 });

    let t = f4_div(f4_sub(w0, v.w), f4_sub(next_ccw(v.w), v.w));
    let omt = f4_sub([1.0; 4], t);

    let clip_x = f4_add(f4_mul(t, next_ccw(v.x)), f4_mul(omt, v.x));
    let clip_y = f4_add(f4_mul(t, next_ccw(v.y)), f4_mul(omt, v.y));
    let clip_w = w0;
    let clip_u = f4_add(f4_mul(t, next_ccw(v.u)), f4_mul(omt, v.u));
    let clip_v = f4_add(f4_mul(t, next_ccw(v.v)), f4_mul(omt, v.v));
    let clip_r = f4_add(f4_mul(t, next_ccw(v.r)), f4_mul(omt, v.r));

    let ccw_valid = f4_ge(next_ccw(v.w), w0);
    let cw_valid = f4_ge(next_cw(v.w), w0);

    if clip_count != 1 {
        let both_bad = m4_and(m4_not(ccw_valid), m4_not(cw_valid));
        v.x = f4_select(
            valid_w,
            v.x,
            f4_select(
                both_bad,
                next_ccw(clip_x),
                f4_select(ccw_valid, clip_x, next_cw(clip_x)),
            ),
        );
        v.y = f4_select(
            valid_w,
            v.y,
            f4_select(
                both_bad,
                next_ccw(clip_y),
                f4_select(ccw_valid, clip_y, next_cw(clip_y)),
            ),
        );
        v.w = f4_select(valid_w, v.w, clip_w);

        v.u = f4_select(
            valid_w,
            v.u,
            f4_select(
                both_bad,
                next_ccw(clip_u),
                f4_select(ccw_valid, clip_u, next_cw(clip_u)),
            ),
        );
        v.v = f4_select(
            valid_w,
            v.v,
            f4_select(
                both_bad,
                next_ccw(clip_v),
                f4_select(ccw_valid, clip_v, next_cw(clip_v)),
            ),
        );
        v.r = f4_select(
            valid_w,
            v.r,
            f4_select(
                both_bad,
                next_ccw(clip_r),
                f4_select(ccw_valid, clip_r, next_cw(clip_r)),
            ),
        );

        v.as_gr_quads(
            &mut quad.device,
            QuadType::Perspective,
            Some(&mut quad.local),
            local_type,
        );
        1
    } else {
        let mid_x = f4_scale(0.5, f4_add(v.x, next_ccw(v.x)));
        let mid_y = f4_scale(0.5, f4_add(v.y, next_ccw(v.y)));
        let mid_w = f4_scale(0.5, f4_add(v.w, next_ccw(v.w)));
        let mid_u = f4_scale(0.5, f4_add(v.u, next_ccw(v.u)));
        let mid_v = f4_scale(0.5, f4_add(v.v, next_ccw(v.v)));
        let mid_r = f4_scale(0.5, f4_add(v.r, next_ccw(v.r)));

        let not_valid_w = m4_not(valid_w);
        let not_valid_or_not_ccw = m4_or(not_valid_w, m4_not(ccw_valid));
        let not_cw_valid = m4_not(cw_valid);

        let v2 = Vertices {
            x: f4_select(
                not_valid_or_not_ccw,
                clip_x,
                f4_select(cw_valid, next_cw(mid_x), v.x),
            ),
            y: f4_select(
                not_valid_or_not_ccw,
                clip_y,
                f4_select(cw_valid, next_cw(mid_y), v.y),
            ),
            w: f4_select(
                not_valid_or_not_ccw,
                clip_w,
                f4_select(cw_valid, next_cw(mid_w), v.w),
            ),
            u: f4_select(
                not_valid_or_not_ccw,
                clip_u,
                f4_select(cw_valid, next_cw(mid_u), v.u),
            ),
            v: f4_select(
                not_valid_or_not_ccw,
                clip_v,
                f4_select(cw_valid, next_cw(mid_v), v.v),
            ),
            r: f4_select(
                not_valid_or_not_ccw,
                clip_r,
                f4_select(cw_valid, next_cw(mid_r), v.r),
            ),
            uvr_count: v.uvr_count,
        };

        let v2_edge_flag = if valid_w[0] == 0 {
            QUAD_AA_RIGHT
        } else if valid_w[1] == 0 {
            QUAD_AA_TOP
        } else if valid_w[2] == 0 {
            QUAD_AA_BOTTOM
        } else {
            QUAD_AA_LEFT
        };
        extra_vertices.edge_flags = quad.edge_flags & !v2_edge_flag;

        v.x = f4_select(
            not_valid_w,
            next_cw(clip_x),
            f4_select(not_cw_valid, mid_x, v.x),
        );
        v.y = f4_select(
            not_valid_w,
            next_cw(clip_y),
            f4_select(not_cw_valid, mid_y, v.y),
        );
        v.w = f4_select(not_valid_w, clip_w, f4_select(not_cw_valid, mid_w, v.w));
        v.u = f4_select(
            not_valid_w,
            next_cw(clip_u),
            f4_select(not_cw_valid, mid_u, v.u),
        );
        v.v = f4_select(
            not_valid_w,
            next_cw(clip_v),
            f4_select(not_cw_valid, mid_v, v.v),
        );
        v.r = f4_select(
            not_valid_w,
            next_cw(clip_r),
            f4_select(not_cw_valid, mid_r, v.r),
        );

        let v1_edge_flag = if valid_w[0] == 0 {
            QUAD_AA_LEFT
        } else if valid_w[1] == 0 {
            QUAD_AA_BOTTOM
        } else if valid_w[2] == 0 {
            QUAD_AA_TOP
        } else {
            QUAD_AA_RIGHT
        };

        v.as_gr_quads(
            &mut quad.device,
            QuadType::Perspective,
            Some(&mut quad.local),
            local_type,
        );
        quad.edge_flags &= !v1_edge_flag;

        v2.as_gr_quads(
            &mut extra_vertices.device,
            QuadType::Perspective,
            Some(&mut extra_vertices.local),
            local_type,
        );
        2
    }
}

fn interpolate_local(
    alpha: f32,
    v0: usize,
    v1: usize,
    v2: usize,
    v3: usize,
    lx: &mut [f32; 4],
    ly: &mut [f32; 4],
    lw: &mut [f32; 4],
) {
    let beta = 1.0 - alpha;
    lx[v0] = alpha * lx[v0] + beta * lx[v2];
    ly[v0] = alpha * ly[v0] + beta * ly[v2];
    lw[v0] = alpha * lw[v0] + beta * lw[v2];

    lx[v1] = alpha * lx[v1] + beta * lx[v3];
    ly[v1] = alpha * ly[v1] + beta * ly[v3];
    lw[v1] = alpha * lw[v1] + beta * lw[v3];
}

#[allow(clippy::too_many_arguments)]
fn crop_rect_edge(
    clip: &Rect,
    v0: usize,
    v1: usize,
    v2: usize,
    v3: usize,
    x: &mut [f32; 4],
    y: &mut [f32; 4],
    mut local: Option<(&mut [f32; 4], &mut [f32; 4], &mut [f32; 4])>,
) -> bool {
    if scalar_nearly_equal(x[v0], x[v1], SK_SCALAR_NEARLY_ZERO) {
        if x[v0] < clip.left && x[v2] >= clip.left {
            if let Some((lx, ly, lw)) = local.as_mut() {
                let alpha = (x[v2] - clip.left) / (x[v2] - x[v0]);
                interpolate_local(alpha, v0, v1, v2, v3, lx, ly, lw);
            }
            x[v0] = clip.left;
            x[v1] = clip.left;
            return true;
        } else if x[v0] > clip.right && x[v2] <= clip.right {
            if let Some((lx, ly, lw)) = local.as_mut() {
                let alpha = (clip.right - x[v2]) / (x[v0] - x[v2]);
                interpolate_local(alpha, v0, v1, v2, v3, lx, ly, lw);
            }
            x[v0] = clip.right;
            x[v1] = clip.right;
            return true;
        }
    } else {
        if y[v0] < clip.top && y[v2] >= clip.top {
            if let Some((lx, ly, lw)) = local.as_mut() {
                let alpha = (y[v2] - clip.top) / (y[v2] - y[v0]);
                interpolate_local(alpha, v0, v1, v2, v3, lx, ly, lw);
            }
            y[v0] = clip.top;
            y[v1] = clip.top;
            return true;
        } else if y[v0] > clip.bottom && y[v2] <= clip.bottom {
            if let Some((lx, ly, lw)) = local.as_mut() {
                let alpha = (clip.bottom - y[v2]) / (y[v0] - y[v2]);
                interpolate_local(alpha, v0, v1, v2, v3, lx, ly, lw);
            }
            y[v0] = clip.bottom;
            y[v1] = clip.bottom;
            return true;
        }
    }
    false
}

fn crop_rect(
    clip: &Rect,
    x: &mut [f32; 4],
    y: &mut [f32; 4],
    mut local: Option<(&mut [f32; 4], &mut [f32; 4], &mut [f32; 4])>,
) -> u32 {
    let mut flags = QUAD_AA_NONE;
    if crop_rect_edge(
        clip,
        0,
        1,
        2,
        3,
        x,
        y,
        local.as_mut().map(|(a, b, c)| (&mut **a, &mut **b, &mut **c)),
    ) {
        flags |= QUAD_AA_LEFT;
    }
    if crop_rect_edge(
        clip,
        0,
        2,
        1,
        3,
        x,
        y,
        local.as_mut().map(|(a, b, c)| (&mut **a, &mut **b, &mut **c)),
    ) {
        flags |= QUAD_AA_TOP;
    }
    if crop_rect_edge(
        clip,
        2,
        3,
        0,
        1,
        x,
        y,
        local.as_mut().map(|(a, b, c)| (&mut **a, &mut **b, &mut **c)),
    ) {
        flags |= QUAD_AA_RIGHT;
    }
    if crop_rect_edge(clip, 1, 3, 0, 2, x, y, local) {
        flags |= QUAD_AA_BOTTOM;
    }
    flags
}

fn crop_simple_rect(
    clip: &Rect,
    x: &mut [f32; 4],
    y: &mut [f32; 4],
    mut local: Option<(&mut [f32; 4], &mut [f32; 4])>,
) -> u32 {
    let mut flags = QUAD_AA_NONE;
    let (dx, dy) = if let Some((lx, ly)) = local.as_ref() {
        ((lx[2] - lx[0]) / (x[2] - x[0]), (ly[1] - ly[0]) / (y[1] - y[0]))
    } else {
        (0.0, 0.0)
    };
    if clip.left > x[0] {
        if let Some((lx, _)) = local.as_mut() {
            lx[0] += (clip.left - x[0]) * dx;
            lx[1] = lx[0];
        }
        x[0] = clip.left;
        x[1] = clip.left;
        flags |= QUAD_AA_LEFT;
    }
    if clip.top > y[0] {
        if let Some((_, ly)) = local.as_mut() {
            ly[0] += (clip.top - y[0]) * dy;
            ly[2] = ly[0];
        }
        y[0] = clip.top;
        y[2] = clip.top;
        flags |= QUAD_AA_TOP;
    }
    if clip.right < x[2] {
        if let Some((lx, _)) = local.as_mut() {
            lx[2] -= (x[2] - clip.right) * dx;
            lx[3] = lx[2];
        }
        x[2] = clip.right;
        x[3] = clip.right;
        flags |= QUAD_AA_RIGHT;
    }
    if clip.bottom < y[1] {
        if let Some((_, ly)) = local.as_mut() {
            ly[1] -= (y[1] - clip.bottom) * dy;
            ly[3] = ly[1];
        }
        y[1] = clip.bottom;
        y[3] = clip.bottom;
        flags |= QUAD_AA_BOTTOM;
    }
    flags
}

fn is_simple_rect(quad: &Quad) -> bool {
    if quad.quad_type != QuadType::AxisAligned {
        return false;
    }
    (quad.x[0] + SK_SCALAR_NEARLY_ZERO) < quad.x[2]
        && (quad.y[0] + SK_SCALAR_NEARLY_ZERO) < quad.y[1]
}

#[allow(clippy::too_many_arguments)]
fn barycentric_coords(
    mut x0: f32,
    mut y0: f32,
    mut x1: f32,
    mut y1: f32,
    mut x2: f32,
    mut y2: f32,
    test_x: F4,
    test_y: F4,
) -> Option<(F4, F4, F4)> {
    const COORD_LIMIT: f32 = 1e7;
    let mut scale_x =
        cpp_max_f32(cpp_max_f32(x0, x1), x2) - cpp_min_f32(cpp_min_f32(x0, x1), x2);
    let mut scale_y =
        cpp_max_f32(cpp_max_f32(y0, y1), y2) - cpp_min_f32(cpp_min_f32(y0, y1), y2);
    if scale_x > COORD_LIMIT {
        scale_x = COORD_LIMIT / scale_x;
        x0 *= scale_x;
        x1 *= scale_x;
        x2 *= scale_x;
    } else {
        scale_x = 1.0;
    }
    if scale_y > COORD_LIMIT {
        scale_y = COORD_LIMIT / scale_y;
        y0 *= scale_y;
        y1 *= scale_y;
        y2 *= scale_y;
    } else {
        scale_y = 1.0;
    }

    let v0x = x2 - x0;
    let v0y = y2 - y0;
    let v1x = x1 - x0;
    let v1y = y1 - y0;

    let dot00 = v0x * v0x + v0y * v0y;
    let dot01 = v0x * v1x + v0y * v1y;
    let dot11 = v1x * v1x + v1y * v1y;

    let mut inv_denom = dot00 * dot11 - dot01 * dot01;
    const EMPTY_TRI_TOLERANCE: f32 = 1.0 / (1 << 5) as f32;
    if scalar_nearly_zero(inv_denom, EMPTY_TRI_TOLERANCE) {
        return None;
    } else {
        inv_denom = 1.0 / inv_denom;
    }

    let v2x = f4_sub(f4_scale(scale_x, test_x), [x0; 4]);
    let v2y = f4_sub(f4_scale(scale_y, test_y), [y0; 4]);

    let dot02 = f4_add(f4_scale(v0x, v2x), f4_scale(v0y, v2y));
    let dot12 = f4_add(f4_scale(v1x, v2x), f4_scale(v1y, v2y));

    let u = f4_scale(inv_denom, f4_sub(f4_scale(dot11, dot02), f4_scale(dot01, dot12)));
    let v = f4_scale(inv_denom, f4_sub(f4_scale(dot00, dot12), f4_scale(dot01, dot02)));
    let w = f4_sub(f4_sub([1.0; 4], u), v);

    Some((u, v, w))
}

fn inside_triangle(u: F4, v: F4, w: F4) -> M4 {
    let iu = m4_and(f4_ge(u, [0.0; 4]), f4_le(u, [1.0; 4]));
    let iv = m4_and(f4_ge(v, [0.0; 4]), f4_le(v, [1.0; 4]));
    let iw = m4_and(f4_ge(w, [0.0; 4]), f4_le(w, [1.0; 4]));
    m4_and(m4_and(iu, iv), iw)
}

/// Port of `GrQuadUtils::CropToRect`.
pub fn crop_to_rect(
    crop_rect_in: &Rect,
    crop_aa: bool,
    quad: &mut DrawQuad,
    compute_local: bool,
) -> bool {
    debug_assert!(quad.device.is_finite());

    if quad.device.quad_type == QuadType::AxisAligned {
        let clipped_edges = if compute_local {
            if is_simple_rect(&quad.device) && is_simple_rect(&quad.local) {
                crop_simple_rect(
                    crop_rect_in,
                    &mut quad.device.x,
                    &mut quad.device.y,
                    Some((&mut quad.local.x, &mut quad.local.y)),
                )
            } else {
                crop_rect(
                    crop_rect_in,
                    &mut quad.device.x,
                    &mut quad.device.y,
                    Some((&mut quad.local.x, &mut quad.local.y, &mut quad.local.w)),
                )
            }
        } else if is_simple_rect(&quad.device) {
            crop_simple_rect(crop_rect_in, &mut quad.device.x, &mut quad.device.y, None)
        } else {
            crop_rect(crop_rect_in, &mut quad.device.x, &mut quad.device.y, None)
        };

        if crop_aa {
            quad.edge_flags |= clipped_edges;
        } else {
            quad.edge_flags &= !clipped_edges;
        }
        return true;
    }

    if compute_local || quad.device.quad_type == QuadType::Perspective {
        return false;
    }

    let dev_x = quad.device.x;
    let dev_y = quad.device.y;
    let clip_x = [
        crop_rect_in.left,
        crop_rect_in.left,
        crop_rect_in.right,
        crop_rect_in.right,
    ];
    let clip_y = [
        crop_rect_in.top,
        crop_rect_in.bottom,
        crop_rect_in.top,
        crop_rect_in.bottom,
    ];

    let Some((u1, v1, w1)) = barycentric_coords(
        dev_x[0], dev_y[0], dev_x[1], dev_y[1], dev_x[2], dev_y[2], clip_x, clip_y,
    ) else {
        return false;
    };
    let Some((u2, v2, w2)) = barycentric_coords(
        dev_x[1], dev_y[1], dev_x[3], dev_y[3], dev_x[2], dev_y[2], clip_x, clip_y,
    ) else {
        return false;
    };

    let in_tri1 = inside_triangle(u1, v1, w1);
    let in_tri2 = inside_triangle(u2, v2, w2);
    if m4_all(m4_or(in_tri1, in_tri2)) {
        quad.device.x = clip_x;
        quad.device.y = clip_y;
        quad.device.set_quad_type(QuadType::AxisAligned);
        quad.edge_flags = if crop_aa { QUAD_AA_ALL } else { QUAD_AA_NONE };
        return true;
    }

    false
}

/// Port of `GrQuadUtils::WillUseHairline`.
pub fn will_use_hairline(quad: &Quad, aa_type: AAType, edge_flags: u32) -> bool {
    if aa_type != AAType::Coverage || edge_flags != QUAD_AA_ALL {
        return false;
    }

    if quad.quad_type == QuadType::AxisAligned {
        let d = cpp_min_f32((quad.x[3] - quad.x[0]).abs(), (quad.y[3] - quad.y[0]).abs());
        d < 1.0
    } else {
        let mut helper = TessellationHelper::default();
        helper.reset(quad, None);
        helper.is_subpixel()
    }
}

// ============================================================================
// TessellationHelper (exact port of GrQuadUtils::TessellationHelper)
// ============================================================================

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default)]
pub struct EdgeVectors {
    pub x2d: F4,
    pub y2d: F4,
    pub dx: F4,
    pub dy: F4,
    pub inv_lengths: F4,
    pub cos_theta: F4,
    pub inv_sin_theta: F4,
}

impl EdgeVectors {
    pub fn reset(&mut self, xs: F4, ys: F4, ws: F4, quad_type: QuadType) {
        if quad_type == QuadType::Perspective {
            let iw = f4_div([1.0; 4], ws);
            self.x2d = f4_mul(xs, iw);
            self.y2d = f4_mul(ys, iw);
        } else {
            self.x2d = xs;
            self.y2d = ys;
        }

        self.dx = f4_sub(next_ccw(self.x2d), self.x2d);
        self.dy = f4_sub(next_ccw(self.y2d), self.y2d);
        self.inv_lengths = f4_div(
            [1.0; 4],
            f4_sqrt(f4_add(f4_mul(self.dx, self.dx), f4_mul(self.dy, self.dy))),
        );

        self.dx = f4_mul(self.dx, self.inv_lengths);
        self.dy = f4_mul(self.dy, self.inv_lengths);

        if quad_type <= QuadType::Rectilinear {
            self.cos_theta = [0.0; 4];
            self.inv_sin_theta = [1.0; 4];
        } else {
            self.cos_theta = f4_add(
                f4_mul(self.dx, next_cw(self.dx)),
                f4_mul(self.dy, next_cw(self.dy)),
            );
            self.inv_sin_theta = f4_div(
                [1.0; 4],
                f4_sqrt(f4_sub([1.0; 4], f4_mul(self.cos_theta, self.cos_theta))),
            );
        }
    }
}

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default)]
pub struct EdgeEquations {
    pub a: F4,
    pub b: F4,
    pub c: F4,
}

impl EdgeEquations {
    pub fn reset(&mut self, ev: &EdgeVectors) {
        let mut dx = ev.dx;
        let mut dy = ev.dy;
        correct_bad_edges(
            f4_ge(ev.inv_lengths, [INV_DIST_TOLERANCE; 4]),
            &mut dx,
            &mut dy,
            None,
        );

        let c = f4_sub(f4_mul(dx, ev.y2d), f4_mul(dy, ev.x2d));
        let test = f4_add(
            f4_mul(dy, next_cw(ev.x2d)),
            f4_add(f4_mul(f4_neg(dx), next_cw(ev.y2d)), c),
        );
        if m4_any(f4_lt(test, [-DIST_TOLERANCE; 4])) {
            self.a = f4_neg(dy);
            self.b = dx;
            self.c = f4_neg(c);
        } else {
            self.a = dy;
            self.b = f4_neg(dx);
            self.c = c;
        }
    }

    pub fn estimate_coverage(&self, x2d: F4, y2d: F4) -> F4 {
        let d0 = f4_add(f4_scale(self.a[0], x2d), f4_add(f4_scale(self.b[0], y2d), [self.c[0]; 4]));
        let d1 = f4_add(f4_scale(self.a[1], x2d), f4_add(f4_scale(self.b[1], y2d), [self.c[1]; 4]));
        let d2 = f4_add(f4_scale(self.a[2], x2d), f4_add(f4_scale(self.b[2], y2d), [self.c[2]; 4]));
        let d3 = f4_add(f4_scale(self.a[3], x2d), f4_add(f4_scale(self.b[3], y2d), [self.c[3]; 4]));

        let w = f4_max([0.0; 4], f4_min([1.0; 4], f4_add(d0, d3)));
        let h = f4_max([0.0; 4], f4_min([1.0; 4], f4_add(d1, d2)));
        f4_mul(w, h)
    }

    pub fn is_subpixel(&self, x2d: F4, y2d: F4) -> bool {
        let s1212_a = shuffle(self.a, 1, 2, 1, 2);
        let s1212_b = shuffle(self.b, 1, 2, 1, 2);
        let s1212_c = shuffle(self.c, 1, 2, 1, 2);
        let s3300_a = shuffle(self.a, 3, 3, 0, 0);
        let s3300_b = shuffle(self.b, 3, 3, 0, 0);
        let s3300_c = shuffle(self.c, 3, 3, 0, 0);

        let d1 = f4_add(f4_add(f4_mul(x2d, s1212_a), f4_mul(y2d, s1212_b)), s1212_c);
        let d2 = f4_add(f4_add(f4_mul(x2d, s3300_a), f4_mul(y2d, s3300_b)), s3300_c);
        m4_all(f4_lt(f4_min(d1, d2), [1.0; 4]))
    }

    pub fn compute_degenerate_quad(
        &self,
        signed_edge_distances: F4,
        x2d: &mut F4,
        y2d: &mut F4,
        aa_mask: &mut M4,
    ) -> i32 {
        for i in 0..4 {
            let d = f4_add(
                f4_add(f4_scale(self.a[i], *x2d), f4_scale(self.b[i], *y2d)),
                [self.c[i]; 4],
            );
            if m4_all(f4_lt(f4_abs(d), [DIST_TOLERANCE; 4])) {
                *aa_mask = [0; 4];
                return 4;
            }
        }

        *aa_mask = f4_ne(signed_edge_distances, [0.0; 4]);

        let oc = f4_add(self.c, signed_edge_distances);

        let denom = f4_sub(
            f4_mul(self.a, next_cw(self.b)),
            f4_mul(self.b, next_cw(self.a)),
        );
        let mut px = f4_div(
            f4_sub(f4_mul(self.b, next_cw(oc)), f4_mul(oc, next_cw(self.b))),
            denom,
        );
        let mut py = f4_div(
            f4_sub(f4_mul(oc, next_cw(self.a)), f4_mul(self.a, next_cw(oc))),
            denom,
        );
        correct_bad_coords(
            f4_lt(f4_abs(denom), [TOLERANCE; 4]),
            &mut px,
            &mut py,
            None,
        );

        let dists1 = f4_add(
            f4_add(
                f4_mul(px, shuffle(self.a, 3, 3, 0, 0)),
                f4_mul(py, shuffle(self.b, 3, 3, 0, 0)),
            ),
            shuffle(oc, 3, 3, 0, 0),
        );
        let dists2 = f4_add(
            f4_add(
                f4_mul(px, shuffle(self.a, 1, 2, 1, 2)),
                f4_mul(py, shuffle(self.b, 1, 2, 1, 2)),
            ),
            shuffle(oc, 1, 2, 1, 2),
        );

        let d1v0 = f4_lt(dists1, [DIST_TOLERANCE; 4]);
        let d2v0 = f4_lt(dists2, [DIST_TOLERANCE; 4]);
        let d1_and_2 = m4_and(d1v0, d2v0);
        let d1_or_2 = m4_or(d1v0, d2v0);

        if !m4_any(d1_or_2) {
            *x2d = px;
            *y2d = py;
            4
        } else if m4_any(d1_and_2) {
            let cx = 0.25 * (x2d[0] + x2d[1] + x2d[2] + x2d[3]);
            let cy = 0.25 * (y2d[0] + y2d[1] + y2d[2] + y2d[3]);
            *x2d = [cx; 4];
            *y2d = [cy; 4];
            let any_aa = if m4_any(*aa_mask) { 1 } else { 0 };
            *aa_mask = [any_aa; 4];
            1
        } else if m4_all(d1_or_2) {
            if dists1[2] < DIST_TOLERANCE && dists1[3] < DIST_TOLERANCE {
                *x2d = f4_scale(0.5, f4_add(shuffle(px, 0, 1, 0, 1), shuffle(px, 2, 3, 2, 3)));
                *y2d = f4_scale(0.5, f4_add(shuffle(py, 0, 1, 0, 1), shuffle(py, 2, 3, 2, 3)));
                *aa_mask = m4_or(*aa_mask, [1, 0, 0, 1]);
            } else {
                *x2d = f4_scale(0.5, f4_add(shuffle(px, 0, 0, 2, 2), shuffle(px, 1, 1, 3, 3)));
                *y2d = f4_scale(0.5, f4_add(shuffle(py, 0, 0, 2, 2), shuffle(py, 1, 1, 3, 3)));
                *aa_mask = m4_or(*aa_mask, [0, 1, 1, 0]);
            }
            2
        } else {
            let e_denom = [
                self.a[0] * self.b[3] - self.b[0] * self.a[3],
                self.a[1] * self.b[2] - self.b[1] * self.a[2],
            ];
            let ex = [
                (self.b[0] * oc[3] - oc[0] * self.b[3]) / e_denom[0],
                (self.b[1] * oc[2] - oc[1] * self.b[2]) / e_denom[1],
            ];
            let ey = [
                (oc[0] * self.a[3] - self.a[0] * oc[3]) / e_denom[0],
                (oc[1] * self.a[2] - self.a[1] * oc[2]) / e_denom[1],
            ];

            let avg_x = f4_scale(0.5, f4_add(shuffle(px, 0, 1, 0, 2), shuffle(px, 2, 3, 1, 3)));
            let avg_y = f4_scale(0.5, f4_add(shuffle(py, 0, 1, 0, 2), shuffle(py, 2, 3, 1, 3)));
            for i in 0..4 {
                if dists1[i] < -DIST_TOLERANCE && e_denom[0].abs() > TOLERANCE {
                    px[i] = ex[0];
                    py[i] = ey[0];
                } else if d1v0[i] != 0 {
                    px[i] = avg_x[i % 2];
                    py[i] = avg_y[i % 2];
                } else if dists2[i] < -DIST_TOLERANCE && e_denom[1].abs() > TOLERANCE {
                    px[i] = ex[1];
                    py[i] = ey[1];
                } else if d2v0[i] != 0 {
                    px[i] = avg_x[i / 2 + 2];
                    py[i] = avg_y[i / 2 + 2];
                }
            }

            *aa_mask = m4_or(
                m4_or(*aa_mask, m4_and(d1_or_2, next_cw(*aa_mask))),
                m4_and(next_ccw(d1_or_2), next_ccw(*aa_mask)),
            );
            *x2d = px;
            *y2d = py;
            3
        }
    }
}

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default)]
pub struct OutsetRequest {
    pub edge_distances: F4,
    pub inset_degenerate: bool,
    pub outset_degenerate: bool,
}

impl OutsetRequest {
    pub fn reset(&mut self, ev: &EdgeVectors, quad_type: QuadType, edge_distances: F4) {
        self.edge_distances = edge_distances;

        if quad_type <= QuadType::Rectilinear {
            self.outset_degenerate = false;
            let width_change = edge_distances[0] + edge_distances[3];
            let height_change = edge_distances[1] + edge_distances[2];
            self.inset_degenerate = (width_change > 0.0
                && ev.inv_lengths[1] > 1.0 / width_change)
                || (height_change > 0.0 && ev.inv_lengths[0] > 1.0 / height_change);
        } else if m4_any(f4_ge(ev.inv_lengths, [INV_DIST_TOLERANCE; 4])) {
            self.outset_degenerate = true;
            self.inset_degenerate = true;
        } else if m4_any(f4_ge(f4_abs(ev.cos_theta), [0.9; 4])) {
            self.outset_degenerate = true;
            self.inset_degenerate = true;
        } else {
            let half_tan_theta = f4_mul(f4_neg(ev.cos_theta), ev.inv_sin_theta);
            let edge_adjust = f4_add(
                f4_add(
                    f4_mul(edge_distances, f4_add(half_tan_theta, next_ccw(half_tan_theta))),
                    f4_mul(next_ccw(edge_distances), next_ccw(ev.inv_sin_theta)),
                ),
                f4_mul(next_cw(edge_distances), ev.inv_sin_theta),
            );
            let threshold = f4_sub([0.1; 4], f4_div([1.0; 4], ev.inv_lengths));
            self.outset_degenerate = m4_any(f4_lt(edge_adjust, threshold));
            self.inset_degenerate = m4_any(f4_gt(edge_adjust, f4_neg(threshold)));
        }
    }
}

#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default)]
pub struct Vertices {
    pub x: F4,
    pub y: F4,
    pub w: F4,
    pub u: F4,
    pub v: F4,
    pub r: F4,
    pub uvr_count: i32,
}

impl Vertices {
    pub fn reset(&mut self, device_quad: &Quad, local_quad: Option<&Quad>) {
        self.x = device_quad.x;
        self.y = device_quad.y;
        self.w = device_quad.w;

        if let Some(lq) = local_quad {
            self.u = lq.x;
            self.v = lq.y;
            self.r = lq.w;
            self.uvr_count = if lq.has_perspective() { 3 } else { 2 };
        } else {
            self.uvr_count = 0;
        }
    }

    pub fn as_gr_quads(
        &self,
        device_out: &mut Quad,
        device_type: QuadType,
        local_out: Option<&mut Quad>,
        local_type: QuadType,
    ) {
        device_out.x = self.x;
        device_out.y = self.y;
        device_out.w = if device_type == QuadType::Perspective {
            self.w
        } else {
            [1.0; 4]
        };
        device_out.set_quad_type(device_type);

        if self.uvr_count > 0 {
            if let Some(lo) = local_out {
                lo.x = self.u;
                lo.y = self.v;
                lo.w = if local_type == QuadType::Perspective && self.uvr_count == 3 {
                    self.r
                } else {
                    [1.0; 4]
                };
                lo.set_quad_type(local_type);
            }
        }
    }

    pub fn move_along(&mut self, ev: &EdgeVectors, signed_edge_distances: F4) {
        let mut signed_outsets = f4_mul(f4_neg(ev.inv_sin_theta), next_cw(signed_edge_distances));
        let mut signed_outsets_cw = f4_mul(ev.inv_sin_theta, signed_edge_distances);

        self.x = f4_add(
            self.x,
            f4_add(
                f4_mul(signed_outsets_cw, next_cw(ev.dx)),
                f4_mul(signed_outsets, ev.dx),
            ),
        );
        self.y = f4_add(
            self.y,
            f4_add(
                f4_mul(signed_outsets_cw, next_cw(ev.dy)),
                f4_mul(signed_outsets, ev.dy),
            ),
        );
        if self.uvr_count > 0 {
            signed_outsets = f4_mul(signed_outsets, ev.inv_lengths);
            signed_outsets_cw = f4_mul(signed_outsets_cw, next_cw(ev.inv_lengths));
            let du = f4_sub(next_ccw(self.u), self.u);
            let dv = f4_sub(next_ccw(self.v), self.v);
            self.u = f4_add(
                self.u,
                f4_add(f4_mul(signed_outsets_cw, next_cw(du)), f4_mul(signed_outsets, du)),
            );
            self.v = f4_add(
                self.v,
                f4_add(f4_mul(signed_outsets_cw, next_cw(dv)), f4_mul(signed_outsets, dv)),
            );
            if self.uvr_count == 3 {
                let dr = f4_sub(next_ccw(self.r), self.r);
                self.r = f4_add(
                    self.r,
                    f4_add(
                        f4_mul(signed_outsets_cw, next_cw(dr)),
                        f4_mul(signed_outsets, dr),
                    ),
                );
            }
        }
    }

    pub fn move_to(&mut self, x2d: F4, y2d: F4, mask: M4) {
        let mut e1x = f4_sub(shuffle(self.x, 2, 3, 2, 3), shuffle(self.x, 0, 1, 0, 1));
        let mut e1y = f4_sub(shuffle(self.y, 2, 3, 2, 3), shuffle(self.y, 0, 1, 0, 1));
        let mut e1w = f4_sub(shuffle(self.w, 2, 3, 2, 3), shuffle(self.w, 0, 1, 0, 1));
        let e1_bad = f4_lt(f4_add(f4_mul(e1x, e1x), f4_mul(e1y, e1y)), [DIST2_TOLERANCE; 4]);
        correct_bad_edges(e1_bad, &mut e1x, &mut e1y, Some(&mut e1w));

        let mut e2x = f4_sub(shuffle(self.x, 1, 1, 3, 3), shuffle(self.x, 0, 0, 2, 2));
        let mut e2y = f4_sub(shuffle(self.y, 1, 1, 3, 3), shuffle(self.y, 0, 0, 2, 2));
        let mut e2w = f4_sub(shuffle(self.w, 1, 1, 3, 3), shuffle(self.w, 0, 0, 2, 2));
        let e2_bad = f4_lt(f4_add(f4_mul(e2x, e2x), f4_mul(e2y, e2y)), [DIST2_TOLERANCE; 4]);
        correct_bad_edges(e2_bad, &mut e2x, &mut e2y, Some(&mut e2w));

        let c1x = f4_sub(f4_mul(e1w, x2d), e1x);
        let c1y = f4_sub(f4_mul(e1w, y2d), e1y);
        let c2x = f4_sub(f4_mul(e2w, x2d), e2x);
        let c2y = f4_sub(f4_mul(e2w, y2d), e2y);
        let c3x = f4_sub(f4_mul(self.w, x2d), self.x);
        let c3y = f4_sub(f4_mul(self.w, y2d), self.y);

        let (a, b, denom) = if m4_all(mask) {
            let denom = f4_sub(f4_mul(c1x, c2y), f4_mul(c2x, c1y));
            let a = f4_div(f4_sub(f4_mul(c2x, c3y), f4_mul(c3x, c2y)), denom);
            let b = f4_div(f4_sub(f4_mul(c3x, c1y), f4_mul(c1x, c3y)), denom);
            (a, b, denom)
        } else {
            let a_mask = shuffle(mask, 0, 0, 3, 3);
            let b_mask = shuffle(mask, 2, 1, 2, 1);

            let use_c1x = f4_gt(f4_abs(c1x), f4_abs(c1y));
            let use_c2x = f4_gt(f4_abs(c2x), f4_abs(c2y));

            let denom = f4_select(
                a_mask,
                f4_select(
                    b_mask,
                    f4_sub(f4_mul(c1x, c2y), f4_mul(c2x, c1y)),
                    f4_select(use_c1x, c1x, c1y),
                ),
                f4_select(b_mask, f4_select(use_c2x, c2x, c2y), [1.0; 4]),
            );

            let a = f4_div(
                f4_select(
                    a_mask,
                    f4_select(
                        b_mask,
                        f4_sub(f4_mul(c2x, c3y), f4_mul(c3x, c2y)),
                        f4_select(use_c1x, f4_neg(c3x), f4_neg(c3y)),
                    ),
                    [0.0; 4],
                ),
                denom,
            );
            let b = f4_div(
                f4_select(
                    b_mask,
                    f4_select(
                        a_mask,
                        f4_sub(f4_mul(c3x, c1y), f4_mul(c1x, c3y)),
                        f4_select(use_c2x, f4_neg(c3x), f4_neg(c3y)),
                    ),
                    [0.0; 4],
                ),
                denom,
            );
            (a, b, denom)
        };

        self.x = f4_add(self.x, f4_add(f4_mul(a, e1x), f4_mul(b, e2x)));
        self.y = f4_add(self.y, f4_add(f4_mul(a, e1y), f4_mul(b, e2y)));
        self.w = f4_add(self.w, f4_add(f4_mul(a, e1w), f4_mul(b, e2w)));

        let neg_w = f4_lt(self.w, [0.0; 4]);
        if m4_any(neg_w) {
            let scale = f4_select(neg_w, [-1.0; 4], [1.0; 4]);
            self.x = f4_mul(self.x, scale);
            self.y = f4_mul(self.y, scale);
            self.w = f4_mul(self.w, scale);
        }

        let bad_denom = f4_lt(f4_abs(denom), [TOLERANCE; 4]);
        correct_bad_coords(bad_denom, &mut self.x, &mut self.y, Some(&mut self.w));

        if self.uvr_count > 0 {
            let mut e1u = f4_sub(shuffle(self.u, 2, 3, 2, 3), shuffle(self.u, 0, 1, 0, 1));
            let mut e1v = f4_sub(shuffle(self.v, 2, 3, 2, 3), shuffle(self.v, 0, 1, 0, 1));
            let mut e1r = f4_sub(shuffle(self.r, 2, 3, 2, 3), shuffle(self.r, 0, 1, 0, 1));
            correct_bad_edges(e1_bad, &mut e1u, &mut e1v, Some(&mut e1r));

            let mut e2u = f4_sub(shuffle(self.u, 1, 1, 3, 3), shuffle(self.u, 0, 0, 2, 2));
            let mut e2v = f4_sub(shuffle(self.v, 1, 1, 3, 3), shuffle(self.v, 0, 0, 2, 2));
            let mut e2r = f4_sub(shuffle(self.r, 1, 1, 3, 3), shuffle(self.r, 0, 0, 2, 2));
            correct_bad_edges(e2_bad, &mut e2u, &mut e2v, Some(&mut e2r));

            self.u = f4_add(self.u, f4_add(f4_mul(a, e1u), f4_mul(b, e2u)));
            self.v = f4_add(self.v, f4_add(f4_mul(a, e1v), f4_mul(b, e2v)));
            if self.uvr_count == 3 {
                self.r = f4_add(self.r, f4_add(f4_mul(a, e1r), f4_mul(b, e2r)));
                correct_bad_coords(bad_denom, &mut self.u, &mut self.v, Some(&mut self.r));
            } else {
                correct_bad_coords(bad_denom, &mut self.u, &mut self.v, None);
            }
        }
    }
}

/// Exact state mirror of `GrQuadUtils::TessellationHelper` so C++ stack-allocated instances
/// can pass `&mut TessellationHelper` directly across FFI with zero heap allocation.
#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default)]
pub struct TessellationHelper {
    pub original: Vertices,
    pub edge_vectors: EdgeVectors,
    pub device_type: QuadType,
    pub local_type: QuadType,
    pub outset_request: OutsetRequest,
    pub edge_equations: EdgeEquations,
    pub vertices_valid: bool,
    pub outset_request_valid: bool,
    pub edge_equations_valid: bool,
}

impl TessellationHelper {
    pub fn reset(&mut self, device_quad: &Quad, local_quad: Option<&Quad>) {
        self.device_type = device_quad.quad_type;
        self.local_type = local_quad.map_or(QuadType::AxisAligned, |q| q.quad_type);

        self.outset_request_valid = false;
        self.edge_equations_valid = false;

        self.original.reset(device_quad, local_quad);
        self.edge_vectors
            .reset(self.original.x, self.original.y, self.original.w, self.device_type);

        self.vertices_valid = true;
    }

    pub fn inset(
        &mut self,
        edge_distances: F4,
        device_inset: &mut Quad,
        local_inset: Option<&mut Quad>,
    ) -> F4 {
        debug_assert!(self.vertices_valid);

        let mut inset = self.original;
        let req = *self.get_outset_request(edge_distances);
        let neg_dists = f4_neg(req.edge_distances);
        let vertex_count = if req.inset_degenerate {
            self.adjust_degenerate_vertices(neg_dists, &mut inset)
        } else {
            self.adjust_vertices(neg_dists, &mut inset);
            4
        };

        inset.as_gr_quads(device_inset, self.device_type, local_inset, self.local_type);
        if vertex_count < 3 {
            let eq = *self.get_edge_equations_ref();
            eq.estimate_coverage(f4_div(inset.x, inset.w), f4_div(inset.y, inset.w))
        } else {
            [1.0; 4]
        }
    }

    pub fn outset(
        &mut self,
        edge_distances: F4,
        device_outset: &mut Quad,
        local_outset: Option<&mut Quad>,
    ) {
        debug_assert!(self.vertices_valid);

        let mut outset = self.original;
        let req = *self.get_outset_request(edge_distances);
        if req.outset_degenerate {
            self.adjust_degenerate_vertices(req.edge_distances, &mut outset);
        } else {
            self.adjust_vertices(req.edge_distances, &mut outset);
        }

        outset.as_gr_quads(device_outset, self.device_type, local_outset, self.local_type);
    }

    pub fn get_edge_equations(&mut self) -> (F4, F4, F4) {
        debug_assert!(self.vertices_valid);
        let eq = *self.get_edge_equations_ref();
        (eq.a, eq.b, eq.c)
    }

    pub fn get_edge_lengths(&self) -> F4 {
        debug_assert!(self.vertices_valid);
        f4_div([1.0; 4], self.edge_vectors.inv_lengths)
    }

    pub fn is_subpixel(&mut self) -> bool {
        debug_assert!(self.vertices_valid);
        if self.device_type <= QuadType::Rectilinear {
            m4_any(f4_gt(self.edge_vectors.inv_lengths, [1.0; 4]))
        } else {
            let x2d = self.edge_vectors.x2d;
            let y2d = self.edge_vectors.y2d;
            self.get_edge_equations_ref().is_subpixel(x2d, y2d)
        }
    }

    fn get_outset_request(&mut self, edge_distances: F4) -> &OutsetRequest {
        if !self.outset_request_valid
            || m4_any(f4_ne(edge_distances, self.outset_request.edge_distances))
        {
            self.outset_request
                .reset(&self.edge_vectors, self.device_type, edge_distances);
            self.outset_request_valid = true;
        }
        &self.outset_request
    }

    fn get_edge_equations_ref(&mut self) -> &EdgeEquations {
        if !self.edge_equations_valid {
            self.edge_equations.reset(&self.edge_vectors);
            self.edge_equations_valid = true;
        }
        &self.edge_equations
    }

    fn adjust_vertices(&self, signed_edge_distances: F4, vertices: &mut Vertices) {
        if self.device_type < QuadType::Perspective {
            vertices.move_along(&self.edge_vectors, signed_edge_distances);
        } else {
            let mut projected = Vertices {
                x: self.edge_vectors.x2d,
                y: self.edge_vectors.y2d,
                w: [1.0; 4],
                u: [0.0; 4],
                v: [0.0; 4],
                r: [0.0; 4],
                uvr_count: 0,
            };
            projected.move_along(&self.edge_vectors, signed_edge_distances);
            vertices.move_to(
                projected.x,
                projected.y,
                f4_ne(signed_edge_distances, [0.0; 4]),
            );
        }
    }

    fn adjust_degenerate_vertices(&mut self, signed_edge_distances: F4, vertices: &mut Vertices) -> i32 {
        if self.device_type <= QuadType::Rectilinear {
            let half_lengths = f4_div([-0.5; 4], next_cw(self.edge_vectors.inv_lengths));
            let crossed_edges = f4_gt(half_lengths, signed_edge_distances);
            let safe_insets = f4_select(crossed_edges, half_lengths, signed_edge_distances);
            vertices.move_along(&self.edge_vectors, safe_insets);
            if m4_all(crossed_edges) { 1 } else { 2 }
        } else {
            let mut x2d = self.edge_vectors.x2d;
            let mut y2d = self.edge_vectors.y2d;
            let mut aa_mask = [0; 4];
            let eq = *self.get_edge_equations_ref();
            let vc = eq.compute_degenerate_quad(
                signed_edge_distances,
                &mut x2d,
                &mut y2d,
                &mut aa_mask,
            );
            vertices.move_to(x2d, y2d, aa_mask);
            vc
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quad_make_from_rect_and_as_rect() {
        let r = Rect::new(10.0, 20.0, 50.0, 80.0);
        let q = Quad::make_from_rect(&r, &Matrix::identity());
        assert_eq!(q.quad_type, QuadType::AxisAligned);
        assert_eq!(q.as_rect(), Some(r));
        assert!(!q.aa_has_effect_on_rect(QUAD_AA_ALL));

        let frac = Rect::new(10.5, 20.0, 50.0, 80.0);
        let qf = Quad::make_from_rect(&frac, &Matrix::identity());
        assert!(qf.aa_has_effect_on_rect(QUAD_AA_LEFT));
        assert!(!qf.aa_has_effect_on_rect(QUAD_AA_RIGHT));
    }

    #[test]
    fn test_resolve_aa_type() {
        let q = Quad::from_rect(&Rect::new(0.0, 0.0, 10.0, 10.0));
        assert_eq!(
            resolve_aa_type(AAType::Coverage, QUAD_AA_ALL, &q),
            (AAType::None, QUAD_AA_NONE)
        );
        assert_eq!(
            resolve_aa_type(AAType::Msaa, QUAD_AA_LEFT, &q),
            (AAType::Msaa, QUAD_AA_ALL)
        );
        let qf = Quad::from_rect(&Rect::new(0.5, 0.0, 10.0, 10.0));
        assert_eq!(
            resolve_aa_type(AAType::Coverage, QUAD_AA_LEFT, &qf),
            (AAType::Coverage, QUAD_AA_LEFT)
        );
    }

    #[test]
    fn test_crop_to_rect() {
        let mut dq = DrawQuad {
            device: Quad::from_rect(&Rect::new(0.0, 0.0, 100.0, 100.0)),
            local: Quad::from_rect(&Rect::new(0.0, 0.0, 10.0, 10.0)),
            edge_flags: QUAD_AA_NONE,
        };
        let crop = Rect::new(20.0, 30.0, 80.0, 70.0);
        assert!(crop_to_rect(&crop, true, &mut dq, true));
        assert_eq!(dq.device.as_rect(), Some(crop));
        assert_eq!(dq.local.as_rect(), Some(Rect::new(2.0, 3.0, 8.0, 7.0)));
        assert_eq!(dq.edge_flags, QUAD_AA_ALL);
    }

    #[test]
    fn test_tessellation_helper_inset_outset() {
        let dev = Quad::from_rect(&Rect::new(10.0, 20.0, 30.0, 50.0));
        let loc = Quad::from_rect(&Rect::new(0.0, 0.0, 20.0, 30.0));
        let mut helper = TessellationHelper::default();
        helper.reset(&dev, Some(&loc));
        assert!(!helper.is_subpixel());

        let mut dev_out = Quad::default();
        let mut loc_out = Quad::default();
        helper.outset([0.5; 4], &mut dev_out, Some(&mut loc_out));
        assert_eq!(dev_out.as_rect(), Some(Rect::new(9.5, 19.5, 30.5, 50.5)));
        assert_eq!(loc_out.as_rect(), Some(Rect::new(-0.5, -0.5, 20.5, 30.5)));

        let mut dev_in = Quad::default();
        let mut loc_in = Quad::default();
        let cov = helper.inset([0.5; 4], &mut dev_in, Some(&mut loc_in));
        assert_eq!(cov, [1.0; 4]);
        assert_eq!(dev_in.as_rect(), Some(Rect::new(10.5, 20.5, 29.5, 49.5)));

        // Subpixel quad collapses and estimates < 1.0 coverage
        let tiny = Quad::from_rect(&Rect::new(0.0, 0.0, 0.5, 0.5));
        assert!(will_use_hairline(&tiny, AAType::Coverage, QUAD_AA_ALL));
        helper.reset(&tiny, None);
        assert!(helper.is_subpixel());
        let cov_tiny = helper.inset([0.5; 4], &mut dev_in, None);
        for c in cov_tiny {
            assert!((c - 0.25).abs() < 1e-4, "expected ~0.25 coverage, got {c}");
        }
    }

    #[test]
    fn test_clip_to_w0() {
        // 1 vertex behind w=0 -> returns 2 quads (pentagon split)
        let mut q = DrawQuad {
            device: Quad {
                x: [0.0, 0.0, 10.0, 10.0],
                y: [0.0, 10.0, 0.0, 10.0],
                w: [-1.0, 1.0, 1.0, 1.0],
                quad_type: QuadType::Perspective,
            },
            local: Quad::from_rect(&Rect::new(0.0, 0.0, 1.0, 1.0)),
            edge_flags: QUAD_AA_ALL,
        };
        let mut extra = DrawQuad {
            device: Quad::default(),
            local: Quad::default(),
            edge_flags: QUAD_AA_NONE,
        };
        assert_eq!(clip_to_w0(&mut q, &mut extra), 2);
        for i in 0..4 {
            assert!(q.device.w[i] >= W0_PLANE_DISTANCE);
            assert!(extra.device.w[i] >= W0_PLANE_DISTANCE);
        }

        // All behind -> returns 0
        let mut behind = DrawQuad {
            device: Quad {
                x: [0.0; 4],
                y: [0.0; 4],
                w: [-1.0; 4],
                quad_type: QuadType::Perspective,
            },
            local: Quad::default(),
            edge_flags: QUAD_AA_ALL,
        };
        assert_eq!(clip_to_w0(&mut behind, &mut extra), 0);
    }
}
