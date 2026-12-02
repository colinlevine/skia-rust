//! Safe Rust port of:
//! - `src/gpu/graphite/Resource.cpp` (and packed atomic refcount state machine from `Resource.h`)
//! - `src/gpu/graphite/Texture.cpp`
//! - `src/gpu/graphite/TextureProxy.cpp`
//! - `src/gpu/graphite/Sampler.cpp`

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::types::Ownership;

/// `SK_InvalidUniqueID` is 0.
pub const INVALID_UNIQUE_ID: u32 = 0;

static NEXT_RESOURCE_UNIQUE_ID: AtomicU32 = AtomicU32::new(1);

/// Exact port of `create_unique_id()` in `Resource.cpp`.
pub fn create_resource_unique_id() -> u32 {
    loop {
        let id = NEXT_RESOURCE_UNIQUE_ID.fetch_add(1, Ordering::Relaxed);
        if id != INVALID_UNIQUE_ID {
            return id;
        }
    }
}

/// Bitmasks and increments matching `Resource::RefIncrement` / `Resource::RefMask`.
pub mod ref_bits {
    pub const RETURN_QUEUE_INC: u64 = 1u64 << 0;
    pub const CACHE_INC: u64 = 1u64 << 1;
    pub const USAGE_INC: u64 = 1u64 << 2;
    pub const COMMAND_BUFFER_INC: u64 = 1u64 << 33;

    pub const RETURN_QUEUE_MASK: u64 = 0b01;
    pub const CACHE_MASK: u64 = 0b10;
    pub const USAGE_MASK: u64 = ((1u64 << 31) - 1) << 2;
    pub const COMMAND_BUFFER_MASK: u64 = ((1u64 << 31) - 1) << 33;
    pub const PURGEABLE_MASK: u64 = USAGE_MASK | COMMAND_BUFFER_MASK;
    pub const PURGEABLE_RETURN_MASK: u64 = PURGEABLE_MASK | RETURN_QUEUE_MASK;
}

/// Safe Rust model of `Resource`'s packed 64-bit atomic reference counter and state transitions.
pub struct ResourceRefState {
    refs: AtomicU64,
    reusable_ref_mask: u64,
}

impl ResourceRefState {
    pub fn new(reusable_requires_purgeable: bool) -> Self {
        let reusable_ref_mask = (if reusable_requires_purgeable {
            ref_bits::PURGEABLE_MASK
        } else {
            ref_bits::USAGE_MASK
        }) | ref_bits::RETURN_QUEUE_MASK;
        Self {
            refs: AtomicU64::new(ref_bits::USAGE_INC),
            reusable_ref_mask,
        }
    }

    #[inline]
    pub fn reusable_ref_mask(&self) -> u64 {
        self.reusable_ref_mask
    }

    #[inline]
    pub fn raw_refs(&self) -> u64 {
        self.refs.load(Ordering::Acquire)
    }

    #[inline]
    pub fn is_busy_on_gpu(&self) -> bool {
        (self.refs.load(Ordering::Acquire) & ref_bits::COMMAND_BUFFER_MASK) != 0
    }

    #[inline]
    pub fn has_cache_ref(&self) -> bool {
        (self.refs.load(Ordering::Acquire) & ref_bits::CACHE_MASK) != 0
    }

    #[inline]
    pub fn has_return_queue_ref(&self) -> bool {
        (self.refs.load(Ordering::Acquire) & ref_bits::RETURN_QUEUE_MASK) != 0
    }

    #[inline]
    pub fn is_purgeable(&self) -> bool {
        (self.refs.load(Ordering::Acquire) & ref_bits::PURGEABLE_MASK) == 0
    }

    #[inline]
    pub fn is_uniquely_held(&self) -> bool {
        self.refs.load(Ordering::Acquire) == ref_bits::USAGE_INC
    }

    #[inline]
    pub fn has_any_refs(&self) -> bool {
        self.refs.load(Ordering::Acquire) != 0
    }

