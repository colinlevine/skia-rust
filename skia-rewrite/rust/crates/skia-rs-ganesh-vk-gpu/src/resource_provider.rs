//! Safe Rust port of `GrVkResourceProvider.cpp`.
//!
//! Handles Vulkan pipeline cache header validation & store sizing, circular compatible render pass
//! set lookup policy, descriptor set manager handle indices, and command pool lifecycle policies.

use crate::vk_constants::*;

/// Minimum header size of a Vulkan pipeline cache version 1 blob (`16 + VK_UUID_SIZE = 32` bytes).
pub const VK_PIPELINE_CACHE_HEADER_V1_SIZE: usize = 16 + VK_UUID_SIZE;

/// Fixed descriptor set manager handle indices initialized in `GrVkResourceProvider::init()`.
pub const UNIFORM_DS_MANAGER_INDEX: usize = 0;
pub const INPUT_DS_MANAGER_INDEX: usize = 1;

/// Validates a persisted `VkPipelineCache` binary header against the current physical device
/// properties (`vendorID`, `deviceID`, and 16-byte `pipelineCacheUUID`).
///
/// Matches `GrVkResourceProvider::pipelineCache()` (Vulkan spec section 9.6).
pub fn validate_vk_pipeline_cache_header(
    data: &[u8],
    vendor_id: u32,
    device_id: u32,
    pipeline_cache_uuid: &[u8; VK_UUID_SIZE],
) -> bool {
    if data.len() < VK_PIPELINE_CACHE_HEADER_V1_SIZE {
        return false;
    }
    let header_size = u32::from_ne_bytes([data[0], data[1], data[2], data[3]]);
    let header_version = u32::from_ne_bytes([data[4], data[5], data[6], data[7]]);
    if header_version != VK_PIPELINE_CACHE_HEADER_VERSION_ONE {
        return false;
    }
    if header_size as usize != VK_PIPELINE_CACHE_HEADER_V1_SIZE {
        return false;
    }
    let blob_vendor = u32::from_ne_bytes([data[8], data[9], data[10], data[11]]);
    let blob_device = u32::from_ne_bytes([data[12], data[13], data[14], data[15]]);
    if blob_vendor != vendor_id || blob_device != device_id {
        return false;
    }
    &data[16..16 + VK_UUID_SIZE] == pipeline_cache_uuid
}

/// Clamps driver-reported pipeline cache byte size to `max_size`.
#[inline]
pub const fn clamp_pipeline_cache_store_size(driver_size: usize, max_size: usize) -> usize {
    if driver_size < max_size {
        driver_size
    } else {
        max_size
    }
}

/// Returns `true` if `vkGetPipelineCacheData` returned a storable result (`VK_SUCCESS` or
/// `VK_INCOMPLETE`).
#[inline]
pub const fn is_pipeline_cache_get_data_ok(vk_result: i32) -> bool {
    vk_result == VK_SUCCESS || vk_result == VK_INCOMPLETE
}

/// Computes the circular probe index `(offset + last_returned_index) % count` used by
/// `GrVkResourceProvider::CompatibleRenderPassSet::getRenderPass()`.
#[inline]
pub const fn compatible_rp_probe_index(
    offset: usize,
    last_returned_index: usize,
    count: usize,
) -> usize {
    if count == 0 {
        0
    } else {
        (offset + last_returned_index) % count
    }
}

/// Pure safe Rust model of `GrVkResourceProvider::CompatibleRenderPassSet` lookup & caching.
#[derive(Debug, Clone)]
pub struct CompatibleRenderPassSetState<T> {
    items: Vec<T>,
    last_returned_index: usize,
}

impl<T> CompatibleRenderPassSetState<T> {
    pub fn new(initial: T) -> Self {
        Self {
            items: vec![initial],
            last_returned_index: 0,
        }
    }

    pub fn first(&self) -> &T {
        &self.items[0]
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn last_returned_index(&self) -> usize {
        self.last_returned_index
    }

    /// Circularly searches starting from `last_returned_index`. On hit, updates
    /// `last_returned_index` and returns the matching index.
    pub fn find_matching<F>(&mut self, mut pred: F) -> Option<usize>
    where
        F: FnMut(&T) -> bool,
    {
        let n = self.items.len();
        for i in 0..n {
            let idx = compatible_rp_probe_index(i, self.last_returned_index, n);
            if pred(&self.items[idx]) {
                self.last_returned_index = idx;
                return Some(idx);
            }
        }
        None
    }

    /// Appends a newly created render pass and updates `last_returned_index` to it.
    pub fn push(&mut self, item: T) -> usize {
        self.items.push(item);
        self.last_returned_index = self.items.len() - 1;
        self.last_returned_index
    }

    pub fn get(&self, idx: usize) -> Option<&T> {
        self.items.get(idx)
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.last_returned_index = 0;
    }
}

/// Pure safe Rust model of active/available command pool tracking in `GrVkResourceProvider`.
#[derive(Debug, Default, Clone)]
pub struct CommandPoolTracker<P> {
    pub active: Vec<P>,
    pub available: Vec<P>,
}

impl<P: Copy + Eq> CommandPoolTracker<P> {
    pub fn new() -> Self {
        Self {
            active: Vec::new(),
            available: Vec::new(),
        }
    }

