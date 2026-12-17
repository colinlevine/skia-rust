//! Pure-Rust memory allocation sizing, flags, and safe-multiplication logic.
//!
//! Ports the algorithmic core of `src/ports/SkMemory_malloc.cpp` and `src/core/SkMalloc.cpp`.

/// If set, returned memory must be zero-initialized (`SK_MALLOC_ZERO_INITIALIZE`).
pub const MALLOC_ZERO_INITIALIZE: u32 = 1 << 0;

/// If set, allocation failure must abort/exit rather than returning null (`SK_MALLOC_THROW`).
pub const MALLOC_THROW: u32 = 1 << 1;

/// Threshold above which `malloc_good_size` aligns to 4 KiB (JEMalloc heuristic).
pub const MALLOC_LARGE_ALIGN_LIMIT: usize = 1 << 15; // 32 KiB

/// Alignment used for allocations strictly larger than `MALLOC_LARGE_ALIGN_LIMIT`.
pub const MALLOC_LARGE_ALIGN: usize = 1 << 12; // 4 KiB

/// Returns `true` if `flags` requests zero-initialized memory.
#[inline]
pub const fn flags_zero_initialize(flags: u32) -> bool {
    (flags & MALLOC_ZERO_INITIALIZE) != 0
}

/// Returns `true` if `flags` requests aborting on allocation failure.
#[inline]
pub const fn flags_throw(flags: u32) -> bool {
    (flags & MALLOC_THROW) != 0
}

/// Returns `true` when an allocation result should trigger `sk_out_of_memory`.
///
/// Mirrors `throw_on_failure(size_t size, void* p)` in `SkMemory_malloc.cpp`:
/// zero-byte allocations returning `nullptr` are NOT treated as OOM.
#[inline]
pub const fn is_oom_failure(size: usize, is_null: bool) -> bool {
    size > 0 && is_null
}

/// Saturating `count * elem_size` matching `SkSafeMath::Mul(count, elemSize)` used by
/// `sk_calloc_throw`, `sk_malloc_throw`, `sk_realloc_throw`, and `sk_malloc_canfail`.
#[inline]
pub const fn safe_mul(count: usize, elem_size: usize) -> usize {
    count.saturating_mul(elem_size)
}

/// Rounds `size` up to a friendly allocator bucket size.
///
/// Mirrors `sk_malloc_good_size(size_t size)` on non-Apple platforms:
/// - If `size > 32 KiB`, rounds up to a 4 KiB boundary.
/// - Otherwise rounds up to `min_align` (typically `alignof(std::max_align_t)`, 8 or 16).
/// - If rounding would overflow `usize::MAX`, returns `size` unchanged.
///
/// `min_align` must be a non-zero power of two; if invalid (0 or non-pow2), falls back to 1.
#[inline]
pub const fn malloc_good_size(size: usize, min_align: usize) -> usize {
    let align = if size > MALLOC_LARGE_ALIGN_LIMIT {
        MALLOC_LARGE_ALIGN
    } else if min_align != 0 && min_align.is_power_of_two() {
        min_align
    } else {
        1
    };
    let mask = align - 1;
    if size > usize::MAX - mask {
        size
    } else {
        (size + mask) & !mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_helpers() {
        assert!(!flags_zero_initialize(0));
        assert!(!flags_throw(0));
        assert!(flags_zero_initialize(MALLOC_ZERO_INITIALIZE));
        assert!(!flags_throw(MALLOC_ZERO_INITIALIZE));
        assert!(!flags_zero_initialize(MALLOC_THROW));
        assert!(flags_throw(MALLOC_THROW));
        assert!(flags_zero_initialize(MALLOC_ZERO_INITIALIZE | MALLOC_THROW));
        assert!(flags_throw(MALLOC_ZERO_INITIALIZE | MALLOC_THROW));
    }

    #[test]
    fn oom_failure_detection() {
        assert!(!is_oom_failure(0, true));
        assert!(!is_oom_failure(0, false));
        assert!(is_oom_failure(1, true));
        assert!(!is_oom_failure(1, false));
        assert!(is_oom_failure(usize::MAX, true));
    }

    #[test]
    fn safe_mul_saturation() {
        assert_eq!(safe_mul(0, 0), 0);
        assert_eq!(safe_mul(0, usize::MAX), 0);
        assert_eq!(safe_mul(usize::MAX, 0), 0);
        assert_eq!(safe_mul(100, 4), 400);
        assert_eq!(safe_mul(usize::MAX, 2), usize::MAX);
        assert_eq!(safe_mul(usize::MAX / 2 + 1, 2), usize::MAX);
    }

    #[test]
    fn good_size_small_align16() {
        assert_eq!(malloc_good_size(0, 16), 0);
        assert_eq!(malloc_good_size(1, 16), 16);
        assert_eq!(malloc_good_size(15, 16), 16);
        assert_eq!(malloc_good_size(16, 16), 16);
        assert_eq!(malloc_good_size(17, 16), 32);
        assert_eq!(malloc_good_size(32768, 16), 32768);
    }

    #[test]
    fn good_size_small_align8() {
        assert_eq!(malloc_good_size(1, 8), 8);
        assert_eq!(malloc_good_size(8, 8), 8);
        assert_eq!(malloc_good_size(9, 8), 16);
        assert_eq!(malloc_good_size(32767, 8), 32768);
        assert_eq!(malloc_good_size(32768, 8), 32768);
    }

    #[test]
    fn good_size_large_4k_boundary() {
        // Strictly greater than 32 KiB -> 4 KiB alignment
        assert_eq!(malloc_good_size(32769, 16), 36864);
        assert_eq!(malloc_good_size(36864, 16), 36864);
        assert_eq!(malloc_good_size(36865, 16), 40960);
        assert_eq!(malloc_good_size(100_000, 16), 102_400);
    }

    #[test]
    fn good_size_overflow_guard() {
        assert_eq!(malloc_good_size(usize::MAX, 16), usize::MAX);
        assert_eq!(malloc_good_size(usize::MAX - 1, 16), usize::MAX - 1);
        assert_eq!(malloc_good_size(usize::MAX - 4094, 16), usize::MAX - 4094);
        // usize::MAX - 4095 has low 12 bits all 0 -> aligns exactly to usize::MAX - 4095
        let exact_max_aligned = usize::MAX & !(MALLOC_LARGE_ALIGN - 1);
        assert_eq!(malloc_good_size(exact_max_aligned, 16), exact_max_aligned);
        assert_eq!(
            malloc_good_size(exact_max_aligned + 1, 16),
            exact_max_aligned + 1
        );
    }
}
