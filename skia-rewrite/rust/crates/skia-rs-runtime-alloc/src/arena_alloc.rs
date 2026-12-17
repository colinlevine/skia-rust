//! Pure-Rust Fibonacci block progression, block sizing, and alignment/footer planning
//! for `SkArenaAlloc` and `SkArenaAllocWithReset`.
//!
//! Ports `src/core/SkArenaAlloc.cpp` and `SkFibBlockSizes` from `src/core/SkArenaAlloc.h`.

/// The first 47 Fibonacci numbers (`SkFibonacci47`).
/// `FIBONACCI_47[46] == 2_971_215_073` is the largest Fibonacci number `< 2^32`.
pub const FIBONACCI_47: [u32; 47] = [
    1, 1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 377, 610, 987, 1597, 2584, 4181, 6765, 10946,
    17711, 28657, 46368, 75025, 121393, 196418, 317811, 514229, 832040, 1346269, 2178309, 3524578,
    5702887, 9227465, 14930352, 24157817, 39088169, 63245986, 102334155, 165580141, 267914296,
    433494437, 701408733, 1134903170, 1836311903, 2971215073,
];

/// Fibonacci block-size progression matching `SkFibBlockSizes<kMaxSize>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FibBlockSizes {
    index: usize,
    block_unit_size: u32,
    max_size: u32,
}

impl FibBlockSizes {
    /// Constructs a progression matching `SkFibBlockSizes(staticBlockSize, firstAllocationSize)`.
    ///
    /// Returns `None` if `block_unit_size` exceeds `min(max_size, (1 << 26) - 1) - 1`.
    pub const fn new(
        static_block_size: u32,
        first_allocation_size: u32,
        max_size: u32,
    ) -> Option<Self> {
        let unit = if first_allocation_size > 0 {
            first_allocation_size
        } else if static_block_size > 0 {
            static_block_size
        } else {
            1024
        };
        let limit = if max_size < (1u32 << 26) - 1 {
            max_size
        } else {
            (1u32 << 26) - 1
        };
        if unit == 0 || unit >= limit {
            return None;
        }
        Some(Self {
            index: 0,
            block_unit_size: unit,
            max_size,
        })
    }

    /// Returns the next block size and advances the internal Fibonacci index if it will not
    /// overflow `max_size`.
    #[inline]
    pub fn next_block_size(&mut self) -> u32 {
        let result = FIBONACCI_47[self.index] * self.block_unit_size;
        if self.index + 1 < FIBONACCI_47.len()
            && FIBONACCI_47[self.index + 1] < self.max_size / self.block_unit_size
        {
            self.index += 1;
        }
        result
    }

    #[inline]
    pub const fn index(&self) -> usize {
        self.index
    }

    #[inline]
    pub const fn block_unit_size(&self) -> u32 {
        self.block_unit_size
    }
}

/// Returns `true` if an initial inline/user block of `size` bytes is large enough to hold
/// the chain-terminating `Footer`.
#[inline]
pub const fn arena_initial_block_valid(size: usize, footer_size: usize) -> bool {
    size >= footer_size
}

/// Computes the heap allocation size for `SkArenaAlloc::ensureSpace(size, alignment)`.
///
/// Mirrors lines 74-95 of `src/core/SkArenaAlloc.cpp` bit-for-bit:
/// - `headerSize = footer_size + ptr_size`
/// - `overhead = headerSize + footer_size`
/// - `objSizeAndOverhead = size + overhead + (alignment - 1)` (checked against `u32::MAX`)
/// - `allocationSize = max(objSizeAndOverhead, min_allocation_size)`
/// - Rounds up to 4 KiB if `allocationSize > 32 KiB`, else to 16 bytes (checked against `u32::MAX`).
///
/// Returns `None` on any overflow (caller must abort via `AssertRelease`).
#[inline]
pub const fn arena_compute_block_size(
    size: u32,
    alignment: u32,
    min_allocation_size: u32,
    footer_size: u32,
    ptr_size: u32,
) -> Option<u32> {
    if alignment == 0 {
        return None;
    }
    let header_size = match footer_size.checked_add(ptr_size) {
        Some(v) => v,
        None => return None,
    };
    let overhead = match header_size.checked_add(footer_size) {
        Some(v) => v,
        None => return None,
    };
    let mut obj_size_and_overhead = match size.checked_add(overhead) {
        Some(v) => v,
        None => return None,
    };
    let alignment_overhead = alignment - 1;
    obj_size_and_overhead = match obj_size_and_overhead.checked_add(alignment_overhead) {
        Some(v) => v,
        None => return None,
    };

    let allocation_size = if obj_size_and_overhead > min_allocation_size {
        obj_size_and_overhead
    } else {
        min_allocation_size
    };

    let mask: u32 = if allocation_size > (1 << 15) {
        (1 << 12) - 1
    } else {
        16 - 1
    };

    if allocation_size > u32::MAX - mask {
        return None;
    }
    Some((allocation_size + mask) & !mask)
}

