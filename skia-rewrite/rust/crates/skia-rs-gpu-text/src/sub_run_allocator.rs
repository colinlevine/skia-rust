#![forbid(unsafe_code)]

//! Port of `src/text/gpu/SubRunAllocator.cpp` and `src/text/gpu/SubRunAllocator.h`
//! bump/bag allocation math, alignment sizing, and Fibonacci block progression.

/// 4 KiB page rounding granularity for large blocks.
pub const K_4K: i32 = 1 << 12;

/// 32 KiB JEMalloc heuristic threshold for rounding up to 4 KiB.
pub const K_32K: i32 = 1 << 15;

/// Maximum byte size allocatable by `BagOfBytes` (`INT_MAX - 4096`).
pub const K_MAX_BYTE_SIZE: i32 = i32::MAX - K_4K;

/// First 47 Fibonacci numbers matching `SkFibonacci47` in `SkArenaAlloc.cpp`.
pub const FIBONACCI_47: [u32; 47] = [
    1,
    1,
    2,
    3,
    5,
    8,
    13,
    21,
    34,
    55,
    89,
    144,
    233,
    377,
    610,
    987,
    1_597,
    2_584,
    4_181,
    6_765,
    10_946,
    17_711,
    28_657,
    46_368,
    75_025,
    121_393,
    196_418,
    317_811,
    514_229,
    832_040,
    1_346_269,
    2_178_309,
    3_524_578,
    5_702_887,
    9_227_465,
    14_930_352,
    24_157_817,
    39_088_169,
    63_245_986,
    102_334_155,
    165_580_141,
    267_914_296,
    433_494_437,
    701_408_733,
    1_134_903_170,
    1_836_311_903,
    2_971_215_073,
];

/// Returns true iff `x` is a positive power of two.
#[inline]
pub const fn is_pow2(x: i32) -> bool {
    x > 0 && (x & (x - 1)) == 0
}

/// Aligns `size` up to a power-of-two `alignment`.
#[inline]
pub const fn align_up(size: i32, alignment: i32) -> i32 {
    (size + (alignment - 1)) & -alignment
}

/// Aligns a `usize` value up to a power-of-two `alignment`.
#[inline]
pub const fn align_up_usize(size: usize, alignment: usize) -> usize {
    (size + (alignment - 1)) & !(alignment - 1)
}

/// Mirrors `BagOfBytes::MinimumSizeWithOverhead`.
///
/// Returns `None` if arguments violate preconditions (`requested_size < 0`,
/// `requested_size >= K_MAX_BYTE_SIZE`, or alignments are not powers of two).
pub const fn minimum_size_with_overhead(
    requested_size: i32,
    assumed_alignment: i32,
    block_size: i32,
    max_alignment: i32,
) -> Option<i32> {
    if requested_size < 0
        || requested_size >= K_MAX_BYTE_SIZE
        || !is_pow2(assumed_alignment)
        || !is_pow2(max_alignment)
    {
        return None;
    }

    let min_alignment = if max_alignment < assumed_alignment {
        max_alignment
    } else {
        assumed_alignment
    };

    let mut minimum_size =
        align_up(requested_size, min_alignment) + block_size + max_alignment - min_alignment;

    if minimum_size >= K_32K && minimum_size < i32::MAX - K_4K {
        minimum_size = align_up(minimum_size, K_4K);
    }

    Some(minimum_size)
}

/// Mirrors `BagOfBytes::WillCountFit<T>(int n)`.
#[inline]
pub const fn will_count_fit(n: i32, elem_size: usize) -> bool {
    if elem_size == 0 || n < 0 {
        return false;
    }
    let max_n = (K_MAX_BYTE_SIZE as usize) / elem_size;
    (n as usize) < max_n
}

/// Validates arguments to `BagOfBytes::alignedBytes(size, alignment)`.
#[inline]
pub const fn validate_aligned_bytes_args(size: i32, alignment: i32, max_alignment: i32) -> bool {
    size > 0 && size < K_MAX_BYTE_SIZE && alignment > 0 && alignment <= max_alignment && is_pow2(alignment)
}

