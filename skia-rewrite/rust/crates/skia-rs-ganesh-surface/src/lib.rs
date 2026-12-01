#![forbid(unsafe_code)]

//! Safe Rust implementation of Phase 4A.13 (`skia-rs-ganesh-surface`):
//! Ganesh SurfaceContext, SurfaceFillContext, SurfaceDrawContext, ClipStack,
//! GrFixedClip, StencilMaskHelper, GrBlurUtils, Device, Device_drawTexture,
//! GrCanvas, Ganesh Images/Generators, and SkSurface_Ganesh.

pub mod blur_utils;
pub mod clip_stack;
pub mod device;
pub mod images;
pub mod surface;
pub mod surface_context;
pub mod surface_draw_context;

use skia_rs_geometry::{IRect, Rect};

/// Matches `GrClip::kBoundsTolerance`.
pub const BOUNDS_TOLERANCE: f32 = 1e-3;

/// Matches `GrClip::kHalfPixelRoundingTolerance`.
pub const HALF_PIXEL_ROUNDING_TOLERANCE: f32 = 5e-2;

/// Matches `SkBlurEngine::IsEffectivelyIdentity`.
#[inline]
pub fn blur_is_effectively_identity(sigma: f32) -> bool {
    sigma <= 0.03
}

/// Matches `SkShaderBlurAlgorithm::kMaxSamples`.
pub const MAX_BLUR_SAMPLES: i32 = 28;

/// Matches `SkShaderBlurAlgorithm::kMaxLinearSigma`.
pub const MAX_LINEAR_BLUR_SIGMA: f32 = 4.0;

/// Matches `SkShaderBlurAlgorithm::KernelWidth`.
#[inline]
pub const fn blur_kernel_width(radius: i32) -> i32 {
    2 * radius + 1
}

/// Matches `SkShaderBlurAlgorithm::LinearKernelWidth`.
#[inline]
pub const fn blur_linear_kernel_width(radius: i32) -> i32 {
    radius + 1
}

/// Matches `sk_float_floor2int`.
#[inline]
pub fn float_floor2int(x: f32) -> i32 {
    let f = x.floor();
    skia_rs_geometry::float_saturate2int(f)
}

/// Matches `sk_float_ceil2int`.
#[inline]
pub fn float_ceil2int(x: f32) -> i32 {
    let c = x.ceil();
    skia_rs_geometry::float_saturate2int(c)
}

/// Matches `sk_float_round2int` / `SkScalarRoundToInt` (`floor(x + 0.5)`).
#[inline]
pub fn float_round2int(x: f32) -> i32 {
    float_floor2int(x + 0.5)
}

/// Matches `SkScalarRoundToScalar` (`floor(x + 0.5)`).
#[inline]
pub fn scalar_round_to_scalar(x: f32) -> f32 {
    (x + 0.5).floor()
}

/// Matches `SkBlurEngine::SigmaToRadius`.
#[inline]
pub fn blur_sigma_radius(sigma: f32) -> i32 {
    if blur_is_effectively_identity(sigma) {
        0
    } else {
        float_ceil2int(3.0 * sigma)
    }
}

/// Matches `SkScalarToFixed` (`sk_float_saturate2int(x * 65536)`).
#[inline]
pub fn scalar_to_fixed(x: f32) -> i32 {
    skia_rs_geometry::float_saturate2int(x * 65536.0)
}

/// Matches `SkFixedToScalar` (`x * (1.0 / 65536.0)`).
#[inline]
pub fn fixed_to_scalar(x: i32) -> f32 {
    (x as f32) * (1.0 / 65536.0)
}

/// Matches `SkScalarFraction(x)` = `x - trunc(x)`.
#[inline]
pub fn scalar_fraction(x: f32) -> f32 {
    x - x.trunc()
}

/// Matches `GrClip::BoundsType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipBoundsType {
    Exterior = 0,
    Interior = 1,
}

/// Matches `GrClip::GetPixelIBounds`.
#[inline]
pub fn get_pixel_ibounds(bounds: Rect, aa: bool, mode: ClipBoundsType) -> IRect {
    if bounds.is_empty() {
        return IRect::make_empty();
    }
    let round_low = |v: f32| -> i32 {
        let v = v + BOUNDS_TOLERANCE;
        if !aa {
            float_round2int(v - HALF_PIXEL_ROUNDING_TOLERANCE)
        } else {
            float_floor2int(v)
        }
    };
    let round_high = |v: f32| -> i32 {
        let v = v - BOUNDS_TOLERANCE;
        if !aa {
            float_round2int(v + HALF_PIXEL_ROUNDING_TOLERANCE)
        } else {
            float_ceil2int(v)
        }
    };

    match mode {
        ClipBoundsType::Exterior => IRect::make_ltrb(
            round_low(bounds.left),
            round_low(bounds.top),
            round_high(bounds.right),
            round_high(bounds.bottom),
        ),
        ClipBoundsType::Interior => IRect::make_ltrb(
            round_high(bounds.left),
            round_high(bounds.top),
            round_low(bounds.right),
            round_low(bounds.bottom),
        ),
    }
}