/// Computes the byte offset to align `cursor_addr` up to `alignment` (power of 2).
#[inline]
pub const fn arena_align_offset(cursor_addr: usize, alignment: u32) -> usize {
    let mask = (alignment as usize).saturating_sub(1);
    cursor_addr.wrapping_neg() & mask
}

/// Result of planning an `SkArenaAlloc::allocObjectWithFooter` step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArenaFooterPlan {
    /// If `true`, caller must invoke `ensureSpace(total_size, alignment)` and re-plan.
    pub needs_new_block: bool,
    /// If `true` (and `!needs_new_block`), caller must install a `SkipPod` footer for `skip_bytes`.
    pub needs_skip_footer: bool,
    /// Aligned object start address (valid when `!needs_new_block`).
    pub obj_start: usize,
    /// `size_including_footer + skip_overhead` (passed to `ensureSpace` when `needs_new_block`).
    pub total_size: u32,
    /// `cursor_addr - dtor_cursor_addr` (valid when `needs_skip_footer`).
    pub skip_bytes: u32,
}

/// Plans one iteration of `SkArenaAlloc::allocObjectWithFooter`.
///
/// Mirrors lines 110-144 of `src/core/SkArenaAlloc.cpp` bit-for-bit, returning `None` if
/// `size_including_footer + skip_overhead` overflows `u32` or `alignment == 0`.
#[inline]
pub const fn arena_plan_object_with_footer(
    cursor_addr: usize,
    dtor_cursor_addr: usize,
    end_addr: usize,
    size_including_footer: u32,
    alignment: u32,
    footer_size: u32,
) -> Option<ArenaFooterPlan> {
    if alignment == 0 {
        return None;
    }
    let needs_skip_footer = cursor_addr != dtor_cursor_addr;
    let skip_overhead: u32 = if needs_skip_footer {
        footer_size + 4
    } else {
        0
    };
    let total_size = match size_including_footer.checked_add(skip_overhead) {
        Some(v) => v,
        None => return None,
    };

    if cursor_addr == 0 {
        return Some(ArenaFooterPlan {
            needs_new_block: true,
            needs_skip_footer: false,
            obj_start: 0,
            total_size,
            skip_bytes: 0,
        });
    }

    let mask = (alignment as usize) - 1;
    let unaligned = match cursor_addr.checked_add(skip_overhead as usize) {
        Some(v) => v,
        None => return None,
    };
    let obj_start = match unaligned.checked_add(mask) {
        Some(v) => v & !mask,
        None => return None,
    };

    if obj_start > end_addr || (end_addr - obj_start) < (total_size as usize) {
        return Some(ArenaFooterPlan {
            needs_new_block: true,
            needs_skip_footer: false,
            obj_start: 0,
            total_size,
            skip_bytes: 0,
        });
    }

    let skip_bytes = if needs_skip_footer {
        (cursor_addr - dtor_cursor_addr) as u32
    } else {
        0
    };

    Some(ArenaFooterPlan {
        needs_new_block: false,
        needs_skip_footer,
        obj_start,
        total_size,
        skip_bytes,
    })
}

