//! Pure-Rust capacity, bounds, and byte-offset math for `SkTDStorage` (`SkTDArray`).
//!
//! Ports the algorithmic core of `src/core/SkTDArray.cpp`.

/// Maximum element count for `SkTDStorage` (`INT_MAX`).
pub const TD_MAX_COUNT: i32 = i32::MAX;

/// Computes the expanded reserve capacity when `new_capacity > current_capacity`.
///
/// Mirrors `SkTDStorage::reserve(int newCapacity)` in `src/core/SkTDArray.cpp`:
/// - Adds `4 + ((new_capacity + 4) >> 2)` (at least +1, roughly +25%) pinned to `INT_MAX`.
/// - When `size_of_t == 1`, rounds up to a multiple of 16 (unless rounding would exceed `INT_MAX`).
#[inline]
pub const fn td_expanded_capacity(new_capacity: i32, size_of_t: i32) -> i32 {
    let mut expanded_reserve = TD_MAX_COUNT;
    if TD_MAX_COUNT - new_capacity > 4 {
        let growth = 4 + ((new_capacity + 4) >> 2);
        if TD_MAX_COUNT - new_capacity > growth {
            expanded_reserve = new_capacity + growth;
        }
    }

    if size_of_t == 1 && expanded_reserve <= TD_MAX_COUNT - 15 {
        expanded_reserve = (expanded_reserve + 15) & !15;
    }

    expanded_reserve
}

/// Computes `n * size_of_t` with overflow checking (`SkTDStorage::safe_bytes`).
///
/// Returns `None` if `n < 0`, `size_of_t <= 0`, or the multiplication overflows `usize`.
#[inline]
pub const fn td_safe_bytes(n: i32, size_of_t: i32) -> Option<usize> {
    if n < 0 || size_of_t <= 0 {
        return None;
    }
    (n as usize).checked_mul(size_of_t as usize)
}

/// Adds `delta` to `current_size`, ensuring the result stays in `[0, INT_MAX]`.
///
/// Mirrors `SkTDStorage::calculateSizeOrDie(int delta)` in `src/core/SkTDArray.cpp`.
#[inline]
pub const fn td_calculate_size(current_size: i32, delta: i32) -> Option<i32> {
    if current_size < 0 {
        return None;
    }
    match current_size.checked_add(delta) {
        Some(res) if res >= 0 => Some(res),
        _ => None,
    }
}

/// Returns `true` if `count` elements can be appended without reallocating.
///
/// Mirrors `if (fCapacity - fSize >= count)` in `SkTDStorage::append(int count)`.
#[inline]
pub const fn td_can_append_in_place(current_size: i32, capacity: i32, count: i32) -> bool {
    count >= 0 && capacity >= current_size && (capacity - current_size) >= count
}

/// Byte copy plan for `SkTDStorage::moveTail(dst_index, tail_start, tail_end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TdMovePlan {
    pub dst_byte_offset: usize,
    pub src_byte_offset: usize,
    pub byte_len: usize,
}

