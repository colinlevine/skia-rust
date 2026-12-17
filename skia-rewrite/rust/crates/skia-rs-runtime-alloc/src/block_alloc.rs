//! Pure-Rust block layout, headroom, growth-policy, and pointer-ownership math
//! for `SkBlockAllocator`.
//!
//! Ports `src/core/SkBlockAllocator.cpp` and layout helpers from `src/core/SkBlockAllocator.h`.

/// Largest single allocation size permitted by `SkBlockAllocator` (512 MiB).
pub const BLOCK_MAX_ALLOCATION_SIZE: i32 = 1 << 29;

/// Max positive value stored in the 23-bit `fN0` / `fN1` growth state fields.
pub const BLOCK_MAX_N: i32 = (1 << 23) - 1;

/// Mirrors `SkBlockAllocator::GrowthPolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum BlockGrowthPolicy {
    Fixed = 0,
    Linear = 1,
    Fibonacci = 2,
    Exponential = 3,
}

impl BlockGrowthPolicy {
    #[inline]
    pub const fn from_raw(raw: u32) -> Self {
        match raw {
            0 => Self::Fixed,
            1 => Self::Linear,
            2 => Self::Fibonacci,
            _ => Self::Exponential,
        }
    }
}

/// Growth sequence state (`fGrowthPolicy`, `fN0`, `fN1`) of `SkBlockAllocator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockGrowthState {
    pub policy: BlockGrowthPolicy,
    pub n0: u32,
    pub n1: u32,
}

impl BlockGrowthState {
    /// Returns the initial growth state for `policy` (used by ctor and `reset()`).
    #[inline]
    pub const fn initial(policy: BlockGrowthPolicy) -> Self {
        let n0 = match policy {
            BlockGrowthPolicy::Linear | BlockGrowthPolicy::Exponential => 1,
            BlockGrowthPolicy::Fixed | BlockGrowthPolicy::Fibonacci => 0,
        };
        Self { policy, n0, n1: 1 }
    }

    /// Resets `n0` and `n1` back to their initial values for `self.policy`.
    #[inline]
    pub fn reset(&mut self) {
        *self = Self::initial(self.policy);
    }

    /// Advances the growth policy (when `min_size < max_size`) and computes the next block
    /// allocation size.
    ///
    /// Mirrors lines 208-255 of `src/core/SkBlockAllocator.cpp` bit-for-bit.
    pub fn advance_and_compute_size(
        &mut self,
        block_increment: u16,
        address_align: i32,
        min_size: i32,
        max_size: i32,
    ) -> i32 {
        if min_size < max_size {
            let n0 = self.n0 as i32;
            let n1 = self.n1 as i32;
            let next_n1 = n0 + n1;
            let next_n0 = match self.policy {
                BlockGrowthPolicy::Fixed | BlockGrowthPolicy::Linear => n0,
                BlockGrowthPolicy::Fibonacci => n1,
                BlockGrowthPolicy::Exponential => next_n1,
            };
            self.n0 = next_n0.min(BLOCK_MAX_N) as u32;
            self.n1 = next_n1.min(BLOCK_MAX_N) as u32;

            let size_increment = (block_increment as i32).saturating_mul(address_align);
            if size_increment <= 0 || max_size / size_increment < next_n1 {
                max_size
            } else {
                let desired = min_size.max(size_increment * next_n1);
                block_align_alloc_size(desired, address_align).min(max_size)
            }
        } else {
            block_align_alloc_size(min_size, address_align)
        }
    }

    /// Undoes one step of growth policy progression (called by `releaseBlock`).
    ///
    /// Mirrors lines 133-151 of `src/core/SkBlockAllocator.cpp` bit-for-bit.
    pub fn undo_growth(&mut self) {
        if self.n0 > 0 && (self.n1 > 1 || self.policy == BlockGrowthPolicy::Fibonacci) {
            match self.policy {
                BlockGrowthPolicy::Fixed => {}
                BlockGrowthPolicy::Linear => {
                    self.n1 -= self.n0;
                }
                BlockGrowthPolicy::Fibonacci => {
                    let temp = self.n1 - self.n0;
                    self.n1 -= temp;
                    self.n0 = temp;
                }
                BlockGrowthPolicy::Exponential => {
                    self.n1 >>= 1;
                    self.n0 = self.n1;
                }
            }
        }
    }
}