    pub fn add_usage_ref(&self) {
        self.refs.fetch_add(ref_bits::USAGE_INC, Ordering::Relaxed);
    }

    pub fn add_command_buffer_ref(&self) {
        self.refs
            .fetch_add(ref_bits::COMMAND_BUFFER_INC, Ordering::Relaxed);
    }

    pub fn add_cache_ref(&self) {
        self.refs.fetch_add(ref_bits::CACHE_INC, Ordering::Relaxed);
    }

    /// Removes a usage or CB ref when registered with a cache.
    /// Returns `(orig_refs, needs_return_to_cache)`.
    pub fn remove_ref_cached(&self, ref_increment: u64) -> (u64, bool) {
        loop {
            let orig_refs = self.refs.load(Ordering::Acquire);
            let needs_return = ((orig_refs & ref_bits::PURGEABLE_RETURN_MASK) == ref_increment)
                || ((orig_refs & self.reusable_ref_mask) == ref_increment);
            let next_refs = (orig_refs - ref_increment)
                | if needs_return {
                    ref_bits::RETURN_QUEUE_MASK
                } else {
                    0
                };
            if self
                .refs
                .compare_exchange_weak(orig_refs, next_refs, Ordering::Release, Ordering::Relaxed)
                .is_ok()
            {
                return (orig_refs, needs_return);
            }
        }
    }

    /// Removes a ref directly (uncached, cache ref, or return-queue ref).
    /// Returns `(orig_refs, should_dispose)`.
    pub fn remove_ref_direct(&self, ref_increment: u64) -> (u64, bool) {
        let orig_refs = self.refs.fetch_sub(ref_increment, Ordering::AcqRel);
        (orig_refs, orig_refs == ref_increment)
    }

    /// Removes the return-queue ref and atomically evaluates `(is_reusable, is_purgeable)`.
    pub fn unref_return_queue(&self) -> (bool, bool) {
        let (orig_refs, _disposed) = self.remove_ref_direct(ref_bits::RETURN_QUEUE_INC);
        let is_reusable = (orig_refs & self.reusable_ref_mask) == ref_bits::RETURN_QUEUE_MASK;
        let is_purgeable = (orig_refs & ref_bits::PURGEABLE_MASK) == 0;
        (is_reusable, is_purgeable)
    }
}

/// Exact port of `Resource::dumpMemoryStatistics` filter logic.
pub const fn should_dump_resource_memory(
    ownership: Ownership,
    budgeted: bool,
    gpu_memory_size: usize,
    is_texture: bool,
    should_dump_wrapped: bool,
    should_dump_unbudgeted: bool,
    should_dump_sizeless: bool,
) -> bool {
    if matches!(ownership, Ownership::Wrapped) && !should_dump_wrapped {
        return false;
    }
    if !budgeted && !should_dump_unbudgeted {
        return false;
    }
    if gpu_memory_size == 0 && !should_dump_sizeless && !is_texture {
        return false;
    }
    true
}

/// Exact port of `Resource::dumpMemoryStatistics` dump name formatting.
pub fn format_resource_dump_name(unique_id: u32) -> String {
    format!("skia/gpu_resources/resource_{}", unique_id)
}

/// Exact port of `Texture` constructor initial GPU size calculation.
#[inline]
pub const fn texture_initial_gpu_memory_size(is_transient: bool, computed_size: usize) -> usize {
    if is_transient {
        0
    } else {
        computed_size
    }
}

/// Exact port of `Texture::onDumpMemoryStatistics` dimensions formatting.
pub fn format_texture_dimensions(width: i32, height: i32) -> String {
    format!("({}x{})", width, height)
}

/// Exact port of `texture_info_and_size_are_valid` in `TextureProxy.cpp`.
#[inline]
pub const fn texture_proxy_info_and_size_valid(
    width: i32,
    height: i32,
    info_is_valid: bool,
    max_texture_size: i32,
) -> bool {
    width >= 1 && height >= 1 && width <= max_texture_size && height <= max_texture_size && info_is_valid
}

