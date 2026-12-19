#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4A Module **P4.9 (`skia-rs-ganesh-ops-draw`)** covering all 19 active
//! Ganesh Draw Ops & OpsTask C++ source files in `skia_ganesh_private`:
//!
//! - `src/gpu/ganesh/ops/GrOp.cpp`, `GrMeshDrawOp.cpp`, `GrSimpleMeshDrawOpHelper.cpp`,
//!   `GrSimpleMeshDrawOpHelperWithStencil.cpp`, `ClearOp.cpp`, `DrawableOp.cpp` -> [`ops_base`]
//! - `src/gpu/ganesh/ops/QuadPerEdgeAA.cpp` -> [`quad_aa`]
//! - `src/gpu/ganesh/ops/FillRectOp.cpp`, `FillRRectOp.cpp`, `StrokeRectOp.cpp`,
//!   `RegionOp.cpp`, `LatticeOp.cpp` -> [`rect_ops`]
//! - `src/gpu/ganesh/ops/GrOvalOpFactory.cpp` -> [`oval_ops`]
//! - `src/gpu/ganesh/ops/ShadowRRectOp.cpp` -> [`shadow_rrect_op`]
//! - `src/gpu/ganesh/ops/TextureOp.cpp` -> [`texture_op`]
//! - `src/gpu/ganesh/ops/DrawAtlasOp.cpp`, `DrawMeshOp.cpp`, `DashOp.cpp` -> [`mesh_atlas_dash_ops`]
//! - `src/gpu/ganesh/ops/OpsTask.cpp` -> [`ops_task`]

pub mod mesh_atlas_dash_ops;
pub mod ops_base;
pub mod ops_task;
pub mod oval_ops;
pub mod quad_aa;
pub mod rect_ops;
pub mod shadow_rrect_op;
pub mod texture_op;

use skia_rs_color::color::Color4f;
use skia_rs_geometry::{IRect, Matrix, Point, Rect};

/// Matches `SK_ScalarNearlyZero = 1.0f / (1 << 12)`.
pub const SCALAR_NEARLY_ZERO: f32 = 1.0_f32 / 4096.0_f32;

/// Matches `SK_ScalarSqrt2`.
pub const SCALAR_SQRT2: f32 = 1.41421356_f32;

/// Matches `SK_ScalarRoot2Over2`.
pub const SCALAR_ROOT2_OVER_2: f32 = 0.707106781_f32;

/// Matches `SK_ScalarPI`.
pub const SCALAR_PI: f32 = 3.14159265_f32;

/// Matches `GrResourceProvider::NumVertsPerNonAAQuad()` / `NumIndicesPerNonAAQuad()` / `MaxNumNonAAQuads()`.
pub const NUM_VERTS_PER_NON_AA_QUAD: i32 = 4;
pub const NUM_INDICES_PER_NON_AA_QUAD: i32 = 6;
pub const MAX_NUM_NON_AA_QUADS: i32 = 1 << 12; // 4096

/// Matches `GrResourceProvider::NumVertsPerAAQuad()` / `NumIndicesPerAAQuad()` / `MaxNumAAQuads()`.
pub const NUM_VERTS_PER_AA_QUAD: i32 = 8;
pub const NUM_INDICES_PER_AA_QUAD: i32 = 30;
pub const MAX_NUM_AA_QUADS: i32 = 1 << 9; // 512

