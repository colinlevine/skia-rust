//! Safe Rust port of `src/gpu/SkBackingFit.cpp` and `src/gpu/SkBackingFit.h`.

use skia_rs_geometry::ISize;

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BackingFit {
    Approx = 0,
    Exact = 1,
}

pub const INSET_EPSILON: f32 = 1.0_f32 / 512.0_f32;
pub const LINEAR_INSET: f32 = 0.5_f32 + INSET_EPSILON;

#[inline]
const fn adjust_approx_dim(mut value: i32) -> i32 {
    const MIN_APPROX_SIZE: i32 = 16;
    const MAGIC_TOL: i32 = 1024;

    if value < MIN_APPROX_SIZE {
        value = MIN_APPROX_SIZE;
    }

    let u = value as u32;
    if u.is_power_of_two() {
        return value;
    }

    let ceil_pow2 = 1i32 << (32 - (u - 1).leading_zeros());
    if value <= MAGIC_TOL {
        return ceil_pow2;
    }

    let floor_pow2 = ceil_pow2 >> 1;
    let mid = floor_pow2 + (floor_pow2 >> 1);
    if value <= mid {
        mid
    } else {
        ceil_pow2
    }
}

/// Exact port of `skgpu::GetApproxSize(SkISize)`.
#[inline]
pub const fn get_approx_size(size: ISize) -> ISize {
    ISize {
        width: adjust_approx_dim(size.width),
        height: adjust_approx_dim(size.height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approx_size_buckets() {
        let sz = |width, height| ISize { width, height };
        assert_eq!(get_approx_size(sz(1, 15)), sz(16, 16));
        assert_eq!(get_approx_size(sz(16, 17)), sz(16, 32));
        assert_eq!(get_approx_size(sz(500, 1024)), sz(512, 1024));
        assert_eq!(get_approx_size(sz(1025, 1536)), sz(1536, 1536));
        assert_eq!(get_approx_size(sz(1537, 2048)), sz(2048, 2048));
        assert_eq!(get_approx_size(sz(-5, 0)), sz(16, 16));
    }
}
