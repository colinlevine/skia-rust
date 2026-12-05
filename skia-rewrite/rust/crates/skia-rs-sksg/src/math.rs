//! Mathematical and geometric primitives matching Skia's exact semantics for SkSG.

/// Maximum finite SkScalar value (`SK_ScalarMax`).
pub const SK_SCALAR_MAX: f32 = 3.402823466e+38_f32;
/// Minimum finite SkScalar value (`SK_ScalarMin`).
pub const SK_SCALAR_MIN: f32 = -SK_SCALAR_MAX;
/// Skia's `SK_ScalarNearlyZero` (`1.0 / (1 << 12)`).
pub const SK_SCALAR_NEARLY_ZERO: f32 = 1.0_f32 / (1 << 12) as f32;

/// ITU-R BT.709 luminance coefficients (`SK_LUM_COEFF_R/G/B`).
pub const SK_LUM_COEFF_R: f32 = 0.2126_f32;
pub const SK_LUM_COEFF_G: f32 = 0.7152_f32;
pub const SK_LUM_COEFF_B: f32 = 0.0722_f32;

/// `SK_MaxS32FitsInFloat` from `include/private/SkFloatingPoint.h`.
pub const SK_MAX_S32_FITS_IN_FLOAT: f32 = 2_147_483_520.0_f32;
/// `SK_MinS32FitsInFloat` from `include/private/SkFloatingPoint.h`.
pub const SK_MIN_S32_FITS_IN_FLOAT: f32 = -SK_MAX_S32_FITS_IN_FLOAT;

/// `SkRectPriv::MakeILarge()` half-extent (`1 << 29`).
pub const SK_LARGE_S32: f32 = (1_i32 << 29) as f32;

/// `SkTPin`: clamps `x` to `[lo, hi]`, returning `lo` when `x` is NaN.
#[inline]
pub fn pin_f32(x: f32, lo: f32, hi: f32) -> f32 {
    let min_xh = if hi < x { hi } else { x };
    if lo < min_xh {
        min_xh
    } else {
        lo
    }
}

/// Exact match for Skia's `sk_float_round(x)` = `(float)floor((double)x + 0.5)`.
#[inline]
pub fn sk_float_round(x: f32) -> f32 {
    ((x as f64) + 0.5_f64).floor() as f32
}

/// Exact match for Skia's `sk_float_saturate2int(x)`.
#[inline]
pub fn sk_float_saturate2int(mut x: f32) -> i32 {
    if x.is_nan() {
        return SK_MAX_S32_FITS_IN_FLOAT as i32;
    }
    x = if x < SK_MAX_S32_FITS_IN_FLOAT {
        x
    } else {
        SK_MAX_S32_FITS_IN_FLOAT
    };
    x = if x > SK_MIN_S32_FITS_IN_FLOAT {
        x
    } else {
        SK_MIN_S32_FITS_IN_FLOAT
    };
    x as i32
}

/// Exact match for Skia's `sk_float_round2int(x)` / `SkScalarRoundToInt(x)`.
#[inline]
pub fn sk_float_round2int(x: f32) -> i32 {
    sk_float_saturate2int(sk_float_round(x))
}

/// Exact match for SkSG `ScaleAlpha(SkAlpha alpha, float opacity)`.
#[inline]
pub fn scale_alpha(alpha: u8, opacity: f32) -> u8 {
    let v = sk_float_round2int((alpha as f32) * opacity);
    v.clamp(0, 255) as u8
}

/// Exact match for `PaintNode::makePaint()` alpha modulation:
/// `SkScalarRoundToInt(paint.getAlpha() * SkTPin<SkScalar>(fOpacity, 0, 1))`.
#[inline]
pub fn scale_paint_alpha(alpha: u8, opacity: f32) -> u8 {
    let pinned = pin_f32(opacity, 0.0, 1.0);
    let v = sk_float_round2int((alpha as f32) * pinned);
    v.clamp(0, 255) as u8
}

/// Exact match for `SkScalarNearlyZero(x)`.
#[inline]
pub fn nearly_zero(x: f32) -> bool {
    x.abs() <= SK_SCALAR_NEARLY_ZERO
}

