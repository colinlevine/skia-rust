#![forbid(unsafe_code)]

//! Safe Rust port of Phase 4B Module P4.18 (`skia-rs-graphite-geom`), covering all 11 C++ source
//! files across `src/gpu/graphite/{geom,layout,buffer}/`:
//!
//! - `src/gpu/graphite/geom/AnalyticBlurMask.cpp` -> [`analytic_blur_mask`]
//! - `src/gpu/graphite/geom/AnalyticRRectBlurMask.cpp` -> [`analytic_rrect_blur_mask`]
//! - `src/gpu/graphite/geom/IntersectionTree.cpp` -> [`intersection_tree`]
//! - `src/gpu/graphite/geom/Shape.cpp` -> [`shape`]
//! - `src/gpu/graphite/geom/Transform.cpp` -> [`transform`]
//! - `src/gpu/graphite/layout/StorageContext.cpp` -> [`storage_context`]
//! - `src/gpu/graphite/layout/UniformManager.cpp` -> [`uniform_layout`]
//! - `src/gpu/graphite/buffer/Buffer.cpp`,
//!   `src/gpu/graphite/buffer/BufferManager.cpp`,
//!   `src/gpu/graphite/buffer/ClientMappedBufferManager.cpp`,
//!   `src/gpu/graphite/buffer/UploadBufferManager.cpp` -> [`buffer`]

pub mod analytic_blur_mask;
pub mod analytic_rrect_blur_mask;
pub mod buffer;
pub mod intersection_tree;
pub mod rect;
pub mod shape;
pub mod storage_context;
pub mod transform;
pub mod uniform_layout;

/// Matches `SkNextPow2(value)` for positive 32-bit integers (`value >= 1`).
#[inline]
pub const fn next_pow2_i32(value: i32) -> i32 {
    debug_assert!(value > 0);
    let v = (value - 1) as u32;
    1i32 << (32 - v.leading_zeros())
}

/// Matches `SkIsPow2(value)` for unsigned integers.
#[inline]
pub const fn is_pow2_u32(value: u32) -> bool {
    value > 0 && (value & (value - 1)) == 0
}

/// Matches `SkIsPow2(value)` for signed integers.
#[inline]
pub const fn is_pow2_i32(value: i32) -> bool {
    value > 0 && (value & (value - 1)) == 0
}

/// Matches `SkAlignTo(x, align)` where `align` is a power of two.
#[inline]
pub const fn align_to_i32(x: i32, align: i32) -> i32 {
    debug_assert!(is_pow2_i32(align));
    (x + align - 1) & !(align - 1)
}

/// Matches `SkAlignTo(x, align)` for `u32` where `align` is a power of two.
#[inline]
pub const fn align_to_u32(x: u32, align: u32) -> u32 {
    debug_assert!(is_pow2_u32(align));
    (x + align - 1) & !(align - 1)
}

/// Matches `SkAlignTo(x, align)` for `usize` where `align` is a power of two.
#[inline]
pub const fn align_to_usize(x: usize, align: usize) -> usize {
    debug_assert!(align > 0 && (align & (align - 1)) == 0);
    (x + align - 1) & !(align - 1)
}

/// Matches `SkAlign4(x)` for `i32`.
#[inline]
pub const fn align4_i32(x: i32) -> i32 {
    (x + 3) & !3
}

/// Matches `SkAlign4(x)` for `usize`.
#[inline]
pub const fn align4_usize(x: usize) -> usize {
    (x + 3) & !3
}

/// Matches `SkAlignNonPow2(x, alignment)` for `u32`: `((x + alignment - 1) / alignment) * alignment`.
#[inline]
pub const fn align_non_pow2_u32(x: u32, alignment: u32) -> u32 {
    debug_assert!(alignment > 0);
    let rem = x % alignment;
    if rem == 0 {
        x
    } else {
        x + (alignment - rem)
    }
}

/// Matches `SkAlignNonPow2(x, alignment)` for `usize`.
#[inline]
pub const fn align_non_pow2_usize(x: usize, alignment: usize) -> usize {
    debug_assert!(alignment > 0);
    let rem = x % alignment;
    if rem == 0 {
        x
    } else {
        x + (alignment - rem)
    }
}

/// Matches C++ `skvx::min(a, b)` = `(a < b) ? a : b`.
#[inline]
pub(crate) fn skvx_min(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// Matches C++ `skvx::max(a, b)` = `(b < a) ? a : b`.
#[inline]
pub(crate) fn skvx_max(a: f32, b: f32) -> f32 {
    if b < a { a } else { b }
}

/// Matches C++ `sk_ieee_float_divide(numer, denom)`.
#[inline]
pub(crate) fn ieee_float_divide(numer: f32, denom: f32) -> f32 {
    numer / denom
}
