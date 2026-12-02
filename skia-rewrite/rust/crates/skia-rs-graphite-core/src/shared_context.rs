//! Safe Rust port of:
//! - `src/gpu/graphite/SharedContext.cpp`
//! - `src/gpu/graphite/ResourceProvider.cpp`
//! - `src/gpu/graphite/ThreadSafeResourceProvider.cpp`

use crate::types::Layout;

/// Exact port of `get_binding_layout(const Caps* caps)` in `SharedContext.cpp`.
#[inline]
pub const fn get_binding_layout(
    storage_buffer_support: bool,
    storage_buffer_layout: Layout,
    uniform_buffer_layout: Layout,
) -> Layout {
    if storage_buffer_support {
        storage_buffer_layout
    } else {
        uniform_buffer_layout
    }
}

/// Exact port of `SharedContext::isProtected()`.
#[inline]
pub const fn shared_context_is_protected(protected_support: bool) -> bool {
    protected_support
}

/// Exact port of `dimensions_are_valid` in `ResourceProvider.cpp`.
#[inline]
pub const fn backend_texture_dimensions_valid(
    max_texture_size: i32,
    width: i32,
    height: i32,
) -> bool {
    !(width <= 0 || height <= 0 || width > max_texture_size || height > max_texture_size)
}

/// Number of `u32` data words for a buffer key in `ResourceProvider::findOrCreateBuffer`.
pub const BUFFER_KEY_SIZE_WORDS: usize = (core::mem::size_of::<usize>() + 3) / 4;
pub const BUFFER_KEY_DATA32_COUNT: u16 = (BUFFER_KEY_SIZE_WORDS + 1) as u16;

/// Exact port of `ResourceProvider::findOrCreateBuffer` key data word packing.
pub fn build_buffer_key_words(size: usize, buffer_type: u32, access_pattern: u32) -> [u32; 3] {
    debug_assert!(buffer_type < (1u32 << 4));
    debug_assert!(access_pattern < (1u32 << 2));

    let mut words = [0u32; 3];
    words[0] = (buffer_type << 0) | (access_pattern << 4);
    let mut sz = size;
    for i in 0..BUFFER_KEY_SIZE_WORDS {
        words[i + 1] = sz as u32;
        if BUFFER_KEY_SIZE_WORDS > 1 {
            sz >>= 32;
        }
    }
    words
}

/// Exact port of `ResourceProvider::purgeResourcesNotUsedSince` deadline computation.
#[inline]
pub const fn compute_quit_purging_time_ns(
    now_ns: u64,
    has_max_dur: bool,
    max_dur_us: i64,
) -> Option<u64> {
    if !has_max_dur {
        return None;
    }
    let delta_ns = max_dur_us.saturating_mul(1000);
    if delta_ns >= 0 {
        Some(now_ns.saturating_add(delta_ns as u64))
    } else {
        Some(now_ns.saturating_sub(delta_ns.unsigned_abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_context_and_provider_helpers() {
        assert_eq!(
            get_binding_layout(true, Layout::Std430, Layout::Std140),
            Layout::Std430
        );
        assert_eq!(
            get_binding_layout(false, Layout::Std430, Layout::Std140),
            Layout::Std140
        );
        assert!(shared_context_is_protected(true));
        assert!(!shared_context_is_protected(false));

        assert!(backend_texture_dimensions_valid(4096, 1, 4096));
        assert!(!backend_texture_dimensions_valid(4096, 0, 16));
        assert!(!backend_texture_dimensions_valid(4096, 16, -1));
        assert!(!backend_texture_dimensions_valid(4096, 4097, 16));

        let words = build_buffer_key_words(0x1_0000_0020usize, 5, 1);
        assert_eq!(words[0], 5 | (1 << 4));
        assert_eq!(words[1], 0x20);
        if BUFFER_KEY_SIZE_WORDS > 1 {
            assert_eq!(words[2], 1);
        }

        assert_eq!(compute_quit_purging_time_ns(1_000_000, false, 50), None);
        assert_eq!(
            compute_quit_purging_time_ns(1_000_000, true, 50),
            Some(1_050_000)
        );
    }
}