/// Mirrors `SkArenaAllocWithReset::isEmpty()`.
#[inline]
pub const fn arena_is_empty(
    cursor_addr: usize,
    first_block_addr: usize,
    footer_size: usize,
) -> bool {
    cursor_addr == 0 || cursor_addr == first_block_addr.wrapping_add(footer_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fibonacci_47_table_is_exact() {
        assert_eq!(FIBONACCI_47[0], 1);
        assert_eq!(FIBONACCI_47[1], 1);
        for i in 2..47 {
            assert_eq!(FIBONACCI_47[i], FIBONACCI_47[i - 1] + FIBONACCI_47[i - 2]);
        }
        assert_eq!(FIBONACCI_47[46], 2_971_215_073);
    }

    #[test]
    fn fib_block_sizes_matches_skia_test() {
        // Mirrors DEF_TEST(SkFibBlockSizes) in tests/ArenaAllocTest.cpp
        {
            let mut fibs = FibBlockSizes::new(1, 1, u32::MAX).unwrap();
            let mut last_size = 1u32;
            for _ in 0..64 {
                let sz = fibs.next_block_size();
                assert!(last_size <= sz);
                last_size = sz;
            }
            assert_eq!(last_size, 2_971_215_073u32);
        }
        {
            let mut fibs = FibBlockSizes::new(0, 1024, u32::MAX).unwrap();
            let mut last_size = 1u32;
            for _ in 0..64 {
                let sz = fibs.next_block_size();
                assert!(last_size <= sz);
                last_size = sz;
            }
            assert_eq!(last_size, 3_524_578u32 * 1024);
        }
        {
            let mut fibs = FibBlockSizes::new(1024, 0, u32::MAX / 2).unwrap();
            let mut last_size = 1u32;
            for _ in 0..64 {
                let sz = fibs.next_block_size();
                assert!(last_size <= sz);
                assert!(sz <= u32::MAX / 2);
                last_size = sz;
            }
            assert_eq!(last_size, 1_346_269u32 * 1024);
        }
        // Default unit size of 1024 when both static and first are 0
        let fibs_default = FibBlockSizes::new(0, 0, u32::MAX).unwrap();
        assert_eq!(fibs_default.block_unit_size(), 1024);
    }

    #[test]
    fn arena_block_size_rounding_and_overflow() {
        // 64-bit: footer_size = 9, ptr_size = 8 -> headerSize = 17, overhead = 26
        // Small alloc <= 32K rounds to 16 bytes
        assert_eq!(arena_compute_block_size(10, 8, 64, 9, 8), Some(64));
        assert_eq!(arena_compute_block_size(10, 8, 50, 9, 8), Some(64));
        // obj_size_and_overhead = 100 + 26 + 7 = 133 -> rounds to 144
        assert_eq!(arena_compute_block_size(100, 8, 64, 9, 8), Some(144));
        // > 32K rounds to 4K
        assert_eq!(
            arena_compute_block_size(40_000, 16, 1024, 9, 8),
            Some(40_960)
        );
        // Overflow near u32::MAX returns None
        assert_eq!(arena_compute_block_size(u32::MAX, 8, 1024, 9, 8), None);
        assert_eq!(arena_compute_block_size(u32::MAX - 10, 8, 1024, 9, 8), None);
        assert_eq!(arena_compute_block_size(10, 0, 1024, 9, 8), None);
    }

    #[test]
    fn arena_footer_plan_cases() {
        // Null cursor -> needs new block
        let p = arena_plan_object_with_footer(0, 0, 0, 25, 8, 9).unwrap();
        assert!(p.needs_new_block);
        assert_eq!(p.total_size, 25);

        // Fits without skip footer (cursor == dtor_cursor)
        let p = arena_plan_object_with_footer(0x1009, 0x1009, 0x1100, 25, 8, 9).unwrap();
        assert!(!p.needs_new_block);
        assert!(!p.needs_skip_footer);
        assert_eq!(p.obj_start, 0x1010);
        assert_eq!(p.total_size, 25);
        assert_eq!(p.skip_bytes, 0);

        // Fits with skip footer (cursor != dtor_cursor)
        // skip_overhead = 9 + 4 = 13; unaligned = 0x1020 + 13 = 0x102D; aligned(8) = 0x1030
        let p = arena_plan_object_with_footer(0x1020, 0x1009, 0x1100, 25, 8, 9).unwrap();
        assert!(!p.needs_new_block);
        assert!(p.needs_skip_footer);
        assert_eq!(p.obj_start, 0x1030);
        assert_eq!(p.total_size, 38);
        assert_eq!(p.skip_bytes, 0x1020 - 0x1009);

        // Does not fit -> needs new block
        let p = arena_plan_object_with_footer(0x10F0, 0x10F0, 0x1100, 25, 8, 9).unwrap();
        assert!(p.needs_new_block);
        assert_eq!(p.total_size, 25);

        // Alignment pushes obj_start past end_addr -> needs new block (no underflow)
        let p = arena_plan_object_with_footer(0x10FC, 0x10FC, 0x1100, 16, 16, 9).unwrap();
        assert!(p.needs_new_block);
    }

    #[test]
    fn arena_is_empty_checks() {
        assert!(arena_is_empty(0, 0, 9));
        assert!(arena_is_empty(0, 0x2000, 9));
        assert!(arena_is_empty(0x2009, 0x2000, 9));
        assert!(!arena_is_empty(0x200A, 0x2000, 9));
        assert!(!arena_is_empty(0x5009, 0x2000, 9));
    }
}
