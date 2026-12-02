#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.24 (`skia-rs-graphite-device`), covering 23 Graphite
//! device, context, recorder, clip stack, atlas, text, surface, and image C++ source files under
//! `src/gpu/graphite/`:
//!
//! - `Context.cpp`, `Recorder.cpp`, `Recording.cpp` -> [`context_recorder`]
//! - `ContextUtils.cpp` -> [`context_utils`]
//! - `Device.cpp` -> [`device`]
//! - `ClipStack.cpp`, `ClipAtlasManager.cpp` -> [`clip_stack`]
//! - `AtlasProvider.cpp`, `DrawAtlas.cpp`, `PathAtlas.cpp`, `RasterPathAtlas.cpp`,
//!   `RasterPathUtils.cpp`, `ComputePathAtlas.cpp` -> [`atlas`]
//! - `text/GlyphData.cpp`, `text/TextAtlasManager.cpp`, `text/TextStrike.cpp` -> [`text_atlas`]
//! - `Surface_Graphite.cpp`, `Image_Base_Graphite.cpp`, `Image_Graphite.cpp`,
//!   `Image_YUVA_Graphite.cpp`, `ImageFactories.cpp`, `SpecialImage_Graphite.cpp`,
//!   `TextureUtils.cpp` -> [`surface_image`]

pub mod atlas;
pub mod clip_stack;
pub mod context_recorder;
pub mod context_utils;
pub mod device;
pub mod surface_image;
pub mod text_atlas;

/// Matches `SkPrevPow2(value)` for `u32` (returns largest power of two <= `value`, or 0 for 0).
#[inline]
pub const fn prev_pow2_u32(value: u32) -> u32 {
    if value == 0 {
        0
    } else {
        1u32 << (31 - value.leading_zeros())
    }
}

/// Matches `SkPrevLog2(value)` for `usize` (`value > 0`).
#[inline]
pub const fn prev_log2_usize(value: usize) -> i32 {
    debug_assert!(value > 0);
    (usize::BITS - 1 - value.leading_zeros()) as i32
}

/// Matches `SkMipmap::ComputeLevelCount(w, h)` (number of extra mip levels beyond base level 0).
#[inline]
pub const fn compute_mipmap_level_count(base_width: i32, base_height: i32) -> i32 {
    if base_width < 1 || base_height < 1 {
        return 0;
    }
    let max_dim = if base_width > base_height {
        base_width
    } else {
        base_height
    } as u32;
    (31 - max_dim.leading_zeros()) as i32
}

/// Matches `sk_float_floor2int(x)` with saturation to `[i32::MIN, i32::MAX]`.
#[inline]
pub fn float_floor2int(x: f32) -> i32 {
    let f = x.floor();
    if !f.is_finite() {
        return if f.is_sign_negative() { i32::MIN } else { i32::MAX };
    }
    if f >= 2147483648.0f32 {
        i32::MAX
    } else if f <= -2147483648.0f32 {
        i32::MIN
    } else {
        f as i32
    }
}

/// Matches `SkScalarFraction(x)` = `x - trunc(x)`.
#[inline]
pub fn scalar_fraction(x: f32) -> f32 {
    x - x.trunc()
}

/// Matches `SkScalarToFixed(x)` = `sk_float_saturate2int(floor(x * 65536.0))` (C++ `SkFloatToFixed`).
#[inline]
pub fn scalar_to_fixed(x: f32) -> i32 {
    let scaled = x * 65536.0f32;
    if !scaled.is_finite() {
        return if scaled.is_sign_negative() {
            i32::MIN
        } else {
            i32::MAX
        };
    }
    if scaled >= 2147483648.0f32 {
        i32::MAX
    } else if scaled <= -2147483648.0f32 {
        i32::MIN
    } else {
        scaled as i32
    }
}

/// Matches `SkFloat2Bits(x)` (`f32::to_bits`).
#[inline]
pub const fn float_to_bits(x: f32) -> u32 {
    x.to_bits()
}

/// Helper: constructs `IPoint { x, y }`.
#[inline]
pub const fn ipoint(x: i32, y: i32) -> skia_rs_geometry::IPoint {
    skia_rs_geometry::IPoint { x, y }
}

/// Helper: constructs `ISize { width, height }`.
#[inline]
pub const fn isize_new(width: i32, height: i32) -> skia_rs_geometry::ISize {
    skia_rs_geometry::ISize { width, height }
}

/// Helper: constructs `IRect` from `(x, y, w, h)`.
#[inline]
pub const fn irect_xywh(x: i32, y: i32, w: i32, h: i32) -> skia_rs_geometry::IRect {
    skia_rs_geometry::IRect::from_ltrb(x, y, x + w, y + h)
}

/// Helper: `SkIRect::contains(const SkIRect& r)` exact semantics.
#[inline]
pub const fn irect_contains(outer: skia_rs_geometry::IRect, inner: skia_rs_geometry::IRect) -> bool {
    outer.left < outer.right
        && outer.top < outer.bottom
        && inner.left < inner.right
        && inner.top < inner.bottom
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// Helper: `GraphiteRect::size()`.
#[inline]
pub fn grect_size(r: skia_rs_graphite_geom::rect::GraphiteRect) -> [f32; 2] {
    [-(r.vals[0] + r.vals[2]), -(r.vals[1] + r.vals[3])]
}

/// Helper: `GraphiteRect::area()`.
#[inline]
pub fn grect_area(r: skia_rs_graphite_geom::rect::GraphiteRect) -> f32 {
    let sz = grect_size(r);
    sz[0] * sz[1]
}

/// Helper: `GraphiteRect::makeRoundOut()` (floor on `vals` since RB are stored negated).
#[inline]
pub fn grect_round_out(
    r: skia_rs_graphite_geom::rect::GraphiteRect,
) -> skia_rs_graphite_geom::rect::GraphiteRect {
    skia_rs_graphite_geom::rect::GraphiteRect {
        vals: [
            r.vals[0].floor(),
            r.vals[1].floor(),
            r.vals[2].floor(),
            r.vals[3].floor(),
        ],
    }
}

/// Helper: `GraphiteRect::makeRound()` (matches `SkRect::round` / `floor(x + 0.5)` on LTRB).
#[inline]
pub fn grect_round(
    r: skia_rs_graphite_geom::rect::GraphiteRect,
) -> skia_rs_graphite_geom::rect::GraphiteRect {
    let l = (r.left() + 0.5).floor();
    let t = (r.top() + 0.5).floor();
    let ri = (r.right() + 0.5).floor();
    let b = (r.bot() + 0.5).floor();
    skia_rs_graphite_geom::rect::GraphiteRect::new(l, t, ri, b)
}

/// Helper: `GraphiteRect::asSkIRect()`.
#[inline]
pub fn grect_as_irect(r: skia_rs_graphite_geom::rect::GraphiteRect) -> skia_rs_geometry::IRect {
    skia_rs_geometry::IRect::from_ltrb(
        r.left() as i32,
        r.top() as i32,
        r.right() as i32,
        r.bot() as i32,
    )
}