/// Premultiplied RGBA float color matching Skia's `SkPMColor4f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PMColor4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl PMColor4f {
    pub const WHITE: Self = Self { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const TRANSPARENT: Self = Self { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn from_array(v: [f32; 4]) -> Self {
        Self { r: v[0], g: v[1], b: v[2], a: v[3] }
    }

    #[inline]
    pub const fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    #[inline]
    pub fn scale(self, s: f32) -> Self {
        Self { r: self.r * s, g: self.g * s, b: self.b * s, a: self.a * s }
    }

    /// Matches `SkRGBA4f::fitsInBytes()`.
    #[inline]
    pub fn fits_in_bytes(self) -> bool {
        self.a >= 0.0
            && self.a <= 1.0
            && self.r >= 0.0
            && self.r <= 1.0
            && self.g >= 0.0
            && self.g <= 1.0
            && self.b >= 0.0
            && self.b <= 1.0
    }

    /// Matches `SkRGBA4f::toBytes_RGBA()`.
    #[inline]
    pub fn to_bytes_rgba(self) -> u32 {
        Color4f::new(self.r, self.g, self.b, self.a).to_bytes_rgba()
    }

    #[inline]
    pub fn is_opaque(self) -> bool {
        self.a == 1.0
    }
}

/// Trait abstracting vertex byte emission (implemented by [`VertexBufWriter`] and
/// zero-allocation [`SliceVertexWriter`]).
pub trait VertexSink {
    fn write_f32(&mut self, v: f32);
    fn write_u32(&mut self, v: u32);
    fn write_bytes(&mut self, bytes: &[u8]);

    #[inline]
    fn write_point(&mut self, p: Point) {
        self.write_f32(p.x);
        self.write_f32(p.y);
    }

    #[inline]
    fn write_rect(&mut self, r: Rect) {
        self.write_f32(r.left);
        self.write_f32(r.top);
        self.write_f32(r.right);
        self.write_f32(r.bottom);
    }

    #[inline]
    fn write_f32x2(&mut self, v: [f32; 2]) {
        self.write_f32(v[0]);
        self.write_f32(v[1]);
    }

    #[inline]
    fn write_f32x3(&mut self, v: [f32; 3]) {
        self.write_f32(v[0]);
        self.write_f32(v[1]);
        self.write_f32(v[2]);
    }

    #[inline]
    fn write_f32x4(&mut self, v: [f32; 4]) {
        self.write_f32(v[0]);
        self.write_f32(v[1]);
        self.write_f32(v[2]);
        self.write_f32(v[3]);
    }

    #[inline]
    fn write_color(&mut self, color: PMColor4f, wide: bool) {
        if wide {
            self.write_f32x4(color.to_array());
        } else {
            self.write_u32(color.to_bytes_rgba());
        }
    }
}

/// Safe little-endian byte buffer writer matching `skgpu::VertexWriter`.
#[derive(Debug, Default)]
pub struct VertexBufWriter {
    buf: Vec<u8>,
}

impl VertexBufWriter {
    #[inline]
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    #[inline]
    pub fn with_capacity(bytes: usize) -> Self {
        Self { buf: Vec::with_capacity(bytes) }
    }

    #[inline]
    pub fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_ne_bytes());
    }

    #[inline]
    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_ne_bytes());
    }

    #[inline]
    pub fn write_point(&mut self, p: Point) {
        self.write_f32(p.x);
        self.write_f32(p.y);
    }

    #[inline]
    pub fn write_rect(&mut self, r: Rect) {
        self.write_f32(r.left);
        self.write_f32(r.top);
        self.write_f32(r.right);
        self.write_f32(r.bottom);
    }

    #[inline]
    pub fn write_f32x2(&mut self, v: [f32; 2]) {
        self.write_f32(v[0]);
        self.write_f32(v[1]);
    }

    #[inline]
    pub fn write_f32x3(&mut self, v: [f32; 3]) {
        self.write_f32(v[0]);
        self.write_f32(v[1]);
        self.write_f32(v[2]);
    }

    #[inline]
    pub fn write_f32x4(&mut self, v: [f32; 4]) {
        self.write_f32(v[0]);
        self.write_f32(v[1]);
        self.write_f32(v[2]);
        self.write_f32(v[3]);
    }

    #[inline]
    pub fn write_color(&mut self, color: PMColor4f, wide: bool) {
        if wide {
            self.write_f32x4(color.to_array());
        } else {
            self.write_u32(color.to_bytes_rgba());
        }
    }

    #[inline]
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    #[inline]
    pub fn into_vec(self) -> Vec<u8> {
        self.buf
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
}

impl VertexSink for VertexBufWriter {
    #[inline]
    fn write_f32(&mut self, v: f32) {
        VertexBufWriter::write_f32(self, v);
    }

    #[inline]
    fn write_u32(&mut self, v: u32) {
        VertexBufWriter::write_u32(self, v);
    }

    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        VertexBufWriter::write_bytes(self, bytes);
    }
}

/// Zero-allocation direct-slice vertex writer writing straight into a caller-supplied
/// (e.g., mapped GPU staging) `&mut [u8]` buffer.
pub struct SliceVertexWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> SliceVertexWriter<'a> {
    #[inline]
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline]
    pub fn written(&self) -> usize {
        self.pos
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.buf[..self.pos]
    }
}