/// Encodes `block_increment_bytes` into the 16-bit `fBlockIncrement` field.
///
/// Mirrors `SkBlockAllocator` ctor:
/// `std::min(SkAlignTo(blockIncrementBytes, kAddressAlign) / kAddressAlign, UINT16_MAX)`.
#[inline]
pub const fn block_encode_increment(block_increment_bytes: usize, address_align: usize) -> u16 {
    if address_align == 0 || !address_align.is_power_of_two() {
        return 1;
    }
    let mask = address_align - 1;
    let units = if block_increment_bytes > usize::MAX - mask {
        usize::MAX / address_align
    } else {
        ((block_increment_bytes + mask) & !mask) / address_align
    };
    if units > u16::MAX as usize {
        u16::MAX
    } else {
        units as u16
    }
}

/// Rounds `size` to a JEMalloc-friendly boundary: 4 KiB if `size > 32 KiB`, else `address_align`.
#[inline]
pub const fn block_align_alloc_size(size: i32, address_align: i32) -> i32 {
    let mask = if size > (1 << 15) {
        (1 << 12) - 1
    } else {
        address_align - 1
    };
    (size + mask) & !mask
}

/// Returns `true` if `ptr_addr` lies within `[block_addr + data_start, block_addr + block_size)`.
#[inline]
pub const fn block_contains_ptr(
    block_addr: usize,
    data_start: i32,
    block_size: i32,
    ptr_addr: usize,
) -> bool {
    if data_start < 0 || block_size < data_start {
        return false;
    }
    let lower = block_addr.wrapping_add(data_start as usize);
    let upper = block_addr.wrapping_add(block_size as usize);
    lower <= ptr_addr && ptr_addr < upper
}

/// Computes `SkBlockAllocator::BlockOverhead<Align, Padding>()`.
#[inline]
pub const fn block_overhead(data_start: usize, align: usize, padding: usize) -> usize {
    let mask = align - 1;
    (data_start + padding + mask) & !mask
}

/// Computes `SkBlockAllocator::Block::alignedOffset<Align, Padding>(offset)`.
#[inline]
pub const fn block_aligned_offset(
    block_addr: usize,
    offset: i32,
    align: usize,
    padding: usize,
    address_align: usize,
) -> i32 {
    let mask = align - 1;
    if align <= address_align {
        (((offset as usize) + padding + mask) & !mask) as i32
    } else {
        let aligned_ptr = (block_addr + (offset as usize) + padding + mask) & !mask;
        (aligned_ptr - block_addr) as i32
    }
}

/// Computes the new cursor for `SkBlockAllocator::Block::resize(start, end, delta_bytes)`.
///
/// Returns `Some(next_cursor)` if the resize succeeds, or `None` if it cannot be satisfied.
#[inline]
pub const fn block_resize_cursor(
    cursor: i32,
    start: i32,
    end: i32,
    block_size: i32,
    delta_bytes: i32,
) -> Option<i32> {
    if delta_bytes > BLOCK_MAX_ALLOCATION_SIZE || delta_bytes < -BLOCK_MAX_ALLOCATION_SIZE {
        return None;
    }
    if cursor == end {
        let next_cursor = end + delta_bytes;
        if next_cursor <= block_size && next_cursor >= start {
            return Some(next_cursor);
        }
    }
    None
}

/// Computes the new cursor for `SkBlockAllocator::Block::release(start, end)`.
///
/// Returns `Some(start)` if `cursor == end`, else `None`.
#[inline]
pub const fn block_release_cursor(cursor: i32, start: i32, end: i32) -> Option<i32> {
    if cursor == end {
        Some(start)
    } else {
        None
    }
}

/// Computes `totalUsableSpace` given `scratch_block_size`, `data_start`, and active `block_sizes`.
pub fn block_total_usable_space(
    scratch_block_size: usize,
    data_start: usize,
    block_sizes: &[i32],
) -> usize {
    let mut size = scratch_block_size;
    if size > 0 {
        size -= data_start;
    }
    for &b_size in block_sizes {
        size += (b_size as usize) - data_start;
    }
    size
}