/// Computed block layout for `BagOfBytes::setupBytesAndCapacity`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BlockLayout {
    pub end_byte_addr: usize,
    pub capacity: i32,
}

/// Mirrors `BagOfBytes::setupBytesAndCapacity(char* bytes, int size)`.
#[inline]
pub const fn compute_block_layout(
    block_start_addr: usize,
    block_size: i32,
    sizeof_block: usize,
    max_alignment: usize,
) -> BlockLayout {
    let raw_end = block_start_addr
        .wrapping_add(block_size as usize)
        .wrapping_sub(sizeof_block);
    let end_byte_addr = raw_end & !(max_alignment - 1);
    let capacity = end_byte_addr.wrapping_sub(block_start_addr) as isize as i32;
    BlockLayout {
        end_byte_addr,
        capacity,
    }
}

/// Checks whether a caller-provided initial block is large enough to hold a `Block`
/// aligned to `max_alignment`, mirroring `std::align(kMaxAlignment, sizeof(Block), ptr, space)`.
#[inline]
pub const fn can_use_initial_block(
    block_start_addr: usize,
    block_size: usize,
    sizeof_block: usize,
    max_alignment: usize,
) -> bool {
    if block_start_addr == 0 || max_alignment == 0 {
        return false;
    }
    let aligned = align_up_usize(block_start_addr, max_alignment);
    let pad = aligned.wrapping_sub(block_start_addr);
    pad <= block_size && (block_size - pad) >= sizeof_block
}

/// Computes aligned remaining capacity (`capacity & -alignment`).
#[inline]
pub const fn align_capacity(capacity: i32, alignment: i32) -> i32 {
    capacity & -alignment
}

/// Computes the exact heap block size needed by `BagOfBytes::needMoreBytes`.
#[inline]
pub const fn compute_next_heap_block_size(
    requested_size: i32,
    next_fib_size: i32,
    alloc_alignment: i32,
    sizeof_block: i32,
    max_alignment: i32,
) -> Option<i32> {
    let base = if requested_size > next_fib_size {
        requested_size
    } else {
        next_fib_size
    };
    minimum_size_with_overhead(base, alloc_alignment, sizeof_block, max_alignment)
}

/// Mirrors `SkFibBlockSizes<kMaxByteSize>` in `src/core/SkArenaAlloc.h`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FibBlockSizes {
    index: usize,
    block_unit_size: u32,
}

impl FibBlockSizes {
    pub const MAX_UNIT_SIZE: u32 = (1u32 << 26) - 1;

    pub fn new(static_block_size: u32, first_allocation_size: u32) -> Option<Self> {
        let unit = if first_allocation_size > 0 {
            first_allocation_size
        } else if static_block_size > 0 {
            static_block_size
        } else {
            1024
        };
        let limit = (K_MAX_BYTE_SIZE as u32).min(Self::MAX_UNIT_SIZE);
        if unit == 0 || unit >= limit {
            return None;
        }
        Some(Self {
            index: 0,
            block_unit_size: unit,
        })
    }

    pub fn next_block_size(&mut self) -> i32 {
        let result = FIBONACCI_47[self.index].saturating_mul(self.block_unit_size);
        let max_size = K_MAX_BYTE_SIZE as u32;
        if self.index + 1 < FIBONACCI_47.len()
            && FIBONACCI_47[self.index + 1] < max_size / self.block_unit_size
        {
            self.index += 1;
        }
        result as i32
    }
}

/// Pure safe Rust bump allocator modeling `BagOfBytes` over `Vec<u8>` blocks.
///
/// Preserves the exact alignment, overhead, and Fibonacci growth calculations
/// of `sktext::gpu::BagOfBytes` without any unsafe code.
#[derive(Debug)]
pub struct SafeBagOfBytes {
    blocks: Vec<Vec<u8>>,
    cursor_from_end: usize,
    capacity: i32,
    fib: FibBlockSizes,
    max_alignment: i32,
    block_overhead: i32,
}