/// 2D point matching `SkPoint`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn offset(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
    }
}

/// Axis-aligned rectangle matching `SkRect`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const EMPTY: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };

    /// Matches `SkRectPriv::MakeLargeS32()`.
    pub const LARGE_S32: Self = Self {
        left: -SK_LARGE_S32,
        top: -SK_LARGE_S32,
        right: SK_LARGE_S32,
        bottom: SK_LARGE_S32,
    };

    /// Matches `SkRect::MakeLTRB(SK_ScalarMin, SK_ScalarMin, SK_ScalarMax, SK_ScalarMax)`.
    pub const LARGEST: Self = Self {
        left: SK_SCALAR_MIN,
        top: SK_SCALAR_MIN,
        right: SK_SCALAR_MAX,
        bottom: SK_SCALAR_MAX,
    };

    #[inline]
    pub const fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    #[inline]
    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    #[inline]
    pub fn from_wh(w: f32, h: f32) -> Self {
        Self::from_ltrb(0.0, 0.0, w, h)
    }

    /// Matches `SkRect::isEmpty()`: `!(fLeft < fRight && fTop < fBottom)`.
    #[inline]
    pub fn is_empty(&self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    #[inline]
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    /// Matches `SkRect::contains(x, y)`.
    #[inline]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// Matches `SkRect::makeOffset(dx, dy)`.
    #[inline]
    pub fn make_offset(&self, dx: f32, dy: f32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }

    /// Matches `SkRect::join(const SkRect& r)`.
    pub fn join(&mut self, r: Self) {
        if r.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = r;
        } else {
            self.left = self.left.min(r.left);
            self.top = self.top.min(r.top);
            self.right = self.right.max(r.right);
            self.bottom = self.bottom.max(r.bottom);
        }
    }

    /// Matches `SkRect::intersects(const SkRect& r)`.
    #[inline]
    pub fn intersects(&self, r: Self) -> bool {
        let l = if self.left > r.left { self.left } else { r.left };
        let rr = if self.right < r.right {
            self.right
        } else {
            r.right
        };
        let t = if self.top > r.top { self.top } else { r.top };
        let b = if self.bottom < r.bottom {
            self.bottom
        } else {
            r.bottom
        };
        l < rr && t < b
    }

    /// Matches `SkRect::intersect(const SkRect& r)`.
    /// Returns `true` and updates `self` if non-empty intersection exists.
    pub fn intersect(&mut self, r: Self) -> bool {
        let l = if self.left > r.left { self.left } else { r.left };
        let rr = if self.right < r.right {
            self.right
        } else {
            r.right
        };
        let t = if self.top > r.top { self.top } else { r.top };
        let b = if self.bottom < r.bottom {
            self.bottom
        } else {
            r.bottom
        };
        if l < rr && t < b {
            self.left = l;
            self.top = t;
            self.right = rr;
            self.bottom = b;
            true
        } else {
            false
        }
    }

    /// Sorts left/right and top/bottom into canonical min/max bounds.
    #[inline]
    pub fn sort_from_ltrb(l: f32, t: f32, r: f32, b: f32) -> Self {
        let (left, right) = if l <= r { (l, r) } else { (r, l) };
        let (top, bottom) = if t <= b { (t, b) } else { (b, t) };
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// RGBA float color matching `SkColor4f`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color4f {
    /// Matches `SkColor4f::FromColor(SkColor)`.
    #[inline]
    pub fn from_argb(c: u32) -> Self {
        const INV255: f32 = 1.0_f32 / 255.0_f32;
        let a = ((c >> 24) & 0xFF) as f32 * INV255;
        let r = ((c >> 16) & 0xFF) as f32 * INV255;
        let g = ((c >> 8) & 0xFF) as f32 * INV255;
        let b = (c & 0xFF) as f32 * INV255;
        Self { r, g, b, a }
    }
}