/// Computes `totalSpaceInUse` given `data_start` and active `block_cursors`.
pub fn block_total_space_in_use(data_start: usize, block_cursors: &[i32]) -> usize {
    let mut size = 0usize;
    for &cursor in block_cursors {
        size += (cursor as usize) - data_start;
    }
    size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_increment_clamping_and_alignment() {
        assert_eq!(block_encode_increment(1, 16), 1);
        assert_eq!(block_encode_increment(16, 16), 1);
        assert_eq!(block_encode_increment(17, 16), 2);
        assert_eq!(block_encode_increment(128, 16), 8);
        assert_eq!(block_encode_increment(1024, 16), 64);
        assert_eq!(block_encode_increment(usize::MAX, 16), u16::MAX);
        assert_eq!(block_encode_increment(16 * 70_000, 16), u16::MAX);
    }

    #[test]
    fn growth_policies_match_skia_test_sequences() {
        // Mirrors DEF_TEST(SkBlockAllocatorGrowthPolicy) in tests/SkBlockAllocatorTest.cpp
        let k_init_size = 128i32;
        let align = 16i32;
        let inc = block_encode_increment(k_init_size as usize, align as usize);
        let max_size = BLOCK_MAX_ALLOCATION_SIZE;

        let expected: [(BlockGrowthPolicy, [i32; 4]); 4] = [
            (BlockGrowthPolicy::Fixed, [128, 128, 128, 128]),
            (BlockGrowthPolicy::Linear, [256, 384, 512, 640]),
            (BlockGrowthPolicy::Fibonacci, [128, 256, 384, 640]),
            (BlockGrowthPolicy::Exponential, [256, 512, 1024, 2048]),
        ];

        for (policy, seq) in expected {
            let mut st = BlockGrowthState::initial(policy);
            for &want in &seq {
                let got = st.advance_and_compute_size(inc, align, 64, max_size);
                assert_eq!(got, want, "policy={policy:?}");
            }
            // Undo all 4 steps and verify we regenerate the exact same sequence!
            for _ in 0..4 {
                st.undo_growth();
            }
            let first_again = st.advance_and_compute_size(inc, align, 64, max_size);
            assert_eq!(first_again, seq[0], "undo policy={policy:?}");
        }
    }

    #[test]
    fn growth_overflow_clamps_to_max_size() {
        let mut st = BlockGrowthState::initial(BlockGrowthPolicy::Exponential);
        let inc = block_encode_increment(1024 * 1024, 16);
        let max_size = BLOCK_MAX_ALLOCATION_SIZE;
        let mut last = 0;
        for _ in 0..40 {
            last = st.advance_and_compute_size(inc, 16, 128, max_size);
            assert!(last <= max_size);
        }
        assert_eq!(last, max_size);
    }

    #[test]
    fn min_equals_max_ignores_growth_policy() {
        let mut st = BlockGrowthState::initial(BlockGrowthPolicy::Exponential);
        let inc = block_encode_increment(256, 16);
        let before = st;
        let sz = st.advance_and_compute_size(inc, 16, 60, 60);
        assert_eq!(sz, 64);
        assert_eq!(st, before);
    }

    #[test]
    fn contains_ptr_and_alignment_helpers() {
        assert!(!block_contains_ptr(0x1000, 32, 128, 0x101F));
        assert!(block_contains_ptr(0x1000, 32, 128, 0x1020));
        assert!(block_contains_ptr(0x1000, 32, 128, 0x107F));
        assert!(!block_contains_ptr(0x1000, 32, 128, 0x1080));

        assert_eq!(block_overhead(32, 16, 0), 32);
        assert_eq!(block_overhead(32, 16, 8), 48);

        // Under-aligned relative to address_align (16)
        assert_eq!(block_aligned_offset(0x1000, 33, 8, 0, 16), 40);
        // Over-aligned (32 > 16) with block at 0x1010
        assert_eq!(block_aligned_offset(0x1010, 32, 32, 0, 16), 48);
        assert_eq!((0x1010usize + 48) % 32, 0);
    }

    #[test]
    fn resize_and_release_cursors() {
        assert_eq!(block_resize_cursor(64, 32, 64, 128, 16), Some(80));
        assert_eq!(block_resize_cursor(64, 32, 64, 128, 65), None); // exceeds block_size
        assert_eq!(block_resize_cursor(64, 32, 64, 128, -32), Some(32));
        assert_eq!(block_resize_cursor(64, 32, 64, 128, -33), None); // before start
        assert_eq!(block_resize_cursor(80, 32, 64, 128, 16), None); // not tail alloc
        assert_eq!(block_release_cursor(64, 32, 64), Some(32));
        assert_eq!(block_release_cursor(80, 32, 64), None);
    }

    #[test]
    fn space_accounting() {
        assert_eq!(block_total_usable_space(0, 32, &[128, 256]), 96 + 224);
        assert_eq!(
            block_total_usable_space(128, 32, &[128, 256]),
            96 + 96 + 224
        );
        assert_eq!(block_total_space_in_use(32, &[32, 80, 100]), 0 + 48 + 68);
    }
}