impl SafeBagOfBytes {
    pub fn new(first_heap_allocation: usize) -> Option<Self> {
        let fib = FibBlockSizes::new(0, first_heap_allocation as u32)?;
        Some(Self {
            blocks: Vec::new(),
            cursor_from_end: 0,
            capacity: 0,
            fib,
            max_alignment: 16,
            block_overhead: 16,
        })
    }

    /// Allocates `(block_index, byte_offset, size)` with the given power-of-two alignment.
    pub fn allocate(&mut self, size: i32, alignment: i32) -> Option<(usize, usize, usize)> {
        if !validate_aligned_bytes_args(size, alignment, self.max_alignment) {
            return None;
        }
        self.capacity = align_capacity(self.capacity, alignment);
        if self.capacity < size {
            let next_fib = self.fib.next_block_size();
            let block_size = compute_next_heap_block_size(
                size,
                next_fib,
                self.max_alignment,
                self.block_overhead,
                self.max_alignment,
            )?;
            let buf = vec![0u8; block_size as usize];
            let usable = (block_size - self.block_overhead) & -self.max_alignment;
            self.blocks.push(buf);
            self.cursor_from_end = usable as usize;
            self.capacity = align_capacity(usable, alignment);
        }
        let offset = self.cursor_from_end - self.capacity as usize;
        self.capacity -= size;
        Some((self.blocks.len() - 1, offset, size as usize))
    }

    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_size_with_overhead_small_and_large() {
        // Equal alignment case: min_alignment == max_alignment == 16
        let sz = minimum_size_with_overhead(100, 16, 16, 16).unwrap();
        // align_up(100, 16) = 112, + 16 + 0 = 128
        assert_eq!(sz, 128);

        // Subtle case: assumedAlignment = 4 < maxAlignment = 16
        let sz2 = minimum_size_with_overhead(100, 4, 16, 16).unwrap();
        // align_up(100, 4) = 100, + 16 + (16 - 4) = 128
        assert_eq!(sz2, 128);

        // > 32K rounds to 4K boundary
        let big = minimum_size_with_overhead(40_000, 16, 16, 16).unwrap();
        assert_eq!(big % K_4K, 0);
        assert!(big >= 40_016);

        // Invalid inputs
        assert_eq!(minimum_size_with_overhead(-1, 16, 16, 16), None);
        assert_eq!(minimum_size_with_overhead(10, 3, 16, 16), None);
    }

    #[test]
    fn fibonacci_progression_matches_skia() {
        let mut fib = FibBlockSizes::new(0, 0).unwrap();
        assert_eq!(fib.next_block_size(), 1024);
        assert_eq!(fib.next_block_size(), 1024);
        assert_eq!(fib.next_block_size(), 2048);
        assert_eq!(fib.next_block_size(), 3072);
        assert_eq!(fib.next_block_size(), 5120);
    }

    #[test]
    fn block_layout_and_initial_block_check() {
        assert!(!can_use_initial_block(0, 64, 16, 16));
        assert!(can_use_initial_block(0x1004, 64, 16, 16));
        let layout = compute_block_layout(0x1004, 64, 16, 16);
        // raw_end = 0x1004 + 64 - 16 = 0x1034; aligned down to 16 = 0x1030
        assert_eq!(layout.end_byte_addr, 0x1030);
        assert_eq!(layout.capacity, 0x1030 - 0x1004);
    }

    #[test]
    fn safe_bag_allocates_aligned_blocks() {
        let mut bag = SafeBagOfBytes::new(64).unwrap();
        let (b0, o0, s0) = bag.allocate(12, 4).unwrap();
        assert_eq!((b0, s0), (0, 12));
        assert_eq!(o0 % 4, 0);
        let (_, o1, _) = bag.allocate(16, 16).unwrap();
        assert_eq!(o1 % 16, 0);
        let (b2, _, _) = bag.allocate(200, 8).unwrap();
        assert!(b2 >= 1);
    }

    #[test]
    fn will_count_fit_checks_overflow() {
        assert!(will_count_fit(0, 8));
        assert!(will_count_fit(1000, 8));
        assert!(!will_count_fit(-1, 8));
        assert!(!will_count_fit(i32::MAX - 10, 8));
    }
}