impl VertexSink for SliceVertexWriter<'_> {
    #[inline]
    fn write_f32(&mut self, v: f32) {
        let end = self.pos + 4;
        self.buf[self.pos..end].copy_from_slice(&v.to_ne_bytes());
        self.pos = end;
    }

    #[inline]
    fn write_u32(&mut self, v: u32) {
        let end = self.pos + 4;
        self.buf[self.pos..end].copy_from_slice(&v.to_ne_bytes());
        self.pos = end;
    }

    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        let end = self.pos + bytes.len();
        self.buf[self.pos..end].copy_from_slice(bytes);
        self.pos = end;
    }

    #[inline]
    fn write_point(&mut self, p: Point) {
        let end = self.pos + 8;
        let dst = &mut self.buf[self.pos..end];
        dst[0..4].copy_from_slice(&p.x.to_ne_bytes());
        dst[4..8].copy_from_slice(&p.y.to_ne_bytes());
        self.pos = end;
    }

    #[inline]
    fn write_rect(&mut self, r: Rect) {
        let end = self.pos + 16;
        let dst = &mut self.buf[self.pos..end];
        dst[0..4].copy_from_slice(&r.left.to_ne_bytes());
        dst[4..8].copy_from_slice(&r.top.to_ne_bytes());
        dst[8..12].copy_from_slice(&r.right.to_ne_bytes());
        dst[12..16].copy_from_slice(&r.bottom.to_ne_bytes());
        self.pos = end;
    }

    #[inline]
    fn write_f32x2(&mut self, v: [f32; 2]) {
        let end = self.pos + 8;
        let dst = &mut self.buf[self.pos..end];
        dst[0..4].copy_from_slice(&v[0].to_ne_bytes());
        dst[4..8].copy_from_slice(&v[1].to_ne_bytes());
        self.pos = end;
    }

    #[inline]
    fn write_f32x3(&mut self, v: [f32; 3]) {
        let end = self.pos + 12;
        let dst = &mut self.buf[self.pos..end];
        dst[0..4].copy_from_slice(&v[0].to_ne_bytes());
        dst[4..8].copy_from_slice(&v[1].to_ne_bytes());
        dst[8..12].copy_from_slice(&v[2].to_ne_bytes());
        self.pos = end;
    }

    #[inline]
    fn write_f32x4(&mut self, v: [f32; 4]) {
        let end = self.pos + 16;
        let dst = &mut self.buf[self.pos..end];
        dst[0..4].copy_from_slice(&v[0].to_ne_bytes());
        dst[4..8].copy_from_slice(&v[1].to_ne_bytes());
        dst[8..12].copy_from_slice(&v[2].to_ne_bytes());
        dst[12..16].copy_from_slice(&v[3].to_ne_bytes());
        self.pos = end;
    }
}

/// Trait abstracting `u16` index emission (implemented by `Vec<u16>` and
/// zero-allocation [`SliceIndexWriter`]).
pub trait IndexSink {
    fn push_index(&mut self, idx: u16);

    #[inline]
    fn extend_offset(&mut self, src: &[u16], base: u16) {
        for &idx in src {
            self.push_index(idx.wrapping_add(base));
        }
    }
}

impl IndexSink for Vec<u16> {
    #[inline]
    fn push_index(&mut self, idx: u16) {
        self.push(idx);
    }

    #[inline]
    fn extend_offset(&mut self, src: &[u16], base: u16) {
        self.reserve(src.len());
        for &idx in src {
            self.push(idx.wrapping_add(base));
        }
    }
}

/// Zero-allocation direct-slice `u16` index writer writing straight into a caller-supplied
/// (e.g., mapped GPU staging) `&mut [u16]` buffer.
pub struct SliceIndexWriter<'a> {
    buf: &'a mut [u16],
    pos: usize,
}

impl<'a> SliceIndexWriter<'a> {
    #[inline]
    pub fn new(buf: &'a mut [u16]) -> Self {
        Self { buf, pos: 0 }
    }

    #[inline]
    pub fn written(&self) -> usize {
        self.pos
    }

    #[inline]
    pub fn as_slice(&self) -> &[u16] {
        &self.buf[..self.pos]
    }
}

impl IndexSink for SliceIndexWriter<'_> {
    #[inline]
    fn push_index(&mut self, idx: u16) {
        self.buf[self.pos] = idx;
        self.pos += 1;
    }

    #[inline]
    fn extend_offset(&mut self, src: &[u16], base: u16) {
        let end = self.pos + src.len();
        let dst = &mut self.buf[self.pos..end];
        for (d, &s) in dst.iter_mut().zip(src.iter()) {
            *d = s.wrapping_add(base);
        }
        self.pos = end;
    }
}