    /// Pops an available pool (LIFO) or uses `create_fn` to create a new one, then pushes it
    /// onto `active`.
    pub fn acquire<F>(&mut self, create_fn: F) -> Option<P>
    where
        F: FnOnce() -> Option<P>,
    {
        let pool = match self.available.pop() {
            Some(p) => p,
            None => create_fn()?,
        };
        self.active.push(pool);
        Some(pool)
    }

    /// Sweeps `active` in reverse order matching `GrVkResourceProvider::checkCommandBuffers()`.
    /// For each closed & finished pool, removes it via `swap_remove` (matching `removeShuffle`),
    /// calls `on_reset(pool)` which returns `true` if the GPU became disconnected during callbacks
    /// (in which case the pool is dropped and checking stops early), otherwise returns it to
    /// `available`.
    pub fn check_command_buffers<FClosed, FFinished, FReset>(
        &mut self,
        mut is_closed: FClosed,
        mut is_finished: FFinished,
        mut on_reset: FReset,
    ) where
        FClosed: FnMut(P) -> bool,
        FFinished: FnMut(P) -> bool,
        FReset: FnMut(P) -> bool,
    {
        let mut i = self.active.len();
        while !self.active.is_empty() && i > 0 {
            i -= 1;
            if i >= self.active.len() {
                continue;
            }
            let pool = self.active[i];
            if is_closed(pool) && is_finished(pool) {
                self.active.swap_remove(i);
                let disconnected = on_reset(pool);
                if disconnected {
                    return;
                }
                self.available.push(pool);
            }
        }
    }

    /// Drops all unlocked/available pools (`releaseUnlockedBackendObjects()`).
    pub fn release_unlocked(&mut self) -> Vec<P> {
        std::mem::take(&mut self.available)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_cache_header_validation() {
        let uuid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let mut blob = Vec::new();
        blob.extend_from_slice(&(VK_PIPELINE_CACHE_HEADER_V1_SIZE as u32).to_ne_bytes());
        blob.extend_from_slice(&VK_PIPELINE_CACHE_HEADER_VERSION_ONE.to_ne_bytes());
        blob.extend_from_slice(&0x10DEu32.to_ne_bytes());
        blob.extend_from_slice(&0x2204u32.to_ne_bytes());
        blob.extend_from_slice(&uuid);
        blob.extend_from_slice(&[0xAA, 0xBB]);

        assert!(validate_vk_pipeline_cache_header(&blob, 0x10DE, 0x2204, &uuid));
        assert!(!validate_vk_pipeline_cache_header(&blob, 0x8086, 0x2204, &uuid));
        assert!(!validate_vk_pipeline_cache_header(&blob, 0x10DE, 0x9999, &uuid));
        assert!(!validate_vk_pipeline_cache_header(&blob[..16], 0x10DE, 0x2204, &uuid));

        let mut bad_uuid = uuid;
        bad_uuid[15] ^= 0xFF;
        assert!(!validate_vk_pipeline_cache_header(&blob, 0x10DE, 0x2204, &bad_uuid));

        assert_eq!(clamp_pipeline_cache_store_size(1024, 512), 512);
        assert_eq!(clamp_pipeline_cache_store_size(256, 512), 256);
        assert!(is_pipeline_cache_get_data_ok(VK_SUCCESS));
        assert!(is_pipeline_cache_get_data_ok(VK_INCOMPLETE));
        assert!(!is_pipeline_cache_get_data_ok(VK_ERROR_OUT_OF_HOST_MEMORY));
    }

    #[test]
    fn compatible_rp_set_circular_search() {
        let mut set = CompatibleRenderPassSetState::new(10u32);
        set.push(20);
        set.push(30);
        assert_eq!(set.last_returned_index(), 2);

        assert_eq!(set.find_matching(|&v| v == 10), Some(0));
        assert_eq!(set.last_returned_index(), 0);
        assert_eq!(set.find_matching(|&v| v == 99), None);
    }

    #[test]
    fn command_pool_tracker_lifecycle() {
        let mut tracker = CommandPoolTracker::new();
        assert_eq!(tracker.acquire(|| Some(1)), Some(1));
        assert_eq!(tracker.acquire(|| Some(2)), Some(2));
        assert_eq!(tracker.active, vec![1, 2]);

        tracker.check_command_buffers(|p| p == 1, |_| true, |_| false);
        assert_eq!(tracker.active, vec![2]);
        assert_eq!(tracker.available, vec![1]);

        // Re-acquiring pops LIFO from available
        assert_eq!(tracker.acquire(|| Some(3)), Some(1));
        assert!(tracker.available.is_empty());

        // Disconnect during reset drops pool and stops loop
        tracker.check_command_buffers(|_| true, |_| true, |_| true);
        assert!(tracker.available.is_empty());
        assert_eq!(tracker.active.len(), 1);
    }
}