/// Exact port of `TextureProxy::isFullyLazy`.
#[inline]
pub const fn texture_proxy_is_fully_lazy(width: i32, height: i32) -> bool {
    let result = width < 0;
    debug_assert!(result == (height < 0));
    result
}

/// Exact port of `TextureProxy::Make` immediate instantiation decision.
#[inline]
pub const fn texture_proxy_should_instantiate_on_make(budgeted: bool) -> bool {
    !budgeted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_id_never_zero_and_monotonic() {
        let a = create_resource_unique_id();
        let b = create_resource_unique_id();
        assert_ne!(a, INVALID_UNIQUE_ID);
        assert_ne!(b, INVALID_UNIQUE_ID);
        assert_eq!(b, a + 1);
    }

    #[test]
    fn ref_state_transitions_reusable_with_cb() {
        let state = ResourceRefState::new(false);
        assert!(state.is_uniquely_held());
        state.add_cache_ref();
        state.add_command_buffer_ref();
        assert!(state.is_busy_on_gpu());
        assert!(!state.is_purgeable());

        // Drop usage ref while CB ref still held -> reusable, NOT purgeable -> needs return!
        let (_, needs_return) = state.remove_ref_cached(ref_bits::USAGE_INC);
        assert!(needs_return);
        assert!(state.has_return_queue_ref());

        let (is_reusable, is_purgeable) = state.unref_return_queue();
        assert!(is_reusable);
        assert!(!is_purgeable);

        // Drop CB ref -> now purgeable -> needs return!
        let (_, needs_return2) = state.remove_ref_cached(ref_bits::COMMAND_BUFFER_INC);
        assert!(needs_return2);
        let (is_reusable2, is_purgeable2) = state.unref_return_queue();
        assert!(is_reusable2);
        assert!(is_purgeable2);

        // Drop cache ref -> dispose!
        let (_, dispose) = state.remove_ref_direct(ref_bits::CACHE_INC);
        assert!(dispose);
        assert!(!state.has_any_refs());
    }

    #[test]
    fn ref_state_reusable_requires_purgeable() {
        let state = ResourceRefState::new(true);
        state.add_cache_ref();
        state.add_command_buffer_ref();

        // Drop usage ref while CB ref held -> neither reusable nor purgeable!
        let (_, needs_return) = state.remove_ref_cached(ref_bits::USAGE_INC);
        assert!(!needs_return);

        // Drop CB ref -> now both reusable and purgeable!
        let (_, needs_return2) = state.remove_ref_cached(ref_bits::COMMAND_BUFFER_INC);
        assert!(needs_return2);
        let (is_reusable, is_purgeable) = state.unref_return_queue();
        assert!(is_reusable);
        assert!(is_purgeable);
    }

    #[test]
    fn dump_and_proxy_helpers() {
        assert!(!should_dump_resource_memory(
            Ownership::Wrapped,
            false,
            100,
            true,
            false,
            true,
            true
        ));
        assert!(should_dump_resource_memory(
            Ownership::Owned,
            true,
            0,
            true,
            false,
            false,
            false
        ));
        assert!(!should_dump_resource_memory(
            Ownership::Owned,
            true,
            0,
            false,
            false,
            false,
            false
        ));
        assert_eq!(format_resource_dump_name(42), "skia/gpu_resources/resource_42");
        assert_eq!(format_texture_dimensions(128, 256), "(128x256)");
        assert_eq!(texture_initial_gpu_memory_size(true, 1024), 0);
        assert_eq!(texture_initial_gpu_memory_size(false, 1024), 1024);
        assert!(texture_proxy_info_and_size_valid(1, 1, true, 4096));
        assert!(!texture_proxy_info_and_size_valid(0, 1, true, 4096));
        assert!(!texture_proxy_info_and_size_valid(4097, 1, true, 4096));
        assert!(texture_proxy_is_fully_lazy(-1, -1));
        assert!(!texture_proxy_is_fully_lazy(16, 16));
        assert!(texture_proxy_should_instantiate_on_make(false));
        assert!(!texture_proxy_should_instantiate_on_make(true));
    }
}