/// Matches `GrClip::IsPixelAligned`.
#[inline]
pub fn is_pixel_aligned(rect: Rect) -> bool {
    (scalar_round_to_scalar(rect.left) - rect.left).abs() <= BOUNDS_TOLERANCE
        && (scalar_round_to_scalar(rect.top) - rect.top).abs() <= BOUNDS_TOLERANCE
        && (scalar_round_to_scalar(rect.right) - rect.right).abs() <= BOUNDS_TOLERANCE
        && (scalar_round_to_scalar(rect.bottom) - rect.bottom).abs() <= BOUNDS_TOLERANCE
}

/// Matches `SkIRect::contains(const SkIRect&)`.
#[inline]
pub fn irect_contains(outer: IRect, inner: IRect) -> bool {
    !inner.is_empty()
        && !outer.is_empty()
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// Matches `GrClip::IsInsideClip`.
#[inline]
pub fn is_inside_clip(inner_clip_bounds: IRect, draw_bounds: Rect, aa: bool) -> bool {
    irect_contains(
        inner_clip_bounds,
        get_pixel_ibounds(draw_bounds, aa, ClipBoundsType::Exterior),
    )
}

/// Matches `GrClip::IsOutsideClip`.
#[inline]
pub fn is_outside_clip(outer_clip_bounds: IRect, draw_bounds: Rect, aa: bool) -> bool {
    !IRect::intersects(
        outer_clip_bounds,
        get_pixel_ibounds(draw_bounds, aa, ClipBoundsType::Exterior),
    )
}

/// Matches `SkIRect::makeOutset(dx, dy)` (saturating arithmetic matching Skia).
#[inline]
pub fn irect_make_outset(r: IRect, dx: i32, dy: i32) -> IRect {
    IRect::make_ltrb(
        r.left.saturating_sub(dx),
        r.top.saturating_sub(dy),
        r.right.saturating_add(dx),
        r.bottom.saturating_add(dy),
    )
}

/// Matches `SkRect::makeOutset(dx, dy)`.
#[inline]
pub fn rect_make_outset(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect {
        left: r.left - dx,
        top: r.top - dy,
        right: r.right + dx,
        bottom: r.bottom + dy,
    }
}

/// Matches `SkMipmap::ComputeLevelCount(SkISize)` (number of extra mip levels beyond base).
#[inline]
pub fn compute_mipmap_level_count(w: i32, h: i32) -> i32 {
    if w <= 0 || h <= 0 {
        return 0;
    }
    let max_dim = w.max(h) as u32;
    (31 - max_dim.leading_zeros()) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pixel_ibounds_and_alignment() {
        let r = Rect {
            left: 10.0005,
            top: 20.0,
            right: 50.0,
            bottom: 60.0 - 0.0004,
        };
        assert!(is_pixel_aligned(r));
        assert_eq!(
            get_pixel_ibounds(r, true, ClipBoundsType::Exterior),
            IRect::make_ltrb(10, 20, 50, 60)
        );
        assert_eq!(
            get_pixel_ibounds(r, true, ClipBoundsType::Interior),
            IRect::make_ltrb(10, 20, 50, 60)
        );

        let r2 = Rect {
            left: 10.2,
            top: 20.8,
            right: 50.6,
            bottom: 60.3,
        };
        assert!(!is_pixel_aligned(r2));
        assert_eq!(
            get_pixel_ibounds(r2, true, ClipBoundsType::Exterior),
            IRect::make_ltrb(10, 20, 51, 61)
        );
        assert_eq!(
            get_pixel_ibounds(r2, true, ClipBoundsType::Interior),
            IRect::make_ltrb(11, 21, 50, 60)
        );
        // Non-AA snapping around half-pixel
        assert_eq!(
            get_pixel_ibounds(r2, false, ClipBoundsType::Exterior),
            IRect::make_ltrb(10, 21, 51, 60)
        );
    }

    #[test]
    fn test_blur_helpers_and_mipmap_count() {
        assert!(blur_is_effectively_identity(0.03));
        assert!(!blur_is_effectively_identity(0.031));
        assert_eq!(blur_sigma_radius(0.02), 0);
        assert_eq!(blur_sigma_radius(1.0), 3);
        assert_eq!(blur_sigma_radius(4.0), 12);
        assert_eq!(blur_kernel_width(3), 7);
        assert_eq!(blur_linear_kernel_width(12), 13);
        assert_eq!(compute_mipmap_level_count(1, 1), 0);
        assert_eq!(compute_mipmap_level_count(2, 1), 1);
        assert_eq!(compute_mipmap_level_count(256, 128), 8);
    }
}