/// Extract R, G, B, A channels from packed `SkColor` (0xAARRGGBB).
#[inline]
pub const fn color_r(c: u32) -> u8 {
    ((c >> 16) & 0xFF) as u8
}
#[inline]
pub const fn color_g(c: u32) -> u8 {
    ((c >> 8) & 0xFF) as u8
}
#[inline]
pub const fn color_b(c: u32) -> u8 {
    (c & 0xFF) as u8
}
#[inline]
pub const fn color_a(c: u32) -> u8 {
    ((c >> 24) & 0xFF) as u8
}

/// Row-major 3x3 matrix matching `SkMatrix` memory layout:
/// `[scale_x, skew_x, trans_x, skew_y, scale_y, trans_y, persp_0, persp_1, persp_2]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix3 {
    pub m: [f32; 9],
}

impl Default for Matrix3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix3 {
    pub const IDENTITY: Self = Self {
        m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
    };

    #[inline]
    pub const fn from_array(m: [f32; 9]) -> Self {
        Self { m }
    }

    #[inline]
    pub const fn translate(dx: f32, dy: f32) -> Self {
        Self {
            m: [1.0, 0.0, dx, 0.0, 1.0, dy, 0.0, 0.0, 1.0],
        }
    }

    #[inline]
    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self {
            m: [sx, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 1.0],
        }
    }

    #[inline]
    pub fn has_perspective(&self) -> bool {
        self.m[6] != 0.0 || self.m[7] != 0.0 || self.m[8] != 1.0
    }

    #[inline]
    pub fn is_scale_translate(&self) -> bool {
        !self.has_perspective() && self.m[1] == 0.0 && self.m[3] == 0.0
    }

    /// Concatenates `a * b` (matches `SkMatrix::Concat(a, b)` bit-for-bit via `skia-rs-geometry`).
    pub fn concat(a: Self, b: Self) -> Self {
        let ga = skia_rs_geometry::Matrix {
            mat: a.m,
            type_mask: skia_rs_geometry::matrix::UNKNOWN_MASK,
        };
        let gb = skia_rs_geometry::Matrix {
            mat: b.m,
            type_mask: skia_rs_geometry::matrix::UNKNOWN_MASK,
        };
        let mut out = skia_rs_geometry::Matrix::identity();
        out.set_concat(&ga, &gb);
        Self { m: out.mat }
    }

    /// Pre-concatenates `other`: `self = self * other`.
    #[inline]
    pub fn pre_concat(&mut self, other: Self) {
        *self = Self::concat(*self, other);
    }

    /// Inverts this 3x3 matrix if invertible (matches `SkMatrix::invert` bit-for-bit via `skia-rs-geometry`).
    pub fn invert(&self) -> Option<Self> {
        let gm = skia_rs_geometry::Matrix {
            mat: self.m,
            type_mask: skia_rs_geometry::matrix::UNKNOWN_MASK,
        };
        gm.invert().map(|inv| Self { m: inv.mat })
    }

    /// Maps a point `(x, y)` through this matrix.
    pub fn map_point(&self, p: Point) -> Point {
        if !self.has_perspective() {
            Point::new(
                self.m[0] * p.x + self.m[1] * p.y + self.m[2],
                self.m[3] * p.x + self.m[4] * p.y + self.m[5],
            )
        } else {
            let x = self.m[0] * p.x + self.m[1] * p.y + self.m[2];
            let y = self.m[3] * p.x + self.m[4] * p.y + self.m[5];
            let w = self.m[6] * p.x + self.m[7] * p.y + self.m[8];
            let inv_w = if w != 0.0 { 1.0 / w } else { 0.0 };
            Point::new(x * inv_w, y * inv_w)
        }
    }

    /// Maps a rectangle through this matrix (matches `SkMatrix::mapRect`).
    pub fn map_rect(&self, src: Rect) -> Rect {
        if self.is_scale_translate() {
            let sx = self.m[0];
            let sy = self.m[4];
            let tx = self.m[2];
            let ty = self.m[5];
            return Rect::sort_from_ltrb(
                src.left * sx + tx,
                src.top * sy + ty,
                src.right * sx + tx,
                src.bottom * sy + ty,
            );
        }

        let corners = [
            self.map_point(Point::new(src.left, src.top)),
            self.map_point(Point::new(src.right, src.top)),
            self.map_point(Point::new(src.right, src.bottom)),
            self.map_point(Point::new(src.left, src.bottom)),
        ];
        let mut left = corners[0].x;
        let mut right = corners[0].x;
        let mut top = corners[0].y;
        let mut bottom = corners[0].y;
        for p in &corners[1..] {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Rect::EMPTY;
            }
            if p.x < left {
                left = p.x;
            }
            if p.x > right {
                right = p.x;
            }
            if p.y < top {
                top = p.y;
            }
            if p.y > bottom {
                bottom = p.y;
            }
        }
        Rect::from_ltrb(left, top, right, bottom)
    }

    /// Minimum scale factor matching `SkMatrix::getMinScale()` (returns `-1.0` if perspective).
    pub fn min_scale(&self) -> f32 {
        if self.has_perspective() {
            return -1.0;
        }
        let a = self.m[0] as f64;
        let b = self.m[1] as f64;
        let c = self.m[3] as f64;
        let d = self.m[4] as f64;

        // Singular values of 2x2 upper-left matrix [[a, b], [c, d]].
        let s1 = a * a + b * b + c * c + d * d;
        let det = a * d - b * c;
        let disc = (s1 * s1 - 4.0 * det * det).max(0.0).sqrt();
        let min_sq = ((s1 - disc) * 0.5).max(0.0);
        min_sq.sqrt() as f32
    }
}