/// Computes the byte offsets and length for `moveTail(to, tail_start, tail_end)`.
///
/// Returns `None` when no bytes need to be moved (`to == tail_start || tail_start == tail_end`).
#[inline]
pub const fn td_move_tail_plan(
    to: i32,
    tail_start: i32,
    tail_end: i32,
    size_of_t: i32,
) -> Option<TdMovePlan> {
    if to == tail_start || tail_start == tail_end {
        return None;
    }
    if to < 0 || tail_start < 0 || tail_end < tail_start || size_of_t <= 0 {
        return None;
    }
    let count = (tail_end - tail_start) as usize;
    let elem = size_of_t as usize;
    Some(TdMovePlan {
        dst_byte_offset: (to as usize) * elem,
        src_byte_offset: (tail_start as usize) * elem,
        byte_len: count * elem,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_capacity_progression_multi_byte() {
        // size_of_t = 4:
        // new_capacity = 1: growth = 4 + ((1+4)>>2) = 4 + 1 = 5 -> 6
        assert_eq!(td_expanded_capacity(1, 4), 6);
        // new_capacity = 7: growth = 4 + ((7+4)>>2) = 4 + 2 = 6 -> 13
        assert_eq!(td_expanded_capacity(7, 4), 13);
        // new_capacity = 14: growth = 4 + ((14+4)>>2) = 4 + 4 = 8 -> 22
        assert_eq!(td_expanded_capacity(14, 4), 22);
        // new_capacity = 100: growth = 4 + (104>>2) = 30 -> 130
        assert_eq!(td_expanded_capacity(100, 4), 130);
    }

    #[test]
    fn expanded_capacity_progression_byte_elements() {
        // size_of_t = 1 rounds up to multiple of 16
        assert_eq!(td_expanded_capacity(1, 1), 16);
        assert_eq!(td_expanded_capacity(10, 1), 32); // 10 + 4 + 3 = 17 -> 32
        assert_eq!(td_expanded_capacity(16, 1), 32); // 16 + 4 + 5 = 25 -> 32
        assert_eq!(td_expanded_capacity(32, 1), 48); // 32 + 4 + 9 = 45 -> 48
    }

    #[test]
    fn expanded_capacity_overflow_clamping() {
        assert_eq!(td_expanded_capacity(i32::MAX, 4), i32::MAX);
        assert_eq!(td_expanded_capacity(i32::MAX - 1, 4), i32::MAX);
        assert_eq!(td_expanded_capacity(i32::MAX - 4, 4), i32::MAX);
        assert_eq!(td_expanded_capacity(i32::MAX - 5, 4), i32::MAX);
        assert_eq!(td_expanded_capacity(i32::MAX - 100, 4), i32::MAX);
        assert_eq!(td_expanded_capacity(i32::MAX, 1), i32::MAX);
        assert_eq!(td_expanded_capacity(i32::MAX - 10, 1), i32::MAX);
    }

    #[test]
    fn safe_bytes_checks() {
        assert_eq!(td_safe_bytes(0, 4), Some(0));
        assert_eq!(td_safe_bytes(10, 4), Some(40));
        assert_eq!(td_safe_bytes(-1, 4), None);
        assert_eq!(td_safe_bytes(10, 0), None);
        assert_eq!(td_safe_bytes(10, -4), None);
    }

    #[test]
    fn calculate_size_checks() {
        assert_eq!(td_calculate_size(0, 0), Some(0));
        assert_eq!(td_calculate_size(5, -5), Some(0));
        assert_eq!(td_calculate_size(5, -6), None);
        assert_eq!(td_calculate_size(5, i32::MIN), None);
        assert_eq!(td_calculate_size(0, i32::MIN), None);
        assert_eq!(td_calculate_size(i32::MAX, 0), Some(i32::MAX));
        assert_eq!(td_calculate_size(i32::MAX, 1), None);
        assert_eq!(td_calculate_size(i32::MAX, i32::MAX), None);
        assert_eq!(td_calculate_size(100, 50), Some(150));
    }

    #[test]
    fn append_in_place_checks() {
        assert!(td_can_append_in_place(0, 0, 0));
        assert!(!td_can_append_in_place(0, 0, 1));
        assert!(td_can_append_in_place(3, 5, 2));
        assert!(!td_can_append_in_place(3, 5, 3));
        assert!(!td_can_append_in_place(3, 5, i32::MAX));
    }

    #[test]
    fn move_tail_plan_checks() {
        assert_eq!(td_move_tail_plan(2, 2, 5, 4), None);
        assert_eq!(td_move_tail_plan(2, 5, 5, 4), None);
        assert_eq!(
            td_move_tail_plan(3, 1, 5, 4),
            Some(TdMovePlan {
                dst_byte_offset: 12,
                src_byte_offset: 4,
                byte_len: 16,
            })
        );
    }
}