/// Matches `SkScalarNearlyZero(x, tol)`.
#[inline]
pub fn scalar_nearly_zero(x: f32) -> bool {
    x.abs() <= SCALAR_NEARLY_ZERO
}

/// Matches `SkScalarNearlyEqual(x, y, tol)`.
#[inline]
pub fn scalar_nearly_equal(x: f32, y: f32) -> bool {
    (x - y).abs() <= SCALAR_NEARLY_ZERO
}

/// Matches `SkScalarIsInt(x)`.
#[inline]
pub fn scalar_is_int(x: f32) -> bool {
    x == x.floor()
}

/// Matches `SkScalarFraction(x) = x - trunc(x)`.
#[inline]
pub fn scalar_fraction(x: f32) -> f32 {
    x - x.trunc()
}

/// Matches `SkScalarMod(x, y) = fmodf(x, y)`.
#[inline]
pub fn scalar_mod(x: f32, y: f32) -> f32 {
    x % y
}

/// Matches `sk_float_round(x) = (float)std::floor((double)x + 0.5)`.
#[inline]
pub fn sk_float_round(x: f32) -> f32 {
    ((x as f64) + 0.5_f64).floor() as f32
}

/// Matches `SkScalarRoundToInt(x)`.
#[inline]
pub fn sk_scalar_round_to_int(x: f32) -> i32 {
    let f = sk_float_round(x);
    if f >= (i32::MAX as f32) {
        i32::MAX
    } else if f <= (i32::MIN as f32) {
        i32::MIN
    } else {
        f as i32
    }
}

/// Matches `sk_ieee_float_divide(a, b)`.
#[inline]
pub fn ieee_float_divide(a: f32, b: f32) -> f32 {
    a / b
}

/// Matches `GrRectsOverlap(a, b)` in `src/gpu/ganesh/geometry/GrRect.h`.
#[inline]
pub fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Matches `GrRectsTouchOrOverlap(a, b)` in `src/gpu/ganesh/geometry/GrRect.h`.
#[inline]
pub fn rects_touch_or_overlap(a: Rect, b: Rect) -> bool {
    a.left <= b.right && b.left <= a.right && a.top <= b.bottom && b.top <= a.bottom
}

/// Matches `GrNativeRect::MakeIRectRelativeTo(origin, renderTargetHeight, rect)`.
/// Self-inverse for a fixed `(origin, height)`.
/// `bottom_left` is `true` for `kBottomLeft_GrSurfaceOrigin`.
#[inline]
pub fn native_irect_relative_to(bottom_left: bool, rt_height: i32, rect: IRect) -> IRect {
    if bottom_left {
        IRect::from_ltrb(
            rect.left,
            rt_height - rect.bottom,
            rect.right,
            rt_height - rect.top,
        )
    } else {
        rect
    }
}

/// Matches `SkMatrixPriv::CheapEqual(a, b)` (bitwise equality of the 9 floats).
#[inline]
pub fn matrix_cheap_equal(a: &Matrix, b: &Matrix) -> bool {
    for i in 0..9 {
        if a.mat[i].to_bits() != b.mat[i].to_bits() {
            return false;
        }
    }
    true
}

#[inline]
pub fn matrix_scale_x(m: &Matrix) -> f32 { m.mat[0] }
#[inline]
pub fn matrix_skew_x(m: &Matrix) -> f32 { m.mat[1] }
#[inline]
pub fn matrix_trans_x(m: &Matrix) -> f32 { m.mat[2] }
#[inline]
pub fn matrix_skew_y(m: &Matrix) -> f32 { m.mat[3] }
#[inline]
pub fn matrix_scale_y(m: &Matrix) -> f32 { m.mat[4] }
#[inline]
pub fn matrix_trans_y(m: &Matrix) -> f32 { m.mat[5] }

/// Maps a `Rect` by a non-perspective `Matrix` (or falls back to mapping 4 corners).
#[inline]
pub fn matrix_map_rect(m: &Matrix, r: Rect) -> Rect {
    if let Some((out, _)) = m.map_rect_non_perspective(r) {
        return out;
    }
    let src = [
        Point::new(r.left, r.top),
        Point::new(r.right, r.top),
        Point::new(r.right, r.bottom),
        Point::new(r.left, r.bottom),
    ];
    let mut dst = [Point::ZERO; 4];
    m.map_points(&mut dst, &src);
    Rect::bounds_or_empty(&dst)
}

