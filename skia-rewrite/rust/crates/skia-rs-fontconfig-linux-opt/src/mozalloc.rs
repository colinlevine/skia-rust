//! `SkMemory_mozalloc.cpp` allocation dispatch and sizing policy in safe Rust.

/// Matches `SK_MALLOC_ZERO_INITIALIZE` (`include/private/SkMalloc.h`).
pub const SK_MALLOC_ZERO_INITIALIZE: u32 = 1 << 0;

/// Matches `SK_MALLOC_THROW` (`include/private/SkMalloc.h`).
pub const SK_MALLOC_THROW: u32 = 1 << 1;

/// Exact abort message passed to `mozalloc_abort`.
pub const MOZALLOC_ABORT_MESSAGE: &str = "Abort from sk_abort";

/// Selected mozalloc allocation primitive for `sk_malloc_flags`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u32)]
pub enum MozallocAction {
    /// Non-throwing, uninitialized (`malloc(size)`).
    Malloc = 0,
    /// Infallible/throwing, uninitialized (`moz_xmalloc(size)`).
    XMalloc = 1,
    /// Non-throwing, zero-initialized (`calloc(size, 1)`).
    Calloc = 2,
    /// Infallible/throwing, zero-initialized (`moz_xcalloc(size, 1)`).
    XCalloc = 3,
}

/// Selects the exact mozalloc allocator call from `SK_MALLOC_*` flags.
#[inline]
pub const fn mozalloc_select_action(flags: u32) -> MozallocAction {
    let zero = (flags & SK_MALLOC_ZERO_INITIALIZE) != 0;
    let throw = (flags & SK_MALLOC_THROW) != 0;
    match (zero, throw) {
        (false, false) => MozallocAction::Malloc,
        (false, true) => MozallocAction::XMalloc,
        (true, false) => MozallocAction::Calloc,
        (true, true) => MozallocAction::XCalloc,
    }
}

/// Computes `sk_malloc_good_size(size)`: never returns less than `requested`.
#[inline]
pub const fn mozalloc_good_size(requested: usize, reported_good_size: usize) -> usize {
    if reported_good_size > requested {
        reported_good_size
    } else {
        requested
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_action_covers_all_flag_combinations() {
        assert_eq!(mozalloc_select_action(0), MozallocAction::Malloc);
        assert_eq!(
            mozalloc_select_action(SK_MALLOC_THROW),
            MozallocAction::XMalloc
        );
        assert_eq!(
            mozalloc_select_action(SK_MALLOC_ZERO_INITIALIZE),
            MozallocAction::Calloc
        );
        assert_eq!(
            mozalloc_select_action(SK_MALLOC_ZERO_INITIALIZE | SK_MALLOC_THROW),
            MozallocAction::XCalloc
        );
        // Unknown high bits are ignored.
        assert_eq!(
            mozalloc_select_action(0xFFFF_FF00 | SK_MALLOC_THROW),
            MozallocAction::XMalloc
        );
    }

    #[test]
    fn good_size_never_shrinks_below_requested() {
        assert_eq!(mozalloc_good_size(64, 128), 128);
        assert_eq!(mozalloc_good_size(128, 64), 128);
        assert_eq!(mozalloc_good_size(0, 0), 0);
    }
}