/// Column-major 4x4 matrix matching `SkM44` layout (`fMat[16]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix44 {
    pub m: [f32; 16],
}

impl Default for Matrix44 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix44 {
    pub const IDENTITY: Self = Self {
        m: [
            1.0, 0.0, 0.0, 0.0, // col 0
            0.0, 1.0, 0.0, 0.0, // col 1
            0.0, 0.0, 1.0, 0.0, // col 2
            0.0, 0.0, 0.0, 1.0, // col 3
        ],
    };

    #[inline]
    pub const fn from_array(m: [f32; 16]) -> Self {
        Self { m }
    }

    /// Converts row-major `SkMatrix` to column-major `SkM44`:
    /// `[a b c; d e f; g h i]` -> `[a b 0 c; d e 0 f; 0 0 1 0; g h 0 i]`.
    #[inline]
    pub const fn from_matrix3(src: Matrix3) -> Self {
        let [a, b, c, d, e, f, g, h, i] = src.m;
        Self {
            m: [
                a, d, 0.0, g, // col 0
                b, e, 0.0, h, // col 1
                0.0, 0.0, 1.0, 0.0, // col 2
                c, f, 0.0, i, // col 3
            ],
        }
    }

    /// Drops row 2 & col 2 (matches `SkM44::asM33()`).
    #[inline]
    pub const fn as_matrix3(&self) -> Matrix3 {
        Matrix3 {
            m: [
                self.m[0], self.m[4], self.m[12], // row 0
                self.m[1], self.m[5], self.m[13], // row 1
                self.m[3], self.m[7], self.m[15], // row 3
            ],
        }
    }

    /// Column-major 4x4 multiplication `a * b` (matches `SkM44::setConcat(a, b)` bit-for-bit via `skia-rs-geometry`).
    pub fn concat(a: Self, b: Self) -> Self {
        let ga = skia_rs_geometry::M44 { mat: a.m };
        let gb = skia_rs_geometry::M44 { mat: b.m };
        let mut out = skia_rs_geometry::M44::identity();
        out.set_concat(&ga, &gb);
        Self { m: out.mat }
    }

    /// Matches `SkM44::invert(SkM44*)` bit-for-bit via `skia-rs-geometry`.
    pub fn invert(&self) -> Option<Self> {
        let gm = skia_rs_geometry::M44 { mat: self.m };
        gm.invert().map(|inv| Self { m: inv.mat })
    }

    /// Matches `SkM44::map(x, y, 0, 0)` returning `(out.x, out.y)`.
    #[inline]
    pub fn map_xy_zero_zw(&self, x: f32, y: f32) -> Point {
        Point::new(self.m[0] * x + self.m[4] * y, self.m[1] * x + self.m[5] * y)
    }
}
