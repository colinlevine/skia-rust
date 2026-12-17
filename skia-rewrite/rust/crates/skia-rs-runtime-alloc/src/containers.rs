//! Pure-Rust container capacity growth and sizing logic.
//!
//! Ports `src/core/SkContainers.cpp` (`SkContainerAllocator`, `sk_allocate_canfail`,
//! `sk_allocate_throw`).

use crate::malloc::malloc_good_size;

/// Capacity rounding granularity (`SkContainerAllocator::kCapacityMultiple`).
pub const CAPACITY_MULTIPLE: i64 = 8;

/// Mirrors `SkContainerAllocator` capacity calculation logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContainerAllocator {
    pub size_of_t: usize,
    pub max_capacity: i64,
}

impl ContainerAllocator {
    #[inline]
    pub const fn new(size_of_t: usize, max_capacity: i64) -> Self {
        Self {
            size_of_t,
            max_capacity,
        }
    }

    /// Rounds `capacity` up to the next multiple of `CAPACITY_MULTIPLE` (8) and clamps to
    /// `self.max_capacity`.
    ///
    /// Mirrors `SkContainerAllocator::roundUpCapacity(int64_t capacity) const`.
    #[inline]
    pub fn round_up_capacity(&self, capacity: i64) -> usize {
        debug_assert!(capacity >= 0);
        let cap = if capacity < 0 { 0 } else { capacity };

        // If rounding will not go above max_capacity, return rounded capacity.
        // Note: max_capacity.saturating_sub(CAPACITY_MULTIPLE) matches `fMaxCapacity - 8`.
        if cap < self.max_capacity - CAPACITY_MULTIPLE {
            let aligned = (cap + (CAPACITY_MULTIPLE - 1)) & !(CAPACITY_MULTIPLE - 1);
            aligned as usize
        } else {
            self.max_capacity.max(0) as usize
        }
    }

    /// Grows `capacity` by `growth_factor` in 64-bit integer arithmetic and rounds up via
    /// `round_up_capacity`.
    ///
    /// Mirrors `SkContainerAllocator::growthFactorCapacity(int capacity, double growthFactor) const`.
    #[inline]
    pub fn growth_factor_capacity(&self, capacity: i32, growth_factor: f64) -> usize {
        debug_assert!(capacity >= 0);
        debug_assert!(growth_factor >= 1.0);
        let capacity_growth = (f64::from(capacity) * growth_factor) as i64;
        self.round_up_capacity(capacity_growth)
    }

    /// Computes the byte count to request from `sk_allocate_throw` for `allocate(capacity, growthFactor)`.
    ///
    /// Returns `None` if `capacity > self.max_capacity` (caller must abort via `SkASSERT_RELEASE`),
    /// or `Some(byte_size)` where `0` means return an empty span without allocating.
    #[inline]
    pub fn plan_allocate_bytes(&self, capacity: i32, growth_factor: f64) -> Option<usize> {
        if capacity < 0 || i64::from(capacity) > self.max_capacity {
            return None;
        }
        let final_cap: usize = if growth_factor > 1.0 && capacity > 0 {
            self.growth_factor_capacity(capacity, growth_factor)
        } else {
            capacity as usize
        };
        final_cap.checked_mul(self.size_of_t)
    }
}

/// Computes the adjusted allocation size for `sk_allocate_canfail` / `sk_allocate_throw`.
///
/// Returns `0` if `size == 0` (empty span), otherwise `malloc_good_size(size, min_align)`.
#[inline]
pub const fn allocate_adjusted_size(size: usize, min_align: usize) -> usize {
    if size == 0 {
        0
    } else {
        malloc_good_size(size, min_align)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn max_capacity(size_of_t: usize) -> i64 {
        (usize::MAX / size_of_t).min(i32::MAX as usize) as i64
    }

    #[test]
    fn skia_containers_test_round_up_and_growth() {
        // Mirrors tests/SkContainersTest.cpp exactly
        for i in 1..33usize {
            let max_cap = max_capacity(i);
            let a = ContainerAllocator::new(i, max_cap);

            assert_eq!(a.round_up_capacity(1), CAPACITY_MULTIPLE as usize);
            assert_eq!(a.round_up_capacity(i64::from(i32::MAX)), max_cap as usize);
            assert_eq!(a.round_up_capacity(max_cap), max_cap as usize);

            assert_eq!(a.growth_factor_capacity(1, 1.5), CAPACITY_MULTIPLE as usize);
            assert_eq!(a.growth_factor_capacity(i32::MAX, 1.5), max_cap as usize);
            assert_eq!(
                a.growth_factor_capacity(max_cap as i32, 1.5),
                max_cap as usize
            );
        }
    }

    #[test]
    fn round_up_boundaries() {
        let a = ContainerAllocator::new(4, 100);
        assert_eq!(a.round_up_capacity(0), 0);
        assert_eq!(a.round_up_capacity(1), 8);
        assert_eq!(a.round_up_capacity(8), 8);
        assert_eq!(a.round_up_capacity(9), 16);
        assert_eq!(a.round_up_capacity(91), 96); // 91 < 100 - 8 (92) -> aligned to 96
        assert_eq!(a.round_up_capacity(92), 100); // 92 !< 92 -> pinned to max_capacity (100)
        assert_eq!(a.round_up_capacity(99), 100);
        assert_eq!(a.round_up_capacity(100), 100);
        assert_eq!(a.round_up_capacity(1000), 100);
    }

    #[test]
    fn plan_allocate_bytes_behavior() {
        let a = ContainerAllocator::new(16, 1000);
        assert_eq!(a.plan_allocate_bytes(0, 1.0), Some(0));
        assert_eq!(a.plan_allocate_bytes(0, 1.5), Some(0));
        assert_eq!(a.plan_allocate_bytes(5, 1.0), Some(80));
        assert_eq!(a.plan_allocate_bytes(5, 1.5), Some(8 * 16)); // floor(7.5)=7 -> round up to 8
        assert_eq!(a.plan_allocate_bytes(10, 1.5), Some(16 * 16)); // floor(15)=15 -> round up to 16
        assert_eq!(a.plan_allocate_bytes(1000, 1.0), Some(16000));
        assert_eq!(a.plan_allocate_bytes(1001, 1.0), None);
        assert_eq!(a.plan_allocate_bytes(-1, 1.0), None);
    }

    #[test]
    fn allocate_adjusted_size_zero_and_nonzero() {
        assert_eq!(allocate_adjusted_size(0, 16), 0);
        assert_eq!(allocate_adjusted_size(1, 16), 16);
        assert_eq!(allocate_adjusted_size(32769, 16), 36864);
    }
}