/// Helper: map a single point by a `Matrix`.
#[inline]
pub fn matrix_map_point(m: &Matrix, p: Point) -> Point {
    let mut dst = [Point::ZERO];
    m.map_points(&mut dst, &[p]);
    dst[0]
}

/// Helper: map a single vector by a `Matrix`.
#[inline]
pub fn matrix_map_vector(m: &Matrix, v: Point) -> Point {
    let mut dst = [Point::ZERO];
    m.map_vectors(&mut dst, &[v]);
    dst[0]
}

/// Helper: `SkMatrix::mapRadius` matching Skia's `SkMatrix::mapRadius`.
#[inline]
pub fn matrix_map_radius(m: &Matrix, radius: f32) -> f32 {
    m.map_radius(radius)
}

/// Helper: `SkPoint::normalize()` matching Skia's `SkPoint::Normalize`.
#[inline]
pub fn point_normalize(p: &mut Point) -> bool {
    let mag = ((p.x as f64) * (p.x as f64) + (p.y as f64) * (p.y as f64)).sqrt();
    if mag > 0.0 && mag.is_finite() {
        let inv = 1.0 / mag;
        p.x = (p.x as f64 * inv) as f32;
        p.y = (p.y as f64 * inv) as f32;
        p.x.is_finite() && p.y.is_finite()
    } else {
        false
    }
}

/// Helper: `SkPoint::length()` matching Skia.
#[inline]
pub fn point_length(p: Point) -> f32 {
    p.mag()
}

/// Helper: `SkPoint::Distance(a, b)`.
#[inline]
pub fn point_distance(a: Point, b: Point) -> f32 {
    point_length(Point::new(a.x - b.x, a.y - b.y))
}

/// Helper: `SkRect::makeOutset(dx, dy)`.
#[inline]
pub fn rect_outset(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect::from_ltrb(r.left - dx, r.top - dy, r.right + dx, r.bottom + dy)
}

/// Helper: `SkRect::makeInset(dx, dy)`.
#[inline]
pub fn rect_inset(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect::from_ltrb(r.left + dx, r.top + dy, r.right - dx, r.bottom - dy)
}

/// Helper: `SkRect::joinPossiblyEmptyRect(other)`.
#[inline]
pub fn rect_join_possibly_empty(a: &mut Rect, b: Rect) {
    a.left = a.left.min(b.left);
    a.top = a.top.min(b.top);
    a.right = a.right.max(b.right);
    a.bottom = a.bottom.max(b.bottom);
}

/// Helper: `SkRectPriv::MakeLargestInverted()`.
#[inline]
pub fn rect_largest_inverted() -> Rect {
    Rect::from_ltrb(f32::MAX, f32::MAX, -f32::MAX, -f32::MAX)
}

/// Helper: `SkRect::isFinite()`.
#[inline]
pub fn rect_is_finite(r: Rect) -> bool {
    r.left.is_finite() && r.top.is_finite() && r.right.is_finite() && r.bottom.is_finite()
}

/// Helper: `SkRect::contains(SkRect)` matching Skia (`!this->isEmpty() && !r.isEmpty() && ...`).
#[inline]
pub fn rect_contains_rect(outer: Rect, inner: Rect) -> bool {
    !outer.is_empty()
        && !inner.is_empty()
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// Helper: `SkIRect::contains(SkIRect)` matching Skia.
#[inline]
pub fn irect_contains_irect(outer: IRect, inner: IRect) -> bool {
    !outer.is_empty()
        && !inner.is_empty()
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// TriStrip corner helper: LT, LB, RT, RB.
#[inline]
pub fn tri_strip_corners(r: Rect) -> [Point; 4] {
    [
        Point::new(r.left, r.top),
        Point::new(r.left, r.bottom),
        Point::new(r.right, r.top),
        Point::new(r.right, r.bottom),
    ]
}

/// TriFan corner helper: LT, LB, RB, RT.
#[inline]
pub fn tri_fan_corners(r: Rect) -> [Point; 4] {
    [
        Point::new(r.left, r.top),
        Point::new(r.left, r.bottom),
        Point::new(r.right, r.bottom),
        Point::new(r.right, r.top),
    ]
}
